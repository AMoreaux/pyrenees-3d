//! US-33 « Passe UX globale »: the per-frame part of the HUD changes that
//! read the app state — the terrain loading bar (S-5, relief and
//! orthophoto tiles in flight), and `body[data-hud]` so that U in the
//! Réaliste hides the « Profil » pill like the rest of the HUD (S-2).
//! The drawer, the welcome card and `pyren3dUxInfo` live in `ux.js`.

use std::cell::{Cell, RefCell};

use pyren3d_terrain::ux::{LoadProgress, LoadView};
use wasm_bindgen::prelude::*;

use super::App;

thread_local! {
    static LOAD: RefCell<LoadProgress> = RefCell::new(LoadProgress::default());
    /// Last painted (visible, per-mille), to touch the DOM only on change.
    static PAINTED: Cell<Option<(bool, u32)>> = const { Cell::new(None) };
    static HUD_HIDDEN: Cell<Option<bool>> = const { Cell::new(None) };
    static INFO: RefCell<String> = RefCell::new(String::from(
        r#"{"visible":true,"progress":0,"loaded":0,"requested":0}"#,
    ));
}

fn element(id: &str) -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

fn paint_load(v: &LoadView) {
    let key = (v.visible, (v.progress * 1_000.0).round() as u32);
    if PAINTED.with(Cell::get) == Some(key) {
        return;
    }
    PAINTED.with(|p| p.set(Some(key)));
    INFO.with(|i| {
        *i.borrow_mut() = serde_json::json!({
            "visible": v.visible,
            "progress": (v.progress * 1_000.0).round() / 1_000.0,
            "loaded": v.loaded,
            "requested": v.requested,
        })
        .to_string();
    });
    let Some(bar) = element("load-bar") else {
        return;
    };
    let _ = bar.set_attribute("data-visible", if v.visible { "true" } else { "false" });
    let _ = bar.set_attribute("data-state", "run");
    let _ = bar.set_attribute(
        "style",
        &format!("--load-p:{:.3}", if v.visible { v.progress } else { 1.0 }),
    );
    let _ = bar.set_attribute("aria-valuenow", &format!("{:.0}", v.progress * 100.0));
}

/// `pyren3dLoadingInfo()`: `{visible, progress, loaded, requested}`.
pub(super) fn expose_hooks(window: &web_sys::Window) {
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(window, &"pyren3dLoadingInfo".into(), info.as_ref());
    info.forget();
}

impl App {
    /// Once per frame, after the loaders asked for their tiles.
    pub(super) fn ux_frame(&mut self) {
        let in_flight = self.relief_in_flight() + self.gpu.ortho.in_flight();
        let now_s = js_sys::Date::now() / 1_000.0;
        let view = LOAD.with(|l| l.borrow_mut().update(in_flight, now_s));
        paint_load(&view);
        let hidden = self.trail_realiste_active() && self.trail_realiste_hidden();
        if HUD_HIDDEN.with(Cell::get) != Some(hidden) {
            HUD_HIDDEN.with(|h| h.set(Some(hidden)));
            if let Some(body) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.body())
            {
                let _ = body.set_attribute("data-hud", if hidden { "off" } else { "on" });
            }
        }
    }
}
