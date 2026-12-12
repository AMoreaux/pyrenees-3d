//! « Mode Trail » (US-22) in the frame loop: entering and leaving, the two
//! sub-modes (Rejeu along a visible track, Course libre on the keyboard),
//! the runner's animation and its GPU uniform, the chase camera, the fades
//! of the vegetation around the runner, the dock, the replay sun, the
//! auto-pauses and `pyren3dTrailInfo`.
//!
//! Child module of `app`. The arithmetic is `pyren3d_terrain::trail_mode`;
//! the page side is `crate::trail_mode`, the GPU side `crate::runner_gpu`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

use glam::{Mat4, Vec3};
use pyren3d_terrain::physio::compare::{compare, Comparison, RefTrack};
use pyren3d_terrain::physio::hydratation::Hydration;
use pyren3d_terrain::physio::hydratation_ui::{hud_hydration, hud_water};
use pyren3d_terrain::physio::materiel::{step_allowed, Impact};
use pyren3d_terrain::physio::model::{m_tech, Conditions, Surface};
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::realiste_ui::{
    compare_markup, gauges, pause_markup, secondary_line, ZONE_COLORS,
};
use pyren3d_terrain::physio::sac_ui::{absorption_text, hatch};
use pyren3d_terrain::physio::session::{Bilan, Frame, Realiste};
use pyren3d_terrain::physio::thermique::{Thermal, ThermalWeather};
use pyren3d_terrain::physio::thermique_ui::hud_thermal;
use pyren3d_terrain::sortie::sim::{
    realiste_for_with, GearBlock, ManualInput, Motion, Setup, Sortie,
};
use pyren3d_terrain::trail_mode::anim::{
    animated_track_speed, cadence_factor, clip_rate, descent_posture, ik_enabled, target_weights,
    AnimWeights, WeightBlender,
};
use pyren3d_terrain::trail_mode::camera::{ChaseCamera, Recentre};
use pyren3d_terrain::trail_mode::daylight::daylight_clamp;
use pyren3d_terrain::trail_mode::glb::parse_glb;
use pyren3d_terrain::trail_mode::hud::{
    arrival_message, format_alt, format_chrono, format_km, format_multiplier, format_pace,
    format_progress, format_slope, format_speed_kmh, format_time, gap_message, photo_message,
    stop_message, TrailPrefs, ESTIMATED_LABEL, NO_TRACK_MESSAGE, OUTSIDE_MESSAGE, RUNNER_CREDIT,
    SUN_MESSAGE,
};
use pyren3d_terrain::trail_mode::keys::{SubMode, TrailKey, UNAVAILABLE_MESSAGE};
use pyren3d_terrain::trail_mode::replay::{
    cumulative, step_multiplier, PartTimes, Playback, ReplayEvent, Timeline,
};
use pyren3d_terrain::trail_mode::skeleton::Rig;
use pyren3d_terrain::trail_mode::snap::{SnapIndex, SnapStatus, Snapper};
use pyren3d_terrain::trail_mode::spec::*;
use pyren3d_terrain::trail_mode::speed::{
    find_start, free_step, free_step_with, wrap_deg, Blocked, FreeRunner, RunKeys, Terrain,
    GLACIER_MESSAGE,
};
use pyren3d_terrain::{
    ground_height, hex_to_linear_rgba, AreaBounds, CameraMode, DrapedPoint, OsmAreas,
    QuadtreeLayout, TileId, EYE_HEIGHT_M, GROUND_FOV_DEG,
};

use super::{now_ms, App, Camera, FLIGHT_FOV_DEG};
use crate::runner_gpu::{self, RunnerUniform, MAX_JOINTS};
use crate::trail_mode::{self as ui, DockView, TrailAction};

const ASSET_URL: &str = "assets/runner.glb";
/// Opacity of the runner's shadow on the ground.
const SHADOW_OPACITY: f64 = 0.42;
/// The replay sun moves in steps of this much track time (the shadow map is
/// redrawn when the sun moves).
const SUN_STEP_S: f64 = 300.0;
/// The remaining part of the active track is redrawn when the runner moved
/// this far along it, metres.
const SPLIT_STEP_M: f64 = 2.0;
/// Course libre: the altitude profile keeps this much distance, metres.
const LAST_KM_M: f64 = 1_000.0;

thread_local! {
    static ASSET: RefCell<Option<Result<Vec<u8>, String>>> = const { RefCell::new(None) };
}

/// The terrain as the free run sees it.
struct World<'a> {
    layout: &'a QuadtreeLayout,
    heights: &'a HashMap<TileId, Vec<u16>>,
    bounds: &'a AreaBounds,
    areas: Option<&'a OsmAreas>,
}

impl Terrain for World<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f32> {
        ground_height(self.layout, self.heights, x, y)
    }
    fn in_bounds(&self, x: f64, y: f64) -> bool {
        self.bounds.contains(x, y)
    }
    fn in_water(&self, x: f64, y: f64) -> bool {
        self.areas.is_some_and(|a| a.in_water(x, y))
    }
    fn in_glacier(&self, x: f64, y: f64) -> bool {
        self.areas.is_some_and(|a| a.in_glacier(x, y))
    }
}

/// Distance, D+ and time of the Course libre (↺ resets them).
#[derive(Default)]
struct FreeStats {
    distance: f64,
    ascent: f64,
    time: f64,
    /// Lowest height since the last counted climb (5 m hysteresis, US-11).
    low: Option<f64>,
    /// (distance, altitude) of the last kilometre.
    history: VecDeque<(f64, f64)>,
}

impl FreeStats {
    fn push(&mut self, step: f64, h: f64, dt: f64) {
        self.time += dt;
        self.distance += step;
        let low = self.low.get_or_insert(h);
        if h < *low {
            *low = h;
        } else if h - *low > pyren3d_terrain::ELEVATION_THRESHOLD_M {
            self.ascent += h - *low;
            *low = h;
        }
        if self
            .history
            .back()
            .is_none_or(|(d, _)| self.distance - d >= 5.0)
        {
            self.history.push_back((self.distance, h));
        }
        while self
            .history
            .front()
            .is_some_and(|(d, _)| self.distance - d > LAST_KM_M)
        {
            self.history.pop_front();
        }
    }
}

/// The Réaliste sub-mode (US-25, US-26): the engine of the active profile,
/// its state, the effort control, the pause and the session since the
/// sub-mode was entered (or the last bilan). US-32: all of it lives in the
/// run ([`Sortie`]: Prête → En cours → En pause → Terminée), whose single
/// 1 s step advances the model, by hand as in the autoplay.
pub(super) struct Physio {
    /// `profil::version()` the engine was built from.
    pub(super) version: u64,
    pub(super) run: Sortie,
    pub(super) frame: Option<Frame>,
    grade: Option<&'static str>,
    pub(super) surface: Surface,
    /// US-32, by hand: the trail grade under the runner, the slope, the
    /// metres moved since the last 1 s step and Maj held meanwhile.
    pub(super) difficulty: Option<pyren3d_terrain::Difficulty>,
    pub(super) slope: f64,
    pub(super) pending_m: f64,
    pub(super) boost: bool,
    /// US-34: the matrix at the runner this frame (by hand).
    pub(super) gear_here: Option<Impact>,
}

impl Physio {
    fn new(version: u64, profile: &pyren3d_terrain::physio::profile::Profile) -> Self {
        // US-28 / 29 / 31: the run carries the Sac's food, water and layers
        // (a snapshot of it), the profile's sweat rate.
        // US-34: and the gear of the Sac's « Matériel technique ».
        let rt = realiste_for_with(profile, &crate::sac::current(), &crate::sac::materiel());
        Self {
            version,
            run: Sortie::new(rt, None, Setup::default()),
            frame: None,
            grade: None,
            surface: Surface::Normal,
            difficulty: None,
            slope: 0.0,
            pending_m: 0.0,
            boost: false,
            gear_here: None,
        }
    }
}

/// What the Réaliste card shows.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Card {
    Hidden,
    /// The comparison with a track. (US-32: the bilan is the screen of
    /// `app_sortie`, no longer an 8 s card.)
    Compare(String),
}

/// Test hook (dev only): the runner driven along a track polyline with the
/// real model step.
struct Drive {
    /// `(x, y)` of the polyline and the distance along it.
    pts: Vec<[f64; 2]>,
    /// Steps per frame (simulated time).
    time_scale: u32,
    /// Index of the segment reached.
    seg: usize,
}

impl Drive {
    /// Tangent (degrees, 0 = north, clockwise) and a pull back onto the
    /// polyline for the point `p`; `None` past the end.
    fn guide(&mut self, p: [f64; 2]) -> Option<(f64, [f64; 2])> {
        let n = self.pts.len();
        let mut best: Option<(f64, usize, [f64; 2], f64)> = None;
        for i in self.seg..(self.seg + 20).min(n.saturating_sub(1)) {
            let (a, b) = (self.pts[i], self.pts[i + 1]);
            let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = (vx * vx + vy * vy).max(1e-9);
            let u = (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len2).clamp(0.0, 1.0);
            let q = [a[0] + u * vx, a[1] + u * vy];
            let dist = (q[0] - p[0]).hypot(q[1] - p[1]);
            if best.is_none_or(|b| dist < b.0 - 1e-6) {
                best = Some((dist, i, q, u));
            }
        }
        let (_, i, q, u) = best?;
        self.seg = i;
        if i + 2 >= n && u >= 0.999 {
            return None;
        }
        let (a, b) = (self.pts[i], self.pts[i + 1]);
        let heading = wrap_deg((b[0] - a[0]).atan2(b[1] - a[1]).to_degrees());
        Some((heading, [(q[0] - p[0]) * 0.3, (q[1] - p[1]) * 0.3]))
    }
}

pub(super) struct TrailModeState {
    pub(super) prefs: TrailPrefs,
    pub sub: SubMode,
    pub(super) previous: CameraMode,
    pub(super) rig: Option<Rig>,
    pub(super) asset_requested: bool,
    pub(super) asset_error: Option<String>,
    /// Active track of the Rejeu.
    pub(super) track_id: Option<String>,
    pub(super) timeline: Option<(String, usize, Timeline)>,
    pub(super) playback: Playback,
    /// Last playhead of each track during the session.
    pub(super) session_t: HashMap<String, f64>,
    pub(super) free: FreeRunner,
    stats: FreeStats,
    pub(super) physio: Option<Physio>,
    /// Last bilan of the Réaliste (memory only, PO 6.6 A).
    pub(super) bilan: Option<Bilan>,
    /// Visible tracks the last bilan matches: `(id, name, colour)`.
    pub(super) candidates: Vec<(String, String, String)>,
    pub(super) comparison: Option<(String, String, String, Comparison)>,
    pub(super) card: Card,
    /// U in the Réaliste: gauges and dock hidden.
    pub(super) hud_hidden: bool,
    /// Simulated Maj of `pyren3dRealisteSet({ boost })` until this time.
    pub(super) boost_until: f64,
    drive: Option<Drive>,
    pub(super) snapper: Snapper,
    pub(super) snap_index: Option<(usize, SnapIndex)>,
    pub(super) snap_status: SnapStatus,
    pub(super) camera: ChaseCamera,
    pub(super) blender: WeightBlender,
    pub(super) phases: [f32; 4],
    pub(super) posture: (f64, f64),
    pub(super) ik: f64,
    /// Feet of the runner, `[east, up, north]`, and its body heading.
    pub(super) feet: [f64; 3],
    pub(super) heading: f64,
    pub(super) speed: f64,
    pub(super) slope: f64,
    pub(super) fade: f64,
    pub(super) blocked_shown: Option<&'static str>,
    pub(super) glacier_shown: bool,
    pub(super) resume_at: Option<f64>,
    pub(super) auto_paused: bool,
    /// Instant lighting the replay (Unix ms), decision 25.
    pub sun: Option<f64>,
    pub(super) sun_announced: bool,
    pub(super) held: Vec<String>,
    pub(super) held_until: f64,
    /// « Rejouer »: play once the entry transition is over.
    pub(super) autoplay: bool,
    pub(super) photos_seen: HashSet<String>,
    pub(super) split_d: f64,
    pub(super) profile_d: f64,
    pub(super) dock_estimated: bool,
    /// Terrain tiles drawn last frame, sorted: the runner stands on their
    /// mesh, not on the bilinear DEM (a coarse mesh would hide its legs).
    pub(super) drawn: Vec<(u32, u32, u32)>,
    /// « Partir en Réaliste » (US-27): where the runner enters, `(east,
    /// north, heading)`, read by the next `trail_enter` only.
    pub(super) enter_at: Option<(f64, f64, f64)>,
}

impl TrailModeState {
    pub fn new() -> Self {
        let prefs = ui::load_prefs();
        let replay = prefs.sub_mode() == SubMode::Replay;
        Self {
            sub: prefs.sub_mode(),
            previous: CameraMode::Map,
            rig: None,
            asset_requested: false,
            asset_error: None,
            track_id: None,
            timeline: None,
            playback: Playback {
                multiplier_index: prefs.multiplier_index,
                ..Playback::default()
            },
            session_t: HashMap::new(),
            free: FreeRunner::new(0.0, 0.0, 0.0),
            stats: FreeStats::default(),
            physio: None,
            bilan: None,
            candidates: Vec::new(),
            comparison: None,
            card: Card::Hidden,
            hud_hidden: false,
            boost_until: 0.0,
            drive: None,
            snapper: Snapper::new(prefs.snap),
            snap_index: None,
            snap_status: SnapStatus::Free,
            camera: ChaseCamera::new(replay, prefs.camera_distance_m),
            blender: WeightBlender::default(),
            phases: [0.0; 4],
            posture: (0.0, 0.0),
            ik: 0.0,
            feet: [0.0; 3],
            heading: 0.0,
            speed: 0.0,
            slope: 0.0,
            fade: 0.0,
            blocked_shown: None,
            glacier_shown: false,
            resume_at: None,
            auto_paused: false,
            sun: None,
            sun_announced: false,
            held: Vec::new(),
            held_until: 0.0,
            autoplay: false,
            photos_seen: HashSet::new(),
            split_d: f64::NAN,
            profile_d: f64::NAN,
            dock_estimated: false,
            drawn: Vec::new(),
            prefs,
            enter_at: None,
        }
    }

    /// After a re-drape of part `part` of track `track_id` over the point
    /// indices `changed` (US-23): when it is the replayed track, the metre
    /// samples there take the new heights. The playhead, direction and speed
    /// are not touched. Returns whether the timeline changed.
    pub(super) fn refresh_track_heights(
        &mut self,
        track_id: &str,
        parts: &[Vec<DrapedPoint>],
        part: usize,
        changed: std::ops::RangeInclusive<usize>,
    ) -> bool {
        let Some((id, _, timeline)) = self.timeline.as_mut() else {
            return false;
        };
        let Some(points) = parts.get(part).filter(|p| !p.is_empty()) else {
            return false;
        };
        if id != track_id {
            return false;
        }
        // The timeline leaves out empty parts.
        let index = parts[..part].iter().filter(|p| !p.is_empty()).count();
        timeline.refresh_heights(index, points, changed) > 0
    }

