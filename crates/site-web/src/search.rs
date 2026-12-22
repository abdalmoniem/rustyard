use rustyard_core::api::{self, Coverage};
use rustyard_core::features::Feature;
use rustyard_core::platform::Os;
use rustyard_core::registry::{Index, normalize};
use rustyard_core::search::{self, Found, Hit, Query};
use rustyard_core::wording;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Search {
    index: Index,
}

#[wasm_bindgen]
impl Search {
    #[wasm_bindgen(constructor)]
    pub fn new(data: &str) -> Result<Search, JsError> {
        Ok(Search::from_index(serde_json::from_str(data)?))
    }

    /// Apps for `query`, best first, as JSON:
    /// `[{"id", "category", "score", "replaces": {"name", "relation"} | null}]`.
    /// `os` is `windows`, `macos` or `linux`; anything else ranks for no system.
    pub fn run(&self, query: &str, os: &str) -> String {
        let hits: Vec<Value> = self.hits(query, parse_os(os)).iter().map(hit_json).collect();
        Value::Array(hits).to_string()
    }

    /// Apps for `query` known to have every feature in `need` (ids, comma
    /// separated), as JSON:
    /// `{"hits": [{"id", "category", "score", "replaces", "coverage"}],
    /// "unknown_left_out"}`. `category` and `works_on` narrow the apps, and
    /// `unknown_left_out` counts only those.
    #[wasm_bindgen(js_name = find)]
    pub fn find_json(
        &self,
        query: &str,
        os: &str,
        category: &str,
        works_on: &str,
        need: &str,
        include_unknown: bool,
    ) -> String {
        let q = query_for(query, parse_os(os), category, parse_os(works_on), need, include_unknown);
        let found = self.find(&q);
        let needed = self.needed(&q);
        let hits: Vec<Value> = found
            .hits
            .iter()
            .map(|h| {
                let mut hit = hit_json(h);
                hit["coverage"] = json!(api::coverage(h.app, &needed, q.os));
                hit
            })
            .collect();
        json!({ "hits": hits, "unknown_left_out": found.unknown_left_out }).to_string()
    }
}

fn hit_json(h: &Hit) -> Value {
    json!({
        "id": h.app.id(),
        "category": h.app.manifest.category,
        "score": h.score,
        "replaces": h.replaces.as_ref().map(|(name, relation)| json!({ "name": name, "relation": relation })),
    })
}

/// `need` holds feature ids, comma separated. Claims are read for `works_on`
/// when it is given, else for `os`.
pub fn query_for(
    text: &str,
    os: Option<Os>,
    category: &str,
    works_on: Option<Os>,
    need: &str,
    include_unknown: bool,
) -> Query {
    Query {
        text: text.to_owned(),
        os: works_on.or(os),
        filter: search::Filter {
            os: works_on,
            ..search::Filter::default()
        },
        category: Some(category.to_owned()).filter(|c| !c.is_empty()),
        need: need_ids(need),
        include_unknown,
        ..Query::default()
    }
}

pub fn need_ids(list: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in list.split(',').map(str::trim).filter(|id| !id.is_empty()) {
        if !ids.iter().any(|i| i == id) && ids.len() < rustyard_core::search::MOST_FEATURES {
            ids.push(id.to_owned());
        }
    }
    ids
}

impl Search {
    pub fn from_index(index: Index) -> Search {
        Search { index }
    }

