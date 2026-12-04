//! « Habillage » (US-17): Photo / Mélange / Relief, the share slider,
//! `localStorage`, the PNOA and IGN France credits, and the `window` hooks
//! `pyren3dSetHabillage(mode, mix?)`, `pyren3dHabillage()` and
//! `pyren3dOrthoInfo()`.
//!
//! Parsing, storage format and the default live in `pyren3d_terrain::ortho`.
//! Changing the habillage only changes the photo weight in the shader; the
//! loaded tiles stay.

use std::cell::{Cell, RefCell};

use pyren3d_terrain::{
    initial_habillage, Habillage, ATTRIBUTION_IGN_FR, ATTRIBUTION_PNOA, DEFAULT_MIX_PERCENT,
    HABILLAGE_STORAGE_KEY,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent};

const MODES: [&str; 3] = ["photo", "mix", "relief"];

thread_local! {
    static CURRENT: Cell<Habillage> = const { Cell::new(pyren3d_terrain::DEFAULT_HABILLAGE) };
    /// Last « Mélange » share, kept while Photo or Relief is selected.
    static MIX: Cell<u8> = const { Cell::new(DEFAULT_MIX_PERCENT) };
    static REQUEST: Cell<Option<Habillage>> = const { Cell::new(None) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{}"));
    static CREDIT: Cell<Option<bool>> = const { Cell::new(None) };
    static FR_CREDIT: Cell<Option<bool>> = const { Cell::new(None) };
    static HALO: Cell<Option<bool>> = const { Cell::new(None) };
    static STACK_PX: Cell<i32> = const { Cell::new(0) };
}

/// What the browser remembers, raw.
pub fn read_stored() -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(HABILLAGE_STORAGE_KEY)
        .ok()?
}

fn write_stored(h: Habillage) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(HABILLAGE_STORAGE_KEY, &h.stored_value());
    }
}

/// The choice asked for since the last frame, if any.
pub fn take_request() -> Option<Habillage> {
    REQUEST.with(Cell::take)
}

pub fn current() -> Habillage {
    CURRENT.with(Cell::get)
}

pub fn publish_info(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
}

fn apply(h: Habillage) {
    CURRENT.with(|c| c.set(h));
    if let Habillage::Mix(p) = h {
        MIX.with(|m| m.set(p));
    }
    REQUEST.with(|r| r.set(Some(h)));
    write_stored(h);
    paint(h);
}

/// Hooks the segmented control, the slider, and the `window` functions.
pub fn wire(document: &Document) {
    let h = initial_habillage(read_stored().as_deref());
    CURRENT.with(|c| c.set(h));
    if let Habillage::Mix(p) = h {
        MIX.with(|m| m.set(p));
    }
    paint(h);
    if let Some(group) = document.get_element_by_id("habillage-modes") {
        let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
            let Some(button) = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-mode]").ok().flatten())
            else {
                return;
            };
            let mode = button.get_attribute("data-mode").unwrap_or_default();
            select_mode(&mode);
            // A mouse click should not keep the keyboard (arrows fly).
            if event.detail() > 0 {
                if let Some(html) = button.dyn_ref::<HtmlElement>() {
                    let _ = html.blur();
                }
            }
        });
        let _ = group.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
        let keys = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            let index = MODES
                .iter()
                .position(|m| *m == current().mode())
                .unwrap_or(0);
            let next = match event.key().as_str() {
                "ArrowRight" | "ArrowDown" => (index + 1) % MODES.len(),
                "ArrowLeft" | "ArrowUp" => (index + MODES.len() - 1) % MODES.len(),
                "Home" => 0,
                "End" => MODES.len() - 1,
                " " | "Enter" => index,
                _ => return,
            };
            // Keep the arrows from flying the camera.
            event.prevent_default();
            event.stop_propagation();
            select_mode(MODES[next]);
            focus_mode(MODES[next]);
        });
        let _ = group.add_event_listener_with_callback("keydown", keys.as_ref().unchecked_ref());
        keys.forget();
    }
    if let Some(input) = range(document) {
        let change = Closure::<dyn FnMut(Event)>::new(|event: Event| {
            let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            if let Ok(value) = input.value().parse::<f64>() {
                apply(Habillage::Mix(value.round().clamp(0.0, 100.0) as u8));
            }
        });
        let _ = input.add_event_listener_with_callback("input", change.as_ref().unchecked_ref());
        change.forget();
        let release = Closure::<dyn FnMut(Event)>::new(|event: Event| {
            if let Some(html) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlElement>().ok())
            {
                let _ = html.blur();
            }
        });
        let _ = input.add_event_listener_with_callback("change", release.as_ref().unchecked_ref());
        release.forget();
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let set = Closure::<dyn FnMut(JsValue, JsValue) -> bool>::new(|mode: JsValue, mix: JsValue| {
        let Some(mode) = mode.as_string() else {
            return false;
        };
        match Habillage::from_hook(&mode, mix.as_f64()) {
            Some(h) => {
                apply(h);
                true
            }
            None => false,
        }
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSetHabillage".into(), set.as_ref());
    set.forget();
    let get = Closure::<dyn FnMut() -> String>::new(|| current().stored_value());
    let _ = js_sys::Reflect::set(&window, &"pyren3dHabillage".into(), get.as_ref());
    get.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|j| j.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dOrthoInfo".into(), info.as_ref());
    info.forget();
}

fn select_mode(mode: &str) {
    let h = match mode {
        "photo" => Habillage::Photo,
        "relief" => Habillage::Relief,
        "mix" => Habillage::Mix(MIX.with(Cell::get)),
        _ => return,
    };
    if h != current() {
        apply(h);
    }
}

fn focus_mode(mode: &str) {
    if let Some(button) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| {
            d.query_selector(&format!("#habillage-modes [data-mode=\"{mode}\"]"))
                .ok()
                .flatten()
        })
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn range(document: &Document) -> Option<HtmlInputElement> {
    document
        .get_element_by_id("habillage-range")?
        .dyn_into::<HtmlInputElement>()
        .ok()
}

fn label(h: Habillage) -> String {
    match h {
        Habillage::Photo => "Photo".into(),
        Habillage::Relief => "Relief".into(),
        Habillage::Mix(p) => format!("Mélange · {p} %"),
    }
}

/// Mirrors the choice into the control (radio states, roving tab stop,
/// slider and its visibility).
fn paint(h: Habillage) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let Ok(buttons) = document.query_selector_all("#habillage-modes [data-mode]") {
        for i in 0..buttons.length() {
            let Some(el) = buttons.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                continue;
            };
            let on = el.get_attribute("data-mode").as_deref() == Some(h.mode());
            let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
            let _ = el.set_attribute("tabindex", if on { "0" } else { "-1" });
        }
    }
    if let Some(el) = document.get_element_by_id("habillage-value") {
        el.set_text_content(Some(&label(h)));
    }
    if let Some(el) = document.get_element_by_id("habillage-mix") {
        set_hidden(&el, !matches!(h, Habillage::Mix(_)));
    }
    if let (Some(input), Habillage::Mix(p)) = (range(&document), h) {
        if input.value() != p.to_string() {
            input.set_value(&p.to_string());
        }
        let _ = input.set_attribute("aria-valuetext", &format!("{p} % photo"));
    }
}

