mod checksums;
mod comments;
mod e2e;
mod macos_app;
mod merge_thanks;
mod packages;
mod programs;
mod release_thanks;
mod set_version;
mod site_parity;
mod site_web;
mod votes;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage:
  cargo xtask set-version <version>   set the version in Cargo.toml, server.json and each Cargo.lock
  cargo xtask comments [<path>...]    find comments that the code should replace
  cargo xtask e2e <path-to-rustyard>  install, update and remove real applications
  cargo xtask packages <tag> <target> <rustyard> <out-dir>
                                      build the .deb and .rpm packages with nFPM
  cargo xtask macos-app <version> <aarch64-rustyard> <x86_64-rustyard> <out-dir>
                                      build, sign and zip the universal Rustyard.app
  cargo xtask site-web                build the website's browser code (Rust, as WebAssembly)
                                      into target/site-web, for rustyard-site
  cargo xtask site-parity <rustyard> <site-dir> <site-web-dir> [<index.json>]
                                      check that the website searches like `rustyard search`
  cargo xtask votes pending           app requests that wait for a decision
  cargo xtask votes approve <id>      show one on the site
  cargo xtask votes reject <id>       never show it, and take no more votes
  cargo xtask votes building <id>     mark it as being built, or take the mark off
  cargo xtask votes rename <id> <name>
                                      correct how it is spelled
  cargo xtask votes misses            the searches that failed most
  cargo xtask release-thanks <range>  print release notes that thank the people outside the
                                      team whose merged pull requests are in a git range
  cargo xtask merge-thanks <number>   print the comment that thanks a merged pull request's
                                      author, with their crew level and stamps

e2e installs into your own folders unless RUSTYARD_HOME points elsewhere. With CI set
it also tests `replace`, which edits your shell profile, and on Windows `path --add`,
which edits your user PATH.

site-web needs the wasm32-unknown-unknown target. It installs the wasm-bindgen CLI
of the version Cargo.lock holds when that one is missing.

site-parity needs Node, a site built from the same index (registry/index.json unless given)
and what site-web wrote.

votes needs `npx wrangler login`. D1_WHERE=--local uses the database of `wrangler dev`.

release-thanks asks GitHub with the gh CLI which pull request each commit came from, for
GITHUB_REPOSITORY or else rustyardorg/rustyard. merge-thanks reads that repository's merged
pull requests the same way, and prints nothing for the team, bots and unmerged ones.

packages takes nfpm from PATH, or on Linux downloads the pinned version and checks it.

macos-app signs ad hoc unless MACOS_SIGN_IDENTITY names a Developer ID Application
identity (name or SHA-1 hash), looked up in MACOS_KEYCHAIN when that is set. With an
identity it also notarizes, using NOTARY_PROFILE (saved with `xcrun notarytool
store-credentials`) or an App Store Connect API key in NOTARY_KEY_PATH, NOTARY_KEY_ID
and NOTARY_ISSUER_ID; with neither the app is signed but not notarized.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["set-version", version] => set_version::run(&workspace_root(), version),
        ["comments", paths @ ..] => comments::run(&workspace_root(), paths),
        ["e2e", rustyard] => e2e::run(Path::new(rustyard)).map_err(|e| format!("FAILED: {e}")),
        ["packages", tag, target, rustyard, out] => {
            packages::run(&workspace_root(), tag, target, Path::new(rustyard), Path::new(out))
        }
        ["macos-app", version, arm, intel, out] => macos_app::run(
            &workspace_root(),
            version,
            Path::new(arm),
            Path::new(intel),
            Path::new(out),
        ),
        ["site-web"] => site_web::run(&workspace_root()),
        ["site-parity", rustyard, site, web, index @ ..] if index.len() <= 1 => site_parity::run(
            &workspace_root(),
            Path::new(rustyard),
            Path::new(site),
            Path::new(web),
            index.first().map(Path::new),
        ),
        ["votes", args @ ..] => votes::run(&workspace_root(), args),
        ["release-thanks", range] => release_thanks::run(range),
        ["merge-thanks", number] => merge_thanks::run(number),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
