const { matchesPaths, readAll, starts } = require("./workflows.cjs");
const { CHECKS_STATUS, MALWARE_STATUS } = require("./turn.cjs");

const DEPENDABOT = { login: "dependabot[bot]", id: 49699333 };
const BOT = "github-actions[bot]";
const CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index";
const CARGO_FILE = /^(?:[\w.-]+\/)*Cargo\.(?:toml|lock)$/;
const REQUIREMENT = /"[\^~=]?\s*(\d+(?:\.\d+){0,2})"/g;
const MOST_FILES = 300;

function version(text) {
  const parts = text.match(/^(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:\+[\w.-]+)?$/);
  return parts && parts.slice(1, 4).map((n) => Number(n ?? 0));
}

const compare = (a, b) => a.map((n, i) => n - b[i]).find((n) => n !== 0) ?? 0;

/** Cargo's rule for a compatible update: the first number that is not 0 stays the same. */
function compatible(from, to) {
  const lead = from.findIndex((n) => n !== 0);
  const kept = lead === -1 ? 3 : lead + 1;
  return from.slice(0, kept).every((n, i) => n === to[i]) && compare(from, to) <= 0;
}

function parseLock(text) {
  const [head, ...rest] = text.replaceAll("\r\n", "\n").split(/^\[\[package\]\]$/m);
  if (rest.some((entry) => /^\[/m.test(entry))) throw new Error("a lock file has a section other than its packages");
  const field = (entry, name) => entry.match(new RegExp(`^${name} = "([^"]*)"$`, "m"))?.[1];
  const packages = rest.map((entry) => ({
    name: field(entry, "name"),
    version: field(entry, "version"),
    source: field(entry, "source"),
    checksum: field(entry, "checksum"),
  }));
  return { head: head.trim(), packages };
}

/** The crates a lock file updates. Throws on anything but patch and minor updates from crates.io. */
function lockUpdates(before, after) {
  const [old, now] = [parseLock(before), parseLock(after)];
  if (old.head !== now.head) throw new Error("the lock file's format changed");
  const updates = [];
  for (const crate of now.packages) {
    const { name, checksum, source } = crate;
    const same = old.packages.filter((p) => p.name === name);
    const kept = same.find((p) => p.version === crate.version && p.source === source);
    if (kept) {
      if (kept.checksum !== checksum) throw new Error(`${name} ${crate.version} has another checksum`);
      continue;
    }
    if (same.length === 0) throw new Error(`${name} is a new crate`);
    if (source !== CRATES_IO || !checksum) throw new Error(`${name} does not come from crates.io`);
    const to = version(crate.version);
    const from = same
      .filter((p) => p.source === CRATES_IO)
      .map((p) => ({ text: p.version, parts: version(p.version) }))
      .filter((p) => p.parts && to && compatible(p.parts, to))
      .sort((a, b) => compare(b.parts, a.parts))[0];
    if (!from) throw new Error(`${name} ${crate.version} is not a patch or minor update`);
    updates.push({ name, from: from.text, to: crate.version });
  }
  return updates;
}

/** Whether a Cargo.toml's diff changes only version numbers, each to a compatible one. */
function onlyRequirements(patch) {
  const lines = (sign) => patch.split("\n").filter((l) => l.startsWith(sign)).map((l) => l.slice(1));
  const [old, now] = [lines("-"), lines("+")];
  const shape = (line) => line.replace(REQUIREMENT, '"*"');
  const versions = (line) => [...line.matchAll(REQUIREMENT)].map((m) => version(m[1]));
  return (
    old.length === now.length &&
    old.every((line, i) => {
      const after = versions(now[i]);
      return shape(line) === shape(now[i]) && versions(line).every((v, n) => compatible(v, after[n]));
    })
  );
}

const byDependabot = (commit) =>
  commit.author?.login === DEPENDABOT.login &&
  commit.author.id === DEPENDABOT.id &&
  commit.committer?.login === "web-flow" &&
  commit.commit.verification?.verified === true;

/** Whether main changed files that a workflow of this pull request tests, after the pull request's base. */
function outdated(rules, files, onMain) {
  const tests = (list) => (rule) => starts(rule.on.pull_request, { files: list, branch: "main" });
  return onMain.length >= MOST_FILES || [...rules.values()].filter(tests(files)).some(tests(onMain));
}

/**
 * Why a person must merge the pull request, or null. `comparison` is GitHub's,
 * from main to its newest commit, and `onMain` the files main changed since
 * the commit they share.
 */
function refusal({ pull, comparison, onMain, statuses, reviews, repository, rules }) {
  const labels = pull.labels.map((l) => l.name);
  if (pull.user?.login !== DEPENDABOT.login || pull.user.id !== DEPENDABOT.id) return "Dependabot did not open it";
  if (pull.head.repo?.full_name !== repository || pull.base.ref !== "main") return "it does not go from this repository to main";
  if (pull.state !== "open" || pull.draft) return "it is closed or a draft";
  if (labels.includes("hold") || labels.includes("blocked")) return "it is on hold or blocked";
  if (reviews.some((r) => r.state === "CHANGES_REQUESTED")) return "a reviewer asked for changes";
  if (comparison.commits.length === 0 || comparison.commits.length !== comparison.total_commits) return "GitHub does not list all its commits";
  if (comparison.commits.at(-1).sha !== pull.head.sha) return "it changed while this ran";
  if (!comparison.commits.every(byDependabot)) return "someone else's commit is on it";
  if (comparison.files.length >= MOST_FILES) return "it changes too many files";
  const other = comparison.files.find((f) => f.status !== "modified" || !CARGO_FILE.test(f.filename));
  if (other) return "it changes more than Cargo.toml and Cargo.lock";
  if (!comparison.files.some((f) => f.filename.endsWith("Cargo.lock"))) return "it changes no Cargo.lock";
  const manifest = comparison.files.find((f) => f.filename.endsWith("Cargo.toml") && !(f.patch && onlyRequirements(f.patch)));
  if (manifest) return `${manifest.filename} changes more than patch and minor versions`;
  for (const context of [CHECKS_STATUS, MALWARE_STATUS]) {
    const newest = statuses.find((s) => s.context === context);
    if (newest?.state !== "success" || newest.creator?.login !== BOT) return `${context} is not green on its newest commit`;
  }
  const files = comparison.files.map((f) => f.filename);
  if (outdated(rules, files, onMain)) return "main has changed since its checks ran";
  const { cannot } = toStart(rules, files);
  if (cannot.length > 0) return `nothing can start ${cannot.join(", ")} on main after the merge (no workflow_dispatch)`;
  return null;
}

function message(number, updates) {
  const lines = [...new Set(updates.map((u) => `${u.name} ${u.from} -> ${u.to}`))].sort();
  const names = [...new Set(updates.map((u) => u.name))].sort();
  const what = names.length > 3 ? `${names.length} crates` : names.join(", ");
  return { subject: `chore(deps): update ${what} (#${number})`, body: lines.map((l) => `- ${l}`).join("\n") };
}

/** Workflows a push of these files to main starts: a merge with GITHUB_TOKEN starts none. */
function toStart(rules, files) {
  const pushed = [...rules].filter(([, { on }]) => on.push?.branches?.includes("main") && on.push.paths && matchesPaths(on.push.paths, files));
  const byHand = ([, { on }]) => "workflow_dispatch" in on;
  return {
    start: pushed.filter(byHand).map(([path]) => path.split("/").at(-1)),
    cannot: pushed.filter((w) => !byHand(w)).map(([, { name }]) => name),
  };
}

async function changedOnMain({ github, repo, comparison }) {
  if (comparison.behind_by === 0) return [];
  const basehead = `${comparison.merge_base_commit.sha}...main`;
  const { data } = await github.rest.repos.compareCommitsWithBasehead({ ...repo, basehead });
  return data.files.map((f) => f.filename);
}

async function updatesOf({ github, repo, pull, comparison }) {
  const read = async (path, ref) => {
    const { data } = await github.rest.repos.getContent({ ...repo, path, ref });
    if (data.encoding !== "base64") throw new Error(`${path} is too large to read`);
    return Buffer.from(data.content, "base64").toString("utf8");
  };
  const updates = [];
  for (const { filename } of comparison.files.filter((f) => f.filename.endsWith("Cargo.lock"))) {
    const before = await read(filename, comparison.merge_base_commit.sha);
    updates.push(...lockUpdates(before, await read(filename, pull.head.sha)));
  }
  if (updates.length === 0) throw new Error("no crate changes its version");
  return updates;
}

/** Picks one pull request to merge. The merge changes main's lock file, so the other ones then wait for a rebase. */
async function run({ github, context, core, rules = readAll() }) {
  const { owner, repo: name } = context.repo;
  const repo = { owner, repo: name };
  const open = await github.paginate(github.rest.pulls.list, { ...repo, state: "open", base: "main", per_page: 100 });
  for (const { number } of open.filter((p) => p.user?.id === DEPENDABOT.id)) {
    const { data: pull } = await github.rest.pulls.get({ ...repo, pull_number: number });
    const sha = pull.head.sha;
    const { data: comparison } = await github.rest.repos.compareCommitsWithBasehead({ ...repo, basehead: `main...${sha}` });
    const onMain = await changedOnMain({ github, repo, comparison });
    const { data: statuses } = await github.rest.repos.listCommitStatusesForRef({ ...repo, ref: sha, per_page: 100 });
    const reviews = await github.paginate(github.rest.pulls.listReviews, { ...repo, pull_number: number, per_page: 100 });
    let why = refusal({ pull, comparison, onMain, statuses, reviews, repository: `${owner}/${name}`, rules });
    let updates = [];
    if (!why) {
      updates = await updatesOf({ github, repo, pull, comparison }).catch((e) => {
        why = e.message;
        return [];
      });
    }
    if (why) {
      core.info(`#${number} stays with a maintainer: ${why}`);
      continue;
    }
    const { start } = toStart(rules, comparison.files.map((f) => f.filename));
    const { subject, body } = message(number, updates);
    core.info(`#${number}: ${subject}`);
    core.setOutput("number", number);
    core.setOutput("sha", sha);
    core.setOutput("subject", subject);
    core.setOutput("body", body);
    core.setOutput("start", start.join(" "));
    return;
  }
}

module.exports = { compatible, version, lockUpdates, onlyRequirements, refusal, message, toStart, run };
