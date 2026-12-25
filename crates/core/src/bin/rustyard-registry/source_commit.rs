use super::audit::{Check, Outcome, plain};
use super::review::{File, Lookups};
use super::rolling::during;
use rustyard_core::github::{Job, Release, Run};
use std::collections::BTreeMap;

pub const SOURCE_COMMIT: &str = "Source commit";

const RUNS_READ: usize = 5;

enum Built {
    FromReviewed,
    From(String),
    Unknown,
}

pub fn check(
    files: &[File],
    release: Option<&Release>,
    owner: &str,
    repo: &str,
    commit: &str,
    gh: &mut dyn Lookups,
) -> Option<Check> {
    let mut uploads = Uploads::new(owner, repo, commit, files, release);
    let mut right = 0;
    let mut wrong = Vec::new();
    let mut unknown = Vec::new();
    for f in files {
        let name = format!("`{}`", plain(&f.name));
        let attested = f.sha256.as_deref().map(|sha| gh.attestation(owner, repo, sha));
        let built = match attested {
            Some(Ok(Some(a))) if a.commits.iter().any(|c| c.eq_ignore_ascii_case(commit)) => Built::FromReviewed,
            Some(Ok(Some(a))) => a.commits.into_iter().next().map_or(Built::Unknown, Built::From),
            Some(Err(_)) => Built::Unknown,
            Some(Ok(None)) | None => match uploads.of(f, gh) {
                Some(built) => built,
                None => continue,
            },
        };
        match built {
            Built::FromReviewed => right += 1,
            Built::From(other) => wrong.push(format!("{name} from `{}`", plain(&short(&other)))),
            Built::Unknown => unknown.push(name),
        }
    }
    let reviewed = short(commit);
    if !wrong.is_empty() {
        return Some(Check::new(
            SOURCE_COMMIT,
            Outcome::Human,
            format!(
                "The source review reads commit `{reviewed}`, but GitHub built files for another commit: {}.",
                wrong.join(", ")
            ),
        ));
    }
    if !unknown.is_empty() {
        return Some(Check::new(
            SOURCE_COMMIT,
            Outcome::Unproven,
            format!(
                "GitHub does not say which commit these were built from: {}.",
                unknown.join(", ")
            ),
        ));
    }
    (right > 0).then(|| {
        Check::new(
            SOURCE_COMMIT,
            Outcome::Pass,
            format!(
                "GitHub built {right} of {} files for commit `{reviewed}`, the one reviewed.",
                files.len()
            ),
        )
    })
}

pub fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}

struct Uploads<'a> {
    owner: &'a str,
    repo: &'a str,
    commit: &'a str,
    at: BTreeMap<String, Option<String>>,
    latest: String,
    reviewed: Option<Result<Vec<Run>, String>>,
    all: Option<Result<Vec<Run>, String>>,
    jobs: BTreeMap<u64, Vec<Job>>,
}

