use super::fits_main::{MAIN, output, repository};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const ASKED_FOR_CHANGES: &str = "waiting on author";
const MERGE: &str = "merge";
const STOPPING_LABELS: [&str; 3] = ["hold", "blocked", ASKED_FOR_CHANGES];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    state: String,
    is_draft: bool,
    head_ref_oid: String,
    base_ref_name: String,
    labels: Vec<Label>,
    reviews: Vec<Review>,
}

#[derive(Debug, Clone, Deserialize)]
struct Label {
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Review {
    author: Option<Author>,
    state: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Author {
    login: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Labeled {
    event: LabelEvent,
    label: String,
    by: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum LabelEvent {
    Labeled,
    Unlabeled,
}

impl Labeled {
    fn by_a_person(&self) -> bool {
        self.by.as_deref() != Some("Bot")
    }
}

pub(super) fn objections(pr: &str, head: &str) -> Result<(), Vec<String>> {
    let repo = repository();
    let fields = "state,isDraft,headRefOid,baseRefName,labels,reviews";
    let pull: Vec<PullRequest> = ask(&["pr", "view", pr, "-R", &repo, "--json", fields])?;
    let events = format!("repos/{repo}/issues/{pr}/events?per_page=100");
    let labeled =
        r#".[] | select(.event == "labeled" or .event == "unlabeled") | {event, label: .label.name, by: .actor.type}"#;
    let labeled: Vec<Labeled> = ask(&["api", &events, "--paginate", "--jq", labeled])?;
    let [pull] = pull.as_slice() else {
        return Err(vec!["GitHub did not describe the pull request".into()]);
    };
    let found = against(pull, &labeled, head);
    if found.is_empty() { Ok(()) } else { Err(found) }
}

fn ask<T: DeserializeOwned>(args: &[&str]) -> Result<Vec<T>, Vec<String>> {
    let answer = output("gh", args).map_err(|e| vec![e])?;
    serde_json::Deserializer::from_slice(&answer)
        .into_iter()
        .collect::<Result<_, _>>()
        .map_err(|e| vec![format!("gh {}: {e}", args.join(" "))])
}

fn against(pull: &PullRequest, labeled: &[Labeled], head: &str) -> Vec<String> {
    let mut found = Vec::new();
    if pull.state != "OPEN" {
        found.push("it is not open".to_string());
    }
    if pull.head_ref_oid != head {
        found.push("it has a newer commit".to_string());
    }
    if pull.base_ref_name != MAIN {
        found.push(format!("its base branch is not {MAIN}"));
    }
    if pull.is_draft {
        found.push("it is a draft".to_string());
    }
    let stopping = pull
        .labels
        .iter()
        .filter(|l| STOPPING_LABELS.contains(&l.name.as_str()));
    found.extend(stopping.map(|l| format!("it has the label {}", l.name)));
    let asked = |l: &Labeled| l.event == LabelEvent::Labeled && l.label == ASKED_FOR_CHANGES && l.by_a_person();
    if labeled.iter().any(asked) {
        found.push("a maintainer asked its author for something".to_string());
    }
    let last_merge_label = labeled.iter().rfind(|l| l.label == MERGE);
    if last_merge_label.is_some_and(|l| l.event == LabelEvent::Unlabeled && l.by_a_person()) {
        found.push(format!("a maintainer took the {MERGE} label off"));
    }
    if changes_requested(&pull.reviews) {
        found.push("a review asks for changes".to_string());
    }
    found
}

fn changes_requested(reviews: &[Review]) -> bool {
    let mut latest = BTreeMap::new();
    for r in reviews.iter().filter(|r| r.state != "COMMENTED") {
        latest.insert(r.author.as_ref().map(|a| a.login.as_str()), r.state.as_str());
    }
    latest.values().any(|state| *state == "CHANGES_REQUESTED")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(change: impl Fn(&mut serde_json::Value)) -> PullRequest {
        let mut answer = serde_json::json!({
            "state": "OPEN", "isDraft": false, "headRefOid": "abc", "baseRefName": "main",
            "labels": [{"name": "new app"}, {"name": "waiting on maintainer"}], "reviews": []
        });
        change(&mut answer);
        serde_json::from_value(answer).unwrap()
    }

    fn by(label: &str, kind: Option<&str>) -> Labeled {
        Labeled {
            event: LabelEvent::Labeled,
            label: label.into(),
            by: kind.map(str::to_string),
        }
    }

    fn off(label: &str, kind: Option<&str>) -> Labeled {
        Labeled {
            event: LabelEvent::Unlabeled,
            ..by(label, kind)
        }
    }

    fn reviews(states: &[(&str, &str)]) -> bool {
        let reviews: Vec<_> = states
            .iter()
            .map(|(login, state)| serde_json::json!({"author": {"login": login}, "state": state}))
            .collect();
        against(&pull(|p| p["reviews"] = reviews.clone().into()), &[], "abc").is_empty()
    }

    #[test]
    fn a_pull_request_nobody_stopped_has_no_objection() {
        let labeled = [by("waiting on author", Some("Bot")), by("new app", Some("User"))];
        assert_eq!(against(&pull(|_| {}), &labeled, "abc"), Vec::<String>::new());
    }

    #[test]
    fn a_pull_request_into_another_branch_is_left_to_a_maintainer() {
        let elsewhere = pull(|p| p["baseRefName"] = "site/vote".into());
        assert_eq!(against(&elsewhere, &[], "abc"), ["its base branch is not main"]);
    }

    #[test]
    fn a_merge_label_a_person_took_off_stops_the_merge_until_it_is_added_again() {
        let on = by("merge", Some("User"));
        for who in [Some("User"), None] {
            let taken_off = [on.clone(), off("merge", who), by("new app", Some("Bot"))];
            assert_eq!(
                against(&pull(|_| {}), &taken_off, "abc"),
                ["a maintainer took the merge label off"],
                "{who:?}"
            );
        }
        for allowed in [
            vec![on.clone(), off("merge", Some("Bot"))],
            vec![on.clone(), off("merge", Some("User")), on.clone()],
            vec![off("new app", Some("User")), off("waiting on author", Some("User"))],
        ] {
            assert_eq!(against(&pull(|_| {}), &allowed, "abc"), Vec::<String>::new());
        }
    }

    #[test]
    fn github_s_label_events_are_read() {
        let read = |text| serde_json::from_str::<Labeled>(text).unwrap();
        let taken_off = read(r#"{"event":"unlabeled","label":"merge","by":"User"}"#);
        assert!(taken_off.event == LabelEvent::Unlabeled && taken_off.by_a_person());
        assert!(!read(r#"{"event":"labeled","label":"merge","by":"Bot"}"#).by_a_person());
    }

    #[test]
    fn a_draft_a_newer_commit_and_each_stopping_label_are_objections() {
        assert_eq!(against(&pull(|_| {}), &[], "def"), ["it has a newer commit"]);
        assert_eq!(
            against(&pull(|p| p["isDraft"] = true.into()), &[], "abc"),
            ["it is a draft"]
        );
        assert_eq!(
            against(&pull(|p| p["state"] = "CLOSED".into()), &[], "abc"),
            ["it is not open"]
        );
        for label in ["hold", "blocked", "waiting on author"] {
            let labelled = pull(|p| p["labels"] = serde_json::json!([{ "name": label }]));
            assert_eq!(against(&labelled, &[], "abc"), [format!("it has the label {label}")]);
        }
    }

    #[test]
    fn what_a_maintainer_asked_for_still_counts_after_the_author_pushed() {
        for who in [Some("User"), None] {
            let labeled = [by("waiting on author", who), by("waiting on maintainer", Some("Bot"))];
            assert_eq!(against(&pull(|_| {}), &labeled, "abc").len(), 1, "{who:?}");
        }
    }

    #[test]
    fn the_last_opinion_of_each_reviewer_counts() {
        assert!(reviews(&[("ann", "COMMENTED"), ("bob", "APPROVED")]));
        assert!(!reviews(&[("ann", "CHANGES_REQUESTED"), ("bob", "APPROVED")]));
        assert!(!reviews(&[("ann", "CHANGES_REQUESTED"), ("ann", "COMMENTED")]));
        assert!(reviews(&[("ann", "CHANGES_REQUESTED"), ("ann", "APPROVED")]));
        assert!(reviews(&[("ann", "DISMISSED")]));
    }
}
