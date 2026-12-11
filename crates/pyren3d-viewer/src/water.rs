//! Page side of the water points (US-29): the one fetch of the static
//! extract (`assets/water-points.geojson`, © OpenStreetMap contributors,
//! ODbL), the DOM markers (a small blue drop; a hollow drop for « potabilité
//! non garantie ») and the hook `pyren3dWaterInfo()`.
//!
//! Like `refuges`, this module never touches the app state: it hands the
//! parsed extract to the next frame (`app_water.rs`) and paints what it is
//! told. The markers exist only in the Trail Réaliste, within 500 m of the
//! runner: no permanent layer in the other modes.

use std::cell::RefCell;

use pyren3d_terrain::physio::points_eau::{parse_water_points, WaterPoint, WATER_POINTS_URL};
use wasm_bindgen::prelude::*;
use web_sys::Element;

thread_local! {
    static LOADED: RefCell<Option<Result<Vec<WaterPoint>, String>>> = const { RefCell::new(None) };
    static INFO_JSON: RefCell<String> = RefCell::new(String::from("{\"loaded\":false}"));
}

/// The parsed extract (or why it is missing), once.
pub fn take_loaded() -> Option<Result<Vec<WaterPoint>, String>> {
    LOADED.with(|slot| slot.borrow_mut().take())
}

/// One fetch, parsed off the frame loop. A failure only leaves the Réaliste
/// without water points (and the Découvrir filter without matches).
pub fn load() {
    wasm_bindgen_futures::spawn_local(async {
        let result = crate::trails::fetch_text(WATER_POINTS_URL)
            .await
            .and_then(|text| parse_water_points(&text));
        if let Err(err) = &result {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "points d’eau indisponibles : {err}"
            )));
        }
        LOADED.with(|slot| *slot.borrow_mut() = Some(result));
    });
}

const DROP: &str = r#"<svg class="wp-svg" viewBox="0 0 16 20" aria-hidden="true"><path d="M8 1 C8 1 2 9 2 13 a6 6 0 0 0 12 0 C14 9 8 1 8 1 Z"/></svg>"#;

/// One marker per point in `#water-markers`, hidden until placed.
pub fn create_markers(points: &[WaterPoint]) -> Vec<Element> {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return Vec::new();
    };
    let Some(host) = document.get_element_by_id("water-markers") else {
        return Vec::new();
    };
    points
        .iter()
        .filter_map(|p| {
            let el = document.create_element("span").ok()?;
            let class = if p.potable { "wp" } else { "wp is-ng" };
            let _ = el.set_attribute("class", class);
            let _ = el.set_attribute("data-water", &p.id);
            let label = if p.potable {
                p.title()
            } else {
                format!(
                    "{} · {}",
                    p.title(),
                    pyren3d_terrain::physio::hydratation_ui::NON_GARANTIE
                )
            };
            let _ = el.set_attribute("title", &label);
            let _ = el.set_attribute("aria-label", &label);
            let _ = el.set_attribute("hidden", "");
            el.set_inner_html(DROP);
            let _ = host.append_child(&el);
            Some(el)
        })
        .collect()
}

/// Moves a marker (drop tip on the anchor), or hides it.
pub fn paint_marker(el: &Element, at: Option<(f32, f32)>) {
    match at {
        Some((x, y)) => {
            let style = format!("--x:{x:.1}px;--y:{y:.1}px");
            if el.get_attribute("style").as_deref() != Some(style.as_str()) {
                let _ = el.set_attribute("style", &style);
            }
            if el.has_attribute("hidden") {
                let _ = el.remove_attribute("hidden");
            }
        }
        None => {
            if !el.has_attribute("hidden") {
                let _ = el.set_attribute("hidden", "");
            }
        }
    }
}

pub fn set_info_json(json: String) {
    INFO_JSON.with(|slot| *slot.borrow_mut() = json);
}

/// `window.pyren3dWaterInfo()` (JSON): extract loaded, count, markers shown,
/// the nearest point.
pub fn expose_hooks() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO_JSON.with(|s| s.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dWaterInfo".into(), info.as_ref());
    info.forget();
}
