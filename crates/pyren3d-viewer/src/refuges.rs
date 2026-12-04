//! Page side of the refuges (US-20): the DOM markers, the refuge card, the
//! refuges.info credit line, the one fetch of the static extract, and the
//! dev hooks.
//!
//! Like `trails`, this module never touches the app state: it queues
//! [`RefugeAction`]s and the parsed extract for the next frame
//! (`app_refuges.rs`), and paints what it is handed.

use std::cell::RefCell;

use pyren3d_terrain::{parse_refuges, refuge_marker_markup, Refuge, REFUGES_URL};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, MouseEvent, PointerEvent};

/// A request from the page, handled by the next frame. Ids are `way/123`
/// or the bare OSM id.
#[derive(Clone, Debug, PartialEq)]
pub enum RefugeAction {
    /// Opens the card of a refuge.
    Select(String),
    /// Flies to a viewpoint of a refuge (search, dev hook).
    Fly(String),
    CloseCard,
}

/// Screen state of one marker, for `pyren3dRefugesInfo()`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarkerInfo {
    pub x: f32,
    pub y: f32,
    pub on_screen: bool,
    pub occluded: bool,
    pub visible: bool,
}

#[derive(Default)]
struct Info {
    loaded: bool,
    failed: bool,
    selected: Option<usize>,
    /// `(id, name, kind)` of each marker, set once.
    names: Vec<(String, String, &'static str)>,
    markers: Vec<MarkerInfo>,
}

thread_local! {
    static ACTIONS: RefCell<Vec<RefugeAction>> = const { RefCell::new(Vec::new()) };
    static LOADED: RefCell<Option<Result<Vec<Refuge>, String>>> = const { RefCell::new(None) };
    static CARD_HTML: RefCell<Option<String>> = const { RefCell::new(None) };
    static INFO: RefCell<Info> = RefCell::new(Info::default());
}

pub fn push(action: RefugeAction) {
    ACTIONS.with(|queue| queue.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<RefugeAction> {
    ACTIONS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

/// The parsed extract (or why it is missing), once.
pub fn take_loaded() -> Option<Result<Vec<Refuge>, String>> {
    LOADED.with(|slot| slot.borrow_mut().take())
}

pub fn set_info(loaded: bool, failed: bool, selected: Option<usize>, markers: &[MarkerInfo]) {
    INFO.with(|info| {
        let mut info = info.borrow_mut();
        info.loaded = loaded;
        info.failed = failed;
        info.selected = selected;
        if info.markers != markers {
            info.markers = markers.to_vec();
        }
    });
}

fn info_json() -> String {
    INFO.with(|info| {
        let info = info.borrow();
        let markers: Vec<serde_json::Value> = info
            .names
            .iter()
            .zip(&info.markers)
            .map(|((id, name, kind), m)| {
                serde_json::json!({
                    "id": id,
                    "name": name,
                    "kind": kind,
                    "x": m.x,
                    "y": m.y,
                    "onScreen": m.on_screen,
                    "occluded": m.occluded,
                    "visible": m.visible,
                })
            })
            .collect();
        let selected = info
            .selected
            .and_then(|i| info.names.get(i))
            .map(|(id, _, _)| serde_json::Value::from(id.as_str()))
            .unwrap_or(serde_json::Value::Null);
        serde_json::json!({
            "loaded": info.loaded,
            "failed": info.failed,
            "count": info.names.len(),
            "visibleCount": info.markers.iter().filter(|m| m.visible).count(),
            "selected": selected,
            "markers": markers,
        })
        .to_string()
    })
}

fn element(id: &str) -> Option<Element> {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id))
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

fn closest(event: &MouseEvent, selector: &str) -> Option<Element> {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|el| el.closest(selector).ok().flatten())
}

fn blur_after_click(event: &MouseEvent) {
    if event.detail() > 0 {
        if let Some(html) =
            closest(event, "button").and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let _ = html.blur();
        }
    }
}

pub fn wire(document: &web_sys::Document) {
    if let Some(host) = document.get_element_by_id("refuge-markers") {
        // A marker is DOM, above the canvas: the click never reaches the
        // terrain (no pan, no GPX track or trail pick under it).
        listen(&host, "click", |event: MouseEvent| {
            if let Some(marker) = closest(&event, "[data-refuge]") {
                event.prevent_default();
                event.stop_propagation();
                if let Some(id) = marker.get_attribute("data-refuge") {
                    push(RefugeAction::Select(id));
                }
                blur_after_click(&event);
            }
        });
    }
    if let Some(card) = document.get_element_by_id("refuge-card") {
        listen(&card, "click", |event: MouseEvent| {
            if closest(&event, "[data-action=close]").is_some() {
                event.prevent_default();
                event.stop_propagation();
                push(RefugeAction::CloseCard);
                blur_after_click(&event);
            }
        });
    }
    expose_hooks();
}

/// One fetch of the static extract, parsed off the frame loop. A failure
/// only leaves the map without refuges.
pub fn load() {
    wasm_bindgen_futures::spawn_local(async {
        let result = crate::trails::fetch_text(REFUGES_URL)
            .await
            .and_then(|text| parse_refuges(&text));
        if let Err(err) = &result {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "refuges indisponibles : {err}"
            )));
        }
        LOADED.with(|slot| *slot.borrow_mut() = Some(result));
    });
}

