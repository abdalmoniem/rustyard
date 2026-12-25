# CI tools

The programs GitHub Actions runs to check and publish the registry. Maintainers can run them too.

## rustyard-registry

Registry maintenance tool, run by GitHub Actions (and by maintainers).

### `validate`

```
rustyard-registry validate <registry-dir>
```

Offline checks: every manifest parses and validates, ids match file names, no duplicate applications, incumbents are well-formed.

### `build`

```
rustyard-registry build <registry-dir> <out.json> [previous.json] [--full] [--releases] [--sample N] [--compat compat.json]
```

Everything `validate` does, plus for each application: confirm the repository exists and is mainly Rust, fetch its metadata and newest release that is not blocked, check that release-asset matching is unambiguous on every target platform, and write the compact index clients download. Applications whose manifest is the same in `previous.json` are taken from there, which saves GitHub's hourly request limit; `--full` looks them all up, `--releases` those with a release `previous.json` does not offer yet (one request for 50 of them), and `--sample N` also looks up N applications spread evenly over the registry, so a change to the lookup code meets real releases without the cost of a full build. Every application looked up is compared with `previous.json`: one whose repository was re-created or changed owner, or whose release files were replaced, stays at its previous entry. The exception is a rolling tag a maintainer accepted, published again by its workflow (see `rolling`). Those holds go to `alerts.md` next to `out.json`; warnings only to the log. Applications that are not established (see `policy::established`) are marked as new projects, and the file each platform installs is checked for a GitHub build attestation; files seen before keep the answer they had. Every application gets the Verified build badge when its downloaded files came from GitHub Actions in its repository (see `verified`). An application that cannot be looked up keeps its previous entry, with an alert, unless many fail at once.

With `--compat compat.json`, the compatibility tests there that describe each offered release go into the index (see `compat`); without it, tests already in the index are kept while they still describe the offered release.

### `check`

```
rustyard-registry check <registry-dir> [<id>...]
```

Everything `validate` does, plus the online checks of `build` for the named applications only. Writes nothing. Pull requests use it so a new manifest costs a few API requests instead of a full rebuild.

### `partials`

```
rustyard-registry partials <base-dir> <registry-dir> [<id>...]
```

For the named applications, every partial alternative that differs from `<base-dir>` must have `notes`, `compared_on` and `checked`. Pull requests run it with the base branch's registry. Offline.

### `suggest`

```
rustyard-registry suggest <registry-dir> <index.json> [<id>...] [--write | --ignore-claims]
```

Drafts claims for the named applications, or every one in the index, from the README on their default branch, when it is Markdown, and their GitHub topics (see `suggest`), and prints them as TOML with the heading each sentence is under. Features an application already has a claim for get no draft. `--write` adds the drafts to the end of `claims/<id>.toml` and writes nothing for an application whose file would then fail the checks. `--ignore-claims` drafts every feature as if there were no claims yet, to compare drafts with them; it cannot write.

### `quotes`

```
rustyard-registry quotes <registry-dir> [<id>...]
```

Fetches the evidence of every claim with a quote and checks that the quote is on the page, or for an upstream claim on the repository itself, that it is one of its topics or in its description. A page is read as HTML when it starts as one or its link is not a Markdown file. A missing quote or a page that is gone (HTTP 404 or 410) fails the check; pages that cannot be fetched for another reason are listed apart and do not.

### `attach`

```
rustyard-registry attach <registry-dir> <index.json> <out.json>
```

Writes `index.json` with the registry's features and claims in place of its own. Offline. CI uses it to test feature search on the bundled index, which has none.

### `incumbents-added`

```
rustyard-registry incumbents-added <base.toml> <head.toml> <app.toml>...
```

Passes when `incumbents.toml` only gains programs that a submitted app names in `alternatives_to`.

### `submitted`

```
rustyard-registry submitted <pull-request> <base-branch> <base-commit> <head-commit> <manifests-dir> <other-files.txt>
```

