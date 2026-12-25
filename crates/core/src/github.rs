use crate::assets::Asset;
use crate::{Result, net};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
#[cfg(feature = "net")]
use {crate::bail, std::time::Duration};

const API: &str = "https://api.github.com";

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub uploader: Option<Account>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

impl ReleaseAsset {
    pub fn uploaded_by_actions(&self) -> bool {
        self.uploader
            .as_ref()
            .is_some_and(|u| u.kind == "Bot" && u.login == "github-actions[bot]")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Account {
    pub login: String,
    /// `User`, `Organization` or `Bot`.
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub public_repos: Option<u64>,
    #[serde(default)]
    pub followers: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Org {
    pub login: String,
}

pub fn public_orgs(login: &str) -> Result<Vec<Org>> {
    Ok(api(&format!("/users/{}/orgs?per_page=100", path_segment(login)))?.unwrap_or_default())
}

#[derive(Debug, Clone, Deserialize)]
pub struct OwnedRepo {
    pub name: String,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub created_at: Option<String>,
}

impl Release {
    pub fn assets(&self) -> Vec<Asset> {
        self.assets
            .iter()
            .map(|a| Asset {
                name: a.name.clone(),
                url: a.browser_download_url.clone(),
                size: a.size,
                digest: a.digest.clone(),
            })
            .collect()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Repo {
    /// Stays the same through renames and transfers; a re-created repository gets a new one.
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub stargazers_count: u64,
    #[serde(default)]
    pub license: Option<License>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub pushed_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    pub default_branch: String,
    #[serde(default)]
    pub homepage: Option<String>,
    pub html_url: String,
    pub owner: Owner,
    #[serde(default)]
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Owner {
    pub id: u64,
    /// `User` or `Organization`.
    #[serde(rename = "type", default)]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct License {
    #[serde(default)]
    pub spdx_id: Option<String>,
}

#[cfg(feature = "net")]
fn token() -> Option<(&'static str, String)> {
    ["GITHUB_TOKEN", "GH_TOKEN"]
        .into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()).map(|v| (k, v)))
}

#[cfg(feature = "net")]
fn rate_limit_message(token_var: Option<&str>) -> String {
    match token_var {
        Some(var) => format!("GitHub's rate limit for the token in {var} is used up; try again later"),
        None => "GitHub's rate limit for anonymous requests is used up; set GITHUB_TOKEN or try again later".into(),
    }
}

#[cfg(not(feature = "net"))]
fn api<T: DeserializeOwned>(path: &str) -> Result<Option<T>> {
    net::get_text(&format!("{API}{path}")).map(|_| None)
}

#[cfg(feature = "net")]
fn api<T: DeserializeOwned>(path: &str) -> Result<Option<T>> {
    let mut req = net::client()?
        .get(format!("{API}{path}"))
        .timeout(Duration::from_secs(30))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    let token = token();
    if let Some((_, t)) = &token {
        req = req.bearer_auth(t);
    }
    let resp = req.send()?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let remaining = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok());
        if remaining == Some("0") {
            bail!("{}", rate_limit_message(token.as_ref().map(|(var, _)| *var)));
        }
    }
    if !status.is_success() {
        bail!("GitHub API {path}: HTTP {status}");
    }
    Ok(Some(serde_json::from_slice(&resp.bytes()?)?))
}

#[cfg(not(feature = "net"))]
fn graphql(_query: &str) -> Result<String> {
    net::get_text(&format!("{API}/graphql"))
}

#[cfg(feature = "net")]
fn graphql(query: &str) -> Result<String> {
    let mut req = net::client()?
        .post(format!("{API}/graphql"))
        .timeout(Duration::from_secs(60))
        .header("Content-Type", "application/json")
        .body(serde_json::json!({ "query": query }).to_string());
    if let Some((_, t)) = token() {
        req = req.bearer_auth(t);
    }
    let resp = req.send()?;
    let status = resp.status();
    if !status.is_success() {
        bail!("GitHub API /graphql: HTTP {status}");
    }
    Ok(resp.text()?)
}

#[derive(Deserialize)]
struct Attestations {
    #[serde(default)]
    attestations: Vec<serde_json::Value>,
}

/// GitHub has a build attestation for the file with this SHA-256 (hex) in
/// the repository: GitHub Actions built it there.
pub fn attested(owner: &str, name: &str, sha256: &str) -> Result<bool> {
    Ok(attestation(owner, name, sha256)?.is_some())
}

/// What GitHub's build attestations of one file say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attestation {
    /// The commits the attestations name, lowercase. Empty when they name none.
    pub commits: Vec<String>,
}

/// The build attestations of the file with this SHA-256 (hex), or `None`
/// when the repository has none for it.
pub fn attestation(owner: &str, name: &str, sha256: &str) -> Result<Option<Attestation>> {
    let found: Option<Attestations> = api(&format!("/repos/{owner}/{name}/attestations/sha256:{sha256}"))?;
    Ok(found.map(|a| a.attestations).filter(|a| !a.is_empty()).map(|all| {
        let mut commits: Vec<String> = all.iter().flat_map(attested_commits).collect();
        commits.sort();
        commits.dedup();
        Attestation { commits }
    }))
}

// EXTERNAL: the payload is an in-toto statement in base64, and GitHub's SLSA provenance names the commit the workflow
// ran for in `resolvedDependencies`.
fn attested_commits(attestation: &serde_json::Value) -> Vec<String> {
    let payload = &attestation["bundle"]["dsseEnvelope"]["payload"];
    let statement = payload
        .as_str()
        .and_then(base64_bytes)
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_default();
    statement["predicate"]["buildDefinition"]["resolvedDependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["digest"]["gitCommit"].as_str())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn base64_bytes(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

#[derive(Deserialize)]
struct Entry {
    name: String,
}

/// Names of the files and folders at the top of the default branch.
pub fn root_names(owner: &str, name: &str) -> Result<Vec<String>> {
    names_in(owner, name, "")
}

/// The names of the files and folders in `folder`, or none when it is not there.
pub fn names_in(owner: &str, name: &str, folder: &str) -> Result<Vec<String>> {
    let path: String = folder
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| format!("/{}", path_segment(p)))
        .collect();
    let entries: Option<Vec<Entry>> = api(&format!("/repos/{owner}/{name}/contents{path}"))?;
    Ok(entries.unwrap_or_default().into_iter().map(|e| e.name).collect())
}

#[derive(Deserialize)]
struct Tree {
    #[serde(default)]
    tree: Vec<TreeEntry>,
}

#[derive(Deserialize)]
struct TreeEntry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
}

/// Paths of the files on `branch`, as many as GitHub lists in one answer
/// (it stops at 100,000).
pub fn file_paths(owner: &str, name: &str, branch: &str) -> Result<Vec<String>> {
    let tree: Option<Tree> = api(&format!("/repos/{owner}/{name}/git/trees/{branch}?recursive=1"))?;
    Ok(tree
        .map(|t| t.tree)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.kind == "blob")
        .map(|e| e.path)
        .collect())
}

