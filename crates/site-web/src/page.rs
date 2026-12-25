use std::cell::Cell;
use std::rc::Rc;

use js_sys::{Array, Date, Function, Intl, Object, Promise, Reflect};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AddEventListenerOptions, Document, Element, HtmlElement, HtmlInputElement, HtmlTimeElement, Navigator, Window,
};

use crate::dom::{data, elements, first, js_round, on};

pub fn system_of(navigator: &Navigator) -> &'static str {
    system(
        &navigator.user_agent().unwrap_or_default(),
        navigator.max_touch_points(),
    )
}

fn system(user_agent: &str, touch_points: i32) -> &'static str {
    let has = |s: &str| user_agent.contains(s);
    // EXTERNAL: Browsers on iPad run WebKit, can send the user agent of a Mac and report 5 touch points.
    // EXTERNAL: On a Mac with a touch screen Chrome and Firefox report touch points too, and WebKit reports 0.
    let mac_only_browser = has("Chrome/") || has("Firefox/");
    let ipad_as_mac = has("Macintosh") && touch_points > 1 && !mac_only_browser;
    if has("Android") || has("iPhone") || has("iPad") || ipad_as_mac {
        ""
    } else if has("Windows") {
        "windows"
    } else if has("Mac") {
        "macos"
    } else {
        "linux"
    }
}

pub fn pick_system(document: &Document, system: &str) {
    if let Some(input) = document
        .get_element_by_id(&format!("get-{system}"))
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
    {
        input.set_checked(true);
    }
}

pub fn lift_header(window: &Window, document: &Document) {
    let Some(header) = first::<HtmlElement>(document.query_selector(".top")) else {
        return;
    };
    let frame = Rc::new(Cell::new(0));
    let lift = {
        let (window, frame) = (window.clone(), frame.clone());
        move || {
            frame.set(0);
            let lift = (window.scroll_y().unwrap_or(0.0) / 120.0).clamp(0.0, 1.0);
            let _ = header.style().set_property("--lift", &format!("{lift:.3}"));
            let _ = header.toggle_attribute_with_force("data-at-top", lift == 0.0);
        }
    };
    lift();
    let next = Closure::<dyn FnMut()>::new(lift);
    let next: Function = next.into_js_value().unchecked_into();
    let on_scroll = {
        let window = window.clone();
        Closure::<dyn FnMut()>::new(move || {
            if frame.get() == 0 {
                frame.set(window.request_animation_frame(&next).unwrap_or(0));
            }
        })
    };
    let options = AddEventListenerOptions::new();
    options.set_passive(true);
    let _ = window.add_event_listener_with_callback_and_add_event_listener_options(
        "scroll",
        on_scroll.as_ref().unchecked_ref(),
        &options,
    );
    on_scroll.forget();
}

pub fn relative_dates(document: &Document) {
    let times: Vec<HtmlTimeElement> = elements(document.query_selector_all("time[data-rel]"));
    if times.is_empty() {
        return;
    }
    let options = Object::new();
    let _ = Reflect::set(&options, &"numeric".into(), &"auto".into());
    let format = Intl::RelativeTimeFormat::new(&Array::of1(&"en".into()), &options);
    for time in times {
        let days = js_round((Date::parse(&time.date_time()) - Date::now()) / 86_400_000.0);
        if days.is_nan() || days > 0.0 {
            continue;
        }
        time.set_title(&time.text_content().unwrap_or_default());
        let (value, unit) = ago(days);
        time.set_text_content(Some(&String::from(format.format(value, unit))));
    }
}

fn ago(days: f64) -> (f64, &'static str) {
    if days > -30.0 {
        (days, "day")
    } else if days > -365.0 {
        (js_round(days / 30.4), "month")
    } else {
        (js_round(days / 365.0), "year")
    }
}

pub fn downloads(window: &Window, document: &Document, system: &'static str) {
    let all: Vec<HtmlElement> = elements(document.query_selector_all(".downloads [data-os]"));
    let Some(holder) = first::<Element>(document.query_selector(".downloads")) else {
        return;
    };
    if all.is_empty() {
        return;
    }
    let (navigator, document) = (window.navigator(), document.clone());
    spawn_local(async move {
        // EXTERNAL: Safari and Firefox do not tell a page which processor a Mac has, and most Macs sold since 2020 are ARM.
        let usual = if system == "macos" { "arm" } else { "x86" };
        let arch = architecture(&navigator).await.unwrap_or_else(|| usual.to_owned());
        show_download(&document, &holder, &all, system, &arch);
    });
}

