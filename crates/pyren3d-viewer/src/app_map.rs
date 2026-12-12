//! Map mode (US-16): pointer gestures, wheel zoom, double-click flight,
//! inertia, the compass and the « Commandes » overlay.
//!
//! The arithmetic is `pyren3d_terrain::map_camera` (pure, tested); this file
//! turns DOM events into calls to it and keeps the gesture state. The view
//! stays the shared left-handed `camera_view_proj`: the map camera is the
//! same `Camera` (eye, heading, pitch) as in flight, only driven differently.

use std::cell::Cell;

use glam::Vec3;
use pyren3d_terrain::{
    aim, cap_map_tilt, clamp_map_pitch, clamp_to_extent, constrain, distance, ease_out_cubic,
    goto_duration_s, goto_on_terrain, goto_pose, ground_height, intersect_terrain, keep_in_extent,
    key_orbit, key_pan, map_extent_margin_m, map_tilt_reach_m, max_map_pitch, north_pose,
    orbit_angles, orbit_in_extent, orbit_on_terrain, orbit_pixel, orbit_press_pivot, pan_to,
    ray_plane, ray_through, wheel_zoom_amount, zoom_about, CameraMode, GotoFlight, Inertia, Lens,
    MapPose, Vec3d, VelocityTracker, WalkKeys, ZoomGlide, COMPASS_REDUCED_S, COMPASS_S,
    GOTO_REDUCED_S, MAP_PITCH_MAX_DEG, MAX_RAY_M,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, HtmlElement, MouseEvent, PointerEvent, WheelEvent};

use super::{App, Camera, FlightKind, SummitFlight};
use crate::photos;

/// `localStorage` key: the help overlay was shown once.
const HELP_SEEN_KEY: &str = "pyrenees3d.commandes.vuee";
/// Flight look, degrees per pixel (unchanged from US-04, PR #13 sign).
const LOOK_YAW_DEG_PER_PX: f32 = 0.12;
const LOOK_PITCH_DEG_PER_PX: f32 = 0.10;
/// Fastest pan throw, as a share of the eye–grab distance per second.
const MAX_PAN_THROW: f64 = 4.0;
/// Fastest orbit throw, degrees per second.
const MAX_ORBIT_THROW_DEG_S: f64 = 360.0;
/// Pitch of a map camera entered from a flight that looked at or above the
/// horizon.
const MAP_ENTRY_PITCH_DEG: f32 = -20.0;

thread_local! {
    static COMPASS_REQUEST: Cell<bool> = const { Cell::new(false) };
}

/// What the current drag does.
#[derive(Clone, Copy, Debug, Default)]
pub(super) enum Gesture {
    #[default]
    None,
    /// Map, left-drag: the grabbed point follows the cursor.
    Pan { grab: Vec3d },
    /// Map, right-drag or Shift + left-drag. `fixed_px` is set when the press
    /// hit the sky and the pivot fell back to the centre of the screen, or
    /// when the cursor went above the horizon: the pivot then keeps that
    /// pixel for the rest of the drag.
    Orbit {
        pivot: Vec3d,
        fixed_px: Option<(f64, f64)>,
        turned: (f64, f64),
    },
    /// Flight and ground, left-drag: turn the view (PR #13 sign).
    Look,
    /// Flight, right-drag or Shift + left-drag: slide sideways and up.
    Strafe,
}

#[derive(Clone, Copy, Debug)]
struct Compass {
    start: MapPose,
    /// Map: rotate around this point. Flight and ground: turn in place.
    target: Option<Vec3d>,
    elapsed: f64,
}

#[derive(Default)]
pub(super) struct MapState {
    pub gesture: Gesture,
    tracker: VelocityTracker,
    pan_throw: Option<Inertia>,
    orbit_throw: Option<(Inertia, Vec3d, (f64, f64))>,
    zoom: ZoomGlide,
    zoom_focus: Option<Vec3d>,
    compass: Option<Compass>,
    needle_deg: Option<f32>,
    /// US-37: the last press stopped a pan or orbit throw (that click only
    /// stops the inertia).
    pub press_inertia: bool,
}

impl MapState {
    pub fn new() -> Self {
        Self::default()
    }

    /// A flight to a point takes over from the compass.
    pub fn compass_stop(&mut self) {
        self.compass = None;
    }
}

