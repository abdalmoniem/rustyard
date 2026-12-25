const { latestChecks, CHECKS_STATUS, OWN_CHECKS } = require("./turn.cjs");
const { parse, readAll, starts } = require("./workflows.cjs");

// The New app check reports through the "Malware check" status, and its merge
// job waits for the other workflows, so waiting for it here would never end.
const APP_CHECK = ".github/workflows/review.yml";
const GOOD = ["SUCCESS", "SKIPPED", "NEUTRAL"];
const WORST_FIRST = ["failure", "pending", "success"];
const MOST_FILES = 3000;
const MOST_ROUNDS = 5;
const ACCEPTED_STATUS = "Checks accepted";
const BOT = "github-actions[bot]";

const BASES = `query($owner: String!, $repo: String!, $number: Int!, $branch: String!) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      timelineItems(last: 1, itemTypes: [BASE_REF_CHANGED_EVENT, AUTOMATIC_BASE_CHANGE_SUCCEEDED_EVENT]) {
        nodes { ... on BaseRefChangedEvent { createdAt } ... on AutomaticBaseChangeSucceededEvent { createdAt } }
      }
    }
    pullRequests(headRefName: $branch, last: 100) { nodes { baseRefName headRepositoryOwner { login } } }
  }
}`;

const short = (text) => {
  const line = text.replace(/[\p{Cc}\p{Cf}\s]+/gu, " ");
  return line.length > 140 ? `${line.slice(0, 139)}…` : line;
};

/**
 * The status for one commit of one pull request. `rules` has main's workflows
 * by path and `own` the ones GitHub used, `files` the changed files, `runs`
 * the commit's workflow runs from GitHub's REST API. `accepted` says whether a
 * maintainer accepted what this function cannot decide.
 */
function decide({ rules, own = rules, files, branch, runs, twoBases = false, ownChecks = false, allFiles = true, accepted = false }) {
  const counted = runs.filter((run) => run.path !== APP_CHECK);
  const label = (run) => own.get(run.path)?.name ?? (run.path.startsWith("dynamic/") ? "CodeQL" : run.path.split("/").at(-1));
  const checks = counted.map((run) => ({
    __typename: "CheckRun",
    name: label(run),
    status: run.status.toUpperCase(),
    conclusion: run.conclusion?.toUpperCase(),
    startedAt: run.created_at,
    checkSuite: { workflowRun: { workflow: { name: `${run.path}/${run.event}` } } },
  }));
  const newest = latestChecks(checks);
  const all = checks.flatMap((check) => latestChecks([check]));

  const unread = [];
  const startedBy = (workflows) =>
    [...workflows].filter(([path, rule]) => {
      if (path === APP_CHECK || counted.some((run) => run.path === path && run.event === "pull_request")) return false;
      try {
        return starts(rule.on.pull_request, { files, branch });
      } catch {
        unread.push(path.split("/").at(-1));
        return false;
      }
    });
  const missing = startedBy(own);
  const dropped = startedBy(rules).filter(([path]) => !missing.some(([other]) => other === path));

  const names = (list) => [...new Set(list.map((c) => c.name))].join(", ");
  // A run tests the merge with its own pull request's base. With two bases,
  // the newest run does not replace a failed one that tested the other.
  const failed = (twoBases ? all : newest).filter((c) => c.failed);
  const waiting = newest.filter((c) => c.conclusion === "ACTION_REQUIRED");
  const running = (twoBases ? all : newest).filter((c) => c.running);
  const stopped = newest.filter((c) => !c.running && !c.failed && ![...GOOD, "ACTION_REQUIRED"].includes(c.conclusion));

  if (failed.length > 0) return { state: "failure", description: short(`Failed: ${names(failed)}`) };
  if (waiting.length > 0) return { state: "pending", description: short(`Waits for a maintainer to approve the run: ${names(waiting)}`) };
  if (running.length > 0) return { state: "pending", description: short(`Running: ${names(running)}`) };
  if (stopped.length > 0) return { state: "pending", description: short(`Stopped before it finished, run it again: ${names(stopped)}`) };
  if (missing.length > 0) return { state: "pending", description: short(`Has not started: ${missing.map(([, rule]) => rule.name).join(", ")}`) };

  const reasons = allFiles ? [] : ["GitHub does not list every changed file"];
  if (dropped.length > 0) reasons.push(`it stops ${dropped.map(([, rule]) => rule.name).join(", ")} from running`);
  if (unread.length > 0) reasons.push(`cannot tell what has to run (${[...new Set(unread)].join(", ")})`);
  const why = reasons.join("; ");
  if (accepted) return { state: "success", description: short(`All checks passed. A maintainer accepted this commit${why && `: ${why}`}`) };
  if (why) return { state: "pending", description: short(`A maintainer must accept this commit: ${why}`) };
  return { state: "success", description: ownChecks ? OWN_CHECKS : "All checks passed" };
}

/** The run that just ended can still be listed as running, so what the event says goes first. */
function withEnded(runs, ended) {
  if (!ended) return runs;
  const listed = runs.find((run) => run.id === ended.id);
  if (listed && listed.run_attempt > ended.run_attempt) return runs;
  return [...runs.filter((run) => run.id !== ended.id), { ...listed, ...ended }];
}

/** The runs that tested this pull request, and not another one with the same commit or its base before it changed. */
function runsOf(pull, runs, baseChangedAt = "") {
  return runs.filter((run) => {
    if (!run.event.startsWith("pull_request")) return true;
    if (run.head_branch !== pull.head.ref || run.head_repository?.id !== pull.head.repo?.id) return false;
    return run.event !== "pull_request" || run.created_at > baseChangedAt;
  });
}

