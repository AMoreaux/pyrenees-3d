//! Page side of « Découvrir » (US-27): the pill under « En ligne », the
//! left panel (filters and result list), the start marker and the
//! destination label on the map, the one fetch of the places extract, and
//! the dev hooks.
//!
//! Like `trails`, this module never touches the app state: it queues
//! [`DiscoverAction`]s for the next frame (`app_discover.rs`), and paints
//! what it is handed. Nothing here talks to the network but the static
//! extract: the estimate runs in the page, the profile stays on the device.

use std::cell::{Cell, RefCell};

use pyren3d_terrain::discover::{parse_discover_places, Place, DISCOVER_PLACES_URL};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, HtmlSelectElement, MouseEvent};

/// A request from the page, handled by the next frame.
#[derive(Clone, Debug, PartialEq)]
pub enum DiscoverAction {
    Toggle,
    /// Opens the panel, from this start when given (a place id or name,
    /// or `position`).
    Open(Option<String>),
    Close,
    SetStart(String),
    /// US-33: « Réinitialiser » (every filter and the sort back to default).
    Reset,
    DurationMin(u32),
    DurationMax(u32),
    AscentMax(u32),
    AltitudeMax(u32),
    /// Click on a grade pill (« T3 »): sets it, or clears it if it was set.
    Technicity(String),
    /// Click on a type or destination chip: flips it.
    Kind(String),
    Destination(String),
    /// US-29: « Point d'eau sur le parcours » flipped.
    Water,
    /// US-34: « Matériel technique » chip (`tous`, `aucun`, `crampons`,
    /// `crampons-piolet`).
    Gear(String),
    Sort(String),
    /// Row under the pointer (rank in the list).
    Hover(Option<usize>),
    /// Click on a row.
    Select(usize),
    Voir(usize),
    Realiste(usize),
    /// « Créer mon profil » (no profile: Tobler estimate).
    Profil,
    /// `pyren3dDecouvrirSet` / `pyren3dDecouvrirOpen` (JSON text).
    Debug(String),
}