fn v3(v: Vec3) -> Vec3d {
    [f64::from(v.x), f64::from(v.y), f64::from(v.z)]
}

fn to_vec3(v: Vec3d) -> Vec3 {
    Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)
}

/// Map pose of a camera (same eye and angles).
pub(super) fn pose_of(camera: &Camera) -> MapPose {
    MapPose {
        eye: v3(camera.position),
        heading_deg: f64::from(camera.heading_deg),
        pitch_deg: f64::from(camera.pitch_deg),
    }
}

/// Pitch for a camera entering the map: within the map limits, and a
/// pleasant −20° when the flight looked at or above the horizon.
pub(super) fn map_entry_pitch(pitch_deg: f32) -> f32 {
    if f64::from(pitch_deg) > MAP_PITCH_MAX_DEG {
        MAP_ENTRY_PITCH_DEG
    } else {
        clamp_map_pitch(f64::from(pitch_deg)) as f32
    }
}

impl App {
    fn lens(&self) -> Lens {
        Lens {
            fov_y_deg: f64::from(self.camera.fov_y_deg),
            width: f64::from(self.canvas.client_width().max(1)),
            height: f64::from(self.canvas.client_height().max(1)),
        }
    }

    fn set_pose(&mut self, pose: &MapPose) {
        self.camera.position = to_vec3(pose.eye);
        self.camera.heading_deg = pose.heading_deg as f32;
        self.camera.pitch_deg = pose.pitch_deg as f32;
    }

