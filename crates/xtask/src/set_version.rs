use std::path::Path;
use std::process::Command;

const WORKSPACES: [&str; 3] = [".", "worker", "votes-worker"];

pub fn run(root: &Path, version: &str) -> Result<(), String> {
    if !is_version(version) {
        return Err(format!("not a version: {version}"));
    }
    rewrite(&root.join("Cargo.toml"), |text| with_workspace_version(text, version))?;
    rewrite(&root.join("server.json"), |text| with_server_version(text, version))?;

    for workspace in WORKSPACES {
        update_lockfile(&root.join(workspace))?;
    }
    Ok(())
}

fn update_lockfile(workspace: &Path) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(["update", "--workspace", "--quiet"])
        .current_dir(workspace)
        .status()
        .map_err(|e| format!("cargo update: {e}"))?;
    if !status.success() {
        return Err(format!(
            "cargo update --workspace failed in {}: {status}",
            workspace.display()
        ));
    }
    Ok(())
}

fn rewrite(path: &Path, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let updated = change(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::write(path, updated).map_err(|e| format!("{}: {e}", path.display()))
}

fn with_server_version(server: &str, version: &str) -> Result<String, String> {
    let mut replaced = false;
    let mut out = String::with_capacity(server.len());
    for line in server.split_inclusive('\n') {
        let value = line
            .strip_prefix("  \"version\": \"")
            .and_then(|rest| rest.split_once('"'));
        if !replaced && let Some((_, after)) = value {
            out.push_str(&format!("  \"version\": \"{version}\"{after}"));
            replaced = true;
        } else {
            out.push_str(line);
        }
    }
    if replaced {
        Ok(out)
    } else {
        Err("no top-level `\"version\": \"...\"` line".into())
    }
}

fn is_version(version: &str) -> bool {
    let (core, prerelease) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let numbers: Vec<&str> = core.split('.').collect();
    numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && prerelease.is_none_or(|pre| {
            !pre.is_empty() && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
}

fn with_workspace_version(manifest: &str, version: &str) -> Result<String, String> {
    let mut in_section = false;
    let mut replaced = false;
    let mut out = String::with_capacity(manifest.len());
    for line in manifest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[workspace.package]";
        }
        let value = line.strip_prefix("version = \"").and_then(|rest| rest.split_once('"'));
        if in_section
            && !replaced
            && let Some((_, after)) = value
        {
            out.push_str(&format!("version = \"{version}\"{after}"));
            replaced = true;
        } else {
            out.push_str(line);
        }
    }
    if replaced {
        Ok(out)
    } else {
        Err("Cargo.toml has no `version = \"...\"` line under [workspace.package]".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn accepts_releases_and_prereleases() {
        for v in ["0.15.0", "1.2.3", "10.0.0-beta.1", "1.0.0-rc-1", "01.2.3"] {
            assert!(is_version(v), "{v}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_version() {
        for v in [
            "",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1.2.3-",
            "1.2.3+build",
            "1.2.3-beta_1",
            "1..3",
            " 1.2.3",
            "1.2.3\n",
        ] {
            assert!(!is_version(v), "{v:?}");
        }
    }

    #[test]
    fn sets_only_the_workspace_package_version() {
        let manifest = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.15.0\"\nedition = \"2024\"\n\n[workspace.dependencies]\nfoo = { version = \"1\" }\n";
        let updated = with_workspace_version(manifest, "0.16.0").unwrap();
        assert_eq!(updated, manifest.replace("0.15.0", "0.16.0"));
    }

    #[test]
    fn keeps_windows_line_endings() {
        let updated = with_workspace_version("[workspace.package]\r\nversion = \"1.0.0\"\r\n", "2.0.0").unwrap();
        assert_eq!(updated, "[workspace.package]\r\nversion = \"2.0.0\"\r\n");
    }

    #[test]
    fn keeps_the_rest_of_the_line() {
        let updated =
            with_workspace_version("[workspace.package]\nversion = \"1.0.0\" # set by CI\n", "2.0.0").unwrap();
        assert_eq!(updated, "[workspace.package]\nversion = \"2.0.0\" # set by CI\n");
    }

    #[test]
    fn sets_only_the_top_level_server_version() {
        let server = "{\n  \"name\": \"x\",\n  \"version\": \"0.15.0\",\n  \"packages\": [\n    {\n      \"version\": \"0.15.0\"\n    }\n  ]\n}\n";
        let updated = with_server_version(server, "0.24.0").unwrap();
        assert_eq!(updated, server.replacen("0.15.0", "0.24.0", 1));
    }

    fn repository() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn committed_by_a_release() -> Vec<String> {
        let config = std::fs::read_to_string(repository().join(".releaserc.json")).unwrap();
        let config: serde_json::Value = serde_json::from_str(&config).unwrap();
        let mut plugins = config["plugins"].as_array().unwrap().iter();
        let assets = plugins.find_map(|plugin| plugin[1]["assets"].as_array()).unwrap();
        let mut files: Vec<String> = assets.iter().map(|f| f.as_str().unwrap().into()).collect();
        files.sort();
        files
    }

    fn workspace_version() -> String {
        let manifest = std::fs::read_to_string(repository().join("Cargo.toml")).unwrap();
        let (_, section) = manifest.split_once("[workspace.package]").unwrap();
        let (_, value) = section.split_once("\nversion = \"").unwrap();
        value.split_once('"').unwrap().0.into()
    }

    fn shared_crates(lock: &str) -> Vec<(&str, &str)> {
        let lines: Vec<&str> = lock.lines().collect();
        lines
            .windows(2)
            .filter_map(|pair| {
                let name = pair[0].strip_prefix("name = \"")?.strip_suffix('"')?;
                let version = pair[1].strip_prefix("version = \"")?.strip_suffix('"')?;
                ["rustyard-api", "rustyard-core"]
                    .contains(&name)
                    .then_some((name, version))
            })
            .collect()
    }

    #[test]
    fn every_lockfile_that_names_a_workspace_crate_is_updated_committed_and_current() {
        let root = repository();
        let folders = std::fs::read_dir(&root).unwrap().map(|entry| entry.unwrap());
        let names = folders
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().into_string().unwrap());
        let version = workspace_version();
        let mut found = Vec::new();
        for folder in names.chain([".".to_string()]) {
            let Ok(lock) = std::fs::read_to_string(root.join(&folder).join("Cargo.lock")) else {
                continue;
            };
            let names_ours = lock.contains("name = \"rustyard-core\"");
            assert_eq!(names_ours, WORKSPACES.contains(&folder.as_str()), "{folder}");
            let file = if folder == "." {
                "Cargo.lock".to_string()
            } else {
                format!("{folder}/Cargo.lock")
            };
            assert_eq!(names_ours, committed_by_a_release().contains(&file), "{file}");
            for (name, locked) in shared_crates(&lock) {
                assert_eq!(
                    locked, version,
                    "{file} is stale: it has {name} {locked}. Run `cargo xtask set-version {version}`"
                );
            }
            found.push(folder);
        }
        assert!(WORKSPACES.iter().all(|w| found.iter().any(|f| f == w)), "{found:?}");
    }

    #[test]
    fn the_release_hook_accepts_the_files_a_release_commits() {
        let hook = std::fs::read_to_string(repository().join(".github/release-hooks/pre-push")).unwrap();
        let (_, files) = hook.split_once("version_files='").unwrap();
        let (files, _) = files.split_once('\'').unwrap();
        assert_eq!(files.lines().collect::<Vec<_>>(), committed_by_a_release());
    }

    #[cfg(unix)]
    #[test]
    fn the_release_hook_gives_statuses_to_a_version_commit_only() {
        use std::os::unix::fs::PermissionsExt;

        let home = std::env::temp_dir().join(format!("rustyard-release-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (work, remote, bin) = (home.join("work"), home.join("main.git"), home.join("bin"));
        for folder in [&work, &bin] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let log = home.join("statuses");
        let gh = bin.join("gh");
        std::fs::write(&gh, "#!/bin/sh\necho \"$*\" >> \"$STATUSES\"\n").unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());

        let git = |args: &[&str]| {
            let output = Command::new("git")
                .args(["-c", "user.name=x", "-c", "user.email=x@example.com"])
                .args(["-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"])
                .args(args)
                .current_dir(&work)
                .env("PATH", &path)
                .env("STATUSES", &log)
                .env("GITHUB_REPOSITORY", "owner/repo")
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?}: {output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_string()
        };
        let push = |files: &[&str]| {
            for file in files {
                let file = work.join(file);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                let old = std::fs::read_to_string(&file).unwrap_or_default();
                std::fs::write(&file, old + "x\n").unwrap();
            }
            git(&["add", "."]);
            git(&["commit", "-q", "-m", "x"]);
            let _ = std::fs::remove_file(&log);
            git(&["push", "-q", "origin", "main"]);
            let statuses = std::fs::read_to_string(&log).unwrap_or_default();
            (git(&["rev-parse", "HEAD"]), statuses.lines().count(), statuses)
        };

        git(&["init", "-q"]);
        git(&["init", "-q", "--bare", remote.to_str().unwrap()]);
        git(&["remote", "add", "origin", remote.to_str().unwrap()]);
        push(&["README.md"]);
        let hooks = repository().join(".github/release-hooks");
        git(&["config", "core.hooksPath", hooks.to_str().unwrap()]);

        let assets = committed_by_a_release();
        let version_files: Vec<&str> = assets.iter().map(String::as_str).collect();
        let (sha, count, statuses) = push(&version_files);
        assert_eq!(count, 2, "{statuses}");
        for context in ["Malware check", "Checks passed"] {
            let status = format!("api repos/owner/repo/statuses/{sha} -f context={context} -f state=success");
            assert!(statuses.contains(&status), "{context}: {statuses}");
        }
        for file in &version_files {
            assert_eq!(push(&[file]).1, 2, "{file}");
        }
        for other in ["README.md", "link-worker/Cargo.lock", "worker/src/lib.rs"] {
            assert_eq!(push(&[other]).1, 0, "{other}");
            assert_eq!(push(&["Cargo.toml", other]).1, 0, "Cargo.toml and {other}");
        }
        assert_eq!(git(&["ls-remote", "--heads", "origin", "release-check"]), "");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn fails_without_a_server_version() {
        assert!(with_server_version("{\n  \"name\": \"x\"\n}\n", "1.0.0").is_err());
    }

    #[test]
    fn fails_without_a_workspace_version() {
        assert!(with_workspace_version("[package]\nversion = \"1.0.0\"\n", "2.0.0").is_err());
    }
}
