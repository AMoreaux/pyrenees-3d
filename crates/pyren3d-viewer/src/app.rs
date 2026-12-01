//! Load the quadtree, fly the camera, and draw. The product chrome (search,
//! peak cards, credits panel) is a separate UI track; this file only keeps the
//! canvas, the mandatory attribution, and a readable failure state.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use futures_util::future::join_all;
use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    build_mesh, decode_u16_le, select_tiles, QuadtreeLayout, TileId, TileIndex,
    ENCODING_U16_DECIMETERS, FORMAT_NAME, FORMAT_VERSION,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, KeyboardEvent, PointerEvent, WheelEvent};

use crate::gpu::{self, Gpu, GpuMesh};

const LOD_SPLIT: f64 = 4.0;
const EYE_CLEARANCE_M: f32 = 25.0;

#[derive(Clone, Copy)]
struct Camera {
    position: Vec3,
    heading_deg: f32,
    pitch_deg: f32,
    fov_y_deg: f32,
}

struct App {
    canvas: HtmlCanvasElement,
    gpu: Gpu,
    layout: QuadtreeLayout,
    camera: Camera,
    home: Camera,
    reference_elevation: f64,
    heights: HashMap<TileId, Vec<u16>>,
    meshes: HashMap<TileId, GpuMesh>,
    keys: HashSet<String>,
    dragging: bool,
    last_x: f32,
    last_y: f32,
    wheel: f32,
    last_time: f64,
    presented: bool,
    elevation_min: f32,
}

pub async fn run() {
    if let Err(err) = boot().await {
        show_fatal(&err);
        web_sys::console::error_1(&JsValue::from_str(&err));
    }
}

async fn boot() -> Result<(), String> {
    if !webgl2_available() {
        return Err(
            "WebGL2 is not available in this browser. Pyrénées 3D needs WebGL2. Update the browser or enable hardware acceleration.".into(),
        );
    }
    let canvas = canvas()?;
    set_status("Starting WebGL2…");
    let gpu = gpu::init(canvas.clone()).await?;
    set_status("Loading the Maladeta quadtree…");
    let index = load_index().await?;
    if index.format != FORMAT_NAME || index.format_version != FORMAT_VERSION {
        return Err(format!(
            "unsupported tile index {} v{}",
            index.format, index.format_version
        ));
    }
    if index.encoding != ENCODING_U16_DECIMETERS {
        return Err(format!("unsupported height encoding {}", index.encoding));
    }
    let layout = index.layout();
    let (heights, meshes) = load_tiles(&gpu, &layout, index.samples).await?;
    let home = initial_camera(&layout);
    let reference = f64::from((index.elevation_min_m + index.elevation_max_m) * 0.5);
    set_status(&format!(
        "Maladeta · {:.0}–{:.0} m · drag to look · WASD to fly · Shift faster · H reset",
        index.elevation_min_m, index.elevation_max_m
    ));
    let app = App {
        canvas,
        gpu,
        layout,
        camera: home,
        home,
        reference_elevation: reference,
        heights,
        meshes,
        keys: HashSet::new(),
        dragging: false,
        last_x: 0.0,
        last_y: 0.0,
        wheel: 0.0,
        last_time: now_ms(),
        presented: false,
        elevation_min: index.elevation_min_m,
    };
    start_loop(app);
    Ok(())
}

fn initial_camera(layout: &QuadtreeLayout) -> Camera {
    // North of the Besurta, looking south toward the Aneto. See the UI spec.
    let (x, z) = layout.projection.to_local(0.660, 42.712);
    Camera {
        position: Vec3::new(x as f32, 4_100.0, z as f32),
        heading_deg: 185.0,
        pitch_deg: -10.0,
        fov_y_deg: 55.0,
    }
}

fn start_loop(app: App) {
    let state = Rc::new(RefCell::new(app));
    listen(&state);

    let frame = Rc::new(RefCell::new(None::<Closure<dyn FnMut(f64)>>));
    let frame_slot = frame.clone();
    let state_loop = state.clone();
    *frame_slot.borrow_mut() = Some(Closure::wrap(Box::new(move |time: f64| {
        state_loop.borrow_mut().frame(time);
        let window = web_sys::window().expect("window");
        let _ = window.request_animation_frame(
            frame
                .borrow()
                .as_ref()
                .expect("frame closure")
                .as_ref()
                .unchecked_ref(),
        );
    }) as Box<dyn FnMut(f64)>));
    let window = web_sys::window().expect("window");
    let _ = window.request_animation_frame(
        frame_slot
            .borrow()
            .as_ref()
            .expect("frame closure")
            .as_ref()
            .unchecked_ref(),
    );
}

