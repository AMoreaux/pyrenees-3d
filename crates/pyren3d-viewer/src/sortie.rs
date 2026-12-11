//! « Sortie, autoplay, bilan, fantôme » (US-32) in the page: the control
//! bar above the Trail dock, the guard dialog and the pause on alert, the
//! bilan screen, the ghost popover (focus trap, Échap), the single
//! `localStorage` slot of the last bilan and the local settings (last
//! multiplier, « Gestion en autoplay »), the Blob download of the GPX, the
//! `beforeunload` warning, and the hooks `pyren3dSortieInfo()` /
//! `pyren3dSortieSet({...})`. The logic is `pyren3d_terrain::sortie` and
//! `pyren3d_terrain::fantome`; the frame loop is `app_sortie.rs`.

use std::cell::{Cell, RefCell};

use pyren3d_terrain::sortie::bilan::{StoredBilan, STORAGE_KEY};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, KeyboardEvent, MouseEvent};

const MULT_KEY: &str = "pyren3d.sortie.multiplicateur";
const GESTION_KEY: &str = "pyren3d.sortie.gestion";

/// What the page asks the run.
#[derive(Clone, Debug, PartialEq)]
pub enum SortieAction {
    /// A control of the bar (`data-so`) and its value.
    Bar(String, String),
    /// The guard: continue (`false`) or end and show the bilan (`true`).
    Guard(bool),
    /// The pause on alert: `apply`, `continue`, `hand`.
    Alert(String),
    ShowBilan,
    CloseBilan,
    DeleteBilan,
    Export,
    Axis(String),
    /// The ghost: open from `discover:<rank>` or `sac`.
    GhostOpen(String),
    /// A control of the popover (`data-fg`) and its value.
    Ghost(String, String),
    /// `pyren3dSortieSet` (JSON text).
    Debug(String),
}

thread_local! {
    static ACTIONS: RefCell<Vec<SortieAction>> = const { RefCell::new(Vec::new()) };
    static INFO: RefCell<String> = RefCell::new(String::from("{}"));
    static PAINTED: RefCell<[String; 4]> = const { RefCell::new([String::new(), String::new(), String::new(), String::new()]) };
    static UNLOAD_GUARD: Cell<bool> = const { Cell::new(false) };
    /// The element that opened the popover (focus returns there).
    static OPENER: RefCell<Option<web_sys::HtmlElement>> = const { RefCell::new(None) };
    /// The last download, for the hooks: `(file name, text)`.
    static LAST_FILE: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
    static FORGET: Cell<bool> = const { Cell::new(false) };
    /// The run's provisional « Interrompue » bilan (JSON), kept fresh by the
    /// frame loop: a hidden tab gets no frame, so the listener writes it.
    static PROVISIONAL: RefCell<Option<String>> = const { RefCell::new(None) };
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
}

/// The provisional bilan the hidden-tab listener would write (`None`: no
/// run worth keeping in progress).
pub fn set_provisional(json: Option<String>) {
    PROVISIONAL.with(|p| *p.borrow_mut() = json);
}

/// The tab was hidden since the last frame (the run pauses, no resume).
pub fn take_hidden() -> bool {
    HIDDEN.with(|h| h.replace(false))
}

fn write_provisional() {
    if let Some(json) = PROVISIONAL.with(|p| p.borrow().clone()) {
        if let Some(s) = storage() {
            let _ = s.set_item(STORAGE_KEY, &json);
        }
    }
}

/// Sign-out or the profile removed (6.3): the bilan carries HR derived from
/// the profile, it goes (storage now, memory at the next frame).
pub fn forget_bilan() {
    delete_bilan();
    FORGET.with(|f| f.set(true));
}

pub fn take_forget() -> bool {
    FORGET.with(|f| f.replace(false))
}