thread_local! {
    static ACTIONS: RefCell<Vec<DiscoverAction>> = const { RefCell::new(Vec::new()) };
    static PLACES: RefCell<Option<Result<Vec<Place>, String>>> = const { RefCell::new(None) };
    static LOAD_STARTED: Cell<bool> = const { Cell::new(false) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{\"open\":false}"));
    static FILTERS_HTML: RefCell<String> = const { RefCell::new(String::new()) };
    static RESULTS_HTML: RefCell<String> = const { RefCell::new(String::new()) };
    static MARKERS: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

pub fn push(action: DiscoverAction) {
    ACTIONS.with(|queue| queue.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<DiscoverAction> {
    ACTIONS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

/// The parsed extract (or why it is missing), once.
pub fn take_places() -> Option<Result<Vec<Place>, String>> {
    PLACES.with(|slot| slot.borrow_mut().take())
}

/// One fetch of the small places extract (cols, car parks, lakes), the
/// first time the panel opens. A failure leaves refuges and summits.
pub fn load() {
    if LOAD_STARTED.with(|s| s.replace(true)) {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        let result = crate::trails::fetch_text(DISCOVER_PLACES_URL)
            .await
            .and_then(|text| parse_discover_places(&text));
        if let Err(err) = &result {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "cols, lacs et parkings indisponibles : {err}"
            )));
        }
        PLACES.with(|slot| *slot.borrow_mut() = Some(result));
    });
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

fn target_el(event: &Event) -> Option<Element> {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
}

fn closest(event: &Event, selector: &str) -> Option<Element> {
    target_el(event).and_then(|el| el.closest(selector).ok().flatten())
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

fn rank_of(el: &Element) -> Option<usize> {
    el.get_attribute("data-route")?.parse().ok()
}

pub fn wire(document: &web_sys::Document) {
    if let Some(pill) = document.get_element_by_id("discover-toggle") {
        listen(&pill, "click", |event: MouseEvent| {
            event.prevent_default();
            event.stop_propagation();
            push(DiscoverAction::Toggle);
            blur_after_click(&event);
        });
    }
    let Some(panel) = document.get_element_by_id("discover-panel") else {
        expose_hooks();
        return;
    };
    listen(&panel, "click", |event: MouseEvent| {
        let ev: &Event = event.as_ref();
        if let Some(button) = closest(ev, "[data-action]") {
            let rank = rank_of(&button);
            let action = match (button.get_attribute("data-action").as_deref(), rank) {
                (Some("close"), _) => Some(DiscoverAction::Close),
                (Some("reset"), _) => Some(DiscoverAction::Reset),
                (Some("voir"), Some(i)) => Some(DiscoverAction::Voir(i)),
                (Some("realiste"), Some(i)) => Some(DiscoverAction::Realiste(i)),
                (Some("profil"), _) => Some(DiscoverAction::Profil),
                _ => None,
            };
            if let Some(action) = action {
                event.prevent_default();
                event.stop_propagation();
                push(action);
                blur_after_click(&event);
            }
            return;
        }
        // US-33 (S-4): the accordion headers open and close in the page.
        if let Some(head) = closest(ev, "[data-acc-toggle]") {
            event.prevent_default();
            toggle_section(&head);
            return;
        }
        // The « Départ » combobox: an option chosen, or the arrow button.
        if let Some(opt) = closest(ev, "#dc-start-list [data-start]") {
            event.prevent_default();
            combo_choose(&opt);
            return;
        }
        // A click in the field opens the full list, its text selected.
        if let Some(input) = target_el(ev)
            .filter(|el| el.id() == "dc-start")
            .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
        {
            if !combo_is_open() {
                combo_filter("");
                combo_open();
                input.select();
            }
            return;
        }
        if closest(ev, "[data-combo=\"toggle\"]").is_some() {
            event.prevent_default();
            let open = combo_is_open();
            if open {
                combo_close();
            } else {
                combo_filter("");
                combo_open();
            }
            if let Some(input) = combo_input() {
                let _ = input.focus();
            }
            return;
        }
        let chip =
            |attr: &str| closest(ev, &format!("[{attr}]")).and_then(|el| el.get_attribute(attr));
        if let Some(g) = chip("data-tech") {
            push(DiscoverAction::Technicity(g));
        } else if let Some(k) = chip("data-kind") {
            push(DiscoverAction::Kind(k));
        } else if let Some(d) = chip("data-dest") {
            push(DiscoverAction::Destination(d));
        } else if chip("data-water").is_some() {
            push(DiscoverAction::Water);
        } else if let Some(g) = chip("data-gear") {
            push(DiscoverAction::Gear(g));
        } else if let Some(row) = closest(ev, "[data-route]") {
            if let Some(i) = rank_of(&row) {
                push(DiscoverAction::Select(i));
            }
            return;
        } else {
            return;
        }
        blur_after_click(&event);
    });
    listen(&panel, "input", |event: Event| {
        let Some(input) = target_el(&event).and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
        else {
            return;
        };
        if input.id() == "dc-start" {
            combo_filter(&input.value());
            combo_open();
            return;
        }
        let value: u32 = input.value().parse().unwrap_or(0);
        let action = match input.get_attribute("data-control").as_deref() {
            Some("dur-min") => DiscoverAction::DurationMin(value),
            Some("dur-max") => DiscoverAction::DurationMax(value),
            Some("up") => DiscoverAction::AscentMax(value),
            Some("alt") => DiscoverAction::AltitudeMax(value),
            _ => return,
        };
        push(action);
    });
    listen(&panel, "change", |event: Event| {
        let Some(select) = target_el(&event).and_then(|el| el.dyn_into::<HtmlSelectElement>().ok())
        else {
            return;
        };
        match select.get_attribute("data-control").as_deref() {
            Some("start") => push(DiscoverAction::SetStart(select.value())),
            Some("sort") => push(DiscoverAction::Sort(select.value())),
            _ => {}
        }
    });
    // The combobox keys: ↑ / ↓ move, Entrée chooses, Échap closes the list
    // (a second Échap closes the panel as before).
    listen(&panel, "keydown", |event: web_sys::KeyboardEvent| {
        let on_combo = target_el(event.as_ref()).is_some_and(|el| el.id() == "dc-start");
        if !on_combo {
            return;
        }
        match event.key().as_str() {
            "ArrowDown" | "ArrowUp" => {
                event.prevent_default();
                event.stop_propagation();
                if !combo_is_open() {
                    combo_filter("");
                    combo_open();
                }
                combo_move(if event.key() == "ArrowDown" { 1 } else { -1 });
            }
            "Enter" => {
                event.prevent_default();
                event.stop_propagation();
                if let Some(opt) = combo_active() {
                    combo_choose(&opt);
                } else if combo_is_open() {
                    combo_close();
                }
            }
            "Escape" if combo_is_open() => {
                event.prevent_default();
                event.stop_propagation();
                combo_close();
                combo_restore_text();
            }
            "Home" | "End" => {}
            _ => {
                // Typing stays in the field (no viewer shortcut).
                event.stop_propagation();
            }
        }
    });
    listen(&panel, "focusout", |event: web_sys::FocusEvent| {
        let leaving = target_el(event.as_ref()).is_some_and(|el| el.id() == "dc-start");
        if !leaving {
            return;
        }
        let inside = event
            .related_target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|el| el.closest("#dc-start-combo").ok().flatten())
            .is_some();
        if !inside {
            combo_close();
            combo_restore_text();
        }
    });
    listen(&panel, "pointerover", |event: Event| {
        let rank = closest(&event, "[data-route]").and_then(|row| rank_of(&row));
        push(DiscoverAction::Hover(rank));
    });
    listen(&panel, "pointerleave", |_event: Event| {
        push(DiscoverAction::Hover(None));
    });
    // US-33 (S-4): focusing the combobox selects its text, so typing
    // replaces the chosen start instead of adding to it.
    listen(&panel, "focusin", |event: Event| {
        if let Some(input) = target_el(&event)
            .filter(|el| el.id() == "dc-start")
            .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
        {
            input.select();
        }
    });
    listen(&panel, "focusin", |event: Event| {
        if let Some(rank) = closest(&event, "[data-route]").and_then(|row| rank_of(&row)) {
            push(DiscoverAction::Hover(Some(rank)));
        }
    });
    expose_hooks();
}

// --- US-33 (S-4): accordion and « Départ » combobox ------------------------

fn toggle_section(head: &Element) {
    let open = head.get_attribute("aria-expanded").as_deref() != Some("true");
    set_attr(head, "aria-expanded", if open { "true" } else { "false" });
    if let Some(body) = head
        .get_attribute("aria-controls")
        .and_then(|id| element(&id))
    {
        set_hidden(&body, !open);
    }
}

fn combo_input() -> Option<HtmlInputElement> {
    element("dc-start").and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
}

fn combo_is_open() -> bool {
    element("dc-start-list").is_some_and(|l| !l.has_attribute("hidden"))
}

fn combo_open() {
    if let Some(list) = element("dc-start-list") {
        set_hidden(&list, false);
    }
    if let Some(input) = combo_input() {
        set_attr(&input, "aria-expanded", "true");
    }
}

fn combo_close() {
    if let Some(list) = element("dc-start-list") {
        set_hidden(&list, true);
    }
    if let Some(input) = combo_input() {
        set_attr(&input, "aria-expanded", "false");
        let _ = input.remove_attribute("aria-activedescendant");
    }
    for opt in combo_options(false) {
        let _ = opt.class_list().remove_1("is-active");
    }
}

/// The options (`visible`: only those the filter keeps).
fn combo_options(visible: bool) -> Vec<Element> {
    let mut out = Vec::new();
    if let Some(list) = element("dc-start-list") {
        if let Ok(nodes) = list.query_selector_all("[data-start]") {
            for i in 0..nodes.length() {
                if let Some(el) = nodes.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                    if !visible || !el.has_attribute("hidden") {
                        out.push(el);
                    }
                }
            }
        }
    }
    out
}

