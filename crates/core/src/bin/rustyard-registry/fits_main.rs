use super::submitted::{manifest_id, pull_request_files};
use super::validate::{partials, print_valid};
use rustyard_core::policy::{now_secs, rfc3339};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REPO: &str = "rustyardorg/rustyard";
pub(super) const MAIN: &str = "main";

pub(super) fn fits_main(pr: &str) -> Result<(), Vec<String>> {
    let work = Folder::new().map_err(|e| vec![e])?;
    let laid = lay_over_main(pr, &work.0).map_err(|e| vec![e])?;
    if !laid.problems.is_empty() {
        println!("{}", laid.problems.join("\n"));
        return Err(Vec::new());
    }
    let merged = work.0.join("merged/registry");
    print_valid(&merged)?;
    let ids: Vec<&str> = laid.ids.iter().map(String::as_str).collect();
    partials(&work.0.join("main/registry"), &merged, &ids, &rfc3339(now_secs())[..10])
}

#[derive(Default)]
struct Laid {
    ids: Vec<String>,
    problems: Vec<String>,
}

fn lay_over_main(pr: &str, work: &Path) -> Result<Laid, String> {
    let repo = repository();
    let shallow = line("git", &["rev-parse", "--is-shallow-repository"])? == "true";
    let head = line("gh", &["api", &format!("repos/{repo}/pulls/{pr}"), "--jq", ".head.sha"])?;
    fetch(MAIN, shallow)?;
    let main = line("git", &["rev-parse", "FETCH_HEAD"])?;
    fetch(&head, shallow)?;
    let compare = format!("repos/{repo}/compare/{main}...{head}");
    let base = line("gh", &["api", &compare, "--jq", ".merge_base_commit.sha"])?;
    fetch(&base, shallow)?;

    let files = pull_request_files(&repo, pr, &head, MAIN)?;

    let registry = output("git", &["archive", &main, "registry"])?;
    let merged = work.join("merged");
    for dir in [&work.join("main"), &merged] {
        tar::Archive::new(registry.as_slice())
            .unpack(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }

    let mut laid = Laid::default();
    for f in &files {
        let file = &f.filename;
        let target = merged.join(file);
        match f.status.as_str() {
            "added" if file.starts_with("registry/") => {
                if exists(&format!("{main}:{file}")) {
                    laid.problems.push(format!("{file} is already on main."));
                    continue;
                }
                write(&target, &output("git", &["show", &format!("{head}:{file}")])?)?;
                laid.ids.extend(manifest_id(file).map(str::to_string));
            }
            "modified" if file.starts_with("registry/") => {
                let before = work.join("base.toml");
                let theirs = work.join("theirs.toml");
                write(&before, &output("git", &["show", &format!("{base}:{file}")])?)?;
                write(&theirs, &output("git", &["show", &format!("{head}:{file}")])?)?;
                let clean = Command::new("git")
                    .args(["merge-file", "-q"])
                    .args([&target, &before, &theirs])
                    .status()
                    .is_ok_and(|s| s.success());
                if !clean {
                    laid.problems
                        .push(format!("{file} conflicts with main: merge main into the branch."));
                }
            }
            _ => laid
                .problems
                .push(format!("{file}: only changes under registry/ can be checked this way.")),
        }
    }
    Ok(laid)
}

pub(super) fn repository() -> String {
    std::env::var("GITHUB_REPOSITORY")
        .ok()
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| REPO.to_string())
}

// EXTERNAL: `git fetch --depth` turns a full local clone into a shallow one.
pub(super) fn fetch(what: &str, shallow: bool) -> Result<(), String> {
    let mut args = vec!["fetch", "-q"];
    args.extend(shallow.then_some("--depth=1"));
    args.extend(["origin", what]);
    output("git", &args).map(drop)
}

fn exists(object: &str) -> bool {
    Command::new("git")
        .args(["cat-file", "-e", object])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, bytes))
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) fn line(program: &str, args: &[&str]) -> Result<String, String> {
    let out = output(program, args)?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

pub(super) fn output(program: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new(program)
        .args(args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("{program} {}: {}", args.join(" "), out.status))
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Folder, String> {
        let dir = std::env::temp_dir().join(format!("rustyard-fits-main-{}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Folder(dir))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::manifest_id;

    #[test]
    fn only_a_manifest_names_an_app() {
        assert_eq!(manifest_id("registry/apps/ripgrep.toml"), Some("ripgrep"));
        assert_eq!(manifest_id("registry/apps/amdgpu_top.toml"), Some("amdgpu_top"));
        for file in [
            "registry/apps/.toml",
            "registry/apps/a/b.toml",
            "registry/apps/A.toml",
            "registry/claims/a.toml",
        ] {
            assert_eq!(manifest_id(file), None, "{file}");
        }
    }
}
