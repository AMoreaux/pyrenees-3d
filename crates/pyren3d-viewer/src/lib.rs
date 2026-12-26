//! Hérisson viewer.
//!
//! The wasm entry point is compiled only for `wasm32-unknown-unknown`. A native
//! `cargo test --workspace` therefore does not build the GPU stack.

#[cfg(any(target_arch = "wasm32", test))]
mod adventure_breath;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_camera;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_clock;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_encounter;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_fog;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_follow;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_gaze;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_gestures;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_headlamps;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_labels;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_ledge;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_motion;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_playback;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_poles;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_powder;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_route;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_scramble;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_scree;
#[cfg(any(target_arch = "wasm32", test))]
mod adventure_spindrift;
#[cfg(any(target_arch = "wasm32", test))]
mod bivouac;
#[cfg(any(target_arch = "wasm32", test))]
mod blender;
#[cfg(any(target_arch = "wasm32", test))]
mod buildings;
#[cfg(any(target_arch = "wasm32", test))]
mod celestial;
#[cfg(any(target_arch = "wasm32", test))]
mod cinema;
#[cfg(any(target_arch = "wasm32", test))]
mod cinema_range;
#[cfg(any(target_arch = "wasm32", test))]
mod crown;
#[cfg(any(target_arch = "wasm32", test))]
mod diorama;
#[cfg(any(target_arch = "wasm32", test))]
mod effort_pose;
#[cfg(test)]
mod exploration_bench;
#[cfg(any(target_arch = "wasm32", test))]
mod exploration_perf;
#[cfg(any(target_arch = "wasm32", test))]
mod footprints;
#[cfg(any(target_arch = "wasm32", test))]
mod gps_ribbon;
#[cfg(any(target_arch = "wasm32", test))]
mod graphics;
#[cfg(any(target_arch = "wasm32", test))]
mod illustration;
#[cfg(any(target_arch = "wasm32", test))]
mod lake_relief;
#[cfg(any(target_arch = "wasm32", test))]
mod lidar;
#[cfg(any(target_arch = "wasm32", test))]
mod meteors;
#[cfg(any(target_arch = "wasm32", test))]
mod nature;
#[cfg(any(target_arch = "wasm32", test))]
mod near_relief;
#[cfg(any(target_arch = "wasm32", test))]
mod outfit;
#[cfg(any(target_arch = "wasm32", test))]
mod parenthese;
#[cfg(any(target_arch = "wasm32", test))]
mod personal_camp;
mod project;
#[cfg(any(target_arch = "wasm32", test))]
mod proximity;
#[cfg(any(target_arch = "wasm32", test))]
mod race_camera;
#[cfg(any(target_arch = "wasm32", test))]
mod race_gate;
#[cfg(any(target_arch = "wasm32", test))]
mod ridge_palette;
#[cfg(any(target_arch = "wasm32", test))]
mod seasons;
mod shadow_fit;
#[cfg(any(target_arch = "wasm32", test))]
mod snowpack;
#[cfg(any(target_arch = "wasm32", test))]
mod storm;
#[cfg(any(target_arch = "wasm32", test))]
mod terrain_pack;

#[cfg(target_arch = "wasm32")]
mod account;
#[cfg(target_arch = "wasm32")]
mod app;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    // startup.js installs the same resolver used for browser preloads.
    #[wasm_bindgen(js_namespace = window, js_name = pyren3dAssetUrl)]
    fn asset_url(path: &str) -> String;
}

#[cfg(target_arch = "wasm32")]
mod backend;
#[cfg(target_arch = "wasm32")]
mod discover;
#[cfg(target_arch = "wasm32")]
mod fauna_gpu;
#[cfg(target_arch = "wasm32")]
mod gpu;
#[cfg(target_arch = "wasm32")]
mod lighting;
#[cfg(target_arch = "wasm32")]
mod multiplayer;
#[cfg(target_arch = "wasm32")]
mod ortho;
#[cfg(target_arch = "wasm32")]
mod ortho_gpu;
#[cfg(target_arch = "wasm32")]
mod others_gpu;
#[cfg(target_arch = "wasm32")]
mod overlay;
#[cfg(target_arch = "wasm32")]
mod precip_gpu;
#[cfg(target_arch = "wasm32")]
mod profil;
#[cfg(target_arch = "wasm32")]
mod race_gate_gpu;
#[cfg(target_arch = "wasm32")]
mod refuges;
#[cfg(target_arch = "wasm32")]
mod relief;
#[cfg(target_arch = "wasm32")]
mod runner_gpu;
#[cfg(target_arch = "wasm32")]
mod sac;
#[cfg(target_arch = "wasm32")]
mod shadow;
#[cfg(target_arch = "wasm32")]
mod sortie;
#[cfg(target_arch = "wasm32")]
mod store;
#[cfg(target_arch = "wasm32")]
mod sync;
#[cfg(target_arch = "wasm32")]
mod tracks;
#[cfg(any(test, target_arch = "wasm32"))]
mod trail_actions;
#[cfg(target_arch = "wasm32")]
mod trail_mode;
#[cfg(target_arch = "wasm32")]
mod trails;
#[cfg(target_arch = "wasm32")]
mod trails_gpu;
#[cfg(target_arch = "wasm32")]
mod vegetation;
#[cfg(target_arch = "wasm32")]
mod vegetation_gpu;
#[cfg(target_arch = "wasm32")]
mod water;
#[cfg(target_arch = "wasm32")]
mod waterways_gpu;
#[cfg(target_arch = "wasm32")]
mod weather;

#[cfg(target_arch = "wasm32")]
pub fn start_viewer() {
    // A panic inside the WebGPU bindings aborts the Wasm instance. Normal
    // device loss keeps the simulation running and never takes this path.
    std::panic::set_hook(Box::new(|info| {
        if info.location().is_some_and(|p| p.file().contains("/wgpu-"))
            || info.to_string().contains("GPUDevice")
        {
            if let (Some(window), Ok(event)) = (
                web_sys::window(),
                web_sys::Event::new("pyren3d-render-aborted"),
            ) {
                let _ = window.dispatch_event(&event);
            }
        }
        console_error_panic_hook::hook(info);
    }));
    wasm_bindgen_futures::spawn_local(app::run());
}

/// Account and profile only. Linking a separate binary keeps the GPU,
/// the terrain catalogue and the animation loop out of the athlete sheet.
#[cfg(target_arch = "wasm32")]
pub fn start_athlete() {
    console_error_panic_hook::set_once();
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        account::wire(&document);
        profil::wire(&document);
        wasm_bindgen_futures::spawn_local(account::boot_athlete());
    }
}

/// JSON for the selected summit, or `{"id":null}`. The same payload is the
/// `detail` of the `pyren3d-peak-selected` event on `window`.
#[cfg(target_arch = "wasm32")]
pub fn selected_peak() -> String {
    overlay::selected_json()
}
