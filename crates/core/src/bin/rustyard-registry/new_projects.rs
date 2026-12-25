use super::build::same_manifest;
use super::reconcile::{Alerts, release_blocked, with_repo_facts};
use super::release_files::offered_files;
use super::{review, verified};
use rustyard_core::policy::Policy;
use rustyard_core::registry::App;
use rustyard_core::virustotal;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Provenance {
    Person,
    Actions,
    Attested,
}

fn provenance(app: &App) -> Option<Provenance> {
    let shas: Vec<String> = offered_files(&app.manifest, &app.meta.assets)
        .iter()
        .filter_map(|f| f.digest.as_deref().and_then(virustotal::sha256_of))
        .map(|sha| sha.to_ascii_lowercase())
        .collect();
    if shas.is_empty() {
        return None;
    }
    let all = |list: &[String]| shas.iter().all(|s| list.contains(s));
    Some(if all(&app.meta.attested) {
        Provenance::Attested
    } else if all(&app.meta.uploaded_by_actions) {
        Provenance::Actions
    } else {
        Provenance::Person
    })
}

pub(super) fn hold_weaker_releases(
    apps: &mut [App],
    before: &BTreeMap<String, App>,
    policy: &Policy,
    alerts: &mut Alerts,
) {
    for app in apps.iter_mut() {
        let Some(prev) = before.get(app.id()) else { continue };
        if !app.new_project() || release_blocked(prev, policy) || same_offer(prev, app) {
            continue;
        }
        let (Some(was), Some(now)) = (provenance(prev), provenance(app)) else {
            continue;
        };
        let fresh = app.meta.latest_version.clone().unwrap_or_default();
        if now >= was || policy.accepts_version(app.id(), &fresh) {
            continue;
        }
        let old = prev.meta.latest_version.clone().unwrap_or_default();
        let (now, was) = (describe(now), describe(was));
        let change = if fresh == old {
            format!("{fresh}'s files are now {now}, but were {was}")
        } else {
            format!("{fresh}'s files were {now}, but {old}'s were {was}")
        };
        alerts.add(
            app.id(),
            format!(
                "Held: {change}. If that is expected, add \
                 `[[accept]] app = \"{}\" version = \"{fresh}\"` to security.toml",
                app.id()
            ),
        );
        alerts.add(
            app.id(),
            format!("Rustyard keeps offering {old} until this is resolved."),
        );
        *app = with_repo_facts(prev, app);
    }
}

// EXTERNAL: VirusTotal's free key allows 4 requests a minute and 500 a day.
pub(super) const SCAN_BUDGET: u32 = 72;

pub(super) fn leave_out_unscanned_listings(
    apps: &mut Vec<App>,
    before: &BTreeMap<String, App>,
    policy: &Policy,
    alerts: &mut Alerts,
    vt: &mut dyn review::Scanner,
    budget: &mut u32,
) {
    apps.retain(|app| {
        let version = app.meta.latest_version.as_deref().unwrap_or_default();
        before.contains_key(app.id())
            || !app.new_project()
            || app.meta.verified_build == Some(true)
            || policy.accepts_version(app.id(), version)
            || scanned_for_listing(app, vt, alerts, budget)
    });
}

fn same_offer(prev: &App, fresh: &App) -> bool {
    prev.meta.latest_version == fresh.meta.latest_version
        && (!same_manifest(prev, &fresh.manifest) || verified::same_files(prev, fresh))
}

fn scanned_for_listing(app: &App, vt: &mut dyn review::Scanner, alerts: &mut Alerts, budget: &mut u32) -> bool {
    let id = app.id();
    let version = app.meta.latest_version.as_deref().unwrap_or_default();
    let scans = scan_offered(app, vt, budget);
    if !scans.flagged.is_empty() && !scans.only_defender {
        alerts.add(
            id,
            format!(
                "Held: VirusTotal flags {version}'s {}. If that is a mistake, add \
                 `[[accept]] app = \"{id}\" version = \"{version}\"` to security.toml",
                scans.flagged.join(", ")
            ),
        );
        alerts.add(id, "Left out: there is no previous entry to keep.".into());
        return false;
    }
    if !scans.unscanned.is_empty() {
        println!(
            "{id}: left out until VirusTotal has scanned {version}'s {}",
            scans.unscanned.join(", ")
        );
        return false;
    }
    true
}