    pub(super) fn sampler(&self) -> impl Fn(f64, f64) -> Option<f32> + Copy + '_ {
        move |x, y| ground_height(&self.layout, &self.heights, x, y)
    }

    /// Terrain point under the CSS pixel `(x, y)`.
    pub(super) fn terrain_under(&self, x: f64, y: f64) -> Option<Vec3d> {
        let pose = pose_of(&self.camera);
        let r = ray_through(pose.heading_deg, pose.pitch_deg, &self.lens(), x, y);
        intersect_terrain(pose.eye, r, self.sampler(), MAX_RAY_M)
            .map(|hit| [hit.x, f64::from(hit.ground_m), hit.y])
    }

    /// Terrain point at the centre of the screen: the map target, kept
    /// within the margin of the tiles.
    pub(super) fn centre_target(&self) -> Option<Vec3d> {
        let lens = self.lens();
        self.terrain_under(lens.width * 0.5, lens.height * 0.5)
            .map(|p| self.in_extent(p))
    }

    /// A pivot, zoom focus or target brought within the margin of the tiles.
    fn in_extent(&self, point: Vec3d) -> Vec3d {
        clamp_to_extent(point, &self.bounds, map_extent_margin_m(&self.bounds))
    }

    /// Grazing cap for the current eye height above the ground.
    fn max_pitch(&self) -> f64 {
        let p = self.camera.position;
        let height = f64::from(p.y - self.ground_at(p.x, p.z));
        max_map_pitch(height, map_tilt_reach_m(&self.bounds))
    }

    /// The pitch limits and the grazing cap at the eye of `pose`.
    fn capped(&self, pose: &MapPose) -> MapPose {
        let ground = self.ground_at(pose.eye[0] as f32, pose.eye[2] as f32);
        cap_map_tilt(pose, &self.bounds, f64::from(ground))
    }

    /// The map limits on any pose: eye within the margin of the tiles,
    /// clear of the ground, tilt within the limits and the grazing cap.
    pub(super) fn map_limits(&self, pose: &MapPose) -> MapPose {
        let pose = constrain(&keep_in_extent(pose, &self.bounds), None, self.sampler());
        self.capped(&pose)
    }

    /// A camera entering the map (mode switch): within the margin of the
    /// tiles and the grazing cap, so the transition flies there.
    pub(super) fn map_entry_camera(&self, camera: Camera) -> Camera {
        let pose = self.capped(&keep_in_extent(&pose_of(&camera), &self.bounds));
        Camera {
            position: to_vec3(pose.eye),
            pitch_deg: pose.pitch_deg as f32,
            ..camera
        }
    }

    /// Terrain under the cursor, else the horizontal plane at the target
    /// altitude (or the ground under the eye) along the cursor ray.
    fn anchor_under(&self, x: f64, y: f64) -> Option<Vec3d> {
        if let Some(hit) = self.terrain_under(x, y) {
            return Some(hit);
        }
        let pose = pose_of(&self.camera);
        let r = ray_through(pose.heading_deg, pose.pitch_deg, &self.lens(), x, y);
        let plane = self.centre_target().map(|t| t[1]).unwrap_or_else(|| {
            f64::from(self.ground_at(self.camera.position.x, self.camera.position.z))
        });
        ray_plane(pose.eye, r, plane)
    }

    /// The gestures in force: the Map's in the US-37 choice view of the
    /// Trail · Réaliste.
    pub(super) fn gesture_mode(&self) -> CameraMode {
        if self.mode == CameraMode::Trail && self.dest_choosing() {
            CameraMode::Map
        } else {
            self.mode
        }
    }

    /// Stops inertia, the wheel glide, the compass and an interruptible
    /// flight: the user took the camera back.
    pub(super) fn stop_motion(&mut self) {
        self.map.pan_throw = None;
        self.map.orbit_throw = None;
        self.map.zoom.clear();
        self.map.compass = None;
        self.cancel_flight();
    }

    /// Cancels a summit or double-click flight: the camera stays where it
    /// is. Mode changes are not interruptible.
    pub(super) fn cancel_flight(&mut self) {
        let Some(flight) = self.flight.as_mut() else {
            return;
        };
        if !matches!(flight.kind, FlightKind::Summit | FlightKind::Goto) {
            return;
        }
        flight.clock.cancel();
        if flight.kind == FlightKind::Summit {
            super::set_fly_state("idle");
        }
        self.flight = None;
    }

    /// `+` / `−` in Map mode: zoom toward the terrain under the cursor, or
    /// the centre of the screen.
    pub(super) fn key_zoom(&mut self, amount: f64) {
        self.stop_motion();
        let focus = photos::pointer()
            .and_then(|(x, y)| self.terrain_under(f64::from(x), f64::from(y)))
            .or_else(|| self.centre_target());
        if let Some(focus) = focus {
            self.map.zoom_focus = Some(self.in_extent(focus));
            self.map.zoom.add(amount);
        }
    }

    /// Pointer down on the canvas: choose the gesture.
    pub(super) fn drag_begin(&mut self, button: i16, shift: bool, x: f64, y: f64) {
        self.map.press_inertia = self.map.pan_throw.is_some() || self.map.orbit_throw.is_some();
        self.stop_motion();
        self.map.tracker.clear();
        let rotate = button == 2 || (button == 0 && shift);
        self.map.gesture = match self.gesture_mode() {
            CameraMode::Map if rotate => {
                let under = self.terrain_under(x, y).map(|p| self.in_extent(p));
                let pose = pose_of(&self.camera);
                match orbit_press_pivot(&pose, &self.lens(), x, y, under, self.centre_target()) {
                    Some((pivot, fixed_px)) => Gesture::Orbit {
                        pivot,
                        fixed_px,
                        turned: (0.0, 0.0),
                    },
                    None => Gesture::None,
                }
            }
            CameraMode::Map if button == 0 => match self.anchor_under(x, y) {
                Some(grab) => Gesture::Pan { grab },
                None => Gesture::None,
            },
            CameraMode::Flight if rotate => Gesture::Strafe,
            CameraMode::Flight | CameraMode::Ground | CameraMode::Trail if button == 0 => {
                Gesture::Look
            }
            _ => Gesture::None,
        };
    }

    /// Pointer move while a button is held. `time_s` is the event's own
    /// timestamp: a busy main thread delivers moves in bursts, and timing
    /// them on arrival would lose the throw.
    pub(super) fn drag_move(&mut self, x: f64, y: f64, dx: f64, dy: f64, time_s: f64) {
        if self
            .flight
            .is_some_and(|flight| flight.kind == FlightKind::Mode)
        {
            return;
        }
        match self.map.gesture {
            Gesture::None => {}
            Gesture::Look => self.look(
                dx as f32 * LOOK_YAW_DEG_PER_PX,
                dy as f32 * LOOK_PITCH_DEG_PER_PX,
            ),
            Gesture::Strafe => {
                let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
                let clearance = (self.camera.position.y - ground).max(1.0);
                let metres_per_px = (clearance * 0.0015).clamp(0.3, 30.0);
                let h = self.camera.heading_deg.to_radians();
                let right = Vec3::new(h.cos(), 0.0, -h.sin());
                // The scene follows the mouse: the camera goes the other way.
                self.camera.position -= right * dx as f32 * metres_per_px;
                self.camera.position.y += dy as f32 * metres_per_px;
            }
            Gesture::Pan { grab } => {
                let pose = pose_of(&self.camera);
                if let Some(moved) = pan_to(&pose, &self.lens(), grab, x, y) {
                    // Clearance only: the grabbed point may recede behind a
                    // ridge, that is no reason to lift the camera. The target
                    // (centre of the screen) is the first terrain hit, so it
                    // is always in sight.
                    let fixed = self.map_limits(&moved);
                    self.set_pose(&fixed);
                    self.map.tracker.push(time_s, fixed.eye);
                }
            }
            Gesture::Orbit {
                pivot,
                fixed_px,
                turned,
            } => {
                let (dh, dp) = orbit_angles(dx, dy);
                let pose = pose_of(&self.camera);
                let lens = self.lens();
                let max = self.max_pitch();
                // Once the cursor ray goes above the horizon, the pivot keeps
                // its pixel for the rest of the drag: no slide, no jump back.
                let at = match fixed_px {
                    Some(at) => Some(at),
                    None => orbit_pixel(&pose, &lens, pivot, x, y, dh, dp, max),
                };
                let Some((cx, cy)) = at else {
                    return;
                };
                let fixed_px = fixed_px.or(((cx, cy) != (x, y)).then_some((cx, cy)));
                // The step stops at the eye box, so the end-of-frame clamp
                // never moves the eye sideways and the pivot keeps its pixel.
                let next = orbit_in_extent(
                    &pose,
                    &lens,
                    pivot,
                    cx,
                    cy,
                    dh,
                    dp,
                    max,
                    &self.bounds,
                    self.sampler(),
                );
                self.set_pose(&next);
                let turned = (turned.0 + dh, turned.1 + dp);
                self.map.gesture = Gesture::Orbit {
                    pivot,
                    fixed_px,
                    turned,
                };
                self.map.tracker.push(time_s, [turned.0, turned.1, 0.0]);
            }
        }
    }

    /// Pointer released: throw the last motion as inertia.
    pub(super) fn drag_end(&mut self, x: f64, y: f64, time_s: f64) {
        let now = time_s;
        match self.map.gesture {
            Gesture::Pan { grab } => {
                let v = self.map.tracker.velocity(now);
                let mut v = [v[0], 0.0, v[2]];
                let speed = (v[0] * v[0] + v[2] * v[2]).sqrt();
                let cap = MAX_PAN_THROW * distance(v3(self.camera.position), grab);
                if speed > cap && speed > 0.0 {
                    v = [v[0] * cap / speed, 0.0, v[2] * cap / speed];
                }
                if speed > 1.0 {
                    self.map.pan_throw = Some(Inertia::new(v));
                }
            }
            Gesture::Orbit {
                pivot, fixed_px, ..
            } => {
                let v = self.map.tracker.velocity(now);
                let clamp = |a: f64| a.clamp(-MAX_ORBIT_THROW_DEG_S, MAX_ORBIT_THROW_DEG_S);
                let v = [clamp(v[0]), clamp(v[1]), 0.0];
                if v[0].abs() + v[1].abs() > 2.0 {
                    let at = fixed_px.unwrap_or((x, y));
                    self.map.orbit_throw = Some((Inertia::new(v), pivot, at));
                }
            }
            _ => {}
        }
        self.map.gesture = Gesture::None;
        self.map.tracker.clear();
    }

    /// Wheel on the canvas. Map: zoom toward the point under the cursor.
    /// Flight: forward or back, as before (deltas normalised to pixels).
    pub(super) fn wheel_event(&mut self, event: &WheelEvent) {
        let page = f64::from(self.canvas.client_height().max(1));
        self.cancel_flight();
        match self.gesture_mode() {
            CameraMode::Map => {
                self.map.compass = None;
                self.map.pan_throw = None;
                self.map.orbit_throw = None;
                let amount =
                    wheel_zoom_amount(event.delta_y(), event.delta_mode(), event.ctrl_key(), page);
                if amount == 0.0 {
                    return;
                }
                let (x, y) = (f64::from(event.client_x()), f64::from(event.client_y()));
                let focus = self.anchor_under(x, y).or_else(|| self.centre_target());
                if let Some(focus) = focus {
                    self.map.zoom_focus = Some(self.in_extent(focus));
                    self.map.zoom.add(amount);
                }
            }
            CameraMode::Flight => {
                let px = match event.delta_mode() {
                    0 => event.delta_y(),
                    1 => event.delta_y() * pyren3d_terrain::WHEEL_LINE_PX,
                    _ => event.delta_y() * page,
                }
                .clamp(
                    -pyren3d_terrain::WHEEL_MAX_PX,
                    pyren3d_terrain::WHEEL_MAX_PX,
                );
                self.wheel += px as f32;
            }
            CameraMode::Ground => {}
            CameraMode::Trail => self.trail_wheel(event.delta_y()),
        }
    }

    /// Double-click: fly to the terrain point (Map and Flight).
    pub(super) fn double_click(&mut self, x: f64, y: f64) {
        // US-37: the choice view keeps the Trail's rule (no flight).
        if self.mode == CameraMode::Trail && self.dest_choosing() {
            crate::trail_mode::show_pill(
                pyren3d_terrain::trail_mode::keys::UNAVAILABLE_MESSAGE,
                3.0,
                false,
                super::now_ms() / 1_000.0,
            );
            return;
        }
        if self.is_placing() || matches!(self.mode, CameraMode::Ground | CameraMode::Trail) {
            return;
        }
        let Some(point) = self.terrain_under(x, y) else {
            return;
        };
        self.stop_motion();
        let pose = pose_of(&self.camera);
        let to = match self.mode {
            CameraMode::Map => goto_on_terrain(&pose, point, self.sampler()),
            _ => {
                // Flight: turn toward the point and close half the distance.
                let (heading, pitch) = aim(pose.eye, point);
                let aimed = MapPose {
                    heading_deg: heading,
                    pitch_deg: pitch.clamp(-85.0, 80.0),
                    ..pose
                };
                goto_pose(&aimed, point)
            }
        };
        let to = constrain(&to, Some(point), self.sampler());
        // Map: the flight ends within the margin of the tiles, under the cap.
        let to = match self.mode {
            CameraMode::Map => self.map_limits(&to),
            _ => to,
        };
        let duration = if reduced_motion() {
            GOTO_REDUCED_S
        } else {
            goto_duration_s(distance(pose.eye, point))
        };
        self.flight = Some(SummitFlight {
            from: self.camera,
            to: Camera {
                position: to_vec3(to.eye),
                heading_deg: to.heading_deg as f32,
                pitch_deg: to.pitch_deg as f32,
                fov_y_deg: self.camera.fov_y_deg,
            },
            clock: GotoFlight::new(duration),
            kind: FlightKind::Goto,
            focus: Some(point),
        });
    }

    /// Compass click or N: back to north, around the target in Map, in
    /// place in flight and on foot.
    fn start_compass(&mut self) {
        if self.mode == CameraMode::Trail {
            self.trail_north();
            return;
        }
        if self
            .flight
            .is_some_and(|flight| flight.kind == FlightKind::Mode)
        {
            return;
        }
        let keep = self.map.zoom.active();
        self.stop_motion();
        if keep {
            // Not worth losing the zoom focus; just let it go.
            self.map.zoom.clear();
        }
        let target = match self.mode {
            CameraMode::Map => self.centre_target(),
            _ => None,
        };
        self.map.compass = Some(Compass {
            start: pose_of(&self.camera),
            target,
            elapsed: 0.0,
        });
    }

    fn advance_compass(&mut self, dt: f64) {
        let Some(mut compass) = self.map.compass else {
            return;
        };
        compass.elapsed += dt;
        let duration = if reduced_motion() {
            COMPASS_REDUCED_S
        } else {
            COMPASS_S
        };
        let t = (compass.elapsed / duration).min(1.0);
        let eased = ease_out_cubic(t);
        match compass.target {
            Some(target) if self.mode == CameraMode::Map => {
                // Same target, tilt and altitude: only the 5 m clearance and
                // the 8 000 m ceiling are enforced on the way.
                let pose = north_pose(&compass.start, target, eased);
                let pose = constrain(&pose, None, self.sampler());
                self.set_pose(&pose);
            }
            _ => {
                let start = compass.start.heading_deg;
                let heading = start + pyren3d_terrain::shortest_arc(start, 0.0) * eased;
                self.camera.heading_deg = heading.rem_euclid(360.0) as f32;
            }
        }
        self.map.compass = (t < 1.0).then_some(compass);
    }

    /// One frame of Map mode: keys, inertia, wheel glide, compass, limits.
    pub(super) fn map_frame(&mut self, dt: f32) {
        let dt = f64::from(dt);
        if self.keys.contains("KeyH") {
            self.stop_motion();
            self.camera = self.home;
            self.camera.pitch_deg = map_entry_pitch(self.camera.pitch_deg);
        }
        // Shift + arrows turn and tilt around the centre target; without
        // Shift the arrows pan like ZQSD.
        let shift = self.keys.contains("ShiftLeft") || self.keys.contains("ShiftRight");
        let pan_codes = self.keys.iter().map(String::as_str).filter(|code| {
            !(shift && matches!(*code, "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight"))
        });
        let keys = WalkKeys::from_codes(pan_codes);
        if shift {
            let (dh, dp) = key_orbit(
                self.keys.contains("ArrowLeft"),
                self.keys.contains("ArrowRight"),
                self.keys.contains("ArrowUp"),
                self.keys.contains("ArrowDown"),
                dt,
            );
            if dh != 0.0 || dp != 0.0 {
                if let Some(target) = self.centre_target() {
                    let lens = self.lens();
                    let next = orbit_on_terrain(
                        &pose_of(&self.camera),
                        &lens,
                        target,
                        lens.width * 0.5,
                        lens.height * 0.5,
                        dh,
                        dp,
                        self.max_pitch(),
                        self.sampler(),
                    );
                    self.set_pose(&next);
                }
            }
        }
        let (right, ahead) = keys.axes();
        if right != 0.0 || ahead != 0.0 {
            let eye = v3(self.camera.position);
            let reach = self
                .centre_target()
                .map(|t| distance(eye, t))
                .unwrap_or_else(|| {
                    f64::from(
                        self.camera.position.y
                            - self.ground_at(self.camera.position.x, self.camera.position.z),
                    )
                    .max(100.0)
                        * 3.0
                });
            let (dx, dz) = key_pan(
                f64::from(self.camera.heading_deg),
                f64::from(right),
                f64::from(ahead),
                reach,
                keys.run,
                dt,
            );
            self.camera.position.x += dx as f32;
            self.camera.position.z += dz as f32;
        }
        if let Some(inertia) = self.map.pan_throw.as_mut() {
            match inertia.step(dt) {
                Some(step) => {
                    self.camera.position.x += step[0] as f32;
                    self.camera.position.z += step[2] as f32;
                }
                None => self.map.pan_throw = None,
            }
        }
        if let Some((mut inertia, pivot, at)) = self.map.orbit_throw {
            match inertia.step(dt) {
                Some(step) => {
                    let pose = pose_of(&self.camera);
                    let next = orbit_in_extent(
                        &pose,
                        &self.lens(),
                        pivot,
                        at.0,
                        at.1,
                        step[0],
                        step[1],
                        self.max_pitch(),
                        &self.bounds,
                        self.sampler(),
                    );
                    self.set_pose(&next);
                    self.map.orbit_throw = Some((inertia, pivot, at));
                }
                None => self.map.orbit_throw = None,
            }
        }
        if self.map.zoom.active() {
            let amount = self.map.zoom.step(dt);
            if let Some(focus) = self.map.zoom_focus {
                let pose = zoom_about(&pose_of(&self.camera), focus, amount);
                let pose = constrain(&pose, Some(focus), self.sampler());
                self.set_pose(&pose);
            }
        }
        self.advance_compass(dt);
        // Whatever moved the camera, it ends above the ground and near the
        // tiles, looking below the horizon and no flatter than the cap.
        let pose = self.map_limits(&pose_of(&self.camera));
        self.set_pose(&pose);
        self.wheel = 0.0;
    }

    /// Terrain constraint on a flight step (summit, double-click, mode
    /// change): 5 m clearance, ridge check toward `focus`, 8 000 m ceiling;
    /// in Map mode also the tilt limits and the grazing cap (the eye is
    /// not moved sideways mid-flight: the flight's end is already in range).
    pub(super) fn constrain_map_step(&mut self, focus: Option<Vec3d>, map_pitch: bool) {
        let mut pose = pose_of(&self.camera);
        if map_pitch {
            pose.pitch_deg = clamp_map_pitch(pose.pitch_deg);
        }
        let mut pose = constrain(&pose, focus, self.sampler());
        if map_pitch {
            pose = self.capped(&pose);
        }
        self.set_pose(&pose);
    }

    /// Per frame: compass requests, the needle.
    pub(super) fn nav_frame(&mut self) {
        if COMPASS_REQUEST.with(Cell::take) {
            self.start_compass();
        }
        let heading = self.camera.heading_deg.rem_euclid(360.0);
        if self
            .map
            .needle_deg
            .is_none_or(|shown| (shown - heading).abs() > 0.05)
        {
            self.map.needle_deg = Some(heading);
            if let Some(rose) = element("compass-rose") {
                let _ = rose.set_attribute("transform", &format!("rotate({:.2} 22 22)", -heading));
            }
            if let Some(button) = element("compass") {
                let _ = button.set_attribute(
                    "title",
                    &format!("Cap {:.0}° · revenir au nord (N)", heading.round() % 360.0),
                );
            }
        }
    }
}

