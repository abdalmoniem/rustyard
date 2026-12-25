use app_check::{before_source, review_files, sandbox_report, verdict};
use build::{attach, build};
use claims::{quotes, suggest_claims};
use fits_main::fits_main;
use incumbents_added::incumbents_added;
use objections::objections;
use published_file::published_file;
use release_record::{outdated, same_release};
use resolve::check;
use rustyard_core::policy::{now_secs, rfc3339};
use std::path::Path;
use std::process::ExitCode;
use submitted::{Base, submitted};
use validate::{partials, print_valid};

#[path = "rustyard-registry/advisories.rs"]
mod advisories;
#[path = "rustyard-registry/app_check.rs"]
mod app_check;
#[path = "rustyard-registry/audit.rs"]
mod audit;
#[path = "rustyard-registry/build.rs"]
mod build;
#[path = "rustyard-registry/claims.rs"]
mod claims;
#[path = "rustyard-registry/fits_main.rs"]
mod fits_main;
#[path = "rustyard-registry/flagged.rs"]
mod flagged;
#[path = "rustyard-registry/icon.rs"]
mod icon;
#[path = "rustyard-registry/incumbents_added.rs"]
mod incumbents_added;
#[path = "rustyard-registry/json.rs"]
mod json;
#[path = "rustyard-registry/new_projects.rs"]
mod new_projects;
#[path = "rustyard-registry/new_releases.rs"]
mod new_releases;
#[path = "rustyard-registry/objections.rs"]
mod objections;
#[path = "rustyard-registry/package_names.rs"]
mod package_names;
#[path = "rustyard-registry/published_file.rs"]
mod published_file;
#[path = "rustyard-registry/reconcile.rs"]
mod reconcile;
#[path = "rustyard-registry/release_files.rs"]
mod release_files;
#[path = "rustyard-registry/release_record.rs"]
mod release_record;
#[path = "rustyard-registry/resolve.rs"]
mod resolve;
#[path = "rustyard-registry/review.rs"]
mod review;
#[path = "rustyard-registry/rolling.rs"]
mod rolling;
#[path = "rustyard-registry/source_commit.rs"]
mod source_commit;
#[path = "rustyard-registry/submitted.rs"]
mod submitted;
#[cfg(test)]
#[path = "rustyard-registry/test_support.rs"]
mod test_support;
#[path = "rustyard-registry/validate.rs"]
mod validate;
#[path = "rustyard-registry/verified.rs"]
mod verified;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["validate", dir] => print_valid(Path::new(dir)),
        ["build", dir, out, rest @ ..] => match build_options(rest) {
            Some(o) => build(Path::new(dir), Path::new(out), &o),
            None => Err(vec![
                "usage: build <dir> <out.json> [previous.json] [--full] [--releases] [--sample N] [--compat compat.json]".into(),
            ]),
        },
        ["check", dir, ids @ ..] => check(Path::new(dir), ids),
        ["review", dir, out, files @ ..] => review_files(Path::new(dir), Path::new(out), files),
        ["sandbox", review, runs, out] => sandbox_report(Path::new(review), Path::new(runs), Path::new(out)),
        ["bait"] => {
            for b in audit::BAIT {
                println!("{b}");
            }
            Ok(())
        }
        ["before-source", review, parts, out] => before_source(Path::new(review), Path::new(parts), Path::new(out)),
        ["verdict", review, parts, others, out, apps, flags @ ..]
            if flags.iter().all(|f| ["--auto", "--merge-clean"].contains(f)) =>
        {
            verdict(
                Path::new(review),
                Path::new(parts),
                Path::new(others),
                Path::new(out),
                apps,
                flags,
            )
        }
        ["partials", base, dir, ids @ ..] => partials(Path::new(base), Path::new(dir), ids, &rfc3339(now_secs())[..10]),
        ["suggest", dir, index, rest @ ..] => match suggest_options(rest) {
            Some(o) => suggest_claims(Path::new(dir), Path::new(index), &o),
            None => Err(vec![
                "usage: suggest <dir> <index.json> [<id>...] [--write | --ignore-claims]".into(),
            ]),
        },
        ["quotes", dir, ids @ ..] => quotes(Path::new(dir), ids),
        ["attach", dir, index, out] => attach(Path::new(dir), Path::new(index), Path::new(out)),
        ["incumbents-added", base, head, apps @ ..] => incumbents_added(Path::new(base), Path::new(head), apps),
        ["submitted", pr, branch, commit, head, to, others] => {
            submitted(pr, &Base { branch, commit }, head, Path::new(to), Path::new(others))
        }
        ["same-release", dir, comment, files @ ..] => same_release(Path::new(dir), Path::new(comment), files),
        ["outdated", dir, comment, files @ ..] => outdated(Path::new(dir), Path::new(comment), files),
        ["fits-main", pr] => fits_main(pr),
        ["objections", pr, head] => objections(pr, head),
        ["published-file", name, out] => published_file(name, Path::new(out)).map_err(|e| vec![e]),
        _ => Err(vec![
            "usage: rustyard-registry validate <dir> | build <dir> <out.json> [previous.json] [--full] [--releases] [--sample N] [--compat compat.json] | check <dir> [<id>...] | review <dir> <out.json> <manifest.toml>... | sandbox <review.json> <runs-dir> <out.json> | before-source <review.json> <parts-dir> <out.json> | verdict <review.json> <parts-dir> <other-files.txt> <out.md> <apps> [--auto] [--merge-clean] | partials <base-dir> <dir> [<id>...] | suggest <dir> <index.json> [<id>...] [--write | --ignore-claims] | quotes <dir> [<id>...] | attach <dir> <index.json> <out.json> | incumbents-added <base.toml> <head.toml> <app.toml>... | submitted <pull-request> <base-branch> <base-commit> <head-commit> <manifests-dir> <other-files.txt> | same-release <dir> <comment.md> <manifest.toml>... | outdated <dir> <comment.md> <manifest.toml>... | fits-main <pull-request> | objections <pull-request> <head-commit> | published-file <name> <out>"
                .into(),
        ]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            for e in &errors {
                eprintln!("error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

struct BuildOptions<'a> {
    previous: Option<&'a Path>,
    full: bool,
    releases: bool,
    sample: usize,
    compat: Option<&'a Path>,
}

fn build_options<'a>(args: &[&'a str]) -> Option<BuildOptions<'a>> {
    let mut o = BuildOptions {
        previous: None,
        full: false,
        releases: false,
        sample: 0,
        compat: None,
    };
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            "--full" => o.full = true,
            "--releases" => o.releases = true,
            "--sample" => o.sample = args.next()?.parse().ok()?,
            "--compat" => o.compat = Some(Path::new(args.next()?)),
            flag if flag.starts_with("--") => return None,
            previous if o.previous.is_none() => o.previous = Some(Path::new(previous)),
            _ => return None,
        }
    }
    Some(o)
}

