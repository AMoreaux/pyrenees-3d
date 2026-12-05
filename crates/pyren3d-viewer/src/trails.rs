//! Page side of the OSM trails (US-19): the « Sentiers » button, the trail
//! card, the hover tooltip, the credit line, the one fetch of the static
//! extract, and the dev hooks.
//!
//! Like `tracks`, this module never touches the app state: it queues
//! [`TrailAction`]s and the parsed extract for the next frame
//! (`app_trails.rs`), and paints what it is handed.

use std::cell::{Cell, RefCell};

use pyren3d_terrain::{
    parse_osm_areas, parse_trails, OsmAreasExtract, Trail, OSM_AREAS_URL, TRAILS_URL,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, MouseEvent, PointerEvent};

/// A request from the page, handled by the next frame.
#[derive(Clone, Debug, PartialEq)]
pub enum TrailAction {
    Toggle,
    SetVisible(bool),
    /// Opens the card of a way (OSM id).
    Select(u64),
    CloseCard,
}

thread_local! {
    static ACTIONS: RefCell<Vec<TrailAction>> = const { RefCell::new(Vec::new()) };
    static LOADED: RefCell<Option<Result<Vec<Trail>, String>>> = const { RefCell::new(None) };
    static POINTER: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
    static POINTER_DIRTY: Cell<bool> = const { Cell::new(false) };
    static CARD_HTML: RefCell<Option<String>> = const { RefCell::new(None) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{\"loaded\":false}"));
    /// OSM water, glacier, scree, rock, forest and roads (US-21, decision 29).
    static AREAS: RefCell<Option<Result<OsmAreasExtract, String>>> = const { RefCell::new(None) };
    /// The OSM credit shows for the trails or for the vegetation layer.
    static TRAILS_CREDIT: Cell<bool> = const { Cell::new(false) };
    static VEGETATION_CREDIT: Cell<bool> = const { Cell::new(false) };
}

pub fn push(action: TrailAction) {
    ACTIONS.with(|queue| queue.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<TrailAction> {
    ACTIONS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

/// The parsed extract (or why it is missing), once.
pub fn take_loaded() -> Option<Result<Vec<Trail>, String>> {
    LOADED.with(|slot| slot.borrow_mut().take())
}

/// The parsed OSM areas (or why they are missing), once.
pub fn take_areas() -> Option<Result<OsmAreasExtract, String>> {
    AREAS.with(|slot| slot.borrow_mut().take())
}

/// Pointer over the canvas (CSS pixels), when it moved since the last call.
pub fn take_pointer() -> Option<Option<(f32, f32)>> {
    POINTER_DIRTY.with(|dirty| dirty.replace(false).then(|| POINTER.with(Cell::get)))
}

pub fn pointer() -> Option<(f32, f32)> {
    POINTER.with(Cell::get)
}

fn set_pointer(at: Option<(f32, f32)>) {
    if POINTER.with(|cell| cell.replace(at)) != at {
        POINTER_DIRTY.with(|dirty| dirty.set(true));
    }
}

pub fn set_info_json(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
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

fn blur_after_click(event: &MouseEvent) {
    if event.detail() > 0 {
        if let Some(html) = event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
            .and_then(|el| el.closest("button").ok().flatten())
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let _ = html.blur();
        }
    }
}

pub fn wire(document: &web_sys::Document) {
    if let Some(toggle) = document.get_element_by_id("trails-toggle") {
        listen(&toggle, "click", |event: MouseEvent| {
            event.prevent_default();
            event.stop_propagation();
            push(TrailAction::Toggle);
            blur_after_click(&event);
        });
    }
    if let Some(card) = document.get_element_by_id("trail-card") {
        listen(&card, "click", |event: MouseEvent| {
            let close = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-action=close]").ok().flatten());
            if close.is_some() {
                event.prevent_default();
                event.stop_propagation();
                push(TrailAction::CloseCard);
                blur_after_click(&event);
            }
        });
    }
    if let Some(canvas) = document.get_element_by_id("viewport") {
        listen(&canvas, "pointermove", |event: PointerEvent| {
            set_pointer(Some((event.client_x() as f32, event.client_y() as f32)));
        });
        listen(&canvas, "pointerleave", |_event: PointerEvent| {
            set_pointer(None);
        });
    }
    expose_hooks();
}

/// One fetch of the static extract, parsed off the frame loop. A failure
/// only leaves the layer empty (and its button disabled). The OSM areas of
/// US-21 (water and glacier outlines, scree, rock, forest, roads) come in
/// the same batch, under the same credit (decision 29); a failure there
/// leaves the trails alone.
pub fn load() {
    wasm_bindgen_futures::spawn_local(async {
        let (trails, areas) =
            futures_util::future::join(fetch_text(TRAILS_URL), fetch_text(OSM_AREAS_URL)).await;
        let result = trails.and_then(|text| parse_trails(&text));
        if let Err(err) = &result {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "sentiers indisponibles : {err}"
            )));
        }
        LOADED.with(|slot| *slot.borrow_mut() = Some(result));
        let areas = areas.and_then(|text| parse_osm_areas(&text));
        if let Err(err) = &areas {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "contours OSM (lacs, glaciers) indisponibles : {err}"
            )));
        }
        AREAS.with(|slot| *slot.borrow_mut() = Some(areas));
    });
}

