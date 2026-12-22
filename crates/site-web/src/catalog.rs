use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use js_sys::{Array, Function, JsString, Object, Reflect};
use rustyard_core::api::coverage;
use rustyard_core::manifest::Relation;
use rustyard_core::search::MOST_FEATURES;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_futures::spawn_local;
use web_sys::{
    Document, Element, Event, FocusOptions, HtmlButtonElement, HtmlElement, HtmlInputElement, HtmlSelectElement,
    KeyboardEvent, Node, ScrollBehavior, ScrollIntoViewOptions, Url, Window,
};

use crate::dom::{data, elements, first, on};
use crate::search::{Search, need_ids, parse_os, query_for};
use crate::votes;
use crate::wanted::{Offer, Open, missed, offer, open_requests};

const PAGE: usize = 24;
const COUNT_AFTER_IDLE_MS: i32 = 2000;
const DROP_IN: (&str, &str) = ("Drop-in for ", "Same job, same way of working.");
const SIMILAR: (&str, &str) = ("Like ", "Covers much of the same, but works its own way.");

struct Card {
    el: HtmlElement,
    old: HtmlElement,
    lead: Option<HtmlElement>,
    names: String,
    partial: bool,
    cover: Option<HtmlElement>,
}

struct Hit {
    id: String,
    category: Option<String>,
    replaces: Option<(String, bool)>,
    cover: String,
}