fn listen(state: &Rc<RefCell<App>>) {
    let window = web_sys::window().expect("window");
    let canvas = state.borrow().canvas.clone();

    let keys = state.clone();
    let keydown = Closure::wrap(Box::new(move |event: KeyboardEvent| {
        let code = event.code();
        if is_flight_key(&code) {
            event.prevent_default();
        }
        keys.borrow_mut().keys.insert(code);
    }) as Box<dyn FnMut(_)>);
    let _ = window.add_event_listener_with_callback("keydown", keydown.as_ref().unchecked_ref());
    keydown.forget();

    let keys = state.clone();
    let keyup = Closure::wrap(Box::new(move |event: KeyboardEvent| {
        keys.borrow_mut().keys.remove(&event.code());
    }) as Box<dyn FnMut(_)>);
    let _ = window.add_event_listener_with_callback("keyup", keyup.as_ref().unchecked_ref());
    keyup.forget();

    let pointer = state.clone();
    let down = Closure::wrap(Box::new(move |event: PointerEvent| {
        if event.button() != 0 {
            return;
        }
        let mut app = pointer.borrow_mut();
        app.dragging = true;
        app.last_x = event.client_x() as f32;
        app.last_y = event.client_y() as f32;
        let _ = app.canvas.set_pointer_capture(event.pointer_id());
    }) as Box<dyn FnMut(_)>);
    let _ = canvas.add_event_listener_with_callback("pointerdown", down.as_ref().unchecked_ref());
    down.forget();

    let pointer = state.clone();
    let move_cb = Closure::wrap(Box::new(move |event: PointerEvent| {
        let mut app = pointer.borrow_mut();
        if !app.dragging {
            return;
        }
        let x = event.client_x() as f32;
        let y = event.client_y() as f32;
        let dx = x - app.last_x;
        let dy = y - app.last_y;
        app.last_x = x;
        app.last_y = y;
        app.camera.heading_deg -= dx * 0.12;
        app.camera.pitch_deg = (app.camera.pitch_deg - dy * 0.10).clamp(-85.0, 80.0);
    }) as Box<dyn FnMut(_)>);
    let _ =
        canvas.add_event_listener_with_callback("pointermove", move_cb.as_ref().unchecked_ref());
    move_cb.forget();

    let pointer = state.clone();
    let up = Closure::wrap(Box::new(move |_event: PointerEvent| {
        pointer.borrow_mut().dragging = false;
    }) as Box<dyn FnMut(_)>);
    let _ = window.add_event_listener_with_callback("pointerup", up.as_ref().unchecked_ref());
    up.forget();

    let wheel_state = state.clone();
    let wheel = Closure::wrap(Box::new(move |event: WheelEvent| {
        event.prevent_default();
        wheel_state.borrow_mut().wheel += event.delta_y() as f32;
    }) as Box<dyn FnMut(_)>);
    let options = web_sys::AddEventListenerOptions::new();
    options.set_passive(false);
    let _ = canvas.add_event_listener_with_callback_and_add_event_listener_options(
        "wheel",
        wheel.as_ref().unchecked_ref(),
        &options,
    );
    wheel.forget();
}

impl App {
    fn frame(&mut self, time_ms: f64) {
        let dt = ((time_ms - self.last_time) / 1000.0).clamp(0.0, 0.1) as f32;
        self.last_time = time_ms;
        self.resize_if_needed();
        self.fly(dt);
        let aspect = self.gpu_aspect();
        let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
        let (view_proj, inv_view_proj) = self.camera.matrices(aspect, ground);
        let selected = select_tiles(
            &self.layout,
            f64::from(self.camera.position.x),
            f64::from(self.camera.position.y),
            f64::from(self.camera.position.z),
            self.reference_elevation,
            LOD_SPLIT,
        );
        let meshes: Vec<&GpuMesh> = selected
            .iter()
            .filter_map(|id| self.meshes.get(id))
            .collect();
        if self
            .gpu
            .render(view_proj, inv_view_proj, self.camera.position, &meshes)
            && !self.presented
        {
            self.presented = true;
            if let Some(window) = web_sys::window() {
                let _ = js_sys::Reflect::set(&window, &"__pyren3dReady".into(), &JsValue::TRUE);
            }
        }
    }

