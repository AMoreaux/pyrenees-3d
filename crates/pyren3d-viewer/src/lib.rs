//! Pyrénées 3D viewer.
//!
//! The wasm entry point is compiled only for `wasm32-unknown-unknown`. A native
//! `cargo test --workspace` therefore does not build the GPU stack.

mod project;
mod shadow_fit;

#[cfg(target_arch = "wasm32")]
mod account;
#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod backend;
#[cfg(target_arch = "wasm32")]
mod discover;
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
mod photo_store;
#[cfg(target_arch = "wasm32")]
mod photos;
#[cfg(target_arch = "wasm32")]
mod precip_gpu;
#[cfg(target_arch = "wasm32")]
mod profil;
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
mod weather;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(app::run());
}

/// JSON for the selected summit, or `{"id":null}`. The same payload is the
/// `detail` of the `pyren3d-peak-selected` event on `window`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = selectedPeak)]
pub fn selected_peak() -> String {
    overlay::selected_json()
}
