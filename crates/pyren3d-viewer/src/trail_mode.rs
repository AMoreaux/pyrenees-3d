//! « Mode Trail » (US-22) in the page: the dock above the mode pill, the
//! pill at the top centre, the remembered settings, the keyboard layout of
//! the help, and the `window` hooks `pyren3dTrailInfo()` and
//! `pyren3dTrailSet({...})`. The frame loop (`app_trail.rs`) reads the
//! queued actions and paints the dock through [`paint_dock`].

use std::cell::{Cell, RefCell};

use pyren3d_terrain::trail_mode::hud::{TrailPrefs, PREFS_STORAGE_KEY};
use pyren3d_terrain::trail_mode::keys::{Layout, SubMode, TrailKey};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, MouseEvent, PointerEvent};

/// What the page asks the Trail.
#[derive(Clone, Debug, PartialEq)]
pub enum TrailAction {
    /// R: enter, or back to the previous mode.
    Toggle,
    /// × of the dock.
    Exit,
    SetSub(SubMode),
    Key(TrailKey),
    /// Playhead dragged or clicked, share of the duration.
    Seek(f64),
    /// Click on the panel's profile or on the 3D track: draped distance.
    SeekDistance(f64),
    ChooseTrack(String),
    /// « Rejouer » ▶ of a track row or card.
    Replay(String),
    /// ↺ of the Course libre.
    ResetStats,
    /// `pyren3dTrailSet` (JSON text).
    Debug(String),
    /// Réaliste (US-26): « Terminer la sortie » (dock, pause overlay,
    /// `pyren3dRealisteEnd()`).
    EndSession,
    /// « Dernière sortie » of the dock: the last bilan, until closed.
    ShowBilan,
    /// × of the bilan card.
    CloseBilan,
    /// « Comparer à cette trace » (`pyren3dRealisteCompare(id)`).
    Compare(String),
    /// × of the comparison, or « Retour au bilan » (`true`).
    CloseCompare(bool),
    /// `pyren3dRealisteSet({...})` (JSON text).
    RealisteDebug(String),
}

