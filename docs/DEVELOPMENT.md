# Development

Details for working on Rustyard's code. Start with [CONTRIBUTING.md](../CONTRIBUTING.md#work-on-rustyard) for the build commands and rules.

## Repository layout

| Path | What it is |
| --- | --- |
| `crates/core` | Registry, search, file matching and the install engine, plus `rustyard-registry`, the tool CI uses to build the index, and `rustyard-site`, which builds rustyard.store. Shared by everything below. |
| `crates/rustyard` | The CLI, the desktop app (iced) and the local MCP server |
| `crates/api` | Everything api.rustyard.store answers: REST endpoints and the remote MCP server |
| `crates/site-web` | What rustyard.store runs in the browser (search, filters, theme, downloads), compiled to WebAssembly |
| `crates/app-check` | The source review in the New app check: cargo-deny, and Claude reading a submitted app's source |
| `crates/xtask` | Project tasks, below |
| `worker` | The Cloudflare Worker around `crates/api` ([worker/README.md](../worker/README.md)) |
| `link-worker` | The Cloudflare Worker that gives contributors their Discord role ([link-worker/README.md](../link-worker/README.md)) |
| `votes-worker` | The Cloudflare Worker behind App Requests: votes, new requests and counts of searches that find nothing ([votes-worker/README.md](../votes-worker/README.md)) |
| `registry` | App manifests, the programs they replace, and pulled releases |
| `site` | rustyard.store's stylesheet, pictures, fonts, the OpenAPI file and `theme.js`, which sets a picked theme before the page is drawn |
| `packaging` | The AUR package and the `.deb` and `.rpm` builds ([packaging/README.md](../packaging/README.md)) |

The commands of `rustyard-registry`, `rustyard-compat` and `app-check`: [CI-TOOLS.md](CI-TOOLS.md).

`cargo xtask` tasks:

