//! « Météo » (US-30) in the page: the « Du jour / Scénario » selector in
//! Habillage, the Réaliste pill, the Open-Meteo request (browser `fetch`,
//! timeout by `AbortController`), the per-cell cache in `localStorage`, the
//! credit, and the `window` hooks `pyren3dMeteoInfo()` and
//! `pyren3dMeteoSet({ mode, scenario, offline, inject, clearCache,
//! series, reducedMotion })` (US-35: `series` injects a synthetic live
//! hourly series, e.g. `{ scenario: 'averse-orageuse', stormHours: [13] }`
//! — a scenario's rows on today's date as a live forecast with the codes
//! 95 at those hours — or `{ startS, elevation, rows: [[t, rh, mm, rain,
//! snow cm, cloud, wind, dir, gust, code], …] }`; `null` clears it).
//!
//! Every rule (cells, 1 h cache, throttle, fallback, formulas, texts) lives
//! in `pyren3d_terrain::weather`; this file only talks to the browser. No
//! key, no Supabase: the request goes straight to Open-Meteo (CORS `*`).

use std::cell::{Cell, RefCell};

use pyren3d_terrain::weather::cache::{
    Cache, Choice, CACHE_STORAGE_KEY, CHOICE_STORAGE_KEY, TIMEOUT_MS,
};
use pyren3d_terrain::weather::openmeteo::{forecast_url, parse, Reading, FORECAST_ENDPOINT};
use pyren3d_terrain::weather::{CellKey, MeteoParams, ScenarioId};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Document, Element, HtmlElement, KeyboardEvent};

/// What the page asked since the last frame.
pub enum MeteoAction {
    Choose(Choice),
    /// Debug hook: behave as if the network were down (or not).
    Offline(bool),
    /// Debug hook: an Open-Meteo answer, used as a fresh live answer for
    /// the current cell (headless tests without network).
    Inject(String),
    ClearCache,
    /// US-35 debug hook: a synthetic live series (`None` clears it).
    Series(Option<String>),
    /// US-35 debug hook: force `prefers-reduced-motion` (`None`: the
    /// browser's).
    ReducedMotion(Option<bool>),
}

type FetchResult = (CellKey, Result<Reading, String>, f64);

