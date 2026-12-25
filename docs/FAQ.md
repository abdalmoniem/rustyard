# FAQ

- [What is Rustyard?](#what-is-rustyard)
- [How is it different from `cargo install`?](#how-is-it-different-from-cargo-install)
- [Why not WinGet, Scoop or Homebrew?](#why-not-winget-scoop-or-homebrew)
- [Is software from Rustyard safe?](#is-software-from-rustyard-safe)
- [Does Rustyard collect any data?](#does-rustyard-collect-any-data)
- [Can AI agents use Rustyard?](#can-ai-agents-use-rustyard)
- [Is Rustyard built with AI?](#is-rustyard-built-with-ai)
- [How do I get my app listed?](#how-do-i-get-my-app-listed)
- [There's no Rust alternative for a program I use. Can I write one?](#theres-no-rust-alternative-for-a-program-i-use-can-i-write-one)

## What is Rustyard?

A free, open-source app store for applications written in Rust. It runs on Windows, macOS and Linux as a desktop app and a command-line tool, and helps you find Rust alternatives to programs you already use, such as Zed for VS Code, ripgrep for grep and RustDesk for TeamViewer.

## How is it different from `cargo install`?

`cargo install` compiles a crate from source and needs a Rust toolchain. Rustyard installs the prebuilt release files that projects publish, checks them against a checksum, and handles GUI apps, `.app` bundles, AppImages and Start menu entries. It uses Cargo only as a last resort when no prebuilt file fits. It also finds apps by the program they replace, which crates.io search does not.

## Why not WinGet, Scoop or Homebrew?

Keep using them. They install a program whose name you know. Rustyard helps with the step before: you type the name of a program you already use, and it shows the Rust alternatives, how closely each one replaces it and what it can't do yet.

It also works alongside them. When a project has no download for your system, Rustyard can install it with a package manager you already have, and it can manage an app one of them installed if you choose that. It never installs a package manager.

They list far more software. Rustyard lists only open-source applications written in Rust.

## Is software from Rustyard safe?

Rustyard checks where software comes from, not what it does. Being open source or written in Rust does not make software safe.

- Downloads only over HTTPS, from sources in the reviewed registry.
- Each download is checked against a publisher checksum, a SHA-256 pinned in the registry, or GitHub's upload digest, and Rustyard shows which one before you approve. A mismatch deletes the download and installs nothing.
- Archives are unpacked with protection against path traversal and symlink tricks.
- Nothing is installed without your confirmation, and Rustyard never changes or removes a program it did not install, unless you choose to let it manage an app your package manager installed.
- The registry index is validated on download and older copies are refused.

The full model is in [How Rustyard works](HOW-IT-WORKS.md#security). To report a vulnerability, see [SECURITY.md](../.github/SECURITY.md).

## Does Rustyard collect any data?

No. There is no account, no telemetry and no background service. Rustyard fetches the registry index, checks for new versions, and downloads the files you choose to install. The API at api.rustyard.store does not log queries.

## Can AI agents use Rustyard?

Yes. Claude Code, Codex and Cursor can use the local MCP server (`rustyard mcp`) to search and install apps with your approval. claude.ai, ChatGPT and other web agents can use the read-only remote MCP server at `https://api.rustyard.store/mcp`. Scripts can use the REST API or the JSON data files. See [MCP server](MCP.md) and [REST API and data files](API.md).

## Is Rustyard built with AI?

Yes, much of it. We write Rustyard with a lot of help from [Claude Code](https://claude.com/product/claude-code), and part of the commit history names it as co-author. CI tests each pull request that changes the app's code: it runs the tests, then installs, updates and removes real apps on Windows, Intel Macs and Linux. These tests do not cover Macs with Apple silicon.

Claude also reads the source of each new app for signs of malware, once no other check has failed or is waiting. A maintainer decides what is listed. See [How a new app is checked](../CONTRIBUTING.md#how-a-new-app-is-checked).

## How do I get my app listed?

Add a four-line file to `registry/apps` and open a pull request: [Add an app](../CONTRIBUTING.md#add-an-app). Every app page on rustyard.store links to your repository with a ★ Star on GitHub button.

## There's no Rust alternative for a program I use. Can I write one?

Yes. [Rust Anything](https://github.com/erkamyaman/rust-anything) by [Erkam Yaman](https://github.com/erkamyaman) records what a program does, replays the same inputs against your Rust port and shows where the two differ. It works on TypeScript, JavaScript, Python, Go, C, Ruby, Java, Kotlin, PHP, C#, PowerShell and Swift, from one slow function up to a whole app. We use it for every Rust rewrite in this repository.

```bash
cargo install rust-anything
rust-anything analyze .     # which parts to move first
```

Start with its [README](https://github.com/erkamyaman/rust-anything#readme) and [porting guide](https://github.com/erkamyaman/rust-anything/blob/main/docs/porting-guide.md). It also ships a skill and an MCP server for Claude Code, Codex and other agents.