- `set-version <version>`: semantic-release runs it for each release.
- `comments [<path>...]`: finds [comments](#comments) that the code should replace, in the whole repository or in the paths you name.
- `packages`: builds the `.deb` and `.rpm` ([packaging/README.md](../packaging/README.md#linux-packages)).
- `e2e <path-to-rustyard>`: installs, updates and removes real apps with a built Rustyard. Set `RUSTYARD_HOME` to keep it away from your own installs.
- `macos-app`: builds the macOS app bundle, below.
- `merge-thanks <number>`: prints the comment that thanks a merged pull request's author with their [crew level and stamps](../CONTRIBUTING.md#crew-levels-and-stamps). The Thanks workflow posts it.
- `site-web`: builds the website's browser code as WebAssembly: `site` for every page, and `home`, with the search, for the front page.

## Comments

Rust and CSS files have no comments, with the exceptions below. Agents and people copy what a codebase already does, so one comment that excuses a workaround becomes many, and nobody updates them when the code changes. When code needs explaining, change the code: a better name, a smaller function, a type or a test.

`cargo xtask comments` finds the rest, and the Comments workflow runs it on every pull request. It allows:

- `// EXTERNAL: <fact>`, for what something outside this repository forces on the code: an operating system, a browser, a crate, a protocol, a service, or a version of Rustyard that people already have. Say what forces it, not what the code does.

  ```rust
  // EXTERNAL: Windows refuses to rename a folder while a file in it is open.
  ```

- `// SAFETY: <reason>`, for why an `unsafe` block is sound.
- `///` on public items of the library crates, for a contract the name and types do not show.
- `///` on types that derive `Parser`, `Args`, `Subcommand`, `ValueEnum` or `JsonSchema`: they become the `--help` text or a schema.

The check cannot tell whether an `EXTERNAL` comment is true. In review, ask whether we could change the thing it describes. If we could, change it and delete the comment.

## The API and WebAssembly

`crates/core/src/api.rs` defines the JSON that `--json`, `rustyard mcp`, rustyard.store/api/v1 and the Worker return. Other people's programs read it, so within `api::SCHEMA` fields are only added, never renamed or removed. Update `site/openapi.json` in the same change.

The Worker compiles `crates/core` to WebAssembly, so core must keep building with no network client and no processes:

```
cargo check -p rustyard-core --lib --no-default-features --target wasm32-unknown-unknown
```

The Worker workflow checks it.

## Dependencies

| Crate | Why |
| --- | --- |
| `iced` | The native UI. It draws with the GPU (wgpu) and falls back to software rendering (tiny-skia); the GPU costs about 200 MB, mostly driver memory ([PERFORMANCE.md](PERFORMANCE.md)). |
| `reqwest` with rustls | HTTPS |
| `serde`, `serde_json`, `toml` | Index, manifests, receipts |
| `clap` | The CLI |
| `sha2` | Checksums |
| `zip`, `tar`, `flate2`, `lzma-rust2` | Archives, in pure Rust |
| `dirs` | Platform folders |
| `image` | Logos, PNG and JPEG only |
| `frizbee` | Search that forgives typos |
| `libc` | A terminal for package managers to draw their progress on, and file permission checks, macOS and Linux only |
| `windows` | Start menu shortcuts, the user PATH and the entry in Installed apps, Windows only |

Tokio is not a direct dependency: background work in the app runs on short-lived threads.

## macOS app bundle

```
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release -p rustyard --target aarch64-apple-darwin
cargo build --release -p rustyard --target x86_64-apple-darwin
cargo xtask macos-app v0.3.1 target/aarch64-apple-darwin/release/rustyard target/x86_64-apple-darwin/release/rustyard dist
```

The bundle is universal and ad-hoc signed. To sign it with a Developer ID, set `MACOS_SIGN_IDENTITY` to that identity in your keychain. The task then also notarizes and staples it when it has credentials: `NOTARY_PROFILE` (from `xcrun notarytool store-credentials`), or an App Store Connect API key in `NOTARY_KEY_PATH`, `NOTARY_KEY_ID` and `NOTARY_ISSUER_ID`.

The Release workflow takes these from the `MACOS_CERTIFICATE_P12` (base64), `MACOS_CERTIFICATE_PASSWORD`, `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID` and `APPLE_API_ISSUER_ID` secrets, and ad-hoc signs when they are missing.

## Releases

Once a day the Semantic Release workflow runs semantic-release on the titles of the pull requests merged since the last release ([CONTRIBUTING.md](../CONTRIBUTING.md#pull-request-titles)). To release an urgent fix at once, start the workflow by hand: Actions, Semantic Release, Run workflow. It releases nothing while the newest CI run that finished on `main` is red, and its summary then links that run; the `ignore_ci` option releases anyway. That run can be older than the commit being released: the workflow does not wait for a newer CI run, but its summary links one that has no result. When something is merged while it runs, it starts again from the new `main`.

It commits the new version to `Cargo.toml`, `server.json`, `Cargo.lock` and the lock files of `worker` and `votes-worker`, tags it, builds, signs and publishes the binaries, attaches the `.deb` and `.rpm`, updates the Homebrew cask, publishes `rustyard-bin` to the AUR, submits the version to WinGet and publishes `server.json` to the official MCP Registry.

### The embedded index

Every binary contains a registry index, so that a first start without a network shows the catalogue. `crates/core/build.rs` embeds the committed `registry/index.json`, which tests, development builds and builds from source use. To embed another one, set `RUSTYARD_INDEX` to its absolute path when building.

The Release workflow downloads the published index once and gives it to every build, so all binaries of a release embed the same one. It first checks that:

- the Registry workflow on `main` built it (`gh attestation verify`),
- it is newer than the committed index and lists at least as many apps,
- the version being released can read it. Rustyard would not start with an index it cannot read.

If the download or a check fails, the release embeds the committed index and the run shows a warning.
