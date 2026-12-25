const test = require("node:test");
const assert = require("node:assert/strict");
const { compatible, version, lockUpdates, onlyRequirements, refusal, message, toStart, run } = require("./dependabot.cjs");
const { parse } = require("./workflows.cjs");

const CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index";
const crate = (name, version, { source = CRATES_IO, checksum = `${name}${version}` } = {}) =>
  ["[[package]]", `name = "${name}"`, `version = "${version}"`, ...(source ? [`source = "${source}"`, `checksum = "${checksum}"`] : []), 'dependencies = [\n "other",\n]', ""].join("\n");
const lock = (...crates) => `version = 4\n\n${crates.join("\n")}`;
const ours = crate("rustyard", "0.1.0", { source: null });

const sameRange = (a, b) => compatible(version(a), version(b));

test("patch and minor follow Cargo's rule for versions below 1.0", () => {
  for (const [a, b] of [["1.2.3", "1.2.4"], ["1.2.3", "1.9.0"], ["0.4.1", "0.4.2"], ["1.0.0", "1.0.0+b.1"]]) assert.ok(sameRange(a, b), `${a} ${b}`);
  for (const [a, b] of [["1.2.3", "2.0.0"], ["0.4.1", "0.5.0"], ["0.0.1", "0.0.2"], ["1.2.3", "1.2.2"], ["0.9.0", "1.0.0"]]) assert.ok(!sameRange(a, b), `${a} ${b}`);
  assert.equal(version("1.2.3-beta.1"), null);
});

test("reads the updates from the lock files", () => {
  const before = lock(crate("zip", "9.9.0"), crate("zip", "2.0.0"), crate("gone", "1.0.0"), ours);
  assert.deepEqual(lockUpdates(before, lock(crate("zip", "9.10.0"), crate("zip", "2.0.0"), ours)), [{ name: "zip", from: "9.9.0", to: "9.10.0" }]);
});

test("anything else in a lock file stays with a person", () => {
  const before = lock(crate("zip", "9.9.0"), ours);
  const refused = [
    [crate("zip", "10.0.0"), /not a patch or minor/],
    [crate("zip", "9.8.0"), /not a patch or minor/],
    [crate("zip", "9.10.0-rc.1"), /not a patch or minor/],
    [crate("zip", "9.10.0", { source: "git+https://example.com/zip" }), /not come from crates.io/],
    [crate("zip", "9.10.0", { source: null }), /not come from crates.io/],
    [crate("zip", "9.9.0", { checksum: "other" }), /another checksum/],
    [crate("zip", "9.10.0") + crate("extra", "1.0.0"), /new crate/],
    [`${crate("zip", "9.10.0")}\n[[patch.unused]]\nname = "a"\n`, /section/],
  ];
  for (const [after, why] of refused) assert.throws(() => lockUpdates(before, lock(after, ours)), why);
  assert.throws(() => lockUpdates(before, before.replace("version = 4", "version = 5")), /format/);
});

test("a Cargo.toml may change only its version numbers", () => {
  const patch = (from, to) => `@@ -1,2 +1,2 @@\n [dependencies]\n-${from}\n+${to}`;
  assert.ok(onlyRequirements(patch('zip = "9.9"', 'zip = "9.10"')));
  assert.ok(onlyRequirements(patch('zip = { version = "=9.9.0", features = ["a"] }', 'zip = { version = "=9.10.0", features = ["a"] }')));
  assert.ok(!onlyRequirements(patch('zip = "9.9"', 'zip = "10"')));
  assert.ok(!onlyRequirements(patch('zip = "9.9"', 'zap = "9.10"')));
  assert.ok(!onlyRequirements(patch('zip = { version = "9.9" }', 'zip = { version = "9.10", features = ["a"] }')));
  assert.ok(!onlyRequirements(`${patch('zip = "9.9"', 'zip = "9.10"')}\n+extra = "1"`));
});

const status = (context, state = "success", login = "github-actions[bot]") => ({ context, state, creator: { login } });
const commit = (sha, changes) => ({
  sha,
  author: { login: "dependabot[bot]", id: 49699333 },
  committer: { login: "web-flow" },
  commit: { verification: { verified: true } },
  ...changes,
});
const modified = (filename, patch) => ({ filename, status: "modified", patch });
const workflow = (name, on) => [`.github/workflows/${name}.yml`, parse(`name: ${name}\non:\n${on}\n`)];
const cargo = (event) => `  ${event}:\n    branches: [main]\n    paths: ["**/Cargo.lock", "crates/**"]`;
const rules = new Map([workflow("ci", `${cargo("push")}\n${cargo("pull_request")}\n  workflow_dispatch:`)]);
const good = () => ({
  repository: "o/r",
  pull: {
    number: 1, state: "open", draft: false, labels: [], user: { login: "dependabot[bot]", id: 49699333 },
    head: { sha: "s", repo: { full_name: "o/r" } }, base: { ref: "main" },
  },
  comparison: {
    total_commits: 1, commits: [commit("s")], merge_base_commit: { sha: "b" },
    files: [modified("worker/Cargo.toml", '-zip = "9.9"\n+zip = "9.10"'), modified("worker/Cargo.lock")],
  },
  onMain: [],
  statuses: [status("Checks passed"), status("Malware check")],
  reviews: [],
  rules,
});
const why = (change) => {
  const args = good();
  change(args);
  return refusal(args);
};

