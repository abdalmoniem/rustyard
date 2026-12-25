use crate::{Check, Outcome, SOURCE};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

const REVIEW_RULES: u32 = 2;

#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    rules: u32,
    outcome: Outcome,
    detail: String,
    #[serde(default)]
    acceptable: bool,
}

pub const SHA256_COMMIT: usize = 64;

pub fn commit(src: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(src)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    let sha = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && matches!(sha.len(), 40 | SHA256_COMMIT) && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(sha)
}

fn file(dir: &Path, repo: &str, commit: &str) -> PathBuf {
    let name: String = repo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("{name}-{commit}.json"))
}

pub fn read(dir: &Path, repo: &str, commit: &str) -> Option<Check> {
    let text = std::fs::read_to_string(file(dir, repo, commit)).ok()?;
    let kept: Kept = serde_json::from_str(&text)
        .ok()
        .filter(|k: &Kept| k.rules == REVIEW_RULES)?;
    Some(Check {
        acceptable: kept.acceptable,
        ..Check::new(
            SOURCE,
            kept.outcome,
            format!("From the last review of this release: {}", kept.detail),
        )
    })
}

pub fn write(dir: &Path, repo: &str, commit: &str, check: &Check) {
    if !worth_keeping(check) {
        return;
    }
    let kept = Kept {
        rules: REVIEW_RULES,
        acceptable: check.acceptable,
        outcome: check.outcome,
        detail: check.detail.clone(),
    };
    let Ok(json) = serde_json::to_string(&kept) else { return };
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(file(dir, repo, commit), json)) {
        eprintln!("could not keep the review of {repo}: {e}");
    }
}

fn worth_keeping(check: &Check) -> bool {
    check.name == SOURCE && check.outcome != Outcome::Wait && !check.detail.starts_with("Not ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustyard-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_finished_review_comes_back_for_the_same_release() {
        let d = dir("same");
        write(
            &d,
            "owner/app",
            SHA,
            &Check::new(SOURCE, Outcome::Noted, "Claude read 12 files."),
        );
        let back = read(&d, "owner/app", SHA).unwrap();
        assert_eq!(back.outcome, Outcome::Noted);
        assert_eq!(
            back.detail,
            "From the last review of this release: Claude read 12 files."
        );
        assert!(read(&d, "owner/app", &SHA.replace('0', "f")).is_none());
        assert!(read(&d, "owner/other", SHA).is_none());
    }

    #[test]
    fn a_review_under_earlier_rules_is_not_reused() {
        let d = dir("rules");
        write(
            &d,
            "owner/app",
            SHA,
            &Check::new(SOURCE, Outcome::Noted, "Claude read 12 files."),
        );
        let path = file(&d, "owner/app", SHA);
        let old = std::fs::read_to_string(&path).unwrap().replace("\"rules\":2,", "");
        std::fs::write(&path, old).unwrap();
        assert!(read(&d, "owner/app", SHA).is_none());
    }

    #[test]
    fn a_review_that_did_not_finish_is_not_kept() {
        let d = dir("unfinished");
        for detail in ["Not reviewed: Claude did not answer.", "Not run: another check failed."] {
            write(&d, "owner/app", SHA, &Check::new(SOURCE, Outcome::Human, detail));
        }
        write(
            &d,
            "owner/app",
            SHA,
            &Check::new(SOURCE, Outcome::Wait, "Runs once the other checks pass."),
        );
        assert!(read(&d, "owner/app", SHA).is_none());
    }

    #[test]
    fn a_repository_name_cannot_leave_the_folder() {
        let d = dir("escape");
        assert_eq!(file(&d, "../../etc/passwd", SHA).parent(), Some(d.as_path()));
    }
}
