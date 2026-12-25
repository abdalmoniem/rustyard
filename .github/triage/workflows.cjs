const fs = require("node:fs");
const path = require("node:path");

const FOLDER = path.join(__dirname, "../workflows");

const indent = (line) => line.length - line.trimStart().length;

function scalar(text) {
  if (text.startsWith('"')) return JSON.parse(text.match(/^"(?:[^"\\]|\\.)*"/)[0]);
  if (text.startsWith("'")) return text.match(/^'((?:[^']|'')*)'/)[1].replaceAll("''", "'");
  return text.replace(/\s+#.*$/, "");
}

function flowList(text) {
  const list = text.match(/^\[(.*)\](?:\s+#.*)?$/);
  if (!list) throw new Error(`a list must be on one line: ${text}`);
  return (list[1].match(/"[^"]*"|'[^']*'|[^,\s][^,]*/g) ?? []).map((item) => scalar(item.trim()));
}

function block(lines) {
  if (lines.length === 0) return {};
  const depth = indent(lines[0]);
  if (lines[0].trimStart().startsWith("- ")) {
    return lines.filter((l) => indent(l) === depth).map((l) => scalar(l.trim().slice(2).trim()));
  }
  const map = {};
  for (let i = 0; i < lines.length; ) {
    const entry = lines[i].trim().match(/^([\w-]+):(?:\s+(.*))?$/);
    if (!entry || indent(lines[i]) !== depth) throw new Error(`cannot read: ${lines[i].trim()}`);
    const next = lines.findIndex((l, n) => n > i && indent(l) <= depth);
    const end = next === -1 ? lines.length : next;
    const value = (entry[2] ?? "").replace(/^#.*$/, "");
    if (value.startsWith("[")) map[entry[1]] = flowList(value);
    else map[entry[1]] = value ? scalar(value) : block(lines.slice(i + 1, end));
    i = end;
  }
  return map;
}

/** A workflow file's name and its `on:` section. Throws on YAML it does not know. */
function parse(text) {
  const lines = text.split(/\r?\n/).filter((l) => l.trim() && !l.trimStart().startsWith("#"));
  const start = lines.findIndex((l) => /^on:\s*(#.*)?$/.test(l));
  const name = lines.find((l) => l.startsWith("name: "));
  if (start === -1 || !name) throw new Error("no `name:` or no `on:` section");
  const next = lines.findIndex((l, n) => n > start && indent(l) === 0);
  const section = lines.slice(start + 1, next === -1 ? lines.length : next);
  return { name: scalar(name.slice("name: ".length).trim()), on: block(section) };
}

/** Every workflow of this checkout, by its path in the repository. */
function readAll(folder = FOLDER) {
  const files = fs.readdirSync(folder).filter((f) => /\.ya?ml$/.test(f));
  return new Map(
    files.map((file) => {
      try {
        return [`.github/workflows/${file}`, parse(fs.readFileSync(path.join(folder, file), "utf8"))];
      } catch (e) {
        throw new Error(`${file}: ${e.message}`);
      }
    }),
  );
}

function glob(pattern) {
  if (/[?+[\]\\]/.test(pattern)) throw new Error(`cannot read the pattern ${pattern}`);
  const source = pattern.replace(/\*\*\/|\*\*|\*|[.^${}()|]/g, (part) => {
    if (part === "**/") return "(?:.*/)?";
    if (part === "**") return ".*";
    return part === "*" ? "[^/]*" : `\\${part}`;
  });
  return new RegExp(`^${source}$`);
}

/** GitHub's rule for `paths:`: the last pattern that matches a file decides. */
function matchesPaths(patterns, files) {
  const rules = patterns.map((p) => ({ wanted: !p.startsWith("!"), path: glob(p.replace(/^!/, "")) }));
  return files.some((file) => rules.findLast((rule) => rule.path.test(file))?.wanted ?? false);
}

/** Whether a trigger (`push` or `pull_request`) starts for each new commit with these files. */
function starts(trigger, { files, branch }) {
  if (!trigger) return false;
  const { paths, branches, types, ...others } = trigger;
  if (Object.keys(others).length > 0) throw new Error(`cannot read ${Object.keys(others).join(", ")}`);
  if (types && !["opened", "synchronize"].every((t) => types.includes(t))) return false;
  if (branches && !branches.some((b) => glob(b).test(branch))) return false;
  return !paths || matchesPaths(paths, files);
}

module.exports = { parse, readAll, matchesPaths, starts };