    fn resize_if_needed(&mut self) {
        let (width, height) = pixel_size(&self.canvas);
        self.canvas.set_width(width);
        self.canvas.set_height(height);
        // Gpu stores the configured size. Reconfigure when the canvas changes.
        // Reading it back would need a getter; compare against the canvas and
        // always configure when the attribute we just wrote differs from the
        // last size kept on the canvas dataset.
        let key = format!("{width}x{height}");
        let previous = self.canvas.dataset().get("px").unwrap_or_default();
        if previous != key {
            self.gpu.resize(width, height);
            let _ = self.canvas.dataset().set("px", &key);
        }
    }

    fn gpu_aspect(&self) -> f32 {
        let (w, h) = pixel_size(&self.canvas);
        w as f32 / h.max(1) as f32
    }

    fn fly(&mut self, dt: f32) {
        if self.keys.contains("KeyH") {
            self.camera = self.home;
        }
        let heading = self.camera.heading_deg.to_radians();
        let pitch = self.camera.pitch_deg.to_radians();
        let forward = Vec3::new(
            heading.sin() * pitch.cos(),
            pitch.sin(),
            heading.cos() * pitch.cos(),
        );
        let right = Vec3::new(heading.cos(), 0.0, -heading.sin());
        let mut wish = Vec3::ZERO;
        if self.down("KeyW") || self.down("ArrowUp") {
            wish += forward;
        }
        if self.down("KeyS") || self.down("ArrowDown") {
            wish -= forward;
        }
        if self.down("KeyD") || self.down("ArrowRight") {
            wish += right;
        }
        if self.down("KeyA") || self.down("ArrowLeft") {
            wish -= right;
        }
        if self.down("KeyE") || self.down("Space") {
            wish += Vec3::Y;
        }
        if self.down("KeyQ") || self.down("KeyC") {
            wish -= Vec3::Y;
        }
        let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
        let clearance = (self.camera.position.y - ground).max(1.0);
        let mut speed = (0.5 * clearance).clamp(20.0, 1_200.0);
        if self.down("ShiftLeft") || self.down("ShiftRight") {
            speed *= 3.0;
        }
        if self.down("AltLeft") || self.down("AltRight") {
            speed *= 0.25;
        }
        if wish.length_squared() > 1e-8 {
            self.camera.position += wish.normalize() * speed * dt;
        }
        if self.wheel.abs() > 0.0 {
            let step = (clearance * 0.02).clamp(6.0, 250.0);
            self.camera.position += forward * (-self.wheel) * step * 0.01;
            self.wheel = 0.0;
        }
        let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
        let floor = ground + EYE_CLEARANCE_M;
        if self.camera.position.y < floor {
            self.camera.position.y = floor;
        }
        if self.camera.position.y > 7_000.0 {
            self.camera.position.y = 7_000.0;
        }
    }

    fn down(&self, code: &str) -> bool {
        self.keys.contains(code)
    }

    fn ground_at(&self, x: f32, z: f32) -> f32 {
        self.layout
            .sample_elevation(&self.heights, f64::from(x), f64::from(z))
            .unwrap_or(self.elevation_min)
    }
}

impl Camera {
    fn matrices(&self, aspect: f32, ground: f32) -> (Mat4, Mat4) {
        let heading = self.heading_deg.to_radians();
        let pitch = self.pitch_deg.to_radians();
        let forward = Vec3::new(
            heading.sin() * pitch.cos(),
            pitch.sin(),
            heading.cos() * pitch.cos(),
        );
        let view = Mat4::look_at_rh(self.position, self.position + forward, Vec3::Y);
        let clearance = (self.position.y - ground).max(1.0);
        let near = (clearance * 0.04).clamp(0.4, 50.0);
        let proj = Mat4::perspective_rh(
            self.fov_y_deg.to_radians(),
            aspect.max(0.05),
            near,
            80_000.0,
        );
        let view_proj = proj * view;
        (view_proj, view_proj.inverse())
    }
}

