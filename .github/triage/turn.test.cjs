const test = require("node:test");
const assert = require("node:assert/strict");
const { turn, latestChecks } = require("./turn.cjs");

// workflows.yml runs only this file, so it brings the others along.
for (const name of ["workflows", "checks", "summary", "ops", "dependabot"]) require(`./${name}.test.cjs`);

const PUSHED = "2026-01-02T00:00:00Z";
const BEFORE = "2026-01-01T00:00:00Z";
const AFTER = "2026-01-03T00:00:00Z";

const label = (changes) =>
  turn({
    author: "ann",
    pushedAt: PUSHED,
    labels: [],
    labeled: [],
    comments: [],
    checks: [],
    ...changes,
  })?.label;
const failed = (name) => [{ name, failed: true }];
const review = (...rows) => ({ bot: true, at: AFTER, body: ["<!-- rustyard-review -->", ...rows].join("\n") });
const byHand = (name, at) => ({ labels: [name], labeled: [{ name, at, byHand: true }] });

test("a pull request with nothing left to do waits on a maintainer", () => {
  assert.equal(label({}), "waiting on maintainer");
});

test("what nobody can move yet is blocked", () => {
  assert.equal(label({ draft: true }), "blocked");
  assert.equal(label({ stacked: true }), "blocked");
  assert.equal(label({ labels: ["hold"] }), "blocked");
  assert.equal(label({ comments: [review("⏳ Waiting for VirusTotal.")] }), "blocked");
});

test("running checks leave the labels alone", () => {
  assert.equal(label({ checks: [{ name: "test", running: true }] }), undefined);
});

test("the author fixes conflicts, failed checks and requested changes", () => {
  assert.equal(label({ conflict: true }), "waiting on author");
  assert.equal(label({ checks: failed("test") }), "waiting on author");
  assert.equal(label({ changesRequestedAt: AFTER }), "waiting on author");
  assert.equal(label({ changesRequestedAt: BEFORE }), "waiting on maintainer");
});

test("a maintainer fixes what a bot opened", () => {
  assert.equal(label({ botAuthor: true, checks: failed("test") }), "waiting on maintainer");
});

test("only a VirusTotal failure is blocked", () => {
  const virusTotal = "| VirusTotal | ❌ APEX flags `a.exe`. |";
  const file = "| `a.exe` | ❌ 1 of 70 engines flag it |";
  const comments = [review("❌ Not ready to merge:", virusTotal, file)];
  assert.equal(label({ comments, checks: failed("verdict") }), "blocked");
  assert.equal(label({ comments, checks: [...failed("verdict"), ...failed("test")] }), "waiting on author");
  const more = [review(virusTotal, "| License | ❌ None. |")];
  assert.equal(label({ comments: more, checks: failed("verdict") }), "waiting on author");
});

test("an answer from the author is a maintainer's turn until a maintainer replies", () => {
  const answer = { author: "ann", at: AFTER, body: "Done" };
  const reply = { author: "bob", at: "2026-01-04T00:00:00Z", body: "Not yet" };
  assert.equal(label({ checks: failed("test"), comments: [answer] }), "waiting on maintainer");
  assert.equal(label({ checks: failed("test"), comments: [answer, reply] }), "waiting on author");
});

test("a label set by hand stays until the author acts, and `blocked` until it is taken off", () => {
  assert.equal(label(byHand("waiting on author", AFTER)), "waiting on author");
  assert.equal(label(byHand("waiting on author", BEFORE)), "waiting on maintainer");
  assert.equal(label(byHand("blocked", BEFORE)), "blocked");
});

test("a label the workflow set does not stick", () => {
  assert.equal(label({ labels: ["blocked"], labeled: [{ name: "blocked", at: AFTER, byHand: false }] }), "waiting on maintainer");
});

test("only the newest run of a check counts", () => {
  const run = (conclusion, startedAt) => ({ __typename: "CheckRun", name: "test", status: "COMPLETED", conclusion, startedAt });
  assert.deepEqual(latestChecks([run("SUCCESS", AFTER), run("FAILURE", BEFORE)]).map((c) => c.failed), [false]);
});

test("the two statuses that repeat other checks do not decide the turn", () => {
  const status = (context) => ({ __typename: "StatusContext", context, createdAt: AFTER, state: "PENDING" });
  assert.deepEqual(latestChecks([status("Malware check"), status("Checks passed")]), []);
  assert.equal(latestChecks([status("other")]).length, 1);
});
