//! Load the quadtree, move the camera (map, flight or walk), draw, and place
//! summit labels.
//!
//! This file keeps the canvas, the labels, the summit card, desktop search,
//! the Map mode wiring (US-16, gestures in `app_map.rs`), the ground mode
//! (US-05), the mandatory attribution, and a readable failure
//! state, and the imported GPX tracks (US-11, in `app_tracks.rs`). The walking
//! arithmetic lives in `pyren3d_terrain::ground`. The catalogue is
//! compiled in from `data/peaks.geojson`, so the Vercel build does not grow a
//! second step.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use futures_util::future::join_all;
use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    anchor_metres, apply_mode_command, build_mesh_strided, cancels_flight, choose_landing,
    clamp_ground_pitch, decode_u16_le, ease_in_out, ground_height, ground_hud_lines, is_walk_key,
    key_closes_card, key_zoom_amount, mode_command, occluded_by_ridge, peaks_from_geojson,
    slope_at, walk_step, AreaBounds, CameraMode, EyeFollower, GotoFlight, LabelInput, LabelLayout,
    ModeCommand, Peak, QuadtreeLayout, Tier, TileChange, TileId, TileIndex, WalkKeys,
    DEFAULT_FACING_LAT, DEFAULT_FACING_LON, DEFAULT_LANDING_LAT, DEFAULT_LANDING_LON,
    ENCODING_U16_DECIMETERS, EYE_HEIGHT_M, FLIGHT_LIFT_M, FLIGHT_RETURN_PITCH_DEG, FORMAT_NAME,
    FORMAT_VERSION, GROUND_FOV_DEG,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, KeyboardEvent, PointerEvent, WheelEvent};

use crate::account;
use crate::gpu::{self, Gpu, GpuMesh};
use crate::overlay;
use crate::photos::{self, PhotoAction};
use crate::project::project_css;
use crate::refuges::{self, RefugeAction};
use crate::relief;
use crate::tracks::{self, TrackAction};
use crate::trails::{self, TrailAction};

#[path = "app_account.rs"]
mod app_account;
// « Découvrir » (US-27): routes on the trail graph, the left panel.
#[path = "app_discover.rs"]
mod app_discover;
// « Destination au clic et panneau d'actions » (US-37).
#[path = "app_destination.rs"]
mod app_destination;
#[path = "app_lighting.rs"]
mod app_lighting;
#[path = "app_map.rs"]
mod app_map;
#[path = "app_multiplayer.rs"]
mod app_multiplayer;
#[path = "app_ortho.rs"]
mod app_ortho;
#[path = "app_photos.rs"]
mod app_photos;
#[path = "app_redrape.rs"]
mod app_redrape;
#[path = "app_refuges.rs"]
mod app_refuges;
#[path = "app_relief.rs"]
mod app_relief;
#[path = "app_tracks.rs"]
mod app_tracks;
#[path = "app_trail.rs"]
mod app_trail;
// US-32: the run, the autoplay, the bilan and the ghost.
#[path = "app_sortie.rs"]
mod app_sortie;
// « Sac et alimentation » (US-28): the Sac panel (O), food in the Réaliste.
#[path = "app_sac.rs"]
mod app_sac;
// « Météo évolutive » (US-35): the Sac's hourly weather band.
#[path = "app_band.rs"]
mod app_band;
// « Matériel d'alpinisme » (US-34): gear, pills, refusal by hand.
#[path = "app_materiel.rs"]
mod app_materiel;
// « Ravitaillement aux refuges » (US-36): markers, card, stops.
#[path = "app_ravitaillement.rs"]
mod app_ravitaillement;
#[path = "app_trails.rs"]
mod app_trails;
// « Hydratation » (US-29): water points in the Réaliste.
#[path = "app_vegetation.rs"]
mod app_vegetation;
#[path = "app_water.rs"]
mod app_water;
// « Météo » (US-30): live weather or scenario, in the scene and the model.
#[path = "app_weather.rs"]
mod app_weather;
// « Passe UX globale » (US-33): the loading bar, the HUD flag.
#[path = "app_ux.rs"]
mod app_ux;
use app_discover::DiscoverState;
use app_map::MapState;
use app_multiplayer::MpState;
use app_photos::PhotoState;
use app_redrape::RedrapeCounters;
use app_refuges::RefugeState;
use app_relief::ReliefState;
use app_sac::SacAppState;
use app_tracks::TrackState;
use app_trail::TrailModeState;
use app_trails::TrailState;
use app_vegetation::VegetationState;
use app_water::WaterState;
use app_weather::WeatherState;

const PEAKS_GEOJSON: &str = include_str!("../../../data/peaks.geojson");

const EYE_CLEARANCE_M: f32 = 25.0;
const FLIGHT_FOV_DEG: f32 = 55.0;
const MAX_FLIGHT_ALTITUDE_M: f32 = 7_000.0;
/// Flight → ground: descent onto the terrain under the camera.
const LANDING_S: f32 = 1.5;
/// Ground → flight: vertical lift to `FLIGHT_LIFT_M` above the ground.
const TAKE_OFF_S: f32 = 1.2;
/// Mouse look under pointer lock, degrees per pixel.
const LOOK_DEG_PER_PX: f32 = 0.12;
/// Flight ↔ map: a short glide when the pitch has to change.
const MAP_SWITCH_S: f32 = 0.6;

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
    peaks: Vec<Peak>,
    anchors: Vec<f32>,
    label_layout: LabelLayout,
    label_nodes: HashMap<u64, web_sys::Element>,
    pointer_moved: bool,
    press_x: f32,
    press_y: f32,
    flight: Option<SummitFlight>,
    mode: CameraMode,
    pending_mode: Option<ModeCommand>,
    bounds: AreaBounds,
    eye: EyeFollower,
    /// Walker position in f64 local metres (X east, Y north). The f32 camera
    /// would round a 2 cm step at 9 km from the origin.
    walker: Option<(f64, f64)>,
    refused_deg: Option<f32>,
    /// Imported tracks, the open one, and the Traces panel (US-11).
    track_state: TrackState,
    /// Personal photos, their pins and the placement mode (US-10).
    photo_state: PhotoState,
    /// « Détail du relief » and the fine MDT05 tiles (US-15).
    relief: ReliefState,
    /// Height tiles loaded or dropped since the last re-drape pass (US-23).
    tile_changes: Vec<TileChange>,
    /// Counters of the incremental re-drape, for the debug hook (US-23).
    redrape: RedrapeCounters,
    /// Card of the view restored after a magic link, waiting for its item.
    restore: Option<app_account::PendingRestore>,
    /// Map gestures, inertia, compass (US-16).
    map: MapState,
    /// OpenStreetMap trails, the « Sentiers » layer (US-19).
    trail_state: TrailState,
    /// Refuges, gîtes and cabanes: markers and card (US-20).
    refuge_state: RefugeState,
    /// Trees, blocks, scree and névés (US-21).
    vegetation: VegetationState,
    /// The Trail mode: runner, replay, free run, chase camera (US-22).
    trail: TrailModeState,
    /// « Multijoueur simple »: the channel, the other players (US-24).
    mp: MpState,
    /// « Découvrir »: routes from a start, filters, sort (US-27).
    discover: DiscoverState,
    /// « Météo »: live weather or a scenario (US-30).
    weather: WeatherState,
    sac: SacAppState,
    water: WaterState,
    /// « Sortie, autoplay, bilan, fantôme » (US-32).
    sortie: app_sortie::SortieState,
    /// « Matériel d'alpinisme » (US-34).
    gear: app_materiel::GearAppState,
    /// « Ravitaillement aux refuges » (US-36).
    ravit: app_ravitaillement::RavitState,
    /// « Destination au clic et panneau d'actions » (US-37).
    dest: app_destination::DestState,
    /// US-37: the largest pointer travel since the press, CSS px.
    press_max_px: f32,
}