pub fn push(action: SortieAction) {
    ACTIONS.with(|q| q.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<SortieAction> {
    ACTIONS.with(|q| std::mem::take(&mut *q.borrow_mut()))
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
    web_sys::window()?.local_storage().ok().flatten()
}

// --- storage ---------------------------------------------------------------

/// The last bilan (single slot).
pub fn load_bilan() -> Option<StoredBilan> {
    storage()?
        .get_item(STORAGE_KEY)
        .ok()
        .flatten()
        .and_then(|t| StoredBilan::from_json(&t))
}

pub fn save_bilan(b: &StoredBilan) {
    if let Some(s) = storage() {
        let _ = s.set_item(STORAGE_KEY, &b.to_json());
    }
}

/// « Supprimer ce bilan », sign-out, profile deleted (6.3).
pub fn delete_bilan() {
    if let Some(s) = storage() {
        let _ = s.remove_item(STORAGE_KEY);
    }
}

pub fn load_multiplier() -> Option<f64> {
    storage()?.get_item(MULT_KEY).ok().flatten()?.parse().ok()
}

pub fn save_multiplier(m: f64) {
    if let Some(s) = storage() {
        let _ = s.set_item(MULT_KEY, &m.to_string());
    }
}

pub fn load_gestion() -> Option<String> {
    storage()?.get_item(GESTION_KEY).ok().flatten()
}

pub fn save_gestion(key: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(GESTION_KEY, key);
    }
}

/// `beforeunload` asks for confirmation beyond 1 min moving.
pub fn set_unload_guard(on: bool) {
    UNLOAD_GUARD.with(|g| g.set(on));
}

// --- download ----------------------------------------------------------------

/// The last file prepared (`pyren3dSortieInfo().lastFile`).
pub fn last_file_name() -> Option<String> {
    LAST_FILE.with(|f| f.borrow().as_ref().map(|(n, _)| n.clone()))
}

/// Downloads `text` as `name` (`application/gpx+xml`, UTF-8, no BOM)
/// through a local Blob: no network, nothing stored. `dry` keeps it for
/// the hooks only (headless tests).
pub fn download(name: &str, text: &str, dry: bool) {
    LAST_FILE.with(|f| *f.borrow_mut() = Some((name.to_string(), text.to_string())));
    if dry {
        return;
    }
    let parts = js_sys::Array::of1(&JsValue::from_str(text));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(pyren3d_terrain::fantome::gpx_out::MIME);
    let Ok(blob) = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options) else {
        return;
    };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Some(a) = document()
        .and_then(|d| d.create_element("a").ok())
        .and_then(|e| e.dyn_into::<web_sys::HtmlAnchorElement>().ok())
    {
        a.set_href(&url);
        a.set_download(name);
        a.click();
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

// --- painting -----------------------------------------------------------------

/// Shows `markup` in `id` (rewritten only when it changes); `None` hides.
/// Returns whether it was rewritten.
fn paint(slot: usize, id: &str, markup: Option<&str>) -> bool {
    let Some(el) = element(id) else {
        return false;
    };
    PAINTED.with(|p| {
        let mut p = p.borrow_mut();
        match markup {
            Some(m) => {
                let changed = p[slot] != m;
                if changed {
                    el.set_inner_html(m);
                    p[slot] = m.to_string();
                }
                if el.has_attribute("hidden") {
                    let _ = el.remove_attribute("hidden");
                }
                changed
            }
            None => {
                if !el.has_attribute("hidden") {
                    let _ = el.set_attribute("hidden", "");
                }
                p[slot].clear();
                false
            }
        }
    })
}

/// The control bar, just above the Trail dock; `fields` are `(id, text)`.
pub fn paint_bar(markup: Option<&str>, fields: &[(&str, String)], done: Option<f64>) {
    paint(0, "sortie-bar", markup);
    if markup.is_none() {
        return;
    }
    for (id, text) in fields {
        if let Some(el) = element(id) {
            if el.text_content().as_deref() != Some(text.as_str()) {
                el.set_text_content(Some(text));
            }
        }
    }
    if let (Some(el), Some(f)) = (element("so-done"), done) {
        let _ = el.set_attribute("style", &format!("width:{:.2}%", f.clamp(0.0, 1.0) * 100.0));
    }
    // Above the dock, whatever its height.
    if let (Some(bar), Some(dock), Some(win)) = (
        element("sortie-bar"),
        element("trail-dock"),
        web_sys::window(),
    ) {
        let h = win
            .inner_height()
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let top = dock.get_bounding_client_rect().top();
        if top > 0.0 && h > 0.0 {
            let style = format!("bottom:{:.0}px", h - top + 8.0);
            if bar.get_attribute("style").as_deref() != Some(style.as_str()) {
                let _ = bar.set_attribute("style", &style);
            }
        }
    }
}

/// The guard dialog or the pause on alert; the first button takes the
/// focus when it appears.
pub fn paint_overlay(markup: Option<&str>) {
    if paint(1, "sortie-overlay", markup) {
        focus_in("sortie-overlay", "button");
    }
}

/// The bilan screen; focus on « Fermer » when it opens.
pub fn paint_bilan(markup: Option<&str>) {
    if paint(2, "sortie-bilan", markup) {
        focus_in("sortie-bilan", ".so-primary");
    }
}

pub fn bilan_open() -> bool {
    element("sortie-bilan").is_some_and(|e| !e.has_attribute("hidden"))
}

pub fn ghost_open() -> bool {
    element("fantome-pop").is_some_and(|e| !e.has_attribute("hidden"))
}

/// The ghost popover, anchored to its opener; focus on « Télécharger le
/// GPX » when it opens. Closing returns the focus to the opener.
pub fn paint_ghost(markup: Option<&str>) {
    let was_open = ghost_open();
    let rewritten = paint(3, "fantome-pop", markup);
    if markup.is_some() {
        anchor();
        if rewritten && !was_open {
            focus_in("fantome-pop", "[data-fg=\"download\"]");
        } else if rewritten {
            // Rebuilt while open: keep the focus inside.
            let inside = document()
                .and_then(|d| d.active_element())
                .is_some_and(|a| element("fantome-pop").is_some_and(|p| p.contains(Some(&a))));
            if !inside {
                focus_in("fantome-pop", "[data-fg=\"download\"]");
            }
        }
    } else if was_open {
        OPENER.with(|o| {
            if let Some(el) = o.borrow_mut().take() {
                let _ = el.focus();
            }
        });
    }
}

fn anchor() {
    let (Some(pop), Some(win)) = (element("fantome-pop"), web_sys::window()) else {
        return;
    };
    let w = win
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0);
    let h = win
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(800.0);
    let rect = OPENER.with(|o| o.borrow().as_ref().map(|e| e.get_bounding_client_rect()));
    let (left, top) = match rect {
        Some(r) if r.width() > 0.0 => {
            // Left of the button, else under it; kept in the window.
            let mut left = r.left() - 568.0 - 10.0;
            if left < 8.0 {
                left = r.left();
            }
            let top = (r.top() - 40.0).clamp(8.0, (h - 500.0).max(8.0));
            (left.clamp(8.0, (w - 576.0).max(8.0)), top)
        }
        _ => ((w - 568.0) / 2.0, (h - 492.0) / 2.0),
    };
    let style = format!("left:{left:.0}px;top:{top:.0}px");
    if pop.get_attribute("style").as_deref() != Some(style.as_str()) {
        let _ = pop.set_attribute("style", &style);
    }
}

fn focus_in(id: &str, selector: &str) {
    if let Some(el) = element(id)
        .and_then(|e| e.query_selector(selector).ok().flatten())
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.focus();
    }
}

