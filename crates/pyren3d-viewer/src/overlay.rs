//! DOM labels over the terrain canvas.
//!
//! The layout crate decides what is drawn. This module only mirrors that into
//! buttons and an SVG leader, and keeps the selection the peak card will read.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use pyren3d_terrain::{
    altitude_tooltip, card_markup, distance_direction, is_text_entry, no_results_markup, peak_card,
    refuge_hit_markup, search_places, summit_hit_detail, CameraMode, LabelMode, LeaderStyle,
    LocalProjection, Peak, PlaceHit, PlacedLabel, Refuge,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    CustomEvent, CustomEventInit, Document, Element, Event, HtmlElement, HtmlInputElement,
    KeyboardEvent, MouseEvent,
};

struct Ui {
    hover: Option<u64>,
    select: Option<u64>,
    select_dirty: bool,
    fly_to: Option<u64>,
}

thread_local! {
    static UI: RefCell<Ui> = const { RefCell::new(Ui { hover: None, select: None, select_dirty: false, fly_to: None }) };
    static SELECTED_JSON: RefCell<String> = RefCell::new(String::from("{\"id\":null}"));
    static SEARCH_PEAKS: RefCell<Vec<Peak>> = const { RefCell::new(Vec::new()) };
    static SEARCH_REFUGES: RefCell<Vec<Refuge>> = const { RefCell::new(Vec::new()) };
    static SEARCH_HL: Cell<usize> = const { Cell::new(0) };
    static MODE_REQUEST: Cell<Option<CameraMode>> = const { Cell::new(None) };
    static HUD_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    /// Camera eye (local X east, Z north) and the projection, for the
    /// distance and direction of the search rows.
    static SEARCH_EYE: RefCell<Option<(f64, f64, LocalProjection)>> = const { RefCell::new(None) };
    /// Eye the open list was last painted for, and what was painted.
    static SEARCH_PAINTED_EYE: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
    static SEARCH_HTML: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Eye moves below this, metres, never repaint the open result list.
const SEARCH_EYE_STEP_M: f64 = 5.0;

pub fn selected_json() -> String {
    SELECTED_JSON.with(|slot| slot.borrow().clone())
}

pub fn hover() -> Option<u64> {
    UI.with(|ui| ui.borrow().hover)
}

pub fn take_selection() -> Option<Option<u64>> {
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        if ui.select_dirty {
            ui.select_dirty = false;
            Some(ui.select)
        } else {
            None
        }
    })
}

pub fn request_select(id: Option<u64>) {
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        ui.select = id;
        ui.select_dirty = true;
    });
}

pub fn request_fly(id: u64) {
    UI.with(|ui| ui.borrow_mut().fly_to = Some(id));
}

pub fn take_fly() -> Option<u64> {
    UI.with(|ui| ui.borrow_mut().fly_to.take())
}

pub fn wire(document: &Document) {
    let Some(host) = document.get_element_by_id("labels") else {
        return;
    };
    let click = Closure::<dyn FnMut(MouseEvent)>::new(|ev: MouseEvent| {
        ev.stop_propagation();
        if let Some(id) = id_from_event(&ev) {
            request_select(Some(id));
        }
    });
    let _ = host.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
    click.forget();

    let over = Closure::<dyn FnMut(MouseEvent)>::new(|ev: MouseEvent| {
        let id = id_from_event(&ev);
        UI.with(|ui| ui.borrow_mut().hover = id);
    });
    let _ = host.add_event_listener_with_callback("pointerover", over.as_ref().unchecked_ref());
    over.forget();

    let out = Closure::<dyn FnMut(MouseEvent)>::new(|ev: MouseEvent| {
        if id_from_event(&ev).is_none() {
            return;
        }
        let still = ev
            .related_target()
            .and_then(|target| target.dyn_into::<Element>().ok())
            .and_then(|el| nearest_id(&el));
        UI.with(|ui| ui.borrow_mut().hover = still);
    });
    let _ = host.add_event_listener_with_callback("pointerout", out.as_ref().unchecked_ref());
    out.forget();

    if let Some(close) = document.get_element_by_id("fiche-close") {
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|ev: MouseEvent| {
            ev.prevent_default();
            ev.stop_propagation();
            request_select(None);
        });
        let _ = close.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
}

