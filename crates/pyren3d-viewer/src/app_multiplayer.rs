//! « Multijoueur simple » (US-24) in the frame loop: joining and leaving
//! the channel, what this tab broadcasts, the other players (interpolated,
//! with their bodies, markers and names), the « En ligne » panel, the
//! flight to a player and `pyren3dMultiplayerInfo`.
//!
//! Child module of `app`. Every decision is `pyren3d_terrain::multiplayer`;
//! the page side is `crate::multiplayer`, the transport `multiplayer.js`.
//! A hidden tab has no animation frames: a 1 s timer runs the network part
//! ([`App::mp_tick`]) while `document.hidden` or when no frame came for a
//! second.

#[path = "app_multiplayer/duo.rs"]
mod duo;
#[path = "app_multiplayer/hiker.rs"]
mod hiker;
use pyren3d_terrain::multiplayer::duo::{proposal, Duo, Kind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use glam::{Mat4, Vec3};
use pyren3d_terrain::multiplayer::emit::{Context, Emitter, LocalSample};
use pyren3d_terrain::multiplayer::packet::{self, encode, read_presence_state};
use pyren3d_terrain::multiplayer::regulator::{
    events_per_s, Admission, PresenceBudget, RateMeter, Regulator,
};
use pyren3d_terrain::multiplayer::roster::{order, Received, Roster, State};
use pyren3d_terrain::multiplayer::spec::{
    FAST_REPLAY_MPS, FIRST_RUN_PILL_S, HIT_PX, MAX_BROADCASTERS, PALETTE,
};
use pyren3d_terrain::multiplayer::ui::{
    dark_colour, distance_text, net_text, panel_markup, pill_text, state_label, NetLine, PanelView,
    Pill, RowView, FIRST_RUN_TEXT,
};
use pyren3d_terrain::multiplayer::view::{
    flight_framing, fly_duration_s, label_text, map_framing, marker_rule, select_bodies,
    stack_labels, BodyInput, BodyLod, LabelBox, LocalView, LodFade, Stacked, TRAIL_UNAVAILABLE,
};
use pyren3d_terrain::multiplayer::{connection, first_name, PlayMode, Role};
use pyren3d_terrain::trail_mode::anim::{target_weights, WeightBlender};
use pyren3d_terrain::{
    centred_on_terrain, constrain, distance, ground_height, hex_to_linear_rgba, occluded_by_ridge,
    CameraMode, GotoFlight, MapPose, Vec3d,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::Element;

use super::{now_ms, App, Camera, FlightKind, SummitFlight};
use crate::multiplayer::{self as page, MarkerView, MpAction};
use crate::others_gpu::Impostor;
use crate::project::project_css;
use crate::runner_gpu::{RunnerUniform, MAX_JOINTS, OTHER_SLOTS};

/// Height of the marker above a player on the ground, m.
const HEAD_M: f32 = 2.1;
/// Opacity of the shadow of another player's LOD0 body.
const SHADOW_OPACITY: f32 = 0.42;
/// Label height for the overlap test, CSS px.
const LABEL_H: f64 = 18.0;

/// What this tab asked the transport for.
#[derive(Clone, Debug, PartialEq)]
struct Request {
    role: Role,
    /// DEV ONLY `?mp=local`, with `mp_as`.
    local: Option<Option<String>>,
}

/// Animation and LOD of another player's body.
#[derive(Default)]
struct BodyAnim {
    lod: BodyLod,
    fade: LodFade,
    blender: WeightBlender,
    phases: [f32; 4],
    swim: pyren3d_terrain::trail_mode::skeleton::Swim,
}

/// A flight toward a player, its target updated as the player moves.
#[derive(Clone)]
struct PlayerFlight {
    id: String,
    /// Map: the orbit distance kept; flight: `None`.
    orbit: Option<f64>,
    /// Heading and tilt at the start (kept in Map).
    start: MapPose,
}

pub(super) struct MpState {
    roster: Roster,
    regulator: Regulator,
    admission: Admission,
    budget: PresenceBudget,
    emitter: Emitter,
    sent: RateMeter,
    received: RateMeter,
    request: Option<Request>,
    subscribed: bool,
    ever_subscribed: bool,
    status: String,
    identity_known: bool,
    tracked: bool,
    /// Last `track` (first one or heartbeat), this tab's clock.
    last_track_ms: f64,
    track_due: Option<f64>,
    t0_unix_ms: f64,
    invisible: bool,
    open: bool,
    selected: Option<String>,
    duo: Option<Duo>,
    next_invite: f64,
    bodies: HashMap<String, BodyAnim>,
    pub(super) lamps: Vec<crate::adventure_headlamps::Lamp>,
    markers: Vec<(String, Element)>,
    flight: Option<PlayerFlight>,
    fly_after_mode: Option<String>,
    traces_open: bool,
    last_frame_ms: f64,
    hz: f64,
    rows_json: Vec<serde_json::Value>,
    impostors: usize,
    meshes: usize,
    /// Read once: a touch-only device, and the DEV ONLY `?mp=local`.
    touch: bool,
    dev_local: Option<Option<String>>,
}

impl MpState {
    pub fn new() -> Self {
        // Read before any connection: no visible instant on load.
        let invisible = page::stored_invisible();
        page::js_set_invisible(invisible);
        Self {
            roster: Roster::new(),
            regulator: Regulator::default(),
            admission: Admission::default(),
            budget: PresenceBudget::default(),
            emitter: Emitter::new(),
            sent: RateMeter::default(),
            received: RateMeter::default(),
            request: None,
            subscribed: false,
            ever_subscribed: false,
            status: String::new(),
            identity_known: false,
            tracked: false,
            last_track_ms: 0.0,
            track_due: None,
            t0_unix_ms: 0.0,
            invisible,
            open: false,
            selected: None,
            duo: None,
            next_invite: 0.,
            bodies: HashMap::new(),
            lamps: Vec::new(),
            markers: Vec::new(),
            flight: None,
            fly_after_mode: None,
            traces_open: false,
            last_frame_ms: 0.0,
            hz: 5.0,
            rows_json: Vec::new(),
            impostors: 0,
            meshes: 0,
            touch: page::touch_only(),
            dev_local: page::dev_local(),
        }
    }

    fn me_id(&self) -> Option<String> {
        self.roster.me.as_ref().map(|m| m.id.clone())
    }

    /// This tab sends positions now.
    fn broadcasting(&self) -> bool {
        self.subscribed && self.identity_known && !self.invisible && self.admission.admitted()
    }
}

/// Runs the network part once a second while the tab is hidden or the
/// frames stalled (no animation frames then): pause packet, presence,
/// expiry, and the page's requests.
pub(super) fn install_background(state: &Rc<RefCell<App>>) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let app = state.clone();
    let tick = Closure::<dyn FnMut()>::new(move || {
        if let Ok(mut app) = app.try_borrow_mut() {
            let now = now_ms();
            if page::page_hidden() || now - app.mp.last_frame_ms > 1_000.0 {
                app.mp_actions(now);
                app.mp_tick(now);
            }
        }
    });
    let _ = window.set_interval_with_callback_and_timeout_and_arguments_0(
        tick.as_ref().unchecked_ref(),
        1_000,
    );
    tick.forget();
    // The pause packet as soon as the tab is hidden.
    let app = state.clone();
    let visibility = Closure::<dyn FnMut()>::new(move || {
        if let Ok(mut app) = app.try_borrow_mut() {
            app.mp_tick(now_ms());
        }
    });
    if let Some(document) = window.document() {
        let _ = document.add_event_listener_with_callback(
            "visibilitychange",
            visibility.as_ref().unchecked_ref(),
        );
    }
    visibility.forget();
}

fn unix_ms() -> f64 {
    js_sys::Date::now()
}

fn v3(p: Vec3) -> Vec3d {
    [f64::from(p.x), f64::from(p.y), f64::from(p.z)]
}

impl App {
    fn mp_swimming(&self, mode: PlayMode, x: f64, y: f64) -> bool {
        mode == PlayMode::TrailFree
            && self
                .trail_state
                .areas
                .as_ref()
                .is_some_and(|a| a.in_water(x, y))
    }

    fn mp_ground(&self, x: f64, y: f64) -> f64 {
        ground_height(&self.layout, &self.heights, x, y)
            .map_or(f64::from(self.elevation_min), f64::from)
    }

    // Visual contact only, for the two nearby adventure meshes. Boots,
    // backpack and tools must all rest on the same displayed surface.
    pub(super) fn mp_footing(&self, x: f32, z: f32, fallback: f32) -> f32 {
        let at = glam::vec2(x, z);
        let terrain = self
            .relief
            .contact_height(at)
            .or_else(|| self.trail_surface(x.into(), z.into()))
            .unwrap_or(fallback);
        let paved = self
            .gpu
            .as_ref()
            .and_then(|gpu| gpu.buildings.pavement())
            .and_then(|p| p.height(at))
            .map_or(terrain, |h| h.max(terrain));
        self.refuge_state
            .surface(super::app_refuges::sites(self.gpu.as_ref()), x, z, paved)
    }

    /// The local position as broadcast, per mode (no height).
    fn mp_local_sample(&self) -> LocalSample {
        let cam = self.camera.position;
        let heading = f64::from(self.camera.heading_deg);
        let (x, y, heading, mode, replay_step) = match self.mode {
            CameraMode::Map => {
                let target = self.centre_target();
                let (x, y) = target.map_or((f64::from(cam.x), f64::from(cam.z)), |t| (t[0], t[2]));
                (x, y, heading, PlayMode::Map, 0)
            }
            CameraMode::Flight => (
                f64::from(cam.x),
                f64::from(cam.z),
                heading,
                PlayMode::Flight,
                0,
            ),
            CameraMode::Ground => {
                let (x, y) = self.walker.unwrap_or((f64::from(cam.x), f64::from(cam.z)));
                (x, y, heading, PlayMode::Ground, 0)
            }
            CameraMode::Trail => {
                let (x, y, h, replay) = self.trail_broadcast();
                match replay {
                    Some(step) => (x, y, h, PlayMode::TrailReplay, step),
                    // US-32: beyond ×1 one last packet « autoplay », then
                    // none (the emitter), Presence kept (PO 32.2).
                    None if self.trail_simulation_fast() => (x, y, h, PlayMode::TrailAutoplay, 0),
                    None => (x, y, h, PlayMode::TrailFree, 0),
                }
            }
        };
        LocalSample {
            x,
            y,
            heading_deg: heading.rem_euclid(360.0),
            mode,
            replay_step,
        }
    }

    fn mp_desired(&self) -> Option<Request> {
        if self.trail.adventure.is_some()
            || self.canvas.has_attribute("data-home")
            || !page::available()
        {
            return None;
        }
        let local = self.mp.dev_local.clone();
        let signed_in = match &local {
            Some(name) => name.is_some(),
            None => crate::account::signed_in(),
        };
        let role = connection(self.mp.touch, signed_in)?;
        Some(Request { role, local })
    }

    fn mp_disconnect(&mut self, now: f64) {
        let leave = self
            .mp
            .me_id()
            .filter(|_| self.mp.broadcasting())
            .map(|id| encode(&self.mp.emitter.leave(&id, now)));
        if self.mp.tracked {
            self.mp.budget.record(now);
        }
        page::js_set_leave(None);
        page::js_disconnect(leave.as_deref());
        let mp = &mut self.mp;
        mp.subscribed = false;
        mp.identity_known = false;
        mp.tracked = false;
        mp.track_due = None;
        mp.duo = None;
        mp.selected = None;
        mp.roster.clear();
        mp.roster.me = None;
        mp.admission.reset();
        mp.emitter.reset();
        mp.bodies.clear();
        mp.status.clear();
    }

    /// The network part: connection, transport events, Presence, what to
    /// send, expiry. Runs every frame, and once a second while hidden.
    pub(super) fn mp_tick(&mut self, now: f64) {
        let desired = self.mp_desired();
        if desired != self.mp.request {
            if self.mp.request.is_some() {
                self.mp_disconnect(now);
            }
            if let Some(request) = &desired {
                page::js_set_invisible(self.mp.invisible);
                let config = serde_json::json!({
                    "transport": if request.local.is_some() { "local" } else { "supabase" },
                    "role": request.role.key(),
                    "as": request.local.clone().flatten(),
                });
                page::js_join(&config.to_string());
                self.mp.t0_unix_ms = unix_ms();
                self.mp.status = "CONNECTING".into();
            }
            self.mp.request = desired;
        }
        for json in page::take_events() {
            self.mp_event(&json, now);
        }
        let mp = &mut self.mp;
        let hidden = page::page_hidden();
        if mp.subscribed && !page::navigator_online() && mp.roster.offline_since.is_none() {
            mp.roster.set_offline(Some(now));
        }
        // Presence: track once allowed (4 calls per 30 s).
        if let Some(due) = mp.track_due {
            let allowed = mp.budget.next_allowed(now).max(due);
            if now >= allowed && mp.subscribed && !mp.invisible && mp.identity_known {
                if let Some(me) = mp.roster.me.as_ref().filter(|m| m.role == Role::Account) {
                    let prenom = me.prenom.clone().unwrap_or_else(|| "Compte".into());
                    if page::js_track(&packet::presence_payload(&prenom, mp.t0_unix_ms)) {
                        mp.budget.record(now);
                        mp.tracked = true;
                        mp.last_track_ms = now;
                    }
                }
                mp.track_due = None;
            }
        }
        // Presence heartbeat: a still account sends no position; the same
        // `{ v: 1, prenom, t0 }` every 20 s keeps it present (2 per 30 s
        // at most, room left for the Invisible toggle).
        if mp.tracked
            && mp.subscribed
            && !mp.invisible
            && mp.budget.heartbeat(mp.last_track_ms, now)
        {
            if let Some(me) = mp.roster.me.as_ref().filter(|m| m.role == Role::Account) {
                let prenom = me.prenom.clone().unwrap_or_else(|| "Compte".into());
                page::js_track(&packet::presence_payload(&prenom, mp.t0_unix_ms));
            }
            mp.last_track_ms = now;
        }
        let others = mp.roster.active_broadcasters(now);
        if mp.subscribed && mp.identity_known && !mp.invisible {
            mp.admission.update(others);
        }
        let n = (others + usize::from(mp.broadcasting())).clamp(1, MAX_BROADCASTERS);
        mp.hz = mp.regulator.hz(n, now);
        if self.mp.broadcasting() {
            let sample = self.mp_local_sample();
            let mp = &mut self.mp;
            let ctx = Context {
                now_ms: now,
                period_ms: 1_000.0 / mp.hz,
                hidden,
                role: Role::Account,
            };
            let id = mp.me_id().unwrap_or_default();
            if let Some(packet) = mp.emitter.decide(&id, &sample, &ctx) {
                if page::js_send(&encode(&packet)) {
                    mp.sent.record(now);
                }
                page::js_set_leave(Some(&encode(&mp.emitter.leave_preview(&id, now))));
            }
        }
        self.mp.roster.expire(now);
        // Adventure prunes its own bodies in mp_bodies. Its hikers, peers
        // and ghosts are absent from this roster. Pruning them here would
        // restart their walk cycle and mesh fade on every frame.
        if self.trail.adventure.is_some() {
            return;
        }
        let ids: Vec<String> = self
            .mp
            .roster
            .players
            .iter()
            .map(|p| p.id.clone())
            .collect();
        // The background heartbeat also runs during a broadcast. Its roster
        // does not contain race bibs. Dropping those resets their pose and
        // starts the 300 ms mesh fade again every second.
        let broadcasting = self.race.is_some();
        self.mp
            .bodies
            .retain(|id, _| (broadcasting && id.starts_with("race-")) || ids.contains(id));
    }

    fn mp_event(&mut self, json: &str, now: f64) {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        let mp = &mut self.mp;
        match value.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "identity" => {
                let requested = mp.request.as_ref().map(|r| r.role);
                match value.get("sub").and_then(|s| s.as_str()) {
                    Some(sub) if requested == Some(Role::Account) && packet::valid_id(sub) => {
                        let email = value.get("email").and_then(|e| e.as_str()).unwrap_or("");
                        let meta = value.get("meta").cloned().unwrap_or_default();
                        let prenom = first_name(&meta, email).or_else(|| Some("Compte".into()));
                        mp.roster.set_me(sub, Role::Account, prenom);
                    }
                    _ => return,
                }
                mp.identity_known = true;
            }
            "status" => {
                let status = value
                    .get("status")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string();
                match status.as_str() {
                    "SUBSCRIBED" => {
                        mp.subscribed = true;
                        mp.ever_subscribed = true;
                        mp.roster.set_offline(None);
                        mp.emitter.force();
                        // At the reconnection too: `track` if visible.
                        if !mp.invisible {
                            mp.track_due = Some(now);
                        }
                        if !mp.invisible && !page::first_run_seen() {
                            page::mark_first_run_seen();
                            crate::trail_mode::show_pill(
                                FIRST_RUN_TEXT,
                                FIRST_RUN_PILL_S,
                                false,
                                now / 1_000.0,
                            );
                        }
                        mp.status = status;
                    }
                    "SEND_ERROR" => {}
                    _ => {
                        if mp.subscribed {
                            mp.roster.set_offline(Some(now));
                        }
                        mp.subscribed = false;
                        mp.tracked = false;
                        mp.status = status;
                    }
                }
            }
            "duo" => {
                if let Some(payload) = value["payload"].as_str() {
                    self.receive_duo(payload, now);
                }
            }
            "rate" => mp.regulator.rate_error(now),
            "presence" => {
                let state = value
                    .get("state")
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let joined = mp.roster.presence_sync(&read_presence_state(&state), now);
                if !joined.is_empty() {
                    mp.emitter.force();
                }
            }
            "p" => {
                if let Some(payload) = value.get("payload").and_then(|p| p.as_str()) {
                    mp.received.record(now);
                    if let Received::New(_) = mp.roster.packet(payload, now) {
                        mp.emitter.force();
                    }
                }
            }
            _ => {}
        }
    }

    fn mp_set_invisible(&mut self, on: bool, now: f64) {
        if on == self.mp.invisible {
            return;
        }
        if on {
            self.mp.end_duo(now, true, "");
            // Immediate and first: the leave packet, then `untrack`.
            if let Some(id) = self.mp.me_id().filter(|_| self.mp.broadcasting()) {
                page::js_send(&encode(&self.mp.emitter.leave(&id, now)));
            }
            if self.mp.tracked {
                page::js_untrack();
                self.mp.budget.record(now);
                self.mp.tracked = false;
            }
            self.mp.track_due = None;
            self.mp.invisible = true;
            self.mp.admission.reset();
            page::js_set_leave(None);
            page::js_set_invisible(true);
        } else {
            self.mp.invisible = false;
            page::js_set_invisible(false);
            self.mp.emitter.reset();
            if self.mp.subscribed {
                self.mp.track_due = Some(now);
            }
        }
        page::store_invisible(on);
    }

    fn mp_actions(&mut self, now: f64) {
        for action in page::take_actions() {
            match action {
                MpAction::TogglePanel => self.mp_open(!self.mp.open),
                MpAction::ClosePanel => self.mp_open(false),
                MpAction::ToggleInvisible => {
                    let on = !self.mp.invisible;
                    self.mp_set_invisible(on, now);
                }
                MpAction::RequestDuo(peer) => self.request_duo(peer, now),
                MpAction::AcceptDuo => self.accept_duo(now),
                MpAction::LeaveDuo => self.mp.end_duo(now, true, ""),
                MpAction::Select(id) => self.mp.selected = id,
                MpAction::Fly(id) => self.mp_fly_to(&id),
                MpAction::Debug(json) => self.mp_debug(&json, now),
            }
        }
    }

    /// « En ligne » is open (US-27: « Découvrir » is exclusive with it).
    pub(super) fn mp_panel_open(&self) -> bool {
        self.mp.open
    }

    fn mp_open(&mut self, open: bool) {
        if open {
            // Opening « En ligne » closes « Traces ».
            crate::tracks::push(crate::tracks::TrackAction::ClosePanel);
        }
        self.mp.open = open;
    }

    fn mp_debug(&mut self, json: &str, now: f64) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if let Some(open) = v.get("open").and_then(|o| o.as_bool()) {
            self.mp_open(open);
        }
        if let Some(on) = v.get("invisible").and_then(|o| o.as_bool()) {
            self.mp_set_invisible(on, now);
        }
        if let Some(id) = v.get("select") {
            self.mp.selected = id.as_str().map(str::to_string);
        }
        if let Some(id) = v.get("fly").and_then(|o| o.as_str()) {
            self.mp_fly_to(id);
        }
        // Simulated traffic (tests): a packet, or a Presence state.
        if let Some(text) = v.get("inject").and_then(|o| o.as_str()) {
            let event = serde_json::json!({ "type": "p", "payload": text });
            self.mp_event(&event.to_string(), now);
        }
        if let Some(state) = v.get("presence") {
            let event = serde_json::json!({ "type": "presence", "state": state });
            self.mp_event(&event.to_string(), now);
        }
        if v.get("rateError").and_then(|o| o.as_bool()) == Some(true) {
            self.mp.regulator.rate_error(now);
        }
    }

    // --- flight to a player ------------------------------------------------

    /// Interpolated ground point of a player, `[east, ground, north]`.
    fn mp_player_point(&self, id: &str) -> Option<Vec3d> {
        let p = self.mp.roster.get(id)?;
        let s = p.shown()?;
        Some([s.x, self.mp_ground(s.x, s.y), s.y])
    }

    fn mp_fly_to(&mut self, id: &str) {
        if self.mp.me_id().as_deref() == Some(id) {
            return;
        }
        let Some(point) = self.mp_player_point(id) else {
            return;
        };
        match self.mode {
            CameraMode::Trail => {
                crate::trail_mode::show_pill(TRAIL_UNAVAILABLE, 3.0, true, now_ms() / 1_000.0);
            }
            CameraMode::Ground => {
                // Like Digit1: up into flight, then the same framing.
                self.pending_mode = Some(pyren3d_terrain::ModeCommand::Set(CameraMode::Flight));
                self.mp.fly_after_mode = Some(id.to_string());
            }
            CameraMode::Map | CameraMode::Flight => self.mp_start_flight(id, point),
        }
    }

    fn mp_target(&self, flight: &PlayerFlight, from: &Camera, point: Vec3d) -> Camera {
        let pose = flight.start;
        let to = match flight.orbit {
            Some(orbit) => {
                // Tilt kept, unless the slope hides the player: then the
                // US-16 rule looks from a little higher, still centred.
                let to = map_framing(&pose, orbit, point);
                self.map_limits(&centred_on_terrain(&to, point, self.sampler()))
            }
            None => {
                let to = flight_framing(v3(from.position), point, |x, z| self.mp_ground(x, z));
                constrain(&to, Some(point), self.sampler())
            }
        };
        Camera {
            position: Vec3::new(to.eye[0] as f32, to.eye[1] as f32, to.eye[2] as f32),
            heading_deg: to.heading_deg as f32,
            pitch_deg: to.pitch_deg as f32,
            fov_y_deg: self.camera.fov_y_deg,
        }
    }

    fn mp_start_flight(&mut self, id: &str, point: Vec3d) {
        self.stop_motion();
        let eye = v3(self.camera.position);
        let orbit = (self.mode == CameraMode::Map).then(|| {
            self.centre_target()
                .map_or_else(|| distance(eye, point), |t| distance(eye, t))
        });
        let flight = PlayerFlight {
            id: id.to_string(),
            orbit,
            start: super::app_map::pose_of(&self.camera),
        };
        let to = self.mp_target(&flight, &self.camera, point);
        let duration = if super::app_map::reduced_motion() {
            pyren3d_terrain::GOTO_REDUCED_S
        } else {
            fly_duration_s(eye, point)
        };
        self.flight = Some(SummitFlight {
            from: self.camera,
            to,
            clock: GotoFlight::new(duration),
            kind: FlightKind::Goto,
            focus: Some(point),
        });
        self.mp.flight = Some(flight);
    }

    /// Before the flight advances: the target follows the player (the
    /// duration stays the one fixed at the start); the queued flight from
    /// Au sol starts once in Vol.
    pub(super) fn mp_flight_frame(&mut self) {
        if let Some(id) = self.mp.fly_after_mode.clone() {
            let changing = self.flight.is_some_and(|f| f.kind == FlightKind::Mode);
            if self.mode == CameraMode::Flight && !changing && self.pending_mode.is_none() {
                self.mp.fly_after_mode = None;
                if let Some(point) = self.mp_player_point(&id) {
                    self.mp_start_flight(&id, point);
                }
            } else if !matches!(self.mode, CameraMode::Flight | CameraMode::Ground) {
                self.mp.fly_after_mode = None;
            }
        }
        let Some(flight) = self.mp.flight.clone() else {
            return;
        };
        let Some(current) = self.flight.filter(|f| f.kind == FlightKind::Goto) else {
            self.mp.flight = None;
            return;
        };
        let Some(point) = self.mp_player_point(&flight.id) else {
            return;
        };
        let to = self.mp_target(&flight, &current.from, point);
        if let Some(f) = self.flight.as_mut() {
            f.to = to;
            f.focus = Some(point);
        }
    }

    // --- the frame -----------------------------------------------------------

    /// Once per frame, after the camera moved and before drawing.
    pub(super) fn multiplayer_frame(&mut self, view_proj: Mat4) {
        let now = now_ms();
        let dt_ms = if self.mp.last_frame_ms > 0.0 {
            (now - self.mp.last_frame_ms).clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.mp.last_frame_ms = now;
        self.mp_actions(now);
        self.mp_tick(now);
        crate::trail_mode::tick_pill(now / 1_000.0);
        // « Traces » opened: « En ligne » closes.
        let traces = self.track_state.panel_open;
        if traces && !self.mp.traces_open && self.mp.open {
            self.mp.open = false;
        }
        self.mp.traces_open = traces;
        let period = 1_000.0 / self.mp.hz;
        for p in &mut self.mp.roster.players {
            p.interp.update(now, period);
        }
        self.duo_frame(now);
        self.mp_bodies(dt_ms, now);
        self.adventure_overlays(view_proj, now / 1000.);
        self.mp_markers(view_proj, now);
        self.mp_paint(now);
    }

    pub(super) fn mp_bodies(&mut self, dt_ms: f64, now: f64) {
        let eye = v3(self.camera.position);
        let offline = self.mp.roster.offline_since.is_some();
        struct Candidate {
            outfit: Option<crate::outfit::Outfit>,
            handling: Option<crate::outfit::Handling>,
            wing: Option<crate::adventure_motion::Wing>,
            id: String,
            feet: Vec3d,
            swimming: bool,
            heading: f64,
            speed: f64,
            alpha: f64,
            colour: usize,
            desat: bool,
        }
        let mut candidates = Vec::new();
        let mut inputs = Vec::new();
        if let Some(a) = self.trail.adventure.as_ref() {
            let mut bodies = a.bodies(now / 1000.);
            let visitor = self.passing_hiker(dt_ms / 1000.);
            if let Some(h) = visitor {
                bodies.push(super::app_trail::adventure::presence::Body {
                    id: hiker::HIKER.into(),
                    point: h.point.to_array(),
                    speed: h.speed,
                    heading: h.heading,
                    look: Some(crate::outfit::Outfit::ascent(h.coat)),
                    handling: None,
                    wing: None,
                    partner: false,
                    alpha: h.alpha,
                });
            }
            self.mp
                .bodies
                .retain(|id, _| bodies.iter().any(|b| b.id == *id));
            for body in bodies {
                let [x, y] = body.point;
                let height = if let Some(wing) = body.wing {
                    wing.altitude
                } else if body.id == hiker::HIKER {
                    let Some(height) = self.trail_surface(x, y) else {
                        continue;
                    };
                    f64::from(height)
                } else {
                    self.mp_ground(x, y)
                };
                let feet = [x, height, y];
                let previous = self
                    .mp
                    .bodies
                    .get(&body.id)
                    .map_or(BodyLod::None, |b| b.lod);
                let d = distance(eye, feet);
                // A 10 m canopy is recognisable farther away than a hiker.
                // Keep the existing two-mesh budget for the whole scene.
                let visual_distance = if body.wing.is_some() {
                    d / 3.
                } else if body.partner && d < 70. {
                    d * 0.28
                } else {
                    d
                };
                inputs.push(BodyInput {
                    distance: visual_distance,
                    on_ground: true,
                    fast: false,
                    previous,
                });
                candidates.push(Candidate {
                    id: body.id,
                    feet,
                    heading: body.heading,
                    speed: if body.wing.is_some_and(|w| w.seated > 0.) {
                        0.
                    } else {
                        body.speed
                    },
                    wing: body.wing,
                    alpha: body.alpha,
                    colour: if body.partner { 0 } else { 1 },
                    swimming: false,
                    desat: body.look.is_none(),
                    outfit: body.look,
                    handling: body.handling.filter(|_| {
                        body.wing.is_none() && body.look.is_some() && !self.weather.reduced
                    }),
                });
            }
        } else if let Some(race) = &self.race {
            for (index, rider) in race.riders.iter().enumerate() {
                let x = f64::from(rider.x);
                let z = f64::from(rider.z);
                let feet = [
                    x,
                    f64::from(
                        super::app_trail::drawn_ground(
                            &self.layout,
                            &self.heights,
                            &self.trail.drawn,
                            self.relief.stride(),
                            x,
                            z,
                        )
                        .unwrap_or_else(|| self.ground_at(rider.x, rider.z)),
                    ),
                    z,
                ];
                let id = format!("race-{}", rider.bib);
                let previous = self.mp.bodies.get(&id).map_or(BodyLod::None, |b| b.lod);
                inputs.push(BodyInput {
                    distance: distance(eye, feet),
                    on_ground: true,
                    fast: false,
                    previous,
                });
                let focus = index == 0;
                let outfit = focus
                    .then(|| crate::outfit::Outfit::race(rider.jacket, rider.poles, rider.flasks));
                let handling = rider
                    .gesture
                    .as_ref()
                    .filter(|_| focus && !self.weather.reduced && !race.ceremony && !race.eyes)
                    .and_then(|gesture| crate::trail_actions::race_gesture(gesture, rider.flasks))
                    .map(crate::outfit::Handling::from_event);
                candidates.push(Candidate {
                    outfit,
                    handling,
                    wing: None,
                    id,
                    feet,
                    swimming: false,
                    heading: rider.heading.into(),
                    speed: rider.speed.into(),
                    alpha: 1.,
                    colour: rider.bib % PALETTE.len(),
                    desat: false,
                });
            }
        } else {
            for p in &self.mp.roster.players {
                let Some(s) = p.shown().filter(|_| p.has_position()) else {
                    continue;
                };
                let feet = [s.x, self.mp_ground(s.x, s.y), s.y];
                let previous = self.mp.bodies.get(&p.id).map_or(BodyLod::None, |b| b.lod);
                inputs.push(BodyInput {
                    distance: distance(eye, feet),
                    on_ground: s.mode.on_ground(),
                    fast: s.speed > FAST_REPLAY_MPS,
                    previous,
                });
                candidates.push(Candidate {
                    outfit: None,
                    handling: None,
                    wing: None,
                    id: p.id.clone(),
                    feet,
                    swimming: self.mp_swimming(s.mode, s.x, s.y),
                    heading: s.heading_deg,
                    speed: if s.frozen || p.paused_since.is_some() {
                        0.0
                    } else {
                        s.speed
                    },
                    alpha: p.fade(now) * s.alpha,
                    colour: p.colour,
                    desat: p.desaturated(now, offline),
                });
            }
        }
        // The followed runner has a dedicated mesh. Keep both multiplayer
        // slots available for nearby competitors, including the full podium.
        let mut lods = if self.race.is_some() && !inputs.is_empty() {
            let mut others = select_bodies(&inputs[1..]);
            if self.race.as_ref().is_some_and(|race| race.eyes) {
                if let Some(gpu) = &mut self.gpu {
                    gpu.runner.visible = false;
                }
                others.insert(0, BodyLod::None);
            } else {
                others.insert(0, BodyLod::Mesh0);
            }
            others
        } else {
            select_bodies(&inputs)
        };
        let wants_mesh = lods
            .iter()
            .any(|l| matches!(l, BodyLod::Mesh0 | BodyLod::Mesh1));
        let rig = if wants_mesh {
            self.borrow_runner_rig()
        } else {
            None
        };
        if rig.is_none() {
            for l in &mut lods {
                if matches!(l, BodyLod::Mesh0 | BodyLod::Mesh1) {
                    *l = BodyLod::Impostor;
                }
            }
        }
        let mut impostors = Vec::new();
        let mut slot = 0usize;
        let light = self.sun_light();
        let sun_up = ((light.elevation_deg - 2.0) / 6.0).clamp(0.0, 1.0);
        let dt = dt_ms / 1_000.0;
        let mut uniforms: Vec<(usize, RunnerUniform, bool, bool)> = Vec::new();
        self.mp.lamps.clear();
        for (index, (c, lod)) in candidates.iter().zip(&lods).enumerate() {
            let mut head = None;
            let anim = self.mp.bodies.entry(c.id.clone()).or_default();
            anim.lod = *lod;
            let fade = anim.fade.update(*lod, dt_ms);
            let alpha = (c.alpha * fade) as f32;
            let colour = hex_to_linear_rgba(PALETTE[c.colour], 1.0);
            let desat = if c.desat { 0.85 } else { 0.0 };
            match lod {
                BodyLod::None => {}
                BodyLod::Impostor => {
                    let pose = if c.speed > 0.5 {
                        ((now / 1_000.0 * c.speed.max(1.0) * 0.9) as i64 % 2) as f32
                    } else {
                        0.0
                    };
                    let (pose, canopy) = c.wing.map_or((pose, 0.), |w| {
                        let sign = if w.reserve { -1. } else { 1. };
                        (w.bank.to_radians(), sign * (1. + w.inflation))
                    });
                    impostors.push(Impostor {
                        feet: [
                            c.feet[0] as f32,
                            c.feet[1] as f32,
                            c.feet[2] as f32,
                            if c.swimming { 0.4 } else { 1.75 },
                        ],
                        colour: [colour[0], colour[1], colour[2], alpha],
                        extra: [c.heading.to_radians() as f32, desat, pose, canopy],
                    });
                }
                BodyLod::Mesh0 | BodyLod::Mesh1 if slot < OTHER_SLOTS => {
                    let visitor = self
                        .trail
                        .adventure
                        .as_ref()
                        .filter(|_| c.id == hiker::HIKER);
                    let dt = if visitor.is_some_and(|a| a.playback.paused() || a.party.paused()) {
                        0.
                    } else {
                        dt
                    };
                    let weights = anim.blender.update(target_weights(c.speed, 0.0), dt);
                    let mut phases = anim.phases;
                    let Some(rig) = rig.as_ref() else {
                        continue;
                    };
                    let cadence = if visitor.is_some() {
                        pyren3d_terrain::trail_mode::anim::cadence_factor(
                            pyren3d_terrain::aventure::SPEED,
                        )
                    } else {
                        1.
                    };
                    rig.advance_phases(&mut phases, weights, c.speed, dt, cadence);
                    anim.swim.update(c.swimming, c.speed, dt);
                    let mut pose = rig.blend(weights, phases);
                    rig.swim_pose(&mut pose, anim.swim);
                    if let Some(wing) = c.wing {
                        rig.paraglide(&mut pose, wing.seated, wing.bank / 31., wing.brake);
                    }
                    if let Some(h) = visitor.and_then(|a| a.encounter.hiker) {
                        rig.greet(&mut pose, h.side, h.greeting, h.nod, true);
                        let (sin, cos) = c.heading.to_radians().sin_cos();
                        let ground = |x: f32, z: f32| {
                            let (x, z) = (x as f64, z as f64);
                            let at = self.trail_surface(
                                c.feet[0] - x * cos + z * sin,
                                c.feet[2] + x * sin + z * cos,
                            );
                            at.map_or(0., |y| (y - c.feet[1] as f32).clamp(-0.45, 0.45))
                        };
                        rig.foot_ik(&mut pose, &ground, &|_, _| Vec3::Y, 1.);
                    }
                    let walker = self.trail.adventure.is_some()
                        && c.outfit.is_some()
                        && c.wing.is_none()
                        && visitor.is_none();
                    let mut feet = Vec3::from_array(c.feet.map(|x| x as f32));
                    if walker {
                        feet.y = self.mp_footing(feet.x, feet.z, feet.y);
                    }
                    let model = Mat4::from_translation(feet)
                        * Mat4::from_rotation_y(c.heading.to_radians() as f32)
                        * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
                    let model = if let Some(wing) = c.wing {
                        model
                            * Mat4::from_translation(Vec3::Y)
                            * Mat4::from_rotation_z(wing.bank.to_radians())
                            * Mat4::from_translation(-Vec3::Y)
                    } else {
                        model
                    };
                    // Use the rendered transform, including the mirrored X axis.
                    // The hand and prop passes run either side of the GPU slot update.
                    let support = |app: &App, x, z| {
                        let at = model.transform_point3(Vec3::new(x, 0., z));
                        (app.mp_footing(at.x, at.z, feet.y) - feet.y).clamp(-0.5, 0.5)
                    };
                    let action = c.handling.zip(c.outfit);
                    if walker {
                        let ground = |x, z| support(self, x, z);
                        if let Some((motion, look)) = action {
                            if !motion.quick() {
                                motion.pose(rig, &mut pose, look, ground(0.035, 0.615));
                            }
                        }
                        let normal = |x, z| crate::lidar::surface_normal(x, z, 0.12, ground);
                        rig.foot_ik(&mut pose, &ground, &normal, 1.);
                    }
                    if let Some((motion, mut look)) = action {
                        look.diorama = crate::relief::diorama();
                        motion.contact(rig, &mut pose, look);
                    }
                    let mut joints = [[0.0f32; 16]; MAX_JOINTS];
                    for (j, m) in joints.iter_mut().zip(rig.skin_matrices(&pose)) {
                        *j = m;
                    }
                    let shadow_on = *lod == BodyLod::Mesh0
                        && light.casts_shadows
                        && !c.swimming
                        && c.wing.is_none();
                    let shadow = SHADOW_OPACITY * sun_up * alpha;
                    let n = Vec3::Y;
                    let focus = self
                        .race
                        .as_ref()
                        .filter(|_| index == 0)
                        .map(|r| &r.riders[0]);
                    let mut tee = if focus.is_some() {
                        [1., 0.19, 0.025, 1.]
                    } else {
                        colour
                    };
                    let mut body = 0.;
                    let launch_slope = if c.wing.is_some_and(|w| !w.reserve && w.inflation < 1.) {
                        let (east, north) = c.heading.to_radians().sin_cos();
                        let behind = self.mp_ground(c.feet[0] - 6. * east, c.feet[2] - 6. * north);
                        ((behind - c.feet[1]) as f32).atan2(6.)
                    } else {
                        0.
                    };
                    let mut outfit = c.outfit;
                    if let (Some(gpu), Some(wardrobe)) =
                        (&mut self.gpu, self.trail.wardrobe.as_mut())
                    {
                        if let (Some(motion), Some(look)) = (c.handling, &mut outfit) {
                            motion.prepare(look);
                        }
                        // Style is a local preference, never a network field.
                        // Keep the shared lightweight mesh for distant unoutfitted players.
                        if let (Some(wing), Some(look)) = (c.wing, &mut outfit) {
                            look.free_hands();
                            look.paraglider = if wing.reserve {
                                crate::outfit::WingView::Reserve
                            } else {
                                crate::outfit::WingView::External
                            };
                        }
                        if *lod == BodyLod::Mesh0 || outfit.is_some() || focus.is_some() {
                            if crate::relief::diorama() {
                                outfit.get_or_insert_with(Default::default).diorama = true;
                            }
                            tee[3] = f32::from(outfit.unwrap_or_default().detail_mask());
                            body = wardrobe.body_vertices() as f32;
                        }
                        if focus.is_some() {
                            if let Some(mesh) =
                                wardrobe.update(outfit.unwrap_or_default(), &mut joints, |_, _| 0.)
                            {
                                gpu.dress_runner(&mesh);
                            }
                        } else {
                            gpu.dress_other_runner(slot, wardrobe, outfit, &mut joints);
                            if let Some(wing) = c.wing {
                                crate::outfit::Wardrobe::raise_wing(
                                    &mut joints,
                                    wing.inflation,
                                    launch_slope,
                                );
                                crate::outfit::Wardrobe::deflect(
                                    &mut joints,
                                    wing.collapse,
                                    wing.stalled,
                                    wing.reserve,
                                    wing.inflation,
                                );
                            }
                            head = Some(
                                model * Mat4::from_cols_array(&joints[wardrobe.head as usize]),
                            );
                        }
                    }
                    // dress_other_runner refreshes the virtual joints even when
                    // the slot already has the right mesh.
                    if let (Some(motion), Some(look), Some(wardrobe)) =
                        (c.handling, outfit, self.trail.wardrobe.as_ref())
                    {
                        motion.equipment(wardrobe, look, &mut joints, |x, z| support(self, x, z));
                        if !self.weather.reduced {
                            wardrobe.face(
                                look,
                                &mut joints,
                                crate::outfit::Expression::default().handling(Some(motion)),
                            );
                        }
                    }
                    let uniform = RunnerUniform {
                        model: model.to_cols_array(),
                        tee,
                        params: [alpha, shadow, desat, body],
                        plane: [n.x, n.y, n.z, n.dot(feet)],
                        snow: [0.; 4],
                        garment: outfit.unwrap_or_default().garment(),
                        joints,
                    };
                    let anim = self.mp.bodies.get_mut(&c.id).expect("body");
                    anim.phases = phases;
                    if focus.is_some() {
                        if let Some(gpu) = &mut self.gpu {
                            gpu.write_runner(&uniform);
                            gpu.runner.visible = true;
                            gpu.runner.shadow_on = shadow_on;
                        }
                        continue;
                    }
                    uniforms.push((slot, uniform, *lod == BodyLod::Mesh0, shadow_on));
                    slot += 1;
                }
                BodyLod::Mesh0 | BodyLod::Mesh1 => {}
            }
            // Use the very same interpolated position and pose as the avatar.
            // A lamp can still be seen when its body is too far for skinning.
            if let Some(lamp) = c.outfit.and_then(|look| {
                crate::adventure_headlamps::Lamp::new(
                    look.headlamp(),
                    Vec3::from_array(c.feet.map(|x| x as f32)),
                    c.heading as f32,
                    head,
                )
            }) {
                self.mp.lamps.push(lamp);
            }
        }
        if let Some(rig) = rig {
            self.return_runner_rig(rig);
        }
        let Some(gpu) = &mut self.gpu else {
            self.mp.meshes = 0;
            self.mp.impostors = 0;
            return;
        };
        for (i, other) in gpu.runner.others.iter_mut().enumerate() {
            other.visible = uniforms.iter().any(|u| u.0 == i);
        }
        for (i, uniform, lod0, shadow_on) in &uniforms {
            gpu.write_other_runner(*i, uniform);
            if let Some(other) = gpu.runner.others.get_mut(*i) {
                other.lod0 = *lod0;
                other.shadow_on = *shadow_on;
            }
        }
        self.mp.meshes = uniforms.len();
        self.mp.impostors = impostors.len();
        gpu.set_impostors(&impostors);
    }

    fn mp_markers(&mut self, view_proj: Mat4, now: f64) {
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let eye = self.camera.position;
        let view = match self.mode {
            CameraMode::Map | CameraMode::Flight => LocalView::Aerial,
            CameraMode::Ground | CameraMode::Trail => LocalView::Ground,
        };
        let offline = self.mp.roster.offline_since.is_some();
        let full = self.mp.roster.active_broadcasters(now) >= MAX_BROADCASTERS;
        let mut placed: Vec<(MarkerView, f64)> = Vec::new();
        for p in &self.mp.roster.players {
            let Some(s) = p.shown().filter(|_| p.has_position()) else {
                continue;
            };
            let ground = self.mp_ground(s.x, s.y) as f32;
            let on_ground = s.mode.on_ground();
            let lift = if !on_ground {
                0.0
            } else if self.mp_swimming(s.mode, s.x, s.y) {
                0.62
            } else {
                HEAD_M
            };
            let world = Vec3::new(s.x as f32, ground + lift, s.y as f32);
            let d = f64::from(eye.distance(world));
            let Some((x, y)) = project_css(view_proj, world, css_w, css_h) else {
                continue;
            };
            if x < -40.0 || y < -40.0 || x > css_w + 40.0 || y > css_h + 40.0 {
                continue;
            }
            let sample = |sx: f64, sy: f64| self.layout.sample_elevation(&self.heights, sx, sy);
            // The ridge test aims 15 m above its anchor: aim at the marker.
            let occluded = occluded_by_ridge(
                [eye.x, eye.y, eye.z],
                s.x,
                s.y,
                ground + lift - 15.0,
                sample,
            );
            let rule = marker_rule(view, d, occluded);
            if !rule.visible {
                continue;
            }
            let state = p.state(now, full);
            let tip = format!(
                "{} · {} · double-clic : rejoindre en vol",
                state_label(state),
                distance_text(d)
            );
            let colour = PALETTE[p.colour];
            placed.push((
                MarkerView {
                    id: p.id.clone(),
                    x,
                    y,
                    colour,
                    ring: !on_ground,
                    opacity: (rule.opacity * p.fade(now) * s.alpha) as f32,
                    // US-32: « Autoplay » on a runner frozen by an autoplay.
                    label: if s.mode == PlayMode::TrailAutoplay {
                        format!("{} · Autoplay", p.label())
                    } else {
                        p.label().to_string()
                    },
                    label_opacity: rule.name_opacity as f32,
                    raise: 0.0,
                    selected: self.mp.selected.as_deref() == Some(p.id.as_str()),
                    dim: p.desaturated(now, offline),
                    dark: dark_colour(colour),
                    tip,
                },
                d,
            ));
        }
        placed.sort_by(|a, b| a.1.total_cmp(&b.1));
        // Overlapping names: offset up to 3, then « Julien +2 ».
        let boxes: Vec<LabelBox> = placed
            .iter()
            .map(|(m, _)| LabelBox {
                x: f64::from(m.x),
                y: f64::from(m.y),
                w: if m.label_opacity > 0.01 {
                    m.label.chars().count() as f64 * 7.0 + 18.0
                } else {
                    HIT_PX
                },
                h: LABEL_H,
            })
            .collect();
        let stacks = stack_labels(&boxes);
        let ys: Vec<f32> = placed.iter().map(|(m, _)| m.y).collect();
        let mut markers = Vec::new();
        for ((mut m, _), stack) in placed.into_iter().zip(stacks) {
            match stack {
                Stacked::Shown {
                    leader,
                    offset,
                    more,
                } => {
                    // Above the leader's label, one label height per step.
                    m.raise = (m.y - ys[leader]) + offset as f32 * LABEL_H as f32;
                    m.label = label_text(&m.label, more);
                }
                Stacked::Folded => {
                    m.label = String::new();
                    m.label_opacity = 0.0;
                }
            }
            markers.push(m);
        }
        page::paint_markers(&markers, &mut self.mp.markers);
    }

    fn mp_paint(&mut self, now: f64) {
        let mp = &self.mp;
        let shown = mp.request.is_some() || (page::available() && !mp.touch);
        let n = mp.roster.visible_count();
        let pill = if !shown {
            None
        } else if mp.request.is_some() && mp.ever_subscribed && !mp.subscribed
            || mp.roster.offline_since.is_some()
        {
            Some(pill_text(Pill::Offline))
        } else if mp.request.is_none() {
            Some("Courir ensemble".to_string())
        } else if mp.invisible {
            Some(pill_text(Pill::Invisible(n)))
        } else {
            Some(pill_text(Pill::Online(
                n + usize::from(mp.subscribed && mp.roster.me.is_some()),
            )))
        };
        page::paint_pill(pill.as_deref(), mp.open && pill.is_some());
        let full = mp.roster.active_broadcasters(now) >= MAX_BROADCASTERS;
        let offline = mp.roster.offline_since.is_some();
        let local = self.mp_local_sample();
        let mut rows = Vec::new();
        let mut json_rows = Vec::new();
        if let Some(me) = &mp.roster.me {
            let state = if mp.invisible {
                "Invisible".to_string()
            } else if mp.subscribed && !mp.admission.admitted() {
                "Position suspendue (8 au maximum)".to_string()
            } else {
                pyren3d_terrain::multiplayer::ui::mode_label(local.mode, local.replay_step)
            };
            json_rows.push(serde_json::json!({
                "id": me.id, "label": me.label(), "state": state, "colour": PALETTE[me.colour],
                "me": true, "distance": null, "lod": null,
            }));
            rows.push(RowView {
                id: me.id.clone(),
                colour: PALETTE[me.colour],
                label: me.label(),
                state,
                distance: String::new(),
                me: true,
                selected: false,
                dim: false,
                action: None,
                can_view: false,
            });
        }
        let with_distance: Vec<_> = mp
            .roster
            .players
            .iter()
            .map(|p| {
                let d = p
                    .shown()
                    .filter(|_| p.has_position())
                    .map(|s| (s.x - local.x).hypot(s.y - local.y));
                (p, d)
            })
            .collect();
        let protected = self.duo_protected();
        for i in order(&with_distance) {
            let (p, d) = with_distance[i];
            let state = p.state(now, full);
            let label = state_label(state);
            let dim = offline || matches!(state, State::SignalLost | State::Leaving);
            let lod = mp.bodies.get(&p.id).map_or("marker", |b| b.lod.key());
            json_rows.push(serde_json::json!({
                "id": p.id, "label": p.label(), "state": label, "colour": PALETTE[p.colour],
                "me": false, "distance": d, "lod": lod, "account": p.is_account(),
            "position": p.shown().map(|s| [s.x, s.y]),
            "packets": p.packets, "positions": p.positions,
                "desaturated": p.desaturated(now, offline), "opacity": p.fade(now),
            }));
            rows.push(RowView {
                id: p.id.clone(),
                colour: PALETTE[p.colour],
                label: p.label().to_string(),
                state: label,
                distance: d.map(distance_text).unwrap_or_default(),
                me: false,
                selected: mp.selected.as_deref() == Some(p.id.as_str()),
                dim,
                can_view: self.mode != CameraMode::Trail && !dim && d.is_some(),
                action: if mp.available() && mp.duo.is_none() {
                    proposal(local.mode, protected, state).map(|kind| match kind {
                        Kind::Invite => "Inviter",
                        _ if matches!(state, State::Live(PlayMode::TrailFree, _)) => "Rejoindre",
                        _ => "Courir ensemble",
                    })
                } else {
                    None
                },
            });
        }
        let net = if mp.request.is_none() {
            NetLine::NotJoined
        } else if mp.roster.offline_since.is_some() || (mp.ever_subscribed && !mp.subscribed) {
            NetLine::Offline
        } else if !mp.subscribed {
            if mp.status.is_empty() || mp.status == "CONNECTING" {
                NetLine::Connecting
            } else {
                NetLine::Refused
            }
        } else if mp.invisible {
            NetLine::Invisible
        } else if !mp.admission.admitted() {
            NetLine::Suspended
        } else if let Some(due) = mp.track_due.filter(|_| {
            mp.roster
                .me
                .as_ref()
                .is_some_and(|m| m.role == Role::Account)
        }) {
            let mut budget = mp.budget.clone();
            let at = budget.next_allowed(now).max(due);
            if at > now + 500.0 {
                NetLine::Reappearing(((at - now) / 1_000.0).ceil() as u32)
            } else {
                NetLine::Live(mp.hz)
            }
        } else {
            NetLine::Live(mp.hz)
        };
        let replaying = self.mode == CameraMode::Trail && local.mode == PlayMode::TrailReplay;
        let view = PanelView {
            rows,
            invisible: mp.invisible,
            net,
            replay_note: replaying && mp.broadcasting(),
        };
        let open = mp.open && pill.is_some();
        page::paint_panel(
            open,
            &if open {
                panel_markup(&view)
            } else {
                String::new()
            },
        );
        self.mp.rows_json = json_rows;
        self.mp_publish(now, net);
    }

    fn mp_publish(&mut self, now: f64, net: NetLine) {
        let mp = &mut self.mp;
        let sent = mp.sent.per_s(now);
        let received = mp.received.per_s(now);
        let n = mp.roster.active_broadcasters(now) + usize::from(mp.broadcasting());
        let me = mp.roster.me.as_ref();
        let cam = self.camera.position;
        let json = serde_json::json!({
            "camera": [cam.x, cam.y, cam.z, self.camera.heading_deg, self.camera.pitch_deg],
            "joined": mp.subscribed,
            "requested": mp.request.is_some(),
            "transport": mp.request.as_ref().map(|r| if r.local.is_some() { "local" } else { "supabase" }),
            "role": me.map(|m| m.role.key()).or(mp.request.as_ref().map(|r| r.role.key())),
            "id": me.map(|m| m.id.clone()),
            "name": me.map(|m| m.label()),
            "colour": me.map(|m| PALETTE[m.colour]),
            "status": mp.status,
            "invisible": mp.invisible,
            "tracked": mp.tracked,
            "idle": mp.emitter.idle(),
            "lastTrackMs": mp.last_track_ms,
            "admitted": mp.admission.admitted(),
            "broadcasting": mp.broadcasting(),
            "regulatorHz": mp.hz,
            "backoff": mp.regulator.backing_off(now),
            "broadcasters": n,
            "budgetEventsPerS": events_per_s(mp.hz, n.max(1)),
            "sent": mp.emitter.sent,
            "received": mp.roster.received,
            "refused": mp.roster.refused,
            "sentPerS": sent,
            "receivedPerS": received,
            "eventsPerS": sent + received,
            "presenceCalls": mp.budget.calls_in_window(now),
            "offline": mp.roster.offline_since.is_some(),
            "open": mp.open,
            "pill": page::pill_shown(),
            "net": net_text(net),
            "selected": mp.selected,
            "duo":mp.duo.as_ref().map(|d|serde_json::json!({"peer":d.peer,"stage":format!("{:?}",d.stage)})),
            "meshes": mp.meshes,
            "impostors": mp.impostors,
            "drawCalls": mp.impostors.min(1) + mp.meshes
                + self.gpu.as_ref().map_or(0, |gpu| gpu.runner.others.iter().filter(|o| o.visible && o.lod0 && o.shadow_on).count()),
            "flying": mp.flight.as_ref().map(|f| f.id.clone()),
            "touch": mp.touch,
            "roster": mp.rows_json,
        });
        page::publish_info(json.to_string());
    }
}