fn element(id: &str) -> Option<Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

/// `prefers-reduced-motion: reduce`.
pub(super) fn reduced_motion() -> bool {
    web_sys::window()
        .and_then(|window| {
            window
                .match_media("(prefers-reduced-motion: reduce)")
                .ok()
                .flatten()
        })
        .is_some_and(|query| query.matches())
}

/// N, or a click on the compass.
pub(super) fn request_compass() {
    COMPASS_REQUEST.with(|cell| cell.set(true));
}

/// The compass, the « ? » button and the help overlay.
pub(super) fn wire(document: &Document) {
    if let Some(compass) = document.get_element_by_id("compass") {
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            event.prevent_default();
            request_compass();
            blur_after_mouse(&event);
        });
        let _ = compass.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
    if let Some(open) = document.get_element_by_id("help-open") {
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            event.prevent_default();
            if help_open() {
                close_help();
            } else {
                open_help();
            }
        });
        let _ = open.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
    if let Some(help) = document.get_element_by_id("help") {
        // The × button, or a click on the backdrop outside the card.
        let click = Closure::<dyn FnMut(MouseEvent)>::new(|event: MouseEvent| {
            let Some(target) = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
            else {
                return;
            };
            let close = target.id() == "help"
                || target
                    .closest("[data-action=\"close-help\"]")
                    .ok()
                    .flatten()
                    .is_some();
            if close {
                event.prevent_default();
                close_help();
            }
        });
        let _ = help.add_event_listener_with_callback("click", click.as_ref().unchecked_ref());
        click.forget();
    }
}