/// Desktop summit search. `peaks` is the compiled catalogue.
pub fn wire_search(document: &Document, peaks: &[Peak]) {
    SEARCH_PEAKS.with(|slot| *slot.borrow_mut() = peaks.to_vec());
    let Some(input) = summit_input(document) else {
        return;
    };
    let on_input = Closure::<dyn FnMut(Event)>::new(|_event: Event| {
        SEARCH_HL.with(|cell| cell.set(0));
        paint_search();
    });
    let _ = input.add_event_listener_with_callback("input", on_input.as_ref().unchecked_ref());
    on_input.forget();

    let on_key = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
        match event.code().as_str() {
            "Escape" => {
                event.prevent_default();
                event.stop_propagation();
                clear_or_blur_search();
            }
            "ArrowDown" => {
                event.prevent_default();
                event.stop_propagation();
                nudge_highlight(1);
            }
            "ArrowUp" => {
                event.prevent_default();
                event.stop_propagation();
                nudge_highlight(-1);
            }
            "Enter" | "NumpadEnter" => {
                event.prevent_default();
                event.stop_propagation();
                pick_highlight();
            }
            _ => {}
        }
    });
    let _ = input.add_event_listener_with_callback("keydown", on_key.as_ref().unchecked_ref());
    on_key.forget();

    if let Some(list) = document.get_element_by_id("summit-results") {
        let down = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            event.prevent_default();
        });
        let _ = list.add_event_listener_with_callback("mousedown", down.as_ref().unchecked_ref());
        down.forget();

        let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            event.prevent_default();
            event.stop_propagation();
            let discover = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-discover]").ok().flatten())
                .and_then(|el| el.get_attribute("data-discover"));
            let refuge = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-refuge]").ok().flatten())
                .and_then(|el| el.get_attribute("data-refuge"));
            if let Some(start) = discover {
                // US-27: the list closes, « Découvrir » opens from there.
                clear_or_blur_search();
                crate::discover::push(crate::discover::DiscoverAction::Open(Some(start)));
            } else if let Some(id) = refuge {
                choose_refuge(&id);
            } else if let Some(id) = id_from_event(&event) {
                choose_peak(id);
            }
        });
        let _ = list.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
    paint_search();
}

/// The refuges the search field also finds (US-20), once loaded.
pub fn set_search_refuges(refuges: &[Refuge]) {
    SEARCH_REFUGES.with(|slot| *slot.borrow_mut() = refuges.to_vec());
}

/// Once per frame: keeps the distance and direction of the open result list
/// current. Repaints only when the eye moved and the rows' text changed.
pub fn sync_search_eye(eye_x: f32, eye_z: f32, projection: &LocalProjection) {
    let eye = (f64::from(eye_x), f64::from(eye_z));
    SEARCH_EYE.with(|slot| *slot.borrow_mut() = Some((eye.0, eye.1, *projection)));
    let moved = SEARCH_PAINTED_EYE
        .with(Cell::get)
        .is_none_or(|(x, z)| (eye.0 - x).hypot(eye.1 - z) >= SEARCH_EYE_STEP_M);
    if !moved {
        return;
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(list) = document.get_element_by_id("summit-results") else {
        return;
    };
    let Some(input) = summit_input(&document) else {
        return;
    };
    SEARCH_PAINTED_EYE.with(|cell| cell.set(Some(eye)));
    if list.has_attribute("hidden") {
        return;
    }
    if let Some(html) = search_html(&input.value()) {
        if SEARCH_HTML.with(|slot| *slot.borrow() != html) {
            list.set_inner_html(&html);
            SEARCH_HTML.with(|slot| *slot.borrow_mut() = html);
        }
    }
}

/// `8,2 km S` from the camera eye, or nothing before the first frame.
fn place_text(lon: f64, lat: f64) -> String {
    SEARCH_EYE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|(x, z, projection)| distance_direction((*x, *z), projection.to_local(lon, lat)))
            .unwrap_or_default()
    })
}

