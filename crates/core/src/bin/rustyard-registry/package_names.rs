use super::audit::{Check, Outcome, plain};
use rustyard_core::manifest::{Manifest, Source};
use rustyard_core::pkgmgr::Manager;
use rustyard_core::{github, version};
use serde_json::Value;
use std::time::Duration;

pub const PACKAGES: &str = "Packages";

pub type Links = Result<Option<Vec<String>>, String>;

pub trait PackageData {
    fn links(&mut self, manager: Manager, name: &str) -> Links;
    fn repo_id(&mut self, owner: &str, repo: &str) -> Option<u64>;
}

pub struct Upstream<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub repo_id: Option<u64>,
    pub homepage: Option<&'a str>,
}

fn named(m: &Manifest) -> Vec<(Manager, &str)> {
    let mut names: Vec<(Manager, &str)> = Vec::new();
    let listed = m
        .packages
        .iter()
        .filter_map(|(key, name)| Some((Manager::from_key(key)?, name.as_str())));
    let installed = m.install.values().filter_map(|o| match o.source() {
        Ok(Source::Package(manager)) => Some((manager, o.package.as_deref()?)),
        _ => None,
    });
    for (manager, name) in listed.chain(installed) {
        if !names.contains(&(manager, name)) {
            names.push((manager, name));
        }
    }
    names
}

pub fn check(m: &Manifest, upstream: &Upstream<'_>, data: &mut dyn PackageData) -> Option<Check> {
    let mut right = Vec::new();
    let mut open = Vec::new();
    for (manager, name) in named(m) {
        let shown = format!("{} `{}`", manager.key(), plain(name));
        match data.links(manager, name) {
            Ok(Some(links)) if points_to(&links, upstream, data) => right.push(shown),
            Ok(Some(links)) => open.push(match links.first() {
                Some(link) => format!("{shown} links to {}, not to the app's repository", plain(link)),
                None => format!("{shown} has no link to compare"),
            }),
            Ok(None) => open.push(format!("{shown} was not found")),
            Err(e) => open.push(format!("{shown} could not be looked up ({})", plain(&e))),
        }
    }
    let linked = (!right.is_empty()).then(|| format!("Links to the app's repository: {}.", right.join(", ")));
    if open.is_empty() {
        return Some(Check::new(PACKAGES, Outcome::Pass, linked?));
    }
    let detail = [format!("A maintainer checks: {}.", open.join("; "))]
        .into_iter()
        .chain(linked)
        .collect::<Vec<_>>()
        .join(" ");
    Some(Check::new(PACKAGES, Outcome::Human, detail))
}

fn bare(url: &str) -> String {
    let url = url.trim().to_ascii_lowercase();
    let url = url.strip_prefix("git+").unwrap_or(&url);
    let url = url.split_once("://").map_or(url, |(_, rest)| rest);
    url.strip_prefix("www.")
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_string()
}

fn repository(link: &str) -> Option<(String, String)> {
    let mut parts = link.strip_prefix("github.com/")?.split(['/', '#', '?']);
    let owner = parts.next()?;
    let repo = parts.next()?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    (!owner.is_empty() && !repo.is_empty()).then(|| (owner.to_string(), repo.to_string()))
}

fn points_to(links: &[String], upstream: &Upstream<'_>, data: &mut dyn PackageData) -> bool {
    let links: Vec<String> = links.iter().map(|l| bare(l)).collect();
    let homepage = upstream.homepage.map(bare).filter(|h| !h.is_empty());
    if links.iter().any(|l| Some(l) == homepage.as_ref()) {
        return true;
    }
    let mut named: Vec<(String, String)> = links.iter().filter_map(|l| repository(l)).collect();
    named.sort();
    named.dedup();
    let same = |(owner, repo): &(String, String)| {
        owner.eq_ignore_ascii_case(upstream.owner) && repo.eq_ignore_ascii_case(upstream.repo)
    };
    named.iter().any(same)
        || upstream.repo_id.is_some()
            && named
                .iter()
                .any(|(owner, repo)| data.repo_id(owner, repo) == upstream.repo_id)
}

pub struct Online;