struct Scans {
    flagged: Vec<String>,
    only_defender: bool,
    unscanned: Vec<String>,
}

fn scan_offered(app: &App, vt: &mut dyn review::Scanner, budget: &mut u32) -> Scans {
    let mut flagged = Vec::new();
    let mut only_defender = true;
    let mut unscanned = Vec::new();
    for f in review::files(&app.manifest, &app.meta.assets) {
        if *budget == 0 {
            unscanned.push(f.name);
            continue;
        }
        let verdict = review::scan_file(&f, vt, 0).1;
        let requests = if matches!(verdict, review::Verdict::Done(_)) {
            1
        } else {
            2
        };
        *budget = budget.saturating_sub(requests);
        match verdict {
            review::Verdict::Done(scan) if scan.clean() => {}
            review::Verdict::Done(scan) => {
                only_defender &= scan.only_defender();
                flagged.push(format!("{} ({} of {} engines)", f.name, scan.flagged, scan.engines));
            }
            review::Verdict::Pending | review::Verdict::OutOfBudget | review::Verdict::Failed(_) => {
                unscanned.push(f.name)
            }
        }
    }
    Scans {
        flagged,
        only_defender,
        unscanned,
    }
}

fn describe(p: Provenance) -> &'static str {
    match p {
        Provenance::Person => "uploaded by a person",
        Provenance::Actions => "uploaded by GitHub Actions",
        Provenance::Attested => "attested by GitHub",
    }
}