pub fn repo(owner: &str, name: &str) -> Result<Option<Repo>> {
    api(&format!("/repos/{owner}/{name}"))
}

/// Latest stable (non-draft, non-prerelease) release. Projects often publish
/// a release minutes before its files are uploaded, so one without files
/// gives way to the newest stable release that has some.
pub fn latest_release(owner: &str, name: &str) -> Result<Option<Release>> {
    let latest: Option<Release> = api(&format!("/repos/{owner}/{name}/releases/latest"))?;
    if latest.as_ref().is_none_or(|r| !r.assets.is_empty()) {
        return Ok(latest);
    }
    Ok(recent_releases(owner, name)?.into_iter().next().or(latest))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestRelease {
    pub tag: String,
    /// When it was published or last had a file uploaded, whichever is later.
    pub changed_at: String,
}

/// The latest release of each repository, in order, in one request. `None`
/// for a repository that is gone or has no release. Needs a token.
pub fn latest_releases(repos: &[(&str, &str)]) -> Result<Vec<Option<LatestRelease>>> {
    read_latest_releases(&graphql(&latest_releases_query(repos))?, repos.len())
}

fn latest_releases_query(repos: &[(&str, &str)]) -> String {
    let quoted = |s: &str| serde_json::Value::from(s).to_string();
    let fields: String = repos
        .iter()
        .enumerate()
        .map(|(i, (owner, name))| {
            format!(
                "r{i}: repository(owner: {}, name: {}) {{ latestRelease {{ tagName publishedAt \
                 releaseAssets(first: 100) {{ nodes {{ updatedAt }} }} }} }}\n",
                quoted(owner),
                quoted(name)
            )
        })
        .collect();
    format!("{{ {fields} }}")
}

#[derive(Deserialize)]
struct GraphReply {
    #[serde(default)]
    data: Option<BTreeMap<String, Option<GraphRepo>>>,
    #[serde(default)]
    errors: Vec<GraphError>,
}

#[derive(Deserialize)]
struct GraphError {
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphRepo {
    latest_release: Option<GraphRelease>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphRelease {
    tag_name: String,
    published_at: Option<String>,
    release_assets: GraphFiles,
}

#[derive(Deserialize)]
struct GraphFiles {
    nodes: Vec<GraphFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphFile {
    updated_at: String,
}

fn read_latest_releases(reply: &str, count: usize) -> Result<Vec<Option<LatestRelease>>> {
    let reply: GraphReply = serde_json::from_str(reply)?;
    let Some(mut data) = reply.data else {
        let why: Vec<String> = reply.errors.into_iter().map(|e| e.message).collect();
        return Err(crate::Error::new(format!("GitHub API /graphql: {}", why.join("; "))));
    };
    Ok((0..count)
        .map(|i| {
            let release = data.remove(&format!("r{i}"))??.latest_release?;
            let files = release.release_assets.nodes.into_iter().map(|f| f.updated_at);
            Some(LatestRelease {
                tag: release.tag_name,
                changed_at: files.chain(release.published_at).max().unwrap_or_default(),
            })
        })
        .collect())
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

pub fn head_commit(owner: &str, name: &str, branch: &str) -> Result<Option<String>> {
    let commit: Option<Commit> = api(&format!("/repos/{owner}/{name}/commits/{}", path_segment(branch)))?;
    Ok(commit.map(|c| c.sha))
}

#[derive(Deserialize)]
struct ReadmeFile {
    path: String,
}

/// The path of the README GitHub shows on the repository's page, at
/// `reference`.
pub fn readme_path(owner: &str, name: &str, reference: &str) -> Result<Option<String>> {
    let file: Option<ReadmeFile> = api(&format!("/repos/{owner}/{name}/readme?ref={}", path_segment(reference)))?;
    Ok(file.map(|f| f.path))
}

/// The newest stable releases that have files, newest first.
pub fn recent_releases(owner: &str, name: &str) -> Result<Vec<Release>> {
    let recent: Vec<Release> = api(&format!("/repos/{owner}/{name}/releases?per_page=20"))?.unwrap_or_default();
    Ok(stable_with_files(recent))
}

fn stable_with_files(releases: Vec<Release>) -> Vec<Release> {
    releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease && !r.assets.is_empty())
        .collect()
}

pub fn release_by_tag(owner: &str, name: &str, tag: &str) -> Result<Option<Release>> {
    api(&format!("/repos/{owner}/{name}/releases/tags/{}", path_segment(tag)))
}

pub fn account(login: &str) -> Result<Option<Account>> {
    api(&format!("/users/{}", path_segment(login)))
}

/// The account's oldest 100 public repositories of its own.
pub fn owned_repos(login: &str) -> Result<Vec<OwnedRepo>> {
    Ok(api(&format!(
        "/users/{}/repos?type=owner&sort=created&direction=asc&per_page=100",
        path_segment(login)
    ))?
    .unwrap_or_default())
}

#[derive(Deserialize)]
struct Comparison {
    status: String,
}

/// The commit `tag` points at is on `branch`: the branch has it, or is it.
/// A branch named like the tag, or a tag named like the branch, does not count.
pub fn tag_on_branch(owner: &str, name: &str, branch: &str, tag: &str) -> Result<bool> {
    match tag_commit(owner, name, tag)? {
        Some(commit) => commit_on_branch(owner, name, branch, &commit),
        None => Ok(false),
    }
}

#[derive(Deserialize)]
struct Ref {
    object: Object,
}

#[derive(Deserialize)]
struct Object {
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

/// The commit `tag` points at, also when a branch has the same name.
pub fn tag_commit(owner: &str, name: &str, tag: &str) -> Result<Option<String>> {
    peel(&mut |path| api(&format!("/repos/{owner}/{name}/git/{path}")), tag)
}

fn peel(get: &mut dyn FnMut(&str) -> Result<Option<Ref>>, tag: &str) -> Result<Option<String>> {
    const NESTED: usize = 5;
    let mut path = format!("ref/tags/{}", path_segment(tag));
    for _ in 0..NESTED {
        let Some(Ref { object }) = get(&path)? else {
            return Ok(None);
        };
        match object.kind.as_str() {
            "commit" => return Ok(Some(object.sha)),
            "tag" => path = format!("tags/{}", path_segment(&object.sha)),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// `branch` has `commit`, or is it. A tag named like the branch does not count.
pub fn commit_on_branch(owner: &str, name: &str, branch: &str, commit: &str) -> Result<bool> {
    let found: Option<Comparison> = api(&format!(
        "/repos/{owner}/{name}/compare/{}...{}",
        path_segment(&format!("heads/{branch}")),
        path_segment(commit)
    ))?;
    Ok(found.is_some_and(|c| matches!(c.status.as_str(), "behind" | "identical")))
}

/// When the repository's first release was published. Needs a token.
pub fn first_release(owner: &str, name: &str) -> Result<Option<String>> {
    let quoted = |s: &str| serde_json::Value::from(s).to_string();
    let reply = graphql(&format!(
        "{{ repository(owner: {}, name: {}) {{ releases(first: 1, orderBy: {{ field: CREATED_AT, direction: ASC }}) \
         {{ nodes {{ publishedAt }} }} }} }}",
        quoted(owner),
        quoted(name)
    ))?;
    read_first_release(&reply)
}

fn read_first_release(reply: &str) -> Result<Option<String>> {
    let reply: serde_json::Value = serde_json::from_str(reply)?;
    let releases = &reply["data"]["repository"]["releases"]["nodes"];
    let Some(releases) = releases.as_array() else {
        return Err(crate::Error::new(format!(
            "GitHub did not list the releases: {}",
            reply["errors"][0]["message"].as_str().unwrap_or("no reason given")
        )));
    };
    Ok(releases
        .first()
        .and_then(|r| r["publishedAt"].as_str())
        .map(str::to_string))
}

/// One run of a GitHub Actions workflow.
#[derive(Debug, Clone, Deserialize)]
pub struct Run {
    pub id: u64,
    /// The workflow's file, such as `.github/workflows/release.yml`.
    pub path: String,
    pub event: String,
    #[serde(default)]
    pub head_branch: Option<String>,
    pub head_sha: String,
    #[serde(default)]
    pub conclusion: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

/// The successful runs that a push of `commit` started.
pub fn push_runs(owner: &str, name: &str, commit: &str) -> Result<Vec<Run>> {
    let runs: Option<Runs> = api(&format!(
        "/repos/{owner}/{name}/actions/runs?head_sha={}&event=push&status=success&per_page=100",
        path_segment(commit)
    ))?;
    Ok(runs.map(|r| r.workflow_runs).unwrap_or_default())
}

/// The newest 100 runs, of any commit, that `commit` started, when given, and
/// that started at or before `until` (RFC 3339).
pub fn runs_until(owner: &str, name: &str, commit: Option<&str>, until: &str) -> Result<Vec<Run>> {
    let of = commit
        .map(|c| format!("&head_sha={}", path_segment(c)))
        .unwrap_or_default();
    let runs: Option<Runs> = api(&format!(
        "/repos/{owner}/{name}/actions/runs?created={}&per_page=100{of}",
        path_segment(&format!("<={until}"))
    ))?;
    Ok(runs.map(|r| r.workflow_runs).unwrap_or_default())
}

/// One job of a [`Run`].
#[derive(Debug, Clone, Deserialize)]
pub struct Job {
    #[serde(default)]
    pub conclusion: Option<String>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

pub fn run_jobs(owner: &str, name: &str, run: u64) -> Result<Vec<Job>> {
    let jobs: Option<Jobs> = api(&format!("/repos/{owner}/{name}/actions/runs/{run}/jobs?per_page=100"))?;
    Ok(jobs.map(|j| j.jobs).unwrap_or_default())
}

fn path_segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Bytes of code per language.
pub fn languages(owner: &str, name: &str) -> Result<BTreeMap<String, u64>> {
    Ok(api(&format!("/repos/{owner}/{name}/languages"))?.unwrap_or_default())
}

/// The text of an evidence page, on GitHub or anywhere else, or `None` when
/// the page is gone (HTTP 404 or 410).
#[cfg(not(feature = "net"))]
pub fn page(url: &str) -> Result<Option<String>> {
    net::get_text(url).map(Some)
}

/// The text of an evidence page, on GitHub or anywhere else, or `None` when
/// the page is gone (HTTP 404 or 410).
#[cfg(feature = "net")]
pub fn page(url: &str) -> Result<Option<String>> {
    let resp = net::client()?.get(url).timeout(Duration::from_secs(60)).send()?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::GONE {
        return Ok(None);
    }
    if !status.is_success() {
        bail!("{url}: HTTP {status}");
    }
    net::read_text(resp, url).map(Some)
}

/// `None` if the file does not exist.
#[cfg(not(feature = "net"))]
pub fn raw_file(owner: &str, name: &str, branch: &str, path: &str) -> Result<Option<String>> {
    net::get_text(&format!(
        "https://raw.githubusercontent.com/{owner}/{name}/{branch}/{path}"
    ))
    .map(Some)
}

/// `None` if the file does not exist.
#[cfg(feature = "net")]
pub fn raw_file(owner: &str, name: &str, branch: &str, path: &str) -> Result<Option<String>> {
    let url = format!("https://raw.githubusercontent.com/{owner}/{name}/{branch}/{path}");
    let resp = net::client()?.get(&url).timeout(Duration::from_secs(30)).send()?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    Ok(Some(resp.text()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_without_files_gives_way_to_the_previous_one() {
        let file = r#"[{"name":"a.zip","browser_download_url":"https://example.com/a.zip"}]"#;
        let json = format!(
            r#"[{{"tag_name":"v3","assets":[]}},
                {{"tag_name":"v3-rc","prerelease":true,"assets":{file}}},
                {{"tag_name":"v2","assets":{file}}}]"#
        );
        let releases = serde_json::from_str(&json).unwrap();
        assert_eq!(stable_with_files(releases)[0].tag_name, "v2");
    }

    #[test]
    fn one_query_asks_for_every_repository() {
        let q = latest_releases_query(&[("a", "one"), ("b", "two\"")]);
        assert!(q.contains(r#"r0: repository(owner: "a", name: "one")"#), "{q}");
        assert!(q.contains(r#"r1: repository(owner: "b", name: "two\"")"#), "{q}");
    }

    #[test]
    fn a_missing_repository_does_not_hide_the_others() {
        let reply = r#"{"data": {
            "r0": null,
            "r1": {"latestRelease": null},
            "r2": {"latestRelease": {"tagName": "v2", "publishedAt": "2026-12-21T10:00:00Z", "releaseAssets": {"nodes": [
                {"updatedAt": "2026-12-21T10:20:00Z"}, {"updatedAt": "2026-12-21T09:00:00Z"}]}}},
            "r3": {"latestRelease": {"tagName": "v3", "publishedAt": "2026-12-21T10:00:00Z", "releaseAssets": {"nodes": []}}}
        }, "errors": [{"message": "Could not resolve to a Repository"}]}"#;
        let release = |tag: &str, at: &str| {
            Some(LatestRelease {
                tag: tag.into(),
                changed_at: at.into(),
            })
        };
        assert_eq!(
            read_latest_releases(reply, 4).unwrap(),
            [
                None,
                None,
                release("v2", "2026-12-21T10:20:00Z"),
                release("v3", "2026-12-21T10:00:00Z")
            ]
        );
    }

    #[test]
    fn a_tag_is_followed_to_its_commit_and_never_to_a_branch() {
        let answer = |sha: &str, kind: &str| {
            let object = Object {
                sha: sha.into(),
                kind: kind.into(),
            };
            Ok(Some(Ref { object }))
        };
        let mut asked = Vec::new();
        let found = peel(
            &mut |path| {
                asked.push(path.to_string());
                if path == "ref/tags/v1%2Fx" {
                    answer("a1", "tag")
                } else {
                    answer("c1", "commit")
                }
            },
            "v1/x",
        );
        assert_eq!(found.unwrap().as_deref(), Some("c1"));
        assert_eq!(asked, ["ref/tags/v1%2Fx", "tags/a1"]);
        assert_eq!(peel(&mut |_| Ok(None), "v1").unwrap(), None);
        assert_eq!(peel(&mut |_| answer("t", "tree"), "v1").unwrap(), None);
        assert_eq!(peel(&mut |_| answer("t", "tag"), "v1").unwrap(), None);
    }

    #[test]
    fn an_attestation_names_the_commit_it_was_made_for() {
        let bundle = |payload: &str| serde_json::json!({ "bundle": { "dsseEnvelope": { "payload": payload } } });
        // EXTERNAL: base64 of {"predicate":{"buildDefinition":{"resolvedDependencies":[{"digest":{"gitCommit":"ABC123"}}]}}}
        let made = "eyJwcmVkaWNhdGUiOnsiYnVpbGREZWZpbml0aW9uIjp7InJlc29sdmVkRGVwZW5kZW5jaWVzIjpbeyJkaWdlc3QiOnsiZ2l0Q29tbWl0IjoiQUJDMTIzIn19XX19fQ==";
        assert_eq!(attested_commits(&bundle(made)), ["abc123"]);
        assert!(attested_commits(&bundle("e30=")).is_empty());
        assert!(attested_commits(&bundle("not base64!")).is_empty());
        assert!(attested_commits(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn the_first_release_is_read_and_a_missing_answer_is_an_error() {
        let reply = |nodes: &str| format!(r#"{{"data":{{"repository":{{"releases":{{"nodes":{nodes}}}}}}}}}"#);
        assert_eq!(
            read_first_release(&reply(r#"[{"publishedAt":"2026-12-01T00:00:00Z"}]"#)).unwrap(),
            Some("2026-12-01T00:00:00Z".into())
        );
        assert_eq!(read_first_release(&reply("[]")).unwrap(), None);
        assert!(read_first_release(r#"{"data":{"repository":null}}"#).is_err());
    }

    #[test]
    fn a_reply_without_data_is_an_error_with_githubs_reason() {
        let reply = r#"{"errors": [{"message": "API rate limit exceeded"}]}"#;
        let e = read_latest_releases(reply, 1).unwrap_err().to_string();
        assert!(e.contains("API rate limit exceeded"), "{e}");
    }

    #[test]
    #[cfg(feature = "net")]
    fn the_rate_limit_message_names_the_limit_that_ran_out() {
        let with_token = rate_limit_message(Some("GITHUB_TOKEN"));
        assert!(with_token.contains("token in GITHUB_TOKEN"), "{with_token}");
        assert!(!with_token.contains("anonymous"), "{with_token}");
        let anonymous = rate_limit_message(None);
        assert!(anonymous.contains("anonymous requests"), "{anonymous}");
    }
}