/// Keeps the options whose folded name contains the folded `query`
/// (accent- and case-insensitive); group headers follow their options.
fn combo_filter(query: &str) {
    let q = pyren3d_terrain::fold_name(query.trim());
    let Some(list) = element("dc-start-list") else {
        return;
    };
    let mut shown_groups: Vec<String> = Vec::new();
    let mut any = false;
    for opt in combo_options(false) {
        let fold = opt.get_attribute("data-fold").unwrap_or_default();
        let keep = q.is_empty() || fold.contains(&q);
        set_hidden(&opt, !keep);
        let _ = opt.class_list().remove_1("is-active");
        if keep {
            any = true;
            shown_groups.push(opt.get_attribute("data-group").unwrap_or_default());
        }
    }
    if let Ok(heads) = list.query_selector_all(".dc-combo-group") {
        for i in 0..heads.length() {
            if let Some(el) = heads.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                let g = el.get_attribute("data-group").unwrap_or_default();
                set_hidden(&el, !shown_groups.contains(&g));
            }
        }
    }
    if let Ok(Some(empty)) = list.query_selector(".dc-combo-empty") {
        set_hidden(&empty, any);
    }
    if let Some(input) = combo_input() {
        let _ = input.remove_attribute("aria-activedescendant");
    }
}

