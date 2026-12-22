mod copy;
mod dom;
mod page;
mod theme;
mod votes;

#[cfg(feature = "search")]
mod catalog;
#[cfg(feature = "search")]
pub mod search;
#[cfg(feature = "search")]
mod wanted;

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    // EXTERNAL: Node has no window.
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let system = page::system(&window.navigator().user_agent().unwrap_or_default());
    theme::start(&window, &document);
    page::pick_system(&document, system);
    #[cfg(feature = "search")]
    catalog::start(&window, &document, system);
    page::lift_header(&window, &document);
    page::relative_dates(&document);
    page::downloads(&window, &document, system);
    page::thanks(&document);
    copy::start(&window, &document);
    votes::start(&window, &document);
}