    pub fn hits(&self, query: &str, os: Option<Os>) -> Vec<Hit<'_>> {
        search::search(&self.index, query, os)
    }

    /// Whether an app here is called `query`, or replaces a program that is.
    pub fn knows(&self, query: &str) -> bool {
        let key = normalize(query);
        let is_it = |name: &String| normalize(name) == key;
        let replaced = self.index.incumbent(query);
        replaced.is_some_and(|program| !self.index.alternatives_for(program).is_empty())
            || self.index.apps.iter().any(|app| {
                let m = &app.manifest;
                is_it(&m.id) || is_it(&m.name) || m.binaries.iter().any(is_it)
            })
    }

    pub fn find(&self, q: &Query) -> Found<'_> {
        search::find(&self.index, q)
    }

    pub fn needed(&self, q: &Query) -> Vec<&Feature> {
        q.need.iter().filter_map(|id| self.index.feature(id)).collect()
    }

    pub fn cover_note(&self, coverage: &Coverage) -> String {
        wording::coverage_note(&self.index, coverage, false)
    }

    /// The line and its button's label. `kept` counts the hits no claim speaks of.
    pub fn unknown_line(&self, q: &Query, found: &Found, kept: usize) -> Option<(String, &'static str)> {
        let listed = found.hits.len();
        match q.include_unknown {
            true => wording::unknown_line(&self.index, &q.need, kept, listed, true)
                .map(|line| (line, wording::hide_unknown(kept))),
            false => {
                let left_out = found.unknown_left_out;
                wording::unknown_line(&self.index, &q.need, left_out, listed, false)
                    .map(|line| (line, wording::show_unknown(left_out)))
            }
        }
    }

    pub fn nothing_known(&self, q: &Query) -> Option<String> {
        if q.need.is_empty() {
            return None;
        }
        let narrowed = !q.text.trim().is_empty() || q.category.is_some() || q.filter.os.is_some();
        Some(wording::nothing_known(&self.index, &q.need, narrowed))
    }

    /// Feature ids with how many apps have each. An empty `category` means every
    /// category.
    pub fn offered(&self, text: &str, category: &str, os: Option<Os>) -> Vec<(String, usize)> {
        let category = Some(category).filter(|c| !c.is_empty());
        api::offered_for_search(&self.index, text, category, os)
            .into_iter()
            .map(|f| (f.id, f.apps))
            .collect()
    }

    /// Always true for a listed feature when `category` is empty.
    pub fn applies(&self, id: &str, category: &str) -> bool {
        self.index
            .feature(id)
            .is_some_and(|f| category.is_empty() || f.applies_to_category(Some(category)))
    }
}

