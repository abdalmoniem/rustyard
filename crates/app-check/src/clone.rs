use crate::{App, kept, read_json};
use rustyard_core::manifest::is_valid_id;
use std::path::Path;
use std::process::Command;

pub fn clone_all(review: &str, root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    for app in read_json::<Vec<App>>(review)? {
        let Some(target) = app.target.as_ref().filter(|_| is_valid_id(&app.id)) else {
            continue;
        };
        let (Some(tag), Some(commit)) = (&target.tag, &target.commit) else {
            continue;
        };
        let repo = format!("{}/{}", target.owner, target.repo);
        let url = format!("https://github.com/{repo}");
        if let Err(why) = at_tag(&url, tag, commit, &root.join(&app.id)) {
            println!("{}: no source of {repo} at {tag}: {why}", app.id);
        }
    }
    Ok(())
}

pub fn at_tag(url: &str, tag: &str, commit: &str, to: &Path) -> Result<(), String> {
    let found = fetch(url, tag, commit, to)
        .and_then(|()| kept::commit(to).ok_or_else(|| "the tag names no commit".to_string()));
    let why = match found {
        Ok(found) if found.eq_ignore_ascii_case(commit) => return Ok(()),
        Ok(found) => format!("the tag now points at {found}, and the check is of {commit}"),
        Err(why) => why,
    };
    match std::fs::remove_dir_all(to) {
        Err(e) if to.exists() => Err(format!("{why}; {}: {e}", to.display())),
        _ => Err(why),
    }
}

fn fetch(url: &str, tag: &str, commit: &str, to: &Path) -> Result<(), String> {
    let git = |args: &[&str]| {
        let done = Command::new("git")
            .args(["-c", "core.hooksPath=/dev/null", "-c", "init.defaultBranch=main"])
            .arg("-C")
            .arg(to)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .status()
            .is_ok_and(|s| s.success());
        done.then_some(()).ok_or_else(|| format!("git {} failed", args[0]))
    };
    std::fs::create_dir(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let name = format!("refs/tags/{tag}");
    let hashes = if commit.len() == kept::SHA256_COMMIT {
        "--object-format=sha256"
    } else {
        "--object-format=sha1"
    };
    git(&["init", "-q", hashes])?;
    git(&[
        "fetch",
        "-q",
        "--depth=1",
        "--no-tags",
        "--no-recurse-submodules",
        url,
        &format!("+{name}:{name}"),
    ])?;
    git(&["checkout", "-q", "--detach", &name])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn commit(dir: &Path, text: &str) -> String {
        std::fs::write(dir.join("main.rs"), text).unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", text]);
        git(dir, &["rev-parse", "HEAD"])
    }

    fn folder(name: &str) -> PathBuf {
        folder_with(name, "sha1")
    }

    fn folder_with(name: &str, hashes: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("app-check-clone-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        git(
            &dir.join("repo"),
            &["init", "-q", "-b", "main", "--object-format", hashes],
        );
        dir
    }

    #[test]
    fn the_tag_wins_over_a_branch_with_its_name() {
        let dir = folder("tag");
        let repo = dir.join("repo");
        let tagged = commit(&repo, "tagged");
        git(&repo, &["tag", "-a", "v1", "-m", "v1"]);
        git(&repo, &["checkout", "-q", "-b", "v1"]);
        let on_branch = commit(&repo, "branch");
        let url = repo.to_string_lossy().into_owned();

        at_tag(&url, "v1", &tagged, &dir.join("src")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("src/main.rs")).unwrap(), "tagged");
        assert_eq!(kept::commit(&dir.join("src")), Some(tagged));

        let why = at_tag(&url, "v1", &on_branch, &dir.join("other")).unwrap_err();
        assert!(why.contains(&on_branch), "{why}");
        assert!(!dir.join("other").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_repository_with_sha256_commits_is_read_too() {
        let dir = folder_with("sha256", "sha256");
        let tagged = commit(&dir.join("repo"), "tagged");
        git(&dir.join("repo"), &["tag", "v1"]);
        assert_eq!(tagged.len(), kept::SHA256_COMMIT);
        at_tag(&dir.join("repo").to_string_lossy(), "v1", &tagged, &dir.join("src")).unwrap();
        assert_eq!(kept::commit(&dir.join("src")), Some(tagged));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tag_that_moved_since_the_check_began_leaves_no_source() {
        let dir = folder("moved");
        let repo = dir.join("repo");
        let checked = commit(&repo, "checked");
        commit(&repo, "later");
        git(&repo, &["tag", "v1"]);
        let url = repo.to_string_lossy().into_owned();
        assert!(at_tag(&url, "v1", &checked, &dir.join("src")).is_err());
        assert!(at_tag(&url, "v2", &checked, &dir.join("none")).is_err());
        assert!(!dir.join("src").exists() && !dir.join("none").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
