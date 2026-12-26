//! Trail session lifecycle, input, camera, animation and dock. The frame
//! dispatcher selects the driver for replay, Contemplatif, Aventure or Course.
//!
//! Child module of `app`. The arithmetic is `pyren3d_terrain::trail_mode`;
//! the page side is `crate::trail_mode`, the GPU side `crate::runner_gpu`.

use std::cell::RefCell;
use std::collections::HashMap;

use glam::{Mat4, Vec3};
use pyren3d_terrain::paraglider::Phase as WingPhase;
use pyren3d_terrain::physio::compare::{compare, Comparison, RefTrack};
use pyren3d_terrain::physio::hydratation_ui::hud_hydration;
use pyren3d_terrain::physio::materiel::Impact;
use pyren3d_terrain::physio::model::{Conditions, Surface};
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::realiste_ui::{compare_markup, gauges, pause_markup};
use pyren3d_terrain::physio::session::{Bilan, Frame, Realiste};
use pyren3d_terrain::physio::thermique::ThermalWeather;
use pyren3d_terrain::physio::thermique_ui::hud_thermal;
use pyren3d_terrain::sortie::sim::{realiste_for_with, ManualInput, Motion, Setup, Sortie};
use pyren3d_terrain::trail_mode::anim::{
    adventure_stride, animated_track_speed, cadence_factor, descent_posture, ik_enabled,
    target_weights, AnimWeights, WeightBlender,
};
use pyren3d_terrain::trail_mode::camera::{ChaseCamera, Recentre};
use pyren3d_terrain::trail_mode::daylight::daylight_clamp;
use pyren3d_terrain::trail_mode::glb::parse_glb;
use pyren3d_terrain::trail_mode::gps::Ascent;
use pyren3d_terrain::trail_mode::hud::{
    arrival_message, format_alt, format_multiplier, format_pace, format_progress, format_slope,
    format_time, gap_message, stop_message, TrailPrefs, ESTIMATED_LABEL, NO_TRACK_MESSAGE,
    OUTSIDE_MESSAGE, RUNNER_CREDIT, SUN_MESSAGE,
};
use pyren3d_terrain::trail_mode::keys::{Steering, SubMode, TrailKey, UNAVAILABLE_MESSAGE};
use pyren3d_terrain::trail_mode::movement::FreeStats;
use pyren3d_terrain::trail_mode::replay::{
    cumulative, step_multiplier, PartTimes, Playback, ReplayEvent, Timeline,
};
use pyren3d_terrain::trail_mode::skeleton::{Rig, Swim, WalkFrame};
use pyren3d_terrain::trail_mode::snap::{SnapIndex, SnapStatus, Snapper};
use pyren3d_terrain::trail_mode::spec::*;
use pyren3d_terrain::trail_mode::speed::{
    find_start, wrap_deg, Blocked, FreeRunner, RunKeys, Terrain, WalkPath,
};
use pyren3d_terrain::{
    ground_height, hex_to_linear_rgba, AreaBounds, CameraMode, DrapedPoint, OsmAreas,
    QuadtreeLayout, TileId, EYE_HEIGHT_M, GROUND_FOV_DEG,
};

use super::{now_ms, App, Camera, FLIGHT_FOV_DEG};
use crate::runner_gpu::{self, RunnerUniform, MAX_JOINTS};
use crate::trail_mode::{self as ui, DockView, TrailAction};

#[path = "app_adventure.rs"]
pub(super) mod adventure;
#[path = "app_exploration.rs"]
mod exploration;
#[path = "app_physio_step.rs"]
mod physio_step;

const ASSET_URL: &str = "assets/runner.glb";
/// Opacity of the runner's shadow on the ground.
const SHADOW_OPACITY: f64 = 0.42;
/// The replay sun moves in steps of this much track time (the shadow map is
/// redrawn when the sun moves).
const SUN_STEP_S: f64 = 300.0;
/// The remaining part of the active track is redrawn when the runner moved
/// this far along it, metres.
const SPLIT_STEP_M: f64 = 2.0;
thread_local! {
    static ASSET: RefCell<Option<Result<Vec<u8>, String>>> = const { RefCell::new(None) };
}

/// The terrain as the free run sees it.
struct World<'a> {
    walls: &'a crate::buildings::walls::Walls,
    layout: &'a QuadtreeLayout,
    heights: &'a HashMap<TileId, Vec<u16>>,
    bounds: &'a AreaBounds,
    areas: Option<&'a OsmAreas>,
}

impl Terrain for World<'_> {
    fn outside_walls(&self, position: [f64; 2]) -> [f64; 2] {
        self.walls.outside(position.into()).to_array()
    }
    fn wall_hit(&self, a: [f64; 2], b: [f64; 2]) -> Option<f64> {
        self.walls.hit(a.into(), b.into())
    }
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