impl PackageData for Online {
    fn links(&mut self, manager: Manager, name: &str) -> Links {
        if name.split('/').any(|part| part.is_empty() || part.starts_with('.')) {
            return Ok(None);
        }
        match (manager, name.split('/').collect::<Vec<_>>().as_slice()) {
            (Manager::Cargo | Manager::CargoBinstall, [name]) => crates_io(name),
            (Manager::Homebrew, [name]) => json(&format!("https://formulae.brew.sh/api/formula/{name}.json"), brew),
            (Manager::HomebrewCask, [name]) => json(&format!("https://formulae.brew.sh/api/cask/{name}.json"), brew),
            (Manager::Homebrew, [user, tap, name]) => from_tap(user, tap, &["Formula", "HomebrewFormula"], name),
            (Manager::HomebrewCask, [user, tap, name]) => from_tap(user, tap, &["Casks"], name),
            (Manager::Winget, [id]) => winget(id),
            (Manager::Scoop, [name]) => scoop(name),
            (Manager::Flatpak, [id]) => json(&format!("https://flathub.org/api/v2/appstream/{id}"), |v| {
                values(&v["urls"])
            }),
            (Manager::Pacman, [name]) => json(
                &format!("https://archlinux.org/packages/search/json/?name={}", query(name)),
                |v| values(&v["results"][0]["url"]),
            ),
            (Manager::Dnf, [name]) => json(&format!("https://mdapi.fedoraproject.org/rawhide/pkg/{name}"), |v| {
                values(&v["url"])
            }),
            (Manager::Apt, [name]) => {
                Ok(page(&format!("https://packages.debian.org/sid/{name}"))?.and_then(|p| debian_homepage(&p)))
            }
            _ => Ok(None),
        }
    }

    // EXTERNAL: GitHub answers for a repository's old name with the renamed repository, whose id stays the same.
    fn repo_id(&mut self, owner: &str, repo: &str) -> Option<u64> {
        github::repo(owner, repo).ok().flatten().map(|r| r.id)
    }
}

fn page(url: &str) -> Result<Option<String>, String> {
    github::page(url).map_err(|e| e.to_string())
}

fn query(name: &str) -> String {
    name.replace('+', "%2B").replace('@', "%40")
}

fn json(url: &str, links: impl Fn(&Value) -> Vec<String>) -> Links {
    let Some(text) = page(url)? else { return Ok(None) };
    let value: Value = serde_json::from_str(&text).map_err(|e| format!("{url}: {e}"))?;
    Ok(Some(links(&value)).filter(|l| !l.is_empty()))
}

fn values(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(list) => list.iter().flat_map(values).collect(),
        Value::Object(map) => map.values().flat_map(values).collect(),
        _ => Vec::new(),
    }
}

fn brew(v: &Value) -> Vec<String> {
    [
        &v["homepage"],
        &v["url"],
        &v["urls"]["stable"]["url"],
        &v["urls"]["head"]["url"],
    ]
    .into_iter()
    .flat_map(values)
    .collect()
}

fn crates_io(name: &str) -> Links {
    // EXTERNAL: crates.io allows one request a second.
    std::thread::sleep(Duration::from_secs(1));
    json(&format!("https://crates.io/api/v1/crates/{name}"), |v| {
        [&v["crate"]["repository"], &v["crate"]["homepage"]]
            .into_iter()
            .flat_map(values)
            .collect()
    })
}

fn from_tap(user: &str, tap: &str, folders: &[&str], name: &str) -> Links {
    let tap = tap.strip_prefix("homebrew-").unwrap_or(tap);
    for folder in folders.iter().map(|f| format!("{f}/")).chain([String::new()]) {
        let url = format!("https://raw.githubusercontent.com/{user}/homebrew-{tap}/HEAD/{folder}{name}.rb");
        if let Some(text) = page(&url)? {
            return Ok(Some(ruby_links(&text)));
        }
    }
    Ok(None)
}

fn ruby_links(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| ["homepage ", "url ", "head "].iter().any(|k| l.starts_with(k)))
        .filter_map(|l| Some(l.split_once('"')?.1.split_once('"')?.0.to_string()))
        .collect()
}

fn scoop(name: &str) -> Links {
    for bucket in ["Main", "Extras"] {
        let url = format!("https://raw.githubusercontent.com/ScoopInstaller/{bucket}/HEAD/bucket/{name}.json");
        let links = json(&url, |v| {
            let builds = v["architecture"].as_object().into_iter().flat_map(|a| a.values());
            [&v["homepage"], &v["url"]]
                .into_iter()
                .chain(builds.map(|b| &b["url"]))
                .flat_map(values)
                .collect()
        })?;
        if links.is_some() {
            return Ok(links);
        }
    }
    Ok(None)
}

fn winget(id: &str) -> Links {
    let Some(first) = id.chars().next().map(|c| c.to_ascii_lowercase()) else {
        return Ok(None);
    };
    let folder = format!("manifests/{first}/{}", id.replace('.', "/"));
    let names = github::names_in("microsoft", "winget-pkgs", &folder).map_err(|e| e.to_string())?;
    let versions = names.iter().filter(|n| n.starts_with(|c: char| c.is_ascii_digit()));
    let Some(newest) = versions.max_by(|a, b| version::compare(a, b)) else {
        return Ok(None);
    };
    let mut links = Vec::new();
    for file in ["installer", "locale.en-US"] {
        let url =
            format!("https://raw.githubusercontent.com/microsoft/winget-pkgs/HEAD/{folder}/{newest}/{id}.{file}.yaml");
        links.extend(page(&url)?.iter().flat_map(|t| yaml_links(t)));
    }
    Ok(Some(links))
}