struct SuggestOptions<'a> {
    ids: Vec<&'a str>,
    write: bool,
    ignore_claims: bool,
}

fn suggest_options<'a>(args: &[&'a str]) -> Option<SuggestOptions<'a>> {
    let mut o = SuggestOptions {
        ids: Vec::new(),
        write: false,
        ignore_claims: false,
    };
    for arg in args {
        match *arg {
            "--write" => o.write = true,
            "--ignore-claims" => o.ignore_claims = true,
            flag if flag.starts_with("--") => return None,
            id => o.ids.push(id),
        }
    }
    (!(o.write && o.ignore_claims)).then_some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_made_without_the_claims_cannot_be_written() {
        let o = suggest_options(&["one", "two", "--write"]).unwrap();
        assert_eq!(o.ids, ["one", "two"]);
        assert!(o.write && !o.ignore_claims);
        assert!(suggest_options(&["one", "--ignore-claims"]).is_some_and(|o| o.ignore_claims));
        assert!(suggest_options(&["one", "--write", "--ignore-claims"]).is_none());
        assert!(suggest_options(&["--force"]).is_none());
    }

    #[test]
    fn build_takes_previous_full_sample_and_compat_in_any_order() {
        let o = build_options(&["prev.json", "--compat", "compat.json", "--full", "--sample", "40"]).unwrap();
        assert_eq!(o.previous, Some(Path::new("prev.json")));
        assert_eq!(o.compat, Some(Path::new("compat.json")));
        assert!(o.full && !o.releases);
        assert!(build_options(&["prev.json", "--releases"]).unwrap().releases);
        assert_eq!(o.sample, 40);
        assert_eq!(build_options(&[]).unwrap().sample, 0);
        assert!(build_options(&["--sample"]).is_none());
        assert!(build_options(&["--sample", "many"]).is_none());
        assert!(build_options(&["--compat"]).is_none());
        assert!(build_options(&["a.json", "b.json"]).is_none());
        assert!(build_options(&["--fast"]).is_none());
    }
}