#[derive(Default)]
struct Results {
    hits: Vec<Hit>,
    unknown: Option<(String, &'static str)>,
    nothing: Option<String>,
}

struct Empty {
    el: HtmlElement,
    title: HtmlElement,
    nothing_found: String,
    hint: Option<HtmlElement>,
    ask: HtmlButtonElement,
    said: Element,
}

struct Unknown {
    line: HtmlElement,
    text: HtmlElement,
    button: HtmlElement,
}

struct Catalog {
    window: Window,
    document: Document,
    grid: Element,
    count: Element,
    none: Empty,
    other: Option<HtmlElement>,
    open: Vec<Open>,
    asked: RefCell<Option<(String, &'static str)>>,
    results: Cell<usize>,
    counted_terms: RefCell<HashSet<String>>,
    idle_timer: Cell<i32>,
    shelves: Vec<HtmlElement>,
    cat_chips: Vec<HtmlElement>,
    features: Option<Features>,
    unknown: Option<Unknown>,
    os_chips: Vec<HtmlElement>,
    sort: Option<HtmlSelectElement>,
    sort_default: Option<HtmlElement>,
    more: Option<HtmlElement>,
    input: Option<HtmlInputElement>,
    filter: Option<HtmlInputElement>,
    suggest: Option<HtmlElement>,
    all: Vec<HtmlElement>,
    cards: HashMap<String, Card>,
    system: &'static str,
    search: Option<Search>,
    limit: Cell<usize>,
    category: RefCell<String>,
    need: RefCell<Vec<String>>,
    include_unknown: Cell<bool>,
    os: RefCell<String>,
    active: Cell<i64>,
}

pub fn start(window: &Window, document: &Document, system: &'static str) {
    let Some(grid) = document.get_element_by_id("grid") else {
        return;
    };
    let by_id = |id: &str| document.get_element_by_id(id);
    let html = |id: &str| by_id(id).and_then(|el| el.dyn_into::<HtmlElement>().ok());
    let (Some(count), Some(none)) = (by_id("count"), html("none").and_then(empty)) else {
        return;
    };
    let field = |id: &str| by_id(id).and_then(|el| el.dyn_into::<HtmlInputElement>().ok());
    let (input, filter) = (field("q"), field("filter"));
    let children = grid.children();
    let all: Vec<HtmlElement> = (0..children.length())
        .filter_map(|i| children.item(i)?.dyn_into().ok())
        .collect();
    let features = features_menu(document);
    let with_features = features.is_some();
    let cards = all
        .iter()
        .filter_map(|el| {
            let old: HtmlElement = first(el.query_selector(".what s"))?;
            let card = Card {
                el: el.clone(),
                lead: first(el.query_selector(".what .lead")),
                names: old.text_content().unwrap_or_default(),
                partial: old.class_list().contains("partial"),
                cover: with_features.then(|| cover(document, el)).flatten(),
                old,
            };
            Some((data(el, "id")?, card))
        })
        .collect();
    let params = Url::new(&window.location().href().unwrap_or_default())
        .ok()
        .map(|url| url.search_params());
    let param = |key: &str| params.as_ref().and_then(|p| p.get(key)).unwrap_or_default();
    let fields: Vec<&HtmlInputElement> = [&input, &filter].into_iter().flatten().collect();
    let search = if fields.is_empty() {
        None
    } else {
        load_search(document, &fields)
    };
    let catalog = Rc::new(Catalog {
        window: window.clone(),
        document: document.clone(),
        shelves: elements(document.query_selector_all(".shelf")),
        cat_chips: elements(document.query_selector_all(".filters [data-category]")),
        features,
        unknown: unknown_line(document),
        os_chips: elements(document.query_selector_all(".filters [data-os]")),
        sort: by_id("sort").and_then(|el| el.dyn_into().ok()),
        sort_default: html("sort-default"),
        more: html("more"),
        suggest: html("suggest"),
        grid,
        count,
        none,
        other: html("other"),
        open: by_id("open-requests")
            .and_then(|el| el.text_content())
            .map(|json| open_requests(&json))
            .unwrap_or_default(),
        asked: RefCell::new(None),
        results: Cell::new(0),
        counted_terms: RefCell::default(),
        idle_timer: Cell::new(0),
        input,
        filter,
        all,
        cards,
        system,
        search,
        limit: Cell::new(PAGE),
        category: RefCell::new(param("category")),
        need: RefCell::new(need_ids(&param("need"))),
        include_unknown: Cell::new(param("include_unknown") == "1"),
        os: RefCell::new(String::new()),
        active: Cell::new(-1),
    });
    catalog.listen();
    let category = catalog.category.borrow().clone();
    if !catalog
        .cat_chips
        .iter()
        .any(|c| data(c, "category").as_deref() == Some(&category))
    {
        catalog.category.replace(String::new());
    }
    catalog.press_categories();
    catalog.start_features();
    if catalog.search.is_some() {
        match catalog.fields().find(|f| !f.value().is_empty()) {
            Some(typed) => catalog.mirror(typed),
            None => {
                for field in catalog.fields() {
                    field.set_value(&param("q"));
                }
            }
        }
    }
    catalog.show();
}

fn load_search(document: &Document, fields: &[&HtmlInputElement]) -> Option<Search> {
    let data = document.get_element_by_id("search-data")?.text_content()?;
    match Search::new(&data) {
        Ok(search) => Some(search),
        Err(_) => {
            web_sys::console::error_1(&"search did not load".into());
            for field in fields {
                field.set_disabled(true);
                field.set_value("");
                field.set_placeholder("Search did not load");
            }
            None
        }
    }
}

fn cover(document: &Document, card: &HtmlElement) -> Option<HtmlElement> {
    let what: Element = first(card.query_selector(".what"))?;
    let cover: HtmlElement = document.create_element("span").ok()?.dyn_into().ok()?;
    cover.set_class_name("cover");
    cover.set_hidden(true);
    what.append_with_node_1(&cover).ok()?;
    Some(cover)
}

fn empty(el: HtmlElement) -> Option<Empty> {
    let title: HtmlElement = first(el.query_selector("h3"))?;
    Some(Empty {
        nothing_found: title.text_content().unwrap_or_default(),
        hint: first(el.query_selector("p")),
        ask: first(el.query_selector("button"))?,
        said: first(el.query_selector("[role=status]"))?,
        title,
        el,
    })
}

fn unknown_line(document: &Document) -> Option<Unknown> {
    let line: HtmlElement = document.get_element_by_id("unknown")?.dyn_into().ok()?;
    Some(Unknown {
        text: first(line.query_selector("span"))?,
        button: first(line.query_selector("button"))?,
        line,
    })
}

struct Features {
    root: HtmlElement,
    button: HtmlElement,
    count: HtmlElement,
    panel: HtmlElement,
    find: HtmlInputElement,
    list: Element,
    rows: Vec<FeatureRow>,
    none: HtmlElement,
    full: HtmlElement,
    picked: HtmlElement,
}

struct FeatureRow {
    id: String,
    name: String,
    words: Vec<String>,
    label: HtmlElement,
    check: HtmlInputElement,
    apps: HtmlElement,
}

fn features_menu(document: &Document) -> Option<Features> {
    let html = |id: &str| document.get_element_by_id(id)?.dyn_into::<HtmlElement>().ok();
    let rows = elements::<HtmlElement>(document.query_selector_all("#features-panel [data-feature]"))
        .into_iter()
        .filter_map(|label| {
            Some(FeatureRow {
                id: data(&label, "feature")?,
                name: first::<Element>(label.query_selector(".name"))?
                    .text_content()
                    .unwrap_or_default(),
                words: data(&label, "words")
                    .unwrap_or_default()
                    .split('|')
                    .map(str::to_owned)
                    .collect(),
                check: first(label.query_selector("input"))?,
                apps: first(label.query_selector(".n"))?,
                label,
            })
        })
        .collect();
    Some(Features {
        root: html("features")?,
        button: html("features-button")?,
        count: html("features-n")?,
        panel: html("features-panel")?,
        find: document.get_element_by_id("features-find")?.dyn_into().ok()?,
        list: first(document.query_selector("#features-panel .feats-list"))?,
        rows,
        none: html("features-none")?,
        full: html("features-full")?,
        picked: html("features-picked")?,
    })
}

fn arrange(offered: &[(String, usize)], all: &[&str]) -> Vec<(String, Option<usize>)> {
    let rest = all
        .iter()
        .filter(|id| !offered.iter().any(|(o, _)| o == *id))
        .map(|id| (id.to_string(), None));
    offered
        .iter()
        .map(|(id, n)| (id.clone(), Some(*n)))
        .chain(rest)
        .collect()
}

fn finds(words: &[String], typed: &str) -> bool {
    typed.is_empty() || words.iter().any(|w| w.contains(typed))
}

fn goes_to_search(key: &str, command: bool) -> bool {
    key == "/" && !command
}

fn types_text(e: &Event) -> bool {
    e.target().and_then(|t| t.dyn_into::<Element>().ok()).is_some_and(|t| {
        t.matches("input:not([type=checkbox]), select, textarea")
            .unwrap_or(false)
    })
}

fn js_trim(s: &str) -> String {
    JsString::from(s).trim().into()
}

fn locale_compare(a: &str, b: &str) -> Ordering {
    JsString::from(a)
        .locale_compare(b, &Array::new(), &Object::new())
        .cmp(&0)
}

fn number(s: Option<String>) -> f64 {
    wasm_bindgen::JsValue::from_str(&s.unwrap_or_default()).unchecked_into_f64()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

fn total(n: usize, query: &str, limit: usize) -> String {
    let total = if query.is_empty() {
        plural(n, "application", "applications")
    } else {
        format!("{} for “{query}”", plural(n, "result", "results"))
    };
    if n > limit {
        format!("Showing {limit} of {total}")
    } else {
        total
    }
}

impl Catalog {
    fn fields(&self) -> impl Iterator<Item = &HtmlInputElement> {
        [&self.input, &self.filter].into_iter().flatten()
    }

    fn query(&self) -> String {
        self.fields().next().map(|f| f.value()).unwrap_or_default()
    }

    fn mirror(&self, from: &HtmlInputElement) {
        let value = from.value();
        for field in self.fields().filter(|f| !f.is_same_node(Some(from))) {
            field.set_value(&value);
        }
    }

    fn hits(&self, query: &str) -> Results {
        let Some(search) = &self.search else {
            let hits = self
                .all
                .iter()
                .map(|el| Hit {
                    id: data(el, "id").unwrap_or_default(),
                    category: data(el, "category"),
                    replaces: None,
                    cover: String::new(),
                })
                .collect();
            return Results {
                hits,
                ..Results::default()
            };
        };
        if !self.need.borrow().is_empty() {
            return self.found(search, query);
        }
        let hits = search
            .hits(query, parse_os(self.system))
            .into_iter()
            .map(|h| Hit {
                id: h.app.id().to_string(),
                category: h.app.manifest.category.clone(),
                replaces: h.replaces.map(|(name, relation)| (name, relation == Relation::Partial)),
                cover: String::new(),
            })
            .collect();
        Results {
            hits,
            ..Results::default()
        }
    }

    fn found(&self, search: &Search, query: &str) -> Results {
        let q = query_for(
            query,
            parse_os(self.system),
            &self.category.borrow(),
            parse_os(&self.os.borrow()),
            &self.need.borrow().join(","),
            self.include_unknown.get(),
        );
        let found = search.find(&q);
        let needed = search.needed(&q);
        let mut kept = 0;
        let hits = found
            .hits
            .iter()
            .map(|h| {
                let coverage = coverage(h.app, &needed, q.os);
                if !coverage.unknown.is_empty() {
                    kept += 1;
                }
                Hit {
                    id: h.app.id().to_string(),
                    category: h.app.manifest.category.clone(),
                    replaces: h
                        .replaces
                        .clone()
                        .map(|(name, relation)| (name, relation == Relation::Partial)),
                    cover: search.cover_note(&coverage),
                }
            })
            .collect();
        Results {
            hits,
            unknown: search.unknown_line(&q, &found, kept),
            nothing: search.nothing_known(&q),
        }
    }

    fn show(self: &Rc<Self>) {
        let query = self.query();
        let (category, os) = (self.category.borrow().clone(), self.os.borrow().clone());
        let mut shown = Vec::new();
        let Results { hits, unknown, nothing } = self.hits(&query);
        for hit in hits {
            let Some(card) = self.cards.get(&hit.id) else {
                continue;
            };
            if !category.is_empty() && hit.category.as_deref() != Some(&category) {
                continue;
            }
            if !os.is_empty() && !data(&card.el, "os").unwrap_or_default().split(' ').any(|o| o == os) {
                continue;
            }
            let (names, partial) = match &hit.replaces {
                Some((name, partial)) => (name.as_str(), *partial),
                None => (card.names.as_str(), card.partial),
            };
            if let Some(cover) = &card.cover {
                cover.set_text_content(Some(&hit.cover));
                cover.set_hidden(hit.cover.is_empty());
            }
            card.old.set_text_content(Some(names));
            let _ = card.old.class_list().toggle_with_force("partial", partial);
            if let Some(lead) = &card.lead {
                let (words, meaning) = if partial { SIMILAR } else { DROP_IN };
                lead.set_text_content(Some(words));
                lead.set_title(meaning);
            }
            shown.push(card.el.clone());
        }
        let query = js_trim(&query);
        self.offer(&query, &shown[..shown.len().min(3)], shown.len(), nothing.as_deref());
        let key = |el: &HtmlElement, k: &str| data(el, k);
        match self.sort.as_ref().map(|s| s.value()).as_deref() {
            Some("stars") => shown.sort_by(|a, b| {
                (number(key(b, "stars")) - number(key(a, "stars")))
                    .partial_cmp(&0.0)
                    .unwrap_or(Ordering::Equal)
            }),
            Some("updated") => shown.sort_by(|a, b| {
                locale_compare(
                    &key(b, "updated").unwrap_or_default(),
                    &key(a, "updated").unwrap_or_default(),
                )
            }),
            Some("name") => shown.sort_by(|a, b| {
                locale_compare(&key(a, "name").unwrap_or_default(), &key(b, "name").unwrap_or_default())
            }),
            _ => {}
        }
        let limit = self.limit.get();
        let page: Array = shown.iter().take(limit).collect();
        self.grid.replace_children_with_node(&page);
        let n = shown.len();
        self.count.set_text_content(Some(&total(n, &query, limit)));
        if let Some(option) = &self.sort_default {
            option.set_text_content(Some(if query.is_empty() { "Suggested" } else { "Best match" }));
        }
        if let Some(more) = &self.more {
            more.set_hidden(n <= limit);
            let next = (PAGE as i64).min(n as i64 - limit as i64);
            more.set_text_content(Some(&format!("Show {next} more")));
        }
        self.results.set(n);
        self.say_none(n == 0, &query, nothing.as_deref());
        if let Some(other) = &self.other {
            other.set_hidden(n == 0);
        }
        self.say_unknown(unknown);
        for shelf in &self.shelves {
            shelf.set_hidden(!query.is_empty());
        }
    }

    fn filtered(&self) -> bool {
        !(self.category.borrow().is_empty() && self.os.borrow().is_empty() && self.need.borrow().is_empty())
    }

    fn offer_for(&self, query: &str) -> Option<Offer> {
        offer(query, self.filtered(), &self.open)
    }

    fn say_none(&self, empty: bool, query: &str, nothing: Option<&str>) {
        let none = &self.none;
        let offer = self.offer_for(query).filter(|_| empty);
        let title = match (nothing, offer) {
            (Some(nothing), _) => nothing.to_owned(),
            (None, Some(_)) => format!("We don’t list a Rust version of “{query}” yet"),
            (None, None) => none.nothing_found.clone(),
        };
        none.title.set_text_content(Some(&title));
        let voted = match offer {
            Some(Offer::Vote(id)) if votes::has_voted(&self.window, id) => Some("You voted for this app."),
            _ => None,
        };
        let asked = self.asked.borrow();
        let said = asked.as_ref().filter(|(q, _)| q == query).map(|(_, said)| *said);
        let said = said.or(voted).filter(|_| offer.is_some());
        none.said.set_text_content(said);
        none.ask.set_text_content(offer.map(Offer::button));
        none.ask.set_hidden(offer.is_none() || said.is_some());
        none.el.set_hidden(!empty);
        if let Some(hint) = &none.hint {
            hint.set_hidden(nothing.is_some());
        }
    }

    fn ask(self: &Rc<Self>) {
        let query = js_trim(&self.query());
        let Some(offer) = self.offer_for(&query) else {
            return;
        };
        let c = self.clone();
        spawn_local(async move {
            c.none.said.set_text_content(None);
            let work = async {
                match offer {
                    Offer::Vote(id) => votes::vote(&c.window, id, true).await.map(|_| "Your vote is saved."),
                    Offer::Request => votes::ask(&c.window, &query).await.map(|(_, said)| said),
                }
            };
            let done = votes::busy(&c.document, &c.none.ask, work).await;
            if js_trim(&c.query()) != query {
                return;
            }
            match done {
                Ok(said) => {
                    c.asked.replace(Some((query.clone(), said)));
                    c.say_none(c.results.get() == 0, &query, None);
                }
                Err(why) => c.none.said.set_text_content(Some(why)),
            }
        });
    }

    fn count_later(&self, count: &Function) {
        self.window.clear_timeout_with_handle(self.idle_timer.get());
        let timer = self
            .window
            .set_timeout_with_callback_and_timeout_and_arguments_0(count, COUNT_AFTER_IDLE_MS);
        self.idle_timer.set(timer.unwrap_or(0));
    }

    fn count(&self) {
        let Some(search) = &self.search else {
            return;
        };
        let query = self.query();
        let Some((term, kind)) = missed(&query, self.filtered(), self.results.get(), search.knows(&query)) else {
            return;
        };
        let opted_out = Reflect::get(&self.window.navigator(), &"globalPrivacyControl".into());
        if opted_out.is_ok_and(|on| on.is_truthy()) || !self.counted_terms.borrow_mut().insert(term.clone()) {
            return;
        }
        let window = self.window.clone();
        spawn_local(async move {
            let body = [("term", term.into()), ("kind", kind.into())];
            votes::call(&window, "POST", "misses", &body).await;
        });
    }

    fn say_unknown(&self, unknown: Option<(String, &'static str)>) {
        let Some(u) = &self.unknown else {
            return;
        };
        let _ = u.line.class_list().toggle_with_force("sr", unknown.is_none());
        u.button.set_hidden(unknown.is_none());
        let (text, button) = unknown.unwrap_or_default();
        u.text.set_text_content(Some(&text));
        u.button.set_text_content(Some(button));
    }

    fn options(&self) -> Vec<Element> {
        let Some(suggest) = &self.suggest else {
            return Vec::new();
        };
        let children = suggest.children();
        (0..children.length()).filter_map(|i| children.item(i)).collect()
    }

    fn close(&self) {
        let Some(suggest) = &self.suggest else {
            return;
        };
        suggest.set_hidden(true);
        if let Some(input) = &self.input {
            let _ = input.set_attribute("aria-expanded", "false");
            let _ = input.remove_attribute("aria-activedescendant");
        }
        self.active.set(-1);
    }

    fn mark(&self, i: i64) {
        let all = self.options();
        if all.is_empty() {
            return;
        }
        let active = (i + all.len() as i64).rem_euclid(all.len() as i64);
        self.active.set(active);
        for (j, option) in all.iter().enumerate() {
            let _ = option.set_attribute("aria-selected", if j as i64 == active { "true" } else { "false" });
        }
        if let Some(input) = &self.input {
            let _ = input.set_attribute("aria-activedescendant", &all[active as usize].id());
        }
    }

    fn option(&self, id: &str, href: &str, parts: &[&Node]) -> Option<Element> {
        let li = self.document.create_element("li").ok()?;
        li.set_id(id);
        let _ = li.set_attribute("role", "option");
        let _ = li.set_attribute("aria-selected", "false");
        let a = self.document.create_element("a").ok()?;
        let _ = a.set_attribute("href", href);
        let _ = a.set_attribute("tabindex", "-1");
        for part in parts {
            let _ = a.append_with_node_1(part);
        }
        let _ = li.append_with_node_1(&a);
        Some(li)
    }

    fn span(&self, class: &str, text: &str) -> Option<Element> {
        let span = self.document.create_element("span").ok()?;
        span.set_class_name(class);
        if !text.is_empty() {
            span.set_text_content(Some(text));
        }
        Some(span)
    }

    fn offer(&self, query: &str, top: &[HtmlElement], total: usize, nothing: Option<&str>) {
        let (Some(suggest), Some(input)) = (&self.suggest, &self.input) else {
            return;
        };
        let focused = self
            .document
            .active_element()
            .is_some_and(|a| a.is_same_node(Some(input)));
        if query.is_empty() || self.search.is_none() || !focused {
            return self.close();
        }
        let rows = Array::new();
        for (i, el) in top.iter().enumerate() {
            let tile: Option<Element> = first(el.query_selector(".tile"))
                .and_then(|t: Element| t.clone_node_with_deep(true).ok()?.dyn_into().ok());
            let strong: Option<Node> =
                first::<Element>(el.query_selector(".what strong")).and_then(|s| s.clone_node_with_deep(true).ok());
            let old = first::<Element>(el.query_selector(".what s"))
                .and_then(|s| s.text_content())
                .unwrap_or_default();
            let (Some(tile), Some(strong), Some(text), Some(what)) = (
                tile,
                strong,
                self.span("text", ""),
                self.span("for", &format!("for {old}")),
            ) else {
                continue;
            };
            let _ = tile.remove_attribute("loading");
            let _ = text.append_with_node_2(&strong, &what);
            let href = el.get_attribute("href").unwrap_or_default();
            if let Some(row) = self.option(&format!("suggest-{i}"), &href, &[&tile, &text]) {
                rows.push(&row);
            }
        }
        let (label, to) = match (total, nothing, self.offer_for(query)) {
            (0, Some(nothing), _) => (nothing.to_owned(), "#apps"),
            (0, None, Some(offer)) => (format!("Nothing found for “{query}”. {}", offer.button()), "#none"),
            (0, None, None) => (format!("Nothing found for “{query}”"), "#apps"),
            _ => (format!("See all {}", plural(total, "result", "results")), "#apps"),
        };
        if let Some(row) = self
            .span("all", &label)
            .and_then(|all| self.option("suggest-all", to, &[&all]))
        {
            rows.push(&row);
        }
        suggest.replace_children_with_node(&rows);
        suggest.set_hidden(false);
        let _ = input.set_attribute("aria-expanded", "true");
        self.active.set(-1);
        let _ = input.remove_attribute("aria-activedescendant");
    }

    fn remember(&self) {
        let Ok(url) = Url::new(&self.window.location().href().unwrap_or_default()) else {
            return;
        };
        let q = self.query();
        let category = self.category.borrow().clone();
        let need = self.need.borrow().join(",");
        let include_unknown = if self.include_unknown.get() { "1" } else { "" }.to_string();
        for (key, value) in [
            ("q", q),
            ("category", category),
            ("need", need),
            ("include_unknown", include_unknown),
        ] {
            if value.is_empty() {
                url.search_params().delete(key);
            } else {
                url.search_params().set(key, &value);
            }
        }
        if let Ok(history) = self.window.history() {
            let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url.href()));
        }
    }

    fn fresh(self: &Rc<Self>) {
        self.limit.set(PAGE);
        self.show();
    }

    fn press(chips: &[HtmlElement], key: &str, value: &str) {
        for chip in chips {
            let on = data(chip, key).as_deref() == Some(value);
            let _ = chip.set_attribute("aria-pressed", if on { "true" } else { "false" });
        }
    }

    fn press_categories(&self) {
        Self::press(&self.cat_chips, "category", &self.category.borrow());
    }

    fn pick(self: &Rc<Self>, value: String) {
        self.limit.set(PAGE);
        self.category.replace(value);
        self.press_categories();
        self.release_features_elsewhere();
        self.list_features();
        self.remember();
        self.show();
    }

    fn feature_row(&self, id: &str) -> Option<&FeatureRow> {
        self.features.as_ref()?.rows.iter().find(|r| r.id == id)
    }

    fn start_features(&self) {
        let (Some(features), Some(_)) = (&self.features, &self.search) else {
            self.need.borrow_mut().clear();
            self.include_unknown.set(false);
            return;
        };
        self.need.borrow_mut().retain(|id| self.feature_row(id).is_some());
        self.release_features_elsewhere();
        self.list_features();
        features.root.set_hidden(false);
    }

    fn release_features_elsewhere(&self) {
        let Some(search) = &self.search else {
            return;
        };
        let category = self.category.borrow().clone();
        self.need.borrow_mut().retain(|id| search.applies(id, &category));
        self.press_features();
    }

    fn press_features(&self) {
        let Some(f) = &self.features else {
            return;
        };
        let need = self.need.borrow();
        let full = need.len() >= MOST_FEATURES;
        for row in &f.rows {
            let on = need.contains(&row.id);
            row.check.set_checked(on);
            row.check.set_disabled(full && !on);
        }
        f.full.set_hidden(!full);
        f.count.set_text_content(Some(&need.len().to_string()));
        f.count.set_hidden(need.is_empty());
        self.show_picked(f, &need);
        if need.is_empty() {
            self.include_unknown.set(false);
        }
    }

    fn show_picked(&self, f: &Features, need: &[String]) {
        f.picked.set_text_content(None);
        let button = |label: &str| -> Option<Element> {
            let b = self.document.create_element("button").ok()?;
            let _ = b.set_attribute("type", "button");
            b.set_text_content(Some(label));
            let _ = f.picked.append_child(&b);
            Some(b)
        };
        for id in need {
            let Some(row) = self.feature_row(id) else {
                continue;
            };
            let Some(b) = button(&row.name) else {
                continue;
            };
            let _ = b.set_attribute("data-feature", id);
            let _ = b.set_attribute("aria-label", &format!("Remove {}", row.name));
            if let Ok(x) = self.document.create_element("span") {
                let _ = x.set_attribute("aria-hidden", "true");
                x.set_text_content(Some("×"));
                let _ = b.append_child(&x);
            }
        }
        if need.len() > 1
            && let Some(b) = button("Clear all")
        {
            let _ = b.set_attribute("class", "clear");
        }
        f.picked.set_hidden(need.is_empty());
    }

    fn list_features(&self) {
        let (Some(f), Some(search)) = (&self.features, &self.search) else {
            return;
        };
        if f.panel.hidden() {
            return;
        }
        let os = parse_os(&self.os.borrow()).or(parse_os(self.system));
        let offered = search.offered(&self.query(), &self.category.borrow(), os);
        let all: Vec<&str> = f.rows.iter().map(|r| r.id.as_str()).collect();
        let order = arrange(&offered, &all);
        let standing: Vec<String> = elements::<Element>(f.list.query_selector_all("[data-feature]"))
            .iter()
            .filter_map(|el| data(el, "feature"))
            .collect();
        let moved = !order.iter().map(|(id, _)| id).eq(standing.iter());
        let typed = js_trim(&f.find.value()).to_lowercase();
        let need = self.need.borrow();
        let mut any = false;
        let mut listed = false;
        for (id, apps) in &order {
            let Some(row) = self.feature_row(id) else {
                continue;
            };
            // EXTERNAL: Moving an element in the DOM takes focus off it.
            if moved {
                let _ = f.list.append_child(&row.label);
            }
            let here = apps.is_some() || need.contains(id);
            listed |= here;
            let shown = here && finds(&row.words, &typed);
            any |= shown;
            row.label.set_hidden(!shown);
            row.apps
                .set_text_content(Some(&apps.map(|n| n.to_string()).unwrap_or_default()));
        }
        f.none.set_text_content(Some(if listed {
            "No feature by that name here."
        } else {
            "No app here is known to have a feature yet."
        }));
        f.none.set_hidden(any);
    }

    fn toggle_feature(self: &Rc<Self>, id: &str) {
        {
            let mut need = self.need.borrow_mut();
            match need.iter().position(|n| n == id) {
                Some(at) => {
                    need.remove(at);
                }
                None if need.len() < MOST_FEATURES => need.push(id.to_owned()),
                None => return,
            }
        }
        self.features_changed();
    }

    fn clear_features(self: &Rc<Self>) {
        self.need.borrow_mut().clear();
        self.features_changed();
    }

    fn features_changed(self: &Rc<Self>) {
        self.press_features();
        self.list_features();
        self.remember();
        self.fresh();
    }

    fn open_features(&self, open: bool) {
        let Some(f) = &self.features else {
            return;
        };
        f.panel.set_hidden(!open);
        let _ = f
            .button
            .set_attribute("aria-expanded", if open { "true" } else { "false" });
        if !open {
            f.find.set_value("");
        }
        self.list_features();
        if open {
            let still = FocusOptions::new();
            still.set_prevent_scroll(true);
            let _ = f.find.focus_with_options(&still);
        }
    }

    fn scroll_to_apps(&self) {
        if let Some(apps) = self.document.get_element_by_id("apps") {
            let options = ScrollIntoViewOptions::new();
            options.set_behavior(ScrollBehavior::Smooth);
            apps.scroll_into_view_with_scroll_into_view_options(&options);
        }
    }

    fn listen_features(self: &Rc<Self>, f: &Features) {
        let c = self.clone();
        on(&f.button, "click", move |_| {
            let closed = c.features.as_ref().is_some_and(|f| f.panel.hidden());
            c.open_features(closed);
        });
        for row in &f.rows {
            let (c, id) = (self.clone(), row.id.clone());
            on(&row.check, "change", move |_| c.toggle_feature(&id));
        }
        let c = self.clone();
        on(&f.find, "input", move |_| c.list_features());
        let c = self.clone();
        on(&f.root, "keydown", move |e| {
            let Some(f) = &c.features else {
                return;
            };
            if f.panel.hidden() || e.dyn_ref::<KeyboardEvent>().is_none_or(|k| k.key() != "Escape") {
                return;
            }
            e.prevent_default();
            c.open_features(false);
            let _ = f.button.focus();
        });
        for event in ["click", "focusin"] {
            let c = self.clone();
            on(&self.document, event, move |e| {
                let Some(f) = &c.features else {
                    return;
                };
                let inside = e
                    .target()
                    .and_then(|t| t.dyn_into::<Node>().ok())
                    .is_some_and(|t| f.root.contains(Some(&t)));
                if !inside && !f.panel.hidden() {
                    c.open_features(false);
                }
            });
        }
        let c = self.clone();
        on(&f.picked, "click", move |e| {
            let Some(f) = &c.features else {
                return;
            };
            let Some(button) = e
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|t| t.closest("button").ok().flatten())
            else {
                return;
            };
            let at = elements::<Element>(f.picked.query_selector_all("button"))
                .iter()
                .position(|b| b.is_same_node(Some(&button)))
                .unwrap_or(0);
            match data(&button, "feature") {
                Some(id) => c.toggle_feature(&id),
                None => c.clear_features(),
            }
            let next = elements::<HtmlElement>(f.picked.query_selector_all("button"));
            match next.get(at).or(next.last()) {
                Some(b) if !f.picked.hidden() => {
                    let _ = b.focus();
                }
                _ => {
                    let _ = f.button.focus();
                }
            }
        });
    }

