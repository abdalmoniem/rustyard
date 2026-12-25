const test = require("node:test");
const assert = require("node:assert/strict");
const { decide, withEnded, run } = require("./checks.cjs");
const { OWN_CHECKS } = require("./turn.cjs");
const { readAll } = require("./workflows.cjs");

const rules = readAll();
const APP = ["registry/apps/a.toml"];
const CODE = ["crates/rustyard/src/main.rs"];
const EARLY = "2026-01-01T00:00:00Z";
const LATE = "2026-01-01T00:01:00Z";

const ran = (file, conclusion, changes) => ({
  path: `.github/workflows/${file}.yml`,
  event: "pull_request",
  status: conclusion ? "completed" : "in_progress",
  conclusion,
  created_at: EARLY,
  ...changes,
});
const triage = ran("triage", "success", { event: "pull_request_target" });
const required = (files) =>
  [...rules].filter(([, w]) => w.on.pull_request).map(([path]) => ran(path.split("/").at(-1).replace(".yml", ""), "success"))
    .filter((r) => decide({ rules, files, branch: "main", runs: [] }).description.includes(rules.get(r.path).name));
const verdict = (files, runs, changes) => decide({ rules, files, branch: "main", runs, ...changes });
const state = (...args) => verdict(...args).state;

test("green once every workflow the files start has passed or was skipped", () => {
  assert.equal(state(APP, [triage, ran("registry", "success")]), "success");
  assert.equal(state(CODE, [triage, ...required(CODE)]), "success");
  assert.equal(state(APP, [triage, ran("registry", "success"), ran("comments", "skipped")]), "success");
});

test("a pull request that starts no other workflow is green after Triage", () => {
  assert.equal(state(["docs/FAQ.md"], [triage]), "success");
});

test("Registry must have run for an app and CI for code", () => {
  assert.deepEqual(verdict(APP, [triage]), { state: "pending", description: "Has not started: Registry" });
  const withoutCi = required(CODE).filter((r) => !r.path.endsWith("/ci.yml"));
  assert.deepEqual(verdict(CODE, [triage, ...withoutCi]), { state: "pending", description: "Has not started: CI" });
  assert.equal(state(APP, [triage, ran("registry", "success", { event: "workflow_dispatch" })]), "pending");
});

test("red when a workflow failed, whichever it was", () => {
  assert.deepEqual(verdict(APP, [triage, ran("registry", "failure")]), { state: "failure", description: "Failed: Registry" });
  assert.equal(state(APP, [ran("registry", "success"), ran("comments", "timed_out")]), "failure");
  assert.equal(state(APP, [ran("registry", "success"), ran("ci", "startup_failure")]), "failure");
  assert.equal(state(APP, [ran("registry", "success"), ran("new", "failure")]), "failure");
  assert.equal(state(APP, [ran("registry", "success"), { ...ran("x", "failure"), path: "dynamic/github-code-scanning/codeql", event: "dynamic" }]), "failure");
});

test("pending while one runs or waits for approval", () => {
  assert.equal(verdict(APP, [triage, ran("registry", null)]).description, "Running: Registry");
  assert.equal(verdict(APP, [triage, ran("registry", null, { status: "queued" })]).state, "pending");
  assert.deepEqual(verdict(APP, [triage, ran("registry", "action_required")]), {
    state: "pending",
    description: "Waits for a maintainer to approve the run: Registry",
  });
});

test("a run that a newer one replaced does not count, and a cancelled one alone is not red", () => {
  const old = ran("registry", "cancelled");
  assert.equal(state(APP, [ran("registry", "success", { created_at: LATE }), old]), "success");
  assert.equal(state(APP, [ran("registry", "success", { created_at: LATE }), ran("registry", "failure")]), "success");
  assert.equal(state(APP, [old]), "pending");
  assert.equal(state(APP, [ran("registry", "success"), ran("registry", "failure", { created_at: LATE })]), "failure");
});

test("a run by hand does not hide the pull request's own", () => {
  const byHand = ran("registry", "success", { event: "workflow_dispatch", created_at: LATE });
  assert.equal(state(APP, [ran("registry", "failure"), byHand]), "failure");
});

