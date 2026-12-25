use super::audit::{Check, Outcome, plain};
use rustyard_core::manifest::{Manifest, Source};
use rustyard_core::pkgmgr::Manager;
use rustyard_core::{github, version};
use serde_json::Value;
use std::time::Duration;

pub const PACKAGES: &str = "Packages";

const OWNERS_READ: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum Listing {
    Reviewed { links: Vec<String> },
    Crate { links: Vec<String>, owners: Vec<String> },
    Tap { name: String, downloads: Vec<String> },
}

pub type Lookup = Result<Option<Listing>, String>;

pub trait PackageData {
    fn listing(&mut self, manager: Manager, name: &str) -> Lookup;
    fn repo_id(&mut self, owner: &str, repo: &str) -> Option<u64>;
    fn orgs(&mut self, login: &str) -> Result<Vec<String>, String>;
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
        match data.listing(manager, name) {
            Ok(Some(listing)) => match doubt(&listing, upstream, data) {
                None => right.push(shown),
                Some(why) => open.push(format!("{shown} {why}")),
            },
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

fn doubt(listing: &Listing, upstream: &Upstream<'_>, data: &mut dyn PackageData) -> Option<String> {
    match listing {
        Listing::Reviewed { links } => wrong_link(links, upstream, data),
        Listing::Crate { links, owners } => {
            wrong_link(links, upstream, data).or_else(|| wrong_owner(owners, upstream, data))
        }
        Listing::Tap { name, downloads } => wrong_tap(name, downloads, upstream, data),
    }
}

fn wrong_link(links: &[String], upstream: &Upstream<'_>, data: &mut dyn PackageData) -> Option<String> {
    let Some(first) = links.first() else {
        return Some("has no link to compare".into());
    };
    (!points_to(links, upstream, data)).then(|| format!("links to {}, not to the app's repository", plain(first)))
}

fn wrong_owner(owners: &[String], upstream: &Upstream<'_>, data: &mut dyn PackageData) -> Option<String> {
    if owners.is_empty() {
        return Some("has no owner to compare".into());
    }
    let same = |login: &str| login.eq_ignore_ascii_case(upstream.owner);
    if owners.iter().any(|o| same(o)) {
        return None;
    }
    let shown: Vec<&String> = owners.iter().take(OWNERS_READ).collect();
    let mut unread = None;
    for owner in &shown {
        match data.orgs(owner) {
            Ok(orgs) if orgs.iter().any(|o| same(o)) => return None,
            Ok(_) => {}
            Err(e) => {
                unread = Some(format!(
                    "; the organizations of {} could not be read: {}",
                    plain(owner),
                    plain(&e)
                ))
            }
        }
    }
    let names: Vec<String> = shown.iter().map(|o| plain(o)).collect();
    Some(format!(
        "is published by {}, not known to belong to {}{}",
        names.join(", "),
        plain(upstream.owner),
        unread.unwrap_or_default()
    ))
}

fn wrong_tap(name: &str, downloads: &[String], upstream: &Upstream<'_>, data: &mut dyn PackageData) -> Option<String> {
    let owner = name.split('/').next().unwrap_or_default();
    if !owner.eq_ignore_ascii_case(upstream.owner) {
        return Some(format!(
            "comes from the tap `{}`, which does not belong to {}",
            plain(name),
            plain(upstream.owner)
        ));
    }
    if downloads.is_empty() {
        return Some("names no download to compare".into());
    }
    downloads
        .iter()
        .find(|d| !in_repository(&bare(d), upstream, data))
        .map(|d| format!("downloads {}, which is not in the app's repository", plain(d)))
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
    let climbs = parts.any(|p| matches!(p.to_ascii_lowercase().replace("%2e", ".").as_str(), "." | ".."));
    (!climbs && !owner.is_empty() && !repo.is_empty()).then(|| (owner.to_string(), repo.to_string()))
}

fn points_to(links: &[String], upstream: &Upstream<'_>, data: &mut dyn PackageData) -> bool {
    let links: Vec<String> = links.iter().map(|l| bare(l)).collect();
    let homepage = upstream.homepage.map(bare).filter(|h| !h.is_empty());
    if links.iter().any(|l| Some(l) == homepage.as_ref()) {
        return true;
    }
    links.iter().any(|l| in_repository(l, upstream, data))
}

fn in_repository(link: &str, upstream: &Upstream<'_>, data: &mut dyn PackageData) -> bool {
    let Some((owner, repo)) = repository(link) else {
        return false;
    };
    owner.eq_ignore_ascii_case(upstream.owner) && repo.eq_ignore_ascii_case(upstream.repo)
        || upstream.repo_id.is_some() && data.repo_id(&owner, &repo) == upstream.repo_id
}

pub struct Online;

impl PackageData for Online {
    fn listing(&mut self, manager: Manager, name: &str) -> Lookup {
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
            (Manager::Scoop, [name]) => scoop(&["Main", "Extras"], name),
            (Manager::Scoop, ["main", name]) => scoop(&["Main"], name),
            (Manager::Scoop, ["extras", name]) => scoop(&["Extras"], name),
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
                let page = page(&format!("https://packages.debian.org/sid/{name}"))?;
                Ok(page
                    .and_then(|p| debian_homepage(&p))
                    .map(|links| Listing::Reviewed { links }))
            }
            _ => Ok(None),
        }
    }