fn set_opener(el: &Element) {
    let html = el.clone().dyn_into::<web_sys::HtmlElement>().ok();
    OPENER.with(|o| *o.borrow_mut() = html);
}

// --- events ---------------------------------------------------------------------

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

fn blur(el: &Element) {
    if let Some(h) = el.dyn_ref::<web_sys::HtmlElement>() {
        let _ = h.blur();
    }
}

/// Focus trap of a dialog: Tab cycles inside `root`.
fn trap(event: &KeyboardEvent, root: &Element) {
    if event.key() != "Tab" {
        return;
    }
    let Ok(list) = root.query_selector_all("button:not([disabled]), select, input") else {
        return;
    };
    let n = list.length();
    if n == 0 {
        return;
    }
    let first = list
        .item(0)
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
    let last = list
        .item(n - 1)
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
    let active = document().and_then(|d| d.active_element());
    let (Some(first), Some(last)) = (first, last) else {
        return;
    };
    let at = |e: &web_sys::HtmlElement| {
        active
            .as_ref()
            .is_some_and(|a| a == e.unchecked_ref::<Element>())
    };
    if event.shift_key() && at(&first) {
        event.prevent_default();
        let _ = last.focus();
    } else if !event.shift_key() && at(&last) {
        event.prevent_default();
        let _ = first.focus();
    }
}

