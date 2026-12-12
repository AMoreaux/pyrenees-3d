//! « Heure du jour » (US-18): the pill left of the compass, its popover
//! (« Temps réel », the four presets, the hour slider), `?sun=`, and the
//! `window` hooks `pyren3dSetSun(mode, hour?)` and `pyren3dSunInfo()`.
//!
//! The sun maths, the presets and the labels live in `pyren3d_terrain::sun`.
//! The choice is not stored: every visit starts on « Temps réel ».

use std::cell::{Cell, RefCell};

use pyren3d_terrain::{parse_sun_hook, parse_sun_query, SunMode, SunPreset, DEFAULT_SUN_MODE};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent};

const KEYS: [&str; 5] = ["realtime", "matin", "midi", "apresmidi", "doree"];

thread_local! {
    static CURRENT: Cell<SunMode> = const { Cell::new(DEFAULT_SUN_MODE) };
    static REQUEST: Cell<Option<SunMode>> = const { Cell::new(None) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{}"));
    static PAINTED: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The choice asked for since the last frame, if any.
pub fn take_request() -> Option<SunMode> {
    REQUEST.with(Cell::take)
}

pub fn publish_info(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
}

fn apply(mode: SunMode) {
    CURRENT.with(|c| c.set(mode));
    REQUEST.with(|r| r.set(Some(mode)));
}

fn key_of(mode: SunMode) -> &'static str {
    match mode {
        SunMode::Hour(_) => "",
        other => other.key(),
    }
}

/// Hooks the pill, the popover, the slider and the `window` functions.
pub fn wire(document: &Document) {
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .and_then(|search| parse_sun_query(&search));
    apply(query.unwrap_or(DEFAULT_SUN_MODE));

    if let Some(pill) = document.get_element_by_id("sun-pill") {
        let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|_: web_sys::MouseEvent| {
            set_open(!is_open());
        });
        let _ = pill.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
    // US-33 (P1-6): « Temps réel » one click away from any preset or hour,
    // next to the pill (a real button, Tab and Enter / Space).
    if let Some(reset) = document.get_element_by_id("sun-realtime") {
        let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
            event.prevent_default();
            apply(SunMode::RealTime);
            set_open(false);
            focus("#sun-pill");
        });
        let _ = reset.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
    if let Some(group) = document.get_element_by_id("sun-modes") {
        let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
            let Some(button) = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-sun]").ok().flatten())
            else {
                return;
            };
            select_key(&button.get_attribute("data-sun").unwrap_or_default());
        });
        let _ = group.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
        let keys = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            let index = KEYS
                .iter()
                .position(|k| *k == key_of(CURRENT.with(Cell::get)))
                .unwrap_or(0);
            let next = match event.key().as_str() {
                "ArrowDown" | "ArrowRight" => (index + 1) % KEYS.len(),
                "ArrowUp" | "ArrowLeft" => (index + KEYS.len() - 1) % KEYS.len(),
                "Home" => 0,
                "End" => KEYS.len() - 1,
                _ => return,
            };
            // Keep the arrows from moving the camera.
            event.prevent_default();
            event.stop_propagation();
            select_key(KEYS[next]);
            focus(&format!("#sun-modes [data-sun=\"{}\"]", KEYS[next]));
        });
        let _ = group.add_event_listener_with_callback("keydown", keys.as_ref().unchecked_ref());
        keys.forget();
    }
    if let Some(input) = document
        .get_element_by_id("sun-range")
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
    {
        let change = Closure::<dyn FnMut(Event)>::new(|event: Event| {
            let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            if let Ok(hour) = input.value().parse::<f64>() {
                if let Some(mode) = parse_sun_hook("heure", Some(hour)) {
                    apply(mode);
                }
            }
        });
        let _ = input.add_event_listener_with_callback("input", change.as_ref().unchecked_ref());
        change.forget();
    }
    if let Some(root) = document.get_element_by_id("sun-time") {
        // Escape closes the popover before anything else.
        let keys = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            if event.key() == "Escape" && is_open() {
                event.prevent_default();
                event.stop_propagation();
                set_open(false);
                focus("#sun-pill");
            }
        });
        let _ = root.add_event_listener_with_callback("keydown", keys.as_ref().unchecked_ref());
        keys.forget();
    }
    // A press outside closes it.
    let outside = Closure::<dyn FnMut(Event)>::new(|event: Event| {
        if !is_open() {
            return;
        }
        let inside = event
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|el| el.closest("#sun-time").ok().flatten())
            .is_some();
        if !inside {
            set_open(false);
        }
    });
    let _ =
        document.add_event_listener_with_callback("pointerdown", outside.as_ref().unchecked_ref());
    outside.forget();

    let Some(window) = web_sys::window() else {
        return;
    };
    let set =
        Closure::<dyn FnMut(JsValue, JsValue) -> bool>::new(|mode: JsValue, hour: JsValue| {
            let Some(mode) = mode.as_string() else {
                return false;
            };
            match parse_sun_hook(&mode, hour.as_f64()) {
                Some(mode) => {
                    apply(mode);
                    true
                }
                None => false,
            }
        });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSetSun".into(), set.as_ref());
    set.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|j| j.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dSunInfo".into(), info.as_ref());
    info.forget();
}

