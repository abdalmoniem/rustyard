use super::fits_main::{MAIN, fetch, line, output, repository};
use super::incumbents_added::incumbents_added;
use rustyard_core::manifest::is_valid_id;
use rustyard_core::net::hex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const INCUMBENTS: &str = "registry/incumbents.toml";
const MAX_MANIFEST: usize = 65_536;
const MAX_INCUMBENTS: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(super) struct Changed {
    pub(super) status: String,
    pub(super) filename: String,
    #[serde(default)]
    pub(super) previous_filename: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
struct Submitted {
    apps: BTreeSet<String>,
    manifests: BTreeSet<String>,
    others: Vec<String>,
    incumbents: bool,
    all_added: bool,
}

pub(super) fn manifest_id(path: &str) -> Option<&str> {
    path.strip_prefix("registry/apps/")?
        .strip_suffix(".toml")
        .filter(|id| is_valid_id(id))
}

fn app_of(path: &str) -> Result<Option<&str>, String> {
    let lower = path.to_ascii_lowercase();
    if lower != "registry/apps" && !lower.starts_with("registry/apps/") {
        return Ok(None);
    }
    manifest_id(path).map(Some).ok_or_else(|| {
        format!("{path:?} is not a manifest: registry/apps holds only <id>.toml, with lowercase letters, digits, - _ .")
    })
}

fn read_list(text: &str, expected: usize) -> Result<Vec<Changed>, String> {
    let files = serde_json::Deserializer::from_str(text)
        .into_iter()
        .collect::<Result<Vec<Changed>, _>>()
        .map_err(|e| format!("the pull request's files: {e}"))?;
    let listed: BTreeSet<&str> = files.iter().map(|f| f.filename.as_str()).collect();
    if listed.is_empty() || listed.len() < expected {
        return Err(format!(
            "GitHub listed {} of the pull request's {expected} changed files, so what it changes is not known",
            listed.len()
        ));
    }
    Ok(files)
}

fn sort(files: &[Changed]) -> Result<Submitted, String> {
    let mut found = Submitted {
        all_added: true,
        ..Submitted::default()
    };
    for f in files {
        if !matches!(
            f.status.as_str(),
            "added" | "removed" | "modified" | "renamed" | "copied" | "changed" | "unchanged"
        ) {
            return Err(format!("{:?}: unknown change {:?}", f.filename, f.status));
        }
        let app = app_of(&f.filename)?;
        let before = f.previous_filename.as_deref().map(app_of).transpose()?.flatten();
        found.apps.extend(app.into_iter().chain(before).map(str::to_string));
        if f.status != "removed" {
            found.manifests.extend(app.map(str::to_string));
        }
        match (f.status.as_str(), app) {
            ("added", Some(_)) => {}
            ("modified", None) if f.filename == INCUMBENTS => found.incumbents = true,
            _ => {
                found.all_added &= app.is_none() && before.is_none();
                found
                    .others
                    .extend(f.previous_filename.iter().chain([&f.filename]).cloned());
            }
        }
    }
    found.all_added &= !found.apps.is_empty();
    Ok(found)
}

pub(super) fn pull_request_files(repo: &str, pr: &str, head: &str, branch: &str) -> Result<Vec<Changed>, String> {
    let list = output(
        "gh",
        &[
            "api",
            &format!("repos/{repo}/pulls/{pr}/files?per_page=100"),
            "--paginate",
            "--jq",
            ".[] | {status, filename, previous_filename} | @json",
        ],
    )?;
    let facts = line(
        "gh",
        &[
            "api",
            &format!("repos/{repo}/pulls/{pr}"),
            "--jq",
            "[.changed_files, .head.sha, .base.ref] | @tsv",
        ],
    )?;
    let count = file_count(&facts, head, branch)?;
    read_list(std::str::from_utf8(&list).map_err(|e| e.to_string())?, count)
}

fn file_count(facts: &str, head: &str, branch: &str) -> Result<usize, String> {
    let facts: Vec<&str> = facts.split('\t').collect();
    let [count, now, into] = facts.as_slice() else {
        return Err("GitHub did not describe the pull request".into());
    };
    if *now != head {
        return Err(format!("the pull request moved from {head} to {now}"));
    }
    if *into != branch {
        return Err(format!("the pull request goes into {into:?} and not into {branch:?}"));
    }
    count
        .parse()
        .map_err(|_| "GitHub did not say how many files the pull request changes".to_string())
}

pub(super) struct Base<'a> {
    pub(super) branch: &'a str,
    pub(super) commit: &'a str,
}

