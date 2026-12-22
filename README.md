<p align="center">
  <a href="https://rustyard.store"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/hero.png">
    <img src="docs/assets/hero.gif" width="800" alt="Containers labelled VS Code, grep and TeamViewer flip to Zed, ripgrep and RustDesk, then come together as the Rustyard logo. There's a Rust alternative for that.">
  </picture></a>
</p>

<h1 align="center">Rustyard</h1>

<p align="center">
  <b>The app store for software written in Rust.</b><br>
  Find, install and update Rust alternatives to the programs you already use.
</p>

<p align="center">
  <a href="https://rustyard.store/get/"><img src="docs/readme/button-download.svg" alt="Download Rustyard"></a>&nbsp;
  <a href="https://rustyard.store"><img src="docs/readme/button-browse.svg" alt="Browse the apps"></a>&nbsp;
  <a href="CONTRIBUTING.md#add-an-app"><img src="docs/readme/button-add.svg" alt="Add an app"></a>
</p>

<p align="center">
  <a href="https://github.com/rustyardorg/rustyard/releases"><img src="https://img.shields.io/github/v/release/rustyardorg/rustyard?style=flat&colorA=1C1411&colorB=FD5501&label=release" alt="Latest release"></a>
  <a href="https://github.com/rustyardorg/rustyard/stargazers"><img src="https://img.shields.io/github/stars/rustyardorg/rustyard?style=flat&colorA=1C1411&colorB=FD5501&label=stars" alt="GitHub stars"></a>
  <a href="https://github.com/rustyardorg/rustyard/releases"><img src="https://img.shields.io/github/downloads/rustyardorg/rustyard/total?style=flat&colorA=1C1411&colorB=FD5501&label=downloads" alt="Total downloads"></a>
  <a href="https://rustyard.store/#apps"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Frustyard.store%2Fbadge%2Fapps.json&style=flat&labelColor=1C1411&color=FD5501" alt="Applications in the registry"></a>
  <a href="docs/MCP.md"><img src="https://img.shields.io/badge/MCP-local%20%2B%20remote-FD5501?style=flat&labelColor=1C1411" alt="MCP server, local and remote"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-FD5501?style=flat&labelColor=1C1411" alt="MIT license"></a>
</p>

<br>

**Rustyard** is a free, open-source app store and package manager for applications written in Rust. Type the name of a program you already use, such as VS Code, grep or TeamViewer, and Rustyard shows the Rust alternatives (Zed, ripgrep, RustDesk), how closely each one replaces it, and what it can't do yet. One click installs it on Windows, macOS or Linux, checked against its published checksum. Think of it as an open-source alternative to the Mac App Store, Microsoft Store or Setapp, for software written in Rust.

<h3 align="center">There's a Rust alternative for that</h3>

<table align="center">
  <tr>
    <td align="center" width="140"><a href="https://rustyard.store/apps/zed/"><img src="https://avatars.githubusercontent.com/u/79345384?s=128&v=4" width="54" height="54" alt=""><br><b>Zed</b></a><br><sub>for VS Code</sub></td>
    <td align="center" width="140"><a href="https://rustyard.store/apps/rustdesk/"><img src="https://github.com/rustdesk.png?size=128" width="54" height="54" alt=""><br><b>RustDesk</b></a><br><sub>for TeamViewer</sub></td>
    <td align="center" width="140"><a href="https://rustyard.store/apps/uv/"><img src="https://avatars.githubusercontent.com/u/115962839?s=128&v=4" width="54" height="54" alt=""><br><b>uv</b></a><br><sub>for pip</sub></td>
    <td align="center" width="140"><a href="https://rustyard.store/apps/typst/"><img src="https://avatars.githubusercontent.com/u/67595261?s=128&v=4" width="54" height="54" alt=""><br><b>Typst</b></a><br><sub>for LaTeX</sub></td>
  </tr>
  <tr>
    <td align="center" width="140"><a href="https://rustyard.store/apps/zellij/"><img src="https://avatars.githubusercontent.com/u/73778475?s=128&v=4" width="54" height="54" alt=""><br><b>Zellij</b></a><br><sub>for tmux</sub></td>
    <td align="center" width="140"><a href="https://rustyard.store/apps/helix/"><img src="https://avatars.githubusercontent.com/u/66235900?s=128&v=4" width="54" height="54" alt=""><br><b>Helix</b></a><br><sub>for Vim</sub></td>
    <td align="center" width="140"><a href="https://rustyard.store/apps/alacritty/"><img src="https://avatars.githubusercontent.com/u/29714349?s=128&v=4" width="54" height="54" alt=""><br><b>Alacritty</b></a><br><sub>for iTerm2</sub></td>
    <td align="center" width="140"><a href="https://rustyard.store/apps/eza/"><img src="https://avatars.githubusercontent.com/u/141388427?s=128&v=4" width="54" height="54" alt=""><br><b>eza</b></a><br><sub>for ls</sub></td>
  </tr>