fn combo_active() -> Option<Element> {
    combo_options(true)
        .into_iter()
        .find(|o| o.class_list().contains("is-active"))
}

fn combo_move(step: i32) {
    let opts = combo_options(true);
    if opts.is_empty() {
        return;
    }
    let current = opts
        .iter()
        .position(|o| o.class_list().contains("is-active"));
    let n = opts.len() as i32;
    let next = match current {
        Some(i) => (i as i32 + step).rem_euclid(n) as usize,
        None if step > 0 => 0,
        None => opts.len() - 1,
    };
    for (i, o) in opts.iter().enumerate() {
        let _ = o.class_list().toggle_with_force("is-active", i == next);
    }
    if let Some(input) = combo_input() {
        set_attr(&input, "aria-activedescendant", &opts[next].id());
    }
    // Keep the active option in view inside the list.
    if let (Some(html), Some(list)) = (
        opts[next].dyn_ref::<HtmlElement>(),
        element("dc-start-list"),
    ) {
        let (top, h) = (html.offset_top(), html.offset_height());
        let (scroll, view) = (list.scroll_top(), list.client_height());
        if top < scroll {
            list.set_scroll_top(top);
        } else if top + h > scroll + view {
            list.set_scroll_top(top + h - view);
        }
    }
}

fn combo_choose(opt: &Element) {
    let id = opt.get_attribute("data-start").unwrap_or_default();
    if let Some(input) = combo_input() {
        input.set_value(&opt.text_content().unwrap_or_default());
        set_attr(&input, "data-value", &id);
    }
    combo_close();
    combo_filter("");
    push(DiscoverAction::SetStart(id));
}

/// The field shows the chosen start again (after Échap or leaving it).
fn combo_restore_text() {
    let Some(input) = combo_input() else {
        return;
    };
    let id = input.get_attribute("data-value").unwrap_or_default();
    let text = combo_options(false)
        .into_iter()
        .find(|o| o.get_attribute("data-start").as_deref() == Some(id.as_str()))
        .and_then(|o| o.text_content())
        .unwrap_or_default();
    if input.value() != text {
        input.set_value(&text);
    }
    combo_filter("");
}

/// The combobox follows the state: chosen option, field text (unless the
/// user is typing in it).
fn sync_combo(start: &str) {
    let Some(input) = combo_input() else {
        return;
    };
    let mut text = String::new();
    for opt in combo_options(false) {
        let on = opt.get_attribute("data-start").as_deref() == Some(start);
        set_attr(&opt, "aria-selected", if on { "true" } else { "false" });
        if on {
            text = opt.text_content().unwrap_or_default();
        }
    }
    set_attr(&input, "data-value", start);
    let typing = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .is_some_and(|a| a.id() == "dc-start");
    if !typing && input.value() != text {
        input.set_value(&text);
    }
}

fn set_hidden(el: &Element, hidden: bool) {
    if hidden && !el.has_attribute("hidden") {
        let _ = el.set_attribute("hidden", "");
    } else if !hidden && el.has_attribute("hidden") {
        let _ = el.remove_attribute("hidden");
    }
}

/// US-34: the « Matériel technique » chips follow the filter.
pub fn sync_gear(current: &str) {
    let Some(panel) = element("discover-panel") else {
        return;
    };
    if let Ok(chips) = panel.query_selector_all("[data-gear]") {
        for k in 0..chips.length() {
            if let Some(el) = chips.item(k).and_then(|n| n.dyn_into::<Element>().ok()) {
                let on = el.get_attribute("data-gear").as_deref() == Some(current);
                set_attr(&el, "aria-pressed", if on { "true" } else { "false" });
            }
        }
    }
}

fn set_attr(el: &Element, name: &str, value: &str) {
    if el.get_attribute(name).as_deref() != Some(value) {
        let _ = el.set_attribute(name, value);
    }
}