fn id_from_js(value: &JsValue) -> Option<String> {
    if let Some(n) = value.as_f64() {
        return (n.is_finite() && n > 0.0).then(|| format!("{}", n as u64));
    }
    value.as_string().filter(|s| !s.trim().is_empty())
}

/// `window.pyren3dRefugesInfo()` (JSON), `window.pyren3dSelectRefuge(id)`
/// (opens the card, no flight; `null` closes it) and
/// `window.pyren3dFlyToRefuge(id)`, for screenshots and manual tests. `id`
/// is `"way/220270171"` or `220270171`.
fn expose_hooks() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let info = Closure::<dyn FnMut() -> String>::new(info_json);
    let _ = js_sys::Reflect::set(&window, &"pyren3dRefugesInfo".into(), info.as_ref());
    info.forget();
    let select = Closure::<dyn FnMut(JsValue)>::new(|id: JsValue| match id_from_js(&id) {
        Some(id) => push(RefugeAction::Select(id)),
        None => push(RefugeAction::CloseCard),
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSelectRefuge".into(), select.as_ref());
    select.forget();
    let fly = Closure::<dyn FnMut(JsValue)>::new(|id: JsValue| {
        if let Some(id) = id_from_js(&id) {
            push(RefugeAction::Select(id.clone()));
            push(RefugeAction::Fly(id));
        }
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dFlyToRefuge".into(), fly.as_ref());
    fly.forget();
}

/// Clicks on the refuge markers or card never reach the terrain.
pub fn pointer_on_refuge_ui(event: &PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| {
            el.closest("#refuge-markers [data-refuge], #refuge-card, #credit-refuges")
                .ok()
                .flatten()
                .is_some()
        })
}

fn set_hidden(el: &Element, hidden: bool) {
    if hidden && !el.has_attribute("hidden") {
        let _ = el.set_attribute("hidden", "");
    } else if !hidden && el.has_attribute("hidden") {
        let _ = el.remove_attribute("hidden");
    }
}

fn set_attr(el: &Element, name: &str, value: &str) {
    if el.get_attribute(name).as_deref() != Some(value) {
        let _ = el.set_attribute(name, value);
    }
}

/// One button per refuge in `#refuge-markers`, hidden until placed.
pub fn create_markers(refuges: &[Refuge]) -> Vec<Element> {
    INFO.with(|info| {
        info.borrow_mut().names = refuges
            .iter()
            .map(|r| (r.id.clone(), r.name.clone(), r.kind.css()))
            .collect();
    });
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Vec::new();
    };
    let Some(host) = document.get_element_by_id("refuge-markers") else {
        return Vec::new();
    };
    refuges
        .iter()
        .filter_map(|refuge| {
            let el = document.create_element("button").ok()?;
            let _ = el.set_attribute("type", "button");
            let _ = el.set_attribute("class", &format!("rf rf-{}", refuge.kind.css()));
            let _ = el.set_attribute("data-refuge", &refuge.id);
            let _ = el.set_attribute(
                "aria-label",
                &format!("{} · {}", refuge.name, refuge.kind.label()),
            );
            let _ = el.set_attribute("hidden", "");
            el.set_inner_html(&refuge_marker_markup(refuge));
            let _ = host.append_child(&el);
            Some(el)
        })
        .collect()
}

/// Moves a marker (icon base on the anchor), or hides it.
pub fn paint_marker(el: &Element, at: Option<(f32, f32)>, selected: bool) {
    let Some((x, y)) = at else {
        set_hidden(el, true);
        return;
    };
    set_attr(el, "style", &format!("--x:{x:.1}px;--y:{y:.1}px"));
    let _ = el.class_list().toggle_with_force("is-selected", selected);
    set_hidden(el, false);
}

/// Shows the refuge card with `html`, or hides it.
pub fn paint_card(html: Option<&str>) {
    let (Some(card), Some(body)) = (element("refuge-card"), element("refuge-card-body")) else {
        return;
    };
    let changed = CARD_HTML.with(|last| {
        let mut last = last.borrow_mut();
        let changed = last.as_deref() != html;
        if changed {
            *last = html.map(str::to_string);
        }
        changed
    });
    if changed {
        body.set_inner_html(html.unwrap_or(""));
    }
    set_hidden(&card, html.is_none());
}

/// The refuges credit line, while the markers are on the map.
pub fn paint_credit(shown: bool) {
    if let Some(line) = element("credit-refuges") {
        set_hidden(&line, !shown);
    }
}