/// Summits and refuges matching `query`, in the order of the list.
fn with_hits<R>(query: &str, f: impl FnOnce(&[PlaceHit<'_>]) -> R) -> R {
    SEARCH_PEAKS.with(|peaks| {
        SEARCH_REFUGES.with(|refuges| {
            let (peaks, refuges) = (peaks.borrow(), refuges.borrow());
            f(&search_places(&peaks, &refuges, query))
        })
    })
}

/// Keys typed into the summit search, or any other input, textarea, select,
/// or editable element. Camera shortcuts ignore them.
pub fn keyboard_in_text_field(event: &KeyboardEvent) -> bool {
    let Some(el) = event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
    else {
        return false;
    };
    let editable = el
        .dyn_ref::<HtmlElement>()
        .is_some_and(|html| html.is_content_editable());
    is_text_entry(&el.tag_name(), editable) || ancestor_id(&el, "summit-search")
}

/// The Vol | Au sol pill and the ground HUD.
pub fn pointer_on_mode_ui(event: &web_sys::PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| {
            ancestor_id(&el, "mode-switch")
                || ancestor_id(&el, "ground-hud")
                || ancestor_id(&el, "relief-detail")
        })
}

/// Mode asked for by a click on the pill, consumed by the next frame.
pub fn take_mode_request() -> Option<CameraMode> {
    MODE_REQUEST.with(Cell::take)
}

/// Clicks on `#mode-switch` buttons request their `data-mode`.
pub fn wire_mode_switch(document: &Document) {
    let Some(host) = document.get_element_by_id("mode-switch") else {
        return;
    };
    let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
        let Some(button) = event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
            .and_then(|el| el.closest("[data-mode]").ok().flatten())
        else {
            return;
        };
        event.prevent_default();
        event.stop_propagation();
        if let Some(mode) = button
            .get_attribute("data-mode")
            .and_then(|text| CameraMode::parse(&text))
        {
            MODE_REQUEST.with(|cell| cell.set(Some(mode)));
        }
        // A mouse click should not leave focus on the button: Space and
        // Enter would press it again instead of reaching the camera.
        if event.detail() > 0 {
            if let Some(html) = button.dyn_ref::<HtmlElement>() {
                let _ = html.blur();
            }
        }
    });
    let _ = host.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
    click.forget();
}

/// Mirrors the camera mode into `body[data-mode]`, the pill and the HUD.
pub fn sync_mode(mode: CameraMode) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    if let Some(body) = document.body() {
        let _ = body.set_attribute("data-mode", mode.as_str());
    }
    if let Ok(buttons) = document.query_selector_all("#mode-switch [data-mode]") {
        for index in 0..buttons.length() {
            let Some(button) = buttons
                .item(index)
                .and_then(|node| node.dyn_into::<Element>().ok())
            else {
                continue;
            };
            let on = button.get_attribute("data-mode").as_deref() == Some(mode.as_str());
            let _ = button.set_attribute("aria-pressed", if on { "true" } else { "false" });
        }
    }
    if let Some(hud) = document.get_element_by_id("ground-hud") {
        if mode == CameraMode::Ground {
            let _ = hud.remove_attribute("hidden");
        } else {
            let _ = hud.set_attribute("hidden", "");
            HUD_TEXT.with(|slot| slot.borrow_mut().clear());
        }
    }
}

/// Writes the ground HUD lines, only when they change.
pub fn sync_hud(lines: &[String; 3]) {
    let joined = lines.join("\n");
    let changed = HUD_TEXT.with(|slot| {
        let mut slot = slot.borrow_mut();
        if *slot == joined {
            false
        } else {
            *slot = joined;
            true
        }
    });
    if !changed {
        return;
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    for (index, line) in lines.iter().enumerate() {
        if let Some(el) = document.get_element_by_id(&format!("ground-line-{}", index + 1)) {
            el.set_text_content(Some(line));
        }
    }
}

/// Element that holds the pointer lock, if any.
pub fn pointer_locked_to(element: &Element) -> bool {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.pointer_lock_element())
        .is_some_and(|locked| &locked == element)
}