fn blur_after_mouse(event: &MouseEvent) {
    if event.detail() > 0 {
        if let Some(html) = event
            .current_target()
            .and_then(|target| target.dyn_into::<HtmlElement>().ok())
        {
            let _ = html.blur();
        }
    }
}

pub(super) fn help_open() -> bool {
    element("help").is_some_and(|el| !el.has_attribute("hidden"))
}

pub(super) fn open_help() {
    let Some(help) = element("help") else {
        return;
    };
    let _ = help.remove_attribute("hidden");
    if let Some(button) = element("help-open") {
        let _ = button.set_attribute("aria-expanded", "true");
    }
    if let Some(close) = element("help-close").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = close.focus();
    }
}

pub(super) fn close_help() {
    let Some(help) = element("help") else {
        return;
    };
    let _ = help.set_attribute("hidden", "");
    if let Some(button) = element("help-open") {
        let _ = button.set_attribute("aria-expanded", "false");
        if let Some(html) = button.dyn_ref::<HtmlElement>() {
            let _ = html.focus();
            let _ = html.blur();
        }
    }
}

/// First visit: the help opens once, remembered in `localStorage`.
pub(super) fn show_help_first_visit() {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    if storage.get_item(HELP_SEEN_KEY).ok().flatten().is_some() {
        return;
    }
    let _ = storage.set_item(HELP_SEEN_KEY, "1");
    open_help();
}

/// The pointer is on the compass, the « ? » button or the help overlay.
pub(super) fn pointer_on_nav_ui(event: &PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| el.closest("#nav-tools, #help").ok().flatten().is_some())
}
