use std::rc::Rc;

use js_sys::{JSON, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Document, Element, Headers, HtmlButtonElement, HtmlElement, HtmlInputElement, RequestCache, RequestInit, Response,
    Storage, Window,
};

use crate::dom::{data, elements, first, on};

const API: &str = "/votes/v1/";
const DEVICE_ID_KEY: &str = "rustyard-device";
const VOTED_IDS_KEY: &str = "rustyard-votes";

pub const LIMITED: &str = "Too many votes from this network today. Try again tomorrow.";
const NOT_SAVED: &str = "Your vote was not saved. Try again.";
const NO_STORAGE: &str = "Your browser does not let this page save a vote.";
const THANKS: &str = "Thank you! We will check it before it shows here.";
const ON_THE_LIST: &str = "It is on the list. Your vote is saved.";
const NOT_ASKED: &str = "Your request was not saved. Try again.";
const BAD_NAME: &str = "Write the name of a program, without a link.";
const DECLINED: &str = "We do not take requests for this name.";
const FULL: &str = "Too many requests are waiting. Try again another day.";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Answer {
    pub id: Option<u32>,
    pub votes: u32,
    pub voted: bool,
    limited: bool,
    listed: bool,
}

/// Why nothing was saved: what to tell the visitor.
pub type Refused = &'static str;

fn storage(window: &Window) -> Option<Storage> {
    window.local_storage().ok().flatten()
}

