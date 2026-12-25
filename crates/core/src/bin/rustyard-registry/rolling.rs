use super::reconcile::{Alerts, compare};
use super::resolve::Resolved;
use rustyard_core::github::{self, Job, Run};
use rustyard_core::policy::{Accept, Policy};
use rustyard_core::registry::App;
use rustyard_core::virustotal;
use std::collections::BTreeMap;

pub trait Builds {
    fn tag_commit(&mut self, owner: &str, repo: &str, tag: &str) -> Result<Option<String>, String>;
    fn commit_on_branch(&mut self, owner: &str, repo: &str, branch: &str, commit: &str) -> Result<bool, String>;
    fn push_runs(&mut self, owner: &str, repo: &str, commit: &str) -> Result<Vec<Run>, String>;
    fn run_jobs(&mut self, owner: &str, repo: &str, run: u64) -> Result<Vec<Job>, String>;
}

pub struct GitHub;

impl Builds for GitHub {
    fn tag_commit(&mut self, owner: &str, repo: &str, tag: &str) -> Result<Option<String>, String> {
        github::tag_commit(owner, repo, tag).map_err(|e| e.to_string())
    }
    fn commit_on_branch(&mut self, owner: &str, repo: &str, branch: &str, commit: &str) -> Result<bool, String> {
        github::commit_on_branch(owner, repo, branch, commit).map_err(|e| e.to_string())
    }
    fn push_runs(&mut self, owner: &str, repo: &str, commit: &str) -> Result<Vec<Run>, String> {
        github::push_runs(owner, repo, commit).map_err(|e| e.to_string())
    }
    fn run_jobs(&mut self, owner: &str, repo: &str, run: u64) -> Result<Vec<Job>, String> {
        github::run_jobs(owner, repo, run).map_err(|e| e.to_string())
    }
}

pub fn accept_rebuilds(
    policy: &Policy,
    resolved: &[Resolved],
    before: &BTreeMap<String, App>,
    builds: &mut dyn Builds,
    alerts: &mut Alerts,
) -> Policy {
    let mut followed = policy.clone();
    for r in resolved {
        let id = r.app.id();
        let Some(prev) = before.get(id) else {
            continue;
        };
        let Some(tag) = r.app.meta.latest_version.as_deref() else {
            continue;
        };
        let Some(workflow) = policy.rolling_workflow(id, tag) else {
            continue;
        };
        if prev.meta.latest_version.as_deref() != Some(tag) || compare(prev, &r.app, policy).hold.is_empty() {
            continue;
        }
        match rebuilt_files(prev, r, tag, workflow, builds) {
            Ok(sha256) => {
                println!("{id}: {tag} was published again by {workflow}");
                followed.accept.push(Accept {
                    app: id.into(),
                    sha256,
                    ..Accept::default()
                });
            }
            Err(why) => alerts.add(id, format!("{tag} is not followed as a rolling release: {why}")),
        }
    }
    followed
}

fn rebuilt_files(
    prev: &App,
    r: &Resolved,
    tag: &str,
    workflow: &str,
    builds: &mut dyn Builds,
) -> Result<Vec<String>, String> {
    let release = r.release.as_ref().ok_or("it has no release")?;
    let published = release.published_at.as_deref().ok_or("it has no publishing time")?;
    if prev
        .meta
        .released_at
        .as_deref()
        .is_none_or(|before| published <= before)
    {
        return Err("files were replaced without publishing the release again".into());
    }
    for file in &release.assets {
        if !file.uploaded_by_actions() {
            return Err(format!("GitHub Actions did not upload {}", file.name));
        }
        if file.updated_at.as_deref().is_none_or(|uploaded| uploaded > published) {
            return Err(format!("{} was uploaded after the release was published", file.name));
        }
    }

    let (owner, repo) = r.app.manifest.github().ok_or("not a GitHub repository")?;
    let branch = r.default_branch.as_str();
    let commit = builds
        .tag_commit(owner, repo, tag)?
        .ok_or_else(|| format!("there is no tag {tag}"))?;
    if !builds.commit_on_branch(owner, repo, branch, &commit)? {
        return Err(format!("its commit {commit} is not on {branch}"));
    }
    let runs = builds.push_runs(owner, repo, &commit)?;
    for run in runs.iter().filter(|run| built(run, workflow, branch, &commit)) {
        let jobs = builds.run_jobs(owner, repo, run.id)?;
        if jobs.iter().any(|job| was_running(job, published)) {
            return Ok(release
                .assets
                .iter()
                .filter_map(|file| file.digest.as_deref().and_then(virustotal::sha256_of))
                .map(str::to_ascii_lowercase)
                .collect());
        }
    }
    Err(format!(
        "no successful run of {workflow} for a push of {commit} to {branch} was running when it was published"
    ))
}

