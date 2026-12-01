//! « Détail du relief » (US-15): the slider, `localStorage`, the WebGL
//! renderer probe, the CNIG credit, and the `window` hooks used for screenshots.
//!
//! What each step means, which default a GPU gets, and what is remembered is
//! decided in `pyren3d_terrain::relief`. This file only touches the page.

use std::cell::{Cell, RefCell};

use pyren3d_terrain::{relief_detail, stored_value, RELIEF_LEVELS, RELIEF_STORAGE_KEY};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Event, HtmlElement, HtmlInputElement};

thread_local! {
    /// A step asked for by the slider or by the `window` hook, and whether the
    /// user made the choice (so it is remembered).
    static REQUEST: Cell<Option<u8>> = const { Cell::new(None) };
    static CURRENT: Cell<u8> = const { Cell::new(1) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{}"));
    static PAINTED: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The step asked for since the last frame, if any.
pub fn take_request() -> Option<u8> {
    REQUEST.with(Cell::take)
}

/// What the browser remembers, raw.
pub fn read_stored() -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(RELIEF_STORAGE_KEY)
        .ok()?
}

pub fn write_stored(level: u8) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(RELIEF_STORAGE_KEY, &stored_value(level));
    }
}

/// The unmasked WebGL renderer string, or an empty one when the browser hides
/// it. A throw-away canvas keeps the main context untouched.
pub fn probe_renderer() -> String {
    let probe = || -> Option<String> {
        let document = web_sys::window()?.document()?;
        let canvas = document
            .create_element("canvas")
            .ok()?
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .ok()?;
        let context = canvas.get_context("webgl2").ok()??;
        let call = |name: &str, arg: &JsValue| -> Option<JsValue> {
            let function = js_sys::Reflect::get(&context, &name.into())
                .ok()?
                .dyn_into::<js_sys::Function>()
                .ok()?;
            function.call1(&context, arg).ok()
        };
        let extension = call("getExtension", &"WEBGL_debug_renderer_info".into())?;
        // UNMASKED_RENDERER_WEBGL, else RENDERER.
        let parameter = if extension.is_object() {
            js_sys::Reflect::get(&extension, &"UNMASKED_RENDERER_WEBGL".into())
                .ok()
                .unwrap_or_else(|| JsValue::from_f64(f64::from(0x9246)))
        } else {
            JsValue::from_f64(f64::from(0x1F01))
        };
        call("getParameter", &parameter)?.as_string()
    };
    probe().unwrap_or_default()
}

/// Hooks the slider and `window.pyren3dSetReliefDetail(level)`.
pub fn wire(document: &Document, level: u8) {
    publish_level(level);
    if let Some(input) = range(document) {
        let change = Closure::<dyn FnMut(Event)>::new(|event: Event| {
            let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            if let Ok(index) = input.value().parse::<u8>() {
                REQUEST.with(|cell| cell.set(Some(index.min(RELIEF_LEVELS.len() as u8 - 1))));
            }
        });
        let _ = input.add_event_listener_with_callback("input", change.as_ref().unchecked_ref());
        change.forget();
        // A mouse click should not leave focus on the slider.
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
    let set = Closure::<dyn FnMut(f64)>::new(|value: f64| {
        if value.is_finite() {
            let index = value.round().clamp(0.0, (RELIEF_LEVELS.len() - 1) as f64) as u8;
            REQUEST.with(|cell| cell.set(Some(index)));
        }
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSetReliefDetail".into(), set.as_ref());
    set.forget();
    let get = Closure::<dyn FnMut() -> u8>::new(|| CURRENT.with(Cell::get));
    let _ = js_sys::Reflect::set(&window, &"pyren3dReliefDetail".into(), get.as_ref());
    get.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|j| j.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dReliefInfo".into(), info.as_ref());
    info.forget();
}

fn range(document: &Document) -> Option<HtmlInputElement> {
    document
        .get_element_by_id("relief-range")?
        .dyn_into::<HtmlInputElement>()
        .ok()
}

pub fn publish_level(level: u8) {
    CURRENT.with(|cell| cell.set(level));
}

pub fn publish_info(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
}

/// Mirrors the step into the slider, its label and its note, only on change.
pub fn sync(level: u8, auto: bool, has_fine: bool, note: Option<&str>) {
    let signature = format!("{level}|{auto}|{has_fine}|{note:?}");
    let changed = PAINTED.with(|slot| {
        let mut slot = slot.borrow_mut();
        if *slot == signature {
            false
        } else {
            *slot = signature;
            true
        }
    });
    if !changed {
        return;
    }
    publish_level(level);
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let step = relief_detail(level);
    if let Some(input) = range(&document) {
        if input.value() != level.to_string() {
            input.set_value(&level.to_string());
        }
        let _ = input.set_attribute("aria-valuetext", step.label);
    }
    let text = |id: &str, value: &str| {
        if let Some(el) = document.get_element_by_id(id) {
            el.set_text_content(Some(value));
        }
    };
    let label = if auto {
        format!("{} · auto", step.label)
    } else {
        step.label.to_string()
    };
    text("relief-label", &label);
    let default_note = if !has_fine {
        "Pas de MNT 5 m dans ces tuiles"
    } else if step.max_level > 4 {
        "MNT 5 m de l’IGN près de la caméra"
    } else {
        ""
    };
    text("relief-note", note.unwrap_or(default_note));
}

/// Shows or hides the CNIG credit. `text` comes from `index.json`.
pub fn sync_credit(visible: bool, text: &str) {
    let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("credit-mdt05"))
    else {
        return;
    };
    if el.text_content().as_deref() != Some(text) {
        el.set_text_content(Some(text));
    }
    set_hidden(&el, !visible);
}

fn set_hidden(el: &Element, hidden: bool) {
    if hidden {
        let _ = el.set_attribute("hidden", "");
    } else {
        let _ = el.remove_attribute("hidden");
    }
}
