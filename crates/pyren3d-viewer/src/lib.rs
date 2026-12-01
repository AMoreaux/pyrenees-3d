//! Maladeta viewer. The native build only exposes a name; the WebGL2 app is
//! the wasm target Trunk compiles.

pub fn viewer_name() -> &'static str {
    "pyren3d-viewer"
}

#[cfg(target_arch = "wasm32")]
mod gpu;

#[cfg(target_arch = "wasm32")]
mod app {
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;

    use glam::{Vec2, Vec3};
    use pyren3d_dem::{
        altitude_tooltip, fly_axis, occluded_by_ridge, opening_view, peaks_from_geojson,
        perspective_wgpu, project_to_screen, view_matrix, FlyAxis, HeightGrid, LabelInput,
        LabelLayout, LabelMode, LeaderStyle, LocalFrame, Peak, PlacedLabel,
    };
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    use web_sys::{CustomEvent, CustomEventInit, Document, Element, HtmlCanvasElement, MouseEvent};
    use winit::platform::web::WindowBuilderExtWebSys;
    use winit::{
        event::{ElementState, Event, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
        event_loop::EventLoop,
        keyboard::{KeyCode, PhysicalKey},
        window::{Window, WindowBuilder},
    };

    use super::gpu::{Gpu, Uniforms};

    const PEAKS_JSON: &str = include_str!("../../../data/peaks.geojson");
    const DEM: &[u8] = include_bytes!("../../../data/terrain/dem.pyr");

    struct Ui {
        hover: Option<u64>,
        select: Option<u64>,
        select_dirty: bool,
    }

    thread_local! {
        static UI: RefCell<Ui> = RefCell::new(Ui { hover: None, select: None, select_dirty: false });
        static SELECTED_JSON: RefCell<String> = RefCell::new("{\"id\":null}".into());
    }

    pub fn selected_peak() -> String {
        SELECTED_JSON.with(|s| s.borrow().clone())
    }

    pub fn start() {
        console_error_panic_hook::set_once();
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(err) = run().await {
                show_fallback(&err);
            }
        });
    }

    struct Sim {
        grid: HeightGrid,
        frame: LocalFrame,
        peaks: Vec<Peak>,
        anchors: Vec<f32>,
        eye: Vec3,
        heading: f32,
        pitch: f32,
        fov_y: f32,
        keys: HashSet<String>,
        shift: bool,
        slow: bool,
        dragging: bool,
        last_cursor: Option<(f64, f64)>,
        dragged: f64,
        layout: LabelLayout,
        last_ms: f64,
        dom: HashMap<u64, Element>,
    }

    async fn run() -> Result<(), String> {
        let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or("document missing")?;
        let canvas = document
            .get_element_by_id("terrain")
            .ok_or("canvas #terrain missing")?
            .dyn_into::<HtmlCanvasElement>()
            .map_err(|_| "canvas #terrain is not a canvas")?;
        let _ = canvas.set_attribute("tabindex", "0");
        let window = WindowBuilder::new()
            .with_canvas(Some(canvas.clone()))
            .build(&event_loop)
            .map_err(|e| e.to_string())?;
        let window: &'static Window = Box::leak(Box::new(window));

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::GL,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("surface: {e}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
            })
            .await
            .ok_or_else(|| "WebGL2 est indisponible dans ce navigateur.".to_string())?;
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("pyren3d"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                        .using_resolution(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                },
                None,
            )
            .await
            .map_err(|e| format!("WebGL2 : {e}"))?;

        let grid = HeightGrid::read_pyr(DEM)?;
        let frame = LocalFrame::MALADETA;
        let peaks = peaks_from_geojson(PEAKS_JSON)?;
        let anchors: Vec<f32> = peaks
            .iter()
            .map(|p| {
                grid.anchor_m(p.lon, p.lat)
                    .unwrap_or(p.display_altitude_m().unwrap_or(0.0) as f32)
            })
            .collect();
        let pose = pose_from_hash().unwrap_or_else(opening_view);
        let eye_d = frame.enu(pose.lon, pose.lat, pose.height_m);
        let (css_w, css_h, dpr) = css_size(&canvas);
        let gpu = Gpu::new(
            surface,
            adapter,
            device,
            queue,
            physical(css_w, dpr),
            physical(css_h, dpr),
            &grid,
            &frame,
        );
        wire_dom(&document);

        let mut sim = Sim {
            grid,
            frame,
            peaks,
            anchors,
            eye: Vec3::new(eye_d.x as f32, eye_d.y as f32, eye_d.z as f32),
            heading: pose.heading_deg,
            pitch: pose.pitch_deg,
            fov_y: pose.fov_y_deg,
            keys: HashSet::new(),
            shift: false,
            slow: false,
            dragging: false,
            last_cursor: None,
            dragged: 0.0,
            layout: LabelLayout::new(),
            last_ms: now_ms(),
            dom: HashMap::new(),
        };
        let mut gpu = gpu;
        let canvas = Rc::new(canvas);
        window.request_redraw();

        event_loop
            .run(move |event, target| match event {
                Event::WindowEvent { event, .. } => match event {
                    WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                        let (w, h, dpr) = css_size(&canvas);
                        gpu.resize(physical(w, dpr), physical(h, dpr));
                        window.request_redraw();
                    }
                    WindowEvent::KeyboardInput { event, .. } => on_key(&mut sim, event),
                    WindowEvent::MouseInput { state, button, .. } => {
                        if button == MouseButton::Left {
                            let _ = canvas.focus();
                            if state == ElementState::Pressed {
                                sim.dragging = true;
                                sim.dragged = 0.0;
                            } else if sim.dragging {
                                sim.dragging = false;
                                if sim.dragged < 5.0 {
                                    UI.with(|ui| {
                                        let mut ui = ui.borrow_mut();
                                        ui.select = None;
                                        ui.select_dirty = true;
                                    });
                                }
                            }
                        }
                    }
                    WindowEvent::CursorMoved { position, .. } => {
                        if let Some((lx, ly)) = sim.last_cursor {
                            if sim.dragging {
                                let dx = position.x - lx;
                                let dy = position.y - ly;
                                sim.dragged += dx.abs() + dy.abs();
                                let dpr = canvas_dpr();
                                sim.heading += (dx as f32) * 0.16 / dpr;
                                sim.pitch =
                                    (sim.pitch - (dy as f32) * 0.12 / dpr).clamp(-85.0, 80.0);
                            }
                        }
                        sim.last_cursor = Some((position.x, position.y));
                    }
                    WindowEvent::MouseWheel { delta, .. } => {
                        let lines = match delta {
                            MouseScrollDelta::LineDelta(_, y) => y,
                            MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                        };
                        dolly(&mut sim, lines);
                    }
                    WindowEvent::CloseRequested => target.exit(),
                    WindowEvent::RedrawRequested => {
                        frame_tick(&mut sim, &mut gpu, &canvas);
                        window.request_redraw();
                    }
                    _ => {}
                },
                _ => {}
            })
            .map_err(|e| e.to_string())
    }

    fn on_key(sim: &mut Sim, event: KeyEvent) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        let down = event.state == ElementState::Pressed;
        match code {
            KeyCode::ShiftLeft | KeyCode::ShiftRight => sim.shift = down,
            KeyCode::AltLeft | KeyCode::AltRight => sim.slow = down,
            _ => {}
        }
        if event.repeat {
            return;
        }
        if let Some(name) = code_name(code) {
            if down {
                sim.keys.insert(name.to_string());
            } else {
                sim.keys.remove(name);
            }
        }
    }

    fn frame_tick(sim: &mut Sim, gpu: &mut Gpu, canvas: &HtmlCanvasElement) {
        let now = now_ms();
        let dt = ((now - sim.last_ms) / 1000.0).clamp(0.0, 0.05) as f32;
        sim.last_ms = now;
        integrate(sim, dt);
        UI.with(|ui| {
            let mut ui = ui.borrow_mut();
            if ui.select_dirty {
                sim.layout.select(ui.select);
                ui.select_dirty = false;
                publish_selection(&sim.peaks, ui.select);
            }
        });
        let hover = UI.with(|ui| ui.borrow().hover);

        let (css_w, css_h, _) = css_size(canvas);
        let aspect = (css_w as f32 / css_h.max(1) as f32).max(0.2);
        let view = view_matrix(sim.eye, sim.heading, sim.pitch);
        let proj = perspective_wgpu(sim.fov_y.to_radians(), aspect, 4.0, 80_000.0);
        let vp = proj * view;
        let viewport = Vec2::new(css_w as f32, css_h as f32);

        let mut inputs = Vec::with_capacity(sim.peaks.len());
        for (peak, &anchor_h) in sim.peaks.iter().zip(sim.anchors.iter()) {
            let world_d = sim.frame.enu(peak.lon, peak.lat, f64::from(anchor_h));
            let world = Vec3::new(world_d.x as f32, world_d.y as f32, world_d.z as f32);
            let distance = sim.eye.distance(world);
            let projected = project_to_screen(vp, world, viewport);
            let (x, y, on_screen) = match projected {
                Some(p)
                    if p.x > -80.0
                        && p.y > -80.0
                        && p.x < viewport.x + 80.0
                        && p.y < viewport.y + 80.0 =>
                {
                    (p.x, p.y, true)
                }
                Some(p) => (p.x, p.y, false),
                None => (0.0, 0.0, false),
            };
            let occluded = on_screen
                && occluded_by_ridge(&sim.grid, &sim.frame, sim.eye, peak.lon, peak.lat, anchor_h);
            inputs.push(LabelInput::from_peak(
                peak, x, y, distance, occluded, on_screen,
            ));
        }
        let placed = sim
            .layout
            .place(&inputs, (viewport.x, viewport.y), now as f32, hover);
        sync_labels(sim, &placed);
        let ready = placed
            .iter()
            .any(|p| matches!(p.mode, LabelMode::Label | LabelMode::Ghost));
        if ready {
            if let Some(body) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.body())
            {
                let _ = body.set_attribute("data-labels", "ready");
            }
        }

        let selected = selection_xz(sim);
        gpu.draw(&Uniforms {
            view_proj: vp.to_cols_array_2d(),
            sun: sun_dir(),
            selected,
            camera: [sim.eye.x, sim.eye.y, sim.eye.z, viewport.y.max(1.0)],
        });
    }

    fn selection_xz(sim: &Sim) -> [f32; 4] {
        let Some(id) = sim.layout.selected() else {
            return [0.0, 0.0, 150.0, 0.0];
        };
        let Some(peak) = sim.peaks.iter().find(|p| p.id == id) else {
            return [0.0, 0.0, 150.0, 0.0];
        };
        let p = sim.frame.enu(peak.lon, peak.lat, 0.0);
        [p.x as f32, p.z as f32, 150.0, 1.0]
    }

    fn integrate(sim: &mut Sim, dt: f32) {
        let heading = sim.heading.to_radians();
        let pitch = sim.pitch.to_radians();
        let forward = Vec3::new(
            heading.sin() * pitch.cos(),
            pitch.sin(),
            heading.cos() * pitch.cos(),
        );
        let right = Vec3::new(heading.cos(), 0.0, -heading.sin());
        let mut wish = Vec3::ZERO;
        for code in &sim.keys {
            match fly_axis(code) {
                Some(FlyAxis::Forward) => wish += forward,
                Some(FlyAxis::Back) => wish -= forward,
                Some(FlyAxis::Left) => wish -= right,
                Some(FlyAxis::Right) => wish += right,
                Some(FlyAxis::Up) => wish += Vec3::Y,
                Some(FlyAxis::Down) => wish -= Vec3::Y,
                None => {}
            }
        }
        if wish.length_squared() > 0.0 {
            let (lon, lat) = sim.frame.lonlat(f64::from(sim.eye.x), f64::from(sim.eye.z));
            let ground = sim
                .grid
                .sample_lonlat(lon, lat)
                .unwrap_or(sim.eye.y - 200.0);
            let agl = (sim.eye.y - ground).max(1.0);
            let mut speed = (0.5 * agl).clamp(20.0, 1200.0);
            if sim.shift {
                speed *= 3.0;
            }
            if sim.slow {
                speed *= 0.25;
            }
            sim.eye += wish.normalize() * speed * dt;
        }
        clamp_height(sim);
    }

    fn dolly(sim: &mut Sim, lines: f32) {
        let heading = sim.heading.to_radians();
        let pitch = sim.pitch.to_radians();
        let forward = Vec3::new(
            heading.sin() * pitch.cos(),
            pitch.sin(),
            heading.cos() * pitch.cos(),
        );
        let (lon, lat) = sim.frame.lonlat(f64::from(sim.eye.x), f64::from(sim.eye.z));
        let ground = sim
            .grid
            .sample_lonlat(lon, lat)
            .unwrap_or(sim.eye.y - 200.0);
        let speed = (0.5 * (sim.eye.y - ground).max(1.0)).clamp(20.0, 1200.0);
        sim.eye += forward * lines * speed * 0.35;
        clamp_height(sim);
    }

    fn clamp_height(sim: &mut Sim) {
        let (lon, lat) = sim.frame.lonlat(f64::from(sim.eye.x), f64::from(sim.eye.z));
        if let Some(ground) = sim.grid.sample_lonlat(lon, lat) {
            if sim.eye.y < ground + 25.0 {
                sim.eye.y = ground + 25.0;
            }
        }
        if sim.eye.y > 7000.0 {
            sim.eye.y = 7000.0;
        }
    }

    fn sync_labels(sim: &mut Sim, placed: &[PlacedLabel]) {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let Some(host) = document.get_element_by_id("labels") else {
            return;
        };
        let mut live = HashSet::new();
        let mut svg = String::new();
        for label in placed {
            live.insert(label.anchor_id);
            let el = sim.dom.entry(label.anchor_id).or_insert_with(|| {
                let el = document.create_element("div").expect("div");
                el.set_inner_html(r#"<button class="dot" type="button"><span class="mark"></span><span class="ring"></span></button><div class="card"></div>"#);
                host.append_child(&el).ok();
                el
            });
            paint_label(el, label, sim.layout.selected());
            if matches!(label.mode, LabelMode::Label | LabelMode::Ghost) {
                svg.push_str(&leader_path(label));
            }
        }
        sim.dom.retain(|id, el| {
            if live.contains(id) {
                true
            } else {
                el.remove();
                false
            }
        });
        if let Some(leaders) = document.get_element_by_id("leaders") {
            let (w, h, _) = css_size_doc(&document);
            let _ = leaders.set_attribute("width", &w.to_string());
            let _ = leaders.set_attribute("height", &h.to_string());
            let _ = leaders.set_attribute("viewBox", &format!("0 0 {w} {h}"));
            leaders.set_inner_html(&svg);
        }
    }

    fn paint_label(el: &Element, label: &PlacedLabel, selected: Option<u64>) {
        let tier = label
            .members
            .first()
            .map(|m| m.tier.as_str())
            .unwrap_or("D");
        let mode = match label.mode {
            LabelMode::Label => "mode-label",
            LabelMode::Ghost => "mode-ghost",
            LabelMode::GhostDot => "mode-ghostdot",
            LabelMode::Dot | LabelMode::Hidden => "mode-dot",
        };
        let selected_here = label.members.iter().any(|m| selected == Some(m.id));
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
        let mut s = format!("{:?} {} {}", label.mode, label.show_local, label.font_px);
        for m in &label.members {
            let on = selected == Some(m.id);
            s.push_str(&format!("|{}:{}:{on}", m.id, m.altitude_text));
        }
        s
    }

    fn card_html(label: &PlacedLabel, selected: Option<u64>) -> String {
        let mut html = String::new();
        for m in &label.members {
            let sel = if selected == Some(m.id) {
                " selected"
            } else {
                ""
            };
            let local = m
                .name_local
                .as_ref()
                .map(|n| format!(r#"<span class="local">{}</span>"#, esc(n)))
                .unwrap_or_default();
            let tip = esc(&altitude_tooltip(m.ele_uiaa, m.ele_osm, label.distance_m));
            html.push_str(&format!(
                r#"<button type="button" class="row{sel}" data-id="{id}"><span class="line1"><span class="name">{name}</span><span class="alt">{alt}</span></span>{local}<span class="tip">{tip}</span></button>"#,
                id = m.id,
                name = esc(&m.name_es),
                alt = esc(&m.altitude_text),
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
                let s = if side < 0.0 { -1.0 } else { 1.0 };
                (
                    label.x + s * label.dot_radius * 0.7,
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

    fn wire_dom(document: &Document) {
        let Some(host) = document.get_element_by_id("labels") else {
            return;
        };
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|ev: MouseEvent| {
            ev.stop_propagation();
            if let Some(id) = id_from_event(&ev) {
                UI.with(|ui| {
                    let mut ui = ui.borrow_mut();
                    ui.select = Some(id);
                    ui.select_dirty = true;
                });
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
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|el| nearest_id(&el));
            if still.is_none() {
                UI.with(|ui| ui.borrow_mut().hover = None);
            } else {
                UI.with(|ui| ui.borrow_mut().hover = still);
            }
        });
        let _ = host.add_event_listener_with_callback("pointerout", out.as_ref().unchecked_ref());
        out.forget();
    }

    fn id_from_event(ev: &MouseEvent) -> Option<u64> {
        ev.target()
            .and_then(|t| t.dyn_into::<Element>().ok())
            .and_then(|el| nearest_id(&el))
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

    fn publish_selection(peaks: &[Peak], id: Option<u64>) {
        let peak = id.and_then(|id| peaks.iter().find(|p| p.id == id));
        let json = selection_json(peak);
        SELECTED_JSON.with(|s| *s.borrow_mut() = json.clone());
        let Some(window) = web_sys::window() else {
            return;
        };
        let init = CustomEventInit::new();
        init.set_detail(&JsValue::from_str(&json));
        if let Ok(ev) = CustomEvent::new_with_event_init_dict("pyren3d-peak-selected", &init) {
            let _ = window.dispatch_event(&ev);
        }
    }

    fn selection_json(peak: Option<&Peak>) -> String {
        let Some(p) = peak else {
            return "{\"id\":null}".into();
        };
        let local = p
            .name_local
            .as_ref()
            .map(|s| js_string(s))
            .unwrap_or_else(|| "null".into());
        let alt = p
            .display_altitude_m()
            .map(|a| format!("{a}"))
            .unwrap_or_else(|| "null".into());
        let source = p
            .altitude_source()
            .map(|s| format!("\"{s}\""))
            .unwrap_or_else(|| "null".into());
        format!(
            "{{\"id\":{},\"nameEs\":{},\"nameLocal\":{local},\"altitudeM\":{alt},\"altitudeSource\":{source},\"tier\":\"{}\"}}",
            p.id,
            js_string(&p.name_es),
            p.tier.as_str()
        )
    }

    fn pose_from_hash() -> Option<pyren3d_dem::CameraPose> {
        let hash = web_sys::window()?.location().hash().ok()?;
        let rest = hash.strip_prefix("#cam=")?;
        let mut nums = rest.split(',');
        let lon = nums.next()?.parse().ok()?;
        let lat = nums.next()?.parse().ok()?;
        let height_m = nums.next()?.parse().ok()?;
        let heading_deg = nums.next()?.parse().ok()?;
        let pitch_deg = nums.next()?.parse().ok()?;
        Some(pyren3d_dem::CameraPose {
            lon,
            lat,
            height_m,
            heading_deg,
            pitch_deg,
            fov_y_deg: 55.0,
        })
    }

    fn sun_dir() -> [f32; 4] {
        let az = 265_f32.to_radians();
        let el = 25_f32.to_radians();
        let v = Vec3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos()).normalize();
        [v.x, v.y, v.z, 0.0]
    }

    fn css_size(canvas: &HtmlCanvasElement) -> (u32, u32, f32) {
        let dpr = canvas_dpr();
        let w = canvas.client_width().max(1) as u32;
        let h = canvas.client_height().max(1) as u32;
        (w, h, dpr)
    }

    fn css_size_doc(document: &Document) -> (u32, u32, f32) {
        document
            .get_element_by_id("terrain")
            .and_then(|el| el.dyn_into::<HtmlCanvasElement>().ok())
            .map(|c| css_size(&c))
            .unwrap_or((1280, 720, 1.0))
    }

    fn canvas_dpr() -> f32 {
        web_sys::window()
            .map(|w| w.device_pixel_ratio() as f32)
            .unwrap_or(1.0)
            .max(1.0)
    }

    fn physical(css: u32, dpr: f32) -> u32 {
        ((css as f32) * dpr).round().max(1.0) as u32
    }

    fn now_ms() -> f64 {
        web_sys::window()
            .and_then(|w| w.performance())
            .map(|p| p.now())
            .unwrap_or(0.0)
    }

    fn code_name(code: KeyCode) -> Option<&'static str> {
        Some(match code {
            KeyCode::KeyW => "KeyW",
            KeyCode::KeyA => "KeyA",
            KeyCode::KeyS => "KeyS",
            KeyCode::KeyD => "KeyD",
            KeyCode::KeyQ => "KeyQ",
            KeyCode::KeyE => "KeyE",
            KeyCode::KeyC => "KeyC",
            KeyCode::Space => "Space",
            KeyCode::ArrowUp => "ArrowUp",
            KeyCode::ArrowDown => "ArrowDown",
            KeyCode::ArrowLeft => "ArrowLeft",
            KeyCode::ArrowRight => "ArrowRight",
            _ => return None,
        })
    }

    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn js_string(s: &str) -> String {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    fn show_fallback(msg: &str) {
        web_sys::console::error_1(&JsValue::from_str(msg));
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        if let Some(el) = document.get_element_by_id("fallback") {
            let _ = el.remove_attribute("hidden");
            if let Some(reason) = el.query_selector(".reason").ok().flatten() {
                reason.set_text_content(Some(msg));
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    app::start();
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = selectedPeak)]
pub fn selected_peak() -> String {
    app::selected_peak()
}