/// A ghost button anywhere in the page (Découvrir card, Sac):
/// `data-fantome="discover:3"` or `"sac"`.
pub fn ghost_button(event: &Event) -> bool {
    let Some(button) = closest(event, "[data-fantome]") else {
        return false;
    };
    if button.has_attribute("disabled")
        || button.get_attribute("aria-disabled").as_deref() == Some("true")
    {
        return true;
    }
    set_opener(&button);
    push(SortieAction::GhostOpen(
        button.get_attribute("data-fantome").unwrap_or_default(),
    ));
    true
}

/// Hooks the elements and the `window` functions.
pub fn wire(document: &web_sys::Document) {
    for id in ["sortie-bar", "sortie-overlay", "sortie-bilan"] {
        let Some(el) = document.get_element_by_id(id) else {
            continue;
        };
        listen(&el, "click", |event: MouseEvent| {
            if let Some(button) = closest(&event, "[data-ra]") {
                // « Comparer à cette trace » inside the bilan (US-26).
                event.prevent_default();
                if button.get_attribute("data-ra").as_deref() == Some("compare") {
                    crate::trail_mode::push(crate::trail_mode::TrailAction::Compare(
                        button.get_attribute("data-id").unwrap_or_default(),
                    ));
                }
                return;
            }
            let Some(button) = closest(&event, "[data-so]") else {
                return;
            };
            if button.tag_name() == "SELECT" {
                return;
            }
            event.prevent_default();
            event.stop_propagation();
            let key = button.get_attribute("data-so").unwrap_or_default();
            let value = button
                .get_attribute("data-i")
                .or_else(|| button.get_attribute("data-v"))
                .unwrap_or_default();
            let action = match key.as_str() {
                "guard-continue" => SortieAction::Guard(false),
                "guard-end" => SortieAction::Guard(true),
                "alert-apply" => SortieAction::Alert("apply".into()),
                "alert-continue" => SortieAction::Alert("continue".into()),
                "alert-hand" => SortieAction::Alert("hand".into()),
                "show-bilan" => SortieAction::ShowBilan,
                "close-bilan" => SortieAction::CloseBilan,
                "delete-bilan" => SortieAction::DeleteBilan,
                "export" => {
                    set_opener(&button);
                    SortieAction::Export
                }
                "axis" => SortieAction::Axis(value),
                _ => SortieAction::Bar(key, value),
            };
            push(action);
            if event.detail() > 0 {
                blur(&button);
            }
        });
        listen(&el, "change", |event: Event| {
            if let Some(select) = event
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok())
            {
                let key = select.get_attribute("data-so").unwrap_or_default();
                push(SortieAction::Bar(key, select.value()));
                let _ = select.blur();
            }
        });
    }
    if let Some(el) = document.get_element_by_id("sortie-bilan") {
        let root = el.clone();
        listen(&el, "keydown", move |event: KeyboardEvent| {
            if event.key() == "Escape" {
                event.prevent_default();
                event.stop_propagation();
                push(SortieAction::CloseBilan);
                return;
            }
            trap(&event, &root);
        });
    }
    if let Some(el) = document.get_element_by_id("fantome-pop") {
        listen(&el, "click", |event: MouseEvent| {
            let Some(button) = closest(&event, "[data-fg]") else {
                return;
            };
            if matches!(button.tag_name().as_str(), "SELECT" | "INPUT") {
                return;
            }
            event.prevent_default();
            event.stop_propagation();
            if button.get_attribute("aria-disabled").as_deref() == Some("true") {
                return;
            }
            push(SortieAction::Ghost(
                button.get_attribute("data-fg").unwrap_or_default(),
                String::new(),
            ));
        });
        listen(&el, "change", |event: Event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            let value = target
                .dyn_ref::<web_sys::HtmlSelectElement>()
                .map(|s| s.value())
                .or_else(|| {
                    target
                        .dyn_ref::<web_sys::HtmlInputElement>()
                        .map(|i| i.value())
                })
                .unwrap_or_default();
            push(SortieAction::Ghost(
                target.get_attribute("data-fg").unwrap_or_default(),
                value,
            ));
        });
        let root = el.clone();
        listen(&el, "keydown", move |event: KeyboardEvent| {
            // Keys typed in the popover stay there (no Trail key).
            event.stop_propagation();
            if event.key() == "Escape" {
                event.prevent_default();
                push(SortieAction::Ghost("close".into(), String::new()));
                return;
            }
            trap(&event, &root);
        });
    }
    // The ghost buttons of the Découvrir cards and of the Sac.
    listen(
        document.unchecked_ref::<web_sys::EventTarget>(),
        "click",
        |event: MouseEvent| {
            if ghost_button(&event) {
                event.prevent_default();
                event.stop_propagation();
            }
        },
    );
    // Hidden tab or window minimised: no more frames, so the provisional
    // « Interrompue » bilan is written here, and the run pauses at the next
    // frame (no automatic resume). Closing or reloading writes it too.
    let doc = document.clone();
    listen(
        document.unchecked_ref::<web_sys::EventTarget>(),
        "visibilitychange",
        move |_e: Event| {
            if doc.hidden() {
                write_provisional();
                HIDDEN.with(|h| h.set(true));
            }
        },
    );
    let Some(window) = web_sys::window() else {
        return;
    };
    listen(
        window.unchecked_ref::<web_sys::EventTarget>(),
        "pagehide",
        |_e: Event| write_provisional(),
    );
    listen(
        window.unchecked_ref::<web_sys::EventTarget>(),
        "beforeunload",
        |event: web_sys::BeforeUnloadEvent| {
            if UNLOAD_GUARD.with(Cell::get) {
                event.prevent_default();
                event.set_return_value("Sortie en cours");
            }
        },
    );
    // `pyren3dSortieInfo()`: lifecycle, timers, recording length, the last
    // multiplayer mode, the bilan, the ghost (JSON text; never broadcast).
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dSortieInfo".into(), info.as_ref());
    info.forget();
    // `pyren3dSortieSet({...})`: see `app_sortie.rs` (`sortie_debug`).
    let set = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        let text = js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        push(SortieAction::Debug(text));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSortieSet".into(), set.as_ref());
    set.forget();
    // `pyren3dFantomeFile()` → `{ name, text }` of the last GPX (downloaded
    // or prepared with `pyren3dSortieSet({ ghostDownload: { dry: true } })`).
    let file = Closure::<dyn FnMut() -> String>::new(|| {
        LAST_FILE.with(|f| {
            f.borrow()
                .as_ref()
                .map(|(n, t)| serde_json::json!({ "name": n, "text": t }).to_string())
                .unwrap_or_else(|| "null".into())
        })
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dFantomeFile".into(), file.as_ref());
    file.forget();
}

/// Whether a pointer event is on the run's UI (not a terrain click).
pub fn pointer_on_ui(event: &web_sys::PointerEvent) -> bool {
    closest(
        event,
        "#sortie-bar, #sortie-overlay, #sortie-bilan, #fantome-pop",
    )
    .is_some()
}