/// Animated camera move: a summit flight from search, or a mode change.
#[derive(Clone, Copy)]
struct SummitFlight {
    from: Camera,
    to: Camera,
    /// Progress; a cancelled clock stops the flight where the camera is.
    clock: GotoFlight,
    kind: FlightKind,
    /// Point the flight goes to see (double-click): in Map mode the eye keeps
    /// it in sight over the ridges on the way.
    focus: Option<[f64; 3]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlightKind {
    /// Flight to a summit. Any flight input interrupts it.
    Summit,
    /// Landing or take-off between modes. Not interruptible; the camera is
    /// kept above the terrain throughout.
    Mode,
    /// Double-click flight to a terrain point (US-16). Interruptible.
    Goto,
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
            "WebGL2 n’est pas disponible dans ce navigateur. Pyrénées 3D en a besoin : mettez le navigateur à jour ou activez l’accélération matérielle.".into(),
        );
    }
    let canvas = canvas()?;
    set_status("Démarrage de WebGL2…");
    let gpu = gpu::init(canvas.clone()).await?;
    set_status("Chargement de la Maladeta…");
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
    let bounds = AreaBounds::for_layout(&layout, index.bounds_wgs84);
    let relief_state = ReliefState::new(&index);
    let (heights, meshes) = load_tiles(
        &gpu,
        &layout,
        index.samples,
        relief_state.base_max(),
        relief_state.stride(),
    )
    .await?;
    let mut home = initial_camera(&layout);
    if let Some(posed) = camera_from_hash(&layout) {
        home = posed;
    }
    // The opening view is a map camera (US-16): same eye, below the horizon.
    home.pitch_deg = app_map::map_entry_pitch(home.pitch_deg);
    let peaks =
        peaks_from_geojson(PEAKS_GEOJSON).map_err(|err| format!("peaks catalogue: {err}"))?;
    let anchors = peaks
        .iter()
        .map(|peak| anchor_for(&layout, &heights, peak.lon, peak.lat, index.elevation_min_m))
        .collect();
    let reference = f64::from((index.elevation_min_m + index.elevation_max_m) * 0.5);
    // Tracks are kept in IndexedDB (memory only if the browser refuses it).
    let storage = crate::store::open().await;
    set_status(&format!(
        "Maladeta · {:.0}–{:.0} m · glisser : déplacer · clic droit ou Maj : tourner · molette : zoomer · ? : commandes",
        index.elevation_min_m, index.elevation_max_m
    ));
    let mut meteo_choice = pyren3d_terrain::weather::Choice::Live;
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        overlay::wire(&document);
        overlay::wire_search(&document, &peaks);
        overlay::wire_mode_switch(&document);
        overlay::sync_mode(CameraMode::Map);
        app_map::wire(&document);
        relief::wire(&document, relief_state.level);
        crate::ortho::wire(&document);
        crate::lighting::wire(&document);
        tracks::wire(&document);
        trails::wire(&document);
        refuges::wire(&document);
        crate::vegetation::wire(&document);
        meteo_choice = crate::weather::wire(&document);
        crate::trail_mode::wire(&document);
        crate::multiplayer::wire(&document);
        crate::discover::wire(&document);
        account::wire(&document);
        crate::profil::wire(&document);
        if let Some(window) = web_sys::window() {
            app_ux::expose_hooks(&window);
        }
        crate::sac::wire(&document);
        crate::sortie::wire(&document);
        if let Err(err) = storage {
            tracks::toast_error(
                "Stockage local",
                "indisponible",
                Some(&format!("Le navigateur n’ouvre pas IndexedDB ({err}) : les traces et les photos importées seront perdues à la fermeture de l’onglet.")),
            );
        }
    }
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
        peaks,
        anchors,
        label_layout: LabelLayout::new(),
        label_nodes: HashMap::new(),
        pointer_moved: false,
        press_x: 0.0,
        press_y: 0.0,
        flight: None,
        mode: CameraMode::Map,
        pending_mode: None,
        bounds,
        eye: EyeFollower::new(),
        walker: None,
        refused_deg: None,
        track_state: TrackState::new(),
        photo_state: PhotoState::new(),
        relief: relief_state,
        tile_changes: Vec::new(),
        redrape: RedrapeCounters::default(),
        restore: None,
        map: MapState::new(),
        trail_state: TrailState::new(),
        refuge_state: RefugeState::new(),
        vegetation: VegetationState::new(),
        trail: TrailModeState::new(),
        mp: MpState::new(),
        discover: DiscoverState::new(),
        weather: WeatherState::new(meteo_choice),
        sac: SacAppState::default(),
        sortie: app_sortie::SortieState::new(),
        gear: app_materiel::GearAppState::default(),
        ravit: app_ravitaillement::RavitState::default(),
        water: WaterState::default(),
        dest: app_destination::DestState::default(),
        press_max_px: 0.0,
    };
    start_loop(app);
    // US-33 (S-3b): the first visit shows the « Bienvenue » card of
    // `ux.js` (four gestures, non-modal) instead of opening the Commandes;
    // they stay one « ? » away.
    app_tracks::load_stored();
    app_photos::load_stored();
    // The trails extract comes once the terrain is up (US-19).
    trails::load();
    // And the refuges (US-20).
    refuges::load();
    // Session, returning magic link, pull of the account's data.
    wasm_bindgen_futures::spawn_local(account::boot());
    Ok(())
}

fn initial_camera(layout: &QuadtreeLayout) -> Camera {
    // North of the Besurta, looking south toward the Aneto. See the UI spec.
    let (x, z) = layout.projection.to_local(0.660, 42.712);
    Camera {
        position: Vec3::new(x as f32, 4_100.0, z as f32),
        heading_deg: 185.0,
        pitch_deg: -10.0,
        fov_y_deg: FLIGHT_FOV_DEG,
    }
}

