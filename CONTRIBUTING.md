# Contributing

Rustyard grows through the people who add apps to it. Thank you for helping.

| I want to | Go to |
| --- | --- |
| Add an app | [Add an app](#add-an-app) |
| Suggest an app without writing a file | [Open an app suggestion](https://github.com/rustyardorg/rustyard/issues/new?template=app-suggestion.yml) |
| Say what an app can do | [Say what an app can do](#say-what-an-app-can-do) |
| Look up a manifest field | [Manifest reference](#manifest-reference) |
| Change Rustyard's code | [Work on Rustyard](#work-on-rustyard) |
| See what I earn for it | [Crew levels and stamps](#crew-levels-and-stamps) |
| Pull a bad release (maintainers) | [Maintainers](#maintainers) |

## Add an app

Any open-source app where Rust is the main language, or the second largest, can be listed. Yours or one you like.

1. **Create `registry/apps/<id>.toml`.** The file name is the app's id: lowercase letters, digits, `-`, `_` or `.`.

   ```toml
   name = "ripgrep"
   repository = "https://github.com/BurntSushi/ripgrep"
   alternatives_to = ["grep", "ag", "ack"]
   category = "terminal"
   ```

   That is all most apps need. Description, license, stars, releases and download files come from GitHub.

2. **Open a pull request.** CI [checks the app](#how-a-new-app-is-checked) and comments with what Rustyard installs on each platform and what each check found. Read it: that is what people will get.

When every other check is clear, Claude reads the source, and then a maintainer looks at the pull request and merges it. If you make the app (you own its repository, are a public member of the organisation that does, or uploaded its release files) and a check needs work, the comment mentions you with what would help it pass. When a check cannot decide, a maintainer looks. Once merged, the app is on [rustyard.store](https://rustyard.store) and in the app, with a **★ Star on GitHub** button on its page. The page also has a **Listed on Rustyard** badge to copy into the app's README.

If the repository has a [funding file](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/displaying-a-sponsor-button-in-your-repository) (`.github/FUNDING.yml`, `FUNDING.yml` or `docs/FUNDING.yml`, else the one in the owner's `.github` repository), the app's page also gets a **Support** box linking to those pages. The money goes straight to the project; Rustyard never handles it. The links come only from that file, which the project's makers control, so a manifest cannot add or change them. Custom links must be https.

To run CI's check yourself first:

```
GITHUB_TOKEN=... cargo run -p rustyard-core --bin rustyard-registry -- check registry <id>
```

### What CI rejects

- Unknown fields. A manifest is data only, with no way to run scripts or commands.
- A repository with no license. A license GitHub does not recognise is checked by the reviewer.
- Rust under 30% of the code, or not the largest or second-largest language.
- An app that is already listed, under the same repository or a name that differs only in case.
- More than one release file that could match a platform. Fix it with an [`asset_pattern`](#platform-overrides).
- No way to install it on any platform.

### New projects

A repository is **established** when it has 1,000+ stars, or 100+ stars and is at least 6 months old. Every other app is a **New project**:

- CI scans its files on VirusTotal when it is submitted, so you don't have to. A file several engines flag is not listed. A file only Microsoft Defender flags goes to a maintainer, because one engine alone is often wrong.
- An established app is scanned too when GitHub Actions did not make its files, when it is not known which commit they were built from, or when the repository or its first release is less than 6 months old.
- Later releases are not scanned on VirusTotal.
- Each later release is compared with the one before: if its files were made less verifiably (a person uploaded them where GitHub Actions did before, or GitHub stopped attesting them), Rustyard keeps offering the previous release until a maintainer accepts it.
- Rustyard labels it New project. Before installing, it shows people its stars, age, publisher, when the release came out if that was this week, and a link to the file on VirusTotal.
- The label goes away once the repository is established.

### Verified build

Rustyard shows a **Verified build** badge on an app whose every downloaded file came from GitHub Actions in its own repository: GitHub attests the file's build, or GitHub Actions uploaded it from a tag on the default branch. The registry checks each new release, so the badge follows the release Rustyard offers. An app without it is still listed, labelled **Unverified build**: nothing shows its files were built from the source the checks read. A repository with at least 10,000 stars that is more than a year old is labelled **Large repo** instead: so many people use it that a bad release would be noticed quickly. Both labels show on the app's page only. App lists show just the Verified build badge, and the front page's popular picks show none of the three. For Unverified build, **Open issue** on the app's page in Rustyard and on rustyard.store opens a GitHub issue in the app's repository, filled in with what the label means and how to clear it. Vulnerable dependencies has the same.

To get it, build your release files in GitHub Actions and attest them with [`actions/attest-build-provenance`](https://github.com/actions/attest-build-provenance). Rustyard then also tells people the file was built by GitHub Actions in your repository.

### Vulnerable dependencies

The registry reads each release's `Cargo.lock` and compares it with the [RustSec advisory database](https://rustsec.org). Rustyard labels the app **Vulnerable dependencies** when the release uses a crate with a serious vulnerability (one reachable over the network that can expose or change data) when the advisory and a fixed version of the crate both came out at least 3 months before the release. Most apps use some crate with a recent advisory, so newer ones are left out: the label is for a project that had time to update and did not. Only crates the app's own package depends on count, not those of other packages in the same workspace, such as a server or a test tool. Update the crates and make a new release to remove it.

### How a new app is checked

A pull request that adds an app, points one at another repository, or changes which files a listed app downloads (its `[install]` sections) or which packages it names (`[packages]`), gets these checks. Everything in `registry/apps/` must be a manifest named `<id>.toml`, and a pull request whose changed files GitHub does not list in full is not passed. Each one passes (✅), waits (⏳), needs a maintainer (👀) or fails (❌). Four things can stop it: VirusTotal, the source review, the package names and the source commit. For the last two, and for files the source review did not read, a maintainer looks and can accept them. The other checks inform and do not stop the listing. What they find is noted (⚠️): red flags, crates from outside crates.io that nothing compared, what a program does in the sandbox, a crate with a serious known vulnerability, and weaknesses the source review mentions. What could not be confirmed shows ➖: where the app comes from (Provenance, Publisher), whether its programs match the source (Build match), a sandbox with no Linux program to run, and an app VirusTotal was not asked about. The comment names the release and commit that were checked. Without a passing Provenance check the app is labelled [Unverified build](#verified-build). Other advisories and yanked crates are not reported.

| Check | What it looks at | Passes when |
| --- | --- | --- |
| Provenance | Where each release file came from | GitHub attests the build, or GitHub Actions uploaded the file from a tag on the default branch |
| Source commit | The commit GitHub names for each release file: in its attestation, or by the GitHub Actions run that uploaded it | It is the commit the other checks read. Another commit needs a maintainer (👀). When GitHub does not say, it shows ➖. Files uploaded by hand have no row |
| Publisher | The account that owns the repository (new projects, and repositories whose first release is less than 6 months old) | The account is at least 90 days old and has a track record: 10+ followers, or another repository of its own (not a fork) at least 90 days old |
| Packages | The package names in `[packages]` and `[install]`, looked up at crates.io, Homebrew, winget, Scoop (Main and Extras), Flathub, Arch, Fedora and Debian | Each package's public data links to the app's repository or its homepage. A crate's owner must also own the repository or show membership of the organization that does. A formula or cask from someone's own Homebrew tap passes when the tap belongs to the repository's owner and every download is in the repository. Any other name needs a maintainer (👀), and so does one that could not be looked up |
| VirusTotal | Each file, for [new projects](#new-projects) and the established apps named there. Other apps show ➖ and "Not scanned" | No engine flags it, or at most two engines other than Microsoft Defender. Defender alone needs a maintainer, and so does an app with an unresolved entry in the [flagged files](#flagged-files) |
| Dependencies | `cargo-deny` on the source at the release tag, and each crate the app builds from a copy in its repository (`[patch]`, `[replace]` or `.cargo/config.toml`), compared with the crates.io release it says it is | Every crate is from crates.io or a copy of a crates.io release, and the source review reads what each copy changes. Anything else, and serious known vulnerabilities (reachable over the network, with high impact on the data the app handles), are noted (⚠️) |
| Red flags | Fixed rules over the source: credential stores named in code that sends data out, request catchers (webhook.site and the like), build scripts or macros that reach the network or start a shell, scripts that run what they decode, long base64 or hex blobs | None of them matches, and every file was read. A match, a file over 2 MB or one that is not text is noted (⚠️) |
| Build match | The crate paths compiled into each downloaded program, read without running it | Every crate is in the source's `Cargo.lock`, so the programs were built from what the other checks read. When it cannot tell, or a crate is missing, it shows ➖ and the app is listed as an Unverified build |
| Source review | Once no other check has failed or waits, Claude reads the source at the release tag for signs of malware: build scripts, macros, install scripts, release workflows, code that uses the network, other programs or files, what each copied crate changes, the scripts and front-end code the app ships, code in C, C++, Objective-C, Swift, Go, Java and other compiled languages, and any file Rust code includes as source | Nothing looks like malware. Weaknesses, risky features and ordinary files it could not read are noted (⚠️). Suspicious code needs a maintainer (👀), and so do important files it could not read, which the comment names: build files, scripts, changed crates, macros, risky code (also in tests), Git submodules, programs kept in the repository, and source files that name one that is not there. Clear malware fails (❌) |
| Sandbox run | The Linux x86-64 programs, run with `--help`, `--version` and no arguments, with no network and fake credentials (SSH keys, cloud and browser logins, wallets) in the home folder. It names each address a program tries to reach and each host name it looks up, and keeps the traces as the run's `sandbox-traces` artifact for 7 days | No network, no other programs, no startup files, and the fake credentials stay untouched. Anything else is noted (⚠️). With no Linux x86-64 program, or none that starts, it shows ➖ |

The checks read the source and download the files; none of them builds your code, and only the sandbox runs it. A pull request that only adds apps, with every check passed, ⚠️ or ➖, is ready for a maintainer to merge. It may also add the programs those apps replace to `registry/incumbents.toml`. One that changes a listed app, or changes or removes a program already in `incumbents.toml`, always waits for a maintainer.

When you publish a new release while the pull request is open, it is checked again on its own, usually within a few hours, also when the last check failed. That happens once for each release. If you replace the files of a release instead, ask a maintainer to run the check again.

### Releases

Rustyard offers your latest stable release, the one GitHub marks as Latest, within a day of publishing it. Pre-releases and drafts are never offered.

## Say what an app can do

App pages on the site, in the app and in the API show what an app can do, such as GPU rendering or Vim keybindings, with the project's own words as proof. Search uses the same data: words that name a feature rank apps known to have it higher, and `rustyard search --need` lists only those apps.

- The features are listed in [`registry/features.toml`](registry/features.toml).
- What one app has goes in `registry/claims/<id>.toml`, where `<id>` is the app's id.

### Write a claim

```toml
[gitignore-aware]
state = "yes"
source = "extracted"
evidence = "https://github.com/BurntSushi/ripgrep/blob/3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f/README.md"
quote = "By default, ripgrep will respect gitignore rules and automatically skip hidden files/directories and binary files."
```

| Field | What to write |
| --- | --- |
| `state` | `yes`, `partial`, `plugin` (with a plugin for the app), `planned` or `no` |
| `source` | `extracted` for words read from the project's pages, by you or by an AI. `author` when you make the app. `upstream` for the project's own metadata, such as its GitHub topics or description. `maintainer` is for Rustyard's maintainers |
| `evidence` | An https page in the app's GitHub repository, or on a site listed in `sites`, at most 300 characters. Link to a commit rather than a branch, so the page still says the same later |
| `quote` | The words on that page, word for word, on one line of at most 240 characters. Needed unless `source = "maintainer"` |
| `checked` | The day a person opened the page and agreed, as `YYYY-MM-DD`. Leave it out otherwise |
| `note` | Optional: one plain line of at most 240 characters |
| `os` | Optional: the systems it holds on when not all (`windows`, `macos`, `linux`) |
| `sites` | Optional, at the top of the file: the project's own sites that evidence may be on, such as `sites = ["https://wezterm.org"]`. Each is `https://` and a host with no path. Shared code hosts such as `https://github.com` are not the project's own site |

Rules:

- **Quote exactly.** Copy the words from the page; don't reword them, and don't quote another project or a review.
- **Match the description.** The quote must say the app has the feature as its `description` in `features.toml` defines it, not something close to it.
- **Unknown is never "no".** Leave a feature out when you don't know. A `no` needs a quote where the project says so.
- **Partial, not yes,** for a feature that is experimental, off until you turn it on, or reached only through a separate program (add a `note`). `plugin` is only for plugins the app itself loads.
- **AI-drafted claims are welcome** when every quote is exact. Every claim says "not checked" until a person opens its page and sets `checked`.

### Draft claims from a README

The registry tool can draft claims for you. It uses no AI: it looks for sentences in the app's README and GitHub topics that name a feature the way search reads them. It needs an index for the list of apps:

```
curl -sO https://rustyard.store/api/v1/index.json
GITHUB_TOKEN=... cargo run -q -p rustyard-core --bin rustyard-registry -- suggest registry index.json <id>...
```

- It prints drafts as TOML, each with the heading its sentence is under. With no ids, it drafts for every app.
- `--write` adds them to the end of `registry/claims/<id>.toml` without touching what is there, and writes nothing if the file would then fail the checks.
- A draft is only `yes`, or `planned` for unchecked tasks (`- [ ]`) and roadmap sentences. It never drafts `no`, `partial` or `plugin`.
- It skips features the app already has a claim for; sentences that say the app lacks or dropped a feature, or gets it from a plugin; experimental and paid features; sections about limits, comparisons and installing; code; READMEs that are not Markdown; and topics that don't say what the app does.

**Drafts are a start, not claims.** About 3 in 10 use a feature's word in another sense, such as Markdown export for Markdown support. Open the page, read each sentence, fix the state and delete what is wrong before you commit.

### Check the quotes

```
cargo run -q -p rustyard-core --bin rustyard-registry -- quotes registry [<id>...]
```

- It fetches each evidence page and looks for the quote, word for word, in the text a reader sees: no tags, images, link targets or Markdown marks.
- It fails when a quote is not on its page, or the page is gone. A page it cannot fetch for another reason is listed apart and does not fail the check.
- An `upstream` claim whose evidence is the repository itself (`https://github.com/<owner>/<repo>`) must quote one of its topics or words from its GitHub description.

### Add a feature

Add a `[[feature]]` to `registry/features.toml`:

```toml
[[feature]]
id = "session-restore"
name = "Session restore"
aliases = ["restore session", "reopen last session"]   # other words people search for
applies_to = ["development", "productivity", "terminal"]   # leave it out for all categories
description = "Reopens the windows, tabs and files you had open when you last quit."
```

- `applies_to` lists categories from `data`, `development`, `games`, `productivity`, `server`, `social`, `system` and `terminal`.
- `description` is one plain line of at most 240 characters.
- Name a feature by what it is, not what it lacks ("Telemetry-free", not "No telemetry"), so "Telemetry-free: No" still reads clearly.
- A renamed feature keeps its old id in `renamed_from`. When the meaning changes, give it a new id instead.

Search reads names and aliases in every query, so choose them with care:

- Each alias is a phrase people type for this feature, not an ordinary word with other meanings: "task runner", not "tasks".
- A plural ending in "s" and a long word ending in "ing" are read like their stem, so "split pane" and "split panes" are one alias. Other plurals ("sql queries") need their own.
- No name, alias or id may be the name, an alias or the maker of a program in [`registry/incumbents.toml`](registry/incumbents.toml), so "vim" still finds what replaces Vim.
- An alias cannot be only a word search skips, such as "app", "with", "no" or "without", and cannot contain a word about replacing ("alternative", "instead", "replace", "replacement", "replaces"), since search reads those as naming a program.

To see how a query reads, run `rustyard resolve <words>`, or use `resolve_features` on either [MCP server](docs/MCP.md#features) or [`/v1/resolve`](docs/API.md#read-words-as-features).

### Check your changes

The Registry workflow checks both files. To check them yourself:

```
cargo run -q -p rustyard-core --bin rustyard-registry -- validate registry
```

## Manifest reference

### Optional fields

```toml
id = "jj"                    # when it should differ from the file name
description = "..."          # replaces the GitHub description
icon = "https://raw.githubusercontent.com/<owner>/<repo>/HEAD/logo.png"
                             # square PNG or JPEG; organisations get their avatar,
                             # and personal repos get an icon found in the repo
                             # (an `icons/` folder, `icon.png`, `<app>-icon.png`)
binaries = ["rg"]            # programs to put on PATH (detected when left out)
gui = true                   # a windowed app
kind = "application"         # or "library" / "framework": searchable, never installed
unofficial = "Instagram"     # an unofficial client of this service
keywords = ["slides", "pptx"]  # up to 12 words people search for that the name
                             # and description don't contain

[packages]                   # package names, for people who use a package manager
homebrew = "ripgrep"
homebrew-cask = "zed"
winget = "BurntSushi.ripgrep.MSVC"
scoop = "ripgrep"
flatpak = "org.wezfurlong.wezterm"
apt = "ripgrep"
dnf = "ripgrep"
pacman = "ripgrep"
cargo = "ripgrep"            # crate name; without it, Cargo is never used
cargo-binstall = "ripgrep"
```

List a package only after finding it in that manager's own source (winget-pkgs, formulae.brew.sh, Flathub, crates.io and so on) and checking that it points to the app's repository. The same name is not enough: `rage` on Arch Linux is a video player, not the encryption tool.

### Alternatives

`alternatives_to` names programs from [`registry/incumbents.toml`](registry/incumbents.toml). Add a program there if it is missing, with the command names (and for windowed programs the app menu names) that show it is installed. Give it a `maker` when the company's name isn't part of the program's (`maker = "JetBrains"` for IntelliJ IDEA), so searching for the company finds what replaces it.

A plain name means a full replacement. When it replaces only part of a program, mark it `partial` and fill in the same three things every time, so "partial" means the same on every app:

```toml
alternatives_to = [
  "httpie",
  { name = "curl", relation = "partial",
    notes = "Covers HTTP requests. Missing: FTP, SMTP and the other protocols curl speaks. Keep curl if you script those.",
    compared_on = "linux",
    checked = "2026-12-18" },
]
```

| Field | What to write |
| --- | --- |
| `notes` | What is missing compared with the program it replaces, and when people should keep that program. |
| `compared_on` | The system you compared them on: `windows`, `macos` or `linux`. |
| `checked` | The day you last checked the comparison, as `YYYY-MM-DD`. Update it when you check again. |

CI requires all three on every partial alternative a pull request adds or changes. Older entries without them are left as they are until someone edits them. Rustyard shows "Compared on Linux, checked 2026-12-18." after the notes.

Be honest. Don't claim an app is better because it is written in Rust, and say when people should keep what they have.

An unofficial client of someone else's service must set `unofficial` to the service's name. Rustyard labels it and says it is not made or approved by that service. Say in its notes what users risk, such as their account being restricted.

### Partly Rust

When Rust is the second-largest language, the app is labelled **Partly Rust** with its share of Rust. Oxidize names it but never suggests it as a replacement. The registry reads this from GitHub; a manifest can't set it.

### Platform overrides

For apps whose release files Rustyard can't match on its own, add `[install.windows]`, `[install.macos]` or `[install.linux]`:

| `type` | Means |
|---|---|
| `github-release` | Pick from the latest release; narrow it with `asset_pattern` |
| `zip`, `tar.gz`, `tar.xz`, `binary`, `appimage`, `dmg`, `pkg`, `msi`, `exe`, `deb`, `rpm` | The same, but the file must be this format (`exe` is a setup program) |
| `url`, or a format above with `url` | Download a fixed HTTPS URL; add `sha256` to pin it |
| `homebrew`, `homebrew-cask`, `winget`, `scoop`, `flatpak`, `apt`, `dnf`, `pacman`, `cargo`, `cargo-binstall` | Use that package manager, with `package` |

```toml
[install.windows]
type = "binary"
asset_pattern = "Alacritty-*-portable.exe"   # wildcards * and ?, any case
arches = ["x86_64"]                          # when the file names don't say

[install.macos]
type = "homebrew"
package = "gitui"
```

Without `arches`, a pattern counts for every CPU of that system, which is right for universal macOS builds.

An override is the only source Rustyard uses on that system: if the release has no matching file, the install stops instead of trying package managers. Leave the override out when a package manager should be the fallback.

## Work on Rustyard

```
cargo build --release                                     # app and CLI
cargo build --release -p rustyard --no-default-features   # CLI only
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask comments
```

Linux needs `libxkbcommon-dev` and `libwayland-dev` to build the app. CI runs the checks on Windows, macOS and Linux. Everyone builds with the Rust version in `rust-toolchain.toml`: rustup installs it when you first run `cargo`, and CI uses the same one.

- **No comments.** The code says what it does. `cargo xtask comments` checks it, and [the few exceptions](docs/DEVELOPMENT.md#comments) need a marker.
- **Keep it small.** A new dependency, module or abstraction needs a reason a reviewer can check. Say it in the pull request.
- **No AI decides installs.** Discovery and installation follow fixed rules.
- **Adding an app never needs Rust code.** Teach the file matcher a general naming rule instead, with a test in `crates/core/src/assets.rs`.
- **Be honest in the UI.** If Rustyard can't verify, automate or undo something, it says so.
- **Don't break the API.** The JSON in `crates/core/src/api.rs` only gains fields. Update `site/openapi.json` in the same change.

Crates, dependencies, the macOS app bundle and signing: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). How it all fits together: [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md).

### Pull request titles

Pull requests are squash-merged, and the title decides the release:

| Title | Release |
| --- | --- |
| `feat: …` | minor (0.3.5 → 0.4.0) |
| `fix: …`, `perf: …` | patch (0.3.5 → 0.3.6) |
| `docs:`, `ci:`, `chore:`, `refactor:`, `test:`, and the scopes `registry`, `app-check`, `review`, `ci` and `site` | none |
| `BREAKING CHANGE:` in the body | major |

A new app needs no release: installed copies get it from the registry index within minutes of the merge. Use those scopes only when the installed program stays the same. A change to how Rustyard itself reads or shows registry data is `fix: …` or `feat: …`, or has the scope of the part it changes, such as `fix(app): …`.

Releases are automatic: the version, tag, signed binaries and every package channel ([packaging/README.md](packaging/README.md)). One goes out a day, with everything merged since the last, unless the newest finished CI run on `main` failed. A maintainer can [release an urgent fix](docs/DEVELOPMENT.md#releases) at once. Don't change the version by hand.

## Crew levels and stamps

When your pull request is merged, a comment thanks you and shows your level in the crew. Each level has a badge to put on your GitHub profile. Keep related changes in one pull request: a maintainer can ask you to combine small ones that were split up.

| Level | Merged pull requests | Badge |
| --- | --- | --- |
| Deckhand | 1 | <img src="site/crew/deckhand.svg" width="216" alt="Deckhand badge"> |
| Rigger | 3 | <img src="site/crew/rigger.svg" width="216" alt="Rigger badge"> |
| Crane operator | 10 | <img src="site/crew/crane-operator.svg" width="216" alt="Crane operator badge"> |
| Foreman | 25 | <img src="site/crew/foreman.svg" width="216" alt="Foreman badge"> |
| Harbourmaster | 50 | <img src="site/crew/harbourmaster.svg" width="216" alt="Harbourmaster badge"> |

You also collect a stamp the first time you do each kind of work. The pull request's labels decide which.

If you build someone else's idea, write `Idea by @their-login` in the pull request's description, once for each person. When it is merged, they get the 💡 stamp and a place among the contributors, also without a pull request of their own. It does not count towards a level.

| Stamp | For |
| --- | --- |
| 📦 Cargo | Adding an app |
| 🐋 Heavy lift | Adding an app with 1,000 stars or more. With several apps in one pull request, the one with the fewest stars decides |
| 📋 Manifest | Improving a listed app |
| 🔧 Wrench | Fixing a bug in Rustyard itself |
| ⚙️ Engine | Building a feature for Rustyard |
| 🎨 Paint | Working on the website or the desktop app |
| 🏗️ Crane | Working on packaging, CI, the API or MCP |
| 🧭 Compass | Improving the documentation |
| 💡 Idea | Having an idea that someone else built |

Fix a bug in Rustyard itself, or improve its code, and you are an **MVP**. The five with the most of these changes are at the top of the contributors in the [README](README.md#contributors) and on [rustyard.store](https://rustyard.store/about/#thanks). There, a **fix** is a bug fixed in Rustyard itself, and an **update** is a change to a listed app.

Your first merged pull request also gives you a contributor number, counted in the order of people's first merges. The Rustyard team and bots are not counted. If you added your own app, the comment also has its **Listed on Rustyard** badge for your README.

## Maintainers

Every open pull request carries one label that says who it waits on, once its checks have run:

| Label | Whose turn |
| --- | --- |
| `waiting on author` | The contributor's: a check failed, it conflicts with `main`, or a maintainer asked for changes. |
| `waiting on maintainer` | A maintainer's: to review, decide what the check could not, or merge it. |
| `blocked` | Nobody's yet: it is a draft, on `hold`, builds on another pull request, or VirusTotal stops it or is still analysing. |

The Whose turn workflow sets it after each check and comment and on a schedule, with the rules in `.github/triage/turn.cjs`. Its log says why each pull request got its label. A label you set by hand stays: `blocked` until you take it off, the others until the author pushes or comments.

The same workflow keeps the issue **Maintainer summary** up to date. It lists what is ready to merge, what needs a decision and why, which pull requests have a run that waits for approval, workflows that fail on `main`, open registry alerts, app suggestions without a pull request, and what has waited longest. Start there. Nobody needs to edit or close it.

Triage also gives a pull request that adds an app one star band (`0-100 stars`, `100-1k stars`, `1k-10k stars` or `10k+ stars`): the band of the least-starred app it adds. The other labels a maintainer uses are `merge`, `hold` and `recheck`, described below.

A maintainer who asks for changes adds `waiting on author`. It comes off when the contributor pushes or comments. A comment from anyone outside the team, such as the person who suggested an app a maintainer added, hands the turn back to the maintainers. While it is on, the check's re-runs leave it in place.

GitHub merges a pull request into `main` only with a green `Malware check` status, which the New app check sets. It is green when the pull request adds no app and changes no app's repository, download files or package names, when every check that decides passed, or when the source review found nothing suspicious and a maintainer accepted the rest with the `merge` label. A maintainer then merges with GitHub's button, or adds the `merge` label to have it merged when CI passes. With the label, it merges if it goes into `main`, only adds apps, no check failed (❌) or waits (⏳) and the source review found nothing suspicious. One that changes more than that is merged by hand, and the check's comment names the other files. Adding the label accepts everything else a maintainer was asked to decide (👀), such as a single antivirus engine flagging a file or an important file the source review could not read. A first-time contributor's CI runs wait for a maintainer's approval. For a pull request that only adds apps (and to `incumbents.toml` only programs those apps name in `alternatives_to`), the check approves the runs of the commit it checked, whatever its verdict is, since it changes only registry data and they run `main`'s code. For any other pull request, and for one that goes into another branch than `main`, a maintainer approves them. The merge also waits for the `Checks passed` status, described below: when every workflow has passed and that status is not green after about 20 minutes, it does not merge and says what the status says. Just before merging, it checks the pull request against the current `main` with `rustyard-registry fits-main`, because other merges may have made it a duplicate or a conflict. It also compares the app's current release with the tag, commit and file hashes the check's comment recorded: when they differ, it does not merge, takes the green status back and has the release checked again. When it does not merge, it comments why and takes the label off, so it can be added again once that is fixed. Before merging a registry pull request by hand, run the same check: `cargo run -q -p rustyard-core --bin rustyard-registry -- fits-main <number>`. To stop the merge, add the `hold` or `blocked` label or take `merge` off. To check a listed app again when its repository, download files and package names stay the same, open a pull request that changes its manifest and add the `recheck` label: the New app check then reviews it as if it were new, and the pull request waits for a maintainer. To run the New app check once more on a pull request whose app manifests are all new, add the `recheck` label: the check takes it off when it finishes, so it can be added again. A push that changes no manifest, such as merging `main` into the branch, keeps the last verdict instead of checking again. A check that waits runs again on its own (the New app recheck workflow, hourly). One run asks VirusTotal at most 160 times, and most new files take several requests: files past that wait until after midnight UTC, when the free quota starts over. A pull request with more than 160 files to scan does not finish, and the check asks to split it. The check's CI job fails only when a check fails (❌); when a maintainer decides (👀), it passes and the label says whose turn it is. The source review needs the `ANTHROPIC_API_KEY` secret and VirusTotal the `VIRUSTOTAL_API_KEY` secret; without them those checks ask for a maintainer. Claude is paid for, so the source review runs last, and not while a check of any app in the pull request has failed (❌) or waits (⏳). A check that needs a maintainer (👀) does not hold it back, so its result is there when the maintainer decides. It does not run when the pull request is a draft or on `hold` as the check starts. While another check waits, such as VirusTotal still scanning, the hourly re-run finishes the review, and a `merge` label stays on until then. Every run reuses the pull request's last review of the same release (the same repository and release commit), so a push, a re-run or adding `merge` does not pay for it twice. Reviews are kept for 30 days as an artifact of the run that made them.

The New app recheck workflow also looks every hour for a newer release of the apps in each open pull request whose check passed, failed (❌) or needs a maintainer (👀). When one is out, it takes a green status back and the `merge` label off, and starts a new check. Because the source review is paid for, each release of an app starts at most one check in a pull request: the check's comment keeps a hidden list of the releases that started one. A release is its tag, so an app that publishes every build under one tag gets one, and after that a maintainer adds `recheck`. It starts none for a draft or a pull request on `hold` until that is over, and leaves one alone when its comment does not name the release that was checked.

The check can also merge a pull request without a maintainer. This is off unless the repository variable `AUTO_MERGE_CLEAN_APPS` is `true`. It then merges one that only adds apps, three at most, when every row of the check's comment is ✅ (not ⚠️, ➖ or 👀) and VirusTotal scanned every app. It leaves the pull request to a maintainer when it is a draft, has the `hold`, `blocked` or `waiting on author` label, a person ever added `waiting on author`, a person took the `merge` label off, or a review asks for changes. Everything the `merge` label waits for and checks before the merge applies here too, with one difference: when GitHub does not answer about the current release, the check tries again for about two minutes, then leaves the pull request to a maintainer with its status still green. The squash commit then has the title `feat(registry): add <app>` and says that no maintainer merged it. To stop one, add `hold`, or take the `merge` label off if it has it. A check that is already running can still use the variable's old value, so switching it off may not stop that one.

Before you set the variable, open the repository's Settings, Actions, General and choose to require approval for all external contributors. When only first-time contributors wait for approval, someone whose app merged on its own no longer does: CI on their next pull requests would then start without a maintainer, also when they change code or workflows. The check still approves the runs of pull requests that only add apps.

Every pull request also gets a `Checks passed` status on its newest commit. It is green when every workflow that ran on the commit passed or was skipped, and every workflow that its files should start has run. It is red when one failed, and pending while one runs, was cancelled or waits for a maintainer to approve it; its text says which. It leaves out the New app check, which has its own status. When a workflow starts to run for more files, or the pull request gets another base branch, it can say that a workflow "has not started": update its branch with `main`.

The status says "A maintainer must accept this commit" when the pull request stops one of `main`'s workflows from running on it, or when GitHub does not show enough to decide. Read the change to the workflow first. To accept it, run the Checks passed workflow by hand with the commit's full hash: `gh workflow run checks-passed.yml -f accept=<commit>`. This needs write access, covers that one commit, and does not hide a run that failed or has not finished. A pull request that changes the workflows that check it without stopping one gets a green status, but the Maintainer summary lists it as a decision and not as ready.

When a workflow fails on `main`, the Ops alert workflow opens an issue labelled `ops-alert`, and closes it at a later scheduled look once that workflow passes. It does the same for a release that is still a draft after 6 hours and for a registry index that is more than 12 hours old.

Dependabot waits until a new version is a week old, except for security updates. The Dependabot merge workflow merges its Cargo pull requests on its own when they only update crates already in use to a compatible version (for `0.x` crates the second number must stay the same), both statuses are green, nobody else has pushed to them, and `main` has not changed anything that the same workflows test since. Security updates that fit these rules merge without the week's wait. If `main` has changed, comment `@dependabot rebase` or merge by hand. It merges nothing while a workflow that tests the update on `main`, such as CI, has no `workflow_dispatch`, because its own merge starts no workflow. Major versions, new crates and GitHub Actions wait for a maintainer. The `hold` label stops the merge.

[`registry/security.toml`](registry/security.toml) pulls releases and accepts upstream changes. A merge publishes a new index within minutes.

```toml
[[block]]                    # never offer this
app = "example"
versions = ["v1.4.0"]        # leave out versions and sha256 to pull the whole app
sha256 = ["<64 hex digits>"] # optional: one exact file, if it was swapped
reason = "v1.4.0 was uploaded from a compromised account."   # shown to people who have it
date = "2026-12-17"

[[accept]]                   # a change you have checked, from the alert issue
app = "example"
repo_id = 123456789          # and/or owner_id, version, or sha256 = ["<new file's hash>"]
```

When an app's repository is re-created, changes owner, has a release file replaced, or a new project's release was made less verifiably than the one before, the registry keeps offering the previous release and opens a `Registry alert: <id>` issue. Check what changed, add an `[[accept]]` or a `[[block]]`, and close the issue. Smaller changes, such as a release without checksum files, are only noted in the Registry workflow's log.

#### Rolling release tags

Some projects publish every build under one tag, such as `latest` or `nightly`, so its files change on each push and the app is held each time. If the project has no versioned releases to offer instead, a maintainer can let the registry follow that tag:

```toml
[[accept]]
app = "example"
rolling = "nightly"                          # this exact tag; one with a digit is refused
workflow = ".github/workflows/nightly.yml"   # the workflow that publishes it
```

Before adding it, read the workflow: it should build the files from the commit that was pushed, and run on pushes to the default branch. New files are then followed only when all of these hold:

- The release was published again, later than the one offered now.
- GitHub Actions uploaded every file, none of them after the release was published.
- The tag's commit is on the default branch.
- A successful run of that workflow, started by a push of that commit to the default branch, had a job running when the release was published.

Otherwise the app is held as usual, and the alert says which one failed. Replaced files under any other tag of the app are always held.

This does not prove what is in the files. Someone with write access to the repository who creates the whole release again from another branch, while a real run is in progress, passes these checks. Add an entry only for a project you would trust with that.

After each push, installs of the app fail their checksum until the registry has read the new release, which takes at least half an hour. Copies already installed are not offered an update, because the version name stays the same.

#### Flagged files

[`registry/flagged.toml`](registry/flagged.toml) lists files that failed the VirusTotal check, with what each engine called them. A detection is not proof of malware: some are mistakes. Only the New app check reads the list; it is not in the index.

When the check fails on a file that is not in the list, its comment ends with an entry to add. Add it in a pull request of its own. The check then compares every submission with the list, by exact file, repository and owner:

- With an unresolved entry, the app waits for a maintainer (👀) even when nothing is flagged now. If something is flagged, the comment says whether the same detections came back.
- Once an entry is cleared, for example because the vendor answered that it was a mistake, add `resolved = "<why>"` above its `[flagged.engines]`. The check then only mentions it. Keep the entry.