fn set_text(id: &str, text: &str) {
    if let Some(el) = element(id) {
        if el.text_content().as_deref() != Some(text) {
            el.set_text_content(Some(text));
        }
    }
}

/// The pill (lit while the panel is open, placed under « En ligne » when
/// that pill shows) and the panel itself.
pub fn paint_open(open: bool) {
    if let Some(pill) = element("discover-toggle") {
        set_attr(&pill, "aria-expanded", if open { "true" } else { "false" });
    }
    if let Some(panel) = element("discover-panel") {
        set_hidden(&panel, !open);
    }
}

/// The filters part (rebuilt only when its markup changes: the list of
/// starts). Returns whether it was rebuilt.
pub fn paint_filters(html: &str) -> bool {
    let changed = FILTERS_HTML.with(|last| {
        let mut last = last.borrow_mut();
        let changed = *last != html;
        if changed {
            *last = html.to_string();
        }
        changed
    });
    if changed {
        if let Some(panel) = element("discover-panel") {
            panel.set_inner_html(html);
        }
        RESULTS_HTML.with(|last| last.borrow_mut().clear());
    }
    changed
}

/// The result list.
pub fn paint_results(html: &str) {
    let changed = RESULTS_HTML.with(|last| {
        let mut last = last.borrow_mut();
        let changed = *last != html;
        if changed {
            *last = html.to_string();
        }
        changed
    });
    if changed {
        if let Some(list) = element("dc-results") {
            list.set_inner_html(html);
        }
    }
}