test("merges what is wholly Dependabot's and green", () => {
  assert.equal(refusal(good()), null);
  assert.equal(why((a) => a.onMain.push("registry/apps/a.toml")), null);
});

test("leaves the rest to a person", () => {
  const changes = {
    "another author": (a) => (a.pull.user = { login: "dependabot[bot]", id: 1 }),
    "a fork": (a) => (a.pull.head.repo = { full_name: "x/r" }),
    "a deleted fork": (a) => (a.pull.head.repo = null),
    "another base": (a) => (a.pull.base.ref = "other"),
    draft: (a) => (a.pull.draft = true),
    hold: (a) => a.pull.labels.push({ name: "hold" }),
    "changes requested": (a) => a.reviews.push({ state: "CHANGES_REQUESTED" }),
    "a newer push": (a) => (a.pull.head.sha = "t"),
    "unlisted commits": (a) => (a.comparison.total_commits = 2),
    "a person's commit": (a) => ((a.comparison.commits = [commit("r", { author: { login: "ann", id: 2 } }), commit("s")]), (a.comparison.total_commits = 2)),
    "an unsigned commit": (a) => (a.comparison.commits = [commit("s", { commit: { verification: { verified: false } } })]),
    "someone else's signature": (a) => (a.comparison.commits = [commit("s", { committer: { login: "ann" } })]),
    "another file": (a) => a.comparison.files.push(modified("worker/src/lib.rs")),
    "a workflow": (a) => a.comparison.files.push(modified(".github/workflows/ci.yml")),
    "a new lock file": (a) => a.comparison.files.push({ filename: "new/Cargo.lock", status: "added" }),
    "no lock file": (a) => a.comparison.files.pop(),
    "a diff GitHub left out": (a) => delete a.comparison.files[0].patch,
    "no status": (a) => a.statuses.pop(),
    "an older green status": (a) => a.statuses.unshift(status("Checks passed", "pending")),
    "a red status": (a) => (a.statuses[1].state = "failure"),
    "a lock file main changed since": (a) => a.onMain.push("Cargo.lock"),
    "code main changed since": (a) => a.onMain.push("registry/apps/a.toml", "crates/core/src/lib.rs"),
    "more changes on main than GitHub lists": (a) => (a.onMain = Array(300).fill("registry/apps/a.toml")),
    "a workflow nothing can start on main": (a) => (a.rules = new Map([workflow("ci", cargo("push"))])),
    "a status from a person": (a) => (a.statuses[0] = status("Checks passed", "success", "ann")),
  };
  for (const [name, change] of Object.entries(changes)) assert.equal(typeof why(change), "string", name);
});

test("the commit message comes from the versions, not from the title", () => {
  const update = (name) => ({ name, from: "1.0.0", to: "1.0.1" });
  assert.deepEqual(message(4, [update("b"), update("a"), update("a")]), {
    subject: "chore(deps): update a, b (#4)",
    body: "- a 1.0.0 -> 1.0.1\n- b 1.0.0 -> 1.0.1",
  });
  assert.equal(message(4, ["a", "b", "c", "d"].map(update)).subject, "chore(deps): update 4 crates (#4)");
});

test("starts what a push would have started", () => {
  const rules = new Map([
    workflow("a", '  push:\n    branches: [main]\n    paths: ["**/Cargo.lock"]\n  workflow_dispatch:'),
    workflow("b", '  push:\n    branches: [main]\n    paths: ["**/Cargo.lock"]'),
    workflow("c", '  push:\n    branches: [main]\n    paths: ["site/**"]\n  workflow_dispatch:'),
    workflow("d", '  push:\n    tags: ["v*"]\n  workflow_dispatch:'),
  ]);
  assert.deepEqual(toStart(rules, ["Cargo.lock"]), { start: ["a.yml"], cannot: ["b"] });
});

test("picks one pull request and names its exact commit", async () => {
  const outputs = {};
  const compared = [];
  const answer = (data) => async () => ({ data });
  const { pull, comparison, statuses } = good();
  const person = { ...pull, number: 2, user: { login: "ann", id: 2 } };
  const content = ({ ref }) => lock(crate("zip", ref === "b" ? "9.9.0" : "9.10.0"), ours);
  const github = {
    paginate: async (call, args) => (await call(args)).data,
    rest: {
      pulls: { list: answer([person, pull, { ...pull, number: 3 }]), get: async ({ pull_number }) => ({ data: { ...pull, number: pull_number } }), listReviews: answer([]) },
      repos: {
        compareCommitsWithBasehead: async ({ basehead }) => {
          compared.push(basehead);
          return { data: basehead === "b...main" ? { files: [{ filename: "registry/apps/a.toml" }] } : { ...comparison, behind_by: 1 } };
        },
        listCommitStatusesForRef: answer(statuses),
        getContent: async (args) => ({ data: { encoding: "base64", content: Buffer.from(content(args)).toString("base64") } }),
      },
    },
  };
  const core = { info() {}, warning() {}, setOutput: (name, value) => (outputs[name] = value) };
  await run({ github, context: { repo: { owner: "o", repo: "r" } }, core, rules });
  assert.deepEqual(compared, ["main...s", "b...main"]);
  assert.equal(outputs.number, 1);
  assert.equal(outputs.start, "ci.yml");
  assert.equal(outputs.sha, "s");
  assert.equal(outputs.subject, "chore(deps): update zip (#1)");
});