fn select_key(key: &str) {
    let mode = match key {
        "realtime" => SunMode::RealTime,
        other => match SunPreset::from_key(other) {
            Some(p) => SunMode::Preset(p),
            None => return,
        },
    };
    apply(mode);
}

fn document() -> Option<Document> {
    web_sys::window()?.document()
}

fn focus(selector: &str) {
    if let Some(el) = document()
        .and_then(|d| d.query_selector(selector).ok().flatten())
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    {
        let _ = el.focus();
    }
}

fn is_open() -> bool {
    document()
        .and_then(|d| d.get_element_by_id("sun-popover"))
        .is_some_and(|el| !el.has_attribute("hidden"))
}

fn set_open(open: bool) {
    let Some(document) = document() else {
        return;
    };
    if let Some(el) = document.get_element_by_id("sun-popover") {
        if open {
            let _ = el.remove_attribute("hidden");
        } else {
            let _ = el.set_attribute("hidden", "");
        }
    }
    if let Some(pill) = document.get_element_by_id("sun-pill") {
        let _ = pill.set_attribute("aria-expanded", if open { "true" } else { "false" });
    }
}

/// Mirrors the mode into the pill and the popover. Cheap when nothing changed.
pub fn paint(mode: SunMode, label: &str, now_label: &str, slider_hour: f32, hour_label: &str) {
    let key = format!("{mode:?}|{label}|{now_label}|{slider_hour}");
    if PAINTED.with(|p| *p.borrow() == key) {
        return;
    }
    PAINTED.with(|p| *p.borrow_mut() = key);
    let Some(document) = document() else {
        return;
    };
    if let Some(el) = document.get_element_by_id("sun-label") {
        el.set_text_content(Some(label));
    }
    if let Some(el) = document.get_element_by_id("sun-now") {
        el.set_text_content(Some(now_label));
    }
    if let Some(el) = document.get_element_by_id("sun-hour") {
        el.set_text_content(Some(hour_label));
    }
    let active = key_of(mode);
    if let Ok(buttons) = document.query_selector_all("#sun-modes [data-sun]") {
        for i in 0..buttons.length() {
            let Some(el) = buttons.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                continue;
            };
            let on = el.get_attribute("data-sun").as_deref() == Some(active);
            let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
            let first =
                active.is_empty() && el.get_attribute("data-sun").as_deref() == Some(KEYS[0]);
            let _ = el.set_attribute("tabindex", if on || first { "0" } else { "-1" });
        }
    }
    if let Some(input) = document
        .get_element_by_id("sun-range")
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
    {
        let value = format!("{slider_hour}");
        let current = input.value().parse::<f32>().ok();
        if current != Some(slider_hour) {
            input.set_value(&value);
        }
        let _ = input.set_attribute("aria-valuetext", hour_label);
    }
    if let Some(root) = document.get_element_by_id("sun-time") {
        let _ = root.set_attribute("data-sun", if active.is_empty() { "heure" } else { active });
    }
    if let Some(reset) = document.get_element_by_id("sun-realtime") {
        if mode == SunMode::RealTime {
            let _ = reset.set_attribute("hidden", "");
        } else {
            let _ = reset.remove_attribute("hidden");
        }
    }
}
