const test = require("node:test");
const assert = require("node:assert/strict");
const { parse, readAll, matchesPaths, starts } = require("./workflows.cjs");

const rules = readAll();
const startedBy = (...files) =>
  [...rules.values()].filter((w) => starts(w.on.pull_request, { files, branch: "main" })).map((w) => w.name);

test("reads a workflow's triggers", () => {
  const { name, on } = parse(`name: "A #1" # first
on:
  # Why.
  push:
    branches: [main, 'v*'] # both
    paths:
      - "**"
      - "!docs/**"
  schedule:
    - cron: "1 * * * *"
  workflow_dispatch:
jobs:
  a:
`);
  assert.equal(name, "A #1");
  assert.deepEqual(on.push, { branches: ["main", "v*"], paths: ["**", "!docs/**"] });
  assert.deepEqual(on.workflow_dispatch, {});
});

test("refuses what it cannot read", () => {
  assert.throws(() => parse("name: a\non: push\n"));
  assert.throws(() => parse("name: a\non:\n  push:\n    paths: [a,\n      b]\n"));
  assert.throws(() => matchesPaths(["a?"], ["a"]));
  assert.throws(() => starts({ "paths-ignore": ["a"] }, { files: ["b"], branch: "main" }));
});

test("reads the path rules of every workflow in the repository", () => {
  for (const { on } of rules.values()) {
    for (const trigger of [on.pull_request, on.push?.branches && on.push]) {
      assert.equal(typeof starts(trigger, { files: ["README.md"], branch: "main" }), "boolean");
    }
  }
});

test("the last pattern that matches a file decides", () => {
  assert.equal(matchesPaths(["**", "!site/**", "site/a.sh"], ["site/a.sh"]), true);
  assert.equal(matchesPaths(["**", "!site/**", "site/a.sh"], ["site/b.sh"]), false);
  assert.equal(matchesPaths(["!**.md", "**"], ["a.md"]), true);
  assert.equal(matchesPaths(["**/Cargo.lock"], ["Cargo.lock"]), true);
  assert.equal(matchesPaths(["crates/*/Cargo.toml"], ["crates/a/b/Cargo.toml"]), false);
  assert.equal(matchesPaths(["a.b"], ["aXb"]), false);
});

test("an app starts the Registry workflow, and code starts CI", () => {
  assert.deepEqual(startedBy("registry/apps/a.toml"), ["Registry"]);
  assert.ok(startedBy("crates/rustyard/src/main.rs").includes("CI"));
  assert.ok(startedBy("registry/apps/a.toml", "crates/rustyard/src/main.rs").includes("CI"));
  assert.ok(!startedBy("docs/FAQ.md").includes("CI"));
});