fn camera_from_hash(layout: &QuadtreeLayout) -> Option<Camera> {
    let hash = web_sys::window()?.location().hash().ok()?;
    let rest = hash.strip_prefix("#cam=")?;
    let mut nums = rest.split(',');
    let lon: f64 = nums.next()?.parse().ok()?;
    let lat: f64 = nums.next()?.parse().ok()?;
    let height: f32 = nums.next()?.parse().ok()?;
    let heading: f32 = nums.next()?.parse().ok()?;
    let pitch: f32 = nums.next()?.parse().ok()?;
    if ![lon, lat].iter().all(|value| value.is_finite()) || !height.is_finite() {
        return None;
    }
    let (x, z) = layout.projection.to_local(lon, lat);
    Some(Camera {
        position: Vec3::new(x as f32, height, z as f32),
        heading_deg: heading,
        pitch_deg: pitch,
        fov_y_deg: FLIGHT_FOV_DEG,
    })
}

fn anchor_for(
    layout: &QuadtreeLayout,
    heights: &HashMap<TileId, Vec<u16>>,
    lon: f64,
    lat: f64,
    fallback: f32,
) -> f32 {
    let (east, north) = layout.projection.to_local(lon, lat);
    anchor_metres(east, north, |x, y| layout.sample_elevation(heights, x, y)).unwrap_or(fallback)
}

fn occlusion_matters(tier: Tier, distance: f32) -> bool {
    match tier {
        Tier::A => true,
        Tier::B => distance < 19_500.0,
        Tier::C => distance < 11_500.0,
        Tier::D => distance < 3_500.0,
    }
}

