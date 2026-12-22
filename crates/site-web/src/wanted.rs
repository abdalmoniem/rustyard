use rustyard_core::failed_search::countable;
use rustyard_core::registry::normalize;
use serde_json::Value;

const LONGEST_NAME: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub id: u32,
    key: String,
}

pub fn open_requests(json: &str) -> Vec<Open> {
    let list: Value = serde_json::from_str(json).unwrap_or_default();
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Open {
                id: r["id"].as_u64()?.try_into().ok()?,
                key: normalize(r["name"].as_str()?),
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    Request,
    Vote(u32),
}

impl Offer {
    pub fn button(self) -> &'static str {
        match self {
            Self::Request => "Request this app",
            Self::Vote(_) => "Vote for this app",
        }
    }
}

/// What to offer when `query` found nothing. Nothing with a filter on, which
/// may be all that hides the app.
pub fn offer(query: &str, filtered: bool, open: &[Open]) -> Option<Offer> {
    let key = normalize(query);
    let chars = query.trim().chars().count();
    if filtered || key.is_empty() || !(2..=LONGEST_NAME).contains(&chars) {
        return None;
    }
    let same = open.iter().find(|r| r.key == key);
    Some(same.map_or(Offer::Request, |r| Offer::Vote(r.id)))
}

/// The term to count and its kind: `none` when `results` is 0, `weak` when
/// what was found is something else than what was searched for. `known` is
/// whether an app here has that name or replaces a program with it.
pub fn missed(query: &str, filtered: bool, results: usize, known: bool) -> Option<(String, &'static str)> {
    if filtered || (known && results > 0) {
        return None;
    }
    let kind = if results == 0 { "none" } else { "weak" };
    Some((countable(query)?, kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Vec<Open> {
        open_requests(r#"[{"id":7,"name":"Final Cut Pro"},{"id":"8"},{"id":9,"name":"\u003cb>"}]"#)
    }

    #[test]
    fn a_program_on_the_list_is_voted_for_and_another_is_asked_for() {
        assert_eq!(open().len(), 2);
        assert_eq!(offer("finalcut pro", false, &open()), Some(Offer::Vote(7)));
        assert_eq!(offer("Blender", false, &open()), Some(Offer::Request));
        assert_eq!(offer("Blender", false, &open_requests("junk")), Some(Offer::Request));
    }

    #[test]
    fn nothing_is_offered_without_a_name_or_with_a_filter_on() {
        for query in ["", "  ", "x", "++", &"a".repeat(61)] {
            assert_eq!(offer(query, false, &open()), None, "{query}");
        }
        assert_eq!(offer("Blender", true, &open()), None);
        assert_eq!(offer("Final Cut Pro", true, &open()), None);
    }

    #[test]
    fn only_a_search_that_missed_is_counted() {
        let blender = |kind| Some(("blender".to_string(), kind));
        assert_eq!(missed("Blender", false, 0, false), blender("none"));
        assert_eq!(missed("Blender", false, 3, false), blender("weak"));
        assert_eq!(missed("Blender", false, 3, true), None);
        assert_eq!(missed("Blender", true, 0, false), None);
        assert_eq!(missed("me@example.com", false, 0, false), None);
        assert_eq!(missed("", false, 270, false), None);
    }
}