thread_local! {
    static ACTIONS: RefCell<Vec<TrailAction>> = const { RefCell::new(Vec::new()) };
    static INFO: RefCell<String> = RefCell::new(String::from("{\"active\":false}"));
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static STRUCTURE: RefCell<String> = const { RefCell::new(String::new()) };
    static FIELDS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static PILL: RefCell<Option<(String, f64)>> = const { RefCell::new(None) };
    static LAYOUT: Cell<Option<Layout>> = const { Cell::new(None) };
    static SCRUBBING: Cell<bool> = const { Cell::new(false) };
    static SUB: Cell<SubMode> = const { Cell::new(SubMode::Replay) };
    static REALISTE_INFO: RefCell<String> = RefCell::new(String::from("{\"active\":false}"));
    static OVERLAYS: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

/// `pyren3dRealisteInfo()` (never broadcast).
pub fn publish_realiste_info(json: String) {
    REALISTE_INFO.with(|i| *i.borrow_mut() = json);
}

/// The Réaliste overlays (US-26): the pause card and the bilan /
/// comparison card; `None` hides. Rewritten only when the markup changes.
pub fn paint_realiste(pause: Option<&str>, card: Option<&str>) {
    let paint = |id: &str, markup: Option<&str>, last: &mut String| {
        let Some(el) = element(id) else {
            return;
        };
        match markup {
            Some(m) => {
                if *last != m {
                    el.set_inner_html(m);
                    *last = m.to_string();
                }
                if el.has_attribute("hidden") {
                    let _ = el.remove_attribute("hidden");
                }
            }
            None => {
                if !el.has_attribute("hidden") {
                    let _ = el.set_attribute("hidden", "");
                }
                last.clear();
            }
        }
    };
    OVERLAYS.with(|o| {
        let mut o = o.borrow_mut();
        let (p, c) = &mut *o;
        paint("realiste-pause", pause, p);
        paint("realiste-card", card, c);
    });
}

/// The sub-mode shown, for `pyren3dTrailSubmode()`.
pub fn set_sub(sub: SubMode) {
    SUB.with(|s| s.set(sub));
}

pub fn push(action: TrailAction) {
    ACTIONS.with(|q| q.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<TrailAction> {
    ACTIONS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

pub fn set_active(active: bool) {
    ACTIVE.with(|a| a.set(active));
}

pub fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// A click on the track card's profile at draped distance `d`: in the
/// Trail it moves the playhead.
pub fn profile_clicked(d: f64) -> bool {
    if active() {
        push(TrailAction::SeekDistance(d));
        true
    } else {
        false
    }
}

pub fn publish_info(json: String) {
    INFO.with(|i| *i.borrow_mut() = json);
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

fn element(id: &str) -> Option<Element> {
    document()?.get_element_by_id(id)
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

pub fn load_prefs() -> TrailPrefs {
    let text = storage().and_then(|s| s.get_item(PREFS_STORAGE_KEY).ok().flatten());
    TrailPrefs::parse(text.as_deref())
}

pub fn save_prefs(prefs: &TrailPrefs) {
    if let Some(s) = storage() {
        let _ = s.set_item(PREFS_STORAGE_KEY, &prefs.to_json());
    }
}

/// Learns the layout from a key event (KeyW typing « z » is AZERTY).
pub fn observe_key(code: &str, key: &str) {
    if let Some(layout) = Layout::from_key(code, key) {
        if LAYOUT.with(|l| l.replace(Some(layout))) != Some(layout) {
            paint_help_layout();
        }
    }
}

pub fn layout() -> Layout {
    LAYOUT.with(Cell::get).unwrap_or_else(|| {
        let language = web_sys::window()
            .and_then(|w| w.navigator().language())
            .unwrap_or_default();
        Layout::from_language(&language)
    })
}

/// Movement labels of the Commandes help follow the layout.
pub fn paint_help_layout() {
    let Some(document) = document() else {
        return;
    };
    let label = layout().movement();
    if let Ok(nodes) = document.query_selector_all("[data-kbd=move]") {
        for i in 0..nodes.length() {
            if let Some(node) = nodes.item(i) {
                node.set_text_content(Some(label));
            }
        }
    }
}

/// `document.hidden`: tab in the background or window minimised.
pub fn page_hidden() -> bool {
    document().is_some_and(|d| d.hidden())
}

/// Search open: the field focused or its results shown.
pub fn search_open() -> bool {
    let Some(document) = document() else {
        return false;
    };
    let focused = document
        .active_element()
        .is_some_and(|e| e.id() == "summit-query");
    let results = element("summit-results").is_some_and(|e| !e.has_attribute("hidden"));
    focused || results
}

/// Pill at the top centre for `seconds`; `alert` draws the accent border.
pub fn show_pill(text: &str, seconds: f64, alert: bool, now_s: f64) {
    let Some(pill) = element("trail-pill") else {
        return;
    };
    pill.set_text_content(Some(text));
    let _ = pill.set_attribute("class", if alert { "is-alert" } else { "" });
    let _ = pill.remove_attribute("hidden");
    PILL.with(|p| *p.borrow_mut() = Some((text.to_string(), now_s + seconds)));
}

pub fn hide_pill() {
    if let Some(pill) = element("trail-pill") {
        let _ = pill.set_attribute("hidden", "");
    }
    PILL.with(|p| *p.borrow_mut() = None);
}

/// Text of the pill shown, for `pyren3dTrailInfo`.
pub fn pill_text() -> Option<String> {
    PILL.with(|p| p.borrow().as_ref().map(|(t, _)| t.clone()))
}

/// Hides the pill once its time is over.
pub fn tick_pill(now_s: f64) {
    let over = PILL.with(|p| {
        p.borrow()
            .as_ref()
            .is_some_and(|(_, until)| now_s >= *until)
    });
    if over {
        hide_pill();
    }
}

/// The dock: `structure` is rebuilt only when it changes (so a drag on the
/// playhead keeps its element); `fields` are `(id, text)` written each
/// frame when they change; `attrs` are `(id, attribute, value)`.
pub struct DockView {
    pub structure: String,
    pub fields: Vec<(String, String)>,
    pub attrs: Vec<(String, &'static str, String)>,
}

pub fn paint_dock(view: Option<&DockView>) {
    let Some(dock) = element("trail-dock") else {
        return;
    };
    let Some(view) = view else {
        if !dock.has_attribute("hidden") {
            let _ = dock.set_attribute("hidden", "");
        }
        STRUCTURE.with(|s| s.borrow_mut().clear());
        FIELDS.with(|f| f.borrow_mut().clear());
        return;
    };
    if dock.has_attribute("hidden") {
        let _ = dock.remove_attribute("hidden");
    }
    let rebuilt = STRUCTURE.with(|s| {
        let mut s = s.borrow_mut();
        if *s != view.structure {
            dock.set_inner_html(&view.structure);
            *s = view.structure.clone();
            true
        } else {
            false
        }
    });
    if rebuilt {
        FIELDS.with(|f| f.borrow_mut().clear());
    }
    FIELDS.with(|f| {
        let mut f = f.borrow_mut();
        if *f != view.fields {
            for (id, text) in &view.fields {
                if f.iter().any(|(i, t)| i == id && t == text) {
                    continue;
                }
                if let Some(el) = element(id) {
                    el.set_text_content(Some(text));
                }
            }
            *f = view.fields.clone();
        }
    });
    for (id, attr, value) in &view.attrs {
        if let Some(el) = element(id) {
            if el.get_attribute(attr).as_deref() != Some(value.as_str()) {
                let _ = el.set_attribute(attr, value);
            }
        }
    }
}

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

fn scrub_at(event: &PointerEvent) {
    if let Some(scrub) = element("td-scrub") {
        let rect = scrub.get_bounding_client_rect();
        if rect.width() > 0.0 {
            let f = (f64::from(event.client_x()) - rect.left()) / rect.width();
            push(TrailAction::Seek(f.clamp(0.0, 1.0)));
        }
    }
}

/// Hooks the dock and the `window` functions.
pub fn wire(document: &web_sys::Document) {
    paint_help_layout();
    if let Some(dock) = document.get_element_by_id("trail-dock") {
        listen(&dock, "click", |event: MouseEvent| {
            let Some(button) = closest(&event, "[data-ta]") else {
                return;
            };
            event.prevent_default();
            event.stop_propagation();
            let action = match button.get_attribute("data-ta").as_deref() {
                Some("close") => TrailAction::Exit,
                Some("rejeu") => TrailAction::SetSub(SubMode::Replay),
                Some("libre") => TrailAction::SetSub(SubMode::FreeRun),
                Some("realiste") => TrailAction::SetSub(SubMode::Realistic),
                Some("play") => TrailAction::Key(TrailKey::PlayPause),
                Some("slower") => TrailAction::Key(TrailKey::Slower),
                Some("faster") => TrailAction::Key(TrailKey::Faster),
                Some("snap") => TrailAction::Key(TrailKey::ToggleSnap),
                Some("reset") => TrailAction::ResetStats,
                Some("end") => TrailAction::EndSession,
                Some("bilan") => TrailAction::ShowBilan,
                _ => return,
            };
            push(action);
            // Space and Enter must reach the Trail, not press the button again.
            if event.detail() > 0 {
                if let Some(html) = button.dyn_ref::<web_sys::HtmlElement>() {
                    let _ = html.blur();
                }
            }
        });
        listen(&dock, "change", |event: Event| {
            if let Some(select) = event
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok())
            {
                push(TrailAction::ChooseTrack(select.value()));
                let _ = select.blur();
            }
        });
        listen(&dock, "pointerdown", |event: PointerEvent| {
            if closest(&event, "#td-scrub").is_none() || event.button() != 0 {
                return;
            }
            event.prevent_default();
            SCRUBBING.with(|s| s.set(true));
            if let Some(scrub) = element("td-scrub") {
                let _ = scrub.set_pointer_capture(event.pointer_id());
            }
            scrub_at(&event);
        });
        listen(&dock, "pointermove", |event: PointerEvent| {
            if SCRUBBING.with(Cell::get) {
                scrub_at(&event);
            }
        });
        let stop = |_event: PointerEvent| SCRUBBING.with(|s| s.set(false));
        listen(&dock, "pointerup", stop);
        listen(&dock, "pointercancel", stop);
    }
    for id in ["realiste-pause", "realiste-card"] {
        let Some(el) = document.get_element_by_id(id) else {
            continue;
        };
        listen(&el, "click", |event: MouseEvent| {
            let Some(button) = closest(&event, "[data-ra]") else {
                return;
            };
            event.prevent_default();
            event.stop_propagation();
            let action = match button.get_attribute("data-ra").as_deref() {
                Some("end") => TrailAction::EndSession,
                Some("close") => TrailAction::CloseBilan,
                Some("compare") => {
                    TrailAction::Compare(button.get_attribute("data-id").unwrap_or_default())
                }
                Some("close-compare") => TrailAction::CloseCompare(false),
                Some("back") => TrailAction::CloseCompare(true),
                _ => return,
            };
            push(action);
            if let Some(html) = button.dyn_ref::<web_sys::HtmlElement>() {
                let _ = html.blur();
            }
        });
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    // US-26 hooks: `pyren3dRealisteInfo()` (JSON text), `pyren3dRealisteEnd()`
    // (ends the session → bilan), `pyren3dRealisteCompare(trackId)`, and
    // `pyren3dRealisteSet({ zone, pause, boost, seconds, hud, closeCard,
    // drive: { track, fromM, metres, timeScale } })` — `drive` is a test
    // hook (dev only): it runs the runner along a track with the real model
    // step, possibly several simulated steps per frame.
    let info = Closure::<dyn FnMut() -> String>::new(|| REALISTE_INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dRealisteInfo".into(), info.as_ref());
    info.forget();
    let end = Closure::<dyn FnMut()>::new(|| push(TrailAction::EndSession));
    let _ = js_sys::Reflect::set(&window, &"pyren3dRealisteEnd".into(), end.as_ref());
    end.forget();
    let cmp = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        if let Some(id) = value.as_string() {
            push(TrailAction::Compare(id));
        }
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dRealisteCompare".into(), cmp.as_ref());
    cmp.forget();
    let rset = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        let text = js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        push(TrailAction::RealisteDebug(text));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dRealisteSet".into(), rset.as_ref());
    rset.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dTrailInfo".into(), info.as_ref());
    info.forget();
    let set = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        let text = js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        push(TrailAction::Debug(text));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dTrailSet".into(), set.as_ref());
    set.forget();
    // `pyren3dTrailSubmode()` → « rejeu », « libre » or « realiste »;
    // `pyren3dTrailSubmode("realiste")` asks for that sub-mode (in the Trail).
    let sub = Closure::<dyn FnMut(JsValue) -> String>::new(|value: JsValue| {
        if let Some(sub) = value.as_string().as_deref().and_then(SubMode::parse) {
            push(TrailAction::SetSub(sub));
        }
        SUB.with(Cell::get).key().to_string()
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dTrailSubmode".into(), sub.as_ref());
    sub.forget();
}

/// Whether a pointer event is on the dock (not a terrain click).
pub fn pointer_on_trail_ui(event: &PointerEvent) -> bool {
    closest(
        event,
        "#trail-dock, #trail-pill, #realiste-pause, #realiste-card",
    )
    .is_some()
}
