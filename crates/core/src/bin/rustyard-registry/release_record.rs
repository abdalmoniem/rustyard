use super::audit::{AppReview, plain};
use super::resolve::enrich;
use super::review::{File, files, with_hashes};
use super::source_commit::short;
use rustyard_core::github;
use rustyard_core::manifest::Manifest;
use rustyard_core::policy::Policy;
use rustyard_core::virustotal;
use serde::{Deserialize, Serialize};
use std::path::Path;

const START: &str = "<!-- rustyard-review-release: ";
const END: &str = " -->";
const RECHECK: &str = "Add the `recheck` label to check what it offers now.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    app: String,
    tag: Option<String>,
    commit: Option<String>,
    files: Vec<(String, Option<String>)>,
}

impl Record {
    fn new(app: &str, tag: Option<&str>, commit: Option<&str>, files: &[(String, Option<String>)]) -> Record {
        let mut files = files.to_vec();
        files.sort();
        Record {
            app: app.into(),
            tag: tag.map(str::to_string),
            commit: commit.map(str::to_string),
            files,
        }
    }
}

pub(super) fn marker(apps: &[AppReview]) -> String {
    let records: Vec<Record> = apps
        .iter()
        .filter_map(|a| {
            let t = a.target.as_ref()?;
            let files: Vec<_> = t.files.iter().map(|f| (f.name.clone(), f.sha256.clone())).collect();
            Some(Record::new(&a.id, t.tag.as_deref(), t.commit.as_deref(), &files))
        })
        .collect();
    let json = serde_json::to_string(&records).unwrap_or_default();
    let json = json.replace('<', "\\u003c").replace('>', "\\u003e");
    format!("{START}{json}{END}\n")
}

fn read(comment: &str) -> Result<Vec<Record>, String> {
    let line = comment
        .lines()
        .find_map(|l| l.strip_prefix(START)?.strip_suffix(END))
        .ok_or_else(|| format!("The New app check comment does not say which release it checked. {RECHECK}"))?;
    serde_json::from_str(line).map_err(|e| format!("The release in the New app check comment: {e}. {RECHECK}"))
}

fn difference(checked: &[Record], now: &Record) -> Option<String> {
    let app = plain(&now.app);
    let Some(was) = checked.iter().find(|r| r.app == now.app) else {
        return Some(format!("{app}: the New app check has not checked it. {RECHECK}"));
    };
    let name = |v: &Option<String>| v.as_deref().map_or("none".to_string(), plain);
    let commit = |v: &Option<String>| v.as_deref().map_or("unknown".to_string(), |c| plain(&short(c)));
    let changed = if was.tag != now.tag {
        format!(
            "release {} is out, and the check was of {}",
            name(&now.tag),
            name(&was.tag)
        )
    } else if was.tag.is_some() && (was.commit.is_none() || was.commit != now.commit) {
        format!(
            "tag {} points at commit {}, and the check was of {}",
            name(&now.tag),
            commit(&now.commit),
            commit(&was.commit)
        )
    } else if let Some((file, _)) = was.files.iter().chain(&now.files).find(|(_, sha)| sha.is_none()) {
        format!("{} has no known hash to compare", plain(file))
    } else if was.files != now.files {
        let new = now.files.iter().filter(|f| !was.files.contains(f));
        let gone = was.files.iter().filter(|f| !now.files.contains(f));
        let mut names: Vec<String> = new.chain(gone).map(|(n, _)| plain(n)).collect();
        names.sort();
        names.dedup();
        format!("its files changed since the check: {}", names.join(", "))
    } else {
        return None;
    };
    Some(format!("{app}: {changed}. {RECHECK}"))
}

pub(super) fn same_release(dir: &Path, comment: &Path, manifests: &[&str]) -> Result<(), Vec<String>> {
    let text = std::fs::read_to_string(comment).map_err(|e| vec![format!("{}: {e}", comment.display())])?;
    let checked = read(&text).map_err(|e| vec![e])?;
    let policy = match std::fs::read_to_string(dir.join("security.toml")) {
        Ok(t) => Policy::parse(&t).map_err(|e| vec![format!("security.toml: {e}")])?,
        Err(_) => Policy::default(),
    };
    if manifests.is_empty() {
        return Err(vec!["No manifest to compare.".into()]);
    }
    let differences: Vec<String> = manifests
        .iter()
        .filter_map(|path| match current(Path::new(path), &policy) {
            Ok(now) => difference(&checked, &now),
            Err(e) => Some(format!("{}: {}", plain(path), plain(&e))),
        })
        .collect();
    if differences.is_empty() {
        println!("The current releases are the ones the New app check checked.");
        return Ok(());
    }
    Err(differences)
}