pub fn release_pointer_lock() {
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        if document.pointer_lock_element().is_some() {
            document.exit_pointer_lock();
        }
    }
}

pub fn pointer_on_search(event: &web_sys::PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| ancestor_id(&el, "summit-search"))
}

pub fn pointer_on_label(event: &web_sys::PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|el| nearest_id(&el))
        .is_some()
}

pub fn pointer_on_card(event: &web_sys::PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| ancestor_id(&el, "fiche"))
}

/// Mirrors the selected summit into the glass panel. `None` closes it.
/// The photos slot in the markup stays empty until a later story fills it.
pub fn sync_card(peaks: &[Peak], id: Option<u64>) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(host) = document.get_element_by_id("fiche") else {
        return;
    };
    let Some(body) = document.get_element_by_id("fiche-body") else {
        return;
    };
    let Some(id) = id else {
        let _ = host.set_attribute("hidden", "");
        return;
    };
    let Some(peak) = peaks.iter().find(|peak| peak.id == id) else {
        let _ = host.set_attribute("hidden", "");
        return;
    };
    body.set_inner_html(&card_markup(&peak_card(peak)));
    let _ = host.set_attribute("data-id", &id.to_string());
    let _ = host.remove_attribute("hidden");
}

pub fn sync(placed: &[PlacedLabel], selected: Option<u64>, nodes: &mut HashMap<u64, Element>) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(host) = document.get_element_by_id("labels") else {
        return;
    };
    let mut live = Vec::new();
    let mut svg = String::new();
    for label in placed {
        live.push(label.anchor_id);
        let el = nodes.entry(label.anchor_id).or_insert_with(|| {
            let el = document.create_element("div").expect("div");
            el.set_inner_html(
                r#"<button class="dot" type="button"><span class="mark"></span><span class="ring"></span></button><div class="card"></div>"#,
            );
            let _ = host.append_child(&el);
            el
        });
        paint_label(el, label, selected);
        if matches!(label.mode, LabelMode::Label | LabelMode::Ghost) {
            svg.push_str(&leader_path(label));
        }
    }
    nodes.retain(|id, el| {
        if live.contains(id) {
            true
        } else {
            el.remove();
            false
        }
    });
    if let Some(leaders) = document.get_element_by_id("leaders") {
        let (width, height) = css_size(&document);
        let _ = leaders.set_attribute("width", &width.to_string());
        let _ = leaders.set_attribute("height", &height.to_string());
        let _ = leaders.set_attribute("viewBox", &format!("0 0 {width} {height}"));
        leaders.set_inner_html(&svg);
    }
    let ready = placed
        .iter()
        .any(|label| matches!(label.mode, LabelMode::Label | LabelMode::Ghost));
    if ready {
        if let Some(body) = document.body() {
            let _ = body.set_attribute("data-labels", "ready");
        }
    }
}

pub fn publish(peaks: &[Peak], id: Option<u64>) {
    let peak = id.and_then(|id| peaks.iter().find(|peak| peak.id == id));
    let json = selection_json(peak);
    SELECTED_JSON.with(|slot| *slot.borrow_mut() = json.clone());
    let Some(window) = web_sys::window() else {
        return;
    };
    let init = CustomEventInit::new();
    init.set_detail(&JsValue::from_str(&json));
    if let Ok(event) = CustomEvent::new_with_event_init_dict("pyren3d-peak-selected", &init) {
        let _ = window.dispatch_event(&event);
    }
}