pub(crate) async fn fetch_text(url: &str) -> Result<String, String> {
    let window = web_sys::window().ok_or_else(|| "no window".to_string())?;
    let value = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|err| format!("fetch {url}: {err:?}"))?;
    let response: web_sys::Response = value
        .dyn_into()
        .map_err(|_| format!("fetch {url}: not a Response"))?;
    if !response.ok() {
        return Err(format!("GET {url} returned HTTP {}", response.status()));
    }
    let text = wasm_bindgen_futures::JsFuture::from(
        response
            .text()
            .map_err(|err| format!("read {url}: {err:?}"))?,
    )
    .await
    .map_err(|err| format!("read {url}: {err:?}"))?;
    text.as_string()
        .ok_or_else(|| format!("read {url}: not text"))
}

/// `window.pyren3dSetTrails(visible)`, `window.pyren3dTrailsInfo()` (JSON)
/// and `window.pyren3dSelectTrail(osmId)`, for screenshots and manual tests.
fn expose_hooks() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let set = Closure::<dyn FnMut(bool)>::new(|visible: bool| {
        push(TrailAction::SetVisible(visible));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSetTrails".into(), set.as_ref());
    set.forget();
    let info =
        Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|slot| slot.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dTrailsInfo".into(), info.as_ref());
    info.forget();
    let select = Closure::<dyn FnMut(f64)>::new(|id: f64| {
        if id.is_finite() && id > 0.0 {
            push(TrailAction::Select(id as u64));
        } else {
            push(TrailAction::CloseCard);
        }
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dSelectTrail".into(), select.as_ref());
    select.forget();
}

/// Clicks on the trails UI never reach the terrain.
pub fn pointer_on_trail_ui(event: &PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| {
            el.closest("#trail-card, #trails-toggle, #trail-tip, #credit-osm")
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

/// The button (lit while the layer shows, disabled when the extract could
/// not be read) and the credit line (while trails are on screen).
pub fn paint_toggle(aria_pressed: &str, available: bool, credit: bool) {
    if let Some(toggle) = element("trails-toggle") {
        set_attr(&toggle, "aria-pressed", aria_pressed);
        if available {
            if toggle.has_attribute("disabled") {
                let _ = toggle.remove_attribute("disabled");
            }
            set_attr(
                &toggle,
                "title",
                "Afficher ou masquer les sentiers (touche L)",
            );
        } else {
            set_attr(&toggle, "disabled", "");
            set_attr(&toggle, "title", "Sentiers indisponibles");
        }
    }
    TRAILS_CREDIT.with(|c| c.set(credit));
    paint_osm_credit();
}

/// The vegetation layer uses OSM too: the credit shows while it is on.
pub fn set_vegetation_credit(on: bool) {
    if VEGETATION_CREDIT.with(|c| c.replace(on)) != on {
        paint_osm_credit();
    }
}

fn paint_osm_credit() {
    let credit = TRAILS_CREDIT.with(Cell::get) || VEGETATION_CREDIT.with(Cell::get);
    if let Some(line) = element("credit-osm") {
        set_hidden(&line, !credit);
    }
}

/// Shows the trail card with `html`, or hides it.
pub fn paint_card(html: Option<&str>) {
    let (Some(card), Some(body)) = (element("trail-card"), element("trail-card-body")) else {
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

/// Places the hover tooltip near the cursor, or hides it.
pub fn paint_tooltip(tip: Option<(f32, f32, &str, Option<&str>)>) {
    let Some(host) = element("trail-tip") else {
        return;
    };
    let Some((x, y, title, grade)) = tip else {
        set_hidden(&host, true);
        return;
    };
    if let Some(line) = host.query_selector(".tt-title").ok().flatten() {
        if line.text_content().as_deref() != Some(title) {
            line.set_text_content(Some(title));
        }
    }
    if let Some(line) = host.query_selector(".tt-grade").ok().flatten() {
        let text = grade.unwrap_or("");
        if line.text_content().as_deref() != Some(text) {
            line.set_text_content(Some(text));
        }
        set_hidden(&line, grade.is_none());
    }
    set_hidden(&host, false);
    // Below right of the cursor, kept inside the window.
    let (w, h) = host
        .dyn_ref::<HtmlElement>()
        .map(|el| (el.offset_width() as f32, el.offset_height() as f32))
        .unwrap_or((0.0, 0.0));
    let (vw, vh) = web_sys::window()
        .map(|window| {
            let size =
                |v: Result<JsValue, JsValue>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            (size(window.inner_width()), size(window.inner_height()))
        })
        .unwrap_or((0.0, 0.0));
    let mut left = x + 14.0;
    let mut top = y + 18.0;
    if vw > 0.0 && left + w > vw - 8.0 {
        left = (x - 14.0 - w).max(8.0);
    }
    if vh > 0.0 && top + h > vh - 8.0 {
        top = (y - 12.0 - h).max(8.0);
    }
    set_attr(&host, "style", &format!("left:{left:.0}px;top:{top:.0}px"));
}
