//! « Multijoueur simple » (US-24) in the page: the « En ligne » pill and
//! panel, the player markers, the bridge to `multiplayer.js`
//! (`window.pyren3dMultiplayer`), the stored settings and the `window`
//! hooks `pyren3dMultiplayerInfo()` and `pyren3dMultiplayerSet({...})`.
//!
//! Like `trail_mode`, this module never touches the app state: it queues
//! what the page asks and what the transport says; the frame loop
//! (`app_multiplayer.rs`) decides and paints through the functions below.

use std::cell::RefCell;

use pyren3d_terrain::multiplayer::ui::{
    FIRST_RUN_KEY, INVISIBLE_KEY, VISITOR_ID_KEY, VISITOR_JOINED_KEY,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, KeyboardEvent, MouseEvent};

/// What the page asks.
#[derive(Clone, Debug, PartialEq)]
pub enum MpAction {
    TogglePanel,
    ClosePanel,
    /// « Rejoindre » (visitor).
    Join,
    ToggleInvisible,
    Select(Option<String>),
    /// Double-click or Enter on a row or a marker.
    Fly(String),
    /// `pyren3dMultiplayerSet` (JSON text).
    Debug(String),
}

thread_local! {
    static ACTIONS: RefCell<Vec<MpAction>> = const { RefCell::new(Vec::new()) };
    static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static INFO: RefCell<String> = RefCell::new(String::from("{\"joined\":false}"));
    static PANEL_SIG: RefCell<String> = const { RefCell::new(String::new()) };
    static PILL: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn push(action: MpAction) {
    ACTIONS.with(|q| q.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<MpAction> {
    ACTIONS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// Transport events (JSON text), oldest first.
pub fn take_events() -> Vec<String> {
    EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

pub fn publish_info(json: String) {
    INFO.with(|i| *i.borrow_mut() = json);
}

fn window() -> Option<web_sys::Window> {
    web_sys::window()
}

fn document() -> Option<web_sys::Document> {
    window()?.document()
}

fn element(id: &str) -> Option<Element> {
    document()?.get_element_by_id(id)
}

fn local() -> Option<web_sys::Storage> {
    window()?.local_storage().ok()?
}

fn session() -> Option<web_sys::Storage> {
    window()?.session_storage().ok()?
}

// --- settings ----------------------------------------------------------

/// « Rester invisible », read before any connection (default visible).
pub fn stored_invisible() -> bool {
    local()
        .and_then(|s| s.get_item(INVISIBLE_KEY).ok().flatten())
        .is_some_and(|v| v == "1")
}

pub fn store_invisible(on: bool) {
    if let Some(s) = local() {
        let _ = if on {
            s.set_item(INVISIBLE_KEY, "1")
        } else {
            s.remove_item(INVISIBLE_KEY)
        };
    }
}

/// The first-run pill was shown (once per browser).
pub fn first_run_seen() -> bool {
    local()
        .and_then(|s| s.get_item(FIRST_RUN_KEY).ok().flatten())
        .is_some()
}

pub fn mark_first_run_seen() {
    if let Some(s) = local() {
        let _ = s.set_item(FIRST_RUN_KEY, "1");
    }
}

/// This tab's visitor id (`sessionStorage`), drawn once per tab.
pub fn visitor_id() -> String {
    if let Some(id) = session()
        .and_then(|s| s.get_item(VISITOR_ID_KEY).ok().flatten())
        .filter(|id| pyren3d_terrain::multiplayer::packet::valid_id(id))
    {
        return id;
    }
    let mut bytes = [0u8; 16];
    for b in &mut bytes {
        *b = (js_sys::Math::random() * 256.0).floor() as u8;
    }
    let id = pyren3d_terrain::multiplayer::uuid_v4(bytes);
    if let Some(s) = session() {
        let _ = s.set_item(VISITOR_ID_KEY, &id);
    }
    id
}

/// The visitor pressed « Rejoindre » in this tab.
pub fn visitor_joined() -> bool {
    session()
        .and_then(|s| s.get_item(VISITOR_JOINED_KEY).ok().flatten())
        .is_some()
}

pub fn set_visitor_joined() {
    if let Some(s) = session() {
        let _ = s.set_item(VISITOR_JOINED_KEY, "1");
    }
}

/// DEV ONLY: `?mp=local` (BroadcastChannel between tabs) and `&mp_as=…`.
pub fn dev_local() -> Option<Option<String>> {
    let search = window()?.location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    if params.get("mp").as_deref() != Some("local") {
        return None;
    }
    Some(params.get("mp_as").filter(|s| !s.trim().is_empty()))
}

/// A touch-only device (decision 35): no fine pointer at all.
pub fn touch_only() -> bool {
    let matches = |q: &str| {
        window()
            .and_then(|w| w.match_media(q).ok().flatten())
            .is_some_and(|m| m.matches())
    };
    matches("(pointer: coarse)") && !matches("(any-pointer: fine)")
}

pub fn page_hidden() -> bool {
    document().is_some_and(|d| d.hidden())
}

pub fn navigator_online() -> bool {
    window().is_none_or(|w| w.navigator().on_line())
}

// --- the transport (multiplayer.js) -------------------------------------

fn bridge() -> Option<JsValue> {
    let w = window()?;
    let value = js_sys::Reflect::get(&w, &"pyren3dMultiplayer".into()).ok()?;
    (!value.is_undefined() && !value.is_null()).then_some(value)
}

fn call(method: &str, args: &[JsValue]) -> Option<JsValue> {
    let bridge = bridge()?;
    let f = js_sys::Reflect::get(&bridge, &method.into())
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    let array: js_sys::Array = args.iter().collect();
    f.apply(&bridge, &array).ok()
}

/// The script is there.
pub fn available() -> bool {
    bridge().is_some()
}

pub fn js_join(config: &str) {
    let _ = call("join", &[config.into()]);
}

pub fn js_send(json: &str) -> bool {
    call("send", &[json.into()]).and_then(|v| v.as_bool()) == Some(true)
}

pub fn js_set_leave(json: Option<&str>) {
    let _ = call("setLeave", &[json.map_or(JsValue::NULL, JsValue::from)]);
}

pub fn js_track(json: &str) -> bool {
    call("track", &[json.into()]).and_then(|v| v.as_bool()) == Some(true)
}

pub fn js_untrack() -> bool {
    call("untrack", &[]).and_then(|v| v.as_bool()) == Some(true)
}

pub fn js_set_invisible(on: bool) {
    let _ = call("setInvisible", &[on.into()]);
}

pub fn js_disconnect(leave: Option<&str>) {
    let _ = call("disconnect", &[leave.map_or(JsValue::NULL, JsValue::from)]);
}

// --- painting ------------------------------------------------------------

fn set_hidden(el: &Element, hidden: bool) {
    if hidden && !el.has_attribute("hidden") {
        let _ = el.set_attribute("hidden", "");
    } else if !hidden && el.has_attribute("hidden") {
        let _ = el.remove_attribute("hidden");
    }
}

/// The pill: `None` hides it (touch device, no script).
pub fn paint_pill(text: Option<&str>, open: bool) {
    let Some(pill) = element("mp-toggle") else {
        return;
    };
    set_hidden(&pill, text.is_none());
    let Some(text) = text else {
        return;
    };
    let changed = PILL.with(|p| {
        let mut p = p.borrow_mut();
        if *p != text {
            *p = text.to_string();
            true
        } else {
            false
        }
    });
    if changed {
        if let Some(label) = element("mp-toggle-text") {
            label.set_text_content(Some(text));
        }
    }
    let expanded = if open { "true" } else { "false" };
    if pill.get_attribute("aria-expanded").as_deref() != Some(expanded) {
        let _ = pill.set_attribute("aria-expanded", expanded);
    }
}

/// Text of the pill shown (debug hook), `None` when hidden.
pub fn pill_shown() -> Option<String> {
    let hidden = element("mp-toggle").is_none_or(|p| p.has_attribute("hidden"));
    (!hidden).then(|| PILL.with(|p| p.borrow().clone()))
}

/// The panel, rebuilt only when its markup changed (keeps focus and hover).
pub fn paint_panel(open: bool, html: &str) {
    let Some(panel) = element("mp-panel") else {
        return;
    };
    set_hidden(&panel, !open);
    if !open {
        return;
    }
    let same = PANEL_SIG.with(|s| *s.borrow() == html);
    if !same {
        // Keep the focused row focused across the rebuild.
        let focused = document()
            .and_then(|d| d.active_element())
            .filter(|e| panel.contains(Some(e)))
            .and_then(|e| {
                e.get_attribute("data-mp-row")
                    .map(|id| format!("[data-mp-row=\"{}\"]", css_escape(&id)))
                    .or_else(|| {
                        e.get_attribute("data-mp")
                            .map(|a| format!("[data-mp=\"{a}\"]"))
                    })
            });
        panel.set_inner_html(html);
        PANEL_SIG.with(|s| *s.borrow_mut() = html.to_string());
        if let Some(selector) = focused {
            if let Some(el) = panel
                .query_selector(&selector)
                .ok()
                .flatten()
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = el.focus();
            }
        }
    }
}

fn css_escape(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

/// One marker to draw.
pub struct MarkerView {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub colour: &'static str,
    /// Ring (Carte or Vol) or filled dot (on the ground).
    pub ring: bool,
    pub opacity: f32,
    /// Name above the marker (empty: the 8 px dot alone).
    pub label: String,
    pub label_opacity: f32,
    /// Label raised by this many CSS px (overlapping labels).
    pub raise: f32,
    pub selected: bool,
    pub dim: bool,
    pub dark: bool,
    pub tip: String,
}

/// Markers by id, reused from frame to frame.
pub fn paint_markers(markers: &[MarkerView], nodes: &mut Vec<(String, Element)>) {
    let Some(host) = element("mp-markers") else {
        return;
    };
    let Some(document) = document() else {
        return;
    };
    nodes.retain(|(id, node)| {
        let keep = markers.iter().any(|m| &m.id == id);
        if !keep {
            node.remove();
        }
        keep
    });
    for m in markers {
        let node = match nodes.iter().find(|(id, _)| id == &m.id) {
            Some((_, node)) => node.clone(),
            None => {
                let Ok(node) = document.create_element("button") else {
                    continue;
                };
                let _ = node.set_attribute("type", "button");
                let _ = node.set_attribute("data-mp-id", &m.id);
                node.set_inner_html(
                    "<span class=\"mp-mark\"></span><span class=\"mp-label\"></span><span class=\"mp-tip\"></span>",
                );
                let _ = host.append_child(&node);
                nodes.push((m.id.clone(), node.clone()));
                node
            }
        };
        let mut class = String::from("mp-pin");
        class.push_str(if m.ring { " is-ring" } else { " is-fill" });
        if m.selected {
            class.push_str(" is-selected");
        }
        if m.dim {
            class.push_str(" is-dim");
        }
        if m.dark {
            class.push_str(" is-dark");
        }
        if m.label.is_empty() || m.label_opacity <= 0.01 {
            class.push_str(" no-label");
        }
        if node.get_attribute("class").as_deref() != Some(class.as_str()) {
            let _ = node.set_attribute("class", &class);
        }
        let style = format!(
            "transform:translate({:.1}px,{:.1}px);opacity:{:.2};--mp-colour:{};--mp-label:{:.2};--mp-raise:{:.0}px",
            m.x, m.y, m.opacity, m.colour, m.label_opacity, m.raise
        );
        if node.get_attribute("style").as_deref() != Some(style.as_str()) {
            let _ = node.set_attribute("style", &style);
        }
        let aria = if m.label.is_empty() {
            "Joueur"
        } else {
            &m.label
        };
        if node.get_attribute("aria-label").as_deref() != Some(aria) {
            let _ = node.set_attribute("aria-label", aria);
        }
        if let Ok(Some(label)) = node.query_selector(".mp-label") {
            if label.text_content().as_deref() != Some(m.label.as_str()) {
                label.set_text_content(Some(&m.label));
            }
        }
        if let Ok(Some(tip)) = node.query_selector(".mp-tip") {
            if tip.text_content().as_deref() != Some(m.tip.as_str()) {
                tip.set_text_content(Some(&m.tip));
            }
        }
    }
}

// --- wiring --------------------------------------------------------------

fn listen<E: wasm_bindgen::convert::FromWasmAbi + 'static>(
    target: &web_sys::EventTarget,
    kind: &str,
    f: impl FnMut(E) + 'static,
) {
    let closure = Closure::<dyn FnMut(E)>::new(f);
    let _ = target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
    closure.forget();
}

fn closest(event: &Event, selector: &str) -> Option<Element> {
    event
        .target()
        .and_then(|t| t.dyn_into::<Element>().ok())
        .and_then(|el| el.closest(selector).ok().flatten())
}

fn blur_after_mouse(event: &MouseEvent, el: &Element) {
    if event.detail() > 0 {
        if let Some(html) = el.dyn_ref::<web_sys::HtmlElement>() {
            let _ = html.blur();
        }
    }
}

/// Hooks the pill, the panel, the markers, the transport and the `window`
/// functions.
pub fn wire(document: &web_sys::Document) {
    if let Some(pill) = document.get_element_by_id("mp-toggle") {
        let target = pill.clone();
        listen(&pill, "click", move |event: MouseEvent| {
            event.prevent_default();
            push(MpAction::TogglePanel);
            blur_after_mouse(&event, &target);
        });
    }
    if let Some(panel) = document.get_element_by_id("mp-panel") {
        listen(&panel, "click", |event: MouseEvent| {
            if let Some(button) = closest(&event, "[data-mp]") {
                event.prevent_default();
                match button.get_attribute("data-mp").as_deref() {
                    Some("close") => push(MpAction::ClosePanel),
                    Some("join") => push(MpAction::Join),
                    Some("invisible") => push(MpAction::ToggleInvisible),
                    _ => {}
                }
                blur_after_mouse(&event, &button);
                return;
            }
            if let Some(row) = closest(&event, "[data-mp-row]") {
                if let Some(id) = row.get_attribute("data-mp-row") {
                    push(MpAction::Select(Some(id)));
                }
            }
        });
        listen(&panel, "dblclick", |event: MouseEvent| {
            if let Some(id) =
                closest(&event, "[data-mp-row]").and_then(|r| r.get_attribute("data-mp-row"))
            {
                event.prevent_default();
                push(MpAction::Fly(id));
            }
        });
        listen(&panel, "keydown", |event: KeyboardEvent| {
            if event.code() != "Enter" && event.code() != "NumpadEnter" {
                return;
            }
            if let Some(id) =
                closest(&event, "[data-mp-row]").and_then(|r| r.get_attribute("data-mp-row"))
            {
                event.prevent_default();
                event.stop_propagation();
                push(MpAction::Select(Some(id.clone())));
                push(MpAction::Fly(id));
            }
        });
    }
    if let Some(markers) = document.get_element_by_id("mp-markers") {
        listen(&markers, "click", |event: MouseEvent| {
            if let Some(id) =
                closest(&event, "[data-mp-id]").and_then(|r| r.get_attribute("data-mp-id"))
            {
                event.prevent_default();
                push(MpAction::Select(Some(id)));
            }
        });
        listen(&markers, "dblclick", |event: MouseEvent| {
            if let Some(id) =
                closest(&event, "[data-mp-id]").and_then(|r| r.get_attribute("data-mp-id"))
            {
                // Before the terrain's double-click: the canvas never sees it.
                event.prevent_default();
                event.stop_propagation();
                push(MpAction::Fly(id));
            }
        });
    }
    // Transport events.
    let on_event = Closure::<dyn FnMut(String)>::new(|json: String| {
        EVENTS.with(|q| {
            let mut q = q.borrow_mut();
            // A stalled frame loop (hidden tab) never grows without bound.
            if q.len() < 2_000 {
                q.push(json);
            }
        });
    });
    let _ = call("onEvent", &[on_event.as_ref().clone()]);
    on_event.forget();
    let Some(window) = window() else {
        return;
    };
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dMultiplayerInfo".into(), info.as_ref());
    info.forget();
    let set = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        let text = js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        push(MpAction::Debug(text));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dMultiplayerSet".into(), set.as_ref());
    set.forget();
}