async fn load_index() -> Result<TileIndex, String> {
    let bytes = fetch_bytes("tiles/index.json").await?;
    serde_json::from_slice(&bytes).map_err(|err| {
        format!("tiles/index.json is missing or invalid ({err}). Generate it with pyren3d-dem, then restart trunk serve.")
    })
}

async fn load_tiles(
    gpu: &Gpu,
    layout: &QuadtreeLayout,
    samples: u32,
) -> Result<(HashMap<TileId, Vec<u16>>, HashMap<TileId, GpuMesh>), String> {
    let ids = layout.all_tiles();
    let total = ids.len();
    let mut heights = HashMap::with_capacity(total);
    let mut done = 0usize;
    for chunk in ids.chunks(24) {
        let sample_count = (samples * samples) as usize;
        let futs = chunk.iter().copied().map(|id| async move {
            let url = format!("tiles/{}/{}/{}.u16", id.level, id.x, id.y);
            let bytes = fetch_bytes(&url).await?;
            let decoded =
                decode_u16_le(&bytes, sample_count).map_err(|err| format!("{url}: {err}"))?;
            Ok::<_, String>((id, decoded))
        });
        for item in join_all(futs).await {
            let (id, decoded) = item?;
            heights.insert(id, decoded);
        }
        done += chunk.len();
        set_status(&format!("Loading terrain {done}/{total}"));
    }
    set_status("Building terrain meshes…");
    let mut meshes = HashMap::with_capacity(total);
    for id in &ids {
        let tile = heights
            .get(id)
            .ok_or_else(|| format!("missing tile {id}"))?;
        let cpu = build_mesh(layout, *id, tile).map_err(|err| format!("mesh {id}: {err}"))?;
        meshes.insert(*id, gpu.upload_mesh(&cpu));
    }
    Ok((heights, meshes))
}

async fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let window = web_sys::window().ok_or_else(|| "no window".to_string())?;
    let value = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|err| format!("fetch {url}: {err:?}"))?;
    let response: web_sys::Response = value
        .dyn_into()
        .map_err(|_| format!("fetch {url}: response was not a Response"))?;
    if !response.ok() {
        return Err(format!("GET {url} returned HTTP {}", response.status()));
    }
    let buffer = wasm_bindgen_futures::JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| format!("read {url}: {err:?}"))?,
    )
    .await
    .map_err(|err| format!("read {url}: {err:?}"))?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

fn webgl2_available() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let Some(document) = window.document() else {
        return false;
    };
    let Ok(element) = document.create_element("canvas") else {
        return false;
    };
    let Ok(canvas) = element.dyn_into::<HtmlCanvasElement>() else {
        return false;
    };
    matches!(canvas.get_context("webgl2"), Ok(Some(_)))
}

fn canvas() -> Result<HtmlCanvasElement, String> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| "no document".to_string())?;
    let element = document
        .get_element_by_id("viewport")
        .ok_or_else(|| "missing #viewport canvas".to_string())?;
    element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| "#viewport is not a canvas".to_string())
}

fn pixel_size(canvas: &HtmlCanvasElement) -> (u32, u32) {
    let dpr = web_sys::window()
        .map(|window| window.device_pixel_ratio())
        .unwrap_or(1.0);
    let width = (canvas.client_width() as f64 * dpr).round() as u32;
    let height = (canvas.client_height() as f64 * dpr).round() as u32;
    (width.max(1), height.max(1))
}

fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now())
        .unwrap_or(0.0)
}

fn set_status(text: &str) {
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("status"))
    {
        element.set_text_content(Some(text));
    }
}

fn show_fatal(text: &str) {
    set_status("");
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    if let Some(element) = document.get_element_by_id("fatal") {
        element.set_text_content(Some(text));
        let _ = element.remove_attribute("hidden");
    }
}

fn is_flight_key(code: &str) -> bool {
    matches!(
        code,
        "KeyW"
            | "KeyA"
            | "KeyS"
            | "KeyD"
            | "KeyQ"
            | "KeyE"
            | "KeyC"
            | "KeyH"
            | "Space"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
    )
}