fn start_loop(app: App) {
    let state = Rc::new(RefCell::new(app));
    listen(&state);
    app_multiplayer::install_background(&state);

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
        // Letters typed in the search field (or any other text field) must
        // not move the camera. Outside it, keys stay on KeyboardEvent.code.
        if overlay::keyboard_in_text_field(&event) {
            return;
        }
        let code = event.code();
        let plain = !event.ctrl_key() && !event.meta_key() && !event.alt_key();
        // US-16: a navigation key stops an animated flight where the camera
        // is, including the keys handled early below (N, modes, Escape).
        if cancels_flight(&code) && plain {
            keys.borrow_mut().cancel_flight();
        }
        // US-32: the guard dialog (Échap / Entrée continue, X ends) and the
        // bilan screen (Échap closes) come first.
        if plain && !event.repeat() {
            if crate::sortie::bilan_open() && code == "Escape" {
                event.prevent_default();
                crate::sortie::push(crate::sortie::SortieAction::CloseBilan);
                return;
            }
            if keys.borrow().sortie_guard_open() {
                match code.as_str() {
                    "Escape" | "Enter" | "NumpadEnter" => {
                        event.prevent_default();
                        crate::sortie::push(crate::sortie::SortieAction::Guard(false));
                        return;
                    }
                    "KeyX" => {
                        event.prevent_default();
                        crate::sortie::push(crate::sortie::SortieAction::Guard(true));
                        return;
                    }
                    _ => {}
                }
            }
        }
        // US-32: Y and X outside the Trail Réaliste: « Disponible en Trail
        // Réaliste ».
        if matches!(code.as_str(), "KeyY" | "KeyX") {
            let in_text = overlay::keyboard_in_text_field(&event);
            let (ctrl, meta, alt) = (event.ctrl_key(), event.meta_key(), event.alt_key());
            let realistic = {
                let app = keys.borrow();
                app.mode == CameraMode::Trail
                    && app.trail.sub == pyren3d_terrain::trail_mode::keys::SubMode::Realistic
            };
            if !realistic
                && pyren3d_terrain::trail_mode::keys::key_needs_realistic(
                    &code, ctrl, meta, alt, in_text,
                )
            {
                if !event.repeat() {
                    crate::trail_mode::show_pill(
                        pyren3d_terrain::sortie::ui::UNAVAILABLE_PILL,
                        3.0,
                        false,
                        crate::app::now_ms() / 1_000.0,
                    );
                }
                return;
            }
        }
        // « ? » (the Slash key, with or without Shift): the Commandes overlay.
        if code == "Slash" {
            if !event.repeat() && plain {
                event.prevent_default();
                if app_map::help_open() {
                    app_map::close_help();
                } else {
                    app_map::open_help();
                }
            }
            return;
        }
        // US-24: P opens or closes « En ligne », in every mode (Trail too);
        // Ctrl+P stays Imprimer.
        if code == "KeyP" {
            if !event.repeat() && plain {
                event.prevent_default();
                crate::multiplayer::push(crate::multiplayer::MpAction::TogglePanel);
            }
            return;
        }
        // US-28: O opens or closes the Sac, in every mode (Trail too); the
        // « Commandes » overlay gives way.
        if code == "KeyO" {
            let in_text = overlay::keyboard_in_text_field(&event);
            let (ctrl, meta, alt) = (event.ctrl_key(), event.meta_key(), event.alt_key());
            if pyren3d_terrain::physio::sac::key_toggles_sac(
                &code,
                event.repeat(),
                ctrl,
                meta,
                alt,
                in_text,
            ) {
                event.prevent_default();
                if app_map::help_open() {
                    app_map::close_help();
                }
                crate::sac::toggle();
            }
            return;
        }
        // US-22: R enters the Trail from every mode and goes back.
        crate::trail_mode::observe_key(&code, &event.key());
        if code == "KeyR" {
            let in_text = overlay::keyboard_in_text_field(&event);
            let (ctrl, meta, alt) = (event.ctrl_key(), event.meta_key(), event.alt_key());
            if pyren3d_terrain::trail_mode::keys::key_toggles_trail(
                &code,
                event.repeat(),
                ctrl,
                meta,
                alt,
                in_text,
            ) {
                event.prevent_default();
                crate::trail_mode::push(crate::trail_mode::TrailAction::Toggle);
            }
            return;
        }
        // In the Trail: B, Space, J, K, ←, →, Home, I, + and −, and the
        // keys neutralised there. A photo card keeps ← → for browsing.
        let trail_sub = {
            let app = keys.borrow();
            (app.mode == CameraMode::Trail).then_some(app.trail.sub)
        };
        if let Some(sub) = trail_sub.filter(|_| plain) {
            let browsing =
                photos::card_open() && matches!(code.as_str(), "ArrowLeft" | "ArrowRight");
            use pyren3d_terrain::trail_mode::keys::{trail_key, TrailKey};
            match trail_key(&code, sub).filter(|_| !browsing) {
                Some(TrailKey::Move) => {
                    event.prevent_default();
                    keys.borrow_mut().keys.insert(code);
                    return;
                }
                Some(key) => {
                    event.prevent_default();
                    let repeats = matches!(
                        key,
                        TrailKey::Back | TrailKey::Forward | TrailKey::ZoomIn | TrailKey::ZoomOut
                    );
                    if !event.repeat() || repeats {
                        crate::trail_mode::push(crate::trail_mode::TrailAction::Key(key));
                    }
                    return;
                }
                None => {}
            }
        }
        // + / −: zoom toward the cursor in Map mode.
        if let Some(amount) = key_zoom_amount(&code) {
            let mut app = keys.borrow_mut();
            if plain && app.mode == CameraMode::Map {
                event.prevent_default();
                app.key_zoom(amount);
                return;
            }
        }
        // The « Commandes » overlay closes first.
        if code == "Escape" && app_map::help_open() {
            event.prevent_default();
            app_map::close_help();
            return;
        }
        // N: back to north, like a click on the compass.
        if code == "KeyN" {
            if !event.repeat() && plain {
                event.prevent_default();
                app_map::request_compass();
            }
            return;
        }
        if let Some(command) = mode_command(&code) {
            if !event.repeat() && !event.ctrl_key() && !event.meta_key() && !event.alt_key() {
                event.prevent_default();
                keys.borrow_mut().pending_mode = Some(command);
            }
            return;
        }
        if key_closes_card(&code) {
            event.prevent_default();
            // In placement mode Escape only leaves it.
            if photos::placing() {
                photos::push(PhotoAction::CancelPlacement);
                return;
            }
            if keys.borrow().label_layout.selected().is_some() {
                overlay::request_select(None);
            }
            tracks::push(TrackAction::Escape);
            photos::push(PhotoAction::Escape);
            trails::push(TrailAction::CloseCard);
            refuges::push(RefugeAction::CloseCard);
            crate::multiplayer::push(crate::multiplayer::MpAction::ClosePanel);
            crate::discover::push(crate::discover::DiscoverAction::Close);
            return;
        }
        // With a photo open, left and right browse the photos instead of
        // strafing (up and down still fly).
        if photos::card_open() && matches!(code.as_str(), "ArrowLeft" | "ArrowRight") {
            event.prevent_default();
            if !event.repeat() {
                photos::push(if code == "ArrowLeft" {
                    PhotoAction::Prev
                } else {
                    PhotoAction::Next
                });
            }
            return;
        }
        // T opens or closes the Traces panel (physical key, AZERTY too).
        if code == "KeyT" {
            if !event.repeat() && !event.ctrl_key() && !event.meta_key() && !event.alt_key() {
                event.prevent_default();
                tracks::push(TrackAction::TogglePanel);
            }
            return;
        }
        // L shows or hides the trails (US-19), in every mode.
        if code == "KeyL" {
            let (ctrl, meta, alt) = (event.ctrl_key(), event.meta_key(), event.alt_key());
            if pyren3d_terrain::key_toggles_trails(&code, event.repeat(), ctrl, meta, alt) {
                event.prevent_default();
                trails::push(TrailAction::Toggle);
            }
            return;
        }
        // V shows or hides « Végétation et rochers » (US-21), in every mode.
        if code == "KeyV" {
            let (ctrl, meta, alt) = (event.ctrl_key(), event.meta_key(), event.alt_key());
            let in_text = overlay::keyboard_in_text_field(&event);
            if pyren3d_terrain::vegetation::key_toggles_vegetation(
                &code,
                event.repeat(),
                ctrl,
                meta,
                alt,
                in_text,
            ) {
                event.prevent_default();
                crate::vegetation::toggle_from_key();
            }
            return;
        }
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

    // A key released while the tab is in the background never sends keyup.
    let keys = state.clone();
    let blur = Closure::wrap(Box::new(move |_event: web_sys::Event| {
        keys.borrow_mut().keys.clear();
    }) as Box<dyn FnMut(_)>);
    let _ = window.add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref());
    blur.forget();

    if let Some(document) = window.document() {
        let lock_canvas = canvas.clone();
        let lock = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            let locked = overlay::pointer_locked_to(&lock_canvas);
            if let Some(body) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.body())
            {
                let _ = body.set_attribute("data-pointer", if locked { "locked" } else { "free" });
            }
        }) as Box<dyn FnMut(_)>);
        let _ = document
            .add_event_listener_with_callback("pointerlockchange", lock.as_ref().unchecked_ref());
        lock.forget();
    }

    let pointer = state.clone();
    let down = Closure::wrap(Box::new(move |event: PointerEvent| {
        let button = event.button();
        // Middle button: no autoscroll on the canvas.
        if button == 1 {
            event.prevent_default();
            return;
        }
        if button != 0 && button != 2 {
            return;
        }
        if button == 2 {
            event.prevent_default();
        }
        let mut app = pointer.borrow_mut();
        // US-16: on foot, dragging looks around without capturing the
        // pointer (a lock taken earlier still works until Escape).
        app.dragging = true;
        app.pointer_moved = false;
        app.press_max_px = 0.0;
        app.press_x = event.client_x() as f32;
        app.press_y = event.client_y() as f32;
        app.last_x = app.press_x;
        app.last_y = app.press_y;
        let (x, y) = (f64::from(app.press_x), f64::from(app.press_y));
        app.drag_begin(button, event.shift_key(), x, y);
        let _ = app.canvas.set_pointer_capture(event.pointer_id());
    }) as Box<dyn FnMut(_)>);
    let _ = canvas.add_event_listener_with_callback("pointerdown", down.as_ref().unchecked_ref());
    down.forget();

    let pointer = state.clone();
    let move_cb = Closure::wrap(Box::new(move |event: PointerEvent| {
        let mut app = pointer.borrow_mut();
        photos::set_pointer(Some((event.client_x() as f32, event.client_y() as f32)));
        if overlay::pointer_locked_to(&app.canvas) {
            let dx = event.movement_x() as f32;
            let dy = event.movement_y() as f32;
            app.look(dx * LOOK_DEG_PER_PX, dy * LOOK_DEG_PER_PX);
            return;
        }
        if !app.dragging {
            // US-37: the cursor of the Trail · Réaliste.
            if app.mode == CameraMode::Trail {
                app.dest_cursor(event.client_x() as f32, event.client_y() as f32, false);
            }
            return;
        }
        let x = event.client_x() as f32;
        let y = event.client_y() as f32;
        let dx = x - app.last_x;
        let dy = y - app.last_y;
        app.last_x = x;
        app.last_y = y;
        let travel = (x - app.press_x).hypot(y - app.press_y);
        app.press_max_px = app.press_max_px.max(travel);
        if travel > 5.0 {
            app.pointer_moved = true;
            if app.mode == CameraMode::Trail {
                app.dest_cursor(x, y, true);
            }
        }
        let time_s = event.time_stamp() / 1000.0;
        app.drag_move(
            f64::from(x),
            f64::from(y),
            f64::from(dx),
            f64::from(dy),
            time_s,
        );
    }) as Box<dyn FnMut(_)>);
    let _ =
        canvas.add_event_listener_with_callback("pointermove", move_cb.as_ref().unchecked_ref());
    move_cb.forget();

    let leave = Closure::wrap(Box::new(move |_event: PointerEvent| {
        photos::set_pointer(None);
    }) as Box<dyn FnMut(_)>);
    let _ = canvas.add_event_listener_with_callback("pointerleave", leave.as_ref().unchecked_ref());
    leave.forget();

    let pointer = state.clone();
    let up = Closure::wrap(Box::new(move |event: PointerEvent| {
        let mut app = pointer.borrow_mut();
        let moved = app.pointer_moved;
        let press_max = app.press_max_px;
        let stopped_inertia = std::mem::take(&mut app.map.press_inertia);
        let walking = app.mode == CameraMode::Ground;
        let pressed_on_canvas = app.dragging;
        if pressed_on_canvas {
            app.drag_end(
                f64::from(event.client_x()),
                f64::from(event.client_y()),
                event.time_stamp() / 1000.0,
            );
        }
        app.dragging = false;
        app.pointer_moved = false;
        // Clicks are left clicks that started on the canvas; a right click
        // only rotates (its menu is suppressed).
        if !pressed_on_canvas || event.button() != 0 {
            return;
        }
        // Placement mode: a click on the terrain places, nothing else.
        if app.is_placing() {
            if !moved
                && !overlay::pointer_on_mode_ui(&event)
                && !app_map::pointer_on_nav_ui(&event)
                && !overlay::pointer_on_label(&event)
                && !overlay::pointer_on_card(&event)
                && !overlay::pointer_on_search(&event)
                && !tracks::pointer_on_track_ui(&event)
                && !photos::pointer_on_photo_ui(&event)
            {
                app.placement_click(event.client_x() as f32, event.client_y() as f32);
            }
            return;
        }
        // Trail (US-22): a click on the active track jumps the replay there,
        // elsewhere it recentres the camera. US-37: in the Réaliste (and its
        // choice view) a click poses a provisional pin; a drag never does.
        if app.mode == CameraMode::Trail && app.trail_realiste_active() {
            if !overlay::pointer_on_mode_ui(&event)
                && !app_map::pointer_on_nav_ui(&event)
                && !overlay::pointer_on_label(&event)
                && !overlay::pointer_on_card(&event)
                && !overlay::pointer_on_search(&event)
                && !tracks::pointer_on_track_ui(&event)
                && !photos::pointer_on_photo_ui(&event)
                && !trails::pointer_on_trail_ui(&event)
                && !refuges::pointer_on_refuge_ui(&event)
                && !crate::trail_mode::pointer_on_trail_ui(&event)
                && !crate::sortie::pointer_on_ui(&event)
                && !app_destination::pointer_on_ui(&event)
            {
                let release = pyren3d_terrain::destination::click::Release {
                    button: event.button(),
                    moved_px: f64::from(press_max),
                    ctrl: event.ctrl_key(),
                    alt: event.alt_key(),
                    meta: event.meta_key(),
                    other_buttons: event.buttons() != 0,
                    stopped_inertia,
                    hud_hidden: app.trail_realiste_hidden(),
                };
                app.dest_click(event.client_x() as f32, event.client_y() as f32, release);
            }
            app.dest_cursor(event.client_x() as f32, event.client_y() as f32, false);
            return;
        }
        if app.mode == CameraMode::Trail {
            if !moved
                && !overlay::pointer_on_mode_ui(&event)
                && !app_map::pointer_on_nav_ui(&event)
                && !overlay::pointer_on_label(&event)
                && !overlay::pointer_on_card(&event)
                && !overlay::pointer_on_search(&event)
                && !tracks::pointer_on_track_ui(&event)
                && !photos::pointer_on_photo_ui(&event)
                && !trails::pointer_on_trail_ui(&event)
                && !refuges::pointer_on_refuge_ui(&event)
                && !crate::trail_mode::pointer_on_trail_ui(&event)
                && !crate::sortie::pointer_on_ui(&event)
            {
                app.trail_click(event.client_x() as f32, event.client_y() as f32);
            }
            return;
        }
        // On foot a click on the terrain does not close the card (it used to
        // capture the pointer; dragging now looks around). Escape still does.
        if !moved
            && !walking
            && !overlay::pointer_on_mode_ui(&event)
            && !app_map::pointer_on_nav_ui(&event)
            && !overlay::pointer_on_label(&event)
            && !overlay::pointer_on_card(&event)
            && !overlay::pointer_on_search(&event)
            && !tracks::pointer_on_track_ui(&event)
            && !photos::pointer_on_photo_ui(&event)
            && !trails::pointer_on_trail_ui(&event)
            && !refuges::pointer_on_refuge_ui(&event)
        {
            // Summit labels and photo pins are DOM and were handled above;
            // then a track within 8 px, then a trail (US-19); otherwise the
            // click closes the cards.
            let (x, y) = (event.client_x() as f32, event.client_y() as f32);
            match app.pick_track(x, y) {
                Some(id) => tracks::push(TrackAction::Select(id)),
                None => match app.pick_trail(x, y) {
                    Some(index) => app.open_trail(Some(index)),
                    None => {
                        overlay::request_select(None);
                        if app.track_is_open() {
                            tracks::push(TrackAction::CloseCard);
                        }
                        photos::push(PhotoAction::Close);
                        trails::push(TrailAction::CloseCard);
                        refuges::push(RefugeAction::CloseCard);
                    }
                },
            }
        }
        drop(app);
    }) as Box<dyn FnMut(_)>);
    let _ = window.add_event_listener_with_callback("pointerup", up.as_ref().unchecked_ref());
    up.forget();

    let wheel_state = state.clone();
    let wheel = Closure::wrap(Box::new(move |event: WheelEvent| {
        // Also ctrl + wheel (a trackpad pinch): the page must not zoom.
        event.prevent_default();
        wheel_state.borrow_mut().wheel_event(&event);
    }) as Box<dyn FnMut(_)>);
    let options = web_sys::AddEventListenerOptions::new();
    options.set_passive(false);
    let _ = canvas.add_event_listener_with_callback_and_add_event_listener_options(
        "wheel",
        wheel.as_ref().unchecked_ref(),
        &options,
    );
    wheel.forget();

    // Right-drag rotates: no context menu on the canvas.
    let menu = Closure::wrap(Box::new(move |event: web_sys::Event| {
        event.prevent_default();
    }) as Box<dyn FnMut(_)>);
    let _ = canvas.add_event_listener_with_callback("contextmenu", menu.as_ref().unchecked_ref());
    let _ = canvas.add_event_listener_with_callback("auxclick", menu.as_ref().unchecked_ref());
    menu.forget();

    let dbl_state = state.clone();
    let dbl = Closure::wrap(Box::new(move |event: web_sys::MouseEvent| {
        if event.button() != 0 {
            return;
        }
        event.prevent_default();
        dbl_state
            .borrow_mut()
            .double_click(f64::from(event.client_x()), f64::from(event.client_y()));
    }) as Box<dyn FnMut(_)>);
    let _ = canvas.add_event_listener_with_callback("dblclick", dbl.as_ref().unchecked_ref());
    dbl.forget();
}