</table>

<p align="center"><a href="https://rustyard.store/alternatives/">See every program with a Rust alternative →</a></p>

## Why Rustyard

<table>
  <tr>
    <td width="33%" valign="top"><img src="docs/readme/icon-search.svg" width="54" height="54" alt=""><br><b>Search by what you use</b><br>Type <code>vscode</code>, <code>grep</code> or <code>postman</code>. Each match says whether it is a drop-in or similar, and what it can't do yet.</td>
    <td width="33%" valign="top"><img src="docs/readme/icon-verified.svg" width="54" height="54" alt=""><br><b>Verified installs</b><br>Every download is checked against a checksum, installed into your user account and removed cleanly. Each release is test-installed on Windows, macOS and Linux.</td>
    <td width="33%" valign="top"><img src="docs/readme/icon-oxidize.svg" width="54" height="54" alt=""><br><b>Oxidize your computer</b><br>Finds programs you already have that a Rust app can replace, and can make <code>ls</code> open eza.</td>
  </tr>
  <tr>
    <td width="33%" valign="top"><img src="docs/readme/icon-native.svg" width="54" height="54" alt=""><br><b>One native program</b><br>No Electron, no browser engine. The GUI draws with the GPU, and the CLI does everything the app does.</td>
    <td width="33%" valign="top"><img src="docs/readme/icon-private.svg" width="54" height="54" alt=""><br><b>Private by default</b><br>No account, no telemetry, no background service. Works offline.</td>
    <td width="33%" valign="top"><img src="docs/readme/icon-agents.svg" width="54" height="54" alt=""><br><b>Open to agents</b><br>Local and remote <a href="docs/MCP.md">MCP servers</a>, a <a href="docs/API.md">REST API</a> and the whole registry as JSON.</td>
  </tr>
</table>

## Install