test("it does not wait for the New app check, whose merge job waits for the others", () => {
  for (const conclusion of [null, "failure", "action_required"]) {
    const review = ran("review", conclusion, { event: "pull_request_target" });
    assert.equal(state(APP, [triage, ran("registry", "success"), review]), "success");
  }
});

test("a run the New app check approves turns it green while that check still waits for it", () => {
  const review = ran("review", null, { id: 9, event: "pull_request_target" });
  const registry = (conclusion, changes) => ran("registry", conclusion, { id: 1, run_attempt: 1, ...changes });
  assert.equal(state(APP, [triage, review, registry("action_required")]), "pending");
  assert.equal(verdict(APP, [triage, review, registry(null, { status: "queued" })]).description, "Running: Registry");
  assert.equal(state(APP, withEnded([triage, review, registry(null)], registry("success"))), "success");
});

test("a run that just ended counts even when the list still shows it running", () => {
  const ended = { id: 1, run_attempt: 1, ...ran("registry", "success") };
  const listed = { ...ended, status: "in_progress", conclusion: null };
  assert.equal(state(APP, withEnded([listed], ended)), "success");
  assert.equal(state(APP, withEnded([], ended)), "success");
  assert.equal(state(APP, withEnded([{ ...listed, run_attempt: 2 }], ended)), "pending");
});

test("a description fits GitHub's limit and stays on one line", () => {
  const runs = Array.from({ length: 40 }, (_, i) => ran(`long-name-${i}\n`, "failure"));
  const { description } = verdict(APP, runs);
  assert.ok(description.length <= 140 && !description.includes("\n"));
});

test("listens to every workflow that runs on pull requests, except the New app check", () => {
  const listed = rules.get(".github/workflows/checks-passed.yml").on.workflow_run.workflows;
  const each = [...rules.values()].filter((w) => w.on.pull_request).map((w) => w.name);
  assert.deepEqual([...each, "Triage"].filter((name) => !listed.includes(name)), []);
  assert.ok(!listed.includes("New app check") && !listed.includes("Checks passed"));
  assert.equal(rules.get(".github/workflows/review.yml").name, "New app check");
  const triaged = rules.get(".github/workflows/triage.yml").on.pull_request_target;
  assert.ok(["opened", "reopened", "synchronize"].every((type) => triaged.types.includes(type)) && !triaged.paths);
});

const BOT = "github-actions[bot]";
const HEAD = { sha: "abc", ref: "change", repo: { id: 5 }, user: { login: "ann" } };
const pull = { number: 1, html_url: "https://github.com/o/r/pull/1", head: HEAD, base: { ref: "main" } };
const own = (r) => ({ head_branch: HEAD.ref, head_repository: HEAD.repo, ...r });

/** GitHub as one job sees it. `runs` can be a function, to change between two reads. */
function github({ pulls = [pull], files, runs, statuses = [], contents = {}, baseChangedAt, siblings = [] }) {
  const set = [];
  const answer = (data) => async () => ({ data });
  const rest = {
    pulls: {
      list: answer(pulls),
      get: async ({ pull_number }) => ({ data: { changed_files: files.length, ...pulls.find((p) => p.number === pull_number) } }),
      listFiles: answer(files),
    },
    actions: { listWorkflowRunsForRepo: async () => ({ data: typeof runs === "function" ? runs() : runs }) },
    repos: {
      listCommitStatusesForRef: async () => ({ data: [...statuses] }),
      createCommitStatus: async (status) => {
        set.push(status);
        statuses.unshift({ ...status, creator: { login: BOT } });
      },
      getContent: async ({ path }) => ({ data: { content: Buffer.from(contents[path]).toString("base64") } }),
    },
  };
  const repository = {
    pullRequest: { timelineItems: { nodes: baseChangedAt ? [{ createdAt: baseChangedAt }] : [] } },
    pullRequests: { nodes: siblings },
  };
  return { set, rest, graphql: async () => ({ repository }), paginate: async (call, args) => (await call(args)).data };
}
const context = (workflow_run, inputs) => ({ repo: { owner: "o", repo: "r" }, actor: "mia", payload: { workflow_run, inputs } });
const core = { info() {}, warning() {}, setFailed() {} };
const judge = async (world, ...payload) => {
  const fake = github(world);
  await run({ github: fake, context: context(...payload), core });
  return fake.set;
};
const app = [{ filename: APP[0], status: "added" }];
const green = [triage, ran("registry", "success")].map(own);