/// Values of the controls, as the state has them.
pub struct Controls<'a> {
    pub start: &'a str,
    pub start_note: Option<&'a str>,
    pub duration_label: &'a str,
    pub duration: (u32, u32, u32),
    pub duration_text: &'a str,
    pub ascent: u32,
    pub ascent_text: &'a str,
    pub altitude: u32,
    pub altitude_text: &'a str,
    pub technicity: Option<&'a str>,
    pub kinds: [(&'a str, bool); 3],
    pub destinations: [(&'a str, bool); 4],
    /// US-29: the water switch.
    pub water: bool,
    /// US-33 (S-4): the accordion headers.
    pub summaries: &'a [pyren3d_terrain::discover::ui::SectionSummary],
}

fn set_input(id: &str, value: u32) {
    if let Some(input) = element(id).and_then(|el| el.dyn_into::<HtmlInputElement>().ok()) {
        let v = value.to_string();
        if input.value() != v {
            input.set_value(&v);
        }
    }
}

/// Syncs the controls (after a hook or a reset; a user's own gesture is
/// already there).
pub fn sync_controls(c: &Controls<'_>) {
    sync_combo(c.start);
    // US-33 (S-4): the section headers (summary and count badge).
    for sum in c.summaries {
        set_text(&format!("dc-acc-{}-sum", sum.key), &sum.text);
        let id = format!("dc-acc-{}-count", sum.key);
        set_text(&id, &sum.count.to_string());
        if let Some(el) = element(&id) {
            set_hidden(&el, sum.count == 0);
            set_attr(
                &el,
                "aria-label",
                &match sum.count {
                    0 => String::new(),
                    1 => "1 filtre actif".to_string(),
                    n => format!("{n} filtres actifs"),
                },
            );
        }
    }
    if let Some(note) = element("dc-start-note") {
        set_hidden(&note, c.start_note.is_none());
    }
    set_text("dc-start-note", c.start_note.unwrap_or(""));
    set_text("dc-dur-label", c.duration_label);
    set_input("dc-dur-min", c.duration.0);
    set_input("dc-dur-max", c.duration.1);
    set_text("dc-dur-value", c.duration_text);
    if let Some(fill) = element("dc-dur-fill") {
        let top = f64::from(c.duration.2.max(1));
        let a = f64::from(c.duration.0) / top * 100.0;
        let b = f64::from(c.duration.1) / top * 100.0;
        set_attr(
            &fill,
            "style",
            &format!("left:{a:.1}%;width:{:.1}%", (b - a).max(0.0)),
        );
    }
    set_input("dc-up", c.ascent);
    set_text("dc-up-value", c.ascent_text);
    set_input("dc-alt", c.altitude);
    set_text("dc-alt-value", c.altitude_text);
    let Some(panel) = element("discover-panel") else {
        return;
    };
    let press = |selector: &str, attr: &str, on: &dyn Fn(&str) -> bool| {
        if let Ok(list) = panel.query_selector_all(selector) {
            for i in 0..list.length() {
                if let Some(el) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                    let key = el.get_attribute(attr).unwrap_or_default();
                    set_attr(&el, "aria-pressed", if on(&key) { "true" } else { "false" });
                }
            }
        }
    };
    press("[data-tech]", "data-tech", &|g| c.technicity == Some(g));
    press("[data-kind]", "data-kind", &|k| {
        c.kinds.iter().any(|(key, on)| *key == k && *on)
    });
    press("[data-dest]", "data-dest", &|k| {
        c.destinations.iter().any(|(key, on)| *key == k && *on)
    });
    if let Some(sw) = element("dc-water") {
        set_attr(&sw, "aria-checked", if c.water { "true" } else { "false" });
    }
}

/// The start marker and the destination label of the route in focus, at
/// CSS pixel positions, or hidden.
pub fn paint_markers(start: Option<(f32, f32)>, dest: Option<(f32, f32, &str)>) {
    let start_style = start
        .map(|(x, y)| format!("transform:translate({x:.0}px,{y:.0}px)"))
        .unwrap_or_default();
    let dest_style = dest
        .map(|(x, y, _)| format!("transform:translate({x:.0}px,{y:.0}px)"))
        .unwrap_or_default();
    let changed = MARKERS.with(|last| {
        let mut last = last.borrow_mut();
        let changed = last.0 != start_style || last.1 != dest_style;
        if changed {
            *last = (start_style.clone(), dest_style.clone());
        }
        changed
    });
    if let Some(label) = dest.map(|d| d.2) {
        set_text("discover-dest-label", label);
    }
    if !changed {
        return;
    }
    if let Some(el) = element("discover-start") {
        set_hidden(&el, start.is_none());
        set_attr(&el, "style", &start_style);
    }
    if let Some(el) = element("discover-dest") {
        set_hidden(&el, dest.is_none());
        set_attr(&el, "style", &dest_style);
    }
}

/// Places the pill under « En ligne » when that pill shows.
pub fn paint_pill_slot() {
    let online_pill_shown = element("mp-toggle").is_some_and(|p| !p.has_attribute("hidden"));
    if let Some(pill) = element("discover-toggle") {
        set_attr(
            &pill,
            "class",
            if online_pill_shown {
                "is-under-online"
            } else {
                ""
            },
        );
    }
}

fn stringify(value: &JsValue) -> String {
    if value.is_undefined() || value.is_null() {
        return "{}".to_string();
    }
    if let Some(s) = value.as_string() {
        // A bare string is a start.
        return serde_json::json!({ "start": s }).to_string();
    }
    js_sys::JSON::stringify(value)
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_else(|| "{}".to_string())
}

/// Hooks for screenshots and manual tests:
/// * `pyren3dDecouvrirOpen(opts?)`: opens the panel (`{start}` or a start);
/// * `pyren3dDecouvrirSet({start, filters, reset, sort, hover, select,
///   voir, realiste, close})`;
/// * `pyren3dDecouvrirInfo()`: JSON of the panel, its routes and the map;
/// * `pyren3dDecouvrirHover(i)`: the row in focus (`null` or −1: none).
fn expose_hooks() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let open = Closure::<dyn FnMut(JsValue)>::new(|opts: JsValue| {
        let mut v: serde_json::Value =
            serde_json::from_str(&stringify(&opts)).unwrap_or_else(|_| serde_json::json!({}));
        v["open"] = serde_json::Value::Bool(true);
        push(DiscoverAction::Debug(v.to_string()));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dDecouvrirOpen".into(), open.as_ref());
    open.forget();
    let set = Closure::<dyn FnMut(JsValue)>::new(|opts: JsValue| {
        push(DiscoverAction::Debug(stringify(&opts)));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dDecouvrirSet".into(), set.as_ref());
    set.forget();
    let info =
        Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|slot| slot.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dDecouvrirInfo".into(), info.as_ref());
    info.forget();
    let hover = Closure::<dyn FnMut(JsValue)>::new(|i: JsValue| {
        let rank = i.as_f64().filter(|v| *v >= 0.0).map(|v| v as usize);
        push(DiscoverAction::Hover(rank));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dDecouvrirHover".into(), hover.as_ref());
    hover.forget();
}