    // EXTERNAL: GitHub answers for a repository's old name with the renamed repository, whose id stays the same.
    fn repo_id(&mut self, owner: &str, repo: &str) -> Option<u64> {
        github::repo(owner, repo).ok().flatten().map(|r| r.id)
    }

    fn orgs(&mut self, login: &str) -> Result<Vec<String>, String> {
        let orgs = github::public_orgs(login).map_err(|e| e.to_string())?;
        Ok(orgs.into_iter().map(|o| o.login).collect())
    }
}

fn page(url: &str) -> Result<Option<String>, String> {
    github::page(url).map_err(|e| e.to_string())
}

fn query(name: &str) -> String {
    name.replace('+', "%2B").replace('@', "%40")
}

fn read(url: &str) -> Result<Option<Value>, String> {
    page(url)?
        .map(|text| serde_json::from_str(&text).map_err(|e| format!("{url}: {e}")))
        .transpose()
}

fn json(url: &str, links: impl Fn(&Value) -> Vec<String>) -> Lookup {
    let links = read(url)?.map(|v| links(&v)).filter(|l| !l.is_empty());
    Ok(links.map(|links| Listing::Reviewed { links }))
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

fn crates_io(name: &str) -> Lookup {
    let ask = |path: &str| {
        // EXTERNAL: crates.io allows one request a second.
        std::thread::sleep(Duration::from_secs(1));
        read(&format!("https://crates.io/api/v1/crates/{name}{path}"))
    };
    let Some(krate) = ask("")? else { return Ok(None) };
    let owners = ask("/owners")?.ok_or("crates.io did not name its owners")?;
    Ok(Some(Listing::Crate {
        links: [&krate["crate"]["repository"], &krate["crate"]["homepage"]]
            .into_iter()
            .flat_map(values)
            .collect(),
        owners: crate_owners(&owners),
    }))
}

// EXTERNAL: crates.io writes a team as `github:<organization>:<team>`, and says whether a person's GitHub account still has the name they signed up with.
fn crate_owners(v: &Value) -> Vec<String> {
    let owners = v["users"].as_array().into_iter().flatten();
    owners
        .filter_map(|o| {
            let login = o["login"].as_str()?;
            match login.strip_prefix("github:") {
                Some(team) => team.split(':').next(),
                None => (o["github_username_matches"] == true).then_some(login),
            }
        })
        .map(str::to_string)
        .collect()
}

fn from_tap(user: &str, tap: &str, folders: &[&str], name: &str) -> Lookup {
    let tap = tap.strip_prefix("homebrew-").unwrap_or(tap);
    for folder in folders.iter().map(|f| format!("{f}/")).chain([String::new()]) {
        let url = format!("https://raw.githubusercontent.com/{user}/homebrew-{tap}/HEAD/{folder}{name}.rb");
        if let Some(text) = page(&url)? {
            return Ok(Some(Listing::Tap {
                name: format!("{user}/{tap}"),
                downloads: ruby_downloads(&text),
            }));
        }
    }
    Ok(None)
}

fn ruby_downloads(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| {
            ["url", "head"]
                .iter()
                .filter_map(|k| l.strip_prefix(k))
                .any(|rest| rest.starts_with([' ', '\t', '(', '"', '\'']))
        })
        .map(|l| quoted(l).unwrap_or(l).to_string())
        .collect()
}

fn quoted(line: &str) -> Option<&str> {
    let start = line.find(['"', '\''])?;
    let quote = line[start..].chars().next()?;
    line[start + 1..].split_once(quote).map(|(text, _)| text)
}

