use super::audit::{AppReview, plain};
use super::resolve::enrich;
use super::review::{File, files, with_hashes};
use super::source_commit::short;
use rustyard_core::github;
use rustyard_core::manifest::Manifest;
use rustyard_core::net::hex;
use rustyard_core::policy::Policy;
use rustyard_core::virustotal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;

const START: &str = "<!-- rustyard-review-release: ";
const END: &str = " -->";
const RECHECKED: &str = "<!-- rustyard-review-rechecked:";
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

    fn release_key(&self) -> String {
        let release = format!("{}\n{:?}", self.app, self.tag);
        hex(&Sha256::digest(release))[..12].to_string()
    }
}

fn next_recheck(comment: &str, changed: &[Record]) -> Option<String> {
    let mut keys: BTreeSet<String> = comment
        .lines()
        .filter_map(|l| l.strip_prefix(RECHECKED)?.strip_suffix(END))
        .flat_map(str::split_whitespace)
        .map(str::to_string)
        .collect();
    let before = keys.len();
    keys.extend(changed.iter().map(Record::release_key));
    let all: Vec<String> = keys.into_iter().collect();
    (all.len() > before).then(|| format!("{RECHECKED} {}{END}", all.join(" ")))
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

#[derive(Debug, PartialEq)]
enum Since {
    Same,
    Changed(String),
    Unknown(String),
}

fn since(was: &Record, now: &Record) -> Since {
    let name = |v: &Option<String>| v.as_deref().map_or("none".to_string(), plain);
    if was.tag != now.tag {
        return Since::Changed(format!(
            "release {} is out, and the check was of {}",
            name(&now.tag),
            name(&was.tag)
        ));
    }
    if was.tag.is_some() {
        match (&was.commit, &now.commit) {
            (Some(before), Some(after)) if before == after => {}
            (Some(before), Some(after)) => {
                return Since::Changed(format!(
                    "tag {} points at commit {}, and the check was of {}",
                    name(&now.tag),
                    plain(&short(after)),
                    plain(&short(before))
                ));
            }
            _ => return Since::Unknown(format!("the commit of tag {} is not known", name(&now.tag))),
        }
    }
    let differs = |file: &(String, Option<String>), others: &[(String, Option<String>)]| {
        !others
            .iter()
            .any(|(n, sha)| *n == file.0 && (sha.is_none() || file.1.is_none() || *sha == file.1))
    };
    let new = now.files.iter().filter(|f| differs(f, &was.files));
    let gone = was.files.iter().filter(|f| differs(f, &now.files));
    let changed: BTreeSet<String> = new.chain(gone).map(|(n, _)| plain(n)).collect();
    if !changed.is_empty() {
        let names: Vec<String> = changed.into_iter().collect();
        return Since::Changed(format!("its files changed since the check: {}", names.join(", ")));
    }
    match was.files.iter().chain(&now.files).find(|(_, sha)| sha.is_none()) {
        Some((file, _)) => Since::Unknown(format!("{} has no known hash to compare", plain(file))),
        None => Since::Same,
    }
}

fn difference(checked: &[Record], now: &Record) -> Option<String> {
    let app = plain(&now.app);
    let Some(was) = checked.iter().find(|r| r.app == now.app) else {
        return Some(format!("{app}: the New app check has not checked it. {RECHECK}"));
    };
    match since(was, now) {
        Since::Same => None,
        Since::Changed(why) | Since::Unknown(why) => Some(format!("{app}: {why}. {RECHECK}")),
    }
}

fn read_comment(path: &Path) -> Result<String, Vec<String>> {
    std::fs::read_to_string(path).map_err(|e| vec![format!("{}: {e}", path.display())])
}

fn read_policy(dir: &Path) -> Result<Policy, Vec<String>> {
    match std::fs::read_to_string(dir.join("security.toml")) {
        Ok(t) => Policy::parse(&t).map_err(|e| vec![format!("security.toml: {e}")]),
        Err(_) => Ok(Policy::default()),
    }
}

pub(super) fn same_release(dir: &Path, comment: &Path, manifests: &[&str]) -> Result<(), Vec<String>> {
    let checked = read(&read_comment(comment)?).map_err(|e| vec![e])?;
    let policy = read_policy(dir)?;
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

pub(super) fn outdated(dir: &Path, comment: &Path, manifests: &[&str]) -> Result<(), Vec<String>> {
    let comment = read_comment(comment)?;
    let checked = read(&comment).map_err(|e| vec![e])?;
    let policy = read_policy(dir)?;
    let changed = changed(&checked, manifests, &mut |path| current(path, &policy))?;
    println!("outdated={}", !changed.is_empty());
    println!("recheck={}", next_recheck(&comment, &changed).unwrap_or_default());
    Ok(())
}

fn changed(
    checked: &[Record],
    manifests: &[&str],
    current: &mut dyn FnMut(&Path) -> Result<Record, String>,
) -> Result<Vec<Record>, Vec<String>> {
    let mut changed = Vec::new();
    let mut unread = Vec::new();
    for path in manifests.iter().map(Path::new) {
        let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let Some(was) = checked.iter().find(|r| r.app == id) else {
            continue;
        };
        match current(path).map(|now| (since(was, &now), now)) {
            Ok((Since::Same, _)) => {}
            Ok((Since::Changed(why), now)) => {
                eprintln!("{}: {why}", plain(id));
                changed.push(now);
            }
            Ok((Since::Unknown(why), _)) | Err(why) => unread.push(format!("{}: {}", plain(id), plain(&why))),
        }
    }
    if changed.is_empty() && !unread.is_empty() {
        return Err(unread);
    }
    Ok(changed)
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
            (now("v1", None, &files), "the commit of tag v1 is not known"),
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
    fn only_a_release_known_to_differ_is_outdated() {
        let files = [("a.zip", Some("11")), ("b.zip", None)];
        let checked = [now("v1", Some("c1"), &files)];
        let run = |answer: Result<Record, String>, manifest: &str| {
            changed(&checked, &[manifest], &mut |_| answer.clone()).map(|c| !c.is_empty())
        };
        let changed_beside_unknown = now("v1", Some("c1"), &[("a.zip", Some("33")), ("b.zip", None)]);
        assert_eq!(run(Ok(now("v2", Some("c2"), &files)), "x/tool.toml"), Ok(true));
        assert_eq!(run(Ok(changed_beside_unknown), "x/tool.toml"), Ok(true));
        assert_eq!(run(Err("HTTP 502".into()), "x/other.toml"), Ok(false));
        for unread in [
            Ok(now("v1", Some("c1"), &files)),
            Ok(now("v1", None, &files)),
            Err("HTTP 502".into()),
        ] {
            assert!(run(unread, "x/tool.toml").is_err());
        }
        let known = [now("v1", Some("c1"), &files[..1])];
        let same = changed(&known, &["tool.toml"], &mut |_| Ok(known[0].clone()));
        assert_eq!(same, Ok(Vec::new()));
    }

    #[test]
    fn a_new_version_is_checked_again() {
        let old = [("a.zip", Some("11"))];
        let new = [("a.zip", Some("22"))];
        let next = |comment: &str, latest: &Record| {
            let checked = read(comment).unwrap();
            let changed = changed(&checked, &["x/tool.toml"], &mut |_| Ok(latest.clone())).unwrap();
            next_recheck(comment, &changed)
        };
        let verdict_on = |tag, commit, files| {
            format!(
                "<!-- rustyard-review -->\n{}",
                marker(&[reviewed(tag, Some(commit), files)])
            )
        };
        let (v1, v2) = (now("v1", Some("c1"), &old), now("v2", Some("c2"), &new));

        let failed = verdict_on("v1", "c1", &old);
        assert_eq!(next(&failed, &v1), None);
        let first = next(&failed, &v2).expect("a new version starts a check");
        assert!(first.starts_with(RECHECKED) && first.ends_with(END), "{first}");
        assert_eq!(
            next(&format!("{failed}{first}\n"), &v2),
            None,
            "the check did not finish"
        );

        let after = format!("{}{first}\n", verdict_on("v2", "c2", &new));
        assert_eq!(next(&after, &v2), None);
        assert_eq!(
            next(&after, &now("v2", Some("c3"), &old)),
            None,
            "the same tag was moved"
        );
        let second = next(&after, &now("v3", Some("c3"), &new)).expect("so does the next version");
        assert!(second.len() > first.len(), "{first} {second}");

        let swapped = next(&failed, &now("v1", Some("c1"), &new)).expect("replaced files count once");
        assert_eq!(next(&format!("{failed}{swapped}\n"), &now("v1", Some("c1"), &[])), None);
    }

    const RECHECK_WORKFLOW: &str = include_str!("../../../../../.github/workflows/review-recheck.yml");
    const REVIEW_WORKFLOW: &str = include_str!("../../../../../.github/workflows/review.yml");

    fn position(text: &str, part: &str) -> usize {
        text.find(part).unwrap_or_else(|| panic!("no {part}"))
    }

    fn branch<'a>(text: &'a str, condition: &str) -> &'a str {
        let from = position(text, condition);
        let length = position(&text[from..], "\n            fi\n");
        &text[from..from + length]
    }

    #[test]
    fn the_recheck_workflow_asks_for_failed_and_undecided_pull_requests_too() {
        for part in [
            "rustyard-registry outdated registry",
            &format!("^{START}"),
            "^<!-- rustyard-review-input: [0-9a-f]+ (pass|human|fail) -->$",
        ] {
            assert!(RECHECK_WORKFLOW.contains(part), "{part}");
        }
        for file in [RECHECK_WORKFLOW, REVIEW_WORKFLOW] {
            assert!(file.contains(&format!("^{RECHECKED}")));
        }
    }

    #[test]
    fn a_newer_release_starts_no_check_while_on_hold_or_when_it_already_started_one() {
        let (_, newer) = RECHECK_WORKFLOW
            .split_once("name: Check again when a newer release is out")
            .unwrap();
        let start = position(newer, "gh run rerun");
        let live = position(newer, "now=$(gh pr view");
        assert!(newer[live..].contains(r#"(.isDraft or any(.labels[]; .name == "hold"))"#));
        for condition in [
            r#"if [ "$held" = true ]; then"#,
            r#"if [ -z "$recheck" ]; then"#,
            r#"if ! remember "$pr" "$recheck"; then"#,
        ] {
            let at = position(newer, condition);
            assert!(live < at && at < start, "{condition}");
            assert!(branch(newer, condition).ends_with("continue"), "{condition}");
        }
        let first = &RECHECK_WORKFLOW[..RECHECK_WORKFLOW.len() - newer.len()];
        assert!(branch(first, r#"if [ "$state" != success ]; then"#).contains(r#"[ "$held" = false ] || continue"#));
    }

    #[test]
    fn a_submitted_file_name_is_never_taken_for_the_list_of_releases() {
        let only_our_line = format!(r"^recheck=\({RECHECKED} [0-9a-f ]*{END}\)$");
        assert!(RECHECK_WORKFLOW.contains(&only_our_line), "{only_our_line}");
        let line = next_recheck("", &[now("v1", None, &[]), now("v2", None, &[])]).unwrap();
        let keys = line.strip_prefix(RECHECKED).and_then(|l| l.strip_suffix(END)).unwrap();
        assert!(
            keys.chars().all(|c| c == ' ' || matches!(c, '0'..='9' | 'a'..='f')),
            "{line}"
        );
    }

    #[test]
    fn the_source_review_and_the_merge_read_hold_and_draft_as_they_are_now() {
        for replayed in ["github.event.pull_request.draft", "'hold'"] {
            assert!(!REVIEW_WORKFLOW.contains(replayed), "{replayed}");
        }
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