async fn architecture(navigator: &Navigator) -> Option<String> {
    let data = Reflect::get(navigator, &"userAgentData".into()).ok()?;
    let ask: Function = Reflect::get(&data, &"getHighEntropyValues".into())
        .ok()?
        .dyn_into()
        .ok()?;
    let answer: Promise = ask
        .call1(&data, &Array::of1(&"architecture".into()))
        .ok()?
        .dyn_into()
        .ok()?;
    let info = JsFuture::from(answer).await.ok()?;
    Reflect::get(&info, &"architecture".into())
        .ok()?
        .as_string()
        .filter(|a| !a.is_empty())
}

fn show_download(document: &Document, holder: &Element, all: &[HtmlElement], system: &str, arch: &str) {
    let os = |a: &HtmlElement| data(a, "os");
    let here: Vec<usize> = (0..all.len())
        .filter(|&i| os(&all[i]).as_deref() == Some(system))
        .collect();
    let mine = here
        .iter()
        .copied()
        .find(|&i| data(&all[i], "arch").as_deref() == Some(arch))
        .or_else(|| here.first().copied());
    let Ok(others) = document.create_element("p") else {
        return;
    };
    others.set_class_name("others");
    let _ = others.append_with_str_1(if mine.is_some() {
        "Other computers: "
    } else {
        "Download for: "
    });
    for (i, a) in all.iter().enumerate() {
        if Some(i) == mine {
            continue;
        }
        a.set_class_name("");
        let text = a.text_content().unwrap_or_default().replacen("Download for ", "", 1);
        a.set_text_content(Some(&text));
        let _ = others.append_with_node_1(a);
        let _ = others.append_with_str_1(" ");
    }
    if let Some(mine) = mine.map(|i| &all[i]) {
        let _ = mine.class_list().add_1("big");
        holder.replace_children_with_node_1(mine);
    } else {
        holder.replace_children_with_node_0();
        if let Some(missing) = document
            .get_element_by_id("unavailable")
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            missing.set_hidden(false);
            if system.is_empty() {
                missing.set_text_content(Some("Open this page on your computer to download."));
            }
        }
    }
    if others.query_selector("a").ok().flatten().is_some() {
        let _ = holder.after_with_node_1(&others);
    }
    let steps: Vec<HtmlElement> = elements(document.query_selector_all(".steps [data-os], .portable[data-os]"));
    if steps.iter().any(|s| os(s).as_deref() == Some(system)) {
        for s in &steps {
            s.set_hidden(os(s).as_deref() != Some(system));
        }
    }
}

pub fn thanks(document: &Document) {
    let Some(thanks) = document
        .get_element_by_id("thanks")
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    else {
        return;
    };
    let Some(main) = first::<Element>(document.query_selector("main")) else {
        return;
    };
    on(&main, "click", move |e| {
        let link = e
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|t| t.closest(".downloads a, .others a, .portable a").ok().flatten());
        let href = link.and_then(|l| Reflect::get(&l, &"href".into()).ok()?.as_string());
        if href.is_some_and(|h| h.contains("/releases/download/")) {
            thanks.set_hidden(false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_system_like_the_app() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36";
        let windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)";
        let android = "Mozilla/5.0 (Linux; Android 14; Pixel 8)";
        let linux = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36";
        assert_eq!(system(mac, 0), "macos");
        assert_eq!(system(mac, 5), "", "an iPad");
        assert_eq!(system(windows, 10), "windows");
        assert_eq!(system(iphone, 5), "");
        assert_eq!(system(android, 5), "");
        assert_eq!(system(linux, 0), "linux");
    }

    #[test]
    fn an_ipad_that_says_it_is_a_mac_gets_no_mac_download() {
        let webkit = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
        let safari = format!("{webkit} Version/26.4 Safari/605.1.15");
        let chrome = format!("{webkit} CriOS/145 Version/11.1.1 Safari/605.1.15");
        let firefox = format!("{webkit} FxiOS/162.0 Version/18.6 Safari/605.1.15");
        assert_eq!(system(&safari, 5), "");
        assert_eq!(system(&chrome, 5), "");
        assert_eq!(system(&firefox, 5), "");
    }

    #[test]
    fn a_mac_with_a_touch_screen_keeps_its_download() {
        let safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.4 Safari/605.1.15";
        let chrome = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.0.0 Safari/537.36";
        let firefox = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:164.0) Gecko/20100101 Firefox/164.0";
        assert_eq!(system(safari, 0), "macos");
        assert_eq!(system(chrome, 16), "macos");
        assert_eq!(system(firefox, 5), "macos");
    }

    #[test]
    fn says_days_then_months_then_years() {
        assert_eq!(ago(0.0), (0.0, "day"));
        assert_eq!(ago(-29.0), (-29.0, "day"));
        assert_eq!(ago(-30.0), (-1.0, "month"));
        assert_eq!(ago(-364.0), (-12.0, "month"));
        assert_eq!(ago(-365.0), (-1.0, "year"));
        assert_eq!(ago(-912.0), (-2.0, "year"));
    }
}