fn yaml_links(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().trim_start_matches("- ").split_once(": "))
        .filter(|(key, _)| {
            matches!(
                *key,
                "PackageUrl" | "PublisherSupportUrl" | "InstallerUrl" | "LicenseUrl"
            )
        })
        .map(|(_, url)| url.trim().trim_matches(['"', '\'']).to_string())
        .collect()
}

fn debian_homepage(page: &str) -> Option<Vec<String>> {
    let (before, _) = page.split_once("\">Homepage</a>")?;
    let (_, link) = before.rsplit_once("href=\"")?;
    Some(vec![link.to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::reason;

    struct Fake(Vec<(&'static str, Links)>);

    impl PackageData for Fake {
        fn links(&mut self, _: Manager, name: &str) -> Links {
            self.0
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, r)| r.clone())
                .unwrap_or(Ok(None))
        }

        fn repo_id(&mut self, owner: &str, repo: &str) -> Option<u64> {
            Some(if (owner, repo) == ("old", "name") { 7 } else { 8 })
        }
    }

    fn manifest(extra: &str) -> Manifest {
        let text = format!(
            "name = \"tool\"\nrepository = \"https://github.com/a/tool\"\nalternatives_to = [\"grep\"]\n\
             category = \"terminal\"\n{extra}"
        );
        Manifest::parse(&text, "tool").unwrap()
    }

    const UPSTREAM: Upstream<'static> = Upstream {
        owner: "a",
        repo: "tool",
        repo_id: Some(7),
        homepage: Some("https://tool.example/"),
    };

    fn found(link: &str) -> Links {
        Ok(Some(vec![link.to_string()]))
    }

    #[test]
    fn changed_package_names_are_checked() {
        let listed = manifest("[packages]\ncargo = \"tool\"\n");
        let submitted = manifest("[packages]\ncargo = \"tool\"\nhomebrew = \"other\"\n");
        assert_eq!(
            reason(&submitted, Some(&listed), false).as_deref(),
            Some("Listed app, with other package names")
        );
        assert_eq!(reason(&listed, Some(&listed), false), None);

        let run = |other| {
            let mut data = Fake(vec![("tool", found("https://github.com/A/Tool.git")), ("other", other)]);
            check(&submitted, &UPSTREAM, &mut data).unwrap()
        };
        let c = run(found("https://github.com/a/tool/releases/download/v1/tool.zip"));
        assert_eq!(c.outcome, Outcome::Pass);
        assert_eq!(
            c.detail,
            "Links to the app's repository: cargo `tool`, homebrew `other`."
        );
        assert_eq!(run(found("https://tool.example")).outcome, Outcome::Pass);
        assert_eq!(run(found("https://github.com/old/name")).outcome, Outcome::Pass);
        for (other, why) in [
            (found("https://github.com/b/tool"), "links to https://github.com/b/tool"),
            (found("https://github.com/a/tool-two"), "links to"),
            (found("https://example.com/github.com/a/tool"), "links to"),
            (Ok(Some(Vec::new())), "has no link to compare"),
            (Ok(None), "was not found"),
            (Err("HTTP 503".to_string()), "could not be looked up (HTTP 503)"),
        ] {
            let c = run(other);
            assert_eq!(c.outcome, Outcome::Human, "{}", c.detail);
            assert!(c.detail.contains(&format!("homebrew `other` {why}")), "{}", c.detail);
            assert!(c.detail.contains("cargo `tool`"), "{}", c.detail);
        }
    }

    #[test]
    fn a_package_an_install_section_names_counts_and_no_package_needs_no_row() {
        assert_eq!(check(&manifest(""), &UPSTREAM, &mut Fake(Vec::new())), None);
        let m = manifest("[install.linux]\ntype = \"flatpak\"\npackage = \"org.a.Tool\"\n");
        let c = check(&m, &UPSTREAM, &mut Fake(Vec::new())).unwrap();
        assert_eq!(c.outcome, Outcome::Human);
        assert!(c.detail.contains("flatpak `org.a.Tool` was not found"), "{}", c.detail);
    }

    #[test]
    fn links_are_read_from_formulas_winget_manifests_and_debian_pages() {
        let formula =
            "class Tool < Formula\n  homepage \"https://github.com/a/tool\"\n  url \"https://x.example/t.tgz\"\n";
        assert_eq!(
            ruby_links(formula),
            ["https://github.com/a/tool", "https://x.example/t.tgz"]
        );
        let yaml = "Installers:\n- Architecture: x64\n  InstallerUrl: https://github.com/a/tool/x.zip\nDescription: see https://y\n";
        assert_eq!(yaml_links(yaml), ["https://github.com/a/tool/x.zip"]);
        let page = "<li><a href=\"/x\">x</a></li><h3>External Resources:</h3><li><a href=\"https://github.com/a/tool\">Homepage</a> [github.com]</li>";
        assert_eq!(
            debian_homepage(page),
            Some(vec!["https://github.com/a/tool".to_string()])
        );
        assert_eq!(debian_homepage("<p>No such package.</p>"), None);
    }
}