thread_local! {
    static ACTIONS: RefCell<Vec<MeteoAction>> = const { RefCell::new(Vec::new()) };
    static RESULTS: RefCell<Vec<FetchResult>> = const { RefCell::new(Vec::new()) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{}"));
    static CURRENT: Cell<Choice> = const { Cell::new(Choice::Live) };
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// The remembered choice (« Du jour » by default, choice 6.8).
pub fn stored_choice() -> Choice {
    Choice::parse(
        storage()
            .and_then(|s| s.get_item(CHOICE_STORAGE_KEY).ok().flatten())
            .as_deref(),
    )
}

/// The cached answers, shared by visitors and accounts on this browser.
pub fn stored_cache() -> Cache {
    Cache::from_json(
        storage()
            .and_then(|s| s.get_item(CACHE_STORAGE_KEY).ok().flatten())
            .as_deref(),
    )
}

pub fn store_cache(cache: &Cache) {
    if let Some(s) = storage() {
        let _ = s.set_item(CACHE_STORAGE_KEY, &cache.to_json());
    }
}

pub fn clear_stored_cache() {
    if let Some(s) = storage() {
        let _ = s.remove_item(CACHE_STORAGE_KEY);
    }
}

fn store_choice(choice: Choice) {
    if let Some(s) = storage() {
        let _ = s.set_item(CHOICE_STORAGE_KEY, &choice.stored_value());
    }
}

pub fn take_actions() -> Vec<MeteoAction> {
    ACTIONS.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

pub fn take_results() -> Vec<FetchResult> {
    RESULTS.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

pub fn publish_info(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
}

pub fn browser_online() -> bool {
    web_sys::window().is_none_or(|w| w.navigator().on_line())
}

fn push(action: MeteoAction) {
    ACTIONS.with(|a| a.borrow_mut().push(action));
}

fn choose(choice: Choice) {
    CURRENT.with(|c| c.set(choice));
    store_choice(choice);
    push(MeteoAction::Choose(choice));
    paint_choice(choice);
}

/// US-35: the Sac's chips choose like the Habillage selector (`live` or a
/// scenario key; anything else is ignored).
pub fn choose_key(key: &str) {
    match key {
        "live" => choose(Choice::Live),
        k => {
            if let Some(id) = ScenarioId::from_key(k) {
                choose(Choice::Scenario(id));
            }
        }
    }
}

fn key_of(choice: Choice) -> &'static str {
    match choice {
        Choice::Live => "live",
        Choice::Scenario(id) => id.key(),
    }
}

fn choice_of(key: &str) -> Option<Choice> {
    if key == "live" {
        return Some(Choice::Live);
    }
    ScenarioId::from_key(key).map(Choice::Scenario)
}

const KEYS: [&str; 6] = ["live", "beau-froid", "chaud", "vent-fort", "pluie", "neige"];

/// Hooks the selector and the `window` functions; returns the remembered
/// choice for the first frame.
pub fn wire(document: &Document) -> Choice {
    let choice = stored_choice();
    CURRENT.with(|c| c.set(choice));
    paint_choice(choice);
    if let Some(group) = document.get_element_by_id("meteo-choices") {
        let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
            let Some(button) = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|el| el.closest("[data-meteo]").ok().flatten())
            else {
                return;
            };
            if let Some(c) = choice_of(&button.get_attribute("data-meteo").unwrap_or_default()) {
                choose(c);
            }
            // A mouse click should not keep the keyboard (arrows fly).
            if event.detail() > 0 {
                if let Some(html) = button.dyn_ref::<HtmlElement>() {
                    let _ = html.blur();
                }
            }
        });
        let _ = group.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
        let keys = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            let index = KEYS
                .iter()
                .position(|k| *k == key_of(CURRENT.with(Cell::get)))
                .unwrap_or(0);
            let next = match event.key().as_str() {
                "ArrowRight" | "ArrowDown" => (index + 1) % KEYS.len(),
                "ArrowLeft" | "ArrowUp" => (index + KEYS.len() - 1) % KEYS.len(),
                "Home" => 0,
                "End" => KEYS.len() - 1,
                _ => return,
            };
            // Keep the arrows from flying the camera.
            event.prevent_default();
            event.stop_propagation();
            if let Some(c) = choice_of(KEYS[next]) {
                choose(c);
            }
            if let Some(button) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| {
                    d.query_selector(&format!("#meteo-choices [data-meteo=\"{}\"]", KEYS[next]))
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
    wire_hooks();
    choice
}

fn wire_hooks() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|j| j.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dMeteoInfo".into(), info.as_ref());
    info.forget();
    // `{ mode: 'live' | 'scenario', scenario: 'pluie', offline: bool,
    //    inject: {…Open-Meteo answer…} | '…', clearCache: true }`.
    let set = Closure::<dyn FnMut(JsValue) -> bool>::new(|opts: JsValue| {
        let text = js_sys::JSON::stringify(&opts)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            return false;
        };
        let mut understood = false;
        if v["clearCache"].as_bool() == Some(true) {
            clear_stored_cache();
            push(MeteoAction::ClearCache);
            understood = true;
        }
        if let Some(off) = v["offline"].as_bool() {
            push(MeteoAction::Offline(off));
            understood = true;
        }
        match (v["mode"].as_str(), v["scenario"].as_str()) {
            (Some("live"), _) => {
                choose(Choice::Live);
                understood = true;
            }
            (_, Some(key)) => match ScenarioId::from_key(key) {
                Some(id) => {
                    choose(Choice::Scenario(id));
                    understood = true;
                }
                None => return false,
            },
            (Some(_), None) => return false,
            (None, None) => {}
        }
        match &v["series"] {
            serde_json::Value::Null if v.get("series").is_some() => {
                push(MeteoAction::Series(None));
                understood = true;
            }
            serde_json::Value::Object(_) => {
                push(MeteoAction::Series(Some(v["series"].to_string())));
                understood = true;
            }
            _ => {}
        }
        match &v["reducedMotion"] {
            serde_json::Value::Bool(b) => {
                push(MeteoAction::ReducedMotion(Some(*b)));
                understood = true;
            }
            serde_json::Value::Null if v.get("reducedMotion").is_some() => {
                push(MeteoAction::ReducedMotion(None));
                understood = true;
            }
            _ => {}
        }
        match &v["inject"] {
            serde_json::Value::Null => {}
            serde_json::Value::String(s) => {
                push(MeteoAction::Inject(s.clone()));
                understood = true;
            }
            other => {
                push(MeteoAction::Inject(other.to_string()));
                understood = true;
            }
        }
        understood
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dMeteoSet".into(), set.as_ref());
    set.forget();
}

/// US-35: the synthetic live series of the hook (issued `now_ms`).
pub fn series_from_hook(
    text: &str,
    now_ms: f64,
) -> Option<pyren3d_terrain::weather::WeatherSeries> {
    use pyren3d_terrain::fantome::tz::{paris_civil, paris_to_utc};
    use pyren3d_terrain::weather::openmeteo::HourRow;
    use pyren3d_terrain::weather::series::SeriesOrigin;
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let origin = SeriesOrigin::Live { issued_ms: now_ms };
    if let Some(key) = v["scenario"].as_str() {
        let id = ScenarioId::from_key(key)?;
        let today = paris_civil((now_ms / 1_000.0) as i64);
        let day = paris_to_utc(today.y, today.mo, today.d, 0, 0);
        let src = pyren3d_terrain::weather::WeatherSeries::scenario(id, day);
        let storms: Vec<i64> = v["stormHours"]
            .as_array()
            .map(|a| a.iter().filter_map(|h| h.as_i64()).collect())
            .unwrap_or_default();
        let rows: Vec<HourRow> = src
            .rows()
            .iter()
            .enumerate()
            .map(|(i, r)| HourRow {
                code: if storms.contains(&(i as i64)) {
                    95
                } else {
                    r.code
                },
                ..*r
            })
            .collect();
        return Some(pyren3d_terrain::weather::WeatherSeries::from_rows(
            origin,
            src.cells[0].elevation_m,
            rows,
        ));
    }
    let start = v["startS"].as_i64()?;
    let elevation = v["elevation"].as_f64().unwrap_or(2_000.0);
    let rows: Vec<HourRow> = v["rows"]
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let a = r.as_array()?;
            let f = |k: usize| a.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
            Some(HourRow {
                time_s: start + i as i64 * 3_600,
                t_c: f(0),
                rh_pct: f(1),
                precip_mm: f(2),
                rain_mm: f(3),
                snowfall_cm: f(4),
                cloud_pct: f(5),
                wind_kmh: f(6),
                wind_dir_deg: f(7),
                gust_kmh: f(8),
                code: f(9) as u16,
                visibility_m: a.get(10).and_then(|x| x.as_f64()),
            })
        })
        .collect();
    (rows.len() >= 2)
        .then(|| pyren3d_terrain::weather::WeatherSeries::from_rows(origin, elevation, rows))
}