test("sets the status on the newest commit, once", async () => {
  const world = { files: app, runs: green, statuses: [] };
  const [first, ...more] = await judge(world);
  assert.deepEqual([first.sha, first.context, first.state, more.length], ["abc", "Checks passed", "success", 0]);
  assert.deepEqual(await judge(world), []);

  const old = { id: 9, head_sha: "older", ...own(ran("registry", "cancelled")) };
  assert.deepEqual(await judge({ files: app, runs: green }, old), []);
});

test("says nothing about a commit that a newer one replaced while it ran", async () => {
  const fake = github({ files: app, runs: green });
  fake.rest.pulls.get = async () => ({ data: { ...pull, changed_files: 1, head: { ...HEAD, sha: "newer" } } });
  await run({ github: fake, context: context(), core });
  assert.deepEqual(fake.set, []);
});

test("a job that read before another one wrote corrects itself", async () => {
  const statuses = [];
  let reads = 0;
  const running = [triage, ran("registry", null)].map(own);
  const slow = github({ files: app, statuses, runs: () => (reads++ === 0 ? running : green) });
  const write = slow.rest.repos.createCommitStatus;
  slow.rest.repos.createCommitStatus = async (status) => {
    if (slow.set.length === 0) await judge({ files: app, runs: green, statuses });
    await write(status);
  };
  await run({ github: slow, context: context(), core });
  assert.deepEqual(slow.set.map((s) => s.state), ["pending", "success"]);
  assert.equal(statuses[0].state, "success");
});

test("is not green when GitHub leaves out changed files", async () => {
  const files = [{ filename: "docs/FAQ.md", status: "modified" }];
  const [status] = await judge({ pulls: [{ ...pull, changed_files: 2 }], files, runs: [triage] });
  assert.equal(status.state, "pending");
  assert.match(status.description, /must accept this commit: GitHub does not list/);
});

const workflowsChanged = (path, contents, runs, more = []) => ({
  files: [{ filename: path, status: contents ? "modified" : "removed" }, ...more],
  contents: { [path]: contents },
  runs: runs.map(own),
});

test("a pull request that changes a workflow that checks it says so", async () => {
  const path = ".github/workflows/comments.yml";
  const on = "name: Comments\non:\n  pull_request:\n    paths: [other]\njobs:\n";
  const runs = [triage, ran("ci", "success"), ran("workflows", "success"), ran("codeql", "success"), ran("comments", "success")];
  const [status] = await judge(workflowsChanged(path, on, runs));
  assert.deepEqual([status.state, status.description], ["success", OWN_CHECKS]);
});

test("a workflow that the pull request stops from running needs a maintainer", async () => {
  const path = ".github/workflows/ci.yml";
  const code = [{ filename: CODE[0], status: "modified" }];
  const others = [triage, ...required(CODE), ran("workflows", "success"), ran("comments", "success")].filter((r) => !r.path.endsWith("/ci.yml"));
  for (const contents of ["name: CI\non:\n  pull_request:\n    paths: [other]\njobs:\n", "name: CI\non:\n  workflow_dispatch:\n", null]) {
    const [status] = await judge(workflowsChanged(path, contents, others, code));
    assert.deepEqual([status.state, status.description], ["pending", "A maintainer must accept this commit: it stops CI from running"]);
  }
  const [failed] = await judge(workflowsChanged(path, null, [...others, ran("x", "failure")], code));
  assert.equal(failed.state, "failure");
});