pub fn parse_os(os: &str) -> Option<Os> {
    serde_json::from_value(Value::String(os.to_owned())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::{features, registry};

    fn bundled() -> Search {
        Search::from_index(Index::parse(registry::bundled().as_bytes()).unwrap())
    }

    #[test]
    fn knows_apps_and_the_programs_they_replace_by_any_name() {
        let site = bundled();
        for name in ["VS Code", "vscode", "visual studio code", "ripgrep", "rg"] {
            assert!(site.knows(name), "{name}");
        }
        for name in ["", "Blender", "video editor", "ripgre"] {
            assert!(!site.knows(name), "{name}");
        }
    }

    #[test]
    fn answers_like_the_cli_search() {
        let index = Index::parse(registry::bundled().as_bytes()).unwrap();
        let hits: Vec<Value> = serde_json::from_str(&bundled().run("grep", "linux")).unwrap();
        let want = search::search(&index, "grep", Some(Os::Linux));
        assert_eq!(hits.len(), want.len());
        assert_eq!(hits[0]["id"], "ripgrep");
        assert_eq!(hits[0]["score"], want[0].score);
        assert_eq!(hits[0]["replaces"], json!({ "name": "grep", "relation": "direct" }));
        assert_eq!(hits[0]["category"], json!(want[0].app.manifest.category));
    }

    const FEATURES: &str = include_str!("../../../registry/features.toml");

    fn with_claims() -> Index {
        let mut index = Index::parse(registry::bundled().as_bytes()).unwrap();
        index.features = features::parse_features(FEATURES, &index.incumbents).unwrap();
        for (id, text) in [
            ("zed", include_str!("../../../registry/claims/zed.toml")),
            ("helix", include_str!("../../../registry/claims/helix.toml")),
            ("alacritty", include_str!("../../../registry/claims/alacritty.toml")),
        ] {
            let app = index.apps.iter_mut().find(|a| a.id() == id).unwrap();
            app.meta.features = features::parse_claims(text, &app.manifest, &index.features).unwrap();
        }
        index
    }

    fn cut_down(index: &Index) -> String {
        let mut data = serde_json::to_value(index).unwrap();
        for app in data["apps"].as_array_mut().unwrap() {
            let claims = app["meta"].get_mut("features").and_then(Value::as_array_mut);
            for claim in claims.into_iter().flatten() {
                let claim = claim.as_object_mut().unwrap();
                claim.retain(|k, _| ["feature", "state", "source", "os"].contains(&k.as_str()));
                claim.insert("evidence".into(), json!(""));
            }
        }
        data.to_string()
    }

    #[test]
    fn feature_words_rank_like_the_cli_search() {
        let index = with_claims();
        let site = Search::new(&cut_down(&index)).unwrap();
        assert_eq!(site.index.features.len(), index.features.len());
        assert_eq!(
            site.index.app("zed").unwrap().meta.features.len(),
            index.app("zed").unwrap().meta.features.len()
        );
        for q in [
            "editor with vi mode",
            "vi mode",
            "terminal with gpu rendering",
            "editor without telemetry",
        ] {
            let hits: Vec<Value> = serde_json::from_str(&site.run(q, "linux")).unwrap();
            let want = search::search(&index, q, Some(Os::Linux));
            let ids = |hits: &[Value]| -> Vec<(String, i64)> {
                hits.iter()
                    .map(|h| (h["id"].as_str().unwrap().to_owned(), h["score"].as_i64().unwrap()))
                    .collect()
            };
            let want: Vec<(String, i64)> = want.iter().map(|h| (h.app.id().to_owned(), h.score)).collect();
            assert_eq!(ids(&hits), want, "{q}");
        }
        let zed = |search: &Search| {
            let hits: Vec<Value> = serde_json::from_str(&search.run("editor with vi mode", "linux")).unwrap();
            hits.iter().position(|h| h["id"] == "zed")
        };
        assert_eq!(zed(&site), Some(0), "its claim ranks zed first");
        assert_ne!(zed(&bundled()), Some(0));
    }

    fn found(site: &Search, query: &str, category: &str, need: &str, include_unknown: bool) -> Value {
        serde_json::from_str(&site.find_json(query, "linux", category, "", need, include_unknown)).unwrap()
    }

    fn ids(found: &Value) -> Vec<&str> {
        found["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["id"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn needed_features_find_like_the_cli_search() {
        let index = with_claims();
        let site = Search::new(&cut_down(&index)).unwrap();
        for (text, need, include_unknown) in [
            ("", "vim-keybindings", false),
            ("editor", "vim-keybindings", false),
            ("", "vim-keybindings,themes", false),
            ("", "vim-keybindings", true),
            ("terminal", "gpu-rendering", true),
        ] {
            let q = Query {
                text: text.into(),
                os: Some(Os::Linux),
                need: need_ids(need),
                include_unknown,
                ..Query::default()
            };
            let want = search::find(&index, &q);
            let got = found(&site, text, "", need, include_unknown);
            let want_ids: Vec<&str> = want.hits.iter().map(|h| h.app.id()).collect();
            assert_eq!(ids(&got), want_ids, "{text} {need} {include_unknown}");
            assert_eq!(got["unknown_left_out"], want.unknown_left_out, "{text} {need}");
        }
        let vi = found(&site, "", "", "vim-keybindings", false);
        assert_eq!(ids(&vi), ["zed", "alacritty", "helix"], "known to have it fully first");
        assert_eq!(vi["hits"][2]["coverage"]["partly"], json!(["vim-keybindings"]));
        assert_eq!(vi["unknown_left_out"], index.apps.len() - 3);
        let all = found(&site, "", "", "vim-keybindings", true);
        assert_eq!(ids(&all).len(), index.apps.len());
        assert_eq!(all["unknown_left_out"], 0);
        assert_eq!(all["hits"][3]["coverage"]["unknown"], json!(["vim-keybindings"]));
    }

    #[test]
    fn a_category_counts_only_its_own_unknown_apps() {
        let index = with_claims();
        let site = Search::from_index(index.clone());
        let terminal = |a: &&rustyard_core::registry::App| a.manifest.category.as_deref() == Some("terminal");
        let in_terminal = index.apps.iter().filter(terminal).count();
        let found = found(&site, "", "terminal", "vim-keybindings", false);
        assert_eq!(ids(&found), ["alacritty"]);
        assert_eq!(found["unknown_left_out"], in_terminal - 1);
        let q = query_for("", Some(Os::Linux), "terminal", None, "vim-keybindings", false);
        assert_eq!(q.category.as_deref(), Some("terminal"));
        assert_eq!(query_for("", None, "", None, "", false).category, None);
    }

    #[test]
    fn works_on_leaves_out_apps_for_other_systems() {
        let site = Search::from_index(with_claims());
        let everywhere: Value =
            serde_json::from_str(&site.find_json("", "linux", "", "", "vim-keybindings", true)).unwrap();
        let on_windows: Value =
            serde_json::from_str(&site.find_json("", "linux", "", "windows", "vim-keybindings", true)).unwrap();
        let windows = ids(&on_windows);
        assert!(windows.len() < ids(&everywhere).len());
        for id in windows {
            assert!(site.index.app(id).unwrap().supports(Os::Windows), "{id}");
        }
    }

    #[test]
    fn a_system_picked_reads_claims_for_that_system() {
        let mut index = with_claims();
        let alacritty = index.apps.iter_mut().find(|a| a.id() == "alacritty").unwrap();
        assert!(alacritty.supports(Os::Windows) && alacritty.supports(Os::Macos));
        let claim = alacritty
            .meta
            .features
            .iter_mut()
            .find(|c| c.feature == "vim-keybindings")
            .unwrap();
        claim.os = vec![Os::Windows];
        let site = Search::from_index(index);
        let find = |os: &str, works_on: &str| {
            let found: Value =
                serde_json::from_str(&site.find_json("alacritty", os, "", works_on, "vim-keybindings", false)).unwrap();
            ids(&found).contains(&"alacritty")
        };
        assert!(find("macos", "windows"), "a Mac visitor looking for Windows apps");
        assert!(find("windows", ""));
        assert!(!find("macos", ""));
        assert!(!find("windows", "macos"));
    }

    #[test]
    fn says_so_when_no_app_is_known_to_have_what_is_pressed() {
        let site = Search::from_index(with_claims());
        let nothing = |text: &str, category: &str, works_on: Option<Os>, need: &str| {
            site.nothing_known(&query_for(text, Some(Os::Linux), category, works_on, need, false))
        };
        assert_eq!(nothing("", "", None, ""), None);
        assert_eq!(
            nothing("", "", None, "splits,tabs").as_deref(),
            Some("No app is known to have Split panes and Tabs.")
        );
        let narrowed = Some("No app known to have Split panes matches this search.");
        assert_eq!(nothing("grep", "", None, "splits").as_deref(), narrowed);
        assert_eq!(nothing("", "terminal", None, "splits").as_deref(), narrowed);
        assert_eq!(nothing("", "", Some(Os::Windows), "splits").as_deref(), narrowed);
    }

    #[test]
    fn offers_the_features_known_in_the_category_picked() {
        let index = with_claims();
        let site = Search::from_index(index.clone());
        for category in ["", "terminal", "development", "productivity"] {
            let want: Vec<(String, usize)> =
                api::offered_features(&index, Some(category).filter(|c| !c.is_empty()), None)
                    .into_iter()
                    .map(|f| (f.id, f.apps))
                    .collect();
            assert_eq!(site.offered("", category, None), want, "{category}");
        }
        let terminal: Vec<String> = site
            .offered("", "terminal", None)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert!(terminal.contains(&"vim-keybindings".to_string()), "{terminal:?}");
        assert!(
            !terminal.contains(&"lsp".to_string()),
            "no terminal is known to have it"
        );
        assert!(site.offered("", "productivity", None).is_empty());
        assert!(site.applies("lsp", "terminal") && site.applies("lsp", ""));
        assert!(!site.applies("lsp", "media"));
        assert!(!site.applies("no-such-feature", ""));
    }

    #[test]
    fn needs_are_read_from_a_list() {
        assert_eq!(need_ids("splits, themes,,splits"), ["splits", "themes"]);
        assert!(need_ids("").is_empty());
        let many: Vec<String> = (0..12).map(|i| format!("f{i}")).collect();
        assert_eq!(
            need_ids(&many.join(",")).len(),
            rustyard_core::search::MOST_FEATURES,
            "an address asks no more than the CLI allows"
        );
    }

    #[test]
    fn cards_say_what_is_not_fully_known() {
        let site = Search::from_index(with_claims());
        let cover = |partly: &[&str], unknown: &[&str]| {
            site.cover_note(&Coverage {
                has: vec!["themes".into()],
                partly: partly.iter().map(|s| s.to_string()).collect(),
                unknown: unknown.iter().map(|s| s.to_string()).collect(),
                ..Coverage::default()
            })
        };
        assert_eq!(cover(&[], &[]), "", "nothing when it has them all");
        assert_eq!(cover(&["splits"], &[]), "Split panes partly");
        assert_eq!(cover(&[], &["splits", "tabs"]), "Split panes and Tabs unknown");
        assert_eq!(
            cover(&["vim-keybindings"], &["splits", "tabs", "themes"]),
            "Vim keybindings partly, Split panes, Tabs and Themes unknown"
        );
    }

    #[test]
    fn says_how_many_apps_no_claim_speaks_of() {
        let site = Search::from_index(with_claims());
        let line = |need: &str, include_unknown: bool, category: &str| {
            let q = query_for("", Some(Os::Linux), category, None, need, include_unknown);
            let found = site.find(&q);
            let needed = site.needed(&q);
            let kept = found
                .hits
                .iter()
                .filter(|h| !api::coverage(h.app, &needed, q.os).unknown.is_empty())
                .count();
            site.unknown_line(&q, &found, kept)
        };
        let n = site.index.apps.len() - 3;
        assert_eq!(
            line("vim-keybindings", false, ""),
            Some((
                format!("{n} more apps have no claim yet for Vim keybindings: unknown, not missing."),
                "Show them too"
            ))
        );
        assert_eq!(
            line("vim-keybindings", true, ""),
            Some((
                format!("{n} of these apps have no claim yet for Vim keybindings: unknown, not missing."),
                "Hide them"
            ))
        );
        let (two, _) = line("vim-keybindings,splits", false, "").unwrap();
        assert!(two.contains("for Vim keybindings or Split panes:"), "{two}");
        let one = |include_unknown: bool| {
            let q = query_for("", None, "", None, "themes", include_unknown);
            let found = Found {
                hits: Vec::new(),
                read: Vec::new(),
                read_without: Vec::new(),
                unknown_left_out: 1,
            };
            site.unknown_line(&q, &found, 1)
        };
        assert_eq!(
            one(false),
            Some((
                "1 app has no claim yet for Themes: unknown, not missing.".into(),
                "Show it too"
            ))
        );
        assert_eq!(
            one(true),
            Some((
                "1 of these apps has no claim yet for Themes: unknown, not missing.".into(),
                "Hide it"
            ))
        );
        let (none_known, _) = line("collaboration,tui", false, "").unwrap();
        assert!(
            none_known.starts_with(&format!("{} apps have", site.index.apps.len())),
            "{none_known}"
        );
    }

    #[test]
    fn an_unknown_system_ranks_for_none() {
        assert_eq!(parse_os("macos"), Some(Os::Macos));
        assert_eq!(parse_os(""), None);
        assert_eq!(parse_os("MacOS"), None);
        assert_eq!(bundled().run("zed", "beos"), bundled().run("zed", ""));
    }
}