fn is_device(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn device(window: &Window) -> Option<String> {
    let storage = storage(window)?;
    let kept = || {
        storage
            .get_item(DEVICE_ID_KEY)
            .ok()
            .flatten()
            .filter(|id| is_device(id))
    };
    if let Some(id) = kept() {
        return Some(id);
    }
    let crypto = Reflect::get(window, &"crypto".into()).ok()?;
    let random: js_sys::Function = Reflect::get(&crypto, &"randomUUID".into()).ok()?.dyn_into().ok()?;
    let id = random.call0(&crypto).ok()?.as_string()?;
    storage.set_item(DEVICE_ID_KEY, &id).ok()?;
    kept()
}

fn ids(saved: &str) -> Vec<u32> {
    saved.split(',').filter_map(|id| id.parse().ok()).collect()
}

fn marked(saved: &str, id: u32, voted: bool) -> String {
    let mut all = ids(saved);
    all.retain(|other| *other != id);
    if voted {
        all.push(id);
    }
    all.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn saved_votes(window: &Window) -> String {
    storage(window)
        .and_then(|s| s.get_item(VOTED_IDS_KEY).ok().flatten())
        .unwrap_or_default()
}

pub fn has_voted(window: &Window, id: u32) -> bool {
    ids(&saved_votes(window)).contains(&id)
}

fn remember(window: &Window, id: u32, voted: bool) {
    if let Some(storage) = storage(window) {
        let _ = storage.set_item(VOTED_IDS_KEY, &marked(&saved_votes(window), id, voted));
    }
}

/// The answer's status and body, or `None` when there was none.
pub async fn call(window: &Window, method: &str, path: &str, body: &[(&str, JsValue)]) -> Option<(u16, JsValue)> {
    let init = RequestInit::new();
    init.set_method(method);
    init.set_cache(RequestCache::NoStore);
    if method != "GET" {
        let fields = Object::new();
        for (key, value) in body {
            Reflect::set(&fields, &(*key).into(), value).ok()?;
        }
        let headers = Headers::new().ok()?;
        headers.set("content-type", "application/json").ok()?;
        init.set_headers(&headers);
        init.set_body(&JSON::stringify(&fields).ok()?.into());
    }
    let asked = window.fetch_with_str_and_init(&format!("{API}{path}"), &init);
    let response: Response = JsFuture::from(asked).await.ok()?.dyn_into().ok()?;
    let text = JsFuture::from(response.text().ok()?).await.ok()?.as_string()?;
    Some((response.status(), JSON::parse(&text).unwrap_or(JsValue::NULL)))
}

fn number(value: &JsValue, key: &str) -> Option<u32> {
    Some(Reflect::get(value, &key.into()).ok()?.as_f64()? as u32)
}

fn read(value: &JsValue) -> Option<Answer> {
    let flag = |key: &str| Reflect::get(value, &key.into()).ok().and_then(|v| v.as_bool());
    Some(Answer {
        id: number(value, "id"),
        votes: number(value, "votes")?,
        voted: flag("voted")?,
        limited: flag("limited")?,
        listed: flag("listed").unwrap_or(false),
    })
}

/// Votes for a request, or takes the vote back.
pub async fn vote(window: &Window, request: u32, add: bool) -> Result<Answer, Refused> {
    let device = device(window).ok_or(NO_STORAGE)?;
    let method = if add { "POST" } else { "DELETE" };
    let body = [("request", request.into()), ("device", device.into())];
    let answer = match call(window, method, "vote", &body).await {
        Some((200, value)) => read(&value).ok_or(NOT_SAVED)?,
        _ => return Err(NOT_SAVED),
    };
    if answer.limited {
        return Err(LIMITED);
    }
    remember(window, request, answer.voted);
    Ok(answer)
}

fn refusal(status: u16, error: &str) -> Refused {
    match (status, error) {
        (422, _) => BAD_NAME,
        (409, _) => DECLINED,
        (_, "full") => FULL,
        _ => NOT_ASKED,
    }
}

/// Asks for a program, and says how that went.
pub async fn ask(window: &Window, name: &str) -> Result<(Answer, &'static str), Refused> {
    let device = device(window).ok_or(NO_STORAGE)?;
    let body = [("name", name.into()), ("device", device.into())];
    let answer = match call(window, "POST", "requests", &body).await {
        Some((200, value)) => read(&value).ok_or(NOT_ASKED)?,
        Some((status, value)) => {
            let error = Reflect::get(&value, &"error".into()).ok().and_then(|e| e.as_string());
            return Err(refusal(status, &error.unwrap_or_default()));
        }
        None => return Err(NOT_ASKED),
    };
    if answer.limited {
        return Err(LIMITED);
    }
    if let Some(id) = answer.id {
        remember(window, id, answer.voted);
    }
    Ok((answer, if answer.listed { ON_THE_LIST } else { THANKS }))
}

fn words(name: &str, votes: u32, voted: bool) -> (String, String) {
    let unit = if votes == 1 { "vote" } else { "votes" };
    if voted {
        (
            format!("✓ {votes}"),
            format!("Remove your vote for {name}, {votes} {unit}"),
        )
    } else {
        (format!("▲ {votes}"), format!("Vote for {name}, {votes} {unit}"))
    }
}

/// Runs `work` with `button` disabled, and gives it the focus back, which a
/// browser takes off a disabled button.
// EXTERNAL: A browser takes the focus off a button that is disabled.
pub async fn busy<T>(document: &Document, button: &HtmlButtonElement, work: impl Future<Output = T>) -> T {
    let focused = document.active_element().is_some_and(|a| a.is_same_node(Some(button)));
    button.set_disabled(true);
    let done = work.await;
    button.set_disabled(false);
    if focused {
        let _ = button.focus();
    }
    done
}

struct Row {
    id: u32,
    name: String,
    button: HtmlButtonElement,
    said: Element,
}

impl Row {
    fn new(document: &Document, button: HtmlButtonElement) -> Option<Self> {
        let said = document.create_element("span").ok()?;
        said.set_class_name("said");
        let _ = said.set_attribute("role", "status");
        button.parent_element()?.append_child(&said).ok()?;
        Some(Self {
            id: data(&button, "request")?.parse().ok()?,
            name: data(&button, "name")?,
            button,
            said,
        })
    }

    fn show(&self, votes: u32, voted: bool) {
        let (text, label) = words(&self.name, votes, voted);
        self.button.set_text_content(Some(&text));
        let _ = self.button.set_attribute("aria-label", &label);
        let _ = self.button.class_list().toggle_with_force("voted", voted);
    }
}

pub fn start(window: &Window, document: &Document) {
    let rows: Rc<Vec<Row>> = Rc::new(
        elements(document.query_selector_all("button.vote"))
            .into_iter()
            .filter_map(|button| Row::new(document, button))
            .collect(),
    );
    for i in 0..rows.len() {
        let row = &rows[i];
        let votes = data(&row.button, "votes").and_then(|n| n.parse().ok()).unwrap_or(0);
        row.show(votes, has_voted(window, row.id));
        row.button.set_hidden(false);
        if let Some(plain) = first::<HtmlElement>(document.query_selector(&format!("#request-{} .votes", row.id))) {
            plain.set_hidden(true);
        }
        let (window, document, rows) = (window.clone(), document.clone(), rows.clone());
        on(&row.button.clone(), "click", move |_| {
            let (window, document, rows) = (window.clone(), document.clone(), rows.clone());
            spawn_local(async move {
                let row = &rows[i];
                row.said.set_text_content(None);
                let add = !has_voted(&window, row.id);
                match busy(&document, &row.button, vote(&window, row.id, add)).await {
                    Ok(answer) => row.show(answer.votes, answer.voted),
                    Err(why) => row.said.set_text_content(Some(why)),
                }
            });
        });
    }
    let Some(form) = document
        .get_element_by_id("ask")
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    else {
        return;
    };
    form.set_hidden(false);
    listen_to_form(window, document, &form, &rows);
    refresh(window, &rows);
}

fn listen_to_form(window: &Window, document: &Document, form: &HtmlElement, rows: &Rc<Vec<Row>>) {
    let (Some(field), Some(button), Some(said)) = (
        first::<HtmlInputElement>(form.query_selector("input")),
        first::<HtmlButtonElement>(form.query_selector("button")),
        first::<Element>(form.query_selector("[role=status]")),
    ) else {
        return;
    };
    let (window, document, rows) = (window.clone(), document.clone(), rows.clone());
    on(form, "submit", move |e| {
        e.prevent_default();
        if button.disabled() {
            return;
        }
        let (window, document, rows) = (window.clone(), document.clone(), rows.clone());
        let (field, button, said) = (field.clone(), button.clone(), said.clone());
        spawn_local(async move {
            said.set_text_content(None);
            match busy(&document, &button, ask(&window, &field.value())).await {
                Ok((answer, thanks)) => {
                    field.set_value("");
                    said.set_text_content(Some(thanks));
                    if let Some(row) = rows.iter().find(|r| Some(r.id) == answer.id) {
                        row.show(answer.votes, answer.voted);
                    }
                }
                Err(why) => said.set_text_content(Some(why)),
            }
        });
    });
}

fn refresh(window: &Window, rows: &Rc<Vec<Row>>) {
    if rows.is_empty() {
        return;
    }
    let (window, rows) = (window.clone(), rows.clone());
    spawn_local(async move {
        let Some((200, answer)) = call(&window, "GET", "requests", &[]).await else {
            return;
        };
        let requests = Reflect::get(&answer, &"requests".into()).unwrap_or(JsValue::NULL);
        for request in js_sys::Array::from(&requests).iter() {
            let row = number(&request, "id").and_then(|id| rows.iter().find(|r| r.id == id));
            if let (Some(row), Some(votes)) = (row, number(&request, "votes"))
                && !row.button.disabled()
            {
                row.show(votes, has_voted(&window, row.id));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vote_button_says_what_pressing_it_does() {
        assert_eq!(
            words("Blender", 14, false),
            ("▲ 14".into(), "Vote for Blender, 14 votes".into())
        );
        assert_eq!(
            words("Blender", 15, true),
            ("✓ 15".into(), "Remove your vote for Blender, 15 votes".into())
        );
        assert_eq!(words("Blender", 1, false).1, "Vote for Blender, 1 vote");
    }

    #[test]
    fn remembers_each_vote_once() {
        assert_eq!(marked("", 3, true), "3");
        assert_eq!(marked("3", 14, true), "3,14");
        assert_eq!(marked("3,14", 3, true), "14,3");
        assert_eq!(marked("3,14", 3, false), "14");
        assert_eq!(marked("3,junk,", 5, false), "3");
    }

    #[test]
    fn says_why_a_request_was_not_saved() {
        assert_eq!(refusal(422, "bad name"), BAD_NAME);
        assert_eq!(refusal(409, "declined"), DECLINED);
        assert_eq!(refusal(503, "full"), FULL);
        assert_eq!(refusal(503, "unavailable"), NOT_ASKED);
        assert_eq!(refusal(429, "too many calls"), NOT_ASKED);
    }

    #[test]
    fn a_kept_id_must_be_a_uuid() {
        assert!(is_device("3f2b8c1e-9d47-4a6b-8e15-0c7d2f9a4b63"));
        assert!(!is_device("") && !is_device("me@example.com"));
    }
}
