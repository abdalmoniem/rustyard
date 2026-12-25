const test = require("node:test");
const assert = require("node:assert/strict");
const { plain, render, run } = require("./summary.cjs");
const { READY, OWN_CHECKS } = require("./turn.cjs");

const MAINTAINER = "waiting on maintainer";
const GREEN = { malware: "SUCCESS", passed: "SUCCESS" };
const item = (number, changes) => ({ number, title: `t${number}`, url: `https://github.com/o/r/pull/${number}`, ...changes });
const waits = (number, changes, why = READY) => ({
  pr: { ...item(number), sha: `s${number}`, labeled: [], comments: [], pushedAt: "2026-01-02T00:00:00Z", ...GREEN, ...changes },
  next: { label: MAINTAINER, why },
});
const NOTHING = { turns: [], waiting: new Set(), alerts: [], failing: [], suggestions: [] };
const section = (changes, title) => {
  const parts = render({ ...NOTHING, ...changes }).split("\n### ");
  return parts.find((part) => part.startsWith(`${title} (`));
};
const report = (...rows) => ({ bot: true, url: "https://github.com/o/r/pull/1#c", body: ["<!-- rustyard-review -->", ...rows].join("\n") });

test("ready to merge needs both statuses green", () => {
  assert.match(section({ turns: [waits(1)] }, "Ready to merge"), /#1\]/);
  for (const changes of [{ malware: "PENDING" }, { passed: undefined }, { passed: "FAILURE" }]) {
    assert.match(section({ turns: [waits(1, changes)] }, "Ready to merge"), /\(0\)/);
    assert.match(section({ turns: [waits(1, changes)] }, "Needs a decision"), /#1\].*is not green/);
  }
});

test("a pull request that changes its own checks needs a decision until a maintainer accepts it", () => {
  const own = { turns: [waits(1, { passedWhy: OWN_CHECKS })] };
  assert.match(section(own, "Ready to merge"), /\(0\)/);
  assert.match(section(own, "Needs a decision"), /#1\].*: it changes the workflows that check it/);
  assert.match(section({ turns: [waits(1, { passedWhy: "All checks passed. A maintainer accepted this commit" })] }, "Ready to merge"), /#1\]/);
  const stopped = { turns: [waits(1, { passed: "PENDING", passedWhy: "A maintainer must accept this commit: @x" })] };
  assert.match(section(stopped, "Needs a decision"), /is not green: `A maintainer must accept this commit: @x`/);
});

test("a decision names the checks and links the report, without its text", () => {
  const comments = [report("| VirusTotal | 👀 Only @evil flags it |", "| Secret text | ❌ x |", "| `a.exe` | 👀 y |")];
  const text = section({ turns: [waits(1, { comments, malware: "PENDING" })] }, "Needs a decision");
  assert.match(text, /New app check: VirusTotal \(\[report\]\(https:\/\/redirect\.github\.com\/o\/r\/pull\/1#c\)\)/);
  assert.doesNotMatch(text, /evil|Secret|a\.exe/);
});

test("what waits on the author, is blocked or still runs is left out", () => {
  const { pr } = waits(1);
  for (const next of [{ label: "waiting on author", why: "x" }, { label: "blocked", why: "x" }, null]) {
    assert.doesNotMatch(render({ ...NOTHING, turns: [{ pr, next }] }), /#1\]/);
  }
});

test("a run that waits for approval is listed once, not as ready or as a decision", () => {
  const text = render({ ...NOTHING, turns: [waits(1, { passed: "PENDING" })], waiting: new Set(["s1", "other"]) });
  assert.match(text, /Ready to merge \(0\)[\s\S]*Needs a decision \(0\)[\s\S]*Waiting for run approval \(1\)/);
});

test("a suggestion counts until an open pull request mentions it", () => {
  const issue = (closing, mentions) => ({
    ...item(5),
    closedByPullRequestsReferences: { nodes: closing.map((state) => ({ state })) },
    timelineItems: { nodes: mentions.map((source) => ({ source })) },
  });
  const listed = (...args) => section({ suggestions: [issue(...args)] }, "App suggestions without a pull request").includes("#5");
  assert.equal(listed([], []), true);
  assert.equal(listed(["CLOSED"], [{}, { state: "MERGED" }]), true);
  assert.equal(listed(["OPEN"], []), false);
  assert.equal(listed([], [{ state: "OPEN" }]), false);
});

test("the oldest comes first, by when it got the label", () => {
  const labeled = [{ name: MAINTAINER, at: "2026-01-01T00:00:00Z" }];
  const text = section({ turns: [waits(1), waits(2, { labeled })] }, "Waiting longest on a maintainer");
  assert.ok(text.indexOf("#2]") < text.indexOf("#1]"));
  assert.match(text, /since 2026-01-01/);
});

test("a title cannot add a link, a mention, a line or formatting", () => {
  assert.equal(plain("a` @you\n- [x](http://e)\u202e <b>"), "`a' @you - [x](http://e) <b>`");
  assert.equal(plain("\u200b "), "`(no title)`");
  assert.ok(plain("x".repeat(500)).length < 110);
  const text = render({ ...NOTHING, alerts: [item(1, { title: "@you\n### Ready to merge (9)" })] });
  assert.equal(text.match(/^### Ready to merge/gm).length, 1);
});

test("the page is written only when it changed, and made once", async () => {
  const writes = [];
  const world = (pages) => ({
    graphql: async () => ({
      repository: { alerts: { nodes: [] }, failing: { nodes: [] }, suggestions: { nodes: [] }, pages: { nodes: pages } },
    }),
    paginate: async () => [],
    rest: {
      actions: {},
      issues: {
        create: async (args) => (writes.push(["create", args]), { data: { number: 7 } }),
        update: async (args) => writes.push(["update", args]),
      },
    },
  });
  const go = (pages) => run({ github: world(pages), context: { repo: { owner: "o", repo: "r" } }, core: { info() {} }, turns: [] });
  await go([{ number: 1, title: "Registry alert: a", body: "" }]);
  const [[made, { title, body }]] = writes;
  assert.deepEqual([made, title], ["create", "Maintainer summary"]);
  await go([{ number: 7, title, body: body.replaceAll("\n", "\r\n") }]);
  assert.equal(writes.length, 1);
  await go([{ number: 7, title, body: "old" }]);
  assert.deepEqual(writes[1], ["update", { owner: "o", repo: "r", issue_number: 7, body }]);
});