    fn listen(self: &Rc<Self>) {
        let c = self.clone();
        on(&self.none.ask, "click", move |_| c.ask());
        if let Some(more) = &self.more {
            let c = self.clone();
            let still = FocusOptions::new();
            still.set_prevent_scroll(true);
            on(more, "click", move |_| {
                let next = c.grid.children().length();
                c.limit.set(c.limit.get() + PAGE);
                c.show();
                if let Some(el) = c
                    .grid
                    .children()
                    .item(next)
                    .and_then(|el| el.dyn_into::<HtmlElement>().ok())
                {
                    let _ = el.focus_with_options(&still);
                }
            });
        }
        let c = self.clone();
        let count = Closure::<dyn FnMut()>::new(move || c.count()).into_js_value();
        let count: Function = count.unchecked_into();
        for field in self.fields() {
            let (c, from, count) = (self.clone(), field.clone(), count.clone());
            on(field, "input", move |_| {
                c.mirror(&from);
                c.list_features();
                c.remember();
                c.fresh();
                c.count_later(&count);
            });
            if let Some(form) = field.form() {
                let c = self.clone();
                on(&form, "submit", move |e| {
                    e.prevent_default();
                    c.scroll_to_apps();
                });
            }
        }
        if let Some(input) = &self.input {
            let field = input.clone();
            on(&self.document, "keydown", move |e| {
                let Some(k) = e.dyn_ref::<KeyboardEvent>() else {
                    return;
                };
                let command = k.ctrl_key() || k.meta_key() || k.alt_key();
                if !goes_to_search(&k.key(), command) || types_text(&e) {
                    return;
                }
                e.prevent_default();
                let _ = field.focus();
                let end = field.value().encode_utf16().count() as u32;
                let _ = field.set_selection_range(end, end);
            });
            let c = self.clone();
            on(input, "focus", move |_| c.show());
            let c = self.clone();
            on(input, "blur", move |_| c.close());
            let c = self.clone();
            on(input, "keydown", move |e| {
                if c.suggest.as_ref().is_none_or(|s| s.hidden()) {
                    return;
                }
                let Some(key) = e.dyn_ref::<KeyboardEvent>().map(|k| k.key()) else {
                    return;
                };
                match key.as_str() {
                    "ArrowDown" | "ArrowUp" => {
                        e.prevent_default();
                        c.mark(c.active.get() + if key == "ArrowDown" { 1 } else { -1 });
                    }
                    "Escape" => {
                        e.prevent_default();
                        c.close();
                    }
                    "Enter" if c.active.get() >= 0 => {
                        e.prevent_default();
                        let link = c
                            .options()
                            .get(c.active.get() as usize)
                            .and_then(|o| first::<HtmlElement>(o.query_selector("a")));
                        if let Some(link) = link {
                            link.click();
                        }
                    }
                    _ => {}
                }
            });
        }
        if let Some(suggest) = &self.suggest {
            // EXTERNAL: Browsers move focus on mousedown, before the click lands.
            on(suggest, "mousedown", |e| e.prevent_default());
            let c = self.clone();
            on(suggest, "click", move |e| {
                let to = e
                    .target()
                    .and_then(|t| t.dyn_into::<Element>().ok())
                    .and_then(|t| t.closest(r##"a[href^="#"]"##).ok().flatten());
                let Some(to) = to else {
                    return;
                };
                if to.get_attribute("href").as_deref() == Some("#none") && !c.none.ask.hidden() {
                    e.prevent_default();
                    let _ = c.none.ask.focus();
                }
                c.close();
            });
        }
        for chip in &self.cat_chips {
            let c = self.clone();
            let value = data(chip, "category").unwrap_or_default();
            on(chip, "click", move |_| c.pick(value.clone()));
        }
        if let Some(f) = &self.features {
            self.listen_features(f);
        }
        if let Some(u) = &self.unknown {
            let c = self.clone();
            on(&u.button, "click", move |_| {
                c.include_unknown.set(!c.include_unknown.get());
                c.remember();
                c.fresh();
            });
        }
        for chip in &self.os_chips {
            let c = self.clone();
            let value = data(chip, "os").unwrap_or_default();
            on(chip, "click", move |_| {
                c.os.replace(value.clone());
                Self::press(&c.os_chips, "os", &value);
                c.list_features();
                c.fresh();
            });
        }
        if let Some(sort) = &self.sort {
            let c = self.clone();
            on(sort, "change", move |_| c.fresh());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_the_page_did() {
        assert_eq!(total(1, "", 24), "1 application");
        assert_eq!(total(30, "", 24), "Showing 24 of 30 applications");
        assert_eq!(total(1, "grep", 24), "1 result for “grep”");
        assert_eq!(total(0, "zzz", 24), "0 results for “zzz”");
        assert_eq!(total(48, "git", 24), "Showing 24 of 48 results for “git”");
    }

    #[test]
    fn lists_what_the_category_offers_first_with_how_many_apps() {
        let offered = vec![("splits".to_string(), 41), ("themes".to_string(), 7)];
        let all = ["plugins", "themes", "sql", "splits"];
        assert_eq!(
            arrange(&offered, &all),
            [
                ("splits".to_string(), Some(41)),
                ("themes".to_string(), Some(7)),
                ("plugins".to_string(), None),
                ("sql".to_string(), None),
            ],
            "features no app here is known to have follow, without a count"
        );
    }

    #[test]
    fn slash_goes_to_the_search_like_the_desktop_app() {
        assert!(goes_to_search("/", false));
        assert!(!goes_to_search("/", true));
        assert!(!goes_to_search("f", false));
    }

    #[test]
    fn finds_a_feature_by_its_name_or_other_words() {
        let words = vec!["split panes".to_string(), "splits".to_string(), "tiling".to_string()];
        assert!(finds(&words, ""));
        assert!(finds(&words, "pane"));
        assert!(finds(&words, "til"));
        assert!(!finds(&words, "tabs"));
    }
}