test("a trigger it cannot read needs a maintainer only when the workflow did not run", async () => {
  const path = ".github/workflows/new.yml";
  const runs = [triage, ran("ci", "success"), ran("workflows", "success"), ran("codeql", "success"), ran("comments", "success")];
  const on = "name: New\non: [push, pull_request]\n";
  const [without] = await judge(workflowsChanged(path, on, runs));
  assert.deepEqual([without.state, without.description], ["pending", "A maintainer must accept this commit: cannot tell what has to run (new.yml)"]);
  const [ranToo] = await judge(workflowsChanged(path, on, [...runs, ran("new", "success")]));
  assert.deepEqual([ranToo.state, ranToo.description], ["success", OWN_CHECKS]);
});

test("a maintainer accepts one commit, and that hides no run", async () => {
  const sha = "a".repeat(40);
  const pulls = [{ ...pull, changed_files: 2, head: { ...HEAD, sha } }];
  const files = [{ filename: "docs/FAQ.md", status: "modified" }];
  const world = (runs) => ({ pulls, files, runs: runs.map(own), statuses: [] });

  const accepted = world([triage]);
  const [record, status] = await judge(accepted, undefined, { accept: sha });
  assert.deepEqual([record.context, record.sha, record.state], ["Checks accepted", sha, "success"]);
  assert.deepEqual([status.context, status.state], ["Checks passed", "success"]);
  assert.match(status.description, /A maintainer accepted this commit: GitHub does not list/);
  assert.deepEqual(await judge(accepted, { id: 1, run_attempt: 1, head_sha: sha, ...own(triage) }), []);

  const [, red] = await judge(world([triage, ran("ci", "failure")]), undefined, { accept: sha });
  assert.equal(red.state, "failure");
  const [, unfinished] = await judge(world([triage, ran("ci", null)]), undefined, { accept: sha });
  assert.equal(unfinished.state, "pending");
});

test("only an open pull request's newest commit can be accepted, and only by this workflow", async () => {
  const failures = [];
  const fake = github({ files: app, runs: green });
  await run({ github: fake, context: context(undefined, { accept: "abcd" }), core: { ...core, setFailed: (text) => failures.push(text) } });
  assert.deepEqual([failures.length, fake.set.length], [1, 0]);

  const statuses = [{ context: "Checks accepted", state: "success", creator: { login: "ann" } }];
  const [status] = await judge({ pulls: [{ ...pull, changed_files: 2 }], files: [{ filename: "a.md", status: "added" }], runs: [triage], statuses });
  assert.equal(status.state, "pending");
});

test("a run for another pull request with the same commit does not count", async () => {
  const failed = own(ran("registry", "failure"));
  const elsewhere = { head_branch: "copy", created_at: LATE };
  const [status] = await judge({ files: app, runs: [{ ...ran("registry", "success"), head_repository: HEAD.repo, ...elsewhere }, failed] });
  assert.equal(status.state, "failure");
  const [none] = await judge({ files: app, runs: [own(triage), { ...ran("registry", "success"), head_repository: { id: 6 }, head_branch: HEAD.ref }] });
  assert.equal(none.description, "Has not started: Registry");
});

test("with another base for the same branch, a newer run does not replace a failed one", async () => {
  const runs = [own(ran("registry", "success", { created_at: LATE })), own(ran("registry", "failure"))];
  const sibling = (login, baseRefName) => ({ baseRefName, headRepositoryOwner: { login } });
  const state = async (siblings) => (await judge({ files: app, runs, siblings }))[0].state;
  assert.equal(await state([sibling("ann", "main")]), "success");
  assert.equal(await state([sibling("bob", "other")]), "success");
  assert.equal(await state([sibling("ann", "main"), sibling("ann", "other")]), "failure");
});

test("runs from before the base changed do not count", async () => {
  const [old] = await judge({ files: app, runs: green, baseChangedAt: LATE });
  assert.equal(old.description, "Has not started: Registry");
  const again = own(ran("registry", "success", { created_at: "2026-01-01T00:02:00Z" }));
  assert.equal((await judge({ files: app, runs: [...green, again], baseChangedAt: LATE }))[0].state, "success");
});