pub(super) fn submitted(pr: &str, base: &Base, head: &str, to: &Path, others: &Path) -> Result<(), Vec<String>> {
    let found = read_pull_request(pr, base, head, to, others).map_err(|e| vec![e])?;
    println!("{found}");
    Ok(())
}

fn read_pull_request(pr: &str, base: &Base, head: &str, to: &Path, others: &Path) -> Result<String, String> {
    let repo = repository();
    let mut found = sort(&pull_request_files(&repo, pr, head, base.branch)?)?;
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    fetch(head, true)?;
    let mut hash = Sha256::new();
    let mut manifests: Vec<PathBuf> = Vec::new();
    for id in &found.manifests {
        let text = show(head, &format!("registry/apps/{id}.toml"), MAX_MANIFEST)?;
        hash.update(format!("== {id}\n"));
        hash.update(&text);
        let path = to.join(format!("{id}.toml"));
        write(&path, &text)?;
        manifests.push(path);
    }
    if found.incumbents && !only_adds_named_programs(&repo, base.commit, head, to, &manifests)? {
        found.others.push(INCUMBENTS.into());
    }
    write(
        others,
        found
            .others
            .iter()
            .map(|f| format!("{}\n", plain_line(f)))
            .collect::<String>()
            .as_bytes(),
    )?;
    hash.update(format!("{:?}{:?}", found.apps, found.others));
    Ok(outputs(&found, base.branch, &hex(&hash.finalize())[..16]))
}

fn plain_line(path: &str) -> String {
    path.replace(char::is_control, " ")
}

fn outputs(found: &Submitted, branch: &str, input: &str) -> String {
    format!(
        "apps={}\nonly_new={}\nall_added={}\ninput={input}",
        found.apps.len(),
        branch == MAIN && !found.apps.is_empty() && found.others.is_empty(),
        found.all_added
    )
}

fn only_adds_named_programs(
    repo: &str,
    base: &str,
    head: &str,
    to: &Path,
    manifests: &[PathBuf],
) -> Result<bool, String> {
    let compare = format!("repos/{repo}/compare/{base}...{head}");
    let merge_base = line("gh", &["api", &compare, "--jq", ".merge_base_commit.sha"])?;
    fetch(&merge_base, true)?;
    let beside = |name: &str| to.with_file_name(name);
    let (before, after) = (beside("incumbents-base.toml"), beside("incumbents-head.toml"));
    write(&before, &show(&merge_base, INCUMBENTS, MAX_INCUMBENTS)?)?;
    write(&after, &show(head, INCUMBENTS, MAX_INCUMBENTS)?)?;
    let manifests: Vec<String> = manifests.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let manifests: Vec<&str> = manifests.iter().map(String::as_str).collect();
    Ok(incumbents_added(&before, &after, &manifests).is_ok())
}