pub(super) fn check_attestations(
    apps: &mut [App],
    before: &BTreeMap<String, App>,
    policy: &Policy,
    lookup: &mut dyn FnMut(&str, &str, &str) -> Result<bool, String>,
) {
    let seen = |a: &App| -> Vec<(String, bool)> {
        offered_files(&a.manifest, &a.meta.assets)
            .iter()
            .filter_map(|f| f.digest.as_deref().and_then(virustotal::sha256_of))
            .map(|sha| {
                let sha = sha.to_ascii_lowercase();
                let yes = a.meta.attested.contains(&sha);
                (sha, yes)
            })
            .collect()
    };
    let known: BTreeMap<String, bool> = before.values().filter(|a| a.new_project()).flat_map(seen).collect();
    for app in apps.iter_mut() {
        if !app.new_project() {
            app.meta.attested.clear();
            continue;
        }
        let Some((owner, repo)) = app.manifest.github().map(|(o, r)| (o.to_string(), r.to_string())) else {
            continue;
        };
        let mut attested = Vec::new();
        let mut unknown = false;
        for (sha, _) in seen(app) {
            let yes = match known.get(&sha) {
                Some(&yes) => yes,
                None => lookup(&owner, &repo, &sha).unwrap_or_else(|e| {
                    println!("{}: build attestation: {e}", app.id());
                    unknown = true;
                    false
                }),
            };
            if yes && !attested.contains(&sha) {
                attested.push(sha);
            }
        }
        app.meta.attested = attested;
        if unknown && let Some(prev) = before.get(app.id()).filter(|p| !release_blocked(p, policy)) {
            *app = with_repo_facts(prev, app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::by_actions;
    use crate::test_support::{NEW, SHA, TAR, new_project, release};
    use rustyard_core::github;

    fn attest(apps: &mut [App], before: &BTreeMap<String, App>, answer: bool) -> u32 {
        let mut asked = 0;
        check_attestations(apps, before, &Policy::default(), &mut |owner, repo, sha| {
            assert_eq!((owner, repo, sha), ("a", "tool", SHA));
            asked += 1;
            Ok(answer)
        });
        asked
    }

    #[test]
    fn new_projects_record_attested_files_and_reuse_the_answer() {
        let mut apps = [new_project(&[TAR])];
        assert_eq!(attest(&mut apps, &BTreeMap::new(), true), 1);
        assert_eq!(apps[0].meta.attested, [SHA]);

        let before = BTreeMap::from([("tool".to_string(), apps[0].clone())]);
        let mut again = [new_project(&[TAR])];
        assert_eq!(attest(&mut again, &before, false), 0);
        assert_eq!(again[0].meta.attested, [SHA]);
    }

    #[test]
    fn a_failed_attestation_lookup_keeps_the_previous_release() {
        let prev = new_project(&[TAR]);
        let before = BTreeMap::from([("tool".to_string(), prev.clone())]);
        let mut fresh = prev.clone();
        fresh.meta.latest_version = Some("v2".into());
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut apps = [fresh];
        check_attestations(&mut apps, &before, &Policy::default(), &mut |_, _, _| {
            Err("HTTP 502".into())
        });
        assert_eq!(apps[0], prev);
    }

    #[test]
    fn a_release_uploaded_by_hand_after_one_from_actions_is_held() {
        let mut prev = new_project(&[TAR]);
        prev.meta.uploaded_by_actions = vec![SHA.into()];
        let before = BTreeMap::from([("tool".to_string(), prev)]);
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        let mut alerts = Alerts::default();

        let mut apps = [fresh.clone()];
        hold_weaker_releases(&mut apps, &before, &Policy::default(), &mut alerts);
        assert_eq!(apps[0].meta.latest_version.as_deref(), Some("v1"));
        assert!(alerts.0["tool"][0].starts_with("Held: v2's files were uploaded by a person"));

        let accepted = Policy::parse("[[accept]]\napp = \"tool\"\nversion = \"v2\"\n").unwrap();
        let mut apps = [fresh.clone()];
        hold_weaker_releases(&mut apps, &before, &accepted, &mut Alerts::default());
        assert_eq!(apps[0].meta.latest_version.as_deref(), Some("v2"));

        fresh.meta.uploaded_by_actions = vec![SHA.into()];
        let mut apps = [fresh];
        hold_weaker_releases(&mut apps, &before, &Policy::default(), &mut Alerts::default());
        assert_eq!(apps[0].meta.latest_version.as_deref(), Some("v2"));
    }

    #[test]
    fn a_file_added_by_hand_to_a_release_from_actions_is_held() {
        let mut prev = new_project(&[TAR]);
        prev.meta.uploaded_by_actions = vec![SHA.into()];
        let before = BTreeMap::from([("tool".to_string(), prev.clone())]);
        let mut fresh = prev.clone();
        fresh.meta.assets[0].name = "tool-x86_64-linux.tar.gz".into();
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut alerts = Alerts::default();
        let mut apps = [fresh];
        hold_weaker_releases(&mut apps, &before, &Policy::default(), &mut alerts);
        assert_eq!(apps[0].meta.assets, prev.meta.assets);
        assert!(alerts.0["tool"][0].starts_with("Held: v1's files are now uploaded by a person"));
    }

    #[test]
    fn a_bot_other_than_actions_does_not_count_as_actions() {
        let mut r = published("v1", &sha_of(1));
        let mut upload = |login: &str| {
            r.assets[0].uploader = Some(github::Account {
                login: login.into(),
                kind: "Bot".into(),
                created_at: None,
                public_repos: None,
                followers: None,
            });
            by_actions(&r)
        };
        assert_eq!(upload("github-actions[bot]"), [sha_of(1)]);
        assert!(upload("someones-app[bot]").is_empty());
    }

    struct Vt(virustotal::Lookup);

    impl review::Scanner for Vt {
        fn lookup(&mut self, _: &str) -> Result<virustotal::Lookup, String> {
            Ok(self.0.clone())
        }
        fn download(&mut self, _: &str) -> Result<Vec<u8>, String> {
            Ok(b"file".to_vec())
        }
        fn upload(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn wait(&mut self) {}
    }

    fn sha_of(n: u32) -> String {
        format!("{n:064x}")
    }

    fn published(tag: &str, sha: &str) -> github::Release {
        let mut r = release(tag, NEW);
        r.assets[0].digest = Some(format!("sha256:{sha}"));
        r
    }

    fn clean(sha: &str) -> virustotal::Lookup {
        virustotal::Lookup::Done(virustotal::Scan {
            sha256: sha.into(),
            flagged: 0,
            engines: 60,
            defender: false,
            flagged_by: BTreeMap::new(),
        })
    }

    fn first_listing(answer: virustotal::Lookup, policy: &Policy, before: &BTreeMap<String, App>) -> (bool, Alerts) {
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        let mut apps = vec![fresh];
        let mut alerts = Alerts::default();
        leave_out_unscanned_listings(
            &mut apps,
            before,
            policy,
            &mut alerts,
            &mut Vt(answer),
            &mut SCAN_BUDGET.clone(),
        );
        (!apps.is_empty(), alerts)
    }

    fn flagged_by(defender: bool, flagged: u32) -> virustotal::Lookup {
        virustotal::Lookup::Done(virustotal::Scan {
            sha256: SHA.into(),
            flagged,
            engines: 60,
            defender,
            flagged_by: BTreeMap::new(),
        })
    }

    #[test]
    fn a_new_app_is_listed_once_its_release_is_scanned_clean() {
        let none = BTreeMap::new();
        let policy = Policy::default();
        assert!(first_listing(clean(SHA), &policy, &none).0);

        let (listed, alerts) = first_listing(virustotal::Lookup::Unknown, &policy, &none);
        assert!(!listed);
        assert!(alerts.0.is_empty(), "{:?}", alerts.0);

        let (listed, alerts) = first_listing(flagged_by(true, 5), &policy, &none);
        assert!(!listed);
        assert!(alerts.0["tool"][1].starts_with("Left out"), "{:?}", alerts.0);

        let accepted = Policy::parse("[[accept]]\napp = \"tool\"\nversion = \"v2\"\n").unwrap();
        assert!(first_listing(flagged_by(true, 5), &accepted, &none).0);
    }

    #[test]
    fn a_new_app_only_defender_flags_was_already_decided_by_a_maintainer() {
        let (listed, alerts) = first_listing(flagged_by(true, 1), &Policy::default(), &BTreeMap::new());
        assert!(listed);
        assert!(alerts.0.is_empty(), "{:?}", alerts.0);
    }

    #[test]
    fn a_new_release_of_a_listed_app_is_not_scanned() {
        struct NoScans;
        impl review::Scanner for NoScans {
            fn lookup(&mut self, sha: &str) -> Result<virustotal::Lookup, String> {
                panic!("looked up {sha}")
            }
            fn download(&mut self, url: &str) -> Result<Vec<u8>, String> {
                panic!("downloaded {url}")
            }
            fn upload(&mut self, name: &str, _: &[u8]) -> Result<(), String> {
                panic!("uploaded {name}")
            }
            fn wait(&mut self) {}
        }
        let before = BTreeMap::from([("tool".to_string(), new_project(&[TAR]))]);
        let mut fresh = new_project(&[TAR]);
        fresh.meta.latest_version = Some("v2".into());
        fresh.meta.assets[0].digest = Some(format!("sha256:{}", sha_of(2)));
        let mut apps = vec![fresh.clone()];
        let mut alerts = Alerts::default();
        leave_out_unscanned_listings(
            &mut apps,
            &before,
            &Policy::default(),
            &mut alerts,
            &mut NoScans,
            &mut SCAN_BUDGET.clone(),
        );
        assert_eq!(apps, [fresh]);
        assert!(alerts.0.is_empty(), "{:?}", alerts.0);
    }

    #[test]
    fn a_new_app_with_a_verified_build_is_listed_without_a_scan() {
        let mut fresh = new_project(&[TAR]);
        fresh.meta.verified_build = Some(true);
        let mut apps = vec![fresh];
        leave_out_unscanned_listings(
            &mut apps,
            &BTreeMap::new(),
            &Policy::default(),
            &mut Alerts::default(),
            &mut Vt(virustotal::Lookup::Unknown),
            &mut SCAN_BUDGET.clone(),
        );
        assert_eq!(apps.len(), 1);
    }

    #[test]
    fn established_projects_are_not_looked_up() {
        let mut apps = [new_project(&[TAR])];
        apps[0].meta.new_project = false;
        apps[0].meta.attested = vec![SHA.into()];
        assert_eq!(attest(&mut apps, &BTreeMap::new(), true), 0);
        assert!(apps[0].meta.attested.is_empty());
    }
}