fn built(run: &Run, workflow: &str, branch: &str, commit: &str) -> bool {
    run.path == workflow
        && run.event == "push"
        && run.head_branch.as_deref() == Some(branch)
        && run.head_sha == commit
        && run.conclusion.as_deref() == Some("success")
}

// EXTERNAL: GitHub moves a run's `updated_at` when it deletes the run's logs months later; its jobs keep their times.
fn was_running(job: &Job, at: &str) -> bool {
    job.conclusion.as_deref() == Some("success") && during(job, at)
}

pub(super) fn during(job: &Job, at: &str) -> bool {
    job.started_at.as_deref().is_some_and(|started| started <= at)
        && job.completed_at.as_deref().is_some_and(|completed| at <= completed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reconcile::reconcile;
    use crate::test_support::{TAR, app};
    use rustyard_core::github::{Account, Release, ReleaseAsset};

    const ZIP: &str = "tool-x86_64-pc-windows-msvc.zip";
    const COMMIT: &str = "b0c3fe8883e432cc0c11a0a004e26f3569976938";
    const WORKFLOW: &str = ".github/workflows/nightly.yml";
    const OFFERED: &str = "2026-12-17T02:39:02Z";
    const STARTED: &str = "2026-12-24T06:22:00Z";
    const UPLOADED: &str = "2026-12-24T06:22:16Z";
    const PUBLISHED: &str = "2026-12-24T06:22:36Z";
    const COMPLETED: &str = "2026-12-24T06:22:38Z";

    struct Fake {
        commit: Option<String>,
        on_branch: bool,
        runs: Vec<Run>,
        jobs: Vec<Job>,
        fails: bool,
        calls: u32,
    }

    impl Fake {
        fn answer<T>(&mut self, value: T) -> Result<T, String> {
            self.calls += 1;
            if self.fails {
                Err("rate limited".into())
            } else {
                Ok(value)
            }
        }
    }

    impl Builds for Fake {
        fn tag_commit(&mut self, _: &str, _: &str, _: &str) -> Result<Option<String>, String> {
            self.answer(self.commit.clone())
        }
        fn commit_on_branch(&mut self, _: &str, _: &str, _: &str, _: &str) -> Result<bool, String> {
            self.answer(self.on_branch)
        }
        fn push_runs(&mut self, _: &str, _: &str, _: &str) -> Result<Vec<Run>, String> {
            self.answer(self.runs.clone())
        }
        fn run_jobs(&mut self, _: &str, _: &str, _: u64) -> Result<Vec<Job>, String> {
            self.answer(self.jobs.clone())
        }
    }

    fn job(started: &str, completed: &str) -> Job {
        Job {
            conclusion: Some("success".into()),
            started_at: Some(started.into()),
            completed_at: Some(completed.into()),
        }
    }

    fn nightly_build() -> Fake {
        Fake {
            commit: Some(COMMIT.into()),
            on_branch: true,
            runs: vec![Run {
                id: 7,
                path: WORKFLOW.into(),
                event: "push".into(),
                head_branch: Some("main".into()),
                head_sha: COMMIT.into(),
                conclusion: Some("success".into()),
                created_at: None,
                updated_at: None,
            }],
            jobs: vec![
                job("2026-12-24T05:58:32Z", "2026-12-24T06:21:51Z"),
                job(STARTED, COMPLETED),
            ],
            fails: false,
            calls: 0,
        }
    }

    fn digest(c: char) -> String {
        format!("sha256:{}", c.to_string().repeat(64))
    }

    fn offered(tag: &str) -> App {
        let mut a = app(tag, Some(1), Some(9), &[(TAR, &digest('a')), (ZIP, &digest('b'))]);
        a.meta.released_at = Some(OFFERED.into());
        a
    }

    fn replaced(tag: &str) -> Resolved {
        let mut a = app(tag, Some(1), Some(9), &[(TAR, &digest('c')), (ZIP, &digest('d'))]);
        a.meta.released_at = Some(PUBLISHED.into());
        let assets = a
            .meta
            .assets
            .iter()
            .map(|file| ReleaseAsset {
                name: file.name.clone(),
                browser_download_url: file.url.clone(),
                size: file.size,
                digest: file.digest.clone(),
                uploader: Some(Account {
                    login: "github-actions[bot]".into(),
                    kind: "Bot".into(),
                    created_at: None,
                    public_repos: None,
                    followers: None,
                }),
                updated_at: Some(UPLOADED.into()),
            })
            .collect();
        Resolved {
            app: a,
            report: Vec::new(),
            warn: Vec::new(),
            funding_unknown: false,
            by_actions: Vec::new(),
            default_branch: "main".into(),
            release: Some(Release {
                tag_name: tag.into(),
                published_at: Some(PUBLISHED.into()),
                draft: false,
                prerelease: false,
                assets,
            }),
        }
    }

    fn nightly_policy() -> Policy {
        Policy::parse(&format!(
            "[[accept]]\napp = \"tool\"\nrolling = \"nightly\"\nworkflow = \"{WORKFLOW}\"\n"
        ))
        .unwrap()
    }

    fn index(prev: App, fresh: Resolved, policy: &Policy, builds: &mut Fake) -> (App, String) {
        let before = BTreeMap::from([("tool".to_string(), prev)]);
        let resolved = vec![fresh];
        let mut alerts = Alerts::default();
        let followed = accept_rebuilds(policy, &resolved, &before, builds, &mut alerts);
        let mut apps = reconcile(resolved, &before, &followed, &mut alerts);
        assert_eq!(apps.len(), 1);
        (apps.remove(0), alerts.markdown())
    }

    fn assert_held(fresh: Resolved, mut builds: Fake, why: &str) {
        let (offers, alerts) = index(offered("nightly"), fresh, &nightly_policy(), &mut builds);
        assert_eq!(offers.meta.assets, offered("nightly").meta.assets, "{why}");
        assert!(alerts.contains("- Held: "), "{alerts}");
        assert!(alerts.contains(why), "expected `{why}` in {alerts}");
    }

    fn release(r: &mut Resolved) -> &mut Release {
        r.release.as_mut().unwrap()
    }

    #[test]
    fn a_rolling_tag_its_workflow_published_again_is_followed() {
        let fresh = replaced("nightly");
        let expected = fresh.app.clone();
        let (offers, alerts) = index(offered("nightly"), fresh, &nightly_policy(), &mut nightly_build());
        assert_eq!(offers, expected);
        assert_eq!(alerts, "");
    }

    #[test]
    fn a_file_swapped_in_a_versioned_release_is_held_with_and_without_a_rolling_entry() {
        for policy in [Policy::default(), nightly_policy()] {
            let mut builds = nightly_build();
            let (offers, alerts) = index(offered("v1.2.0"), replaced("v1.2.0"), &policy, &mut builds);
            assert_eq!(offers.meta.assets, offered("v1.2.0").meta.assets);
            assert!(alerts.contains("was replaced after it was released"), "{alerts}");
            assert_eq!(builds.calls, 0);
        }
    }

    #[test]
    fn a_rolling_tag_no_maintainer_accepted_is_held() {
        let mut builds = nightly_build();
        let (offers, alerts) = index(offered("nightly"), replaced("nightly"), &Policy::default(), &mut builds);
        assert_eq!(offers.meta.assets, offered("nightly").meta.assets);
        assert!(alerts.contains("- Held: "), "{alerts}");
        assert_eq!(builds.calls, 0);
    }

    #[test]
    fn a_file_swapped_inside_a_rolling_release_is_held() {
        let mut same_release = replaced("nightly");
        release(&mut same_release).published_at = Some(OFFERED.into());
        assert_held(
            same_release,
            nightly_build(),
            "replaced without publishing the release again",
        );
        let mut late = replaced("nightly");
        release(&mut late).assets[1].updated_at = Some(COMPLETED.into());
        assert_held(late, nightly_build(), "was uploaded after the release was published");
        let mut undated = replaced("nightly");
        release(&mut undated).assets[0].updated_at = None;
        assert_held(undated, nightly_build(), "was uploaded after the release was published");
    }

    #[test]
    fn a_rolling_release_with_a_file_a_person_uploaded_is_held() {
        let mut fresh = replaced("nightly");
        let uploader = release(&mut fresh).assets[1].uploader.as_mut().unwrap();
        uploader.login = "someone".into();
        uploader.kind = "User".into();
        assert_held(fresh, nightly_build(), "GitHub Actions did not upload");
    }

    #[test]
    fn a_rolling_tag_off_the_default_branch_is_held() {
        let builds = Fake {
            on_branch: false,
            ..nightly_build()
        };
        assert_held(replaced("nightly"), builds, "is not on main");
        let builds = Fake {
            commit: None,
            ..nightly_build()
        };
        assert_held(replaced("nightly"), builds, "there is no tag nightly");
    }

    #[test]
    fn only_a_successful_push_run_of_the_named_workflow_counts() {
        let changes: [fn(&mut Run); 5] = [
            |run| run.path = ".github/workflows/other.yml".into(),
            |run| run.event = "workflow_dispatch".into(),
            |run| run.head_branch = Some("feature".into()),
            |run| run.head_sha = "0".repeat(40),
            |run| run.conclusion = Some("failure".into()),
        ];
        for change in changes {
            let mut builds = nightly_build();
            change(&mut builds.runs[0]);
            assert_held(replaced("nightly"), builds, "no successful run of");
        }
        let builds = Fake {
            runs: Vec::new(),
            ..nightly_build()
        };
        assert_held(replaced("nightly"), builds, "no successful run of");
    }

    #[test]
    fn a_rolling_release_published_while_no_job_ran_is_held() {
        for times in [("2026-12-24T06:22:37Z", COMPLETED), (STARTED, "2026-12-24T06:22:35Z")] {
            let builds = Fake {
                jobs: vec![job(times.0, times.1)],
                ..nightly_build()
            };
            assert_held(replaced("nightly"), builds, "was running when it was published");
        }
        let mut builds = nightly_build();
        builds.jobs[1].conclusion = Some("cancelled".into());
        assert_held(replaced("nightly"), builds, "was running when it was published");
    }

    #[test]
    fn a_rolling_release_github_does_not_answer_about_is_held() {
        let builds = Fake {
            fails: true,
            ..nightly_build()
        };
        assert_held(replaced("nightly"), builds, "rate limited");
    }

    #[test]
    fn a_rolling_entry_does_not_accept_a_new_owner() {
        let mut fresh = replaced("nightly");
        fresh.app.meta.owner_id = Some(10);
        let (offers, alerts) = index(offered("nightly"), fresh, &nightly_policy(), &mut nightly_build());
        assert_eq!(offers.meta.assets, offered("nightly").meta.assets);
        assert!(alerts.contains("moved to another owner"), "{alerts}");
    }

    #[test]
    fn unchanged_rolling_files_are_not_asked_about() {
        let mut fresh = replaced("nightly");
        fresh.app = offered("nightly");
        let mut builds = nightly_build();
        let (_, alerts) = index(offered("nightly"), fresh, &nightly_policy(), &mut builds);
        assert_eq!((builds.calls, alerts.as_str()), (0, ""));
    }
}
