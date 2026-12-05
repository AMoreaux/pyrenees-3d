//! Page side of « Végétation et rochers » (US-21): the switch and the
//! density control in the « Habillage » panel, `localStorage`
//! (`pyrenees3d.vegetation`, `pyrenees3d.vegetation.densite`), the 2 s
//! announcement of the V key when the panel is not on screen, the
//! « Simplifié automatiquement » note, and the `window` hooks
//! `pyren3dSetVegetation(on, densite?)` and `pyren3dVegetationInfo()`.
//!
//! Like `trails`, it never touches the app state: the frame loop reads
//! [`current`] and publishes its JSON with [`publish_info`].

use std::cell::{Cell, RefCell};

use pyren3d_terrain::vegetation::spec::{
    ANNOUNCE_MS, VEGETATION_DENSITY_STORAGE_KEY, VEGETATION_STORAGE_KEY,
};
use pyren3d_terrain::vegetation::{announcement, Density, VegetationSettings};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement, KeyboardEvent, MouseEvent};

thread_local! {
    static SETTINGS: Cell<VegetationSettings> = Cell::new(VegetationSettings::default());
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{\"enabled\":true}"));
    static NOTE: Cell<Option<bool>> = const { Cell::new(None) };
    /// Generation of the last announcement, so an older timer does not hide
    /// a newer one.
    static ANNOUNCE_GEN: Cell<u32> = const { Cell::new(0) };
}

pub fn current() -> VegetationSettings {
    SETTINGS.with(Cell::get)
}

pub fn publish_info(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn apply(settings: VegetationSettings) {
    SETTINGS.with(|c| c.set(settings));
    if let Some(storage) = storage() {
        let _ = storage.set_item(VEGETATION_STORAGE_KEY, settings.stored_enabled());
        let _ = storage.set_item(VEGETATION_DENSITY_STORAGE_KEY, settings.density.key());
    }
    paint(settings);
}

/// The V key: on ↔ off, with the announcement when the panel is hidden.
pub fn toggle_from_key() {
    let mut s = current();
    s.enabled = !s.enabled;
    apply(s);
    if !panel_on_screen() {
        announce(announcement(s.enabled));
    }
}

fn element(id: &str) -> Option<Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

fn panel_on_screen() -> bool {
    element("habillage")
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        .is_some_and(|el| el.offset_height() > 0)
}

fn set_hidden(el: &Element, hidden: bool) {
    if hidden && !el.has_attribute("hidden") {
        let _ = el.set_attribute("hidden", "");
    } else if !hidden && el.has_attribute("hidden") {
        let _ = el.remove_attribute("hidden");
    }
}

/// Shows `text` under the pill position for 2 s.
fn announce(text: &str) {
    let Some(el) = element("veg-announce") else {
        return;
    };
    el.set_text_content(Some(text));
    set_hidden(&el, false);
    let generation = ANNOUNCE_GEN.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    let hide = Closure::once_into_js(move || {
        if ANNOUNCE_GEN.with(Cell::get) == generation {
            if let Some(el) = element("veg-announce") {
                set_hidden(&el, true);
            }
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            hide.unchecked_ref(),
            ANNOUNCE_MS as i32,
        );
    }
}

/// Mirrors the settings into the switch and the density control.
fn paint(s: VegetationSettings) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let Some(toggle) = document.get_element_by_id("veg-toggle") {
        let _ = toggle.set_attribute("aria-checked", if s.enabled { "true" } else { "false" });
    }
    if let Some(group) = document.get_element_by_id("veg-density") {
        let _ = group.set_attribute("aria-disabled", if s.enabled { "false" } else { "true" });
    }
    if let Ok(buttons) = document.query_selector_all("#veg-density [data-density]") {
        for i in 0..buttons.length() {
            let Some(el) = buttons.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                continue;
            };
            let on = el.get_attribute("data-density").as_deref() == Some(s.density.key());
            let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
            let _ = el.set_attribute("tabindex", if on { "0" } else { "-1" });
        }
    }
}

/// The « Simplifié automatiquement pour garder la fluidité » line.
pub fn paint_note(simplified: bool) {
    if NOTE.with(Cell::get) == Some(simplified) {
        return;
    }
    NOTE.with(|c| c.set(Some(simplified)));
    if let Some(el) = element("veg-note") {
        set_hidden(&el, !simplified);
    }
}

fn blur_after_click(event: &MouseEvent) {
    if event.detail() > 0 {
        if let Some(html) = event
            .target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|el| el.closest("button").ok().flatten())
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let _ = html.blur();
        }
    }
}

fn set_density(density: Density) {
    let mut s = current();
    s.density = density;
    apply(s);
}

/// Reads the stored choice and hooks the controls and the `window` hooks.
pub fn wire(document: &Document) {
    let stored = storage();
    let read = |key: &str| stored.as_ref().and_then(|s| s.get_item(key).ok().flatten());
    let settings = VegetationSettings::from_stored(
        read(VEGETATION_STORAGE_KEY).as_deref(),
        read(VEGETATION_DENSITY_STORAGE_KEY).as_deref(),
    );
    SETTINGS.with(|c| c.set(settings));
    paint(settings);
    if let Some(toggle) = document.get_element_by_id("veg-toggle") {
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            event.prevent_default();
            let mut s = current();
            s.enabled = !s.enabled;
            apply(s);
            blur_after_click(&event);
        });
        let _ = toggle.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
    if let Some(group) = document.get_element_by_id("veg-density") {
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            let Some(button) = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-density]").ok().flatten())
            else {
                return;
            };
            if let Some(d) = button
                .get_attribute("data-density")
                .as_deref()
                .and_then(Density::parse)
            {
                set_density(d);
            }
            blur_after_click(&event);
        });
        let _ = group.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
        let keys = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            let all = Density::ALL;
            let index = all
                .iter()
                .position(|d| *d == current().density)
                .unwrap_or(2);
            let next = match event.key().as_str() {
                "ArrowRight" | "ArrowDown" => (index + 1) % all.len(),
                "ArrowLeft" | "ArrowUp" => (index + all.len() - 1) % all.len(),
                "Home" => 0,
                "End" => all.len() - 1,
                " " | "Enter" => index,
                _ => return,
            };
            // Keep the arrows from moving the camera.
            event.prevent_default();
            event.stop_propagation();
            set_density(all[next]);
            if let Some(button) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| {
                    d.query_selector(&format!(
                        "#veg-density [data-density=\"{}\"]",
                        all[next].key()
                    ))
                    .ok()
                    .flatten()
                })
                .and_then(|el| el.dyn_into::<HtmlElement>().ok())
            {
                let _ = button.focus();
            }
        });
        let _ = group.add_event_listener_with_callback("keydown", keys.as_ref().unchecked_ref());
        keys.forget();
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let set =
        Closure::<dyn FnMut(JsValue, JsValue) -> bool>::new(|on: JsValue, density: JsValue| {
            let mut s = current();
            if let Some(on) = on.as_bool() {
                s.enabled = on;
            } else if !on.is_undefined() && !on.is_null() {
                return false;
            }
            if let Some(text) = density.as_string() {
                match Density::parse(&text) {
                    Some(d) => s.density = d,
                    None => return false,
                }
            }
            apply(s);
            true
        });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSetVegetation".into(), set.as_ref());
    set.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|j| j.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dVegetationInfo".into(), info.as_ref());
    info.forget();
}