    fn save(&mut self) {
        self.prefs.set_sub_mode(self.sub);
        self.prefs.multiplier_index = self.playback.multiplier_index;
        self.prefs.snap = self.snapper.enabled;
        self.prefs.camera_distance_m = Some(self.camera.distance);
        ui::save_prefs(&self.prefs);
    }
}

fn now_s() -> f64 {
    now_ms() / 1_000.0
}

fn request_asset() {
    wasm_bindgen_futures::spawn_local(async {
        let result = super::fetch_bytes(ASSET_URL).await;
        ASSET.with(|slot| *slot.borrow_mut() = Some(result));
    });
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

impl App {
    fn trail_world(&self) -> World<'_> {
        World {
            layout: &self.layout,
            heights: &self.heights,
            bounds: &self.bounds,
            areas: self.trail_state.areas.as_deref(),
        }
    }

    /// The drawn ground under `(x, y)` (the runner's feet).
    pub(super) fn trail_ground_at(&self, x: f64, y: f64) -> f64 {
        self.trail_ground(x, y)
    }

    fn trail_ground(&self, x: f64, y: f64) -> f64 {
        drawn_ground(
            &self.layout,
            &self.heights,
            &self.trail.drawn,
            self.relief.stride(),
            x,
            y,
        )
        .map_or(f64::from(self.elevation_min), f64::from)
    }

    /// The tiles drawn this frame (called after the LOD selection).
    pub(super) fn trail_note_drawn(&mut self, drawn: &[TileId]) {
        if self.mode != CameraMode::Trail {
            return;
        }
        let mut keys: Vec<(u32, u32, u32)> = drawn.iter().map(|t| (t.level, t.x, t.y)).collect();
        keys.sort_unstable();
        self.trail.drawn = keys;
    }

    /// Visible tracks, the selected one first, then the most recent.
    fn trail_tracks(&self) -> Vec<&super::app_tracks::LoadedTrack> {
        let selected = self.track_state.selected.as_deref();
        let mut list: Vec<_> = self
            .track_state
            .tracks
            .iter()
            .filter(|t| t.stored.visible && t.draped.stats.distance_m > 1.0)
            .collect();
        list.sort_by_key(|t| Some(t.stored.id.as_str()) != selected);
        list
    }

    fn trail_track(&self) -> Option<&super::app_tracks::LoadedTrack> {
        let id = self.trail.track_id.as_deref()?;
        self.track_state
            .tracks
            .iter()
            .find(|t| t.stored.id == id && t.stored.visible)
    }

    /// The timeline of the active track, rebuilt when it changed.
    fn trail_timeline(&mut self) -> bool {
        let Some(track) = self.trail_track() else {
            self.trail.timeline = None;
            return false;
        };
        let points: usize = track.draped.parts.iter().map(Vec::len).sum();
        let id = track.stored.id.clone();
        if self
            .trail
            .timeline
            .as_ref()
            .is_some_and(|(tid, n, _)| *tid == id && *n == points)
        {
            return true;
        }
        let local = track.stored.local_parts(&self.layout.projection);
        let times: Vec<PartTimes> = local
            .iter()
            .zip(&track.draped.parts)
            .enumerate()
            .filter(|(_, (_, draped))| !draped.is_empty())
            .map(|(i, (part, draped))| PartTimes {
                d: cumulative(part, draped[0].d),
                t: (0..part.len())
                    .map(|k| track.stored.point_time(i, k))
                    .collect(),
            })
            .collect();
        let timeline = Timeline::build(&track.draped.parts, &times);
        self.trail.timeline = Some((id, points, timeline));
        true
    }

    // --- entering and leaving ------------------------------------------

    /// Camera of the transition into the Trail; sets the runner up.
    pub(super) fn trail_enter(&mut self, from: CameraMode) -> Camera {
        if from != CameraMode::Trail {
            self.trail.previous = from;
        }
        if !self.trail.asset_requested {
            self.trail.asset_requested = true;
            request_asset();
        }
        ui::set_active(true);
        self.trail.fade = 0.0;
        self.trail.sun_announced = false;
        self.trail.photos_seen.clear();
        self.trail.stats = FreeStats::default();
        let tracks = self.trail_tracks();
        let wanted = self
            .trail
            .track_id
            .clone()
            .filter(|id| tracks.iter().any(|t| t.stored.id == *id))
            .or_else(|| tracks.first().map(|t| t.stored.id.clone()));
        let can_replay = wanted.is_some();
        let enter_at = self.trail.enter_at.take();
        let sub = if enter_at.is_some() {
            // US-27 « Partir en Réaliste »: the runner on its feet at the
            // route start (the form opens afterwards without a profile).
            if crate::profil::active_profile().is_some() {
                SubMode::Realistic
            } else {
                SubMode::FreeRun
            }
        } else if can_replay
            && (self.trail.prefs.sub_mode() == SubMode::Replay || self.trail.autoplay)
        {
            SubMode::Replay
        } else if self.trail.prefs.sub_mode() == SubMode::Realistic
            && !self.trail.autoplay
            && crate::profil::active_profile().is_some()
        {
            SubMode::Realistic
        } else {
            SubMode::FreeRun
        };
        self.trail.track_id = wanted;
        if !can_replay {
            ui::show_pill(NO_TRACK_MESSAGE, TOAST_NO_TRACK_S, false, now_s());
        }
        self.trail.sub = sub;
        match sub {
            SubMode::Replay => {
                self.trail_timeline();
                let id = self.trail.track_id.clone().unwrap_or_default();
                let t = self.trail.session_t.get(&id).copied().unwrap_or(0.0);
                if let Some((_, _, tl)) = &self.trail.timeline {
                    self.trail.playback.seek(tl, t);
                }
                self.trail.playback.playing = false;
                self.trail_place_replay(0.0);
            }
            SubMode::FreeRun | SubMode::Realistic => {
                if sub == SubMode::Realistic {
                    self.trail_physio_reset();
                    // US-32: « Prête » and its pill.
                    self.sortie_entered();
                }
                let start = if let Some((x, y, _)) = enter_at {
                    (x, y)
                } else if from == CameraMode::Ground {
                    self.walker.unwrap_or((
                        f64::from(self.camera.position.x),
                        f64::from(self.camera.position.z),
                    ))
                } else {
                    self.centre_target().map(|p| (p[0], p[2])).unwrap_or((
                        f64::from(self.camera.position.x),
                        f64::from(self.camera.position.z),
                    ))
                };
                let (x, y) = self.trail_valid_start(start);
                let heading = enter_at.map_or(f64::from(self.camera.heading_deg), |e| e.2);
                self.trail.free = FreeRunner::new(x, y, heading);
                self.trail_place_free();
            }
        }
        let replay = sub == SubMode::Replay;
        self.trail.camera = ChaseCamera::new(replay, self.trail.prefs.camera_distance_m);
        let layout = &self.layout;
        let heights = &self.heights;
        let sample = |x: f64, z: f64| ground_height(layout, heights, x, z);
        let (eye, heading, pitch) = self.trail.camera.update(
            self.trail.feet,
            self.trail.heading,
            Recentre::None,
            false,
            0.0,
            &sample,
        );
        self.trail.save();
        Camera {
            position: Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32),
            heading_deg: heading as f32,
            pitch_deg: pitch as f32,
            fov_y_deg: TRAIL_FOV_DEG as f32,
        }
    }

    /// Start point: as asked when valid, else within 50 m, else the nearest
    /// trail point, else as asked.
    fn trail_valid_start(&mut self, (x, y): (f64, f64)) -> (f64, f64) {
        let (x, y) = self.bounds.clamp(x, y);
        if let Some(p) = find_start(&self.trail_world(), x, y) {
            return p;
        }
        self.trail_snap_index();
        self.trail
            .snap_index
            .as_ref()
            .and_then(|(_, index)| index.nearest([x, y], 3_000.0))
            .map_or((x, y), |c| (c.point[0], c.point[1]))
    }

    /// Duration of the entry transition.
    pub(super) fn trail_enter_s(&self) -> f32 {
        if super::app_map::reduced_motion() {
            ENTER_REDUCED_S as f32
        } else {
            ENTER_S as f32
        }
    }

    /// Camera when leaving the Trail for `target`. Map: an orbit centred on
    /// the runner; Flight: the pose kept; Au sol: the runner's place and
    /// heading, eye at 1.7 m.
    pub(super) fn trail_exit_camera(&mut self, target: CameraMode) -> Camera {
        let [x, y, z] = self.trail.feet;
        match target {
            CameraMode::Ground => {
                self.eye.reset();
                self.walker = Some((x, z));
                let ground = self.walk_ground(x as f32, z as f32);
                Camera {
                    position: Vec3::new(x as f32, ground + EYE_HEIGHT_M, z as f32),
                    heading_deg: self.trail.heading as f32,
                    pitch_deg: 0.0,
                    fov_y_deg: GROUND_FOV_DEG,
                }
            }
            CameraMode::Map => {
                let heading = f64::from(self.camera.heading_deg);
                let (pitch, distance) = (-40.0f64, 900.0);
                let h = heading.to_radians();
                let back = distance * pitch.to_radians().cos();
                Camera {
                    position: Vec3::new(
                        (x - h.sin() * back) as f32,
                        (y + distance * (-pitch).to_radians().sin()) as f32,
                        (z - h.cos() * back) as f32,
                    ),
                    heading_deg: heading as f32,
                    pitch_deg: pitch as f32,
                    fov_y_deg: FLIGHT_FOV_DEG,
                }
            }
            _ => Camera {
                fov_y_deg: FLIGHT_FOV_DEG,
                ..self.camera
            },
        }
    }

    /// The mode left the Trail: hide everything, restore the sun.
    pub(super) fn trail_left(&mut self) {
        if self.trail.sub == SubMode::Realistic {
            self.trail_realiste_end();
            self.sortie_left();
            self.sortie.route = None;
            self.sac.route_s = None;
            self.sac.route_water = None;
        }
        self.trail.drive = None;
        ui::set_active(false);
        ui::paint_dock(None);
        ui::hide_pill();
        self.trail.sun = None;
        self.trail.autoplay = false;
        self.trail.playback.playing = false;
        self.trail.auto_paused = false;
        self.trail.resume_at = None;
        self.trail.held.clear();
        self.gpu.runner.visible = false;
        self.gpu.vegetation.runner_fade = [0.0; 4];
        self.track_state.trail_split = None;
        self.track_state.ribbons_dirty = true;
        self.trail.split_d = f64::NAN;
        if let Some(id) = &self.trail.track_id {
            self.trail
                .session_t
                .insert(id.clone(), self.trail.playback.t);
        }
        self.publish_trail_info();
    }

    /// « Partir en Réaliste » from the discovery (US-27): into the Trail
    /// (or staying there), the runner at `(x, y)` facing `heading`, in the
    /// Réaliste. A session under way ends first (its bilan). Without a
    /// profile the US-25 behaviour applies: the form opens, and the
    /// Réaliste starts there once it is saved.
    pub(super) fn trail_start_realiste_at(&mut self, x: f64, y: f64, heading: f64) {
        if self.mode != CameraMode::Trail {
            self.trail.enter_at = Some((x, y, heading));
            self.switch_mode(CameraMode::Trail);
            self.trail.enter_at = None;
        }
        if self.trail.sub == SubMode::Realistic {
            self.trail_realiste_end();
        }
        if !self.trail.sub.keyboard() {
            self.trail_set_sub(SubMode::FreeRun);
        }
        let (x, y) = self.trail_valid_start((x, y));
        self.trail.free = FreeRunner::new(x, y, heading);
        self.trail_place_free();
        self.trail.camera.heading = heading;
        self.trail.camera.yaw_offset = 0.0;
        self.trail.camera.snap();
        self.trail_set_sub(SubMode::Realistic);
    }

    /// Feet of the runner, `[east, up, north]` (US-27 « position actuelle »).
    pub(super) fn trail_feet(&self) -> [f64; 3] {
        self.trail.feet
    }

    /// In the Réaliste (US-30: the weather pill and the hook's readout).
    pub(super) fn trail_realiste_active(&self) -> bool {
        self.mode == CameraMode::Trail && self.trail.sub == SubMode::Realistic
    }

    /// U pressed in the Réaliste (everything hidden, the water markers too).
    pub(super) fn trail_realiste_hidden(&self) -> bool {
        self.trail.hud_hidden
    }

    /// The Réaliste with its gauges shown (U not pressed): the weather pill.
    pub(super) fn trail_realiste_hud_visible(&self) -> bool {
        self.trail_realiste_active() && !self.trail.hud_hidden
    }

    /// US-28: the running Réaliste (its fuel, its pause).
    pub(super) fn trail_realiste_mut(&mut self) -> Option<&mut Realiste> {
        if !self.trail_realiste_active() {
            return None;
        }
        self.trail.physio.as_mut().map(|p| &mut p.run.rt)
    }

    /// US-28: the Réaliste's engine, active or not (the Sac's changes).
    pub(super) fn trail_physio_mut(&mut self) -> Option<&mut Realiste> {
        self.trail.physio.as_mut().map(|p| &mut p.run.rt)
    }

    pub(super) fn trail_physio_rt(&self) -> Option<&Realiste> {
        self.trail.physio.as_ref().map(|p| &p.run.rt)
    }

    /// US-28: the glycogen share of the last frame and whether the reserves
    /// are low (« Réserves basses »).
    pub(super) fn trail_realiste_frame(&self) -> Option<(f64, bool)> {
        if !self.trail_realiste_active() {
            return None;
        }
        let f = self.trail.physio.as_ref()?.frame?;
        Some((f.readout.glycogen_frac, f.readout.refuel_needed))
    }

    /// US-28: the Sac's « Partir en Réaliste » in the Trail: the Réaliste
    /// sub-mode, as B does (the profile form without a profile).
    pub(super) fn trail_go_realiste(&mut self) {
        self.trail_set_sub(SubMode::Realistic);
    }

    /// The mode the Trail returns to.
    pub(super) fn trail_previous(&self) -> CameraMode {
        self.trail.previous
    }

    // --- sub-modes ---------------------------------------------------------

    fn trail_set_sub(&mut self, sub: SubMode) {
        if sub == self.trail.sub {
            return;
        }
        match sub {
            SubMode::Replay => {
                if self.trail.track_id.is_none() || self.trail_track().is_none() {
                    self.trail.track_id = self.trail_tracks().first().map(|t| t.stored.id.clone());
                }
                if self.trail_track().is_none() {
                    ui::show_pill(NO_TRACK_MESSAGE, TOAST_NO_TRACK_S, false, now_s());
                    return;
                }
                self.trail_realiste_leave();
                self.trail.sub = SubMode::Replay;
                self.trail_timeline();
                self.trail.playback.playing = false;
                self.trail.fade = 0.0;
                self.trail_place_replay(0.0);
                self.trail.camera.snap();
            }
            SubMode::FreeRun | SubMode::Realistic => {
                if sub == SubMode::Realistic && !self.trail_physio_reset() {
                    // No complete profile: the form opens; the Réaliste
                    // starts once it is saved.
                    crate::profil::open(true);
                    return;
                }
                if sub == SubMode::FreeRun {
                    self.trail_realiste_leave();
                    self.trail.physio = None;
                }
                let keep = self.trail.sub.keyboard();
                self.trail.sub = sub;
                if sub == SubMode::Realistic {
                    self.sortie_entered();
                }
                if keep {
                    // Course libre ↔ Réaliste: the runner stays where it is.
                    self.trail.stats = FreeStats::default();
                    self.trail.save();
                    return;
                }
                let [x, _, z] = self.trail.feet;
                let (x, z) = self.trail_valid_start((x, z));
                self.trail.free = FreeRunner::new(x, z, self.trail.heading);
                self.trail.sun = None;
                self.trail.stats = FreeStats::default();
                self.trail_place_free();
            }
        }
        self.trail.save();
    }

    fn trail_choose_track(&mut self, id: String) {
        if !self.track_state.tracks.iter().any(|t| t.stored.id == id) {
            return;
        }
        if let Some(old) = &self.trail.track_id {
            self.trail
                .session_t
                .insert(old.clone(), self.trail.playback.t);
        }
        self.trail.track_id = Some(id);
        self.trail.timeline = None;
        self.trail.sun_announced = false;
        self.trail.photos_seen.clear();
        self.trail.playback.t = 0.0;
        self.trail.playback.playing = false;
        self.trail.playback.ended = false;
        if self.trail.sub == SubMode::Replay {
            self.trail_timeline();
            self.trail_place_replay(0.0);
            self.trail.camera.snap();
        } else {
            self.trail_set_sub(SubMode::Replay);
        }
    }

    /// « Rejouer » ▶: shows the track, opens its Rejeu, plays at the end of
    /// the transition (from the profile cursor if it was just hovered).
    fn trail_replay_track(&mut self, id: String) {
        let Some(track) = self
            .track_state
            .tracks
            .iter_mut()
            .find(|t| t.stored.id == id)
        else {
            return;
        };
        if !track.stored.visible {
            track.stored.visible = true;
            track.stored.updated_at_ms = js_sys::Date::now();
            crate::store::persist(track.stored.clone());
            self.track_state.ribbons_dirty = true;
            self.track_state.ui_dirty = true;
        }
        let hovered = crate::tracks::profile_hover()
            .filter(|_| self.track_state.selected.as_deref() == Some(id.as_str()));
        self.trail.autoplay = true;
        self.trail.track_id = Some(id.clone());
        self.trail.timeline = None;
        self.trail.session_t.remove(&id);
        if self.mode == CameraMode::Trail {
            self.trail_choose_track(id);
            self.trail_set_sub(SubMode::Replay);
        } else {
            self.trail.prefs.set_sub_mode(SubMode::Replay);
            self.switch_mode(CameraMode::Trail);
        }
        if self.trail_timeline() {
            if let Some((_, _, tl)) = &self.trail.timeline {
                let t = hovered.map_or(0.0, |d| tl.time_at_distance(d));
                self.trail.playback.seek(tl, t);
            }
            self.trail_place_replay(0.0);
        }
    }

    // --- Réaliste (US-25) --------------------------------------------------

    /// A fresh engine and state from the active profile; `false` without
    /// one.
    fn trail_physio_reset(&mut self) -> bool {
        match crate::profil::active_profile() {
            Some(profile) => {
                self.trail.physio = Some(Physio::new(crate::profil::version(), &profile));
                true
            }
            None => {
                self.trail.physio = None;
                false
            }
        }
    }

    /// The model readout for `pyren3dTrailInfo` and `pyren3dProfilInfo`
    /// (never broadcast).
    fn trail_physio_json(&self) -> serde_json::Value {
        let Some(p) = self
            .trail
            .physio
            .as_ref()
            .filter(|_| self.mode == CameraMode::Trail && self.trail.sub == SubMode::Realistic)
        else {
            return serde_json::Value::Null;
        };
        let rt = &p.run.rt;
        let effort = rt.effort(false).0.vo2r;
        let Some(f) = p.frame else {
            return serde_json::json!({
                "effortVo2r": effort,
                "targetZone": rt.control.target,
                "paused": rt.paused,
            });
        };
        let r = f.readout;
        // US-31: the thermal balance (never broadcast).
        let thermal = rt.thermal.as_ref().map(|t| {
            let v = &rt.engine.params.vetements;
            serde_json::json!({
                "active": t.active(),
                "state": t.state().key(),
                "stateS": t.state_s,
                "layers": t.layers.iter().map(|l| serde_json::json!({
                    "nom": l.nom, "clo": l.clo, "masseG": l.masse_g,
                    "impermeable": l.impermeable, "worn": l.worn,
                })).collect::<Vec<_>>(),
                "mWm2": t.last.map(|b| b.m_w_m2),
                "vAr": t.last.map(|b| b.v_ar),
                "ireqMinClo": t.last.map(|b| b.ireq_min_clo),
                "ireqNeutralClo": t.last.map(|b| b.ireq_neutral_clo),
                "inDomain": t.last.map(|b| b.in_domain),
                "wornClo": t.last.map(|b| b.worn_clo),
                "effectiveClo": t.last.map(|b| b.effective_clo),
                "wetted": t.last.map(|b| b.wetted),
                "raw": t.last.map(|b| b.raw.key()),
                "gV": t.g_v(v),
                "changeLeftS": t.change_left_s,
                "changes": t.changes,
                "froidS": t.froid_s,
                "confortS": t.confort_s,
                "chaudS": t.chaud_s,
                "bandS": t.band_s,
                "carriedG": t.carried_g(),
                "coldMessageDue": t.cold_message_due(),
                "events": t.events.iter().map(|e| serde_json::json!({
                    "tS": e.t_s, "index": e.index, "worn": e.worn,
                })).collect::<Vec<_>>(),
            })
        });
        serde_json::json!({
            "effortVo2r": rt.effort(f.boost_active).0.vo2r,
            "targetZone": rt.control.target,
            "askedZone": f.zone,
            "boost": f.boost_active,
            "paused": rt.paused,
            "souffleEmpty": rt.state.souffle_empty,
            "limit": r.limit.map(|l| format!("{l:?}")),
            "speedMps": r.speed_mps,
            "gait": r.gait.label(),
            "vo2r": r.vo2r,
            "vo2": r.vo2,
            "vo2maxAlt": r.vo2max_alt,
            "vo2maxRatio": r.vo2max_ratio,
            "altitudeExtrapolated": r.altitude_extrapolated,
            "slopeOutOfDomain": r.slope_out_of_domain,
            "descentCapped": r.descent_capped,
            "hrModel": r.hr_model,
            "hr": r.hr,
            "drift": r.drift,
            "zone": r.zone,
            "glycogenG": r.glycogen_g,
            "glycogenFrac": r.glycogen_frac,
            "refuelNeeded": r.refuel_needed,
            "souffle": r.souffle,
            "mTech": r.m_tech,
            "grade": p.grade,
            "surface": p.surface.key(),
            "elapsedS": rt.state.elapsed_s,
            "movingS": rt.state.moving_s,
            "session": session_json(&rt.session),
            "carriedKg": rt.mods_now().carried_kg,
            "fluidDeficit": rt.mods_now().fluid_deficit,
            "driftScale": rt.mods_now().drift_scale,
            "refilling": rt.refilling(),
            "souffleRefillScale": rt.mods_now().souffle_refill_scale,
            "thermal": thermal,
        })
    }

    /// Leaving the Réaliste for another sub-mode: the session ends.
    fn trail_realiste_leave(&mut self) {
        if self.trail.sub == SubMode::Realistic {
            self.trail_realiste_end();
            self.sortie_left();
            self.sortie.route = None;
            self.sac.route_s = None;
            self.sac.route_water = None;
            self.trail.drive = None;
            self.trail.hud_hidden = false;
        }
    }

    /// Ends the Réaliste session: its bilan (if any) replaces the last one,
    /// shown for 8 s, then in the dock (« Dernière sortie »). A new session
    /// starts from a rested state.
    pub(super) fn trail_realiste_end(&mut self) {
        if self.trail.physio.is_none() {
            return;
        }
        // US-32: the run's bilan screen, before the Réaliste resets.
        if self.trail.physio.as_ref().is_some_and(|p| p.run.started()) {
            self.sortie_finish();
        }
        let Some(physio) = self.trail.physio.as_mut() else {
            return;
        };
        physio.frame = None;
        self.trail.drive = None;
        let bilan = physio.run.rt.finish();
        // US-28: the next session carries the Sac as it is now; the route
        // duration was this session's. US-29: its water too.
        let sac = crate::sac::current();
        physio.run.rt.fuel.load(&sac);
        if let Some(h) = physio.run.rt.hydration.as_mut() {
            h.load(&sac.contenants);
        }
        // US-31: its layers too.
        if let Some(t) = physio.run.rt.thermal.as_mut() {
            t.load(&Params::v1().vetements, &sac.vetements);
        }
        if let Some(bilan) = bilan {
            // US-26 « Comparer à cette trace » reads its breadcrumb; the
            // bilan itself is the US-32 screen (no 8 s card any more).
            self.trail.bilan = Some(bilan);
            self.trail.comparison = None;
            self.trail_candidates();
        }
        self.sortie_fresh_run();
    }

    /// A visible track as the comparison needs it.
    fn trail_ref_track(&self, track: &super::app_tracks::LoadedTrack) -> RefTrack {
        let local = track.stored.local_parts(&self.layout.projection);
        let times: Vec<PartTimes> = local
            .iter()
            .zip(&track.draped.parts)
            .enumerate()
            .filter(|(_, (_, draped))| !draped.is_empty())
            .map(|(i, (part, draped))| PartTimes {
                d: cumulative(part, draped[0].d),
                t: (0..part.len())
                    .map(|k| track.stored.point_time(i, k))
                    .collect(),
            })
            .collect();
        RefTrack::from_parts(&track.draped.parts, &times)
    }

    /// Visible tracks the last bilan matches (once per bilan or opening).
    pub(super) fn trail_candidates(&mut self) {
        let Some(bilan) = &self.trail.bilan else {
            self.trail.candidates.clear();
            return;
        };
        let list: Vec<(String, String, String)> = self
            .trail_tracks()
            .into_iter()
            // US-32: a ghost is never a comparison reference.
            .filter(|t| pyren3d_terrain::fantome::tracks::comparable(&t.stored))
            .filter(|t| {
                pyren3d_terrain::physio::compare::match_track(
                    &bilan.crumbs,
                    &self.trail_ref_track(t),
                )
                .is_some()
            })
            .map(|t| {
                (
                    t.stored.id.clone(),
                    t.stored.name.clone(),
                    t.stored.color.clone(),
                )
            })
            .collect();
        self.trail.candidates = list;
    }

    /// « Comparer à cette trace ».
    fn trail_realiste_compare(&mut self, id: &str) {
        let Some(bilan) = &self.trail.bilan else {
            return;
        };
        let Some(track) = self
            .trail_tracks()
            .into_iter()
            .find(|t| t.stored.id == id && pyren3d_terrain::fantome::tracks::comparable(&t.stored))
        else {
            return;
        };
        let reference = self.trail_ref_track(track);
        let (name, color) = (track.stored.name.clone(), track.stored.color.clone());
        match compare(&bilan.crumbs, &reference) {
            Some(c) => {
                self.trail.comparison = Some((id.to_string(), name, color, c));
                self.trail.card = Card::Compare(id.to_string());
            }
            None => {
                ui::show_pill(
                    "Cette trace ne suit pas le parcours de la sortie",
                    TOAST_UNAVAILABLE_S,
                    false,
                    now_s(),
                );
            }
        }
    }

    /// Once per frame in every mode: the bilan card's 8 s, the overlays and
    /// `pyren3dRealisteInfo`.
    pub(super) fn trail_realiste_overlays(&mut self) {
        let realistic = self.mode == CameraMode::Trail && self.trail.sub == SubMode::Realistic;
        // US-32: the pause on alert and the guard have their own card.
        let paused = realistic
            && self.trail.physio.as_ref().is_some_and(|p| {
                p.run.rt.paused
                    && p.run.pending.is_none()
                    && p.run.phase == pyren3d_terrain::sortie::sim::Phase::Paused
            });
        let pause = paused.then(pause_markup);
        let hidden = realistic && self.trail.hud_hidden;
        let card = match (&self.trail.card, &self.trail.bilan) {
            _ if hidden => None,
            (Card::Compare(id), _) => self
                .trail
                .comparison
                .as_ref()
                .filter(|(cid, ..)| cid == id)
                .map(|(_, name, color, c)| compare_markup(c, name, color)),
            _ => None,
        };
        ui::paint_realiste(pause.as_deref(), card.as_deref());
        let bilan = self.trail.bilan.as_ref().map(|b| {
            serde_json::json!({
                "totalS": b.total_s,
                "movingS": b.moving_s,
                "distanceM": b.distance_m,
                "ascentM": b.ascent_m,
                "descentM": b.descent_m,
                "zoneS": b.zone_s,
                "glycogenStartG": b.glycogen_start_g,
                "glycogenEndG": b.glycogen_end_g,
                "glycogenUsedG": b.glycogen_used_g,
                "avgPaceSPerKm": b.avg_pace_s_per_km,
                "carbIntakeG": b.carb_intake_g,
                "waterL": b.water_l,
                "hydration": b.hydration.map(|h| serde_json::json!({
                    "drunkL": h.drunk_l,
                    "lostL": h.lost_l,
                    "endDeficitPct": h.end_deficit * 100.0,
                    "maxDeficitPct": h.max_deficit * 100.0,
                    "refills": h.refills,
                    "beyondS": h.beyond_s,
                })),
                "thermal": b.thermal.map(|t| serde_json::json!({
                    "froidS": t.froid_s,
                    "confortS": t.confort_s,
                    "chaudS": t.chaud_s,
                    "bandS": t.band_s,
                    "changes": t.changes,
                })),
                "crumbs": b.crumbs.len(),
            })
        });
        let comparison = self.trail.comparison.as_ref().map(|(id, name, _, c)| {
            serde_json::json!({
                "trackId": id,
                "trackName": name,
                "reversed": c.reversed,
                "coverage": c.coverage,
                "runM": c.run_m,
                "trackM": c.track_m,
                "runTimeS": c.run_time_s,
                "trackTimeS": c.track_time_s,
                "gapS": c.gap_s,
                "runAscentM": c.run_ascent_m,
                "trackAscentM": c.track_ascent_m,
                "runPaceSPerKm": c.run_pace_s_per_km,
                "trackPaceSPerKm": c.track_pace_s_per_km,
                "timed": c.timed,
                "samples": c.profile.len(),
            })
        });
        let json = serde_json::json!({
            "active": realistic,
            "paused": paused,
            "hudHidden": self.trail.hud_hidden,
            "physio": self.trail_physio_json(),
            "lastBilan": bilan,
            "candidates": self.trail.candidates.iter().map(|(id, ..)| id).collect::<Vec<_>>(),
            "card": match &self.trail.card {
                Card::Hidden => serde_json::Value::Null,
                Card::Compare(_) => "compare".into(),
            },
            "comparison": comparison,
            "driving": self.trail.drive.is_some(),
        });
        ui::publish_realiste_info(json.to_string());
    }

    /// `pyren3dRealisteSet({...})`.
    fn trail_realiste_debug(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if self.mode != CameraMode::Trail || self.trail.sub != SubMode::Realistic {
            return;
        }
        // US-28: a Sac change made just before reaches the run first.
        self.sac_follow_changes();
        if let Some(h) = v["hud"].as_bool() {
            self.trail.hud_hidden = !h;
        }
        if v["closeCard"].as_bool() == Some(true) {
            self.trail.card = Card::Hidden;
        }
        if v["boost"].as_bool() == Some(true) {
            self.trail.boost_until = now_s() + v["seconds"].as_f64().unwrap_or(1.0);
        }
        // US-29, tests only: the runner placed `offset_m` (default 5 m)
        // south of water point `goto_water` (index in the extract), facing
        // it, so « Remplir » is in reach.
        if let Some(i) = v["goto_water"].as_u64() {
            if let Some(&[x, y]) = self.water.local.get(i as usize) {
                let off = v["offset_m"].as_f64().unwrap_or(5.0);
                self.trail.free = FreeRunner::new(x, y - off, 0.0);
                self.trail_place_free();
                self.trail.camera.heading = 0.0;
                self.trail.camera.snap();
            }
        }
        let here = self.weather.at(self.trail.feet[1]);
        let apparent = here.map(|c| c.apparent_c);
        let thermal_weather = here.as_ref().map(ThermalWeather::of);
        let drive = v["drive"].as_object().cloned();
        // US-35: the hook's steps read the run's frozen series too (frozen
        // here when the run starts through it).
        let scene_s = self.scene_unix_ms() / 1_000.0;
        let hook_weather = self
            .trail
            .physio
            .as_ref()
            .filter(|p| v["advance_s"].as_f64().is_some() && !p.run.weather_frozen)
            .map(|p| {
                let start = if p.run.started() {
                    p.run.setup.start_unix_s
                } else {
                    scene_s
                };
                self.sim_weather(None, start)
            });
        let Some(physio) = self.trail.physio.as_mut() else {
            return;
        };
        if let Some(z) = v["zone"].as_u64() {
            physio.run.rt.control.set(z.min(5) as u8);
        }
        if let Some(p) = v["pause"].as_bool() {
            if p {
                physio.run.pause();
            } else {
                physio.run.resume(false);
            }
        }
        // US-28, tests only: `advance_s` steps the model at 1 s with the
        // current effort, altitude and technicity (`moving` or standing),
        // the runner kept in place, so a headless script sees 45 min pass.
        // US-32: through the run's single step (the run starts if it was
        // « Prête »).
        if let Some(n) = v["advance_s"].as_f64().filter(|n| *n > 0.0) {
            let moving = v["moving"].as_bool().unwrap_or(true);
            let tech = self.weather.realiste.map_or(1.0, |w| w.m_tech);
            let altitude = self.trail.feet[1];
            let pos = [self.trail.free.x, self.trail.free.y, altitude];
            let slope = self.trail.slope.to_radians().tan();
            let _ = (apparent, thermal_weather);
            if physio.run.phase == pyren3d_terrain::sortie::sim::Phase::Ready {
                physio.run.setup.start_unix_s = scene_s;
                physio.run.start(false, pos);
            }
            if let Some(w) = hook_weather {
                physio.run.freeze_weather(w);
            }
            for _ in 0..(n.round() as u32).min(86_400) {
                let at = Conditions {
                    slope,
                    altitude_m: altitude,
                    m_tech: tech,
                    moving,
                };
                let rt = &physio.run.rt;
                let moved = if moving && !rt.paused {
                    rt.speed(rt.effort(false).0, at)
                } else {
                    0.0
                };
                let out = physio.run.step(Motion::Manual(ManualInput {
                    pos,
                    moved_m: moved,
                    slope,
                    difficulty: physio.difficulty,
                    surface: physio.surface,
                    boost: false,
                }));
                if let Some(frame) = out.frame {
                    physio.frame = Some(frame);
                }
            }
        }
        let Some(drive) = drive else {
            return;
        };
        let id = drive
            .get("track")
            .and_then(|t| t.as_str())
            .unwrap_or_default();
        let from = drive.get("fromM").and_then(|t| t.as_f64()).unwrap_or(0.0);
        let metres = drive
            .get("metres")
            .and_then(|t| t.as_f64())
            .unwrap_or(400.0);
        let scale = drive
            .get("timeScale")
            .and_then(|t| t.as_u64())
            .unwrap_or(1)
            .clamp(1, 60) as u32;
        let Some(track) = self.trail_tracks().into_iter().find(|t| t.stored.id == id) else {
            return;
        };
        let mut pts = Vec::new();
        let mut last_d = f64::NEG_INFINITY;
        for p in track.draped.parts.iter().flatten() {
            if p.d >= from && p.d <= from + metres && p.d - last_d >= 0.5 {
                pts.push([p.x, p.y]);
                last_d = p.d;
            }
        }
        if pts.len() < 2 {
            return;
        }
        let start = pts[0];
        let heading = wrap_deg(
            (pts[1][0] - start[0])
                .atan2(pts[1][1] - start[1])
                .to_degrees(),
        );
        // The driven run is a session of its own, from the track's point.
        if let Some(physio) = self.trail.physio.as_mut() {
            let target = physio.run.rt.control.target;
            // A fresh run (its water and layers reloaded), same zone.
            let mut rt = physio.run.rt.clone();
            let _ = rt.finish();
            let setup = physio.run.setup.clone();
            physio.run = Sortie::new(rt, None, setup);
            physio.run.rt.control.set(target);
            physio.frame = None;
        }
        self.trail.free = FreeRunner::new(start[0], start[1], heading);
        self.trail_place_free();
        self.trail.camera.heading = heading;
        self.trail.camera.yaw_offset = 0.0;
        self.trail.camera.snap();
        self.trail.stats = FreeStats::default();
        self.trail.drive = Some(Drive {
            pts,
            time_scale: scale,
            seg: 0,
        });
    }

    /// Once per frame, in every mode: the profile module follows the
    /// account; a profile saved from the Réaliste starts it; a changed or
    /// removed profile rebuilds or leaves it.
    pub(super) fn profil_frame(&mut self) {
        let in_trail = self.mode == CameraMode::Trail;
        let altitude = if in_trail {
            Some(self.trail.feet[1])
        } else {
            let (x, z) = (
                f64::from(self.camera.position.x),
                f64::from(self.camera.position.z),
            );
            ground_height(&self.layout, &self.heights, x, z).map(f64::from)
        };
        let sub = if in_trail { self.trail.sub.key() } else { "" };
        crate::profil::frame(altitude, self.trail_physio_json(), sub);
        if crate::profil::take_saved_for_realistic() && in_trail {
            self.trail_set_sub(SubMode::Realistic);
        }
        if in_trail && self.trail.sub == SubMode::Realistic {
            let version = crate::profil::version();
            let changed = self.trail.physio.as_ref().map(|p| p.version) != Some(version);
            if changed {
                self.trail_realiste_end();
            }
            if changed && !self.trail_physio_reset() {
                self.trail_set_sub(SubMode::FreeRun);
            }
        }
    }

    // --- actions and keys ------------------------------------------------

    pub(super) fn trail_actions(&mut self) {
        for action in ui::take_actions() {
            let in_trail = self.mode == CameraMode::Trail;
            // US-32: leaving the run asks first (the action runs once the
            // bilan is closed).
            let guarded = match &action {
                TrailAction::Toggle | TrailAction::Exit => in_trail,
                TrailAction::SetSub(sub) => in_trail && *sub != SubMode::Realistic,
                TrailAction::ChooseTrack(_) | TrailAction::Replay(_) => in_trail,
                _ => false,
            };
            if guarded && self.sortie_guard(super::app_sortie::Deferred::Trail(action.clone())) {
                continue;
            }
            match action {
                TrailAction::Toggle => {
                    if in_trail {
                        let back = self.trail.previous;
                        self.switch_mode(back);
                    } else {
                        self.switch_mode(CameraMode::Trail);
                    }
                }
                TrailAction::Exit if in_trail => {
                    let back = self.trail.previous;
                    self.switch_mode(back);
                }
                TrailAction::SetSub(sub) if in_trail => self.trail_set_sub(sub),
                TrailAction::Key(key) if in_trail => self.trail_key(key),
                TrailAction::Seek(f) if in_trail => {
                    if let Some((_, _, tl)) = &self.trail.timeline {
                        let t = f * tl.duration();
                        self.trail.playback.seek(tl, t);
                        self.trail.camera.snap();
                    }
                }
                TrailAction::SeekDistance(d) if in_trail => self.trail_seek_distance(d),
                TrailAction::ChooseTrack(id) if in_trail => self.trail_choose_track(id),
                TrailAction::Replay(id) => self.trail_replay_track(id),
                TrailAction::ResetStats => {
                    self.trail.stats = FreeStats::default();
                    if self.trail.sub == SubMode::Realistic {
                        self.trail_physio_reset();
                    }
                }
                TrailAction::Debug(json) => self.trail_debug(&json),
                TrailAction::EndSession if in_trail && self.trail.sub == SubMode::Realistic => {
                    self.trail_realiste_end();
                }
                TrailAction::ShowBilan => {
                    crate::sortie::push(crate::sortie::SortieAction::ShowBilan);
                }
                TrailAction::CloseBilan => {
                    crate::sortie::push(crate::sortie::SortieAction::CloseBilan);
                }
                TrailAction::Compare(id) => self.trail_realiste_compare(&id),
                TrailAction::CloseCompare(back) => {
                    self.trail.card = Card::Hidden;
                    if back {
                        crate::sortie::push(crate::sortie::SortieAction::ShowBilan);
                    }
                }
                TrailAction::RealisteDebug(json) => self.trail_realiste_debug(&json),
                _ => {}
            }
        }
    }

    fn trail_seek_distance(&mut self, d: f64) {
        if self.trail.sub != SubMode::Replay {
            return;
        }
        if let Some((_, _, tl)) = &self.trail.timeline {
            let t = tl.time_at_distance(d);
            self.trail.playback.seek(tl, t);
            self.trail.camera.snap();
        }
    }

    fn trail_key(&mut self, key: TrailKey) {
        let now = now_s();
        // US-32: Space, Y, X, and J / K in the autoplay.
        if self.trail.sub == SubMode::Realistic && self.sortie_key(key) {
            return;
        }
        match key {
            TrailKey::ToggleSubMode => {
                if self.sortie_guard(super::app_sortie::Deferred::Trail(TrailAction::Key(
                    TrailKey::ToggleSubMode,
                ))) {
                    return;
                }
                let has_track = !self.trail_tracks().is_empty();
                let next = self.trail.sub.next(has_track);
                if self.trail.sub == SubMode::Realistic && !has_track {
                    ui::show_pill(NO_TRACK_MESSAGE, TOAST_NO_TRACK_S, false, now);
                }
                self.trail_set_sub(next);
            }
            TrailKey::PlayPause => {
                self.trail.playback.toggle();
                self.trail.auto_paused = false;
                self.trail.resume_at = None;
            }
            TrailKey::Slower | TrailKey::Faster => {
                let i = step_multiplier(
                    self.trail.playback.multiplier_index,
                    key == TrailKey::Faster,
                );
                self.trail.playback.multiplier_index = i;
                self.trail.save();
            }
            TrailKey::Back | TrailKey::Forward => {
                if let Some((_, _, tl)) = &self.trail.timeline {
                    self.trail.playback.step(tl, key == TrailKey::Forward);
                    self.trail.camera.snap();
                }
            }
            TrailKey::Start => {
                if let Some((_, _, tl)) = &self.trail.timeline {
                    self.trail.playback.seek(tl, 0.0);
                    self.trail.camera.snap();
                }
            }
            TrailKey::ToggleSnap => {
                if self.trail_state.toggle.visible {
                    self.trail.snapper.toggle();
                    self.trail.save();
                } else {
                    ui::show_pill("Sentiers masqués (L)", TOAST_UNAVAILABLE_S, false, now);
                }
            }
            TrailKey::ZoomIn | TrailKey::ZoomOut => {
                self.trail
                    .camera
                    .zoom(if key == TrailKey::ZoomIn { 1.0 } else { -1.0 });
                self.trail.save();
            }
            TrailKey::Unavailable => {
                ui::show_pill(UNAVAILABLE_MESSAGE, TOAST_UNAVAILABLE_S, false, now);
            }
            TrailKey::ZoneDown | TrailKey::ZoneUp => {
                if let Some(p) = self.trail.physio.as_mut() {
                    if key == TrailKey::ZoneUp {
                        p.run.rt.control.up();
                    } else {
                        p.run.rt.control.down();
                    }
                }
            }
            TrailKey::Pause => {
                if let Some(p) = self.trail.physio.as_mut() {
                    p.run.rt.toggle_pause();
                }
            }
            TrailKey::ToggleHud => self.trail.hud_hidden = !self.trail.hud_hidden,
            TrailKey::Move | TrailKey::Autoplay | TrailKey::EndRun => {}
        }
    }

    /// Mouse drag in the Trail: orbit around the runner.
    pub(super) fn trail_orbit(&mut self, yaw_deg: f32, pitch_deg: f32) {
        self.trail
            .camera
            .orbit(f64::from(yaw_deg), f64::from(pitch_deg));
    }

    /// Wheel in the Trail: camera distance (3 to 15 m).
    pub(super) fn trail_wheel(&mut self, delta_y: f64) {
        if delta_y != 0.0 {
            self.trail.camera.zoom(-delta_y.signum());
            self.trail.save();
        }
    }

    /// N or the compass: north-up, then the recentring resumes.
    pub(super) fn trail_north(&mut self) {
        self.trail.camera.north(self.trail.heading);
    }

    /// A click on the terrain: in Rejeu, on the active track jumps the
    /// playhead to the nearest point; elsewhere it recentres the camera.
    pub(super) fn trail_click(&mut self, x: f32, y: f32) {
        if self.trail.sub == SubMode::Replay {
            if let Some(d) = self.trail_pick_active(x, y) {
                self.trail_seek_distance(d);
                return;
            }
        }
        self.trail.camera.recentre();
    }

    fn trail_pick_active(&self, x: f32, y: f32) -> Option<f64> {
        let track = self.trail_track()?;
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let view_proj = self.track_state.view_proj;
        let mut best: Option<(f32, f64)> = None;
        for (part, draped) in track.world.iter().zip(&track.draped.parts) {
            let projected: Vec<Option<[f32; 2]>> = part
                .iter()
                .map(|p| {
                    crate::project::project_css(view_proj, Vec3::from(*p), css_w, css_h)
                        .map(|(a, b)| [a, b])
                })
                .collect();
            if let Some((dist, i)) = pyren3d_terrain::distance_to_projected(&projected, [x, y]) {
                if dist <= pyren3d_terrain::PICK_RADIUS_PX && best.is_none_or(|(b, _)| dist < b) {
                    best = draped.get(i).map(|p| (dist, p.d));
                }
            }
        }
        best.map(|(_, d)| d)
    }

    /// `pyren3dTrailSet({...})`: enter / exit, sub-mode, track, multiplier,
    /// play, seek, snapping, camera distance, and held keys for N seconds.
    fn trail_debug(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if v["enter"].as_bool() == Some(true) && self.mode != CameraMode::Trail {
            self.switch_mode(CameraMode::Trail);
        }
        if v["exit"].as_bool() == Some(true) && self.mode == CameraMode::Trail {
            let back = self.trail.previous;
            self.switch_mode(back);
            return;
        }
        if let Some(id) = v["track"].as_str() {
            self.trail_choose_track(id.to_string());
        }
        if let Some(sub) = v["submode"].as_str().and_then(SubMode::parse) {
            self.trail_set_sub(sub);
        }
        if let Some(m) = v["multiplier"].as_f64() {
            if let Some(i) = MULTIPLIERS.iter().position(|&x| (x - m).abs() < 1e-9) {
                self.trail.playback.multiplier_index = i;
            }
        }
        if let Some(f) = v["seek"].as_f64() {
            if let Some((_, _, tl)) = &self.trail.timeline {
                self.trail.playback.seek(tl, f * tl.duration());
            }
        }
        if let Some(play) = v["play"].as_bool() {
            self.trail.playback.playing = play;
            self.trail.playback.ended = false;
        }
        if let Some(snap) = v["snap"].as_bool() {
            if snap != self.trail.snapper.enabled {
                self.trail.snapper.toggle();
            }
        }
        if let Some(d) = v["distance"].as_f64() {
            self.trail.camera.distance = pyren3d_terrain::trail_mode::camera::clamp_distance(d);
        }
        if let Some(keys) = v["keys"].as_array() {
            self.trail.held = keys
                .iter()
                .filter_map(|k| k.as_str().map(str::to_string))
                .collect();
            self.trail.held_until = now_s() + v["seconds"].as_f64().unwrap_or(1.0);
        }
        if let (Some(x), Some(y)) = (v["lon"].as_f64(), v["lat"].as_f64()) {
            if self.trail.sub.keyboard() {
                let (px, pz) = self.layout.projection.to_local(x, y);
                let (px, pz) = self.trail_valid_start((px, pz));
                self.trail.free = FreeRunner::new(px, pz, v["heading"].as_f64().unwrap_or(0.0));
                self.trail_place_free();
                self.trail.camera.snap();
            }
        }
        if let Some(h) = v["heading"].as_f64() {
            self.trail.free.heading = wrap_deg(h);
            self.trail.camera.heading = wrap_deg(h);
            self.trail.camera.yaw_offset = 0.0;
            self.trail.camera.snap();
            self.trail.heading = wrap_deg(h);
        }
    }

    // --- the frame -----------------------------------------------------

    /// Once per frame, before drawing. `changing_mode`: the entry or exit
    /// transition is flying the camera.
    pub(super) fn trail_frame(&mut self, dt: f32, changing_mode: bool) {
        self.trail_realiste_overlays();
        if self.mode != CameraMode::Trail {
            return;
        }
        let dt = f64::from(dt);
        let now = now_s();
        self.trail_asset();
        if self.trail.autoplay && !changing_mode {
            self.trail.autoplay = false;
            if self.trail.sub == SubMode::Replay {
                self.trail.playback.playing = true;
                self.trail.playback.ended = false;
            }
        }
        // Simulated keys of `pyren3dTrailSet`.
        if !self.trail.held.is_empty() && now >= self.trail.held_until {
            self.trail.held.clear();
        }
        self.trail_snap_index();
        match self.trail.sub {
            SubMode::Replay => {
                if self.trail_track().is_none() {
                    // The active track was hidden: Course libre, in place.
                    self.trail_set_sub(SubMode::FreeRun);
                    self.trail_free_frame(dt);
                } else {
                    self.trail_auto_pause(now);
                    self.trail_replay_frame(dt, now);
                }
            }
            SubMode::FreeRun | SubMode::Realistic => self.trail_free_frame(dt),
        }
        self.trail.fade = (self.trail.fade + dt / RUNNER_FADE_S).min(1.0);
        self.trail_animate(dt);
        // US-37: the choice view drives the camera itself (US-16 gestures).
        if !changing_mode && !self.dest_choosing() {
            let layout = &self.layout;
            let heights = &self.heights;
            let sample = |x: f64, z: f64| ground_height(layout, heights, x, z);
            // US-32: the autoplay recentres like the Rejeu (drag still
            // orbits without leaving it).
            let autoplay = self
                .trail_run()
                .is_some_and(|r| r.auto && r.phase == pyren3d_terrain::sortie::sim::Phase::Running);
            let recentre = match self.trail.sub {
                SubMode::Replay if self.trail.playback.playing => Recentre::Replay,
                SubMode::Realistic if autoplay => Recentre::Replay,
                SubMode::FreeRun | SubMode::Realistic
                    if self.trail.speed > 0.0
                        && RunKeys::from_codes(self.trail_keys().iter().map(String::as_str))
                            .axes()
                            .1
                            > 0.0 =>
                {
                    Recentre::FreeRun
                }
                _ => Recentre::None,
            };
            let reduced = super::app_map::reduced_motion();
            let (eye, heading, pitch) = self.trail.camera.update(
                self.trail.feet,
                self.trail.heading,
                recentre,
                reduced,
                dt,
                &sample,
            );
            self.camera = Camera {
                position: Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32),
                heading_deg: heading as f32,
                pitch_deg: pitch as f32,
                fov_y_deg: TRAIL_FOV_DEG as f32,
            };
        }
        let [x, y, z] = self.trail.feet;
        self.gpu.vegetation.runner_fade = [
            x as f32,
            (y + AIM_HEIGHT_M) as f32,
            z as f32,
            if self.trail.fade > 0.0 { 1.0 } else { 0.0 },
        ];
        ui::tick_pill(now);
        self.trail_paint_dock();
        self.trail_ribbon_split();
        self.publish_trail_info();
    }

    /// What US-24 broadcasts in the Trail: the runner's feet (east, north),
    /// its heading and, in the Rejeu, the multiplier index.
    pub(super) fn trail_broadcast(&self) -> (f64, f64, f64, Option<u8>) {
        let st = &self.trail;
        let replay =
            (st.sub == SubMode::Replay).then_some(st.playback.multiplier_index.min(7) as u8);
        (st.feet[0], st.feet[2], st.heading, replay)
    }

    /// The runner's rig, lent to draw other players (US-24): the asset is
    /// requested on first use, outside the Trail as well. Give it back with
    /// [`App::return_runner_rig`].
    pub(super) fn borrow_runner_rig(&mut self) -> Option<Rig> {
        if !self.trail.asset_requested {
            self.trail.asset_requested = true;
            request_asset();
        }
        self.trail_asset();
        self.trail.rig.take()
    }

    pub(super) fn return_runner_rig(&mut self, rig: Rig) {
        self.trail.rig = Some(rig);
    }

    fn trail_keys(&self) -> Vec<String> {
        // US-37: in the choice view the keys pan the map, not the runner.
        if self.dest_choosing() {
            return Vec::new();
        }
        self.keys
            .iter()
            .cloned()
            .chain(self.trail.held.iter().cloned())
            .collect()
    }

    fn trail_asset(&mut self) {
        if self.trail.rig.is_some() || self.trail.asset_error.is_some() {
            return;
        }
        let Some(result) = ASSET.with(|slot| slot.borrow_mut().take()) else {
            return;
        };
        let parsed = result.and_then(|bytes| {
            let glb = parse_glb(&bytes)?;
            let rig = Rig::from_glb(&glb)?;
            if rig.joint_count() > MAX_JOINTS {
                return Err(format!("runner.glb: {} joints", rig.joint_count()));
            }
            Ok((glb, rig))
        });
        match parsed {
            Ok((glb, rig)) => {
                let mesh = |name: &str| glb.meshes.iter().find(|m| m.name == name);
                let lod0 = mesh("Mannequin").or(glb.meshes.first());
                let lod1 = mesh("Mannequin_LOD1").or(lod0);
                if let (Some(lod0), Some(lod1)) = (lod0, lod1) {
                    let v0 = runner_gpu::vertices(lod0);
                    let v1 = runner_gpu::vertices(lod1);
                    self.gpu
                        .upload_runner((&v0, &lod0.indices), (&v1, &lod1.indices));
                }
                self.trail.rig = Some(rig);
            }
            Err(err) => {
                web_sys::console::error_1(&format!("Coureur : {err}").into());
                self.trail.asset_error = Some(err);
            }
        }
    }

    fn trail_snap_index(&mut self) {
        let count = self.trail_state.world.len();
        if self
            .trail
            .snap_index
            .as_ref()
            .is_some_and(|(n, _)| *n == count)
        {
            return;
        }
        let ways: Vec<Vec<[f64; 2]>> = self
            .trail_state
            .world
            .iter()
            .map(|w| {
                w.iter()
                    .map(|p| [f64::from(p[0]), f64::from(p[2])])
                    .collect()
            })
            .collect();
        self.trail.snap_index = Some((count, SnapIndex::new(&ways)));
    }

    /// Auto-pauses: photo card, help or search (resume 0.5 s after they
    /// close if it was playing); hidden tab (no resume).
    fn trail_auto_pause(&mut self, now: f64) {
        let st = &mut self.trail;
        if ui::page_hidden() {
            if st.playback.playing {
                st.playback.playing = false;
            }
            st.auto_paused = false;
            st.resume_at = None;
            return;
        }
        let cause = crate::photos::card_open() || super::app_map::help_open() || ui::search_open();
        if cause {
            if st.playback.playing {
                st.playback.playing = false;
                st.auto_paused = true;
            }
            st.resume_at = None;
        } else if st.auto_paused {
            match st.resume_at {
                None => st.resume_at = Some(now + RESUME_DELAY_S),
                Some(at) if now >= at => {
                    st.playback.playing = true;
                    st.auto_paused = false;
                    st.resume_at = None;
                }
                _ => {}
            }
        }
    }

    fn trail_place_replay(&mut self, dt: f64) {
        let Some((_, _, tl)) = &self.trail.timeline else {
            return;
        };
        let t = self.trail.playback.t;
        let p = tl.point(t);
        let h = drawn_ground(
            &self.layout,
            &self.heights,
            &self.trail.drawn,
            self.relief.stride(),
            p.x,
            p.y,
        )
        .map_or(p.h, f64::from);
        self.trail.feet = [p.x, h, p.y];
        self.trail.heading = tl.heading_at(t, self.trail.heading);
        self.trail.speed = if self.trail.playback.playing && dt > 0.0 {
            animated_track_speed(tl.speed_at(t))
        } else {
            0.0
        };
        self.trail.slope = tl.slope_deg(t);
    }

    fn trail_replay_frame(&mut self, dt: f64, now: f64) {
        if !self.trail_timeline() {
            return;
        }
        let events = {
            let st = &mut self.trail;
            let (_, _, tl) = st.timeline.as_ref().expect("timeline");
            st.playback.advance(tl, dt)
        };
        let estimated = self
            .trail
            .timeline
            .as_ref()
            .is_some_and(|(_, _, tl)| !tl.timed);
        for event in events {
            match event {
                ReplayEvent::StopCompressed(s) => {
                    ui::show_pill(&stop_message(s), TOAST_STOP_S, false, now)
                }
                ReplayEvent::Gap(m) => ui::show_pill(&gap_message(m), TOAST_DEFAULT_S, false, now),
                ReplayEvent::OutsideSkipped => {
                    ui::show_pill(OUTSIDE_MESSAGE, TOAST_DEFAULT_S, false, now)
                }
                ReplayEvent::Arrived => {
                    let total = self
                        .trail
                        .timeline
                        .as_ref()
                        .map_or(0.0, |(_, _, tl)| tl.duration());
                    ui::show_pill(
                        &arrival_message(total, estimated),
                        TOAST_NO_TRACK_S,
                        false,
                        now,
                    );
                }
            }
        }
        self.trail_place_replay(dt);
        if let Some(id) = &self.trail.track_id {
            self.trail
                .session_t
                .insert(id.clone(), self.trail.playback.t);
        }
        // Decision 25: the sun of the recording, within daylight.
        let start = self
            .trail
            .timeline
            .as_ref()
            .and_then(|(_, _, tl)| tl.start_unix_s);
        self.trail.sun = start.map(|s| {
            let t = (self.trail.playback.t / SUN_STEP_S).floor() * SUN_STEP_S;
            daylight_clamp(
                (s + t) * 1_000.0,
                self.layout.projection.center_lat_deg,
                self.layout.projection.center_lon_deg,
            )
        });
        if self.trail.sun.is_some() && !self.trail.sun_announced {
            self.trail.sun_announced = true;
            if ui::pill_text().is_none() {
                ui::show_pill(SUN_MESSAGE, TOAST_STOP_S, false, now);
            }
        }
        // Photos passed within 30 m: a pill, once per photo.
        if self.trail.playback.playing {
            let [x, _, z] = self.trail.feet;
            let projection = &self.layout.projection;
            let mut shown = None;
            for photo in &self.photo_state.photos {
                let (Some(lon), Some(lat)) = (photo.stored.lon, photo.stored.lat) else {
                    continue;
                };
                let (px, pz) = projection.to_local(lon, lat);
                if (px - x).hypot(pz - z) <= PHOTO_NEAR_M
                    && !self.trail.photos_seen.contains(&photo.stored.id)
                {
                    shown = Some((photo.stored.id.clone(), photo.stored.taken_at.clone()));
                    break;
                }
            }
            if let Some((id, taken)) = shown {
                self.trail.photos_seen.insert(id);
                let hm = taken.as_deref().and_then(|t| {
                    let h = t.get(11..13)?.parse().ok()?;
                    let m = t.get(14..16)?.parse().ok()?;
                    Some((h, m))
                });
                let text = hm.map_or("Photo".to_string(), |(h, m)| photo_message(h, m));
                ui::show_pill(&text, TOAST_PHOTO_S, false, now);
            }
        }
        // The panel's profile cursor follows the runner.
        let d = self
            .trail
            .timeline
            .as_ref()
            .map(|(_, _, tl)| tl.locate(self.trail.playback.t).1);
        if let Some(d) = d {
            if self.track_state.selected == self.trail.track_id
                && crate::tracks::profile_hover().is_none()
                && nan_or_ge((d - self.trail.profile_d).abs(), 1.0)
            {
                self.trail.profile_d = d;
                self.paint_profile_cursor(Some(d));
            }
        }
    }

    pub(super) fn trail_place_free(&mut self) {
        let f = self.trail.free;
        let h = self.trail_ground(f.x, f.y);
        self.trail.feet = [f.x, h, f.y];
        self.trail.heading = f.heading;
        self.trail.speed = f.speed;
        self.trail.slope = f.slope_deg();
    }

    fn trail_free_frame(&mut self, dt: f64) {
        let mut keys = RunKeys::from_codes(self.trail_keys().iter().map(String::as_str));
        let realistic = self.trail.sub == SubMode::Realistic && self.trail.physio.is_some();
        // US-32: the autoplay moves the runner itself (a direction key takes
        // the hand back at ×1).
        if realistic && self.sortie_autoplay_frame(dt, keys) {
            return;
        }
        if realistic {
            if now_s() < self.trail.boost_until {
                keys.run = true;
            }
            if self.trail.drive.is_some() {
                keys = RunKeys {
                    forward: true,
                    run: keys.run,
                    ..RunKeys::default()
                };
            }
        }
        // Simulated steps of the dev-only drive hook; 1 otherwise.
        let substeps = match &self.trail.drive {
            Some(d) if realistic => d.time_scale,
            _ => 1,
        };
        let driving = self.trail.drive.is_some();
        let mut step = 0.0;
        for _ in 0..substeps {
            step += self.trail_free_substep(keys, realistic, dt);
            if driving && self.trail.drive.is_none() {
                break;
            }
        }
        if realistic {
            self.sortie_manual_steps(dt * f64::from(substeps), driving, keys);
        }
        let free = self.trail.free;
        let h = self.trail.feet[1];
        let paused = self
            .trail
            .physio
            .as_ref()
            .is_some_and(|p| realistic && p.run.rt.paused);
        if !paused {
            self.trail.stats.push(step, h, dt * f64::from(substeps));
        }
        let now = now_s();
        let blocked = free.blocked.map(Blocked::key);
        if blocked != self.trail.blocked_shown {
            self.trail.blocked_shown = blocked;
            if let Some(b) = free.blocked {
                ui::show_pill(&b.message(), TOAST_STOP_S, true, now);
            }
        }
        if free.on_glacier && !self.trail.glacier_shown && free.speed > 0.0 && !realistic {
            ui::show_pill(GLACIER_MESSAGE, TOAST_STOP_S, false, now);
        }
        self.trail.glacier_shown = free.on_glacier;
    }

    /// One movement step of the free run; in the Réaliste, the speed of the
    /// model at the effort of the chosen zone (US-26), and the session.
    pub(super) fn trail_free_substep(&mut self, keys: RunKeys, realistic: bool, dt: f64) -> f64 {
        // Keys are relative to the chase camera (its heading and orbit), not
        // to the view, which is still flying during the 1.2 s entry.
        let camera_heading = wrap_deg(self.trail.camera.heading + self.trail.camera.yaw_offset);
        let asked = keys.direction(camera_heading);
        let visible = self.trail_state.toggle.visible;
        let p = [self.trail.free.x, self.trail.free.y];
        let mut guide = match &self.trail.snap_index {
            Some((_, index)) => self.trail.snapper.update(index, visible, p, asked, dt),
            None => None,
        }
        .map(|g| (g.tangent_deg, g.pull));
        self.trail.snap_status = self.trail.snapper.status(visible);
        if realistic {
            if let Some(drive) = self.trail.drive.as_mut() {
                match drive.guide(p) {
                    Some(g) => guide = Some(g),
                    None => {
                        self.trail.drive = None;
                        return 0.0;
                    }
                }
            }
        }
        let world = World {
            layout: &self.layout,
            heights: &self.heights,
            bounds: &self.bounds,
            areas: self.trail_state.areas.as_deref(),
        };
        let mut free = self.trail.free;
        let step = match self.trail.physio.as_mut().filter(|_| realistic) {
            None => free_step(&mut free, keys, camera_heading, guide, dt, &world),
            Some(physio) => {
                // Réaliste: the speed of the model at the effort of the
                // chosen HR zone (J / K, Maj relance), with the slope of the
                // DEM, the altitude, and the technicity of the snapped trail
                // and of the ground. Paused: nothing moves, nothing advances.
                let flags = world.areas.map(|a| a.flags_at(free.x, free.y));
                physio.surface = match flags {
                    Some(f) if f.glacier => Surface::Glacier,
                    Some(f) if f.scree => Surface::Scree,
                    Some(f) if f.bare_rock => Surface::Rock,
                    _ => Surface::Normal,
                };
                let difficulty = match self.trail.snap_status {
                    SnapStatus::On(way) => self.trail_state.trails.get(way).map(|t| t.difficulty),
                    _ => None,
                };
                physio.grade = difficulty.map(|d| d.grade().unwrap_or("non coté"));
                let altitude = self.trail.feet[1];
                // US-30: the weather at the runner's altitude — grip on the
                // technicity (wet rock and scree, fresh snow), heat on the
                // drift (displayed HR only; Ḗ unchanged).
                let weather = self.weather.at(altitude);
                let grip = weather.map(|c| c.grip()).unwrap_or_default();
                let tech_dry = m_tech(Params::v1(), difficulty, physio.surface);
                let tech = pyren3d_terrain::weather::m_tech_with_grip(
                    Params::v1(),
                    pyren3d_terrain::weather::MeteoParams::v1(),
                    difficulty,
                    physio.surface,
                    grip,
                );
                physio.run.rt.mods = pyren3d_terrain::weather::physio_modifiers(
                    pyren3d_terrain::physio::model::Modifiers::default(),
                    weather.as_ref(),
                );
                // US-29: the apparent temperature at the runner drives g_T.
                if let Some(h) = physio.run.rt.hydration.as_mut() {
                    h.apparent_c = weather.map(|c| c.apparent_c);
                }
                // US-31: the thermal balance reads t, RH, wind and rain at
                // the runner.
                if let Some(t) = physio.run.rt.thermal.as_mut() {
                    t.weather = weather.as_ref().map(ThermalWeather::of);
                }
                // US-34: the matrix at the runner (class and θ of its 2 m
                // cell, frozen state of the weather now): the « sans
                // matériel » malus, the caps, the walking gait.
                let t_gear = super::now_ms();
                let layout = world.layout;
                let heights = world.heights;
                let height = |x: f64, y: f64| ground_height(layout, heights, x, y).map(f64::from);
                let areas = world.areas;
                let flags = |x: f64, y: f64| areas.map(|a| a.flags_at(x, y)).unwrap_or_default();
                let sampler =
                    |x: f64, y: f64| super::app_materiel::sample(&height, &flags, x, y, false);
                let ground_here = self.gear.cache.get(free.x, free.y, &sampler);
                let here_imp = physio
                    .run
                    .rt
                    .gear
                    .is_some()
                    .then(|| physio.run.gear_eval(ground_here, altitude));
                let tech = tech + here_imp.map_or(0.0, |i| i.extra_m_tech);
                if let Some(i) = here_imp {
                    physio.run.rt.mods.v_max_mps = i.v_max;
                    physio.run.rt.mods.walk_only = i.walk_only;
                }
                physio.run.manual_ground = Some(ground_here);
                physio.gear_here = here_imp;
                self.weather.realiste = Some(super::app_weather::RealisteWeather {
                    m_tech: tech,
                    m_tech_dry: tech_dry,
                    grip,
                    drift_scale: physio.run.rt.mods.drift_scale,
                });
                let boost = keys.run;
                let before = free;
                let mut step = if physio.run.rt.paused {
                    free.speed = 0.0;
                    free.blocked = None;
                    0.0
                } else {
                    let rt = &physio.run.rt;
                    let (effort, _, _) = rt.effort(boost);
                    free_step_with(
                        &mut free,
                        keys,
                        camera_heading,
                        guide,
                        dt,
                        &world,
                        |s, _shift, _glacier, back| {
                            let at = Conditions {
                                slope: s,
                                altitude_m: altitude,
                                m_tech: tech,
                                moving: true,
                            };
                            let v = rt.speed(effort, at);
                            if back {
                                v * BACK_FACTOR
                            } else {
                                v
                            }
                        },
                    )
                };
                // US-34: the step into a point whose gear is missing is
                // refused (after the US-22 50° rule, which stays first);
                // the runner stands, may turn and go back.
                if let Some(hi) = here_imp.filter(|_| step > 0.0) {
                    let tg = self.gear.cache.get(free.x, free.y, &sampler);
                    let th = height(free.x, free.y).unwrap_or(altitude);
                    let ti = physio.run.gear_eval(tg, th);
                    match ti.missing.filter(|_| !step_allowed(&hi, &ti)) {
                        Some(missing) => {
                            free.x = before.x;
                            free.y = before.y;
                            free.speed = 0.0;
                            step = 0.0;
                            let in_sac = physio
                                .run
                                .rt
                                .gear
                                .as_ref()
                                .is_some_and(|g| g.absent(missing).is_empty());
                            let block = GearBlock {
                                t_s: physio.run.clock_s,
                                d_m: physio.run.samples.last().map_or(0.0, |q| q.d),
                                x: before.x,
                                y: before.y,
                                h: altitude,
                                missing,
                                class: ti.class,
                                label: ti.label,
                                theta_deg: ti.theta_deg,
                                in_sac,
                            };
                            physio.run.note_block(Some(block));
                        }
                        None => physio.run.note_block(None),
                    }
                }
                self.gear.frame_us = (super::now_ms() - t_gear) * 1_000.0;
                // US-32: the position integrates every frame (ZQSD stays
                // reactive); the model advances at 1 Hz in the run's step
                // (`sortie_manual_steps`), fed with what moved meanwhile.
                let _ = tech;
                physio.pending_m += step;
                physio.boost |= boost && step > 0.0;
                physio.slope = free.slope.value();
                physio.difficulty = difficulty;
                if let Some(frame) = physio.frame.as_mut() {
                    frame.readout.speed_mps = free.speed;
                }
                step
            }
        };
        self.trail.free = free;
        self.trail_place_free();
        step
    }

    // --- animation and GPU ---------------------------------------------

    fn trail_animate(&mut self, dt: f64) {
        let Some(rig) = self.trail.rig.take() else {
            self.gpu.runner.visible = false;
            return;
        };
        self.trail_pose(&rig, dt);
        self.trail.rig = Some(rig);
    }

    fn trail_pose(&mut self, rig: &Rig, dt: f64) {
        // US-32: the autoplay takes the Rejeu's rules (IK off from ×4,
        // cadence ×2 at most).
        let auto = self.sortie_anim_multiplier();
        let st = &mut self.trail;
        let replay = st.sub == SubMode::Replay;
        let multiplier = if replay {
            st.playback.multiplier()
        } else {
            auto
        };
        let v = st.speed;
        let weights = st.blender.update(target_weights(v, st.slope), dt);
        let cadence = if replay || auto > 1.0 {
            cadence_factor(multiplier)
        } else {
            1.0
        };
        for (c, clip) in rig.clips.iter().enumerate() {
            let rate = if c == 0 {
                1.0
            } else {
                clip_rate(v.max(0.01), f64::from(clip.speed_mps)) * cadence
            };
            st.phases[c] = (st.phases[c] + (dt * rate) as f32 / clip.duration).fract();
        }
        // The climb is the walk re-posed: same steps, same phase.
        st.phases[2] = st.phases[1];
        let (pelvis, torso) = descent_posture(st.slope, v >= IDLE_BELOW_MPS);
        let k = (dt / ANIM_BLEND_S).min(1.0);
        st.posture.0 += (pelvis - st.posture.0) * k;
        st.posture.1 += (torso - st.posture.1) * k;
        let idle = weights.idle > 0.5;
        let ik_target = if ik_enabled(multiplier, idle, st.camera.distance) {
            1.0
        } else {
            0.0
        };
        st.ik += (ik_target - st.ik).clamp(-k, k);
        let mut pose = rig.blend(weights, st.phases);
        rig.apply_posture(&mut pose, st.posture.0 as f32, st.posture.1 as f32);
        let feet = Vec3::new(st.feet[0] as f32, st.feet[1] as f32, st.feet[2] as f32);
        let model = Mat4::from_translation(feet)
            * Mat4::from_rotation_y(st.heading.to_radians() as f32)
            * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let inverse = model.inverse();
        let layout = &self.layout;
        let heights = &self.heights;
        let drawn = &st.drawn;
        let stride = self.relief.stride();
        let height = |x: f32, z: f32| {
            drawn_ground(layout, heights, drawn, stride, f64::from(x), f64::from(z))
                .unwrap_or(feet.y)
        };
        let normal_at = |x: f32, z: f32| {
            let e = 1.0;
            let gx = (height(x + e, z) - height(x - e, z)) / (2.0 * e);
            let gz = (height(x, z + e) - height(x, z - e)) / (2.0 * e);
            Vec3::new(-gx, 1.0, -gz).normalize()
        };
        if st.ik > 0.0 {
            let ground = |mx: f32, mz: f32| {
                let w = model.transform_point3(Vec3::new(mx, 0.0, mz));
                (height(w.x, w.z) - feet.y).clamp(-0.5, 0.5)
            };
            let normal = |mx: f32, mz: f32| {
                let w = model.transform_point3(Vec3::new(mx, 0.0, mz));
                inverse.transform_vector3(normal_at(w.x, w.z)).normalize()
            };
            rig.foot_ik(&mut pose, &ground, &normal, st.ik as f32);
        }
        let mut joints = [[0.0f32; 16]; MAX_JOINTS];
        for (slot, m) in joints.iter_mut().zip(rig.skin_matrices(&pose)) {
            *slot = m;
        }
        let tee = match st.sub {
            SubMode::Replay => self
                .track_state
                .tracks
                .iter()
                .find(|t| Some(&t.stored.id) == st.track_id.as_ref())
                .map_or(TEE_FREE_RUN.to_string(), |t| t.stored.color.clone()),
            SubMode::FreeRun | SubMode::Realistic => TEE_FREE_RUN.to_string(),
        };
        let n = normal_at(feet.x, feet.z);
        let light = &self.gpu.lighting;
        let sun_up = ((light.elevation_deg - 2.0) / 6.0).clamp(0.0, 1.0);
        let shadow = SHADOW_OPACITY as f32 * sun_up * st.fade as f32;
        let uniform = RunnerUniform {
            model: model.to_cols_array(),
            tee: hex_to_linear_rgba(&tee, 1.0),
            params: [st.fade as f32, shadow, 0.0, 0.0],
            plane: [n.x, n.y, n.z, n.dot(feet)],
            joints,
        };
        self.gpu.write_runner(&uniform);
        self.gpu.runner.visible = self.gpu.runner.loaded();
        self.gpu.runner.shadow_on = shadow > 0.01 && light.casts_shadows;
    }

    /// Played part of the active track at full opacity, the rest at 50 %.
    fn trail_ribbon_split(&mut self) {
        let split = match (&self.trail.sub, &self.trail.timeline) {
            (SubMode::Replay, Some((id, _, tl))) => {
                Some((id.clone(), tl.locate(self.trail.playback.t).1))
            }
            _ => None,
        };
        match split {
            Some((id, d)) => {
                if nan_or_ge((d - self.trail.split_d).abs(), SPLIT_STEP_M)
                    || self.track_state.trail_split.as_ref().map(|(i, _)| i) != Some(&id)
                {
                    self.trail.split_d = d;
                    self.track_state.trail_split = Some((id, d));
                    self.track_state.ribbons_dirty = true;
                }
            }
            None => {
                if self.track_state.trail_split.take().is_some() {
                    self.track_state.ribbons_dirty = true;
                }
                self.trail.split_d = f64::NAN;
            }
        }
    }

    // --- dock and info -------------------------------------------------

    fn trail_paint_dock(&mut self) {
        let st = &self.trail;
        let replay = st.sub == SubMode::Replay;
        let has_track = !self.trail_tracks().is_empty();
        let seg = |active: bool, key: &str, label: &str, disabled: bool| {
            format!(
                r#"<button type="button" class="td-opt" role="radio" data-ta="{key}" aria-checked="{active}"{dis}>{label}</button>"#,
                dis = if disabled {
                    r#" disabled title="Aucune trace affichée (T)""#
                } else {
                    ""
                }
            )
        };
        let switch = format!(
            r#"<div class="td-seg" role="radiogroup" aria-label="Sous-mode (B)">{}{}{}</div><button type="button" class="td-close" data-ta="close" aria-label="Quitter le Trail (R)" title="Quitter le Trail (R)">×</button>"#,
            seg(replay, "rejeu", "Rejeu", !has_track),
            seg(st.sub == SubMode::FreeRun, "libre", "Course libre", false),
            seg(st.sub == SubMode::Realistic, "realiste", "Réaliste", false)
        );
        let credit = format!(r#"<p class="td-credit">{RUNNER_CREDIT}</p>"#);
        let cell = |i: usize, k: &str, sub: &str| {
            format!(
                r#"<div class="td-cell"><span class="td-k">{k}</span><span class="td-v" id="td-c{i}"></span>{}</div>"#,
                if sub.is_empty() {
                    String::new()
                } else {
                    format!(r#"<span class="td-sub">{sub}</span>"#)
                }
            )
        };
        let mut fields = Vec::new();
        let mut attrs = Vec::new();
        let mut dock_estimated = false;
        let structure;
        if replay {
            let Some(track) = self.trail_track() else {
                ui::paint_dock(None);
                return;
            };
            let Some((_, _, tl)) = &self.trail.timeline else {
                return;
            };
            let st = &self.trail;
            let estimated = !tl.timed;
            let options: String = self
                .trail_tracks()
                .iter()
                .map(|t| {
                    format!(
                        r#"<option value="{id}"{sel}>{name}</option>"#,
                        id = esc(&t.stored.id),
                        sel = if t.stored.id == track.stored.id {
                            " selected"
                        } else {
                            ""
                        },
                        // US-32: « Fantôme · » before a re-imported ghost.
                        name = if t.stored.ghost {
                            format!("Fantôme · {}", esc(&t.stored.name))
                        } else {
                            esc(&t.stored.name)
                        }
                    )
                })
                .collect();
            let duration = tl.duration().max(1e-6);
            let dmax = tl.distance_m.max(1.0);
            let profile = &track.draped.profile;
            let (lo, hi) = profile
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), s| (l.min(s.h), h.max(s.h)));
            let span = (hi - lo).max(1.0);
            let mut path = String::from("M0,40");
            for s in profile {
                path.push_str(&format!(
                    " L{:.1},{:.1}",
                    s.d / dmax * 400.0,
                    40.0 - f64::from((s.h - lo) / span) * 34.0
                ));
            }
            path.push_str(" L400,40 Z");
            let mut marks = String::new();
            for stop in &tl.stops {
                let x = tl.locate(stop.t0).1 / dmax * 400.0;
                marks.push_str(&format!(
                    r##"<rect class="td-stop" x="{x:.1}" y="22" width="2" height="18" fill="#8592A3"/>"##
                ));
            }
            let projection = &self.layout.projection;
            for photo in &self.photo_state.photos {
                let (Some(lon), Some(lat)) = (photo.stored.lon, photo.stored.lat) else {
                    continue;
                };
                let (px, pz) = projection.to_local(lon, lat);
                let near = track
                    .draped
                    .parts
                    .iter()
                    .flatten()
                    .filter(|p| (p.x - px).hypot(p.y - pz) <= PHOTO_NEAR_M)
                    .map(|p| p.d)
                    .next();
                if let Some(d) = near {
                    marks.push_str(&format!(
                        r##"<rect class="td-photo" x="{:.1}" y="0" width="2" height="10" fill="#5FD4E6"/>"##,
                        d / dmax * 400.0
                    ));
                }
            }
            let color = esc(&track.stored.color);
            structure = format!(
                r##"<div class="td-head"><span class="td-swatch" style="background:{color}"></span><select id="td-track" class="td-track" aria-label="Trace rejouée">{options}</select>{ghost}<span class="td-state" id="td-state"></span>{est}{switch}</div><div class="td-play"><button type="button" class="td-btn" data-ta="play" id="td-play" aria-label="Lecture ou pause (Espace)"></button><span class="td-time" id="td-time"></span><div id="td-scrub" class="td-scrub" role="slider" aria-label="Tête de lecture (← →, Début)" tabindex="-1"><svg viewBox="0 0 400 40" preserveAspectRatio="none" aria-hidden="true"><defs><clipPath id="td-clip"><rect id="td-clip-rect" x="0" y="0" width="0" height="40"/></clipPath></defs><path d="{path}" fill="{color}" fill-opacity="0.3"/><path d="{path}" fill="{color}" fill-opacity="0.8" clip-path="url(#td-clip)"/>{marks}</svg><span class="td-head-mark" id="td-playhead"></span></div><span class="td-total" id="td-total"></span><div class="td-mult"><button type="button" data-ta="slower" aria-label="Plus lent (J)">‹</button><span id="td-mult"></span><button type="button" data-ta="faster" aria-label="Plus rapide (K)">›</button></div></div><div class="td-stats td-stats-5">{c0}{c1}{c2}{c3}{c4}</div>{credit}"##,
                ghost = if track.stored.ghost {
                    r#"<span class="tp-badge is-ghost" title="Trace simulée (fantôme)">Fantôme</span>"#
                } else {
                    ""
                },
                est = if estimated {
                    format!(r#"<span class="td-est">{ESTIMATED_LABEL}</span>"#)
                } else {
                    String::new()
                },
                c0 = cell(0, "Distance", ""),
                c1 = cell(1, "Altitude", ""),
                c2 = cell(2, "D+", ""),
                c3 = cell(3, "Allure", ""),
                c4 = cell(4, "Pente", ""),
            );
            let t = st.playback.t;
            let (_, d) = tl.locate(t);
            let f = (t / duration).clamp(0.0, 1.0);
            let state = if st.playback.ended {
                "Arrivée"
            } else if st.playback.playing {
                "Lecture"
            } else {
                "En pause"
            };
            fields.push(("td-state".into(), state.to_string()));
            let play = if st.playback.ended {
                "↺ Rejouer"
            } else if st.playback.playing {
                "❚❚"
            } else {
                "▶"
            };
            fields.push(("td-play".into(), play.to_string()));
            fields.push(("td-time".into(), format_time(t, estimated)));
            fields.push(("td-total".into(), format_time(duration, estimated)));
            fields.push((
                "td-mult".into(),
                format_multiplier(st.playback.multiplier()),
            ));
            fields.push(("td-c0".into(), format_progress(d, tl.distance_m)));
            fields.push(("td-c1".into(), format_alt(st.feet[1])));
            fields.push(("td-c2".into(), format_alt(tl.ascent_at(d))));
            fields.push(("td-c3".into(), format_pace(tl.pace_s_per_km(t))));
            fields.push(("td-c4".into(), format_slope(st.slope)));
            attrs.push(("td-clip-rect".into(), "width", format!("{:.1}", f * 400.0)));
            attrs.push((
                "td-playhead".into(),
                "style",
                format!("left:{:.2}%", f * 100.0),
            ));
            attrs.push((
                "td-scrub".into(),
                "aria-valuenow",
                format!("{:.0}", f * 100.0),
            ));
            dock_estimated = estimated;
        } else if st.sub == SubMode::Realistic && st.physio.is_some() {
            if st.hud_hidden {
                // U: everything hidden (the pause card stays).
                ui::paint_dock(None);
                return;
            }
            structure = self.trail_realiste_dock(&switch, &credit, &mut fields, &mut attrs);
        } else {
            let realistic = false;
            let visible = self.trail_state.toggle.visible;
            let (label, dot) = match st.snap_status {
                SnapStatus::On(way) => {
                    let trail = self.trail_state.trails.get(way);
                    let grade = trail.and_then(|t| t.difficulty.grade()).unwrap_or("—");
                    let color = trail.map_or("#B7C0CC", |t| t.difficulty.color());
                    (format!("Sur sentier · {grade}"), color.to_string())
                }
                SnapStatus::Free => ("Hors sentier".to_string(), "#8592A3".to_string()),
                SnapStatus::Off => ("Accrochage désactivé".to_string(), "#8592A3".to_string()),
                SnapStatus::TrailsHidden => {
                    ("Sentiers masqués (L)".to_string(), "#8592A3".to_string())
                }
            };
            let on = st.snapper.enabled && visible;
            structure = format!(
                r##"<div class="td-head"><div class="td-snap"><span class="td-dot" style="background:{dot}"></span><span>{label}</span><button type="button" class="td-switch" role="switch" data-ta="snap" aria-checked="{on}" aria-label="Accrochage aux sentiers (I)" title="Accrochage aux sentiers (I)"{dis}><span class="td-knob"></span></button></div><span class="td-hint">{hint}</span>{switch}</div><div class="td-free"><div class="td-lastkm"><span class="td-k">Altitude · dernier km</span><svg viewBox="0 0 200 40" preserveAspectRatio="none" aria-hidden="true"><polyline id="td-km" points="" fill="none" stroke="#F3F5F7" stroke-opacity="0.7" stroke-width="2"/></svg></div><div class="td-stats td-stats-6">{c0}{c1}{c2}{c3}{c4}{c5}</div>{line}<button type="button" class="td-reset" data-ta="reset" aria-label="Remettre à zéro" title="Remettre à zéro">↺</button></div>{credit}"##,
                dis = if visible { "" } else { " disabled" },
                hint = "Maj : courir (× 1,5)",
                line = "",
                c0 = cell(0, "Vitesse", "Tobler × 2"),
                c1 = cell(1, "Pente", ""),
                c2 = cell(2, "Altitude", ""),
                c3 = cell(3, "Distance", ""),
                c4 = cell(4, "D+", ""),
                c5 = cell(5, "Temps", ""),
            );
            let blocked = st.free.blocked.is_some();
            fields.push(("td-c0".into(), format_speed_kmh(st.speed)));
            fields.push(("td-c1".into(), format_slope(st.slope)));
            fields.push(("td-c2".into(), format_alt(st.feet[1])));
            fields.push(("td-c3".into(), format_km(st.stats.distance)));
            fields.push(("td-c4".into(), format_alt(st.stats.ascent)));
            fields.push(("td-c5".into(), format_chrono(st.stats.time)));
            attrs.push((
                "td-c1".into(),
                "class",
                if blocked && !realistic {
                    "td-v is-alert"
                } else {
                    "td-v"
                }
                .to_string(),
            ));
            let hist = &st.stats.history;
            let points = match (hist.front(), hist.back()) {
                (Some(&(d0, _)), Some(&(d1, _))) if hist.len() > 1 => {
                    let (lo, hi) = hist
                        .iter()
                        .fold((f64::MAX, f64::MIN), |(l, h), &(_, a)| (l.min(a), h.max(a)));
                    let span = (hi - lo).max(10.0);
                    let run = (d1 - d0).max(1.0);
                    hist.iter()
                        .map(|&(d, a)| {
                            format!(
                                "{:.1},{:.1}",
                                (d - d0) / run * 200.0,
                                36.0 - (a - lo) / span * 32.0
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                }
                _ => String::new(),
            };
            attrs.push(("td-km".into(), "points", points));
        }
        ui::paint_dock(Some(&DockView {
            structure,
            fields,
            attrs,
        }));
        self.trail.dock_estimated = dock_estimated;
    }

    /// The Réaliste dock (MockJauges): sub-modes and snapping, then FC,
    /// zone (target, asked, actual), énergie, allure, souffle (only when not
    /// full), the secondary line, « Dernière sortie » and « Terminer ».
    fn trail_realiste_dock(
        &self,
        switch: &str,
        credit: &str,
        fields: &mut Vec<(String, String)>,
        attrs: &mut Vec<(String, &'static str, String)>,
    ) -> String {
        let st = &self.trail;
        let visible = self.trail_state.toggle.visible;
        let (label, dot) = match st.snap_status {
            SnapStatus::On(way) => {
                let trail = self.trail_state.trails.get(way);
                let grade = trail.and_then(|t| t.difficulty.grade()).unwrap_or("—");
                let color = trail.map_or("#B7C0CC", |t| t.difficulty.color());
                (format!("Sur sentier · {grade}"), color.to_string())
            }
            SnapStatus::Free => ("Hors sentier".to_string(), "#8592A3".to_string()),
            SnapStatus::Off => ("Accrochage désactivé".to_string(), "#8592A3".to_string()),
            SnapStatus::TrailsHidden => ("Sentiers masqués (L)".to_string(), "#8592A3".to_string()),
        };
        let on = st.snapper.enabled && visible;
        // US-37: the effort slider replaces the Zone block (D37-18).
        let bars: String = self.dest_slider_markup().unwrap_or_else(|| {
            let bars: String = ZONE_COLORS
            .iter()
            .enumerate()
            .map(|(i, c)| {
                format!(
                    r#"<span class="rg-zb" id="rg-z{}" style="background:{c}"></span>"#,
                    i + 1
                )
            })
            .collect();
            format!(
                r#"<div class="rg-cell rg-zone"><span class="td-k" id="rg-zhead"></span><div class="rg-zbars">{bars}</div><span class="rg-sub" id="rg-zsub"></span></div>"#
            )
        });
        // US-32: « Dernière sortie » (durée, distance, D+), reopenable after
        // a reload.
        let last = self.sortie_dock_last().unwrap_or_default();
        // US-28: the hatched zone of Énergie (carbohydrates being absorbed).
        // US-29: « Eau 0,6 L » (with containers) and « Hydratation −0,8 % »
        // next to Souffle.
        let has_water = st
            .physio
            .as_ref()
            .and_then(|p| p.run.rt.hydration.as_ref())
            .is_some_and(Hydration::has_containers);
        let water_cell = if has_water {
            r#"<div class="rg-cell rg-water"><span class="td-k">Eau</span><span class="rg-val" id="rg-water"></span><span class="rg-sub" id="rg-hydra"></span></div>"#
        } else {
            r#"<div class="rg-cell rg-water"><span class="td-k">Eau</span><span class="rg-sub" id="rg-hydra"></span></div>"#
        };
        // US-31: « Thermique : confort / froid / chaud » next to Eau (with
        // clothing layers only).
        let has_layers = st
            .physio
            .as_ref()
            .and_then(|p| p.run.rt.thermal.as_ref())
            .is_some_and(Thermal::has_layers);
        let water_cell = if has_layers {
            format!(
                r#"{water_cell}<div class="rg-cell rg-thermo"><span class="td-k">Thermique</span><span class="rg-sub" id="rg-thermo"></span></div>"#
            )
        } else {
            water_cell.to_string()
        };
        let structure = format!(
            r##"<div class="td-head"><div class="td-snap"><span class="td-dot" style="background:{dot}"></span><span>{label}</span><button type="button" class="td-switch" role="switch" data-ta="snap" aria-checked="{on}" aria-label="Accrochage aux sentiers (I)" title="Accrochage aux sentiers (I)"{dis}><span class="td-knob"></span></button></div><span class="td-hint">Pause : Espace</span>{switch}</div><div class="rg-row"><div class="rg-cell rg-fc"><span class="td-k">FC</span><span class="rg-big" id="rg-hr"></span><span class="rg-unit">bpm</span></div>{bars}<div class="rg-cell rg-energy"><span class="td-k">Énergie</span><span class="rg-bar"><span id="rg-en"></span><span class="rg-hatch" id="rg-enh"></span></span><span class="rg-val"><span id="rg-entext"></span> <span class="rg-sub" id="rg-ennote"></span></span></div><div class="rg-cell rg-pace"><span class="td-k" id="rg-phead"></span><span><span class="rg-big" id="rg-pace"></span><span class="rg-unit">min/km</span></span></div><div class="rg-cell rg-souffle" id="rg-souffle"><span class="td-k">Souffle</span><span class="rg-bar rg-thin"><span id="rg-so"></span></span></div>{water_cell}</div><p class="td-line" id="td-line"></p>{mat}<div class="rg-actions"><span class="td-hint">{jk}</span>{last}<button type="button" class="rg-btn" data-ta="end">Terminer la sortie</button></div>{credit}"##,
            // US-32: in the autoplay J / K are the multiplier.
            jk = if self.trail_run().is_some_and(|r| r.auto && r.started()) {
                "J / K : multiplicateur · Y : reprendre la main · U : masquer"
            } else {
                "J / K : zone · Maj : relance · U : masquer"
            },
            dis = if visible { "" } else { " disabled" },
            // US-34: class, θ and the gear (« glacier · 31° · crampons aux
            // pieds · piolet au sac »).
            mat = if st.physio.as_ref().is_some_and(|p| p.run.rt.gear.is_some()) {
                r#"<p class="td-line td-mat" id="td-mat"><span id="td-mat-a"></span><span id="td-mat-t"></span><span id="td-mat-b"></span></p>"#
            } else {
                ""
            },
        );
        let Some(p) = st.physio.as_ref() else {
            return structure;
        };
        let rt = &p.run.rt;
        let frame = p.frame.unwrap_or_else(|| {
            let (effort, zone, _) = rt.effort(false);
            let at = Conditions {
                slope: 0.0,
                altitude_m: st.feet[1],
                m_tech: 1.0,
                moving: false,
            };
            Frame {
                readout: rt.engine.instant(&rt.state, effort, at, &rt.mods_now()),
                zone,
                boost_active: false,
            }
        });
        let r = frame.readout;
        let g = gauges(
            &r,
            rt.control.target,
            frame.zone,
            frame.boost_active,
            rt.paused,
        );
        fields.push(("rg-hr".into(), g.hr));
        fields.push((
            "rg-zhead".into(),
            self.dest_slider_head().unwrap_or(g.zone_head),
        ));
        fields.push(("ef-rr".into(), self.dest_relance_text()));
        fields.push(("rg-zsub".into(), g.zone_sub));
        fields.push(("rg-entext".into(), g.energy_text));
        // US-28: « + 25 g en absorption » after the low-reserve note.
        let pending = rt.fuel.pending_g();
        let absorbing = absorption_text(pending);
        let note = [g.energy_note.as_str(), absorbing.as_str()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        fields.push(("rg-ennote".into(), note));
        let (left, width) = hatch(g.energy, pending, rt.engine.athlete.glycogen0_g);
        attrs.push((
            "rg-enh".into(),
            "style",
            format!("left:{left:.1}%;width:{width:.1}%"),
        ));
        if let Some(h) = rt.hydration.as_ref() {
            if h.has_containers() {
                fields.push(("rg-water".into(), hud_water(h.water_left_l())));
            }
            fields.push(("rg-hydra".into(), hud_hydration(h.deficit())));
        }
        if let Some(t) = rt.thermal.as_ref().filter(|t| t.has_layers()) {
            let text = if t.active() {
                hud_thermal(t.state(), t.change_left_s)
            } else {
                hud_thermal(t.state(), t.change_left_s).replacen("confort", "—", 1)
            };
            fields.push(("rg-thermo".into(), text));
            attrs.push(("rg-thermo".into(), "data-state", t.state().key().into()));
        }
        fields.push(("rg-phead".into(), g.pace_head));
        fields.push(("rg-pace".into(), g.pace));
        // US-34: the HUD status line; θ and the speed in accent when the
        // step is refused.
        if let Some(gear) = rt.gear.as_ref() {
            let imp = p.gear_here.or(p.run.gear_impact).unwrap_or_default();
            let (a, t, b) = pyren3d_terrain::physio::materiel::status_parts(&imp, gear);
            fields.push(("td-mat-a".into(), a));
            fields.push(("td-mat-t".into(), t));
            fields.push(("td-mat-b".into(), b));
            let blocked = p.run.gear_block.is_some();
            attrs.push((
                "td-mat-t".into(),
                "class",
                if blocked {
                    "is-blocked".into()
                } else {
                    String::new()
                },
            ));
            attrs.push((
                "rg-pace".into(),
                "class",
                if blocked {
                    "rg-big is-blocked".into()
                } else {
                    "rg-big".into()
                },
            ));
        }
        let slope = st.slope.to_radians().tan();
        fields.push((
            "td-line".into(),
            secondary_line(
                &r,
                st.feet[1],
                slope,
                p.grade,
                p.surface,
                rt.session.total_s,
                rt.session.distance_m,
                rt.session.ascent_m,
            ),
        ));
        attrs.push(("rg-hr".into(), "style", format!("color:{}", g.hr_color)));
        let slider = self.dest_slider_markup().is_some();
        let relance = self.trail_run().is_some_and(|r| r.relance);
        for z in 1..=5u8 {
            let mut class = String::from(if slider { "ef-n" } else { "rg-zb" });
            if z == g.target && !(slider && relance) {
                class.push_str(" is-target");
            }
            if z == g.asked && g.boost {
                class.push_str(" is-asked");
            }
            if z == g.actual {
                class.push_str(" is-actual");
            }
            attrs.push((format!("rg-z{z}"), "class", class));
        }
        attrs.push((
            "rg-en".into(),
            "style",
            format!(
                "width:{:.1}%;background:{}",
                g.energy * 100.0,
                if r.refuel_needed {
                    "#FF7A3D"
                } else {
                    "#5FC28A"
                }
            ),
        ));
        attrs.push((
            "rg-souffle".into(),
            "class",
            if g.souffle.is_some() {
                "rg-cell rg-souffle"
            } else {
                "rg-cell rg-souffle is-full"
            }
            .to_string(),
        ));
        attrs.push((
            "rg-so".into(),
            "style",
            format!("width:{:.1}%", g.souffle.unwrap_or(1.0) * 100.0),
        ));
        structure
    }

    fn publish_trail_info(&self) {
        let st = &self.trail;
        let active = self.mode == CameraMode::Trail;
        let [x, y, z] = st.feet;
        let (lon, lat) = self.layout.projection.to_wgs84(x, z);
        let track = st.timeline.as_ref().map(|(id, _, tl)| {
            let name = self
                .track_state
                .tracks
                .iter()
                .find(|t| &t.stored.id == id)
                .map(|t| t.stored.name.clone())
                .unwrap_or_default();
            let (part, d) = tl.locate(st.playback.t);
            serde_json::json!({
                "id": id,
                "name": name,
                "timed": tl.timed,
                "t": st.playback.t,
                "duration": tl.duration(),
                "progress": if tl.duration() > 0.0 { st.playback.t / tl.duration() } else { 0.0 },
                "distanceM": d,
                "totalM": tl.distance_m,
                "ascentM": tl.ascent_at(d),
                "part": part,
                "stops": tl.stops.len(),
                "gaps": tl.gaps.len(),
            })
        });
        let (snapped, sac) = match st.snap_status {
            SnapStatus::On(way) => (
                true,
                self.trail_state
                    .trails
                    .get(way)
                    .and_then(|t| t.sac_scale.clone()),
            ),
            _ => (false, None),
        };
        let w = st.blender.current;
        let json = serde_json::json!({
            "active": active,
            "submode": st.sub.key(),
            "previous": st.previous.as_str(),
            "multiplier": st.playback.multiplier(),
            "playing": st.playback.playing,
            "ended": st.playback.ended,
            "runner": { "lon": lon, "lat": lat, "alt": y, "x": x, "z": z, "heading": st.heading },
            "speedMps": st.speed,
            "slopeDeg": st.slope,
            "snapEnabled": st.snapper.enabled,
            "snapStatus": match st.snap_status {
                SnapStatus::On(_) => "on",
                SnapStatus::Free => "free",
                SnapStatus::Off => "off",
                SnapStatus::TrailsHidden => "trails-hidden",
            },
            "snapped": snapped,
            "sacScale": sac,
            "blocked": st.free.blocked.filter(|_| st.sub.keyboard()).map(Blocked::key),
            "glacier": st.free.on_glacier && st.sub == SubMode::FreeRun,
            "anim": weights_json(w),
            "ik": st.ik,
            "cameraDistance": st.camera.distance,
            "cameraYawOffset": st.camera.yaw_offset,
            "fade": st.fade,
            "modelLoaded": st.rig.is_some(),
            "modelError": st.asset_error,
            "joints": st.rig.as_ref().map(Rig::joint_count),
            "track": track,
            "free": {
                "distanceM": st.stats.distance,
                "ascentM": st.stats.ascent,
                "timeS": st.stats.time,
            },
            "sunOverrideMs": st.sun,
            "pill": ui::pill_text(),
            "estimated": st.dock_estimated,
            "layout": ui::layout().key(),
            "physio": self.trail_physio_json(),
        });
        ui::set_sub(st.sub);
        ui::publish_info(json.to_string());
    }
}

/// Height of the drawn terrain mesh under `(x, y)`: the finest drawn tile
/// with the same triangles as the GPU (`mesh_height`), else the DEM.
fn drawn_ground(
    layout: &QuadtreeLayout,
    heights: &HashMap<TileId, Vec<u16>>,
    drawn: &[(u32, u32, u32)],
    stride: u32,
    x: f64,
    y: f64,
) -> Option<f32> {
    let (ox, oy) = (layout.origin_x, layout.origin_y);
    for level in (0..=layout.max_level).rev() {
        let n = layout.tiles_per_side(level);
        let size = layout.tile_size(level);
        let tx = (((x - ox) / size).floor().max(0.0) as u32).min(n - 1);
        let ty = (((y - oy) / size).floor().max(0.0) as u32).min(n - 1);
        if drawn.binary_search(&(level, tx, ty)).is_ok() {
            let id = TileId {
                level,
                x: tx,
                y: ty,
            };
            if let Some(h) = heights
                .get(&id)
                .and_then(|tile| pyren3d_terrain::mesh_height(layout, id, tile, stride, x, y))
            {
                return Some(h);
            }
        }
    }
    ground_height(layout, heights, x, y)
}

/// Running totals of the Réaliste session, for the hooks.
fn session_json(s: &pyren3d_terrain::physio::session::Session) -> serde_json::Value {
    serde_json::json!({
        "totalS": s.total_s,
        "movingS": s.moving_s,
        "distanceM": s.distance_m,
        "ascentM": s.ascent_m,
        "descentM": s.descent_m,
        "zoneS": s.zone_s,
        "glycogenStartG": s.glycogen_start_g,
        "glycogenEndG": s.glycogen_end_g,
        "crumbs": s.crumbs.len(),
    })
}

fn weights_json(w: AnimWeights) -> serde_json::Value {
    serde_json::json!({ "idle": w.idle, "walk": w.walk, "climb": w.climb, "run": w.run })
}

/// `NaN`-tolerant « at least » (nothing drawn yet counts as moved).
fn nan_or_ge(value: f64, other: f64) -> bool {
    value.is_nan() || value >= other
}