/// The Réaliste sub-mode (US-25, US-26): the engine of the active profile,
/// its state, the effort control, the pause and the session since the
/// sub-mode was entered (or the last bilan). US-32: all of it lives in the
/// run ([`Sortie`]: Prête → En cours → En pause → Terminée), whose single
/// 1 s step advances the model, by hand as in the autoplay.
pub(super) struct Physio {
    pub(super) actions: crate::trail_actions::TrailActions,
    /// `profil::version()` the engine was built from.
    pub(super) version: u64,
    pub(super) run: Sortie,
    pub(super) run_id: String,
    pub(super) readings: pyren3d_terrain::sortie::vitals::Readings,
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
        let mut rt = realiste_for_with(profile, &crate::sac::current(), &crate::sac::materiel());
        rt.control.set_intensity(65);
        Self::from_run(version, Sortie::new(rt, None, Setup::default()))
    }

    fn from_run(version: u64, run: Sortie) -> Self {
        Self {
            version,
            actions: Default::default(),
            run,
            run_id: crate::tracks::new_uuid(),
            readings: Default::default(),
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
    pub(super) wardrobe: Option<crate::outfit::Wardrobe>,
    pub(super) asset_requested: bool,
    pub(super) asset_error: Option<String>,
    /// Active track of the Rejeu.
    pub(super) track_id: Option<String>,
    pub(super) timeline: Option<(String, usize, Timeline)>,
    pub(super) playback: Playback,
    /// Last playhead of each track during the session.
    pub(super) session_t: HashMap<String, f64>,
    pub(super) free: FreeRunner,
    pub(super) walk: WalkPath,
    stats: FreeStats,
    pub(super) physio: Option<Physio>,
    pub(super) adventure: Option<adventure::Adventure>,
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
    steering: Steering,
    pub(super) snapper: Snapper,
    pub(super) snap_index: Option<(usize, SnapIndex)>,
    pub(super) snap_status: SnapStatus,
    pub(super) camera: ChaseCamera,
    pub(super) eye_pitch: Option<f32>,
    pub(super) blender: WeightBlender,
    pub(super) phases: [f32; 4],
    pub(super) swim: Swim,
    pub(super) posture: (f64, f64),
    pub(super) face: crate::outfit::FaceClock,
    pub(super) ik: f64,
    /// Feet of the runner, `[east, up, north]`, and its body heading.
    pub(super) feet: [f64; 3],
    pub(super) heading: f64,
    pub(super) speed: f64,
    pub(super) slope: f64,
    pub(super) fade: f64,
    pub(super) blocked_shown: Option<&'static str>,
    pub(super) resume_at: Option<f64>,
    pub(super) auto_paused: bool,
    /// Instant lighting the replay (Unix ms), decision 25.
    pub sun: Option<f64>,
    pub(super) sun_announced: bool,
    pub(super) held: Vec<String>,
    pub(super) held_until: f64,
    /// « Rejouer »: play once the entry transition is over.
    pub(super) autoplay: bool,
    pub(super) split_d: f64,
    pub(super) profile_d: f64,
    pub(super) dock_estimated: bool,
    /// Terrain tiles drawn last frame, sorted: the runner stands on their
    /// mesh, not on the bilinear DEM (a coarse mesh would hide its legs).
    pub(super) drawn: Vec<(u32, u32, u32)>,
    /// « Partir en Réaliste » (US-27): where the runner enters, `(east,
    /// north, heading)`, read by the next `trail_enter` only.
    pub(super) enter_at: Option<(f64, f64, f64)>,
    /// Only set while the solo planner initializes a runner. Never a saved athlete.
    pub(super) launch_profile: Option<pyren3d_terrain::physio::profile::Profile>,
    /// Home requests discovery even when the last activity was a race.
    enter_valley: bool,
}

impl TrailModeState {
    pub(super) fn reset_runner(&mut self, x: f64, y: f64, heading: f64) {
        self.snapper.release();
        self.steering = Steering::default();
        self.free = FreeRunner::new(x, y, heading);
    }

    pub fn new() -> Self {
        let prefs = ui::load_prefs();
        let replay = prefs.sub_mode() == SubMode::Replay;
        Self {
            sub: prefs.sub_mode(),
            previous: CameraMode::Flight,
            eye_pitch: None,
            rig: None,
            wardrobe: None,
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
            walk: WalkPath::default(),
            stats: FreeStats::default(),
            physio: None,
            adventure: None,
            bilan: None,
            candidates: Vec::new(),
            comparison: None,
            card: Card::Hidden,
            hud_hidden: false,
            boost_until: 0.0,
            drive: None,
            steering: Steering::default(),
            snapper: Snapper::new(prefs.snap),
            snap_index: None,
            snap_status: SnapStatus::Free,
            camera: ChaseCamera::new(replay, prefs.camera_distance_m),
            blender: WeightBlender::default(),
            phases: [0.0; 4],
            swim: Swim::default(),
            posture: (0.0, 0.0),
            face: Default::default(),
            ik: 0.0,
            feet: [0.0; 3],
            heading: 0.0,
            speed: 0.0,
            slope: 0.0,
            fade: 0.0,
            blocked_shown: None,
            resume_at: None,
            auto_paused: false,
            sun: None,
            sun_announced: false,
            held: Vec::new(),
            held_until: 0.0,
            autoplay: false,
            split_d: f64::NAN,
            profile_d: f64::NAN,
            dock_estimated: false,
            drawn: Vec::new(),
            prefs,
            enter_at: None,
            launch_profile: None,
            enter_valley: false,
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
        if self.adventure.is_some() {
            return;
        }
        self.prefs.set_sub_mode(self.sub);
        self.prefs.multiplier_index = self.playback.multiplier_index;
        self.prefs.snap = self.snapper.enabled;
        self.prefs.camera_distance_m = Some(self.camera.distance);
        ui::save_prefs(&self.prefs);
    }
}

fn show_shore(swimming: bool) {
    ui::show_pill(
        if swimming {
            "Nage · Maj pour accélérer"
        } else {
            "Retour sur la berge"
        },
        2.5,
        false,
        now_s(),
    );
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
            walls: &self.refuge_state.walls,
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
        self.trail_surface(x, y)
            .map_or(f64::from(self.elevation_min), f64::from)
    }

    pub(super) fn trail_surface(&self, x: f64, y: f64) -> Option<f32> {
        drawn_ground(
            &self.layout,
            &self.heights,
            &self.trail.drawn,
            self.relief.stride(),
            x,
            y,
        )
    }

    fn ridge_camera(&self, shot: crate::adventure_camera::Shot) -> Camera {
        let base = self.camera;
        let target = Vec3::from_array(self.trail.feet.map(|p| p as f32)) + Vec3::Y * 1.15;
        let offset = base.position - target;
        let range = offset.x.hypot(offset.z).max(0.1);
        let tilt = base.pitch_deg + offset.y.atan2(range).to_degrees();
        let mix = |a: f32, b: f32| a + (b - a) * shot.weight;
        // Interpolate around the walker, checking the line of sight against
        // the drawn terrain even during the return to a moving chase camera.
        self.follow_camera(
            target,
            base.heading_deg + shot.turn * shot.weight,
            mix(range, shot.range),
            mix(offset.y, shot.lift),
            mix(tilt, shot.tilt),
            mix(base.fov_y_deg, shot.fov),
        )
    }

    // Keep the visual datum out of trail.feet, which also feeds navigation,
    // snow cover, the weather and the recorded elevation.
    fn adventure_support(&self) -> Option<f32> {
        let a = self.trail.adventure.as_ref()?;
        if self.dawn.is_some()
            || self.seat.is_some()
            || self.trail.free.swimming
            || self.trail.swim.blend > 0.1
            || a.book.indoors
            || a.pack.camped()
            || a.evening.is_some()
            || a.departure.is_some()
            || a.wake.is_some()
        {
            return None;
        }
        let [x, _, z] = self.trail.feet;
        let h = self.relief.contact_height(glam::vec2(x as f32, z as f32))?;
        Some(self.refuge_state.surface(
            super::app_refuges::sites(self.gpu.as_ref()),
            x as f32,
            z as f32,
            h,
        ))
    }

    fn trail_camera_pose(
        &mut self,
        feet: [f64; 3],
        heading: f64,
        recentre: Recentre,
        reduced: bool,
        dt: f64,
    ) -> ([f64; 3], f64, f64) {
        // Test the same triangles that support the feet. A finer tile may
        // already be loaded without being visible at this detail level.
        let stride = self.relief.stride();
        // Camera clearance uses the actual surface even as the focus eases.
        let lidar = self.trail.adventure.as_ref().map(|_| &self.relief.lidar);
        let sample = |x, z| {
            lidar
                .and_then(|l| l.sample(glam::vec2(x as f32, z as f32)))
                .map(|s| s.0)
                .or_else(|| {
                    drawn_ground(&self.layout, &self.heights, &self.trail.drawn, stride, x, z)
                })
        };
        self.trail
            .camera
            .update(feet, heading, recentre, reduced, dt, &sample)
    }

    /// The tiles drawn this frame (called after the LOD selection).
    pub(super) fn trail_note_drawn(&mut self, drawn: &[TileId]) {
        let mut keys: Vec<(u32, u32, u32)> = drawn.iter().map(|t| (t.level, t.x, t.y)).collect();
        keys.sort_unstable();
        // OSM heights follow visible leaves, not individual network arrivals.
        // A replaced leaf covers both splits and merges, even on a cache hit.
        if self.trail.drawn != keys && !self.trail_state.lines.is_empty() {
            for &(level, x, y) in &self.trail.drawn {
                if keys.binary_search(&(level, x, y)).is_err() {
                    self.redrape.trail_queued += pyren3d_terrain::mark_lines(
                        self.trail_state.lines.iter_mut(),
                        &self.layout,
                        pyren3d_terrain::TileChange::Unloaded(TileId { level, x, y }),
                    );
                }
            }
        }
        self.trail.drawn = keys;
    }

    /// Visible tracks, the selected one first, then the most recent.
    pub(super) fn trail_tracks(&self) -> Vec<&super::app_tracks::LoadedTrack> {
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

    pub(super) fn join_valley(&mut self) {
        self.clear_guide();
        self.trail.autoplay = false;
        if self.mode == CameraMode::Trail {
            self.trail_set_sub(SubMode::FreeRun);
            return;
        }

        // Land on the valley floor at La Besurta, facing Aneto.
        let projection = self.layout.projection;
        let (x, y) = projection.to_local(super::DEFAULT_LANDING_LON, super::DEFAULT_LANDING_LAT);
        let (east, north) =
            projection.to_local(super::DEFAULT_FACING_LON, super::DEFAULT_FACING_LAT);
        let heading = (east - x).atan2(north - y).to_degrees();
        self.trail.enter_at = Some((x, y, heading));
        self.trail.enter_valley = true;
        self.switch_mode(CameraMode::Trail);
    }

    /// Camera of the transition into the Trail; sets the runner up.
    pub(super) fn trail_enter(&mut self, from: CameraMode) -> Camera {
        if from != CameraMode::Trail {
            self.trail.previous = from.view();
            self.trail.eye_pitch = None;
        }
        if !self.trail.asset_requested {
            self.trail.asset_requested = true;
            request_asset();
        }
        ui::set_active(true);
        self.trail.fade = 0.0;
        self.trail.swim = Swim::default();
        self.trail.sun_announced = false;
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
        let sub = if std::mem::take(&mut self.trail.enter_valley) || !self.discover.guide.is_empty()
        {
            SubMode::FreeRun
        } else if enter_at.is_some() {
            // US-27 « Partir en Réaliste »: the runner on its feet at the
            // route start (the form opens afterwards without a profile).
            if self.trail.launch_profile.is_some() || crate::profil::active_profile().is_some() {
                SubMode::Realistic
            } else {
                SubMode::FreeRun
            }
        } else if can_replay && self.trail.autoplay {
            SubMode::Replay
        } else {
            SubMode::FreeRun
        };
        self.trail.track_id = wanted;
        self.trail.sub = sub;
        self.nav_reset();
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
                let (x, y) = if sub == SubMode::FreeRun {
                    self.bounds.clamp(start.0, start.1)
                } else {
                    self.trail_valid_start(start)
                };
                let heading = enter_at.map_or(f64::from(self.camera.heading_deg), |e| e.2);
                self.trail.reset_runner(x, y, heading);
                self.trail_place_free();
            }
        }
        let replay = sub == SubMode::Replay;
        self.trail.camera = ChaseCamera::new(replay, self.trail.prefs.camera_distance_m);
        let (eye, heading, pitch) = self.trail_camera_pose(
            self.trail.feet,
            self.trail.heading,
            Recentre::None,
            false,
            0.0,
        );
        self.trail.save();
        Camera {
            position: Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32),
            heading_deg: heading as f32,
            pitch_deg: self.chase_pitch(pitch),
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

    /// Leave space for the skyline. At close zoom keep the runner in frame.
    fn chase_pitch(&self, pitch: f64) -> f32 {
        let skyline = (self.trail.camera.distance as f32 * 3.0 - 8.0).clamp(0.0, 11.0);
        if self.trail.adventure.is_some()
            && self.mobile.is_some()
            && self.canvas.has_attribute("data-sheet")
        {
            pitch as f32 + skyline - 11.
        } else {
            pitch as f32 + skyline
        }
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
    /// the runner; legacy ground: the runner's place and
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
            CameraMode::Map | CameraMode::Flight => {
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
        // Mode changes outside the home router (e.g. a search flight).
        if self.trail.adventure.is_some() {
            self.save_adventure();
            self.detach_adventure();
        }
        self.clear_trail_controls();
        self.nav = Default::default();
        self.clear_guide();
        if self.trail.sub == SubMode::Realistic {
            self.trail_realiste_end();
            self.sortie_left();
            self.sortie.route = None;
            self.sac.route_s = None;
            self.sac.route_water = None;
        }
        self.trail.drive = None;
        ui::set_active(false);
        ui::set_live_hud(false);
        ui::paint_dock(None);
        ui::hide_pill();
        self.trail.sun = None;
        self.trail.autoplay = false;
        self.trail.playback.playing = false;
        self.trail.auto_paused = false;
        self.trail.resume_at = None;
        if let Some(gpu) = &mut self.gpu {
            gpu.runner.visible = false;
            gpu.vegetation.runner_fade = [0.0; 4];
        }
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

    /// Meet on walkable ground. The normal Trail entry selects the
    /// athlete's profile if available, without requiring one from a guest.
    pub(super) fn duo_start(&mut self, x: f64, y: f64, heading: f64, beside: bool) -> bool {
        use pyren3d_terrain::trail_mode::speed::valid_start;
        if self.trail.adventure.is_some() || self.duo_protected() || self.pending_mode.is_some() {
            return false;
        }
        let world = self.trail_world();
        let start = if beside {
            pyren3d_terrain::multiplayer::duo::beside(x, y, heading)
                .into_iter()
                .find(|&(a, b)| valid_start(&world, a, b))
                .or_else(|| {
                    find_start(&world, x, y)
                        .filter(|&(a, b)| (1.0..=10.).contains(&(a - x).hypot(b - y)))
                })
        } else {
            find_start(&world, x, y)
        };
        let Some((a, b)) = start else { return false };
        if self.mode != CameraMode::Trail {
            self.trail.enter_at = Some((a, b, heading));
            self.switch_mode(CameraMode::Trail);
        } else {
            if !self.trail.sub.keyboard() {
                return false;
            }
            // Keep the distance, time and ascent earned before the meeting.
            // A change of valley must not count as a climb or a profile segment.
            self.trail.stats.low = None;
            self.trail.stats.climb = Ascent::Start;
            self.trail.stats.history.clear();
            self.trail.reset_runner(a, b, heading);
            self.trail_place_free();
            self.trail.camera.heading = heading;
            self.trail.camera.yaw_offset = 0.;
            self.trail.camera.snap();
        }
        true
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
        self.trail.reset_runner(x, y, heading);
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

    /// The mode the Trail returns to.
    pub(super) fn trail_previous(&self) -> CameraMode {
        self.trail.previous
    }

    // --- sub-modes ---------------------------------------------------------

    fn trail_set_sub(&mut self, sub: SubMode) {
        if self.trail.adventure.is_some() || sub == self.trail.sub {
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
                self.clear_guide();
                self.clear_trail_controls();
                self.trail.sub = SubMode::Replay;
                self.nav_reset();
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
                    crate::profil::open();
                    return;
                }
                if sub == SubMode::FreeRun {
                    self.trail_realiste_leave();
                    self.trail.physio = None;
                }
                self.clear_trail_controls();
                if sub == SubMode::Realistic {
                    self.clear_guide();
                }
                let keep = self.trail.sub.keyboard();
                self.trail.sub = sub;
                self.nav_reset();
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
                self.trail.reset_runner(x, z, self.trail.heading);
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
        match self
            .trail
            .launch_profile
            .clone()
            .or_else(crate::profil::active_profile)
        {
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
                "targetZone": rt.control.intensity.is_none().then_some(rt.control.target), "intensity":rt.control.intensity,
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
            "targetZone": rt.control.intensity.is_none().then_some(rt.control.target), "intensity":rt.control.intensity,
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
            self.clear_guide();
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
            && !self.sortie_guard_open()
            && !self.dest_choosing()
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
        // Passe réalisme: `pyren3dPhysioInfo()`.
        let live = self
            .trail
            .physio
            .as_ref()
            .filter(|_| realistic)
            .and_then(|p| {
                let r = p.frame.map(|f| f.readout).or(p.run.last_readout)?;
                Some(p.run.rt.physio_info(&r, p.run.plan_target_g_h()))
            });
        let ghost = self.ghost_physio_json();
        let mut physio = live.clone().unwrap_or(serde_json::Value::Null);
        let mut top = serde_json::json!({
            "active": realistic && live.is_some(),
            "live": live,
            "ghost": ghost,
        });
        if let (Some(o), Some(l)) = (top.as_object_mut(), physio.as_object_mut()) {
            for (k, v) in std::mem::take(l) {
                o.entry(k).or_insert(v);
            }
        }
        ui::publish_physio_info(top.to_string());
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
                self.trail.reset_runner(x, y - off, 0.0);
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
            let target = physio.run.rt.control;
            // A fresh run (its water and layers reloaded), same zone.
            let mut rt = physio.run.rt.clone();
            let _ = rt.finish();
            let setup = physio.run.setup.clone();
            physio.run_id = crate::tracks::new_uuid();
            physio.actions = Default::default();
            physio.run = Sortie::new(rt, None, setup);
            physio.run.rt.control = target;
            physio.frame = None;
        }
        self.trail.reset_runner(start[0], start[1], heading);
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
        if in_trail && self.trail.sub == SubMode::Realistic {
            let version = crate::profil::version();
            let changed = self.trail.physio.as_ref().map(|p| p.version) != Some(version);
            if changed {
                self.trail_realiste_end();
            }
            if changed && !self.trail_physio_reset() {
                self.trail_set_sub(SubMode::FreeRun);
            }
            // A ready runner can adopt a new history. Freeze it at the start.
            if let Some(profile) = self
                .trail
                .physio
                .as_mut()
                .filter(|p| !p.run.started())
                .and_then(|p| p.run.rt.profile.as_mut())
            {
                crate::profil::refresh_snapshot(profile);
            }
        }
    }

    // --- actions and keys ------------------------------------------------

    pub(super) fn trail_actions(&mut self) {
        for action in ui::take_actions() {
            if self.trail.adventure.is_some()
                && matches!(
                    action,
                    TrailAction::Debug(_)
                        | TrailAction::RealisteDebug(_)
                        | TrailAction::ResetStats
                        | TrailAction::ShowBilan
                )
            {
                continue;
            }
            let in_trail = self.mode == CameraMode::Trail;
            if in_trail && self.trail.sub.keyboard() && matches!(action, TrailAction::Toggle) {
                self.nav_select(if self.nav.overview() { "trail" } else { "map" });
                continue;
            }
            if in_trail
                && self.trail.sub.keyboard()
                && matches!(action, TrailAction::ChooseTrack(_) | TrailAction::Replay(_))
            {
                continue;
            }
            let guarded = in_trail && matches!(action, TrailAction::Exit);
            if guarded && self.sortie_guard() {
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
                TrailAction::Exit if self.trail.adventure.is_some() => self.request_home(),
                TrailAction::Exit if in_trail => {
                    let back = self.trail.previous;
                    self.switch_mode(back);
                }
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
                    self.sortie_key(TrailKey::EndRun);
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
        // Space, X and J / K control the active run.
        if self.trail.sub == SubMode::Realistic && self.sortie_key(key) {
            return;
        }
        match key {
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
            TrailKey::ZoomIn => self.trail_wheel(-1.),
            TrailKey::ZoomOut => self.trail_wheel(1.),
            TrailKey::ToggleCamera if self.trail.sub.keyboard() => self.nav_cycle(),
            TrailKey::ToggleCamera => self.trail_point_of_view(),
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

    // Looking from the runner's eyes changes only the camera. The same
    // route, current run, equipment and controls remain active.
    fn trail_point_of_view(&mut self) {
        if self.dest_choosing() {
            return;
        }
        self.trail.eye_pitch = if self.trail.eye_pitch.is_some() {
            None
        } else {
            Some(0.)
        };
        self.trail.camera.yaw_offset = 0.;
        self.trail.camera.snap();
    }

    pub(super) fn trail_manual(&self) -> bool {
        self.trail.sub == SubMode::FreeRun
    }

    fn trail_turn(&mut self, yaw_deg: f64) {
        let st = &mut self.trail;
        // Steer from the view the player actually sees, even in a bend.
        if self.nav.view != super::app_navigation::View::Chase {
            st.free.course_deg = wrap_deg(st.free.course_deg + yaw_deg);
            st.free.look_deg = st.free.course_deg;
            st.snapper.leave();
            return;
        }
        let course = wrap_deg(st.camera.heading + st.camera.yaw_offset + yaw_deg);
        st.free.course_deg = course;
        st.free.look_deg = course;
        st.camera.heading = course;
        st.camera.yaw_offset = 0.;
        st.snapper.leave();
    }

    pub(super) fn trail_look(&mut self, yaw_deg: f32, pitch_deg: f32) {
        if self.trail_manual()
            && self.paraglider_pose().is_none()
            && self.trail.free.target.is_none()
            && self.nav.view == super::app_navigation::View::Chase
        {
            if yaw_deg != 0. {
                if let Some(a) = &mut self.trail.adventure {
                    a.follow = None;
                }
                self.trail_turn(f64::from(yaw_deg));
            }
            self.trail_orbit(0., pitch_deg);
        } else {
            self.trail_orbit(yaw_deg, pitch_deg);
        }
    }

    pub(super) fn trail_orbit(&mut self, yaw_deg: f32, pitch_deg: f32) {
        if self.nav.view == super::app_navigation::View::Drone && self.trail.adventure.is_some() {
            self.nav.drone.rotate(yaw_deg, pitch_deg);
            return;
        }
        if let Some(pitch) = &mut self.trail.eye_pitch {
            *pitch = (*pitch - pitch_deg).clamp(-85., 85.);
            self.trail.camera.orbit(yaw_deg as f64, 0.);
        } else {
            self.trail.camera.orbit(yaw_deg as f64, pitch_deg as f64);
        }
    }

    pub(super) fn trail_wheel(&mut self, delta_y: f64) {
        if self.nav.detached() {
            self.key_zoom(-delta_y.signum() * 0.16);
            return;
        }
        if delta_y == 0. {
            return;
        }
        if self.nav.view == super::app_navigation::View::Drone && self.trail.adventure.is_some() {
            self.nav.drone.zoom(-delta_y.signum() as f32);
            return;
        }
        if self.trail.eye_pitch.is_some() {
            if delta_y > 0. {
                self.trail_point_of_view();
            }
        } else if delta_y < 0.
            && self.nav.view == super::app_navigation::View::Chase
            && self.trail.camera.distance <= pyren3d_terrain::trail_mode::camera::clamp_distance(0.)
        {
            self.trail_point_of_view();
        } else {
            self.trail.camera.zoom(-delta_y.signum());
            self.trail.save();
        }
    }

    /// N or the compass: north-up, then the recentring resumes.
    pub(super) fn trail_north(&mut self) {
        let heading = if self.trail_manual() {
            self.trail.free.look_deg
        } else {
            self.trail.heading
        };
        self.trail.camera.north(heading);
    }

    /// Free walks use clicks as destinations. Rejeu keeps its seek gesture.
    pub(super) fn trail_click(&mut self, x: f32, y: f32) {
        if self.nav.detached() && self.trail.sub != SubMode::FreeRun {
            return;
        }
        if self.trail.sub == SubMode::FreeRun {
            if self.nav_hit_runner(x, y) {
                return;
            }
            let Some([east, _, north]) = self.terrain_under(f64::from(x), f64::from(y)) else {
                ui::show_pill("Clique sur le terrain pour avancer", 2., false, now_s());
                return;
            };
            self.trail_walk_to([east, north]);
            return;
        } else if self.trail.sub == SubMode::Replay {
            if let Some(d) = self.trail_pick_active(x, y) {
                self.trail_seek_distance(d);
                return;
            }
        }
        self.trail.camera.recentre();
    }

    pub(super) fn teleport_to_marker(&mut self, marker: crate::overlay::Marker) {
        use crate::overlay::Marker;
        let projection = self.layout.projection;
        let (x, y, heading) = match marker {
            Marker::Peak(id) => {
                let Some(p) = self.peaks.iter().find(|p| p.id == id) else {
                    return;
                };
                let (x, y) = projection.to_local(p.lon, p.lat);
                (x, y, self.trail.heading)
            }
            Marker::Refuge(id) => {
                let Some(r) = self.refuge_state.refuges.iter().find(|r| r.matches_id(&id)) else {
                    return;
                };
                let (x, y) = projection.to_local(r.lon, r.lat);
                // Face the hut from outside its footprint.
                (x, y - 18., 0.)
            }
        };
        let Some((x, y)) = find_start(&self.trail_world(), x, y) else {
            ui::show_pill("Terrain inaccessible près de ce repère", 3., false, now_s());
            return;
        };
        self.stop_walk();
        self.clear_guide();
        self.trail.swim = Swim::default();
        self.trail.reset_runner(x, y, heading);
        self.trail_place_free();
        self.trail.camera.heading = heading;
        self.trail.camera.yaw_offset = 0.;
        self.return_from_teleport();
        crate::overlay::request_select(None);
        self.open_refuge(None);
    }

    pub(super) fn trail_walk_to(&mut self, goal: [f64; 2]) {
        if self.mode != CameraMode::Trail || self.trail.sub != SubMode::FreeRun {
            return;
        }
        let map = self.nav.overview() && self.trail.adventure.is_some();
        if let Some(a) = self.trail.adventure.as_ref().filter(|_| map) {
            let here = [self.trail.free.x, self.trail.free.y];
            let target = a.atlas.cell(goal);
            if !a
                .book
                .explored_cells(&a.atlas, here)
                .any(|cell| cell == target)
            {
                let message = if a.book.charted.contains(&target) {
                    "Zone aperçue · Choisis un secteur déjà parcouru"
                } else {
                    "Zone non explorée"
                };
                ui::show_pill(message, 2., false, now_s());
                return;
            }
        } else if self.trail.adventure.as_ref().is_some_and(|a| !a.pack.gps()) {
            let start = [self.trail.free.x, self.trail.free.y];
            let [dx, dy] = [goal[0] - start[0], goal[1] - start[1]];
            let scale = (80. / dx.hypot(dy)).min(1.);
            let end = [start[0] + scale * dx, start[1] + scale * dy];
            let line = self.refuge_state.walls.route(vec![start, end]);
            if let Err(message) = self.walk_to_point(line, "À vue".into()) {
                ui::show_pill(message, 4., true, now_s());
            } else if scale < 1. {
                ui::show_pill("À vue · 80 m maximum", 2., false, now_s());
            }
            return;
        }
        if let Some(a) = self.trail.adventure.as_ref().filter(|a| a.pack.gps()) {
            if let Err(message) = a
                .pack
                .hand_check(&serde_json::json!({"op":"gps"}), a.hand_context(false))
            {
                ui::show_pill(message, 2., false, now_s());
                return;
            }
        }
        let (line, name) = match self.discovery_path(goal) {
            Ok(line) => line,
            Err(reason) => {
                ui::show_pill(reason, 3., false, now_s());
                return;
            }
        };
        if let Err(message) = self.walk_to_point(line, name) {
            ui::show_pill(message, 4., true, now_s());
        } else if let Some(a) = self.trail.adventure.as_mut().filter(|_| map) {
            if a.playback.paused() {
                a.playback.toggle();
            }
        }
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
        if let Some(m) = v["multiplier"].as_f64() {
            if self.contemplative_active() {
                if let Some(i) = Params::v1()
                    .sortie
                    .multiplicateurs
                    .iter()
                    .position(|&x| x == m)
                {
                    self.nav.speed_index = i;
                }
            } else if let Some(i) = MULTIPLIERS.iter().position(|&x| (x - m).abs() < 1e-9) {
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
        if v["toggleCamera"].as_bool() == Some(true) {
            self.trail_point_of_view();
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
                self.trail
                    .reset_runner(px, pz, v["heading"].as_f64().unwrap_or(0.0));
                self.trail_place_free();
                self.trail.camera.snap();
            }
        }
        if let Some(h) = v["heading"].as_f64() {
            self.trail.snapper.release();
            self.trail.free.heading = wrap_deg(h);
            self.trail.free.course_deg = wrap_deg(h);
            self.trail.free.look_deg = wrap_deg(h);
            self.trail.camera.heading = wrap_deg(h);
            self.trail.camera.yaw_offset = 0.0;
            self.trail.camera.snap();
            self.trail.heading = wrap_deg(h);
        }
    }

    // --- the frame -----------------------------------------------------

    pub(super) fn adventure_shelter(&self) -> Option<crate::bivouac::Shelter> {
        let a = self.trail.adventure.as_ref()?;
        if let Some(shot) = a.departure {
            return shot.shelter();
        }
        let [x, _, z] = self.trail.feet;
        let preview = a.preview;
        let mut shelter = crate::bivouac::Shelter::place(
            preview
                .map(|candidate| candidate.kit)
                .or_else(|| a.pack.camp_view())?,
            a.journey.resting(),
            glam::Vec2::new(x as f32, z as f32),
            self.trail.free.heading as f32,
            |p| {
                let (x, z) = (p.x as f64, p.y as f64);
                if preview.is_none()
                    && self
                        .trail_state
                        .areas
                        .as_ref()
                        .is_some_and(|a| a.in_water(x, z) || a.in_glacier(x, z))
                {
                    return None;
                }
                self.trail_surface(x, z)
            },
        )?;
        shelter.preview = preview.map(|candidate| candidate.allowed);
        Some(shelter)
    }

    /// Keep the normal orbit controls and terrain clearance, but frame the
    /// shelter instead of looking over it or flying forty metres above it.
    fn shelter_camera(&self, base: Vec3, heading: f32, pitch: f32) -> Camera {
        let drone = self.nav.view == super::app_navigation::View::Drone;
        let [x, y, z] = self.trail.feet;
        let feet = Vec3::new(x as f32, y as f32, z as f32);
        let (bearing, elevation, radius) = if drone {
            let (yaw, tilt, zoom) = self
                .mobile
                .as_ref()
                .map_or_else(|| self.nav.drone.pose(), |v| v.drone_orbit());
            // Leave room for both pegs on narrow portrait screens.
            let distance = 7.8_f32.max(4.7 / self.gpu_aspect().max(0.35));
            // Start slightly off the entrance so the walker sits beside
            // the shelter even when the first pitch was unavailable.
            let toward = base - feet;
            let angle = toward.x.atan2(toward.z).to_degrees() - 17.;
            (angle + yaw, (20. - tilt).clamp(6., 65.), distance * zoom)
        } else {
            (
                heading,
                (-pitch + 7.).clamp(6., 65.),
                (self.trail.camera.distance as f32 + 2.4).max(4.),
            )
        };
        let (s, c) = elevation.to_radians().sin_cos();
        let shift = if self.mobile.is_some() && self.canvas.has_attribute("data-sheet") {
            -6.
        } else {
            0.
        };
        let focus = base.lerp(feet, if drone { 0.10 } else { 0.25 });
        self.follow_camera(
            focus + Vec3::Y * 0.52,
            bearing,
            radius * c,
            radius * s,
            shift,
            51.,
        )
    }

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
        self.trail.swim.update(
            self.trail.sub.keyboard() && self.trail.free.swimming,
            self.trail.speed,
            dt,
        );
        // The ascent poses the whole trio together after the camera is set.
        if !self
            .dawn
            .as_ref()
            .is_some_and(|d| d.story == crate::parenthese::Story::Storm)
        {
            self.trail_animate(if self.dawn.as_ref().is_some_and(|d| d.paused) {
                0.
            } else {
                dt
            });
        }
        // US-37: the choice view drives the camera itself (US-16 gestures).
        let tracking =
            self.dawn.is_none() && !changing_mode && !self.dest_choosing() && !self.nav.detached();
        let paragliding = self.paraglider_pose().is_some();
        if tracking {
            // US-32: the autoplay recentres like the Rejeu (drag still
            // orbits without leaving it).
            let autoplay = self
                .trail_run()
                .is_some_and(|r| r.auto && r.phase == pyren3d_terrain::sortie::sim::Phase::Running);
            let manual = self.trail_manual();
            let reduced = super::app_map::reduced_motion();
            let free = &self.trail.free;
            let recentre = if self.nav.view == super::app_navigation::View::Orbit {
                Recentre::Orbit
            } else if manual {
                Recentre::Manual {
                    speed: self.trail.speed,
                    grade_deg: if free.reversing {
                        -free.slope_deg()
                    } else {
                        free.slope_deg()
                    },
                    dragging: self.dragging,
                }
            } else if autoplay || (self.trail.sub == SubMode::Replay && self.trail.playback.playing)
            {
                Recentre::Replay
            } else {
                Recentre::None
            };
            let target = if paragliding {
                self.trail.heading
            } else if autoplay {
                self.sortie.camera_heading.unwrap_or(self.trail.heading)
            } else if !manual {
                self.trail.heading
            } else if reduced {
                free.course_deg
            } else {
                free.look_deg
            };
            let feet = self.trail.feet;
            let surface = if paragliding {
                None
            } else {
                self.adventure_support()
            };
            let focus_y = self
                .trail
                .adventure
                .as_mut()
                .filter(|_| !paragliding)
                .map_or(feet[1], |a| a.ground_follow.advance(feet, surface, dt));
            let (eye, heading, pitch) = self.trail_camera_pose(
                [
                    feet[0],
                    focus_y - 0.75 * f64::from(self.trail.swim.blend),
                    feet[2],
                ],
                target,
                recentre,
                reduced,
                dt,
            );
            let slope_frame = self.trail.adventure.as_mut().map_or(0., |a| {
                let enabled = !reduced
                    && !paragliding
                    && a.preview.is_none()
                    && self.trail.eye_pitch.is_none()
                    && self.seat.is_none()
                    && self.fauna.shelter.is_none()
                    && matches!(
                        self.nav.view,
                        super::app_navigation::View::Chase | super::app_navigation::View::Drone
                    );
                a.slope_framing.advance(
                    dt as f32,
                    self.trail.slope as f32,
                    self.trail.speed > 0.1
                        && !self.trail.free.swimming
                        && !self.trail.free.reversing
                        && !a.playback.paused(),
                    enabled,
                )
            });
            self.camera = if let Some(pitch_deg) = self.trail.eye_pitch {
                if let Some(gpu) = self.gpu.as_mut().filter(|_| !paragliding) {
                    gpu.runner.visible = false;
                }
                let [x, _, z] = feet;
                let position = Vec3::new(
                    x as f32,
                    focus_y as f32 + EYE_HEIGHT_M - self.trail.swim.blend * (EYE_HEIGHT_M - 0.32),
                    z as f32,
                );
                // Keep the eye between the risers as the harness banks,
                // while leaving the horizon level for comfortable steering.
                let position = self
                    .trail
                    .adventure
                    .as_ref()
                    .filter(|_| paragliding && !reduced)
                    .and_then(|a| a.head)
                    .map_or(position, |m| m.transform_point3(Vec3::new(0., 1.66, 0.06)));
                // Flight gestures share trail_orbit on both devices.
                if self.mobile.is_some() && !paragliding {
                    self.mobile_eyes(position, heading as f32)
                } else {
                    Camera {
                        position,
                        heading_deg: if manual {
                            heading
                        } else {
                            self.trail.heading + self.trail.camera.yaw_offset
                        } as f32,
                        pitch_deg: if paragliding {
                            (pitch_deg - 8.).max(-85.)
                        } else {
                            pitch_deg
                        },
                        fov_y_deg: GROUND_FOV_DEG,
                    }
                }
            } else if let Some(shelter) = self.fauna.shelter {
                self.shelter_camera(shelter.base, heading as f32, pitch as f32)
            } else if self.nav.view == super::app_navigation::View::Drone {
                let [x, _, z] = feet;
                self.drone_camera(
                    Vec3::new(x as f32, focus_y as f32 + 1.15, z as f32),
                    heading as f32,
                    slope_frame,
                )
            } else if paragliding {
                // Keep both the wing tips and the suspended pilot visible
                // in portrait. Preserve the walking zoom for after landing.
                let range =
                    (9. + self.trail.camera.distance as f32).max(13. / self.gpu_aspect().max(0.35));
                let lift = range
                    * (self.trail.camera.pitch as f32 + 18.)
                        .min(65.)
                        .to_radians()
                        .tan();
                // Leave room for the instruments on short landscape screens.
                let instrument_tilt = if self.canvas.client_height() <= 560 {
                    6.
                } else {
                    3.
                };
                self.follow_camera(
                    Vec3::from_array(feet.map(|p| p as f32)) + Vec3::Y * 4.,
                    heading as f32,
                    range,
                    lift,
                    instrument_tilt,
                    55.,
                )
            } else {
                Camera {
                    position: Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32),
                    heading_deg: heading as f32,
                    // The chase orbit already follows the grade. Just open the skyline.
                    pitch_deg: self.chase_pitch(pitch)
                        + 2. * slope_frame * self.trail.camera.yaw_offset.to_radians().cos() as f32,
                    fov_y_deg: TRAIL_FOV_DEG as f32,
                }
            };
        }
        if let Some(a) = self.trail.adventure.as_mut() {
            let enabled = tracking
                && !paragliding
                && a.preview.is_none()
                && self.trail.eye_pitch.is_none()
                && !super::app_map::reduced_motion();
            let looking = self.canvas.has_attribute("data-panorama")
                && !a.playback.paused()
                && self.trail.free.target.is_none()
                && self.trail.speed == 0.;
            let [x, _, z] = self.trail.feet;
            if let Some(ridge) = &mut a.ridge {
                if !enabled
                    || self.seat.is_some()
                    || a.playback.paused()
                    || a.journey.resting()
                    || !ridge.advance(
                        dt as f32,
                        [x as f32, z as f32],
                        self.camera.heading_deg,
                        looking,
                    )
                {
                    a.ridge = None;
                }
            }
            let shot = a.ridge.as_ref().and_then(|r| r.shot());
            let amount = a
                .panorama
                .advance(dt as f32, looking, enabled && shot.is_none());
            let tumble = a
                .fall
                .filter(|_| enabled && self.nav.view == super::app_navigation::View::Chase);
            let (_, _, reveal) = a.ledge.reaction();
            let reveal_side = a.ledge.turn().signum();
            let reveal_enabled = enabled
                && self.nav.view == super::app_navigation::View::Chase
                && !a.playback.paused()
                && !a.party.paused()
                && !looking
                && self.trail.camera.yaw_offset.abs() < 1.;
            if let Some(m) = tumble {
                let trip = m.kind == pyren3d_terrain::aventure::Fall::Stumble;
                self.camera = self.ridge_camera(crate::adventure_camera::Shot {
                    weight: m.weight(),
                    turn: m.side * if trip { 3. } else { 24. },
                    range: if trip { 4.5 } else { 3.6 },
                    lift: if trip { 2.1 } else { 3.4 },
                    tilt: if trip { -2. } else { -8. },
                    fov: 52.,
                });
            } else if let Some(shot) = shot {
                self.camera = self.ridge_camera(shot);
            } else if reveal_enabled && reveal > 0. {
                self.camera = self.ridge_camera(crate::adventure_camera::Shot {
                    weight: reveal,
                    turn: 42. * reveal_side,
                    range: 4.8,
                    lift: 3.9,
                    tilt: -6.,
                    fov: 66.,
                });
            } else if amount > 0. {
                // Raise the eye without pulling it through the slope. Reveal
                // the skyline and release the space reserved for the phone HUD.
                let [x, _, z] = self.trail.feet;
                let eye = &mut self.camera.position;
                let range = (eye.x - x as f32).hypot(eye.z - z as f32);
                eye.y += (range * 0.055).min(2.) * amount;
                let sheet = self.mobile.is_some()
                    && self.nav.view == super::app_navigation::View::Drone
                    && self.canvas.has_attribute("data-sheet");
                let tilt = if sheet { 12. } else { 2. };
                self.camera.pitch_deg += tilt * amount;
                self.camera.fov_y_deg += 9. * amount;
            }
        }
        let [x, y, z] = self.trail.feet;
        if let Some(a) = self.trail.adventure.as_mut().filter(|a| a.sight.is_some()) {
            if self.trail.eye_pitch.is_some() && a.pack.zoom() > 0 {
                let rad = self.camera.fov_y_deg.to_radians() * 0.5;
                self.camera.fov_y_deg =
                    2. * (rad.tan() / f32::from(a.pack.zoom())).atan().to_degrees();
            } else {
                a.sight = None;
            }
        }
        if let Some(seat) = &self.seat {
            self.camera.position.y = y as f32 + 1.05;
            self.camera.heading_deg = seat.heading;
            self.camera.pitch_deg = seat.pitch;
            if self.fauna.shelter.is_some_and(|s| s.hearth.is_some())
                && self.trail.adventure.is_some()
            {
                self.camera.fov_y_deg += 24.
                    * (1. - pyren3d_terrain::vegetation::smoothstep(0.45, 0.9, self.gpu_aspect()));
            }
        }
        if let Some(gpu) = &mut self.gpu {
            gpu.vegetation.runner_fade = [
                x as f32,
                (y + AIM_HEIGHT_M) as f32,
                z as f32,
                if let Some(a) = self
                    .trail
                    .adventure
                    .as_ref()
                    .filter(|_| !self.nav.overview())
                {
                    2. + a.ridge.as_ref().map_or(0., |r| r.clearance())
                } else {
                    f32::from(self.trail.fade > 0.)
                },
            ];
        }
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
                    self.trail.wardrobe = crate::outfit::Wardrobe::new(&rig, lod0);
                    if let Some(gpu) = &mut self.gpu {
                        let v0 = runner_gpu::vertices(lod0);
                        let v1 = runner_gpu::vertices(lod1);
                        gpu.upload_runner((&v0, &lod0.indices), (&v1, &lod1.indices));
                    }
                }
                self.trail.rig = Some(rig);
            }
            Err(err) => {
                web_sys::console::error_1(&format!("Coureur : {err}").into());
                self.trail.asset_error = Some(err);
            }
        }
    }

    pub(super) fn trail_snap_index(&mut self) {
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
        self.trail.snapper.release();
        self.trail.snap_index = Some((count, SnapIndex::new(&ways)));
    }

    /// Auto-pauses: help or search (resume 0.5 s after they
    /// close if it was playing); hidden desktop tab (no resume).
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
        let cause = super::app_map::help_open() || ui::search_open();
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
        let h = self.refuge_state.surface(
            super::app_refuges::sites(self.gpu.as_ref()),
            f.x as f32,
            f.y as f32,
            h as f32,
        ) as f64;
        self.trail.feet = [f.x, h, f.y];
        self.trail.heading = f.heading;
        self.trail.speed = f.speed;
        self.trail.slope = f.slope_deg();
    }

    pub(super) fn release_trail_input(&mut self) {
        self.keys.clear();
        self.trail.held.clear();
        self.trail.steering = Steering::default();
        self.trail.free.speed = 0.;
        self.trail.speed = 0.;
    }

    fn clear_trail_controls(&mut self) {
        self.seat = None;
        self.personal_camp = None;
        self.dawn_offset_ms = None;
        self.release_trail_input();
        self.stop_walk();
    }

    /// Read real-time input once, before a mode advances its own clock.
    fn trail_steer(&mut self, dt: f64) -> RunKeys {
        let choosing = self.dest_choosing();
        let (keys, yaw) = self.trail.steering.read(
            self.keys
                .iter()
                .chain(&self.trail.held)
                .filter(|_| !choosing)
                .map(String::as_str),
            self.trail.snapper.fork,
            dt,
        );
        let manual_input = yaw != 0. || keys.forward || keys.back || keys.left || keys.right;
        if manual_input
            && (self.trail.free.target.is_some()
                || self
                    .trail
                    .adventure
                    .as_ref()
                    .is_some_and(|a| a.follow.is_some()))
        {
            self.interrupt_walk();
        }

        if yaw != 0. {
            self.trail_turn(yaw);
            // A stationary step has no direction to turn the body toward.
            // In Orbit the camera stays fixed, so the body must show the turn.
            if self.contemplative_active() && keys.axes() == (0., 0.) {
                self.trail.free.heading = self.trail.free.course_deg;
            }
        }
        keys
    }

    fn trail_free_frame(&mut self, dt: f64) {
        if self.paraglider_frame(dt) {
            return;
        }
        if self.dawn.is_some() {
            return;
        }
        if self.trail.adventure.is_some() {
            let keys = if self.seat.is_some() {
                RunKeys::default()
            } else {
                self.trail_steer(dt)
            };
            self.adventure_frame(dt, keys);
            if self.seat.is_some() {
                if !self.seat_available() {
                    self.stand_up();
                } else if let Some(seat) = &mut self.seat {
                    seat.time_ms =
                        pyren3d_terrain::aventure::climate::game_time(js_sys::Date::now() / 1000.)
                            * 1000.;
                }
            }
        } else if self.trail.sub == SubMode::Realistic && self.trail.physio.is_some() {
            // Only the internal test drive simulates manual strides.
            if self.trail.drive.is_none() {
                self.sortie_autoplay_frame(dt);
                self.trail.snapper.release();
                return;
            }
            self.trail_drive_frame(dt);
        } else if !self.contemplative_active() || !self.exploration_frame(dt) {
            return;
        }
        let now = now_s();
        let blocked = self.trail.free.blocked.map(Blocked::key);
        if blocked != self.trail.blocked_shown {
            self.trail.blocked_shown = blocked;
            if let Some(b) = self.trail.free.blocked {
                ui::show_pill(&b.message(), TOAST_STOP_S, true, now);
            }
        }
    }

    fn record_trail_step(&mut self, step: f64, elapsed: f64) {
        // Refined tiles at rest and the rough lake DEM do not count as climbs.
        if self.trail.free.swimming || self.trail.stats.distance == 0. {
            self.trail.stats.low = None;
        }
        self.trail.stats.push(step, self.trail.feet[1], elapsed);
    }

    // --- animation and GPU ---------------------------------------------

    fn trail_animate(&mut self, dt: f64) {
        if self.trail.adventure.as_ref().is_some_and(|a| {
            a.preview.is_some_and(|candidate| {
                let p = [self.trail.free.x, self.trail.free.y];
                self.trail.free.target.is_some()
                    || a.journey.waiting()
                    || a.journey.resting()
                    || a.pack.camped()
                    || a.playback == crate::adventure_playback::Playback::Idle
                    || self.nav_camera() != self.camp_camera()
                    || pyren3d_terrain::aventure_atlas::distance(p, candidate.origin) > 0.5
            })
        }) {
            self.cancel_camp_preview();
        }
        self.fauna.shelter = if self.nav.overview() {
            None
        } else {
            self.adventure_shelter()
        };
        self.advance_evening(dt);
        if self.fauna.shelter.is_some_and(|s| s.sleeping)
            && !matches!(
                self.trail.adventure.as_ref().and_then(|a| a.evening),
                Some(crate::bivouac::Evening::Bedtime(_))
            )
        {
            if let Some(gpu) = &mut self.gpu {
                gpu.runner.visible = false;
                gpu.runner.shadow_on = false;
            }
            return;
        }
        let Some(rig) = self.trail.rig.take() else {
            if let Some(gpu) = &mut self.gpu {
                gpu.runner.visible = false;
            }
            return;
        };
        self.trail_pose(&rig, dt);
        self.trail.rig = Some(rig);
    }

    fn trail_pose(&mut self, rig: &Rig, dt: f64) {
        // US-32: the autoplay takes the Rejeu's rules (IK off from ×4,
        // cadence ×2 at most).
        let auto = self.trail_time_multiplier();
        let exit = self.tent_exit();
        let flight = self.paraglider_pose();
        let airborne = flight.is_some_and(|f| f.phase == WingPhase::Flying);
        let brake = self.paraglider_brake();
        let support_height = self.adventure_support();
        let rock = self.trail.adventure.as_ref().and_then(|a| {
            let [x, _, z] = self.trail.feet;
            (self.trail.speed > 0.
                && !self.weather.reduced
                && !self.trail.free.reversing
                && (a.scramble.approaching_lip()
                    || self
                        .trail_state
                        .areas
                        .as_ref()
                        .is_some_and(|areas| areas.flags_at(x, z).bare_rock)))
            .then(|| {
                pyren3d_terrain::aventure::terrain_at(
                    self,
                    &a.physio.run,
                    [x, z],
                    self.trail.heading,
                )
            })
        });
        let st = &mut self.trail;
        let replay = st.sub == SubMode::Replay;
        let multiplier = if replay {
            st.playback.multiplier()
        } else {
            auto
        };
        let v = if airborne { 0. } else { st.speed };
        let adventure_look = st.adventure.as_ref().map(|a| {
            let v = &a.avatar;
            crate::outfit::Outfit::adventure(
                &a.physio.run.rt,
                st.swim.blend > 0.1,
                [
                    v.female as u8,
                    v.skin,
                    v.hair,
                    v.style,
                    v.beard as u8,
                    v.shorts,
                    v.cap as u8,
                ],
                &a.pack,
            )
        });
        let (target, tempo) = if st.adventure.is_some() && !st.free.swimming {
            adventure_stride(v, st.slope)
        } else {
            (target_weights(v, st.slope), 1.)
        };
        let moving = target.idle == 0.;
        let mut walking = None;
        let mut on_foot = false;
        if let (Some(a), Some(look)) = (&mut st.adventure, adventure_look) {
            if self.dawn.is_some()
                || flight.is_some()
                || a.book.indoors
                || a.pack.camped()
                || a.wake.is_some()
                || a.departure.is_some()
                || a.evening.is_some()
                || a.journey.resting()
                || a.journey.waiting()
                || st.free.swimming
                || st.swim.blend > 0.1
                || self.seat.is_some()
                || a.ridge.is_some()
            {
                a.gestures = Default::default();
                walking = Some(false);
            } else if !a.playback.paused() && !a.party.paused() {
                on_foot = true;
                walking = Some(moving);
                let weather = self.weather.scene_conditions.as_ref();
                let run = &a.physio.run;
                a.gestures.advance(
                    dt as f32,
                    crate::adventure_gestures::Walk {
                        gear: look.gesture_gear(),
                        moving,
                        climbing_rock: a.scramble.rock_gait() > 0. || a.scramble.approaching_lip(),
                        slope_deg: st.slope as f32,
                        effort: run.last_readout.map_or(0., |r| r.vo2r as f32),
                        sweat_l_h: run
                            .rt
                            .hydration
                            .as_ref()
                            .map_or(0., |h| h.factors.rate_l_h as f32),
                        wind: weather.map_or(0., |w| w.wind_mps as f32),
                        gust: weather.map_or(0., |w| w.gust_mps as f32),
                        greeting: a.encounter.hiker.is_some_and(|h| h.greeting > 0.),
                    },
                );
            }
        }

        let ridge = st
            .adventure
            .as_ref()
            .and_then(|a| a.ridge.as_ref())
            .map(|r| r.breath());
        // Let the last stride settle for 0.6 s without changing the speed,
        // effort or distance recorded by the expedition.
        let blend_dt = if ridge.is_some() && v == 0. {
            dt * ANIM_BLEND_S / 0.6
        } else {
            dt
        };
        // Use the previous hand load to choose the next stride. This keeps
        // the feet, wrists and contact sounds on a single continuous cycle.
        let mut rock_gait = 0.;
        let weights = if let Some(a) = &mut st.adventure {
            if on_foot && !self.weather.reduced && !st.free.reversing && a.fall.is_none() {
                rock_gait = a.scramble.rock_gait();
                st.blender.current = a.gait.advance(st.blender.current, target, dt, rock_gait);
                st.blender.current
            } else {
                a.gait = Default::default();
                st.blender.update(target, blend_dt)
            }
        } else {
            st.blender.update(target, blend_dt)
        };
        let cadence = if replay || auto > 1.0 {
            cadence_factor(multiplier)
        } else {
            1.0
        };
        let course = st.heading as f32;
        let direction = if !replay && st.free.reversing {
            -1.
        } else {
            st.adventure
                .as_ref()
                .map_or(1., |a| a.scramble.stride_direction(course))
        };
        let hunger = if on_foot && !self.weather.reduced && moving {
            st.adventure
                .as_ref()
                .map_or(0., |a| a.physio.run.rt.hunger())
        } else {
            0.
        };
        let fall = st
            .adventure
            .as_ref()
            .and_then(|a| a.fall)
            .filter(|_| !self.weather.reduced);
        let limp = if on_foot
            && moving
            && !self.weather.reduced
            && st
                .adventure
                .as_ref()
                .is_some_and(|a| a.journey.limping(a.physio.run.clock_s))
        {
            (st.phases[1] * std::f32::consts::TAU).sin().max(0.)
        } else {
            0.
        };
        let cycle = now_s();
        let falter = hunger * (0.5 + 0.5 * (cycle * 3.7 + (cycle * 1.3).sin()).sin());
        // A brief check in the stride. Keep the two foot contacts and their
        // sounds in phase without touching the simulated pace or GPS.
        let hesitation = st
            .adventure
            .as_ref()
            .map_or(0., |a| a.ledge.reaction().0.max(a.wind_brace));
        let standing = on_foot || (walking.is_none() && adventure_look.is_some());
        let gestures_enabled = flight.is_none()
            && !self.weather.reduced
            && !st.free.swimming
            && st.swim.blend <= 0.1
            && self.seat.is_none()
            && exit.is_none()
            && fall.is_none()
            && self.dawn.is_none();
        let ordinary = gestures_enabled
            && !st.free.reversing
            && st.swim.blend == 0.
            && st.adventure.as_ref().is_none_or(|a| {
                standing
                    && !a.journey.on_climb()
                    && !a.gestures.balance.recovering()
                    && rock_gait == 0.
            });
        let effort = if ordinary {
            let run = if let Some(a) = &st.adventure {
                Some(&a.physio.run)
            } else {
                st.physio
                    .as_ref()
                    .filter(|_| st.sub == SubMode::Realistic)
                    .map(|p| &p.run)
            };
            run.map(|r| crate::effort_pose::EffortPose::new(r.rt.visible_fatigue()))
                .unwrap_or_default()
        } else {
            Default::default()
        };
        // Aventure advances faster than wall time. Use one clock for
        // the planted shoes, sounds, prints and pole tips.
        let mut walk_stride = 0.;
        let mut pace = (cadence * effort.cadence()).min(CADENCE_MULT_CAP) * tempo;
        if on_foot && !st.free.reversing && moving {
            let (walk, stride) = effort.walk_pace(rig, v, st.slope, multiplier);
            walk_stride = stride;
            pace += (walk - pace) * (weights.walk + weights.climb) * (1. - rock_gait);
        }
        let cadence = pace * direction * (1. - 0.72 * f64::from(hesitation));
        rig.advance_phases(
            &mut st.phases,
            weights,
            v,
            dt,
            cadence * (1. - 0.18 * falter + 0.28 * f64::from(limp)),
        );
        // The three locomotion clips share a phase. Ease out for idle,
        // climbing and swimming, before the feet and pole tips are solved.
        let gait = if crate::relief::diorama() && st.swim.blend < 0.1 {
            (weights.walk + weights.run) as f32
        } else {
            0.
        };
        let stride_angle = st.phases[1] * std::f32::consts::TAU;
        let compression = gait * (2. * stride_angle).cos();
        let surface = self
            .trail_state
            .areas
            .as_ref()
            .filter(|_| standing)
            .map(|areas| areas.flags_at(st.feet[0], st.feet[2]))
            .unwrap_or_default();
        let cover = self.weather.snowpack.cover(st.feet[1] as f32);
        let crossing = if standing && !surface.water && !surface.glacier {
            self.waterways.crossing(
                glam::Vec2::new(st.feet[0] as f32, st.feet[2] as f32),
                st.heading as f32,
            )
        } else {
            Default::default()
        };
        let ford = if moving && !self.weather.reduced {
            crossing.caution
        } else {
            0.
        };
        // One contact drives the recovery, sole imprint and powder kick.
        let mut contact = None;
        if let (Some(a), Some(walk)) = (&mut st.adventure, walking) {
            contact = a.footprints.contact(st.phases[1], walk);
            if !walk {
                a.wet_step = None;
            }
            if self.weather.reduced {
                a.gestures.balance = Default::default();
            } else if on_foot {
                let ice =
                    walk && !surface.water && crate::footprints::bare_ice(surface.glacier, cover);
                a.gestures.footing(
                    dt as f32,
                    contact,
                    ice,
                    ice && a.physio.run.equip().crampons,
                );
            }
        }
        // The leg clip runs backwards, but each reach must still start
        // with a planted hand and end by releasing it.
        let reach_phase = if direction < 0. {
            (1. - st.phases[1]).fract()
        } else {
            st.phases[1]
        };
        let mut broken = None;
        let mut descent = 0.;
        let mut folded = 0.;
        let mut support = 0.;
        if let (Some(a), Some(look)) = (&mut st.adventure, adventure_look) {
            use pyren3d_terrain::aventure::{ClimbOrder, RockAction};
            let poles = look.pole_length().is_some();
            let order = a.journey.climb_order();
            let technical = match order {
                Some(ClimbOrder::Sacs(forward)) => Some(forward),
                Some(ClimbOrder::Rock(RockAction::Rest)) | None => None,
                Some(ClimbOrder::Rock(action)) => Some(action == RockAction::Climb),
            };
            if !standing
                || fall.is_some()
                || self.weather.reduced
                || a.gestures.balance.recovering()
                || (technical.is_none() && !poles && look.gesture_gear().occupied)
                || crossing.inside
            {
                a.scramble = Default::default();
            } else if on_foot {
                // The committed pitch controls direction even on ice or a counter-slope.
                let descending = technical.map_or_else(
                    || rock.is_some_and(|r| r.downhill_rock()),
                    |forward| !forward,
                );
                let active = moving && (technical.is_some() || cover < 0.3);
                let down = active && descending;
                a.scramble.face_wall(dt as f32, course, down);
                let up = active
                    && !descending
                    && (technical.is_some() || rock.is_some_and(|r| r.uphill_rock()));
                let lip = order.is_none()
                    && moving
                    && !descending
                    && cover < 0.3
                    && rock.is_some_and(|r| r.walkable_lip());
                a.scramble.climb(dt as f32, course, up, lip, reach_phase);
                a.scramble
                    .advance(dt as f32, up || down || a.scramble.pull().is_some(), poles);
            }
            descent = a.scramble.descent(course);
            if poles {
                folded = a.scramble.folded();
            }
            support = a.scramble.support(poles);
            if a.scramble.bearing(course) != course {
                support *= descent;
            }
            if on_foot {
                let rock_up = moving
                    && cover < 0.3
                    && (a.journey.climbing_rock()
                        || (order.is_none() && rock.is_some_and(|r| r.uphill_rock())));
                let rain = self
                    .weather
                    .scene_conditions
                    .as_ref()
                    .map_or(0., |w| w.precip_mm_h as f32);
                broken = a.scramble.fragile(
                    dt as f32,
                    rock_up,
                    reach_phase,
                    rain,
                    a.journey.earned_ranks()[2].1,
                );
                a.scramble.strain(
                    dt as f32,
                    a.physio.run.rt.visible_fatigue().arms as f32,
                    reach_phase,
                    support,
                );
            }
        }
        let storage = if let Some(a) = &st.adventure {
            a.storage
                .sample(&a.pack)
                .filter(|_| {
                    gestures_enabled
                        && a.wake.is_none()
                        && a.evening.is_none()
                        && a.departure.is_none()
                        && a.ridge.is_none()
                        && !a.journey.on_climb()
                        && !a.gestures.balance.recovering()
                        && support <= 0.
                })
                .map(|mut motion| {
                    motion.resolve_mix(&a.pack, &a.physio.run);
                    motion
                })
        } else {
            let enabled = gestures_enabled && st.sub == SubMode::Realistic;
            st.physio
                .as_mut()
                .and_then(|p| p.actions.sample(&p.run, dt as f32, enabled))
                .map(crate::outfit::Handling::from_event)
        };
        let mut ledge = 0.;
        let mut wind_brace = 0.;
        if let (Some(a), Some(look)) = (&mut st.adventure, adventure_look) {
            let poles = look.pole_length().is_some();
            if !standing
                || self.weather.reduced
                || fall.is_some()
                || storage.is_some()
                || a.journey.on_climb()
                || a.gestures.balance.recovering()
                || a.scramble.approaching_lip()
                || folded > 0.
                || support > 0.
                || (!poles && look.gesture_gear().occupied)
                || crossing.inside
                || st.free.reversing
            {
                a.ledge = Default::default();
                a.wind_brace = 0.;
            } else if on_foot {
                let side = if moving
                    && surface.bare_rock
                    && !surface.water
                    && !surface.glacier
                    && !surface.scree
                    && cover < 0.3
                {
                    crate::adventure_ledge::traverse(course, |offset| {
                        drawn_ground(
                            &self.layout,
                            &self.heights,
                            &st.drawn,
                            self.relief.stride(),
                            st.feet[0] + f64::from(offset.x),
                            st.feet[2] + f64::from(offset.y),
                        )
                    })
                } else {
                    0.
                };
                a.ledge.advance(dt as f32, side);
                let here = glam::Vec2::new(st.feet[0] as f32, st.feet[2] as f32);
                let exposed = !surface.forest
                    && !surface.water
                    && (a.ledge.turn().abs() > 0.1
                        || (st.feet[1] >= 2200.
                            && (surface.bare_rock || surface.scree || cover > 0.3)));
                let target = if exposed && ford == 0. && self.weather.scene_conditions.is_some() {
                    a.spindrift.pressure(
                        here,
                        course,
                        a.physio.run.rt.visible_fatigue().legs as f32,
                        a.pack.mass_g(),
                    )
                } else {
                    0.
                };
                let rate = if target > a.wind_brace { 6. } else { 3. };
                a.wind_brace += (target - a.wind_brace) * (1. - (-rate * dt as f32).exp());
                if a.wind_brace < 0.001 && target == 0. {
                    a.wind_brace = 0.;
                }
                a.ledge.exposure(dt as f32, |side| {
                    let (s, c) = st.heading.to_radians().sin_cos();
                    let distance = f64::from(side) * 14.;
                    let drop = drawn_ground(
                        &self.layout,
                        &self.heights,
                        &st.drawn,
                        self.relief.stride(),
                        st.feet[0] + c * distance,
                        st.feet[2] - s * distance,
                    )
                    .map_or(0., |h| st.feet[1] as f32 - h);
                    let wind = self
                        .weather
                        .scene_conditions
                        .as_ref()
                        .map_or(0., |w| w.wind_mps as f32);
                    // Third aptitude in Journey::earned_ranks is technical terrain.
                    (
                        drop,
                        wind,
                        a.physio.run.rt.visible_fatigue().legs as f32,
                        a.journey.earned_ranks()[2].1,
                    )
                });
            }
            ledge = a.ledge.turn();
            wind_brace = a.wind_brace;
            if poles {
                folded = folded.max(a.ledge.folded());
            }
        }
        let free_hands = 1. - support.max(rock_gait as f32);
        let gesture = st
            .adventure
            .as_ref()
            .filter(|_| {
                wind_brace == 0.
                    && ledge == 0.
                    && folded == 0.
                    && free_hands > 0.
                    && storage.is_none()
            })
            .and_then(|a| a.gestures.motion);
        let (pelvis, torso) = descent_posture(st.slope, moving);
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
        let evening = st.adventure.as_ref().and_then(|a| a.evening);
        let departure = st.adventure.as_ref().and_then(|a| a.departure);
        let anchor = Vec3::from_array(st.feet.map(|p| p as f32));
        let staging = evening.is_some() || departure.is_some() || exit.is_some();
        let ik = if staging { 1. } else { st.ik as f32 };
        // Cross-fade only at the boundaries of ordinary walking. A full
        // walking step bypasses both the generic IK and rock leg correction.
        let mut walk_weight = 0.;
        let mut activity = 1.;
        if standing
            && !staging
            && !surface.water
            && !crossing.inside
            && fall.is_none()
            && !st.free.reversing
            && st
                .adventure
                .as_ref()
                .is_some_and(|a| !a.gestures.balance.recovering())
            && st.swim.blend == 0.
        {
            // Keep both soles fitted through the last step. Special poses,
            // running and rock contacts retain their own leg corrections.
            let fit_idle = storage.is_none_or(|motion| motion.quick())
                && st
                    .adventure
                    .as_ref()
                    .is_some_and(|a| a.journey.climb_order().is_none());
            (walk_weight, activity) = weights.walk_contacts(fit_idle);
            // Keep the knee on the shelf until the upward push is over.
            if let Some((_, t)) = st.adventure.as_ref().and_then(|a| a.scramble.pull()) {
                walk_weight *= pyren3d_terrain::vegetation::smoothstep(1.08, 1.4, t);
            }
            walk_weight *=
                ik * (1. - support) * (1. - ledge.abs()) * (1. - wind_brace) * (1. - ford);
        }
        let swing = if self.weather.reduced || storage.is_some() {
            0.
        } else {
            walk_weight * activity * (1. - folded)
        };
        // The feet, wall and equipment interactions take priority. A quick
        // drink still needs the supporting hand and its pole on the ground.
        let ease = if ordinary
            && !surface.water
            && !crossing.inside
            && storage.is_none_or(|m| m.quick())
        {
            free_hands * (1. - folded) * (1. - ledge.abs()) * (1. - wind_brace)
        } else {
            0.
        };
        let rest = if adventure_look.is_some_and(|look| look.pole_length().is_some()) {
            pyren3d_terrain::vegetation::smoothstep(0., 1., weights.idle as f32) * ease
        } else {
            0.
        };
        let (mut feet, heading, mut pose) = if let Some(shot) = evening {
            let (at, heading) = shot.actor();
            (at, heading, shot.pose(rig))
        } else if let Some(shot) = exit {
            let (at, heading) = shot.actor();
            (at, heading, shot.pose(rig))
        } else if let Some(shot) = departure {
            let (at, heading) = shot.actor(anchor);
            (at, heading, shot.pose(rig, anchor))
        } else {
            let mut pose = rig.blend(weights, st.phases);
            let unfitted =
                weights.run as f32 + (weights.walk + weights.climb) as f32 * (1. - walk_weight);
            effort.shorten(rig, &mut pose, unfitted * ease);
            if let Some(a) = &mut st.adventure {
                a.walk_contacts
                    .momentum
                    .advance(st.heading, swing, dt as f32);
                rig.walk_swing_with_momentum(
                    &mut pose,
                    st.phases[1],
                    st.slope as f32,
                    swing,
                    adventure_look.is_some_and(|look| look.gesture_gear().occupied),
                    &a.walk_contacts.momentum,
                );
            }
            if let Some(h) = st.adventure.as_ref().and_then(|a| a.encounter.hiker) {
                rig.greet(&mut pose, -h.side, h.greeting, h.nod, false);
            }
            let breath = ridge.unwrap_or(0.);
            rig.apply_posture(
                &mut pose,
                st.posture.0 as f32
                    - 0.035 * falter as f32
                    - 0.009 * compression
                    - effort.compression(stride_angle, walk_weight * activity * ease),
                st.posture.1 as f32
                    + breath
                    + 1.8 * compression
                    + (hunger * 9. + 4. * falter) as f32
                    - effort.lean(ease, rest),
            );
            if let Some(motion) = gesture {
                motion.apply_weighted(rig, &mut pose, free_hands);
            }
            if let Some(a) = &st.adventure {
                let angles = a.gestures.gaze.angles * (1. - support) * (1. - ledge.abs());
                let scan = 0.15 * (st.phases[1] * std::f32::consts::TAU).cos();
                rig.glance(
                    &mut pose,
                    angles.x * (1. - ford) + scan * ford,
                    angles.y * (1. - ford) - 0.47 * ford,
                );
                a.gestures.balance.apply(rig, &mut pose);
            }
            let bearing = st
                .adventure
                .as_ref()
                .map_or(course, |a| a.scramble.body_bearing(course));
            (anchor, bearing + 90. * ledge, pose)
        };
        if limp > 0. {
            rig.catch_balance(&mut pose, limp * 0.32, 1.);
        }
        if let Some(m) = fall {
            let w = m.weight();
            if m.kind == pyren3d_terrain::aventure::Fall::Stumble {
                rig.catch_balance(&mut pose, w, m.side);
            } else {
                rig.settle_in(&mut pose, w, 0.06 * m.side, m.prone());
                rig.apply_posture(&mut pose, 0.035 * m.impact(), m.impact() * 8.);
            }
        }
        let bedding = match evening {
            Some(crate::bivouac::Evening::Bedtime(s)) if s.time >= 6.5 => Some(s.alignment()),
            _ => exit.and_then(|s| s.alignment()),
        };
        if staging && bedding.is_none() {
            feet.y = drawn_ground(
                &self.layout,
                &self.heights,
                &st.drawn,
                self.relief.stride(),
                feet.x.into(),
                feet.z.into(),
            )
            .unwrap_or(feet.y);
        }
        let detail = support_height.filter(|_| standing && !staging && !surface.water);
        if let Some(y) = detail {
            feet.y = y;
        }
        // Match the boots and bag to the same paved triangles. Keep the
        // navigation and recorded elevation in trail.feet unchanged.
        let pavement = self
            .gpu
            .as_ref()
            .and_then(|gpu| gpu.buildings.pavement())
            .filter(|_| standing && !staging && !surface.water);
        let paved = |x, z, y: f32| {
            pavement
                .and_then(|p| p.height(glam::vec2(x, z)))
                .map_or(y, |h| h.max(y))
        };
        feet.y = paved(feet.x, feet.z, feet.y);
        // Lower only the visual rig. IK, shadows and navigation keep the terrain datum.
        let sink = if standing && !surface.water {
            0.115 * crate::footprints::loose(cover)
        } else {
            0.
        };
        let model = Mat4::from_translation(feet - Vec3::Y * sink)
            * Mat4::from_quat(fall.map(|m| m.alignment()).or(bedding).unwrap_or_default())
            * Mat4::from_rotation_y(heading.to_radians())
            * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let model = if let Some(f) = flight {
            // Model +X points left. Roll about the harness, not the feet.
            model
                * Mat4::from_translation(Vec3::Y)
                * Mat4::from_rotation_z((f.bank_deg as f32).to_radians())
                * Mat4::from_translation(-Vec3::Y)
        } else {
            model
        };
        let inverse = model.inverse();
        let layout = &self.layout;
        let heights = &self.heights;
        let drawn = &st.drawn;
        let stride = self.relief.stride();
        let height = |x: f32, z: f32| {
            let terrain = detail
                .and_then(|_| self.relief.contact_height(glam::vec2(x, z)))
                .or_else(|| {
                    drawn_ground(layout, heights, drawn, stride, f64::from(x), f64::from(z))
                })
                .unwrap_or(feet.y);
            self.refuge_state.surface(
                super::app_refuges::sites(self.gpu.as_ref()),
                x,
                z,
                paved(x, z, terrain),
            )
        };
        let normal_at = |x, z| crate::lidar::surface_normal(x, z, 1., height);
        let relative = |mx: f32, mz: f32| {
            let w = model.transform_point3(Vec3::new(mx, 0.0, mz));
            height(w.x, w.z) - feet.y
        };
        let ground = |x, z| relative(x, z).clamp(-0.5, 0.5);
        // Hands can reach above the half-metre ankle correction.
        let wall = |x, z| {
            if detail.is_some() {
                relative(x, z).clamp(-0.5, 1.15)
            } else {
                ground(x, z)
            }
        };
        if ford > 0. {
            rig.ford(&mut pose, ford, |sole| {
                let p = model.transform_point3(sole);
                let mut shift = glam::Vec2::ZERO;
                for &(centre, size) in &self.vegetation.river_stones {
                    let delta = glam::Vec2::new(p.x, p.z) - centre;
                    let radius = 0.12 + 0.46 * size;
                    if delta.length_squared() < radius * radius {
                        shift += delta.normalize_or_zero() * (radius - delta.length());
                    }
                }
                inverse.transform_vector3(Vec3::new(shift.x, 0., shift.y))
            });
        }
        // The hands, the hinges and the garment mesh need the same bag
        // depth. Resolve stock once, after identifying the lifted props.
        let mut adventure_look = adventure_look;
        if let (Some(a), Some(look)) = (&st.adventure, &mut adventure_look) {
            if let Some(motion) = storage {
                motion.prepare(look);
            }
            look.apply_load(&a.physio.run.rt, Some(&a.pack));
            if let Some(motion) = storage.filter(|m| !m.quick()) {
                motion.pose(rig, &mut pose, *look, ground(0.035, 0.615));
            }
        }
        if wind_brace > 0. && ledge == 0. {
            rig.brace_wind(&mut pose, wind_brace);
            rig.glance(&mut pose, 0., -0.44 * wind_brace);
        }
        let mut walk_pose = None;
        if let Some(a) = &mut st.adventure {
            if walk_weight > 0. {
                let frame = WalkFrame {
                    model,
                    phase: st.phases[1],
                    dt: dt as f32,
                    stride: walk_stride,
                };
                if walk_weight >= 1. {
                    a.walk_contacts
                        .fit_transition(rig, &mut pose, frame, activity, ground);
                    a.scramble.feet = Default::default();
                } else {
                    let mut target = pose.clone();
                    a.walk_contacts
                        .fit_transition(rig, &mut target, frame, activity, ground);
                    walk_pose = Some(target);
                }
            } else {
                a.walk_contacts = Default::default();
            }
        }
        if walk_weight < 1.
            && !airborne
            && fall.is_none_or(|m| m.kind == pyren3d_terrain::aventure::Fall::Stumble)
            && ik > 0.0
            && bedding.is_none()
            && st.swim.blend < 1.0
            && !self
                .dawn
                .as_ref()
                .and_then(|d| d.passage())
                .is_some_and(|p| p.inside())
        {
            let normal = |mx: f32, mz: f32| {
                let w = model.transform_point3(Vec3::new(mx, 0.0, mz));
                // Estimate the shoe plane over the sole, not a two-metre
                // hillside or a single triangle that flips at a cell edge.
                let n = if detail.is_some() {
                    crate::lidar::surface_normal(w.x, w.z, 0.12, height)
                } else {
                    normal_at(w.x, w.z)
                };
                inverse.transform_vector3(n).normalize()
            };
            let lift = if walking == Some(true) {
                weights.climb_lift(tempo) + 0.115 * ford + 0.08 * support
            } else {
                0.
            };
            rig.foot_ik_with_lift(&mut pose, &ground, &normal, ik, lift);
        }
        let mut pack_lag = Vec3::ZERO;
        let mut pole_hole = None;
        let mut pole_pose = None;
        if let Some(a) = st.adventure.as_mut().filter(|_| fall.is_none()) {
            let chest = a.scramble.chest();
            if chest > 0. {
                rig.apply_posture(&mut pose, 0., 4.5 * chest);
            }
            let mut grips = None;
            if folded > 0. || support > 0. {
                let targets = if support > 0. {
                    a.scramble
                        .targets(model, reach_phase, detail.is_some(), relative)
                } else {
                    [Vec3::ZERO; 2]
                };
                let stow = (std::f32::consts::PI * folded).sin().max(0.);
                if let Some((side, t)) = a.scramble.pull() {
                    rig.mantle(&mut pose, targets, support, side, t, wall);
                } else if a.scramble.counterweight() != 0. {
                    rig.recover_grip_with_support(
                        &mut pose,
                        targets,
                        a.scramble.counterweight(),
                        support,
                    );
                    grips = Some(targets);
                } else {
                    rig.scramble(&mut pose, targets, support, stow);
                    if support > 0. && descent == 0. {
                        grips = Some(targets);
                    }
                }
                if descent * support > 0. {
                    rig.downclimb(&mut pose, reach_phase, support * descent, |x, z| {
                        if detail.is_some() {
                            crate::adventure_scramble::toe_height(x, z, ground)
                        } else {
                            ground(x, z)
                        }
                    });
                    use pyren3d_terrain::aventure::{ClimbOrder, RockAction};
                    if matches!(
                        a.journey.climb_order(),
                        Some(ClimbOrder::Rock(RockAction::Rappel))
                    ) {
                        rig.rappel(&mut pose, reach_phase, support * descent);
                    }
                }
            }
            if ledge != 0. {
                rig.traverse(&mut pose, ledge, st.phases[1], wind_brace, ground);
                let (brace, look, _) = a.ledge.reaction();
                let look = look * (1. - wind_brace);
                rig.glance(&mut pose, -ledge * 0.78 * look, -0.63 * look);
                rig.apply_posture(&mut pose, 0., 5. * brace - 7. * look);
            }
            a.climbing_step = false;
            if walk_weight < 1.
                && standing
                && !staging
                && !surface.water
                && !crossing.inside
                && a.scramble.pull().is_none()
            {
                let step = a.scramble.step(reach_phase, support);
                a.climbing_step = step.is_some_and(|s| s.weight > 0.25);
                let transfer = rig.clear_slope_with_grips(
                    &mut pose,
                    relative,
                    support,
                    step,
                    Some((&mut a.scramble.feet, model)),
                    grips,
                );
                pack_lag = a.scramble.pack_lag(dt as f32, transfer);
            }
            if let Some(target) = walk_pose {
                rig.blend_walk(&mut pose, &target, walk_weight);
            }
            if let Some((i, palm)) = broken.and_then(|i| rig.palm(&pose, i).map(|p| (i, p))) {
                let out = Vec3::new(if i == 0 { 0.6 } else { -0.6 }, 0., -1.);
                a.scree
                    .break_hold(model.transform_point3(palm), model.transform_vector3(out));
            }
            // Follow the rising knee after the sole has reached the ground.
            if ease > 0.
                && storage.is_none()
                && gesture.is_none()
                && adventure_look.is_some_and(|look| !look.gesture_gear().occupied)
                && !a.encounter.hiker.is_some_and(|h| h.greeting > 0.)
                && !a.gestures.balance.recovering()
                && !a.scramble.approaching_lip()
                && a.scramble.pull().is_none()
            {
                rig.uphill_push(&mut pose, weights.climb as f32 * ease);
            }
            let length = adventure_look
                .and_then(|look| look.pole_length())
                .filter(|_| {
                    folded == 0.
                        && standing
                        && (moving || rest > 0.)
                        && storage.is_none_or(|m| m.quick())
                        && !surface.water
                        && !a.gestures.balance.recovering()
                });
            if let Some(length) = length {
                let fatigue = a.physio.run.rt.visible_fatigue().arms as f32;
                let stride = crate::adventure_poles::Stride {
                    phase: st.phases[1],
                    slope: st.slope as f32,
                    fatigue,
                    rough: surface.scree || surface.bare_rock,
                    powder: crate::footprints::loose(cover),
                    reverse: st.free.reversing,
                    ford,
                };
                let tips = if rest >= 1. {
                    // Drop stale world anchors before the next start or turn.
                    a.poles = Default::default();
                    [Vec3::ZERO; 2]
                } else {
                    a.poles.swing(model, contact, stride, ground)
                };
                let tips = crate::effort_pose::rest_tips(tips, rest, st.slope as f32, ground);
                rig.plant_poles(&mut pose, tips, length, st.slope as f32, fatigue);
                pole_pose = Some((tips, length));
                if let Some(foot) = contact {
                    let tip = model.transform_point3(tips[1 - foot]);
                    let flags = self
                        .trail_state
                        .areas
                        .as_ref()
                        .map(|areas| areas.flags_at(tip.x.into(), tip.z.into()))
                        .unwrap_or_default();
                    let altitude = height(tip.x, tip.z);
                    let depth = self.weather.snowpack.cover(altitude);
                    let in_stream = self
                        .waterways
                        .crossing(glam::Vec2::new(tip.x, tip.z), heading)
                        .inside;
                    let land = !flags.water && !flags.glacier;
                    let rocky = land
                        && (flags.scree || flags.bare_rock)
                        && crate::footprints::winter_footing(depth, altitude, false, None)
                            .is_none();
                    a.poles.plant(foot, land && in_stream, rocky);
                    if !flags.water && crate::footprints::loose(depth) > 0. {
                        pole_hole = Some(glam::Vec2::new(tip.x, tip.z));
                    }
                }
            } else {
                a.poles = Default::default();
            }
        }
        let n = normal_at(feet.x, feet.z);
        if let Some(a) = st.adventure.as_mut().filter(|_| crossing.inside) {
            a.footprints.soak(glam::Vec2::new(feet.x, feet.z));
        }
        if let (Some(a), Some(foot)) = (&mut st.adventure, contact) {
            // In the runner mesh the middle of the sole is just
            // ahead of the ankle. Use the actual post-IK placement.
            let mut sole = model.transform_point3(rig.ankles(&pose)[foot] + Vec3::Z * 0.075);
            sole.y = height(sole.x, sole.z);
            let surface = self
                .trail_state
                .areas
                .as_ref()
                .map(|areas| areas.flags_at(sole.x.into(), sole.z.into()))
                .unwrap_or_default();
            let point = glam::Vec2::new(sole.x, sole.z);
            a.wet_step =
                (!surface.water && self.waterways.crossing(point, heading).inside).then_some(foot);
            if a.wet_step.is_some() {
                a.footprints.soak(point);
            } else if !surface.water {
                if !self.weather.reduced {
                    if (surface.scree || (surface.bare_rock && ledge.abs() > 0.86))
                        && !surface.glacier
                        && self.weather.snowpack.cover(sole.y) < 0.3
                    {
                        let normal = self
                            .relief
                            .lidar
                            .sample(point)
                            .map_or_else(|| normal_at(sole.x, sole.z), |(_, n)| n);
                        a.scree.release(sole, normal);
                    }
                    a.powder.kick(
                        sole,
                        heading,
                        crate::footprints::loose(self.weather.snowpack.cover(sole.y)),
                    );
                }
                a.footprints.stamp(
                    sole,
                    heading,
                    foot,
                    &self.weather.snowpack,
                    surface.glacier,
                    pole_hole,
                );
            }
        }
        let outfit = st.wardrobe.as_ref().map(|_| {
            let mut look = match st.sub {
                SubMode::FreeRun | SubMode::Replay if st.swim.blend < 0.1 => {
                    crate::outfit::Outfit::trail_vest()
                }
                SubMode::Replay | SubMode::FreeRun => crate::outfit::Outfit::default(),
                SubMode::Realistic => st.physio.as_ref().map_or_else(crate::sac::outfit, |p| {
                    // Saving the result resets the live pack before the camera cuts.
                    let run = self.sortie.finishing_run().unwrap_or(&p.run);
                    crate::outfit::Outfit::current(&run.rt, st.swim.blend > 0.1)
                }),
            };
            if let Some(outfit) = adventure_look {
                look = outfit;
            } else {
                look.female = crate::profil::female_runner();
            }
            look.diorama = crate::relief::diorama();
            look.realistic = !crate::ortho::illustrated() && self.mobile.is_none();
            look
        });
        // Use the eased descent posture. Adventure already has its own
        // slope gestures, and hands gripping an axe or poles must stay put.
        if st.adventure.is_none()
            && storage.is_none()
            && !self.weather.reduced
            && !st.free.reversing
            && !st.free.swimming
            && outfit.is_some_and(|look| !look.gesture_gear().occupied)
        {
            let spread = (st.posture.1 / DESCENT_TORSO_DEG) as f32;
            rig.downhill_balance(&mut pose, spread * (1. - st.swim.blend));
            rig.uphill_push(&mut pose, weights.climb as f32 * (1. - st.swim.blend));
        }
        rig.swim_pose(&mut pose, st.swim);
        if let (Some(motion), Some(look)) = (storage, outfit) {
            motion.contact(rig, &mut pose, look);
        }
        if let Some(f) = flight {
            let seated = pyren3d_terrain::vegetation::smoothstep(0.5, 3., f.clearance_m as f32);
            rig.paraglide(&mut pose, seated, f.bank_deg as f32 / 31., brake);
        }
        let mut joints = [[0.0f32; 16]; MAX_JOINTS];
        for (slot, m) in joints.iter_mut().zip(rig.skin_matrices(&pose)) {
            *slot = m;
        }
        let mut snow = [0.; 4];
        let mut body_vertices = 0.;
        let mut details = 0.;
        if let (Some(wardrobe), Some(mut look)) = (&mut st.wardrobe, outfit) {
            if evening.is_some() || exit.is_some() || departure.is_some_and(|d| d.elapsed < 8.5) {
                look.free_hands();
            }
            if st.adventure.is_none() && st.sub == SubMode::Realistic {
                if let Some(motion) = storage {
                    motion.prepare(&mut look);
                }
                if let Some(p) = &st.physio {
                    let run = self.sortie.finishing_run().unwrap_or(&p.run);
                    look.apply_load(&run.rt, None);
                }
            }
            let rappel = st
                .adventure
                .as_ref()
                .and_then(|a| a.journey.rappel_anchor());
            look.attach_rappel(rappel.is_some());
            if let Some(f) = flight {
                use crate::outfit::WingView;
                look.free_hands();
                look.paraglider = match (f.reserve, st.eye_pitch.is_some()) {
                    (true, true) => WingView::ReservePilot,
                    (true, false) => WingView::Reserve,
                    (false, true) => WingView::Pilot,
                    (false, false) => WingView::External,
                };
            }
            look.cinema = look.realistic && crate::relief::cinematic();
            body_vertices = wardrobe.body_vertices() as f32;
            details = f32::from(look.detail_mask());
            let mesh = wardrobe.update(look, &mut joints, ground);
            if let Some([x, y, _]) = rappel {
                let (x, z) = (x as f32, y as f32);
                let anchor = Vec3::new(x, height(x, z) + 1.55, z);
                wardrobe.aim_rope(&mut joints, inverse.transform_point3(anchor));
            }
            // On a strapped pack, replace the walking bounce with inertia.
            // Keep the clip bounce for the running part of a blend.
            let backpack = st.adventure.is_some() && look.gesture_gear().straps;
            let follow = if backpack { swing } else { 0. };
            let pack_gait = if self.weather.reduced {
                0.
            } else if look.realistic && st.swim.blend < 0.1 {
                (weights.walk + weights.run) as f32 * 0.68
            } else {
                gait
            } * (1. - follow);
            if pack_gait > 0. {
                let bounce = Vec3::new(
                    0.009 * stride_angle.sin(),
                    0.012 * (2. * stride_angle - 0.7).sin(),
                    0.,
                );
                let bag = &mut joints[crate::outfit::BAG];
                *bag = (Mat4::from_cols_array(bag) * Mat4::from_translation(bounce * pack_gait))
                    .to_cols_array();
            }
            if let Some(a) = &mut st.adventure {
                let bag = &mut joints[crate::outfit::BAG];
                let turn = a
                    .scramble
                    .follow_turn(Mat4::from_cols_array(bag), dt as f32);
                let carried = a.gestures.pack.follow(turn, follow, dt as f32);
                *bag = (Mat4::from_translation(pack_lag) * carried).to_cols_array();
            }
            if let Some((tips, length)) = pole_pose {
                crate::outfit::Wardrobe::aim_poles(&mut joints, tips, length);
            } else if folded > 0. {
                crate::outfit::Wardrobe::fold_poles(&mut joints, folded);
            }
            if let Some(motion) = storage {
                motion.equipment(wardrobe, look, &mut joints, ground);
            }
            if !self.weather.reduced {
                let paused = (replay && !st.playback.playing)
                    || st
                        .adventure
                        .as_ref()
                        .is_some_and(|a| a.playback.paused() || a.party.paused());
                let run = st.adventure.as_ref().map(|a| &a.physio.run).or_else(|| {
                    st.physio
                        .as_ref()
                        .filter(|_| st.sub == SubMode::Realistic)
                        .map(|p| &p.run)
                });
                let exertion = run.map_or((v as f32 * 0.17).min(0.85), |run| {
                    let intensity = run.last_readout.map_or(0., |r| r.vo2r);
                    intensity.max(run.rt.visible_fatigue().cardio * 0.8) as f32
                });
                let expression = st.face.advance(
                    if paused { 0. } else { dt as f32 },
                    exertion,
                    st.phases[1],
                    v as f32,
                );
                wardrobe.face(look, &mut joints, expression.handling(storage));
            }
            if let Some(f) = flight {
                let slope = if f.phase == WingPhase::Inflating {
                    relative(0., -6.).atan2(6.)
                } else {
                    0.
                };
                crate::outfit::Wardrobe::raise_wing(&mut joints, f.inflation as f32, slope);
                crate::outfit::Wardrobe::deflect(
                    &mut joints,
                    f.collapse as f32,
                    f.stalled,
                    f.reserve,
                    f.reserve_inflation as f32,
                );
            }
            if let (Some(gpu), Some(mesh)) = (&mut self.gpu, mesh) {
                gpu.dress_runner(&mesh);
            }
            if let Some(a) = &mut st.adventure {
                a.head = Some(model * Mat4::from_cols_array(&joints[wardrobe.head as usize]));
                // Both accessories follow the final spine after foot IK.
                let collar = &mut joints[crate::outfit::COLLAR];
                *collar = (Mat4::from_cols_array(collar)
                    * Mat4::from_translation(Vec3::Y * (0.058 * a.gestures.collar)))
                .to_cols_array();
                if let Some(motion) = gesture {
                    let bag = &mut joints[crate::outfit::BAG];
                    *bag = (Mat4::from_cols_array(bag)
                        * Mat4::from_translation(Vec3::Y * motion.bag_lift() * free_hands))
                    .to_cols_array();
                }
                if self.dawn.is_some()
                    || self.weather.reduced
                    || a.book.indoors
                    || a.pack.camped()
                    || staging
                    || st.free.swimming
                    || st.swim.blend > 0.1
                {
                    a.powder = Default::default();
                } else {
                    snow = a.powder.dress(
                        look.snow_gear(),
                        model * Mat4::from_cols_array(&joints[crate::outfit::BAG]),
                        model * Mat4::from_cols_array(&joints[crate::outfit::COLLAR]),
                    );
                }
            }
            if staging {
                let bag = &mut joints[crate::outfit::BAG];
                let back = Mat4::from_cols_array(bag);
                if let Some(m) = evening
                    .map(|s| s.bag(back))
                    .or_else(|| exit.map(|s| s.bag(inverse, back)))
                    .or_else(|| departure.map(|s| s.bag(back)))
                {
                    *bag = m.to_cols_array();
                }
            }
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
        let Some(gpu) = &mut self.gpu else { return };
        let light = &gpu.lighting;
        let sun_up = ((light.elevation_deg - 2.0) / 6.0).clamp(0.0, 1.0);
        let shadow = SHADOW_OPACITY as f32 * sun_up * st.fade as f32 * (1. - st.swim.blend);
        let uniform = RunnerUniform {
            model: model.to_cols_array(),
            tee: hex_to_linear_rgba(&tee, details),
            params: [st.fade as f32, shadow, 0.0, body_vertices],
            plane: [n.x, n.y, n.z, n.dot(feet)],
            snow,
            garment: outfit.unwrap_or_default().garment(),
            joints,
        };
        gpu.write_runner(&uniform);
        gpu.runner.visible = gpu.runner.loaded();
        gpu.runner.shadow_on = !airborne && shadow > 0.01 && light.casts_shadows;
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

    pub(super) fn discovery_active(&self) -> bool {
        self.mode == CameraMode::Trail && self.trail.sub == SubMode::FreeRun
    }

    /// Contemplatif and Aventure share the same landscape, including while
    /// consulting the map. Only Contemplatif owns the story and time controls.
    pub(super) fn walking_landscape(&self) -> bool {
        self.discovery_active() && self.race.is_none()
    }

    pub(super) fn discovery_metrics(&self) -> (f64, f64, f64) {
        let s = &self.trail.stats;
        if let Some(a) = &self.trail.adventure {
            let session = &a.physio.run.rt.session;
            return (
                s.time,
                session.distance_m + a.physio.pending_m,
                session.ascent_m,
            );
        }
        (s.time, s.distance, s.ascent)
    }

    fn trail_paint_dock(&mut self) {
        let st = &self.trail;
        let replay = st.sub == SubMode::Replay;
        ui::set_live_hud(!replay && !(st.sub == SubMode::Realistic && st.hud_hidden));
        if !replay {
            if ui::replay_visible() {
                ui::paint_dock(None);
                self.trail.dock_estimated = false;
            }
            return;
        }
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
            r#"<div class="td-seg" role="radiogroup" aria-label="Activité Trail">{}{}{}</div><button type="button" class="td-close" data-ta="close" aria-label="Quitter le Trail (R)" title="Quitter le Trail (R)">×</button>"#,
            seg(replay, "rejeu", "Rejeu", !has_track),
            seg(st.sub == SubMode::FreeRun, "libre", "Contemplatif", false),
            seg(st.sub == SubMode::Realistic, "realiste", "Course", false)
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
        let color = esc(&track.stored.color);
        let structure = format!(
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
        ui::paint_dock(Some(&DockView {
            structure,
            fields,
            attrs,
        }));
        self.trail.dock_estimated = estimated;
    }

    /// The live HUD reads a snapshot directly, without mounting the replay UI.
    pub(super) fn trail_metrics(&self) -> serde_json::Value {
        let st = &self.trail;
        let snap = self.trail_state.toggle.visible && !st.free.swimming;
        let mut metrics = serde_json::json!({
            "snapAvailable":snap, "snapped":snap && st.snapper.enabled,
            "replay":!self.trail_tracks().is_empty(), "report":self.sortie.bilan.is_some()
        });
        if st.sub == SubMode::FreeRun {
            let terrain = match st.snap_status {
                _ if st.free.swimming => "Nage libre".into(),
                SnapStatus::On(way) => {
                    let grade = self
                        .trail_state
                        .trails
                        .get(way)
                        .and_then(|t| t.difficulty.grade())
                        .unwrap_or("NC");
                    format!("Sur sentier · {grade}")
                }
                SnapStatus::Free => "Hors sentier".into(),
                SnapStatus::Off => "Accrochage désactivé".into(),
                SnapStatus::TrailsHidden => "Sentiers masqués (L)".into(),
            };
            let pace_or_slope = if !st.free.swimming {
                format_slope(st.slope)
            } else if st.speed > 0.0 {
                let t = (100.0 / st.speed).round() as u32;
                format!("{}′{:02}″", t / 60, t % 60)
            } else {
                "Sur place".into()
            };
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
            metrics["terrain"] = terrain.into();
            metrics["history"] = points.into();
            metrics["paceOrSlope"] = pace_or_slope.into();
            return metrics;
        }
        let Some(p) = st.physio.as_ref() else {
            return metrics;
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
        let equipment = rt.gear.as_ref().map(|gear| {
            let imp = p.gear_here.or(p.run.gear_impact).unwrap_or_default();
            let (a, t, b) = pyren3d_terrain::physio::materiel::status_parts(&imp, gear);
            [a, t, b].join(" ")
        });
        let thermal = rt.thermal.as_ref().filter(|t| t.has_layers()).map(|t| {
            let text = hud_thermal(t.state(), t.change_left_s);
            if t.active() {
                text
            } else {
                text.replacen("confort", "indisponible", 1)
            }
        });
        let ground = pyren3d_terrain::physio::ui::readout_line(
            &r,
            st.feet[1],
            st.slope.to_radians().tan(),
            p.grade,
            p.surface,
        );
        let (destination, _, night) = self.dest_line_fields();
        metrics["course"] = serde_json::json!({
            "pace":g.pace,"limit":g.zone_sub,"equipment":equipment,"thermal":thermal,
            "hydration":rt.hydration.as_ref().map(|h| hud_hydration(h.deficit())),
            "ground":ground,"moving":p.run.samples.iter().filter(|s| s.moving).count(),
            "choosing":self.dest_choosing(),"destination":self.dest_active().then_some(destination),"night":night
        });
        metrics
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
        let gaze = st.adventure.as_ref().and_then(|a| {
            let g = &a.gestures.gaze;
            g.subject.map(|s| {
                serde_json::json!({
                    "subject": format!("{s:?}"), "yaw": g.angles.x, "pitch": g.angles.y,
                })
            })
        });
        let json = serde_json::json!({
            "active": active,
            "submode": if st.adventure.is_some() { "aventure" } else { st.sub.key() },
            "previous": st.previous.as_str(),
            "multiplier": if self.discovery_active() { self.trail_time_multiplier() } else { st.playback.multiplier() },
            "playing": st.playback.playing,
            "ended": st.playback.ended,
            "runner": { "lon": lon, "lat": lat, "alt": y, "x": x, "z": z, "heading": st.heading, "gaze": gaze },
            "swimming": st.sub.keyboard() && st.free.swimming,
            "target": st.free.target,
            "view":self.nav_camera(),"gpsPaused":(self.seat.is_some() || st.adventure.as_ref().map_or(self.nav.exploration.paused, |a| a.playback.paused())) && st.free.target.is_some(),
            "walkRemaining":st.walk.remaining(&st.free),
            "speedMps": st.speed,
            "slopeDeg": st.slope,
            "courseHeading": st.free.course_deg,
            "cameraHeading": self.camera.heading_deg,
            "cameraPitch": self.camera.pitch_deg,
            "fork": st.snapper.fork,
            "way": match st.snap_status {SnapStatus::On(way)=>Some(way), _=>None},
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
            "firstPerson":st.eye_pitch.is_some(),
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
pub(super) fn drawn_ground(
    layout: &QuadtreeLayout,
    heights: &HashMap<TileId, Vec<u16>>,
    drawn: &[(u32, u32, u32)],
    stride: u32,
    x: f64,
    y: f64,
) -> Option<f32> {
    pyren3d_terrain::drawn_height_and_level(layout, heights, drawn, stride, x, y).map(|p| p.0)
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