impl<'a> Uploads<'a> {
    fn new(owner: &'a str, repo: &'a str, commit: &'a str, files: &[File], release: Option<&Release>) -> Uploads<'a> {
        let at: BTreeMap<String, Option<String>> = release
            .iter()
            .flat_map(|r| &r.assets)
            .filter(|a| a.uploaded_by_actions() && files.iter().any(|f| f.url == a.browser_download_url))
            .map(|a| (a.browser_download_url.clone(), a.updated_at.clone()))
            .collect();
        Uploads {
            owner,
            repo,
            commit,
            latest: at.values().flatten().max().cloned().unwrap_or_default(),
            at,
            reviewed: None,
            all: None,
            jobs: BTreeMap::new(),
        }
    }

    fn of(&mut self, file: &File, gh: &mut dyn Lookups) -> Option<Built> {
        let Some(at) = self.at.get(&file.url)?.clone() else {
            return Some(Built::Unknown);
        };
        let (owner, repo, commit) = (self.owner, self.repo, self.commit);
        let latest = self.latest.clone();
        let reviewed = self
            .reviewed
            .get_or_insert_with(|| gh.runs(owner, repo, Some(commit), &latest));
        let Ok(reviewed) = reviewed.clone() else {
            return Some(Built::Unknown);
        };
        if self.uploading(&reviewed, &at, gh).is_some() {
            return Some(Built::FromReviewed);
        }
        let all = self.all.get_or_insert_with(|| gh.runs(owner, repo, None, &latest));
        let others: Vec<Run> = all
            .iter()
            .flatten()
            .filter(|r| !r.head_sha.eq_ignore_ascii_case(commit))
            .cloned()
            .collect();
        Some(
            self.uploading(&others, &at, gh)
                .map_or(Built::Unknown, |r| Built::From(r.head_sha)),
        )
    }

    // EXTERNAL: a run's `updated_at` can be long after it ended, so only its jobs say whether it was going on.
    fn uploading(&mut self, runs: &[Run], at: &str, gh: &mut dyn Lookups) -> Option<Run> {
        runs.iter()
            .filter(|r| r.created_at.as_deref().is_some_and(|c| c <= at))
            .filter(|r| r.updated_at.as_deref().is_some_and(|u| at <= u))
            .take(RUNS_READ)
            .find(|r| {
                self.jobs
                    .entry(r.id)
                    .or_insert_with(|| gh.jobs(self.owner, self.repo, r.id).unwrap_or_default())
                    .iter()
                    .any(|j| during(j, at))
            })
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::tests::{FakeGitHub, release_file};
    use rustyard_core::github::{Account, Attestation, ReleaseAsset};

    const REVIEWED: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const UPLOADED: &str = "2026-12-20T10:05:00Z";

    fn run(id: u64, commit: &str) -> Run {
        Run {
            id,
            path: ".github/workflows/release.yml".into(),
            event: "push".into(),
            head_branch: Some("main".into()),
            head_sha: commit.into(),
            conclusion: Some("success".into()),
            created_at: Some("2026-12-20T10:00:00Z".into()),
            updated_at: Some("2026-12-20T10:10:00Z".into()),
        }
    }

    fn release() -> Release {
        Release {
            tag_name: "v1".into(),
            published_at: None,
            draft: false,
            prerelease: false,
            assets: vec![ReleaseAsset {
                name: "tool.zip".into(),
                browser_download_url: release_file("tool.zip").url,
                size: 1,
                digest: None,
                uploader: Some(Account {
                    login: "github-actions[bot]".into(),
                    kind: "Bot".into(),
                    created_at: None,
                    public_repos: None,
                    followers: None,
                }),
                updated_at: Some(UPLOADED.into()),
            }],
        }
    }

    fn checked(gh: &mut FakeGitHub) -> Option<Check> {
        check(&[release_file("tool.zip")], Some(&release()), "a", "tool", REVIEWED, gh)
    }

    #[test]
    fn an_attested_file_must_be_built_from_the_reviewed_commit() {
        let attested = |commits: &[&str]| FakeGitHub {
            attestation: Some(Attestation {
                commits: commits.iter().map(|c| c.to_string()).collect(),
            }),
            ..FakeGitHub::default()
        };
        assert_eq!(checked(&mut attested(&[REVIEWED])).unwrap().outcome, Outcome::Pass);
        let c = checked(&mut attested(&[OTHER])).unwrap();
        assert_eq!(c.outcome, Outcome::Human);
        assert!(c.detail.contains("`tool.zip` from `bbbbbbb`"), "{}", c.detail);
        assert_eq!(checked(&mut attested(&[])).unwrap().outcome, Outcome::Unproven);
    }

    #[test]
    fn a_file_actions_uploaded_must_come_from_a_run_of_the_reviewed_commit() {
        let job = |from: &str, to: &str| Job {
            conclusion: Some("success".into()),
            started_at: Some(from.into()),
            completed_at: Some(to.into()),
        };
        let uploading = job("2026-12-20T10:01:00Z", "2026-12-20T10:06:00Z");
        let with = |runs: Vec<Run>, jobs: Vec<Job>| FakeGitHub {
            runs,
            jobs,
            ..FakeGitHub::default()
        };
        let both = vec![run(1, OTHER), run(2, REVIEWED)];
        let c = checked(&mut with(both, vec![uploading.clone()])).unwrap();
        assert_eq!(c.outcome, Outcome::Pass, "{}", c.detail);
        let c = checked(&mut with(vec![run(1, OTHER)], vec![uploading.clone()])).unwrap();
        assert_eq!(c.outcome, Outcome::Human, "{}", c.detail);
        let over = job("2026-12-20T10:01:00Z", "2026-12-20T10:02:00Z");
        let c = checked(&mut with(vec![run(1, OTHER)], vec![over])).unwrap();
        assert_eq!(c.outcome, Outcome::Unproven, "{}", c.detail);
        assert_eq!(
            checked(&mut with(vec![], vec![uploading])).unwrap().outcome,
            Outcome::Unproven
        );
    }

    #[test]
    fn a_file_uploaded_by_hand_names_no_commit() {
        let files = [release_file("tool.zip")];
        let mut gh = FakeGitHub::default();
        assert_eq!(check(&files, None, "a", "tool", REVIEWED, &mut gh), None);
    }
}