fn current(path: &Path, policy: &Policy) -> Result<Record, String> {
    let id = path.file_stem().and_then(|s| s.to_str()).ok_or("not a manifest")?;
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let resolved = enrich(Manifest::parse(&text, id)?, policy)?.ok_or("every recent release is blocked")?;
    let app = &resolved.app;
    let (owner, repo) = app.manifest.github().ok_or("not a GitHub repository")?;
    let tag = app.meta.latest_version.as_deref();
    let commit = match tag {
        Some(tag) => github::tag_commit(owner, repo, tag).map_err(|e| e.to_string())?,
        None => None,
    };
    let files: Vec<File> = with_hashes(files(&app.manifest, &app.meta.assets), &mut |url| {
        virustotal::download(url).map_err(|e| e.to_string())
    });
    let files: Vec<_> = files.into_iter().map(|f| (f.name, f.sha256)).collect();
    Ok(Record::new(id, tag, commit.as_deref(), &files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{FileRef, Target};

    fn reviewed(tag: &str, commit: Option<&str>, files: &[(&str, Option<&str>)]) -> AppReview {
        AppReview {
            id: "tool".into(),
            added: true,
            markdown: String::new(),
            checks: Vec::new(),
            notes: String::new(),
            maker: None,
            target: Some(Target {
                owner: "a".into(),
                repo: "tool".into(),
                tag: Some(tag.into()),
                commit: commit.map(str::to_string),
                downloads: true,
                linux: None,
                files: files
                    .iter()
                    .map(|(name, sha)| FileRef {
                        name: name.to_string(),
                        url: format!("https://example.com/{name}"),
                        sha256: sha.map(str::to_string),
                    })
                    .collect(),
            }),
        }
    }

    fn now(tag: &str, commit: Option<&str>, files: &[(&str, Option<&str>)]) -> Record {
        let files: Vec<_> = files
            .iter()
            .map(|(n, s)| (n.to_string(), s.map(str::to_string)))
            .collect();
        Record::new("tool", Some(tag), commit, &files)
    }

    #[test]
    fn a_newer_release_stops_the_merge() {
        let files = [("b.zip", Some("22")), ("a.zip", Some("11"))];
        let app = reviewed("v1", Some("c1"), &files);
        let comment = format!("<!-- rustyard-review -->\n{}## New app check\n", marker(&[app]));
        let checked = read(&comment).unwrap();
        let differs = |now: Record| difference(&checked, &now);

        assert_eq!(differs(now("v1", Some("c1"), &files)), None);
        for (other, says) in [
            (
                now("v2", Some("c2"), &files),
                "release v2 is out, and the check was of v1",
            ),
            (now("v1", Some("c2"), &files), "tag v1 points at commit c2"),
            (now("v1", None, &files), "tag v1 points at commit unknown"),
            (
                now("v1", Some("c1"), &[("a.zip", Some("33")), ("b.zip", Some("22"))]),
                "its files changed since the check: a.zip",
            ),
            (
                now("v1", Some("c1"), &files[..1]),
                "its files changed since the check: a.zip",
            ),
            (
                now("v1", Some("c1"), &[("a.zip", None), files[0]]),
                "a.zip has no known hash",
            ),
        ] {
            let why = differs(other).unwrap();
            assert!(why.contains(says) && why.contains("`recheck` label"), "{why}");
        }
        let mut other = now("v1", Some("c1"), &files);
        other.app = "other".into();
        assert!(differs(other).unwrap().contains("has not checked it"));
    }

    #[test]
    fn a_file_or_commit_that_was_unknown_at_the_check_is_never_the_same() {
        for app in [
            reviewed("v1", None, &[("a.zip", Some("11"))]),
            reviewed("v1", Some("c1"), &[("a.zip", None)]),
        ] {
            let same = Record::new(
                "tool",
                Some("v1"),
                app.target.as_ref().unwrap().commit.as_deref(),
                &[("a.zip".into(), app.target.as_ref().unwrap().files[0].sha256.clone())],
            );
            let checked = read(&marker(&[app])).unwrap();
            assert!(difference(&checked, &same).is_some());
        }
    }

    #[test]
    fn a_comment_without_the_record_stops_the_merge_and_a_tag_cannot_end_it() {
        assert!(read("<!-- rustyard-review -->\n## New app check\n").is_err());
        assert!(read(&format!("{START}not json{END}")).is_err());
        let app = reviewed("v1 --><b>", Some("c1"), &[]);
        let text = marker(&[app]);
        assert_eq!(text.matches("-->").count(), 1);
        assert_eq!(read(&text).unwrap()[0].tag.as_deref(), Some("v1 --><b>"));
    }
}