fn scoop(buckets: &[&str], name: &str) -> Lookup {
    for bucket in buckets {
        let url = format!("https://raw.githubusercontent.com/ScoopInstaller/{bucket}/HEAD/bucket/{name}.json");
        let found = json(&url, |v| {
            let builds = v["architecture"].as_object().into_iter().flat_map(|a| a.values());
            [&v["homepage"], &v["url"]]
                .into_iter()
                .chain(builds.map(|b| &b["url"]))
                .flat_map(values)
                .collect()
        })?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

fn winget(id: &str) -> Lookup {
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
    Ok(Some(Listing::Reviewed { links }))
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

    struct Fake(Vec<(&'static str, Lookup)>);

    impl PackageData for Fake {
        fn listing(&mut self, _: Manager, name: &str) -> Lookup {
            self.0
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, r)| r.clone())
                .unwrap_or(Ok(None))
        }

        fn repo_id(&mut self, owner: &str, repo: &str) -> Option<u64> {
            Some(if (owner, repo) == ("old", "name") { 7 } else { 8 })
        }

        fn orgs(&mut self, login: &str) -> Result<Vec<String>, String> {
            match login {
                "member" => Ok(vec!["other".into(), "A".into()]),
                "unread" => Err("HTTP 502".into()),
                _ => Ok(Vec::new()),
            }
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

    fn found(link: &str) -> Lookup {
        Ok(Some(Listing::Reviewed {
            links: vec![link.to_string()],
        }))
    }

    fn doubt_about(listing: Listing) -> Option<String> {
        doubt(&listing, &UPSTREAM, &mut Fake(Vec::new()))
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
            (
                Ok(Some(Listing::Reviewed { links: Vec::new() })),
                "has no link to compare",
            ),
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
    fn a_tap_must_belong_to_the_repository_owner_and_download_from_the_repository() {
        let tap = |name: &str, formula: &str| {
            doubt_about(Listing::Tap {
                name: name.into(),
                downloads: ruby_downloads(formula),
            })
        };
        let release = "  homepage \"https://github.com/a/tool\"\n  on_macos do\n    url \"https://github.com/a/tool/releases/download/v#{version}/t.tgz\"\n  end\n";
        assert_eq!(tap("A/tap", release), None);
        assert_eq!(
            tap("a/tap", "url 'https://github.com/old/name/archive/v1.tar.gz'"),
            None
        );
        let foreign = tap("stranger/tap", release).unwrap();
        assert!(
            foreign.contains("comes from the tap `stranger/tap`, which does not belong to a"),
            "{foreign}"
        );
        for other in [
            "url \"https://x.example/t.tgz\"",
            "head \"https://github.com/b/tool.git\", branch: \"main\"",
            "url(\"https://x.example/t.tgz\")",
            "url LINK",
            "url \"https://github.com/a/tool/../../b/tool/t.tgz\"",
            "url \"https://github.com/a/tool/%2E%2e/%2e%2e/b/tool/t.tgz\"",
        ] {
            let why = tap("a/tap", &format!("{release}{other}\n")).unwrap();
            assert!(why.contains("which is not in the app's repository"), "{other}: {why}");
        }
        let homepage_only = tap("a/tap", "homepage \"https://github.com/a/tool\"").unwrap();
        assert!(homepage_only.contains("names no download"), "{homepage_only}");
    }

    #[test]
    fn a_crate_must_be_published_by_the_repository_owner_or_a_member() {
        let owners = |json: Value| {
            doubt_about(Listing::Crate {
                links: vec!["https://github.com/a/tool".into()],
                owners: crate_owners(&json),
            })
        };
        let user = |login: &str| serde_json::json!({"users": [{"login": login, "github_username_matches": true}]});
        assert_eq!(owners(user("A")), None);
        assert_eq!(owners(user("member")), None);
        assert_eq!(owners(serde_json::json!({"users": [{"login": "github:a:core"}]})), None);
        let stranger = owners(user("stranger")).unwrap();
        assert!(
            stranger.contains("is published by stranger, not known to belong to a"),
            "{stranger}"
        );
        let unread = owners(user("unread")).unwrap();
        assert!(unread.contains("could not be read: HTTP 502"), "{unread}");
        let renamed = serde_json::json!({"users": [{"login": "a", "github_username_matches": false}]});
        assert!(owners(renamed).unwrap().contains("no owner to compare"));
        let elsewhere = doubt_about(Listing::Crate {
            links: vec!["https://github.com/b/tool".into()],
            owners: vec!["a".into()],
        });
        assert!(elsewhere.unwrap().contains("links to https://github.com/b/tool"));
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
    fn links_are_read_from_winget_manifests_and_debian_pages() {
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