/// Shows the PNOA credit while a photo contributes to the image.
pub fn sync_credit(visible: bool) {
    if CREDIT.with(Cell::get) == Some(visible) {
        return;
    }
    let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("credit-pnoa"))
    else {
        return;
    };
    CREDIT.with(|c| c.set(Some(visible)));
    if el.text_content().as_deref() != Some(ATTRIBUTION_PNOA) {
        el.set_text_content(Some(ATTRIBUTION_PNOA));
    }
    set_hidden(&el, !visible);
}

/// Shows the IGN France credit while a French photo contributes (US-17b).
pub fn sync_french_credit(visible: bool) {
    if FR_CREDIT.with(Cell::get) == Some(visible) {
        return;
    }
    let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("credit-ign-fr"))
    else {
        return;
    };
    FR_CREDIT.with(|c| c.set(Some(visible)));
    if el.text_content().as_deref() != Some(ATTRIBUTION_IGN_FR) {
        el.set_text_content(Some(ATTRIBUTION_IGN_FR));
    }
    set_hidden(&el, !visible);
}

/// Labels over photos take the 4 px halo (`#labels.is-ortho`); over the
/// relief they keep the 3 px one. Leaders get a thin dark edge too.
pub fn sync_halo(on: bool) {
    if HALO.with(Cell::get) == Some(on) {
        return;
    }
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    HALO.with(|c| c.set(Some(on)));
    for id in ["labels", "leaders"] {
        if let Some(el) = document.get_element_by_id(id) {
            let _ = el.class_list().toggle_with_force("is-ortho", on);
        }
    }
}

/// Keeps « Habillage » 8 px above « Détail du relief », whose height
/// changes with its note.
pub fn sync_stack() {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Some(relief) = document
        .get_element_by_id("relief-detail")
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    else {
        return;
    };
    let height = relief.offset_height();
    // Hidden (narrow screens): the panel is hidden as well.
    if height <= 0 || STACK_PX.with(Cell::get) == height {
        return;
    }
    let Some(panel) = document.get_element_by_id("habillage") else {
        return;
    };
    STACK_PX.with(|c| c.set(height));
    let _ = panel.set_attribute("style", &format!("--hb-relief-h: {height}px"));
}

fn set_hidden(el: &Element, hidden: bool) {
    if hidden {
        let _ = el.set_attribute("hidden", "");
    } else {
        let _ = el.remove_attribute("hidden");
    }
}