impl App {
    fn frame(&mut self, time_ms: f64) {
        let frame_ms = time_ms - self.last_time;
        let dt = (frame_ms / 1000.0).clamp(0.0, 0.1) as f32;
        self.last_time = time_ms;
        self.relief_frame_start(frame_ms);
        self.gpu.time_s = ((time_ms / 1000.0) % 3600.0) as f32;
        self.resize_if_needed();
        // US-32: during a run, leaving asks first (after the bilan).
        if let Some(command) = self.pending_mode.take() {
            let target = apply_mode_command(self.mode, command);
            if target == self.mode || !self.sortie_guard(app_sortie::Deferred::Mode(target)) {
                self.switch_mode(target);
            }
        }
        if let Some(mode) = overlay::take_mode_request() {
            if mode == self.mode || !self.sortie_guard(app_sortie::Deferred::Mode(mode)) {
                self.switch_mode(mode);
            }
        }
        // US-28: the Sac's changes reach the run before anything ticks it.
        self.sac_follow_changes();
        self.trail_actions();
        self.sortie_actions();
        self.sac_actions();
        if let Some(id) = overlay::take_fly().filter(|_| !self.trail_realiste_active()) {
            if !self.sortie_guard(app_sortie::Deferred::Fly(id)) {
                self.start_summit_flight(id);
            }
        }
        self.nav_frame();
        self.mp_flight_frame();
        self.advance_summit_flight(dt);
        let changing_mode = self
            .flight
            .is_some_and(|flight| flight.kind == FlightKind::Mode);
        if !changing_mode {
            match self.mode {
                CameraMode::Map => self.map_frame(dt),
                CameraMode::Flight => self.fly(dt),
                CameraMode::Ground => self.walk(dt),
                // US-37: « Choisir sur la carte » uses the US-16 gestures.
                CameraMode::Trail if self.dest_choosing() && self.flight.is_none() => {
                    self.map_frame(dt)
                }
                CameraMode::Trail => {}
            }
        }
        self.trail_frame(dt, changing_mode);
        if self.mode == CameraMode::Ground {
            self.update_ground_hud();
        }
        let aspect = self.gpu_aspect();
        let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
        let (view_proj, inv_view_proj) = self.camera.matrices(aspect, ground);
        let selected = self.select_for_draw();
        self.trail_note_drawn(&selected);
        if let Some(id) = overlay::take_selection() {
            if id.is_some() {
                // A summit card replaces the track, photo and trail cards.
                self.open_track(None);
                self.open_photo(None);
                self.open_trail(None);
                self.open_refuge(None);
            }
            // The card body is rebuilt: its photo thumbnails with it.
            self.photo_state.summit_sig = None;
            self.label_layout.select(id);
            overlay::publish(&self.peaks, id);
            overlay::sync_card(&self.peaks, id);
        }
        self.photos_frame(inv_view_proj);
        self.redrape_frame();
        self.tracks_frame();
        self.account_frame();
        self.profil_frame();
        let hover = overlay::hover();
        self.place_labels(view_proj, hover);
        overlay::sync_search_eye(
            self.camera.position.x,
            self.camera.position.z,
            &self.layout.projection,
        );
        self.place_track_markers(view_proj);
        self.trails_frame(view_proj);
        self.refuges_frame(view_proj);
        self.water_frame(view_proj);
        self.ravit_frame(view_proj);
        self.multiplayer_frame(view_proj);
        self.discover_frame(view_proj);
        self.place_photo_pins(view_proj);
        let ring = self.selection_ring();
        self.ortho_frame(&selected, view_proj, dt);
        self.lighting_frame(frame_ms);
        self.weather_frame();
        self.gear_frame();
        self.sac_frame();
        self.dest_frame(view_proj);
        self.sortie_paint();
        self.ux_frame();
        self.vegetation_frame(&selected, view_proj, frame_ms, dt);
        let meshes: Vec<(TileId, &GpuMesh)> = selected
            .iter()
            .filter_map(|id| self.meshes.get(id).map(|mesh| (*id, mesh)))
            .collect();
        if self.gpu.render(
            view_proj,
            inv_view_proj,
            self.camera.position,
            &meshes,
            ring,
            device_pixel_ratio(),
        ) && !self.presented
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

    fn start_summit_flight(&mut self, id: u64) {
        let Some(index) = self.peaks.iter().position(|peak| peak.id == id) else {
            return;
        };
        let peak = &self.peaks[index];
        let anchor = self
            .anchors
            .get(index)
            .copied()
            .unwrap_or(self.elevation_min);
        let (east, north) = self.layout.projection.to_local(peak.lon, peak.lat);
        self.fly_to_point(Vec3::new(east as f32, anchor, north as f32));
    }

    /// Animated flight to the viewpoint of a summit or a refuge (US-20),
    /// interrupted by any flight input.
    fn fly_to_point(&mut self, summit: Vec3) {
        let to = viewpoint_for(summit);
        let distance = self.camera.position.distance(to.position);
        // A summit chosen on foot is flown to: the viewpoint is in the air,
        // seen from the map (the default mode).
        self.leave_ground();
        self.map.compass_stop();
        self.flight = Some(SummitFlight {
            from: self.camera,
            to,
            clock: GotoFlight::new(f64::from((distance / 1_200.0).clamp(1.15, 3.4))),
            kind: FlightKind::Summit,
            focus: None,
        });
        set_fly_state("going");
    }

    fn advance_summit_flight(&mut self, dt: f32) {
        if self.flight.is_none() {
            return;
        }
        if self.flight_interrupted() {
            self.flight = None;
            set_fly_state("idle");
            return;
        }
        let (from, to, eased, done, kind, focus) = {
            let flight = self.flight.as_mut().expect("flight");
            let t = flight.clock.advance(f64::from(dt));
            (
                flight.from,
                flight.to,
                ease_in_out(t) as f32,
                flight.clock.done(),
                flight.kind,
                flight.focus,
            )
        };
        self.camera.position = from.position.lerp(to.position, eased);
        self.camera.heading_deg = lerp_deg(from.heading_deg, to.heading_deg, eased);
        self.camera.pitch_deg = from.pitch_deg + (to.pitch_deg - from.pitch_deg) * eased;
        self.camera.fov_y_deg = from.fov_y_deg + (to.fov_y_deg - from.fov_y_deg) * eased;
        if done {
            self.camera = to;
            self.flight = None;
        }
        match kind {
            FlightKind::Summit if done => set_fly_state("done"),
            FlightKind::Summit | FlightKind::Goto => {}
            FlightKind::Mode => {}
        }
        match kind {
            // In Map mode every animated step keeps the eye above the ground
            // and, for a double-click, in sight of the point over the ridges.
            _ if self.mode == CameraMode::Map => self.constrain_map_step(focus, true),
            // Double-click in flight: same 5 m clearance and ridge check.
            FlightKind::Goto => self.constrain_map_step(focus, false),
            FlightKind::Summit => {}
            FlightKind::Mode => {
                // The straight line may graze a slope: never below the eye.
                let floor =
                    self.walk_ground(self.camera.position.x, self.camera.position.z) + EYE_HEIGHT_M;
                self.camera.position.y = self.camera.position.y.max(floor);
            }
        }
    }

    fn flight_interrupted(&self) -> bool {
        let summit = self
            .flight
            .is_some_and(|flight| matches!(flight.kind, FlightKind::Summit | FlightKind::Goto));
        summit
            && (self.dragging
                || self.wheel.abs() > 0.0
                || self.keys.iter().any(|code| is_flight_key(code)))
    }

    /// Yaw and pitch from a mouse delta, in degrees. Pitch limits depend on
    /// the mode: flight keeps its −85…80°, on foot ±85°.
    fn look(&mut self, yaw_deg: f32, pitch_deg: f32) {
        // Trail: the drag orbits around the runner (US-22).
        if self.mode == CameraMode::Trail {
            self.trail_orbit(yaw_deg, pitch_deg);
            return;
        }
        // Mouse right turns right: clockwise seen from above, heading grows.
        // With the left-handed camera this turns toward screen right.
        self.camera.heading_deg += yaw_deg;
        let pitch = self.camera.pitch_deg - pitch_deg;
        self.camera.pitch_deg = match self.mode {
            CameraMode::Map => pyren3d_terrain::clamp_map_pitch(f64::from(pitch)) as f32,
            CameraMode::Flight => pitch.clamp(-85.0, 80.0),
            CameraMode::Ground => clamp_ground_pitch(pitch),
            CameraMode::Trail => pitch,
        };
    }

    /// Records the mode and mirrors it into the page.
    fn set_mode(&mut self, mode: CameraMode) {
        if self.mode == CameraMode::Trail && mode != CameraMode::Trail {
            self.mode = mode;
            self.trail_left();
        }
        self.mode = mode;
        if mode != CameraMode::Ground {
            overlay::release_pointer_lock();
            self.walker = None;
            self.refused_deg = None;
        }
        // Gestures, inertia and the compass belong to the previous mode.
        self.map = MapState::new();
        overlay::sync_mode(mode);
    }

    /// A flight to a point (summit, track, photo) starts in the air: on foot,
    /// switch to the map first.
    fn leave_ground(&mut self) {
        // A search result leaves the Trail for the previous mode first.
        if self.mode == CameraMode::Trail {
            let back = self.trail_previous();
            self.set_mode(back);
        }
        if self.mode == CameraMode::Ground {
            self.set_mode(CameraMode::Map);
        }
    }

    /// Flight or map → ground lands on the terrain under the camera (clamped
    /// into the tileset box), pitch level, field of view 70°. Ground → flight
    /// or map lifts straight up to 300 m above the ground, pitch −20°, field
    /// of view 55°. Flight → map keeps the eye and brings the pitch below the
    /// horizon; map → flight keeps the pose.
    fn switch_mode(&mut self, target: CameraMode) {
        let busy = self
            .flight
            .is_some_and(|flight| flight.kind == FlightKind::Mode);
        if target == self.mode && !busy {
            return;
        }
        if self
            .flight
            .is_some_and(|flight| flight.kind == FlightKind::Summit)
        {
            set_fly_state("idle");
        }
        let from_mode = self.mode;
        let position = self.camera.position;
        let to = match target {
            // US-22: into the Trail, the chase camera behind the runner…
            CameraMode::Trail => self.trail_enter(from_mode),
            // …and out of it, as the spec asks for each mode.
            _ if from_mode == CameraMode::Trail => self.trail_exit_camera(target),
            CameraMode::Ground => {
                let projection = &self.layout.projection;
                let layout = &self.layout;
                let heights = &self.heights;
                let landing = choose_landing(
                    (f64::from(position.x), f64::from(position.z)),
                    projection.to_local(DEFAULT_LANDING_LON, DEFAULT_LANDING_LAT),
                    projection.to_local(DEFAULT_FACING_LON, DEFAULT_FACING_LAT),
                    &self.bounds,
                    |sx, sy| ground_height(layout, heights, sx, sy),
                );
                let (x, z) = (landing.x, landing.y);
                let ground = self.walk_ground(x as f32, z as f32);
                self.eye.reset();
                self.walker = Some((x, z));
                Camera {
                    position: Vec3::new(x as f32, ground + EYE_HEIGHT_M, z as f32),
                    heading_deg: landing.heading_deg.unwrap_or(self.camera.heading_deg),
                    pitch_deg: 0.0,
                    fov_y_deg: GROUND_FOV_DEG,
                }
            }
            CameraMode::Flight | CameraMode::Map if from_mode == CameraMode::Ground => {
                let ground = self.walk_ground(position.x, position.z);
                let y = (ground + FLIGHT_LIFT_M)
                    .max(position.y)
                    .min(MAX_FLIGHT_ALTITUDE_M);
                Camera {
                    position: Vec3::new(position.x, y, position.z),
                    heading_deg: self.camera.heading_deg,
                    pitch_deg: FLIGHT_RETURN_PITCH_DEG,
                    fov_y_deg: FLIGHT_FOV_DEG,
                }
            }
            CameraMode::Flight => Camera {
                fov_y_deg: FLIGHT_FOV_DEG,
                ..self.camera
            },
            CameraMode::Map => Camera {
                pitch_deg: app_map::map_entry_pitch(self.camera.pitch_deg),
                fov_y_deg: FLIGHT_FOV_DEG,
                ..self.camera
            },
        };
        // Into the map: the transition ends near the tiles, under the cap.
        let to = match target {
            CameraMode::Map => self.map_entry_camera(to),
            _ => to,
        };
        let duration = match (from_mode, target) {
            (_, CameraMode::Trail) | (CameraMode::Trail, _) => self.trail_enter_s(),
            (_, CameraMode::Ground) => LANDING_S,
            (CameraMode::Ground, _) => TAKE_OFF_S,
            _ => MAP_SWITCH_S,
        };
        self.set_mode(target);
        let same = to.position == self.camera.position
            && to.heading_deg == self.camera.heading_deg
            && to.pitch_deg == self.camera.pitch_deg
            && to.fov_y_deg == self.camera.fov_y_deg;
        if same {
            self.flight = None;
            return;
        }
        self.flight = Some(SummitFlight {
            from: self.camera,
            to,
            clock: GotoFlight::new(f64::from(duration)),
            kind: FlightKind::Mode,
            focus: None,
        });
    }

    /// Ground under `(x, z)` for walking: finest loaded tile, nodata posts
    /// skipped, then the last ground the walker stood on, then the DEM minimum.
    fn walk_ground(&self, x: f32, z: f32) -> f32 {
        let sampled = ground_height(&self.layout, &self.heights, f64::from(x), f64::from(z));
        self.eye.resolve_ground(sampled, self.elevation_min)
    }

    fn walk(&mut self, dt: f32) {
        if self.keys.contains("KeyH") {
            // Opening view is a flight pose.
            self.set_mode(CameraMode::Flight);
            self.camera = self.home;
            return;
        }
        let keys = WalkKeys::from_codes(self.keys.iter().map(String::as_str));
        let (x, z) = match self.walker {
            Some((x, z))
                if (x as f32 - self.camera.position.x).abs() < 0.05
                    && (z as f32 - self.camera.position.z).abs() < 0.05 =>
            {
                (x, z)
            }
            _ => (
                f64::from(self.camera.position.x),
                f64::from(self.camera.position.z),
            ),
        };
        let layout = &self.layout;
        let heights = &self.heights;
        let sample = |sx: f64, sy: f64| ground_height(layout, heights, sx, sy);
        let step = walk_step(
            x,
            z,
            keys,
            self.camera.heading_deg,
            dt,
            &self.bounds,
            sample,
        );
        self.refused_deg = step.refused_deg;
        self.walker = Some((step.x, step.y));
        let eye = self
            .eye
            .update(sample(step.x, step.y), self.elevation_min, dt);
        self.camera.position = Vec3::new(step.x as f32, eye, step.y as f32);
        self.camera.pitch_deg = clamp_ground_pitch(self.camera.pitch_deg);
        self.camera.fov_y_deg = GROUND_FOV_DEG;
        self.wheel = 0.0;
    }

    /// Position, ground altitude, slope and pace, also during the landing.
    fn update_ground_hud(&self) {
        let (x, z) = self.walker.unwrap_or((
            f64::from(self.camera.position.x),
            f64::from(self.camera.position.z),
        ));
        let layout = &self.layout;
        let heights = &self.heights;
        let sample = |sx: f64, sy: f64| ground_height(layout, heights, sx, sy);
        let (lon, lat) = layout.projection.to_wgs84(x, z);
        let slope = slope_at(x, z, self.camera.heading_deg, sample);
        let ground = self.eye.resolve_ground(sample(x, z), self.elevation_min);
        let run = WalkKeys::from_codes(self.keys.iter().map(String::as_str)).run;
        let lines = ground_hud_lines(lon, lat, ground, slope, run, self.refused_deg);
        overlay::sync_hud(&lines);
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
        if self.camera.position.y > MAX_FLIGHT_ALTITUDE_M {
            self.camera.position.y = MAX_FLIGHT_ALTITUDE_M;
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

    fn place_labels(&mut self, view_proj: Mat4, hover: Option<u64>) {
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let eye = self.camera.position;
        let mut inputs = Vec::with_capacity(self.peaks.len());
        for (peak, &anchor) in self.peaks.iter().zip(self.anchors.iter()) {
            let (east, north) = self.layout.projection.to_local(peak.lon, peak.lat);
            let world = Vec3::new(east as f32, anchor, north as f32);
            let distance = eye.distance(world);
            let (x, y, on_screen) = match project_css(view_proj, world, css_w, css_h) {
                Some((px, py))
                    if px > -80.0 && py > -80.0 && px < css_w + 80.0 && py < css_h + 80.0 =>
                {
                    (px, py, true)
                }
                Some((px, py)) => (px, py, false),
                None => (0.0, 0.0, false),
            };
            let occluded = on_screen && occlusion_matters(peak.tier, distance) && {
                let sample = |sx: f64, sy: f64| self.layout.sample_elevation(&self.heights, sx, sy);
                occluded_by_ridge([eye.x, eye.y, eye.z], east, north, anchor, sample)
            };
            inputs.push(LabelInput::from_peak(
                peak, x, y, distance, occluded, on_screen,
            ));
        }
        // Keep clear of every open panel, card, banner and control.
        self.label_layout.set_blocked(&photos::blocked_rects());
        let placed = self
            .label_layout
            .place(&inputs, (css_w, css_h), now_ms() as f32, hover);
        let selected = self.label_layout.selected();
        overlay::sync(&placed, selected, &mut self.label_nodes);
    }

    fn selection_ring(&self) -> [f32; 4] {
        let Some(id) = self.label_layout.selected() else {
            return [0.0, 0.0, 150.0, 0.0];
        };
        let Some(peak) = self.peaks.iter().find(|peak| peak.id == id) else {
            return [0.0, 0.0, 150.0, 0.0];
        };
        let (east, north) = self.layout.projection.to_local(peak.lon, peak.lat);
        [east as f32, north as f32, 150.0, 1.0]
    }
}

impl Camera {
    fn matrices(&self, aspect: f32, ground: f32) -> (Mat4, Mat4) {
        let clearance = (self.position.y - ground).max(1.0);
        let near = (clearance * 0.04).clamp(0.4, 50.0);
        let view_proj = crate::project::camera_view_proj(
            self.position,
            self.heading_deg,
            self.pitch_deg,
            self.fov_y_deg,
            aspect.max(0.05),
            near,
            80_000.0,
        );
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
    base_max: u32,
    stride: u32,
) -> Result<(HashMap<TileId, Vec<u16>>, HashMap<TileId, GpuMesh>), String> {
    // Only the GLO-30 base is loaded up front; the fine levels come on demand.
    let ids: Vec<TileId> = layout
        .all_tiles()
        .into_iter()
        .filter(|id| id.level <= base_max)
        .collect();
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
        set_status(&format!("Chargement du relief {done}/{total}"));
    }
    set_status("Construction du relief…");
    let mut meshes = HashMap::with_capacity(total);
    for id in &ids {
        let tile = heights
            .get(id)
            .ok_or_else(|| format!("missing tile {id}"))?;
        let cpu = build_mesh_strided(layout, *id, tile, stride)
            .map_err(|err| format!("mesh {id}: {err}"))?;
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

fn device_pixel_ratio() -> f32 {
    web_sys::window()
        .map(|window| window.device_pixel_ratio() as f32)
        .unwrap_or(1.0)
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

fn viewpoint_for(summit: Vec3) -> Camera {
    // North-west of the summit, looking at the anchor, so the peak sits clear
    // of the card on the right.
    let eye = Vec3::new(summit.x - 260.0, summit.y + 340.0, summit.z + 980.0);
    let toward = summit - eye;
    let heading = toward.x.atan2(toward.z).to_degrees();
    let horizontal = (toward.x * toward.x + toward.z * toward.z).sqrt().max(1.0);
    let pitch = toward.y.atan2(horizontal).to_degrees().clamp(-32.0, -6.0);
    Camera {
        position: eye,
        heading_deg: heading,
        pitch_deg: pitch,
        fov_y_deg: FLIGHT_FOV_DEG,
    }
}

fn lerp_deg(from: f32, to: f32, t: f32) -> f32 {
    let mut delta = (to - from) % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    from + delta * t
}

fn set_fly_state(state: &str) {
    if let Some(body) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.body())
    {
        let _ = body.set_attribute("data-fly", state);
    }
}

fn is_flight_key(code: &str) -> bool {
    is_walk_key(code)
        || matches!(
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