/// Starts the request of a cell (the throttle already allowed it); the
/// answer is picked up by [`take_results`] on a later frame.
pub fn start_fetch(cell: CellKey) {
    let (lat, lon) = cell.center();
    let url = forecast_url(FORECAST_ENDPOINT, lat, lon);
    wasm_bindgen_futures::spawn_local(async move {
        let result = fetch_reading(&url).await;
        if let Err(e) = &result {
            // Once per failure, and failures back off (5 to 60 min).
            web_sys::console::info_1(&JsValue::from_str(&format!(
                "Météo : Open-Meteo indisponible ({e}) ; dernières données ou scénario Beau froid"
            )));
        }
        RESULTS.with(|r| r.borrow_mut().push((cell, result, js_sys::Date::now())));
    });
}

async fn fetch_reading(url: &str) -> Result<Reading, String> {
    let window = web_sys::window().ok_or("pas de fenêtre")?;
    let controller = web_sys::AbortController::new().map_err(|_| "AbortController".to_string())?;
    let abort = controller.clone();
    let timeout = Closure::once_into_js(move || abort.abort());
    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        timeout.unchecked_ref(),
        TIMEOUT_MS as i32,
    );
    let init = web_sys::RequestInit::new();
    init.set_signal(Some(&controller.signal()));
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    let response = JsFuture::from(window.fetch_with_str_and_init(url, &init))
        .await
        .map_err(|_| "réseau injoignable ou délai dépassé".to_string())?;
    let response: web_sys::Response = response
        .dyn_into()
        .map_err(|_| "réponse inattendue".to_string())?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(|_| "lecture".to_string())?)
        .await
        .map_err(|_| "lecture interrompue".to_string())?
        .as_string()
        .unwrap_or_default();
    let recent = MeteoParams::v1().grip.recent_hours;
    match parse(&text, recent) {
        Ok(r) if response.ok() => Ok(r),
        Ok(_) => Err(format!("HTTP {status}")),
        Err(e) if response.ok() => Err(e),
        Err(e) => Err(format!("HTTP {status} : {e}")),
    }
}

fn document() -> Option<Document> {
    web_sys::window()?.document()
}

fn paint_choice(choice: Choice) {
    let Some(doc) = document() else {
        return;
    };
    if let Ok(list) = doc.query_selector_all("#meteo-choices [data-meteo]") {
        for i in 0..list.length() {
            let Some(el) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                continue;
            };
            let on = el.get_attribute("data-meteo").as_deref() == Some(key_of(choice));
            let _ = el.set_attribute("aria-checked", if on { "true" } else { "false" });
            let _ = el.set_attribute("tabindex", if on { "0" } else { "-1" });
        }
    }
    if let Some(el) = doc.get_element_by_id("meteo-value") {
        el.set_text_content(Some(pyren3d_terrain::weather::ui::choice_label(choice)));
    }
}

/// The lines of the Habillage block; `warn` flags the source line (old
/// data, fallback).
pub fn paint_block(summary: &str, source: &str, warn: bool) {
    let Some(doc) = document() else {
        return;
    };
    if let Some(el) = doc.get_element_by_id("meteo-summary") {
        el.set_text_content(Some(summary));
    }
    if let Some(el) = doc.get_element_by_id("meteo-source") {
        el.set_text_content(Some(source));
        let _ = el.set_attribute("data-warn", if warn { "true" } else { "false" });
    }
}

/// The Réaliste pill (`None`: hidden).
pub fn paint_pill(html: Option<&str>) {
    let Some(el) = document().and_then(|d| d.get_element_by_id("meteo-pill")) else {
        return;
    };
    match html {
        Some(h) => {
            el.set_inner_html(h);
            let _ = el.remove_attribute("hidden");
        }
        None => {
            let _ = el.set_attribute("hidden", "");
        }
    }
}

/// The weather credit in the attribution line, while a value is shown.
pub fn show_credit(visible: bool) {
    if let Some(el) = document().and_then(|d| d.get_element_by_id("credit-meteo")) {
        if visible {
            let _ = el.remove_attribute("hidden");
        } else {
            let _ = el.set_attribute("hidden", "");
        }
    }
}