fn paint_label(el: &Element, label: &PlacedLabel, selected: Option<u64>) {
    let tier = label
        .members
        .first()
        .map(|member| member.tier.as_str())
        .unwrap_or("D");
    let mode = match label.mode {
        LabelMode::Label => "mode-label",
        LabelMode::Ghost => "mode-ghost",
        LabelMode::GhostDot => "mode-ghostdot",
        LabelMode::Dot | LabelMode::Hidden => "mode-dot",
    };
    let selected_here = label
        .members
        .iter()
        .any(|member| selected == Some(member.id));
    let mut class = format!("peak tier-{} {mode}", tier.to_lowercase());
    if selected_here {
        class.push_str(" is-selected");
    }
    if label.show_local {
        class.push_str(" show-local");
    }
    if label.members.len() > 1 {
        class.push_str(" stack");
    }
    let _ = el.set_attribute("class", &class);
    let _ = el.set_attribute(
        "style",
        &format!(
            "opacity:{:.3};--x:{:.1}px;--y:{:.1}px;--d:{:.1}px;--name:{:.1}px;--alt:{:.1}px;--local:{:.1}px",
            label.opacity,
            label.x,
            label.y,
            label.dot_radius * 2.0,
            label.font_px,
            label.alt_px,
            label.local_px,
        ),
    );
    if let Some(dot) = el.query_selector(".dot").ok().flatten() {
        let _ = dot.set_attribute("data-id", &label.anchor_id.to_string());
    }
    let sig = signature(label, selected);
    let prev = el.get_attribute("data-sig").unwrap_or_default();
    if prev != sig {
        if let Some(card) = el.query_selector(".card").ok().flatten() {
            card.set_inner_html(&card_html(label, selected));
        }
        let _ = el.set_attribute("data-sig", &sig);
    }
    if let Some(card) = el.query_selector(".card").ok().flatten() {
        let style = if matches!(label.mode, LabelMode::Label | LabelMode::Ghost) {
            format!(
                "left:{:.1}px;top:{:.1}px;width:{:.1}px",
                label.box_x,
                label.box_y,
                label.box_w.max(1.0)
            )
        } else {
            format!(
                "left:{:.1}px;top:{:.1}px;transform:translate(-50%, calc(-100% - 14px));width:max-content",
                label.x, label.y
            )
        };
        let _ = card.set_attribute("style", &style);
    }
}

fn signature(label: &PlacedLabel, selected: Option<u64>) -> String {
    let mut text = format!("{:?} {} {}", label.mode, label.show_local, label.font_px);
    for member in &label.members {
        let on = selected == Some(member.id);
        text.push_str(&format!("|{}:{}:{on}", member.id, member.altitude_text));
    }
    text
}

