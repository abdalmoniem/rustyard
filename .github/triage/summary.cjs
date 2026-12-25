const { appCheck, MAINTAINER, READY, OWN_CHECKS } = require("./turn.cjs");

const TITLE = "Maintainer summary";
const BOT = "github-actions[bot]";
const MOST_ROWS = 30;
const OLDEST = 5;
const APP_CHECKS = [
  "Manifest", "Provenance", "Publisher", "VirusTotal", "Dependencies", "Red flags",
  "Source review", "Sandbox run", "Build match", "Packages",
];

const ISSUES = `query($owner: String!, $repo: String!) {
  repository(owner: $owner, name: $repo) {
    alerts: issues(states: OPEN, labels: ["registry-alert"], first: 100) { nodes { number title url } }
    failing: issues(states: OPEN, labels: ["ops-alert"], first: 100) { nodes { number title url } }
    suggestions: issues(states: OPEN, labels: ["new app"], first: 100) { nodes {
      number title url
      closedByPullRequestsReferences(first: 10) { nodes { state } }
      timelineItems(last: 50, itemTypes: [CROSS_REFERENCED_EVENT]) {
        nodes { ... on CrossReferencedEvent { source { ... on PullRequest { state } } } }
      }
    } }
    pages: issues(
      states: [OPEN, CLOSED], first: 100, filterBy: { createdBy: "${BOT}" }
      orderBy: { field: CREATED_AT, direction: ASC }
    ) { nodes { number title body } }
  }
}`;

/** Someone else's text as code, where GitHub reads no links, mentions or formatting. */
function plain(text) {
  const line = text.replace(/[\p{Cc}\p{Cf}\s]+/gu, " ").replaceAll("`", "'").trim();
  return `\`${line.length > 100 ? `${line.slice(0, 99)}…` : line || "(no title)"}\``;
}

// redirect.github.com, because a plain link would write "mentioned this" on
// each page it points to.
const redirect = (url) => url.replace(/^https:\/\/github\.com\//, "https://redirect.github.com/");
const link = ({ number, url }) => `[#${number}](${redirect(url)})`;

function decision(pr, next, waitsForApproval) {
  const app = appCheck(pr);
  const known = app.open.filter((name) => APP_CHECKS.includes(name));
  const reasons = [];
  if (known.length > 0) reasons.push(`New app check: ${known.join(", ")}`);
  if (next.why !== READY) reasons.push(plain(next.why));
  if (reasons.length === 0 && pr.malware !== "SUCCESS") reasons.push("`Malware check` is not green");
  if (reasons.length === 0 && pr.passed !== "SUCCESS" && !waitsForApproval) {
    reasons.push(`\`Checks passed\` is not green${pr.passedWhy ? `: ${plain(pr.passedWhy)}` : ""}`);
  }
  if (pr.passedWhy === OWN_CHECKS) reasons.push("it changes the workflows that check it");
  if (reasons.length === 0) return null;
  const report = app.url && pr.malware !== "SUCCESS" ? ` ([report](${redirect(app.url)}))` : "";
  return `${reasons.join("; ")}${report}`;
}

function section(title, rows) {
  const shown = rows.slice(0, MOST_ROWS);
  if (rows.length > shown.length) shown.push(`and ${rows.length - shown.length} more`);
  return [`### ${title} (${rows.length})`, "", ...(shown.length > 0 ? shown.map((row) => `- ${row}`) : ["Nothing."]), ""];
}

/** `turns` as turn.cjs returns them, `waiting` the commits with a run that waits for approval. */
function render({ turns, waiting, alerts, failing, suggestions }) {
  const row = (item) => `${link(item)} ${plain(item.title)}`;
  const ready = [];
  const decide = [];
  const mine = turns.filter(({ next }) => next?.label === MAINTAINER);
  for (const { pr, next } of mine) {
    const reason = decision(pr, next, waiting.has(pr.sha));
    if (reason) decide.push(`${row(pr)}: ${reason}`);
    else if (pr.passed === "SUCCESS" && !waiting.has(pr.sha)) ready.push(row(pr));
  }
  const since = (pr) => pr.labeled.filter((e) => e.name === MAINTAINER).at(-1)?.at ?? pr.pushedAt;
  const oldest = mine.map(({ pr }) => ({ pr, since: since(pr) })).sort((a, b) => a.since.localeCompare(b.since));
  const unanswered = suggestions.filter((issue) => {
    const pulls = [...issue.closedByPullRequestsReferences.nodes, ...issue.timelineItems.nodes.map((e) => e.source)];
    return !pulls.some((pull) => pull?.state === "OPEN");
  });
  return [
    "What needs a maintainer now. The Whose turn workflow writes this page, so an edit here is lost.",
    "",
    ...section("Ready to merge", ready),
    ...section("Needs a decision", decide),
    ...section("Waiting for run approval", turns.filter(({ pr }) => waiting.has(pr.sha)).map(({ pr }) => row(pr))),
    ...section("Failed runs on main", failing.map(row)),
    ...section("Registry alerts", alerts.map(row)),
    ...section("App suggestions without a pull request", unanswered.map(row)),
    ...section("Waiting longest on a maintainer", oldest.slice(0, OLDEST).map(({ pr, since }) => `${row(pr)}: since ${since.slice(0, 10)}`)),
  ].join("\n").trimEnd();
}

async function run({ github, context, core, turns, dryRun = false }) {
  const { owner, repo: name } = context.repo;
  const repo = { owner, repo: name };
  const { repository } = await github.graphql(ISSUES, { owner, repo: name });
  const runs = await github.paginate(github.rest.actions.listWorkflowRunsForRepo, { ...repo, status: "action_required", per_page: 100 });
  const body = render({
    turns,
    waiting: new Set(runs.map((r) => r.head_sha)),
    alerts: repository.alerts.nodes,
    failing: repository.failing.nodes,
    suggestions: repository.suggestions.nodes,
  });
  const page = repository.pages.nodes.find((issue) => issue.title === TITLE);
  if (page?.body.replaceAll("\r\n", "\n").trim() === body) {
    core.info(`#${page.number} is up to date.`);
  } else if (dryRun) {
    core.info(body);
  } else if (page) {
    await github.rest.issues.update({ ...repo, issue_number: page.number, body });
    core.info(`Updated #${page.number}.`);
  } else {
    const { data } = await github.rest.issues.create({ ...repo, title: TITLE, body });
    core.info(`Opened #${data.number}.`);
  }
}

module.exports = { plain, render, run };