const isWorkflow = (file) => /^\.github\/workflows\/[^/]+\.ya?ml$/.test(file);

/** The path rules GitHub used: main's, but the pull request's own for a workflow it changes, null when it cannot be read. */
async function rulesFor({ github, repo, sha, rules, changed }) {
  const own = new Map(rules);
  let ownChecks = false;
  const workflows = changed.filter((f) => isWorkflow(f.filename) || isWorkflow(f.previous_filename ?? ""));
  for (const { filename, previous_filename, status } of workflows) {
    const before = previous_filename ?? filename;
    if (own.get(before)?.on.pull_request) ownChecks = true;
    own.delete(before);
    if (status === "removed" || !isWorkflow(filename)) continue;
    const { data } = await github.rest.repos.getContent({ ...repo, path: filename, ref: sha });
    try {
      own.set(filename, parse(Buffer.from(data.content, "base64").toString("utf8")));
      if (own.get(filename).on.pull_request) ownChecks = true;
    } catch {
      own.set(filename, null);
      ownChecks = true;
    }
  }
  return { own, ownChecks };
}

/** What `decide` needs to know about a pull request, or null when it has a newer commit than `sha`. */
async function readPull({ github, repo, sha, number, rules }) {
  const { data: pull } = await github.rest.pulls.get({ ...repo, pull_number: number });
  if (pull.head.sha !== sha) return null;
  const changed = await github.paginate(github.rest.pulls.listFiles, { ...repo, pull_number: number, per_page: 100 });
  const { own, ownChecks } = await rulesFor({ github, repo, sha, rules, changed });
  const allFiles = changed.length === pull.changed_files && changed.length < MOST_FILES;
  const { repository } = await github.graphql(BASES, { owner: repo.owner, repo: repo.repo, number, branch: pull.head.ref });
  const branch = pull.base.ref;
  return {
    pull,
    baseChangedAt: repository.pullRequest.timelineItems.nodes[0]?.createdAt,
    facts: {
      rules, own, ownChecks, allFiles, branch,
      files: changed.map((f) => f.filename),
      twoBases: repository.pullRequests.nodes.some((p) => p.headRepositoryOwner?.login === pull.head.user?.login && p.baseRefName !== branch),
    },
  };
}

/**
 * Writes the status until it agrees with what GitHub says after the write. Two
 * jobs can look at one commit at the same time, and the one that read first can
 * write last.
 */
async function settle({ github, repo, sha, pulls, ended, core, dryRun }) {
  const name = pulls.map(({ pull }) => `#${pull.number}`).join(", ");
  for (let round = 0; round < MOST_ROUNDS; round++) {
    const statuses = await github.paginate(github.rest.repos.listCommitStatusesForRef, { ...repo, ref: sha, per_page: 100 });
    const listed = await github.paginate(github.rest.actions.listWorkflowRunsForRepo, { ...repo, head_sha: sha, per_page: 100 });
    const runs = withEnded(listed, ended);
    const accepted = statuses.some((s) => s.context === ACCEPTED_STATUS && s.state === "success" && s.creator?.login === BOT);
    const verdict = pulls
      .map(({ pull, baseChangedAt, facts }) => decide({ ...facts, runs: runsOf(pull, runs, baseChangedAt), accepted }))
      .sort((a, b) => WORST_FIRST.indexOf(a.state) - WORST_FIRST.indexOf(b.state))[0];
    const before = statuses.find((s) => s.context === CHECKS_STATUS);
    if (before?.state === verdict.state && before.description === verdict.description) {
      if (round === 0) core.info(`${name}: still ${verdict.state}: ${verdict.description}`);
      return;
    }
    core.info(`${name}: ${verdict.state}: ${verdict.description}`);
    if (dryRun) return;
    await github.rest.repos.createCommitStatus({
      ...repo,
      sha,
      context: CHECKS_STATUS,
      ...verdict,
      target_url: `${pulls[0].pull.html_url}/checks`,
    });
  }
  core.warning(`${name}: the status still changed after ${MOST_ROUNDS} tries.`);
}

async function run({ github, context, core, rules = readAll(), dryRun = false }) {
  const { owner, repo: name } = context.repo;
  const repo = { owner, repo: name };
  const ended = context.payload.workflow_run;
  const accept = context.payload.inputs?.accept?.trim();
  const only = ended?.head_sha ?? accept;
  const open = await github.paginate(github.rest.pulls.list, { ...repo, state: "open", per_page: 100 });
  const commits = new Map();
  for (const pull of open) {
    if (only && pull.head.sha !== only) continue;
    commits.set(pull.head.sha, [...(commits.get(pull.head.sha) ?? []), pull.number]);
  }
  if (commits.size === 0) {
    const text = "No open pull request has this commit as its newest.";
    if (accept) core.setFailed(`${text} Give the full 40 characters.`);
    else core.info(text);
    return;
  }
  if (accept && !dryRun) {
    await github.rest.repos.createCommitStatus({
      ...repo,
      sha: accept,
      context: ACCEPTED_STATUS,
      state: "success",
      description: short(`Accepted by ${context.actor}`),
    });
  }

  for (const [sha, numbers] of commits) {
    const pulls = [];
    for (const number of numbers) pulls.push(await readPull({ github, repo, sha, number, rules }));
    const current = pulls.filter(Boolean);
    if (current.length > 0) await settle({ github, repo, sha, pulls: current, ended, core, dryRun });
  }
}

module.exports = { decide, withEnded, runsOf, run };