fn card_html(label: &PlacedLabel, selected: Option<u64>) -> String {
    let mut html = String::new();
    for member in &label.members {
        let sel = if selected == Some(member.id) {
            " selected"
        } else {
            ""
        };
        let local = member
            .name_local
            .as_ref()
            .map(|name| format!(r#"<span class="local">{}</span>"#, esc(name)))
            .unwrap_or_default();
        let tip = esc(&altitude_tooltip(
            member.ele_uiaa,
            member.ele_osm,
            label.distance_m,
        ));
        html.push_str(&format!(
            r#"<button type="button" class="row{sel}" data-id="{id}"><span class="line1"><span class="name">{name}</span><span class="alt">{alt}</span></span>{local}<span class="tip">{tip}</span></button>"#,
            id = member.id,
            name = esc(&member.name_es),
            alt = esc(&member.altitude_text),
        ));
    }
    html
}

fn leader_path(label: &PlacedLabel) -> String {
    let (x2, y2) = match label.leader {
        LeaderStyle::Vertical { below: false, .. } => (label.x, label.box_y + label.box_h),
        LeaderStyle::Vertical { below: true, .. } => (label.x, label.box_y),
        LeaderStyle::Bent { side, .. } if side < 0.0 => {
            (label.box_x + label.box_w, label.box_y + label.box_h)
        }
        LeaderStyle::Bent { .. } => (label.box_x, label.box_y + label.box_h),
        LeaderStyle::None => return String::new(),
    };
    let (x1, y1) = match label.leader {
        LeaderStyle::Vertical { below: false, .. } => (label.x, label.y - label.dot_radius),
        LeaderStyle::Vertical { below: true, .. } => (label.x, label.y + label.dot_radius),
        LeaderStyle::Bent { side, .. } => {
            let side = if side < 0.0 { -1.0 } else { 1.0 };
            (
                label.x + side * label.dot_radius * 0.7,
                label.y - label.dot_radius * 0.7,
            )
        }
        LeaderStyle::None => return String::new(),
    };
    let dash = if label.mode == LabelMode::Ghost {
        r#" stroke-dasharray="3 3""#
    } else {
        ""
    };
    format!(
        r##"<line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="#F3F5F7" stroke-width="1.2" stroke-linecap="round"{dash}/>"##
    )
}

fn summit_input(document: &Document) -> Option<HtmlInputElement> {
    document
        .get_element_by_id("summit-query")
        .and_then(|element| element.dyn_into().ok())
}

fn paint_search() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(input) = summit_input(&document) else {
        return;
    };
    let Some(list) = document.get_element_by_id("summit-results") else {
        return;
    };
    let query = input.value();
    let html = search_html(&query);
    let any = with_hits(&query, |hits| !hits.is_empty());
    match html {
        None => {
            list.set_inner_html("");
            let _ = list.set_attribute("hidden", "");
            let _ = input.set_attribute("aria-expanded", "false");
        }
        Some(html) => {
            list.set_inner_html(&html);
            let _ = list.remove_attribute("hidden");
            let _ = input.set_attribute("aria-expanded", if any { "true" } else { "false" });
            SEARCH_HTML.with(|slot| *slot.borrow_mut() = html);
        }
    }
}

/// The rows for `query`; the empty-state sentence when a non-empty query
/// matches nothing; `None` for an empty query (the list hides).
fn search_html(query: &str) -> Option<String> {
    with_hits(query, |hits| {
        if hits.is_empty() {
            return (!query.trim().is_empty()).then(|| no_results_markup(query));
        }
        let highlight = SEARCH_HL.with(|cell| cell.get().min(hits.len() - 1));
        SEARCH_HL.with(|cell| cell.set(highlight));
        Some(hits_html(hits, highlight))
    })
}

fn hits_html(hits: &[PlaceHit<'_>], highlight: usize) -> String {
    let mut html = String::new();
    for (index, hit) in hits.iter().enumerate() {
        let peak = match hit {
            PlaceHit::Peak(peak) => peak,
            PlaceHit::Refuge(refuge) => {
                let place = place_text(refuge.lon, refuge.lat);
                let row = refuge_hit_markup(refuge, index == highlight, &place);
                // US-27: « Découvrir » from this refuge, next to its row.
                let discover = format!(
                    r#"<button type="button" class="hit-discover" data-discover="refuge:{id}" title="Itinéraires depuis ce refuge">Découvrir</button></li>"#,
                    id = esc(&refuge.id)
                );
                match row.strip_suffix("</li>") {
                    Some(head) => {
                        html.push_str(r#"<li role="presentation" class="hit-row">"#);
                        html.push_str(
                            head.strip_prefix(r#"<li role="presentation">"#)
                                .unwrap_or(head),
                        );
                        html.push_str(&discover);
                    }
                    None => html.push_str(&row),
                }
                continue;
            }
        };
        let active = if index == highlight { " is-active" } else { "" };
        let altitude = peak
            .format_altitude()
            .map(|text| format!(r#"<span class="hit-alt">{}</span>"#, esc(&text)))
            .unwrap_or_default();
        let detail = summit_hit_detail(peak.name_local.as_deref(), &place_text(peak.lon, peak.lat));
        let local = if detail.is_empty() {
            String::new()
        } else {
            format!(r#"<span class="hit-local">{}</span>"#, esc(&detail))
        };
        html.push_str(&format!(
            r#"<li role="presentation"><button type="button" role="option" class="hit{active}" data-id="{id}"><span class="hit-name">{name}</span>{altitude}{local}</button></li>"#,
            id = peak.id,
            name = esc(&peak.name_es),
        ));
    }
    html
}

fn nudge_highlight(delta: isize) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(input) = summit_input(&document) else {
        return;
    };
    let len = with_hits(&input.value(), |hits| hits.len());
    if len == 0 {
        return;
    }
    SEARCH_HL.with(|cell| {
        let next = (cell.get() as isize + delta).clamp(0, len as isize - 1) as usize;
        cell.set(next);
    });
    paint_search();
}

fn pick_highlight() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(input) = summit_input(&document) else {
        return;
    };
    let choice = with_hits(&input.value(), |hits| {
        if hits.is_empty() {
            return None;
        }
        let index = SEARCH_HL.with(|cell| cell.get().min(hits.len() - 1));
        Some(match hits[index] {
            PlaceHit::Peak(peak) => Ok(peak.id),
            PlaceHit::Refuge(refuge) => Err(refuge.id.clone()),
        })
    });
    match choice {
        Some(Ok(id)) => choose_peak(id),
        Some(Err(id)) => choose_refuge(&id),
        None => {}
    }
}

fn clear_or_blur_search() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(input) = summit_input(&document) else {
        return;
    };
    let open = document
        .get_element_by_id("summit-results")
        .is_some_and(|list| !list.has_attribute("hidden"));
    if !input.value().trim().is_empty() || open {
        input.set_value("");
        SEARCH_HL.with(|cell| cell.set(0));
        paint_search();
    } else {
        let _ = input.blur();
    }
}

fn choose_peak(id: u64) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let name = SEARCH_PEAKS.with(|peaks| {
        peaks
            .borrow()
            .iter()
            .find(|peak| peak.id == id)
            .map(|peak| peak.name_es.clone())
    });
    let Some(name) = name else {
        return;
    };
    if let Some(input) = summit_input(&document) {
        input.set_value(&name);
        let _ = input.set_attribute("aria-expanded", "false");
    }
    if let Some(list) = document.get_element_by_id("summit-results") {
        list.set_inner_html("");
        let _ = list.set_attribute("hidden", "");
    }
    request_select(Some(id));
    request_fly(id);
}

/// Like a summit: the name in the field, the list closed, the card opened
/// and a flight to the refuge.
fn choose_refuge(id: &str) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let name = SEARCH_REFUGES.with(|refuges| {
        refuges
            .borrow()
            .iter()
            .find(|refuge| refuge.id == id)
            .map(|refuge| refuge.name.clone())
    });
    let Some(name) = name else {
        return;
    };
    if let Some(input) = summit_input(&document) {
        input.set_value(&name);
        let _ = input.set_attribute("aria-expanded", "false");
    }
    if let Some(list) = document.get_element_by_id("summit-results") {
        list.set_inner_html("");
        let _ = list.set_attribute("hidden", "");
    }
    crate::refuges::push(crate::refuges::RefugeAction::Select(id.to_string()));
    crate::refuges::push(crate::refuges::RefugeAction::Fly(id.to_string()));
}

fn id_from_event(ev: &MouseEvent) -> Option<u64> {
    ev.target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|el| nearest_id(&el))
}

fn ancestor_id(el: &Element, id: &str) -> bool {
    let mut cur = Some(el.clone());
    while let Some(node) = cur {
        if node.id() == id {
            return true;
        }
        cur = node.parent_element();
    }
    false
}

fn nearest_id(el: &Element) -> Option<u64> {
    let mut cur = Some(el.clone());
    while let Some(node) = cur {
        if let Some(id) = node.get_attribute("data-id") {
            if let Ok(id) = id.parse::<u64>() {
                return Some(id);
            }
        }
        if node.id() == "labels" {
            break;
        }
        cur = node.parent_element();
    }
    None
}

fn selection_json(peak: Option<&Peak>) -> String {
    let Some(peak) = peak else {
        return "{\"id\":null}".to_string();
    };
    let local = peak
        .name_local
        .as_ref()
        .map(|name| js_string(name))
        .unwrap_or_else(|| "null".to_string());
    let alt = peak
        .display_altitude_m()
        .map(|altitude| altitude.to_string())
        .unwrap_or_else(|| "null".to_string());
    let source = peak
        .altitude_source()
        .map(|source| format!("\"{source}\""))
        .unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"id\":{},\"nameEs\":{},\"nameLocal\":{local},\"altitudeM\":{alt},\"altitudeSource\":{source},\"tier\":\"{}\"}}",
        peak.id,
        js_string(&peak.name_es),
        peak.tier.as_str()
    )
}

fn css_size(document: &Document) -> (u32, u32) {
    document
        .get_element_by_id("viewport")
        .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .map(|canvas| {
            (
                canvas.client_width().max(1) as u32,
                canvas.client_height().max(1) as u32,
            )
        })
        .unwrap_or((1280, 720))
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn js_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