Sorts the files a pull request changes. Writes the manifests it adds or changes to `<manifests-dir>` and the names of the files a maintainer has to read to `<other-files.txt>`, and prints how many apps it touches as workflow outputs. Fails when GitHub's list is empty, broken or shorter than the pull request, when the pull request moved on from `<head-commit>` or goes into another branch than `<base-branch>`, or when a path below `registry/apps/` is not a manifest. Run it in a clone of the repository, with `gh` signed in.

### `same-release`

```
rustyard-registry same-release <registry-dir> <comment.md> <manifest.toml>...
```

Compares the release each manifest resolves to now with the tag, commit and file hashes the New app check recorded in its comment. Fails when one differs or was not recorded.

### `outdated`

```
rustyard-registry outdated <registry-dir> <comment.md> <manifest.toml>...
```

Makes the same comparison for the apps the comment recorded, and prints `outdated=true` when one is known to have another release, commit or files, and `outdated=false` when none has. Fails when it cannot tell. It also prints `recheck=` with a line for the comment that names the releases a check was started for, or nothing after the `=` when the comment already names each one that changed.

### `fits-main`

```
rustyard-registry fits-main <pull-request>
```

Lays a pull request's changes over the current main's registry and validates the result. Run it in a clone of the repository, with `gh` signed in.

### `objections`

```
rustyard-registry objections <pull-request> <head-commit>
```

Fails, and says why, when a pull request must not merge without a maintainer: it is closed or a draft, has a newer commit than `<head-commit>`, does not go into `main`, has the label `hold`, `blocked` or `waiting on author`, a person ever added `waiting on author`, a person took the `merge` label off, or a review asks for changes. Needs `gh` signed in.

### `published-file`

```
rustyard-registry published-file <name> <out>
```

Downloads a file of the `registry` release, and tries again when GitHub does not answer.

Set GITHUB_TOKEN to avoid the anonymous API rate limit.

## rustyard-compat

Compatibility tests, run by the Compat workflow on a machine of each platform (see `rustyard_core::compat`).

### `due`

```
rustyard-compat due <index.json> <compat.json>
```

Print, as a JSON array, the keys of the platforms (`linux-x86_64`) with at least one application due a test.

### `test`

```
rustyard-compat test <index.json> <compat.json> <out.json> [--minutes N] [--only id,id]
```

On this machine, install every application due a test here, most starred first, the way `rustyard install` would but into a folder of its own, and start each program it placed once. Write the reports to `out.json` after each application, and before it a failed report that the test did not finish, which stands if the machine stops. Stops starting new applications after `--minutes` (default 45). This runs other people's programs: run it only on a throwaway machine with no secrets.

### `merge`

```
rustyard-compat merge <index.json> <compat.json> <out.json> <platform>=<results.json>...
```

Take from each results file the reports for its platform about applications that were due there, and write the merged results to `out.json`. Lists the failures in `failures.md` next to `out.json`. Prints how many reports were taken.

### `published-file`

```
rustyard-compat published-file <name> <out>
```

Downloads a file of the `registry` release, and tries again when GitHub does not answer.

`compat.json` may be missing: nothing has been tested yet.

## app-check

The New app check's look at a submitted app's source, at the release tag Rustyard would install. Each command is its own job, so that the one with the Anthropic key touches nothing of the app but text already collected:

- `kept-reviews` fetches the source reviews earlier runs kept.
- `clone` fetches each app's source at its release tag, and leaves none when the tag no longer names the commit in `review.json`.
- `crates` lists the crates its programs were built with.
- `sandbox` runs each app's Linux programs, cut off from everything.
- `collect` picks the files Claude reads.
- `inspect` runs the free checks: cargo-deny, the fixed rules and the build.
- `source` has Claude read what `collect` picked, once no other check of the pull request has failed or waits. With `SOURCE_REVIEWS` set to a folder, it keeps each review Claude finishes there and reuses it for the same release instead of paying for it again.

All read the apps from the `review` job's `review.json` (`source` from the one `rustyard-registry before-source` adds the free checks to) and find each one's clone in `<src-root>/<id>`. `inspect` and `source` write one part per app and check for the `verdict` job. Only `sandbox` runs any of the app's code.