| System | Runs on | Command |
|---|---|---|
| **Windows** | 10 and 11 · x64, Arm64 | `irm https://rustyard.store/install.ps1 \| iex` in PowerShell, [no administrator rights](docs/INSTALL.md#windows). Not in WinGet yet: `winget install Rustyard.Rustyard` works once it is accepted. |
| **Windows, Scoop** | 10 and 11 · x64, Arm64 | `scoop bucket add rustyard https://github.com/rustyardorg/scoop-bucket`, then `scoop install rustyard/rustyard` |
| **macOS** | 11 or later · Apple silicon, Intel | `brew install --cask rustyardorg/tap/rustyard` |
| **Command line only** | macOS and Linux · x86-64, ARM64 | `curl -fsSL https://rustyard.store/install.sh \| sh`, [the `rustyard` command without the window](docs/INSTALL.md#command-line-only) |
| **Command line only, Homebrew** | macOS and Linux · x86-64, ARM64 | `brew install rustyardorg/tap/rustyard-cli` |
| **Arch Linux** | x86-64, ARM64 | [Download the tar.gz](docs/INSTALL.md#download). Not in the AUR yet: `yay -S rustyard-bin` works once it is published. |
| **Debian, Ubuntu** | Debian 12+, Ubuntu 22.04+ · x86-64, ARM64 | `sudo apt install ./rustyard_*.deb` from the [latest release](https://github.com/rustyardorg/rustyard/releases/latest) |
| **Fedora, openSUSE** | Fedora, RHEL 10, openSUSE Tumbleweed, Leap 16 · x86-64, ARM64 | `sudo dnf install ./rustyard-*.rpm` from the [latest release](https://github.com/rustyardorg/rustyard/releases/latest) |
| **Nix** | Linux x86-64 and ARM64, Apple silicon | `nix profile install github:rustyardorg/rustyard` |
| **From source** | Rust 1.89 or later | `cargo install --git https://github.com/rustyardorg/rustyard --locked rustyard` |

> [!TIP]
> Every download, Windows and NixOS notes, updates and a prompt that lets an AI assistant install it: [Install and update](docs/INSTALL.md).

## Usage

Run `rustyard` to open the app:

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/app-light.png">
  <img src="docs/assets/app-dark.png" width="800" alt="The Rustyard app on macOS. A featured banner for Zed sits above a row titled Faster versions of what you use, found on this Mac: Zed for VS Code and Helix for Vim, marked Partial, and ripgrep for grep and eza for ls, marked Direct, each with an Install or Swap in button. The sidebar has search across 467 apps, Discover, Categories, Oxidize this Mac and My apps.">
</picture>

Everything it does also works in a terminal, and the [command-line edition](docs/HOW-IT-WORKS.md#command-line) has only the terminal part:

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/cli-demo.png">
  <img src="docs/assets/cli-demo.gif" width="800" alt="A terminal: rustyard search vscode lists Zed, Lapce and other partial alternatives to VS Code. rustyard replace ripgrep shows the download and that it is checked against the publisher's checksum, asks before installing, and asks again before grep opens ripgrep. In a new shell, grep TODO src prints ripgrep's output, and rustyard restore ripgrep puts the original grep back.">
</picture>

```bash
rustyard search vscode     # Rust alternatives to a program
rustyard search --need gpu # only apps known to have GPU rendering
rustyard features          # what apps can be searched and compared by
rustyard compare zed helix # feature by feature
rustyard install zed
rustyard update --all
rustyard oxidize           # programs on this computer that a Rust app can replace
rustyard replace eza       # `ls` opens eza; `rustyard restore eza` undoes it
rustyard uninstall zed
```

`rustyard --help` lists every command.

### Only the command line

For terminals, servers and containers there is an edition without the window: the same commands, built without the GPU and display libraries. On Linux it is a static build, so it runs on any distribution, Alpine included.

```bash
curl -fsSL https://rustyard.store/install.sh | sh   # macOS and Linux
wget -qO- https://rustyard.store/install.sh | sh    # without curl, as on Alpine
brew install rustyardorg/tap/rustyard-cli           # Homebrew
```

> [!NOTE]
> `rustyard update rustyard` updates it. The app already includes the same command, and on Windows `rustyard.exe` has the full command line. [More about the command-line edition](docs/INSTALL.md#command-line-only).

## Build on Rustyard

The catalog is open data. The [REST API](docs/API.md) and the JSON files on rustyard.store need no key or account and allow any origin, and the API ranks results with the same search code as the app. Agents can use the read-only [MCP server](docs/MCP.md) on the web, or `rustyard mcp` on your computer to install apps with your approval. Some things they make possible:

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/readme/icon-puzzle.svg" width="54" height="54" alt=""><br><b>A browser extension</b><br>that suggests a Rust alternative on the website of the program you are looking at.</td>
    <td width="50%" valign="top"><img src="docs/readme/icon-compare.svg" width="54" height="54" alt=""><br><b>A comparison page</b><br>for the Rust apps that do one job, kept current from <a href="https://rustyard.store/api/v1/apps.json"><code>apps.json</code></a>.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><img src="docs/readme/icon-agents.svg" width="54" height="54" alt=""><br><b>An agent</b><br>that notices an old tool in a project, finds what replaces it and offers to install it with <code>rustyard mcp</code>.</td>
    <td width="50%" valign="top"><img src="docs/readme/icon-distro.svg" width="54" height="54" alt=""><br><b>A Linux distribution or launcher</b><br>that offers Rust software from the same catalog.</td>
  </tr>
</table>

<p align="center">The MCP server is listed on Glama: <a href="https://glama.ai/mcp/servers/rustyardorg/rustyard"><img src="https://glama.ai/mcp/servers/rustyardorg/rustyard/badges/score.svg" alt="Rustyard MCP server on Glama" align="center"></a><br>Built something? <a href="https://github.com/rustyardorg/rustyard/discussions/categories/show-and-tell">Share it in Show and tell</a> and we will link to it.</p>

### Listed on Rustyard

If your app is in the registry, add the badge to its README. It links to the app's page on rustyard.store, where people can install and update it:

[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store)

```markdown
[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/<id>/)
```

`<id>` is the manifest's file name in [`registry/apps`](registry/apps). Each app's page on rustyard.store shows the line with its id filled in.

## Documentation

<table>
  <tr>
    <td valign="top" width="33%"><img src="docs/readme/icon-book.svg" width="54" height="54" alt=""><br><b>Using Rustyard</b><br><a href="docs/INSTALL.md">Install and update</a><br><a href="docs/HOW-IT-WORKS.md">How it works</a><br><a href="docs/HOW-IT-WORKS.md#security">Security model</a><br><a href="docs/FAQ.md">FAQ</a></td>
    <td valign="top" width="33%"><img src="docs/readme/icon-agents.svg" width="54" height="54" alt=""><br><b>Agents and scripts</b><br><a href="docs/MCP.md">MCP server</a><br><a href="docs/API.md">REST API and data files</a><br><a href="https://rustyard.store/api/v1/openapi.json">OpenAPI 3.1</a></td>
    <td valign="top" width="33%"><img src="docs/readme/icon-list.svg" width="54" height="54" alt=""><br><b>The registry</b><br><a href="docs/REGISTRY.md">How the registry works</a><br><a href="CONTRIBUTING.md#add-an-app">Add an app</a><br><a href="CONTRIBUTING.md#manifest-reference">Manifest reference</a></td>
  </tr>
  <tr>
    <td valign="top" width="33%"><img src="docs/readme/icon-tools.svg" width="54" height="54" alt=""><br><b>Developing Rustyard</b><br><a href="CONTRIBUTING.md#work-on-rustyard">Contributing</a><br><a href="docs/DEVELOPMENT.md">Development notes</a><br><a href="docs/PERFORMANCE.md">Performance</a></td>
    <td valign="top" width="33%"><img src="docs/readme/icon-truck.svg" width="54" height="54" alt=""><br><b>Shipping</b><br><a href="packaging/README.md">Packaging</a><br><a href="worker/README.md">API Worker</a></td>
    <td valign="top" width="33%"><img src="docs/readme/icon-shield.svg" width="54" height="54" alt=""><br><b>Project</b><br><a href=".github/SECURITY.md">Security policy</a><br><a href="https://rustyard.store/code-signing/">Code signing policy</a><br><a href=".github/CODE_OF_CONDUCT.md">Code of conduct</a><br><a href="LICENSE">License</a></td>
  </tr>
</table>

## Contributing

**Rustyard grows through the people who add apps to it.**

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/readme/icon-plus.svg" width="54" height="54" alt=""><br><b>Add an app</b><br>It takes a four-line file in <a href="registry/apps"><code>registry/apps</code></a> and a pull request.<br><a href="CONTRIBUTING.md#add-an-app">How to add an app →</a></td>
    <td width="50%" valign="top"><img src="docs/readme/icon-bubble.svg" width="54" height="54" alt=""><br><b>Suggest one</b><br>Know a Rust app that belongs here and can't add it yourself?<br><a href="https://github.com/rustyardorg/rustyard/issues/new?template=app-suggestion.yml">Suggest it in an issue →</a><br>Missing a Rust version of a program?<br><a href="https://rustyard.store/requests/">Ask or vote for it →</a></td>
  </tr>
</table>

## Team

<table>
  <tr>
    <td width="240" align="center" valign="top"><img src="https://github.com/byggmesterPRO.png?size=144" width="72" height="72" alt=""><br><b>Einar&nbsp;Holt</b><br><a href="https://www.linkedin.com/in/einarholt">LinkedIn</a> · <a href="https://github.com/byggmesterPRO">GitHub</a></td>
    <td width="240" align="center" valign="top"><img src="https://github.com/mskre.png?size=144" width="72" height="72" alt=""><br><b>Mikkel&nbsp;Skretteberg</b><br><a href="https://www.linkedin.com/in/mikkelskretteberg/">LinkedIn</a> · <a href="https://github.com/mskre">GitHub</a></td>
    <td width="240" align="center" valign="top"><img src="https://github.com/Oscar-west.png?size=144" width="72" height="72" alt=""><br><b>Oscar&nbsp;Westbye</b><br><a href="https://www.linkedin.com/in/oscar-gangstad-westbye-3b2831250/">LinkedIn</a> · <a href="https://github.com/Oscar-west">GitHub</a></td>
  </tr>
</table>

<p align="center">Rustyard is a team effort by Einar Holt, Mikkel Skretteberg and Oscar Westbye, AI engineers at <a href="https://wybe.me">Wybe Robotics</a>.<br>We started the project together in December 2026. <a href="https://rustyard.store/about/">More about us →</a></p>

## License

**MIT.** See [LICENSE](LICENSE).

<sub>The Rust logo in <code>crates/rustyard/assets/</code> is © the Rust Foundation, from <a href="https://github.com/rust-lang/rust-artwork">rust-lang/rust-artwork</a>, under <a href="https://creativecommons.org/licenses/by/4.0/">CC-BY 4.0</a>. Rustyard converts it and fills it with its orange accent to show it as the "R" of "Rust". Rustyard is an independent project, not affiliated with or endorsed by the Rust Foundation. See the <a href="https://rustfoundation.org/policy/rust-trademark-policy/">Rust trademark policy</a>.</sub>

## Star history

<p align="center"><a href="https://www.star-history.com/?repos=rustyardorg%2Frustyard&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=rustyardorg/rustyard&type=date&legend=top-left" width="720" />
 </picture>
</a></p>

<p align="center">If Rustyard is useful to you, a ⭐ on GitHub helps other people find it.</p>

## Contributors

<p align="center">Thank you to everyone who has added an app, fixed a bug or improved Rustyard. The MVPs made the most changes to Rustyard itself. Everyone else is grouped by <a href="CONTRIBUTING.md#crew-levels-and-stamps">crew level</a>.</p>

<p align="center"><sub>Stamps: 📦 Cargo · 🐋 Heavy lift · 📋 Manifest · 🔧 Wrench · ⚙️ Engine · 🎨 Paint · 🏗️ Crane · 🧭 Compass · 💡 Idea. <a href="CONTRIBUTING.md#crew-levels-and-stamps">What they are for</a></sub></p>

<p align="center"><a href="https://rustyard.store/about/#thanks">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://rustyard.store/contributors-dark.svg" />
   <source media="(prefers-color-scheme: light)" srcset="https://rustyard.store/contributors-light.svg" />
   <img alt="Rustyard's contributors" src="https://rustyard.store/contributors-light.svg" width="720" />
 </picture>
</a></p>

<p align="center"><sub><a href="https://rustyard.store">rustyard.store</a> · <a href="https://rustyard.store/get/">Download</a> · <a href="CONTRIBUTING.md#add-an-app">Add an app</a> · <a href="docs/FAQ.md">FAQ</a></sub></p>