fn show(commit: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
    let text = output("git", &["show", &format!("{commit}:{path}")])?;
    if text.len() > max {
        return Err(format!("{path} is larger than {max} bytes"));
    }
    Ok(text)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(status: &str, filename: &str, previous: Option<&str>) -> Changed {
        Changed {
            status: status.into(),
            filename: filename.into(),
            previous_filename: previous.map(str::to_string),
        }
    }

    fn sorted(files: &[(&str, &str)]) -> Result<Submitted, String> {
        sort(&files.iter().map(|(s, f)| changed(s, f, None)).collect::<Vec<_>>())
    }

    fn apps(found: &Submitted) -> Vec<&str> {
        found.apps.iter().map(String::as_str).collect()
    }

    #[test]
    fn every_manifest_path_is_checked() {
        for status in ["added", "modified", "removed", "changed", "copied"] {
            for id in ["tool", "some_app", "a.b", "a-1"] {
                let found = sorted(&[(status, &format!("registry/apps/{id}.toml"))]).unwrap();
                assert_eq!(apps(&found), [id], "{status}");
                assert_eq!(found.manifests.contains(id), status != "removed", "{status}");
                assert_eq!(found.others.is_empty(), status == "added", "{status}");
                assert_eq!(found.all_added, status == "added", "{status}");
            }
        }
        for path in [
            "registry/apps",
            "registry/apps/Tool.toml",
            "registry/apps/a/b.toml",
            "registry/apps/tool.TOML",
            "registry/apps/tool.toml ",
            "registry/apps/.hidden.toml",
            "registry/apps/tool.json",
            "registry/Apps/tool.toml",
        ] {
            assert!(sorted(&[("added", path)]).is_err(), "{path}");
            assert!(
                sort(&[changed("renamed", "docs/x.toml", Some(path))]).is_err(),
                "{path}"
            );
        }

        let renamed = sort(&[changed(
            "renamed",
            "registry/apps/new.toml",
            Some("registry/apps/old.toml"),
        )])
        .unwrap();
        assert_eq!(apps(&renamed), ["new", "old"]);
        assert_eq!(renamed.manifests, BTreeSet::from(["new".to_string()]));
        assert_eq!(renamed.others, ["registry/apps/old.toml", "registry/apps/new.toml"]);
        assert!(!renamed.all_added);
        let away = sort(&[changed("renamed", "docs/x.toml", Some("registry/apps/old.toml"))]).unwrap();
        assert_eq!(apps(&away), ["old"]);

        assert!(sorted(&[("vanished", "registry/apps/tool.toml")]).is_err());
    }

    #[test]
    fn a_list_that_may_be_incomplete_is_an_error() {
        let one = r#"{"status":"added","filename":"registry/apps/a.toml","previous_filename":null}"#;
        let two = r#"{"status":"modified","filename":"README.md"}"#;
        assert_eq!(read_list(&format!("{one}\n{two}\n"), 2).unwrap().len(), 2);
        assert!(read_list(&format!("{one}\n{two}\n"), 3).is_err());
        assert!(read_list(&format!("{one}\n{one}\n"), 2).is_err());
        assert!(read_list("", 0).is_err());
        assert!(read_list(&one[..40], 1).is_err());
        assert!(read_list(r#"{"message":"Server Error"}"#, 1).is_err());
    }

    #[test]
    fn the_file_list_counts_only_for_the_commit_and_the_branch_that_were_asked_for() {
        let read = |facts| file_count(facts, "abc", MAIN);
        assert_eq!(read("2\tabc\tmain"), Ok(2));
        for facts in ["2\tdef\tmain", "2\tabc\tsite/vote", "2\tabc", "x\tabc\tmain", ""] {
            assert!(read(facts).is_err(), "{facts:?}");
        }
    }

    fn only_new(files: &[Changed]) -> bool {
        sort(files).is_ok_and(|found| outputs(&found, MAIN, "x").contains("only_new=true"))
    }

    #[test]
    fn only_manifest_changes_are_approved() {
        let app = changed("added", "registry/apps/a.toml", None);
        assert!(only_new(std::slice::from_ref(&app)));
        assert!(!only_new(&[]));
        let elsewhere = outputs(&sort(std::slice::from_ref(&app)).unwrap(), "site/vote", "x");
        assert!(elsewhere.contains("only_new=false"), "{elsewhere}");
        assert!(read_list("", 0).is_err());
        for (status, file) in [
            ("added", ".github/workflows/ci.yml"),
            ("modified", ".github/workflows/registry.yml"),
            ("removed", ".github/workflows/review.yml"),
            ("modified", ".github/triage/turn.cjs"),
            ("added", ".github/actions/x/action.yml"),
            ("added", "scripts/run.sh"),
            ("modified", "Cargo.toml"),
            ("modified", "Cargo.lock"),
            ("added", ".cargo/config.toml"),
            ("modified", "rust-toolchain.toml"),
            ("added", "crates/core/build.rs"),
            ("modified", "crates/core/src/lib.rs"),
            ("modified", "registry/apps/b.toml"),
            ("removed", "registry/apps/b.toml"),
            ("added", "registry/claims/a.toml"),
            ("modified", "registry/claims/b.toml"),
            ("modified", "registry/features.toml"),
            ("modified", "registry/security.toml"),
            ("added", "registry/incumbents.toml"),
            ("removed", "registry/incumbents.toml"),
            ("added", "README.md"),
        ] {
            let other = changed(status, file, None);
            assert!(!only_new(std::slice::from_ref(&other)), "{status} {file}");
            assert!(!only_new(&[app.clone(), other]), "{status} {file} beside a new app");
        }
        for (from, to) in [
            ("registry/apps/b.toml", "registry/apps/c.toml"),
            ("docs/x.toml", "registry/apps/c.toml"),
            ("registry/apps/b.toml", "docs/x.toml"),
        ] {
            assert!(
                !only_new(&[app.clone(), changed("renamed", to, Some(from))]),
                "{from} {to}"
            );
        }
        every_job_that_approves_runs_asks_for_only_new_apps();
    }

    fn every_job_that_approves_runs_asks_for_only_new_apps() {
        let workflow = include_str!("../../../../../.github/workflows/review.yml");
        let (_, jobs) = workflow.split_once("\njobs:\n").unwrap();
        let mut job = String::new();
        let mut found: Vec<String> = Vec::new();
        for line in jobs.lines() {
            if line.starts_with("  ") && !line.starts_with("   ") && line.ends_with(':') {
                found.push(std::mem::take(&mut job));
            }
            job.push_str(line);
            job.push('\n');
        }
        found.push(job);
        let approving: Vec<&String> = found.iter().filter(|j| j.contains("/approve")).collect();
        assert!(!approving.is_empty());
        for job in approving {
            let conditions: Vec<&str> = job.lines().filter_map(|l| l.strip_prefix("    if: ")).collect();
            assert_eq!(conditions, ["needs.review.outputs.only_new == 'true'"], "{job}");
            assert!(!job.contains("actions/checkout"), "{job}");
            assert!(job.contains(r#"!= "open main $SHA" ]"#), "{job}");
        }
    }

    #[test]
    fn a_pull_request_without_an_app_has_none_and_one_with_more_than_apps_says_so() {
        let docs = sorted(&[("modified", "README.md")]).unwrap();
        assert_eq!(
            outputs(&docs, MAIN, "x"),
            "apps=0\nonly_new=false\nall_added=false\ninput=x"
        );
        let new = sorted(&[("added", "registry/apps/a.toml"), ("modified", INCUMBENTS)]).unwrap();
        assert!(new.incumbents);
        assert_eq!(
            outputs(&new, MAIN, "x"),
            "apps=1\nonly_new=true\nall_added=true\ninput=x"
        );
        let more = sorted(&[("added", "registry/apps/a.toml"), ("added", "worker/x.js")]).unwrap();
        assert_eq!(
            outputs(&more, MAIN, "x"),
            "apps=1\nonly_new=false\nall_added=true\ninput=x"
        );
        let replaced = sorted(&[("removed", INCUMBENTS)]).unwrap();
        assert_eq!(replaced.others, [INCUMBENTS]);
    }
}
