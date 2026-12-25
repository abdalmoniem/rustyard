use super::fits_main::{output, repository};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

const ASKED_FOR_CHANGES: &str = "waiting on author";
const STOPPING_LABELS: [&str; 3] = ["hold", "blocked", ASKED_FOR_CHANGES];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    state: String,
    is_draft: bool,
    head_ref_oid: String,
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
    label: String,
    by: Option<String>,
}

pub(super) fn objections(pr: &str, head: &str) -> Result<(), Vec<String>> {
    let repo = repository();
    let fields = "state,isDraft,headRefOid,labels,reviews";
    let pull: Vec<PullRequest> = ask(&["pr", "view", pr, "-R", &repo, "--json", fields])?;
    let events = format!("repos/{repo}/issues/{pr}/events?per_page=100");
    let labeled = r#".[] | select(.event == "labeled") | {label: .label.name, by: .actor.type}"#;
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
    if pull.is_draft {
        found.push("it is a draft".to_string());
    }
    let stopping = pull
        .labels
        .iter()
        .filter(|l| STOPPING_LABELS.contains(&l.name.as_str()));
    found.extend(stopping.map(|l| format!("it has the label {}", l.name)));
    let by_a_person = |l: &Labeled| l.by.as_deref() != Some("Bot");
    if labeled.iter().any(|l| l.label == ASKED_FOR_CHANGES && by_a_person(l)) {
        found.push("a maintainer asked its author for something".to_string());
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
            "state": "OPEN", "isDraft": false, "headRefOid": "abc",
            "labels": [{"name": "new app"}, {"name": "waiting on maintainer"}], "reviews": []
        });
        change(&mut answer);
        serde_json::from_value(answer).unwrap()
    }

    fn by(label: &str, kind: Option<&str>) -> Labeled {
        Labeled {
            label: label.into(),
            by: kind.map(str::to_string),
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
