const test = require("node:test");
const assert = require("node:assert/strict");
const { newestResult, draftsBody, indexBody, watched, run } = require("./ops.cjs");
const { readAll } = require("./workflows.cjs");

const NOW = Date.parse("2026-01-02T00:00:00Z");
const hoursAgo = (hours) => new Date(NOW - hours * 60 * 60 * 1000).toISOString();
const ran = (conclusion, changes) => ({
  id: 1,
  event: "push",
  status: "completed",
  conclusion,
  head_branch: "main",
  head_repository: { full_name: "o/r" },
  html_url: `https://github.com/o/r/actions/runs/${conclusion}`,
  created_at: hoursAgo(1),
  ...changes,
});
const result = (...runs) => newestResult(runs, "o/r")?.conclusion;

test("a cancelled, skipped or unfinished run says nothing, so the one before it counts", () => {
  assert.equal(result(ran("cancelled"), ran("skipped"), ran(null, { status: "in_progress" }), ran("failure")), "failure");
  assert.equal(result(ran("cancelled")), undefined);
});

test("a pull request's run does not count, also from a fork's main", () => {
  const fork = { head_repository: { full_name: "x/r" } };
  assert.equal(result(ran("failure", { event: "pull_request" }), ran("failure", fork), ran("success")), "success");
});

test("only drafts older than six hours are left over", () => {
  const release = (tag_name, draft, hours) => ({ tag_name, draft, created_at: hoursAgo(hours) });
  assert.equal(draftsBody([release("v2", true, 5), release("v1", false, 50)], NOW), null);
  assert.match(draftsBody([release("v2", true, 7)], NOW), /`v2`/);
});

test("an index older than twelve hours is a problem, and so is none", () => {
  const release = (...hours) => ({ assets: hours.map((h, i) => ({ name: ["index.json", "index.json.gz"][i], updated_at: hoursAgo(h) })) });
  assert.equal(indexBody(release(30, 11), NOW), null);
  assert.match(indexBody(release(13), NOW), /last published/);
  assert.match(indexBody(release(), NOW), /has no index/);
  assert.match(indexBody(undefined, NOW), /has no index/);
});

test("every workflow it watches exists", () => {
  const names = [...readAll().values()].map((w) => w.name);
  // GitHub's default setup for CodeQL has no file here.
  assert.deepEqual(watched(readAll()).filter((name) => !names.includes(name) && name !== "CodeQL"), []);
});

function world({ runs, issues = [], releases = [], names = ["CI"] }) {
  const log = [];
  const open = [...issues];
  const answer = (data) => async () => ({ data });
  const rest = {
    issues: {
      listForRepo: async () => ({ data: [...open] }),
      create: async ({ title, body, labels }) => {
        open.push({ number: 9, title, body });
        log.push(`open ${title} ${labels}`);
        return { data: { number: 9 } };
      },
      update: async ({ issue_number, state, body }) => {
        const at = open.findIndex((i) => i.number === issue_number);
        if (state) open.splice(at, 1);
        else open[at].body = body;
        log.push(`${state ?? "edit"} ${issue_number}`);
      },
    },
    actions: {
      listRepoWorkflows: answer(names.map((name, id) => ({ id, name }))),
      listWorkflowRuns: async () => ({ data: { workflow_runs: runs() } }),
      listJobsForWorkflowRun: answer([{ name: "Test @x", conclusion: "failure" }, { name: "ok", conclusion: "success" }]),
    },
    repos: { listReleases: answer(releases) },
  };
  return { log, open, github: { rest, paginate: async (call, args) => (await call(args)).data } };
}
const core = { info() {}, warning() {} };
const context = (payload = {}) => ({ repo: { owner: "o", repo: "r" }, payload });
const CI_ENDED = { workflow_run: {}, workflow: { id: 0, name: "CI" } };

test("one issue per workflow: opened, updated in place, and closed when it passes", async () => {
  let runs = [ran("failure")];
  const { log, open, github } = world({ runs: () => runs });
  const go = () => run({ github, context: context(CI_ENDED), core, now: NOW });
  await go();
  assert.deepEqual(log, ["open Workflow failing: CI ops-alert"]);
  assert.match(open[0].body, /`Test @x`/);
  assert.doesNotMatch(open[0].body, /`ok`/);
  await go();
  assert.equal(log.length, 1);
  runs = [ran("failure", { html_url: "https://github.com/o/r/actions/runs/2" }), ...runs];
  await go();
  assert.deepEqual(log.slice(1), ["edit 9"]);
  runs = [ran("cancelled"), ran("success"), ...runs];
  await go();
  assert.deepEqual(log.slice(2), ["closed 9"]);
});

test("closes a second issue about the same workflow", async () => {
  const title = "Workflow failing: CI";
  const issues = [{ number: 1, title, body: "" }, { number: 2, title, body: "" }, { number: 3, title: "Workflow failing: Site", body: "" }];
  const { log, github } = world({ runs: () => [ran("failure")], issues });
  await run({ github, context: context(CI_ENDED), core, now: NOW });
  assert.deepEqual(log, ["closed 2", "edit 1"]);
});

test("the schedule looks at every workflow, the drafts and the index", async () => {
  const releases = [{ tag_name: "v1", draft: true, created_at: hoursAgo(9) }, { tag_name: "registry", assets: [] }];
  const { log, github } = world({ runs: () => [ran("timed_out")], releases, names: ["CI", "Registry", "Unwatched"] });
  await run({ github, context: context({ workflow: ".github/workflows/ops-alert.yml" }), core, now: NOW });
  assert.deepEqual(log, [
    "open Workflow failing: CI ops-alert",
    "open Workflow failing: Registry ops-alert",
    "open Releases left as drafts ops-alert",
    "open The registry index is old ops-alert",
  ]);
});
