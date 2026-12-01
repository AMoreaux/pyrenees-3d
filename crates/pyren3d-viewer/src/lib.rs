//! Pyrénées 3D viewer.
//!
//! The wasm entry point is compiled only for `wasm32-unknown-unknown`. A native
//! `cargo test --workspace` therefore does not build the GPU stack.

#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod gpu;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(app::run());
}
