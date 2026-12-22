use crate::cards::letter_tile;
use crate::layout::{icon, layout, shelf_head, trail};
use crate::text::esc;
use rustyard_core::registry::{Incumbent, Index};
use serde::Deserialize;
use std::fmt::Write;

pub(super) const PATH: &str = "requests/";
const MOST_REQUESTED: usize = 3;
const NOTE: &str = "Votes show what people want. They do not promise that an app will be built.";
const EMPTY: &str = "No requests yet.";
const UNREADABLE: &str = "Requests could not be loaded. Try again later.";

const FORM: &str = r#"<form id="ask" class="ask" hidden><label for="ask-name">Which program do you use?</label><input id="ask-name" name="name" required minlength="2" maxlength="60" autocomplete="off"><button class="button">Request an app</button><p class="said" role="status"></p></form>
"#;

#[derive(Debug, Default)]
pub(super) struct Requests(pub(super) Option<Vec<Request>>);

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Request {
    pub(super) id: u32,
    pub(super) name: String,
    pub(super) votes: u32,
    pub(super) building: bool,
}

#[derive(Deserialize)]
struct Answer {
    requests: Vec<Request>,
}

impl Requests {
    pub(super) fn read() -> Self {
        let Some(path) = std::env::var_os("RUSTYARD_REQUESTS") else {
            return Self(None);
        };
        let answer = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|json| Self::parse(&json));
        answer.unwrap_or_else(|e| {
            eprintln!("warning: app requests could not be read: {e}");
            Self(None)
        })
    }

    fn parse(json: &[u8]) -> Result<Self, String> {
        let answer: Answer = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        Ok(Self(Some(answer.requests)))
    }

    pub(super) fn sorted<'a>(&'a self, index: &'a Index) -> (Vec<&'a Request>, Vec<(&'a Request, &'a Incumbent)>) {
        let mut all: Vec<&Request> = self.0.iter().flatten().collect();
        all.sort_by(|a, b| {
            b.votes
                .cmp(&a.votes)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let (mut open, mut ready) = (Vec::new(), Vec::new());
        for r in all {
            match index
                .incumbent(&r.name)
                .filter(|i| !index.alternatives_for(i).is_empty())
            {
                Some(program) => ready.push((r, program)),
                None => open.push(r),
            }
        }
        (open, ready)
    }
}

fn row(r: &Request, status: &str, end: &str) -> String {
    format!(
        r#"<li id="request-{}">{}<span class="name"><strong>{}</strong>{status}</span>{end}</li>
"#,
        r.id,
        letter_tile(&r.name),
        esc(&r.name)
    )
}

fn open_row(r: &Request) -> String {
    let status = if r.building {
        r#"<span class="flag">Building</span>"#
    } else {
        r#"<span class="flag large">Requested</span>"#
    };
    let unit = if r.votes == 1 { "vote" } else { "votes" };
    let end = format!(
        r#"<span class="votes">{votes} {unit}</span><button type="button" class="vote" data-request="{}" data-name="{}" data-votes="{votes}" hidden></button>"#,
        r.id,
        esc(&r.name),
        votes = r.votes
    );
    row(r, status, &end)
}

fn ready_row(r: &Request, program: &Incumbent) -> String {
    let link = format!(
        r#"<a class="more" href="/alternatives/{}/">See alternatives<span class="sr"> to {}</span>{}</a>"#,
        esc(&program.id),
        esc(&r.name),
        icon("arrow")
    );
    row(r, r#"<span class="flag ok">Ready</span>"#, &link)
}

pub(super) fn most_requested(index: &Index, requests: &Requests) -> String {
    let (open, _) = requests.sorted(index);
    if open.len() < MOST_REQUESTED {
        return String::new();
    }
    let rows: String = open.into_iter().take(MOST_REQUESTED).map(open_row).collect();
    format!(
        "<section class=\"shelf wrap\">\n{}<ol class=\"requests\">\n{rows}</ol>\n</section>\n",
        shelf_head(
            "Most requested",
            "Vote for the apps that need a Rust version. No account needed.",
            Some(("All app requests", "/requests/"))
        )
    )
}

pub(super) fn requests_page(index: &Index, requests: &Requests) -> String {
    let (open, ready) = requests.sorted(index);
    let mut body = format!(
        "{}<header class=\"page-head\"><h1>Which app needs a Rust version?</h1>\n<p class=\"intro\">Ask for an app, or vote for one. No account needed.</p></header>\n{FORM}",
        trail(&[("Apps", Some("/#apps")), ("App Requests", None)]),
    );
    let none = match &requests.0 {
        None => Some(UNREADABLE),
        Some(all) if all.is_empty() => Some(EMPTY),
        Some(_) => None,
    };
    if let Some(none) = none {
        let _ = writeln!(body, "<p class=\"empty\">{none}</p>");
    }
    if !open.is_empty() {
        let rows: String = open.into_iter().map(open_row).collect();
        let _ = writeln!(body, "<ol class=\"requests\">\n{rows}</ol>");
    }
    let _ = writeln!(body, "<p class=\"hint\">{NOTE}</p>");
    if !ready.is_empty() {
        let rows: String = ready.into_iter().map(|(r, program)| ready_row(r, program)).collect();
        let _ = writeln!(
            body,
            "<section class=\"shelf\">\n{}<ol class=\"requests\">\n{rows}</ol>\n</section>",
            shelf_head("Ready", "Rustyard lists a Rust alternative to these now.", None)
        );
    }
    layout(
        "App Requests · Rustyard",
        "Ask for a Rust version of a program you use, or vote for one. No account needed.",
        PATH,
        &body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::registry::bundled;

    fn index() -> Index {
        Index::parse(bundled().as_bytes()).unwrap()
    }

    fn requests(list: &[(&str, u32, bool)]) -> Requests {
        let list = list.iter().zip(1..);
        Requests(Some(
            list.map(|((name, votes, building), id)| Request {
                id,
                name: name.to_string(),
                votes: *votes,
                building: *building,
            })
            .collect(),
        ))
    }

    fn page(list: &[(&str, u32, bool)]) -> String {
        requests_page(&index(), &requests(list))
    }

    #[test]
    fn reads_what_the_worker_answers() {
        let json = br#"{"requests":[{"id":7,"name":"Blender","votes":14,"building":true}]}"#;
        let Requests(Some(list)) = Requests::parse(json).unwrap() else {
            panic!("not read");
        };
        assert_eq!((list[0].id, list[0].votes, list[0].building), (7, 14, true));
        assert!(Requests::parse(b"<!doctype html>").is_err());
        assert!(Requests::parse(b"{}").is_err());
    }

    #[test]
    fn most_votes_come_first_then_the_name() {
        let html = page(&[
            ("Notion", 3, false),
            ("blender", 3, false),
            ("Audacity", 9, true),
            ("Zoom Rooms", 1, false),
        ]);
        let at = |name: &str| html.find(&format!("<strong>{name}</strong>")).unwrap();
        assert!(at("Audacity") < at("blender") && at("blender") < at("Notion") && at("Notion") < at("Zoom Rooms"));
        assert!(html.contains(r#"<strong>Audacity</strong><span class="flag">Building</span>"#));
        assert!(html.contains(r#"<strong>Notion</strong><span class="flag large">Requested</span>"#));
        assert!(html.contains("9 votes") && html.contains("1 vote<"));
        assert!(!html.contains(EMPTY) && !html.contains(UNREADABLE));
        assert!(html.contains(r#"data-request="1" data-name="Notion" data-votes="3" hidden></button>"#));
    }

    #[test]
    fn a_program_with_an_alternative_is_ready_even_a_partial_one() {
        let index = index();
        let partial = index
            .incumbents
            .iter()
            .find(|i| {
                let found = index.alternatives_for(i);
                !found.is_empty()
                    && found
                        .iter()
                        .all(|(_, relation, _)| *relation == rustyard_core::manifest::Relation::Partial)
            })
            .expect("a program with only partial alternatives");
        let html = page(&[("vscode", 2, true), (&partial.name, 1, false), ("Blender", 0, false)]);
        let (open, ready) = html.split_once("<h2>Ready</h2>").unwrap();
        assert!(!ready.contains("<button type=\"button\" class=\"vote\""));
        assert!(open.contains("<strong>Blender</strong>") && !open.contains("<strong>vscode</strong>"));
        assert!(ready.contains(r#"href="/alternatives/vscode/">See alternatives"#));
        assert!(ready.contains(&format!(r#"href="/alternatives/{}/">See alternatives"#, partial.id)));
    }

    #[test]
    fn the_front_page_shows_the_three_most_wanted_once_there_are_three() {
        let shelf = |list: &[(&str, u32, bool)]| most_requested(&index(), &requests(list));
        let two = [("Blender", 3, false), ("Notion", 2, false), ("vscode", 9, false)];
        assert_eq!(shelf(&two), "", "one that is ready does not count");
        assert_eq!(most_requested(&index(), &Requests(None)), "");
        let html = shelf(&[
            ("A", 1, false),
            ("Blender", 3, false),
            ("Notion", 2, false),
            ("Zoom Rooms", 4, false),
        ]);
        assert_eq!(html.matches("<li ").count(), 3);
        assert!(html.contains("Zoom Rooms") && !html.contains("<strong>A</strong>"));
    }

    #[test]
    fn no_requests_and_unreadable_requests_are_told_apart() {
        let empty = page(&[]);
        assert!(empty.contains(EMPTY) && !empty.contains(UNREADABLE));
        let unreadable = requests_page(&index(), &Requests(None));
        assert!(unreadable.contains(UNREADABLE) && !unreadable.contains(EMPTY));
    }

    #[test]
    fn names_cannot_add_to_the_page() {
        let html = page(&[(r#"<script>alert("1")</script>"#, 1, false), ("🎨 微信", 1, false)]);
        assert!(!html.contains("<script>alert"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("<strong>🎨 微信</strong>"));
    }
}
