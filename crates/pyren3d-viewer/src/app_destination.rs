//! « Destination au clic et panneau d'actions » (US-37) in the frame loop:
//! the click of the Trail · Réaliste (5 px, priority order), the
//! provisional pin and its glass preview card (route on the US-19 graph,
//! off-trail draped approach, « ≈ » then the simulated arrival time, time
//! sliced like the ghost), the guidance as a US-32 autoplay (choice PO
//! 37.2 A), waypoints, « Revenir au départ », cancelling, the « Choisir sur
//! la carte » view (US-16 gestures), the pins (DOM, 50 % behind a ridge)
//! and the route ribbon (the US-11 / US-19 segments, dashed 6 / 4 off
//! trail), the effort slider and the rail of actions (they call the Sac's
//! functions), and the hooks `pyren3dDest*` / `pyren3dActions*`.
//!
//! Child module of `app`. The logic is `pyren3d_terrain::destination`.
//! Routing runs on the main thread, synchronously, on click only (no
//! Worker: measured, see `pyren3dDestInfo().routeMs`); the simulated ETA is
//! time-sliced (≈ 6 ms per frame). Nothing here is broadcast (US-24).

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use glam::{Mat4, Vec3};
use pyren3d_terrain::destination::actions::{
    self as act, rail, relance_ended_text, Effort, GearItem, Key, Notch, RailInput, StopNow, Supply,
};
use pyren3d_terrain::destination::click::{classify, resolve, Effect, Gesture, Release, Under};
use pyren3d_terrain::destination::eta::{piece_speed, EtaRun, EtaStop};
use pyren3d_terrain::destination::guide::{
    follow, go_multiplier, Cancel, Follow, Guide, Stop, CANCELLED_PILL, NOTHING_TO_FOLLOW,
    PIN_POSED,
};
use pyren3d_terrain::destination::router::{
    may_ask_gear, need_now, route, route_need_now, Costs, Ctx, Gear, Outcome, Plan, Refusal,
    Terrain,
};
use pyren3d_terrain::destination::ui as dui;
use pyren3d_terrain::discover::graph::{Graph, WayInput};
use pyren3d_terrain::discover::network::routable;
use pyren3d_terrain::physio::materiel::RoutePoint;
use pyren3d_terrain::physio::materiel::{need_at, Gesture as GearGesture, Need};
use pyren3d_terrain::physio::model::Surface;
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::sortie::meteo::WxAt;
use pyren3d_terrain::sortie::route::RouteProfile;
use pyren3d_terrain::sortie::sim::Phase;
use pyren3d_terrain::sortie::text::{comma, duration, event_label, km};
use pyren3d_terrain::{
    ground_height, hex_to_linear_rgba, occluded_by_ridge, push_trail_segments, CameraMode,
    Difficulty, TrailSegment, MARKER_LIFT_M,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use super::App;
use crate::project::project_css;
use crate::trail_mode as ui;

/// The simulated ETA's slice per frame, ms.
const SLICE_MS: f64 = 6.0;
/// Route ribbon: sampling step, lift above the DEM, widths.
const DRAW_STEP_M: f64 = 10.0;
const RIBBON_LIFT_M: f32 = 1.2;
const ROUTE_PX: f32 = 3.5;
const ACCENT: &str = "#FF7A3D";
/// The J / K accent on the piloted control, s.
const JK_FLASH_S: f64 = 0.3;
/// A water point is picked within this many CSS px of the click.
const WATER_PICK_PX: f32 = 14.0;

thread_local! {
    static ACTIONS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static INFO: RefCell<String> = RefCell::new(String::from("{}"));
    static AINFO: RefCell<String> = RefCell::new(String::from("{}"));
    /// The preview card or the choice view is open: Échap is ours.
    static ESC: Cell<bool> = const { Cell::new(false) };
}

fn now_s() -> f64 {
    super::now_ms() / 1_000.0
}

fn p() -> &'static Params {
    Params::v1()
}

/// A routed pin.
struct Routed {
    outcome: Outcome,
    profile: Option<RouteProfile>,
    line: Vec<[f64; 2]>,
    off: Vec<(f64, f64)>,
    /// Simulated total, s (`None` until the time-sliced run ends).
    eta: Option<u32>,
    eta_failed: bool,
    /// Why the simulation did not arrive.
    eta_stop: Option<EtaStop>,
}

/// The provisional pin.
struct Pin {
    pos: [f64; 2],
    name: String,
    /// `terrain`, `sentier`, `trace`, `eau`, `sommet`, `refuge`.
    kind: &'static str,
    trail: Option<usize>,
    water: Option<usize>,
    result: Result<Routed, Refusal>,
    zone: u8,
    /// « Aller remplir · 3 min ».
    note: Option<String>,
    /// The card that opened it (`sommet:<id>`, `refuge:<i>`).
    source: Option<String>,
}

/// The active route's geometry (drawn at 85 %, travelled 50 %).
#[derive(Default)]
struct Active {
    line: Vec<[f64; 2]>,
    off: Vec<(f64, f64)>,
    total_m: f64,
    /// The estimate at « Aller ici », s.
    estimate_s: f64,
}

#[derive(Default)]
pub(super) struct DestState {
    wired: bool,
    pub guide: Guide,
    graph: Option<Graph>,
    graph_ms: f64,
    costs: Option<Costs>,
    needs: Vec<Option<Need>>,
    /// The weather key the needs were computed with (cold, wet, fresh
    /// snow every 25 m of altitude).
    needs_key: String,
    /// Per edge, its points sampled every 5 m that may ask gear under some
    /// weather ([`may_ask_gear`]); sampled once per graph.
    edge_pts: Vec<Option<Vec<RoutePoint>>>,
    needs_ms: f64,
    /// The weather of the departure the router reads (US-34 need).
    wx: Option<WxAt>,
    pin: Option<Pin>,
    pin_menu: Option<usize>,
    menu_open: bool,
    /// The preview's simulation and the guidance's one.
    eta: Option<EtaRun>,
    eta_guide: Option<EtaRun>,
    /// Remaining simulated seconds at `guide_eta_at` (the run's clock).
    guide_eta: Option<u32>,
    guide_eta_at: u32,
    guide_eta_due: bool,
    active: Option<Active>,
    /// « Choisir sur la carte »: since when.
    pub choosing: Option<f64>,
    /// Uploaded route signature.
    segs_key: String,
    card: String,
    rail: String,
    list: Option<String>,
    /// « Annuler » asked on the stop in progress.
    confirm: bool,
    arrival: Option<String>,
    jk_prev: (bool, bool),
    jk_flash: Option<(&'static str, f64)>,
    route_ms: f64,
    eta_ms: f64,
    cursor: &'static str,
    cursor_at: f64,
    fiche: Option<String>,
    pub list_open: bool,
    pins: Vec<web_sys::Element>,
    last_refusal: Option<String>,
    last_click: Option<String>,
    back: Option<(u32, Option<u32>)>,
}

/// The world the router reads (DEM, OSM areas, US-34 ground).
struct View<'a> {
    app: &'a App,
    /// The weather at the departure (a névé frozen now asks crampons).
    wx: Option<WxAt>,
}

impl View<'_> {
    fn flags(&self, x: f64, y: f64) -> pyren3d_terrain::AreaFlags {
        self.app
            .trail_state
            .areas
            .as_deref()
            .map(|a| a.flags_at(x, y))
            .unwrap_or_default()
    }
}

impl Terrain for View<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        let a = self.app;
        a.bounds
            .contains(x, y)
            .then(|| ground_height(&a.layout, &a.heights, x, y).map(f64::from))
            .flatten()
    }

    fn water(&self, x: f64, y: f64) -> bool {
        self.flags(x, y).water
    }

    fn surface(&self, x: f64, y: f64) -> Surface {
        let f = self.flags(x, y);
        if f.glacier {
            Surface::Glacier
        } else if f.scree {
            Surface::Scree
        } else if f.bare_rock {
            Surface::Rock
        } else {
            Surface::Normal
        }
    }

    fn need(&self, x: f64, y: f64) -> Need {
        let h = |x: f64, y: f64| self.height(x, y);
        let g = pyren3d_terrain::physio::materiel::ground_at(x, y, &h, self.flags(x, y), false);
        match self.height(x, y) {
            Some(z) => need_now(g, z, self.wx.as_ref()),
            None => need_at(&p().materiel, g),
        }
    }
}

impl App {
    // --- accessors --------------------------------------------------------

    pub(super) fn dest_choosing(&self) -> bool {
        self.dest.choosing.is_some()
    }

    /// A destination is followed (priority over the US-27 itinerary and
    /// the track, D37-13).
    pub(super) fn dest_active(&self) -> bool {
        self.dest.guide.active()
    }

    /// The preview card is open.
    fn dest_card_open(&self) -> bool {
        self.dest.pin.is_some() || self.dest.pin_menu.is_some() || self.dest.arrival.is_some()
    }

    fn dest_feet(&self) -> [f64; 2] {
        let f = self.trail_feet();
        [f[0], f[2]]
    }

    fn dest_clock(&self) -> u32 {
        self.trail_run().map_or(0, |r| r.clock_s)
    }

    // --- the graph and its costs --------------------------------------------

    /// The US-19 graph (built once, the same inputs as Découvrir).
    fn dest_ensure_graph(&mut self) -> bool {
        if self.dest.graph.is_some() {
            return true;
        }
        if !self.trail_state.loaded || self.trail_state.trails.is_empty() {
            return false;
        }
        let t0 = super::now_ms();
        let projection = self.layout.projection;
        let trails = &self.trail_state.trails;
        let lines: Vec<Vec<[f64; 2]>> = trails
            .iter()
            .map(|t| {
                t.coords
                    .iter()
                    .map(|&(lon, lat)| {
                        let (x, y) = projection.to_local(lon, lat);
                        [x, y]
                    })
                    .collect()
            })
            .collect();
        let ways: Vec<WayInput<'_>> = trails
            .iter()
            .zip(&lines)
            .enumerate()
            .filter(|(_, (t, _))| routable(&t.highway))
            .map(|(i, (t, l))| WayInput {
                way: i,
                points: l,
                difficulty: t.difficulty,
            })
            .collect();
        let view = View {
            app: self,
            wx: None,
        };
        let graph = Graph::build(
            &ways,
            |x, y| ground_height(&self.layout, &self.heights, x, y).map(f64::from),
            |x, y| view.surface(x, y),
            p(),
        );
        self.dest.needs = vec![None; graph.edges.len()];
        self.dest.edge_pts = vec![None; graph.edges.len()];
        self.dest.graph = Some(graph);
        self.dest.graph_ms = super::now_ms() - t0;
        self.dest.costs = None;
        true
    }

    /// The weights at the current zone (rebuilt when it changes).
    fn dest_ensure_costs(&mut self) {
        let zone = self.trail_run().map_or(2, |r| r.rt.control.target);
        if self.dest.costs.as_ref().is_some_and(|c| c.zone == zone) {
            return;
        }
        let (Some(g), Some(rt)) = (self.dest.graph.as_ref(), self.trail_physio_rt()) else {
            return;
        };
        let speed = piece_speed(&rt.engine, zone, &rt.mods_now());
        self.dest.costs = Some(Costs::build(g, zone, &speed));
    }

    /// The weather of the departure the router reads: the run's own now
    /// (started), else what a start now would freeze (« Prête »).
    fn dest_wx_now(&self) -> Option<WxAt> {
        let run = self.trail_run()?;
        if run.started() {
            return run.wx_now();
        }
        let (sunset, start) = self.dest_sun();
        let f = self.trail_feet();
        let mut s = run.clone();
        s.setup.start_unix_s = start;
        s.setup.sunset_unix_s = sunset;
        let w = self.sim_weather(None, start);
        s.freeze_weather(w.clone());
        s.start(true, [f[0], f[2], f[1]]);
        s.freeze_weather(w);
        s.wx_now()
    }

    /// What each edge asks (US-34) with the weather of the departure, from
    /// its points sampled every 5 m once (only those that may ask gear);
    /// recomputed from them when the weather key changes.
    fn dest_fill_needs(&mut self) {
        let wx = self.dest_wx_now();
        let key: String = (0..=100)
            .map(|k| {
                let z = 1_000.0 + 25.0 * f64::from(k);
                match wx.as_ref().map(|w| w.wx(z)) {
                    Some(x) => {
                        let cold = x.t_c <= p().materiel.gel_t_max_c;
                        char::from(
                            b'a' + u8::from(cold)
                                + 2 * u8::from(x.wet_ground)
                                + 4 * u8::from(x.fresh_snow),
                        )
                    }
                    None => '-',
                }
            })
            .collect();
        if key != self.dest.needs_key {
            self.dest.needs_key = key;
            self.dest.needs.iter_mut().for_each(|n| *n = None);
        }
        self.dest.wx = wx;
        let Some(g) = self.dest.graph.as_ref() else {
            return;
        };
        let todo: Vec<usize> = (0..g.edges.len())
            .filter(|&e| self.dest.needs[e].is_none())
            .collect();
        if todo.is_empty() {
            return;
        }
        let t0 = super::now_ms();
        let view = View {
            app: self,
            wx: self.dest.wx,
        };
        let mut out = Vec::with_capacity(todo.len());
        for e in todo {
            // The névés and θ come from the DEM, not from the edge's
            // surface: every edge is sampled (once).
            let pts = match self.dest.edge_pts.get(e).and_then(|x| x.as_ref()) {
                Some(pts) => route_need_now(pts, view.wx.as_ref()),
                None => {
                    let edge = &g.edges[e];
                    let h = |x: f64, y: f64| view.height(x, y);
                    let f = |x: f64, y: f64| view.flags(x, y);
                    let mut pts = super::app_materiel::sample_edge(
                        &edge.line,
                        &edge.surface,
                        edge.step_m,
                        &h,
                        &f,
                    );
                    pts.retain(|q| may_ask_gear(q.ground));
                    let need = route_need_now(&pts, view.wx.as_ref());
                    out.push((e, need, Some(pts)));
                    continue;
                }
            };
            out.push((e, pts, None));
        }
        for (e, n, pts) in out {
            self.dest.needs[e] = Some(n);
            if let Some(pts) = pts {
                if let Some(slot) = self.dest.edge_pts.get_mut(e) {
                    *slot = Some(pts);
                }
            }
        }
        self.dest.needs_ms = super::now_ms() - t0;
    }

    fn dest_gear(&self) -> Gear {
        let m = crate::sac::materiel();
        Gear {
            crampons: m.crampons.emporte,
            piolet: m.piolet.emporte,
        }
    }

    /// Routes from `from` through `stops` (one outcome per leg).
    fn dest_plan(
        &mut self,
        from: [f64; 2],
        stops: &[[f64; 2]],
        travelled: &HashSet<usize>,
    ) -> Result<Vec<Outcome>, Refusal> {
        if !self.dest_ensure_graph() {
            return Err(Refusal::NoRoute);
        }
        self.dest_ensure_costs();
        self.dest_fill_needs();
        let t0 = super::now_ms();
        let (Some(g), Some(costs), Some(rt)) = (
            self.dest.graph.as_ref(),
            self.dest.costs.as_ref(),
            self.trail_physio_rt(),
        ) else {
            return Err(Refusal::NoRoute);
        };
        let speed = piece_speed(&rt.engine, costs.zone, &rt.mods_now());
        let needs = &self.dest.needs;
        let edge_need = |e: usize| needs.get(e).copied().flatten().unwrap_or(Need::None);
        let view = View {
            app: self,
            wx: self.dest.wx,
        };
        let ctx = Ctx {
            p: p(),
            graph: g,
            costs,
            terrain: &view,
            speed: &speed,
            gear: self.dest_gear(),
            edge_need: &edge_need,
            travelled,
            penalty: p().destination.penalite_deja_parcouru,
        };
        let mut out = Vec::with_capacity(stops.len());
        let mut at = from;
        for &s in stops {
            let o = route(&ctx, at, s)?;
            at = o.pin;
            out.push(o);
        }
        self.dest.route_ms = super::now_ms() - t0;
        Ok(out)
    }

    /// The route profile of plans (D32-16), off trail at 1,25.
    fn dest_profile(&self, name: &str, plans: &[&Plan]) -> Option<RouteProfile> {
        let g = self.dest.graph.as_ref()?;
        let mut line: Vec<[f64; 2]> = Vec::new();
        let mut tech = pyren3d_terrain::sortie::route::GraphTech::default();
        for plan in plans {
            for q in plan.line(g) {
                if line
                    .last()
                    .is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) > 1e-6)
                {
                    line.push(q);
                }
            }
            plan.push_tech(g, &mut tech);
        }
        if line.len() < 2 {
            return None;
        }
        let mut profile =
            self.build_profile(Some(format!("Vers {name}")), &[line], Some(&tech), false)?;
        profile.off_trail_m_tech = Some(p().destination.m_tech_hors_sentier);
        (!profile.pts.is_empty()).then_some(profile)
    }

    // --- the click ------------------------------------------------------------

    /// A pointer released on the canvas in Trail · Réaliste (or the choice
    /// view): `true` when US-37 handled it (Rejeu and Course libre never
    /// reach here).
    pub(super) fn dest_click(&mut self, x: f32, y: f32, r: Release) -> bool {
        let gesture = classify(&p().destination, &r);
        self.dest.last_click = Some(
            match gesture {
                Gesture::Click => "clic",
                Gesture::Drag => "glisser",
                Gesture::Nothing => "rien",
            }
            .to_string(),
        );
        if gesture != Gesture::Click {
            return true;
        }
        let panel = self.label_layout.selected().is_some()
            || self.refuge_state.selected.is_some()
            || self.track_is_open()
            || crate::photos::card_open()
            || self.dest_card_open();
        let water = self.dest_pick_water(x, y);
        let under = Under {
            panel_open: panel,
            water: water.is_some(),
            track: self.pick_track(x, y).is_some(),
            trail: self.pick_trail(x, y).is_some(),
            terrain: self.terrain_under(f64::from(x), f64::from(y)).is_some(),
            ..Under::default()
        };
        match resolve(&under) {
            Effect::ClosePanel => {
                crate::overlay::request_select(None);
                self.open_refuge(None);
                if self.track_is_open() {
                    crate::tracks::push(crate::tracks::TrackAction::CloseCard);
                }
                crate::photos::push(crate::photos::PhotoAction::Close);
                self.dest_close_card();
            }
            Effect::PinWater => {
                if let Some(i) = water {
                    self.dest_pin_water(i, None);
                }
            }
            Effect::PinTrack | Effect::PinTrail | Effect::PinTerrain => {
                let Some(hit) = self.terrain_under(f64::from(x), f64::from(y)) else {
                    return true;
                };
                let trail = self.pick_trail(x, y);
                let kind = if under.track {
                    "trace"
                } else if trail.is_some() {
                    "sentier"
                } else {
                    "terrain"
                };
                // A pin on a trail is hooked onto it (the 8 px of the pick
                // may be metres away on the ground).
                let q = match trail.filter(|_| kind == "sentier") {
                    Some(i) => self.dest_on_way(i, [hit[0], hit[2]]),
                    None => [hit[0], hit[2]],
                };
                self.dest_pin_at(q, kind, trail, None, None);
            }
            Effect::OutOfDem => {
                ui::show_pill(
                    pyren3d_terrain::destination::click::OUT_OF_DEM,
                    3.0,
                    false,
                    now_s(),
                );
            }
            _ => {}
        }
        true
    }

    /// The nearest point of way `i` (draped geometry) to `q`.
    fn dest_on_way(&self, i: usize, q: [f64; 2]) -> [f64; 2] {
        let Some(pts) = self.trail_state.world.get(i) else {
            return q;
        };
        let mut best = (f64::INFINITY, q);
        for w in pts.windows(2) {
            let a = [f64::from(w[0][0]), f64::from(w[0][2])];
            let b = [f64::from(w[1][0]), f64::from(w[1][2])];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 {
                (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let c = [a[0] + dx * t, a[1] + dy * t];
            let d = (c[0] - q[0]).hypot(c[1] - q[1]);
            if d < best.0 {
                best = (d, c);
            }
        }
        best.1
    }

    /// A water point within 500 m under the pointer.
    fn dest_pick_water(&self, x: f32, y: f32) -> Option<usize> {
        let feet = self.dest_feet();
        let vis = p().hydratation.visible_m;
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let aspect = self.gpu_aspect();
        let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
        let (vp, _) = self.camera.matrices(aspect, ground);
        self.water
            .local
            .iter()
            .enumerate()
            .filter(|(_, q)| (q[0] - feet[0]).hypot(q[1] - feet[1]) <= vis)
            .filter_map(|(i, q)| {
                let g = ground_height(&self.layout, &self.heights, q[0], q[1])?;
                let s = project_css(
                    vp,
                    Vec3::new(q[0] as f32, g + MARKER_LIFT_M, q[1] as f32),
                    css_w,
                    css_h,
                )?;
                let d = (s.0 - x).hypot(s.1 - y);
                (d <= WATER_PICK_PX).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The name of a terrain point: a toponym within 200 m, else « Point à
    /// 2 640 m ».
    fn dest_place_name(&self, q: [f64; 2]) -> String {
        let projection = self.layout.projection;
        let mut best: Option<(f64, String)> = None;
        let mut consider = |d: f64, name: &str| {
            if d <= 200.0 && best.as_ref().is_none_or(|b| d < b.0) && !name.is_empty() {
                best = Some((d, name.to_string()));
            }
        };
        for peak in &self.peaks {
            let (x, y) = projection.to_local(peak.lon, peak.lat);
            consider((x - q[0]).hypot(y - q[1]), &peak.name_es);
        }
        for r in &self.refuge_state.refuges {
            let (x, y) = projection.to_local(r.lon, r.lat);
            consider((x - q[0]).hypot(y - q[1]), &r.name);
        }
        for (i, w) in self.water.local.iter().enumerate() {
            if let Some(n) = self.water.points[i].name.as_deref() {
                consider((w[0] - q[0]).hypot(w[1] - q[1]), n);
            }
        }
        match best {
            Some((_, n)) => n,
            None => {
                let h = ground_height(&self.layout, &self.heights, q[0], q[1]).unwrap_or(0.0);
                format!("Point à {}\u{202f}m", thousands(f64::from(h)))
            }
        }
    }

    fn dest_pin_water(&mut self, i: usize, note: Option<String>) {
        let Some(q) = self.water.local.get(i).copied() else {
            return;
        };
        let name = self.water.points[i].title();
        self.dest_pin_at(q, "eau", None, Some(i), None);
        if let Some(pin) = self.dest.pin.as_mut() {
            pin.name = name;
            // « Aller remplir · 3 min ».
            if let (Some(n), Ok(r)) = (note, &pin.result) {
                pin.note = Some(format!("{n} · {}", duration(r.outcome.plan.time_s)));
            }
        }
    }

    /// Poses the provisional pin and computes its route (never moves the
    /// runner, never starts the run, D37-3).
    fn dest_pin_at(
        &mut self,
        q: [f64; 2],
        kind: &'static str,
        trail: Option<usize>,
        water: Option<usize>,
        note: Option<String>,
    ) {
        if self.trail.physio.is_none() {
            return;
        }
        let name = match trail.and_then(|i| self.trail_state.trails.get(i)) {
            Some(t) if kind == "sentier" => {
                let grade = t.difficulty.grade().unwrap_or("non coté");
                format!("{} · {}", t.title(), grade)
            }
            _ => self.dest_place_name(q),
        };
        let from = self.dest_feet();
        let zone = self.trail_run().map_or(2, |r| r.rt.control.target);
        let result = self
            .dest_plan(from, &[q], &HashSet::new())
            .map(|mut o| o.remove(0));
        let result = match result {
            Ok(o) => {
                let g = self.dest.graph.as_ref().expect("graph");
                let line = o.plan.line(g);
                let off = o.plan.off_spans(g);
                let plan = o.plan.clone();
                let profile = self.dest_profile(&name, &[&plan]);
                Ok(Routed {
                    outcome: o,
                    profile,
                    line,
                    off,
                    eta: None,
                    eta_failed: false,
                    eta_stop: None,
                })
            }
            Err(e) => {
                self.dest.last_refusal = Some(e.text());
                Err(e)
            }
        };
        self.dest.pin = Some(Pin {
            pos: q,
            name,
            kind,
            trail,
            water,
            result,
            zone,
            note,
            source: None,
        });
        self.dest.pin_menu = None;
        self.dest.menu_open = false;
        self.dest.arrival = None;
        self.dest.segs_key.clear();
        self.dest_start_eta();
        if self.dest.pin.as_ref().is_some_and(|p| p.result.is_ok()) {
            ui::show_pill(PIN_POSED, 3.0, false, now_s());
        }
    }

    /// The preview's simulation, from the run's state now.
    fn dest_start_eta(&mut self) {
        self.dest.eta = None;
        let Some(profile) = self
            .dest
            .pin
            .as_ref()
            .and_then(|p| p.result.as_ref().ok())
            .and_then(|r| r.profile.clone())
        else {
            return;
        };
        let Some(run) = self.trail_run() else {
            return;
        };
        let f = self.trail_feet();
        let (sunset, start) = self.dest_sun();
        let weather = (!run.started()).then(|| self.sim_weather(None, start));
        self.dest.eta = Some(EtaRun::new(
            run,
            Some(profile),
            [f[0], f[2], f[1]],
            start,
            weather,
            sunset,
        ));
        self.dest.eta_ms = 0.0;
    }

    // --- the actions of the card -----------------------------------------------

    fn dest_close_card(&mut self) {
        self.dest.pin = None;
        self.dest.pin_menu = None;
        self.dest.menu_open = false;
        self.dest.arrival = None;
        self.dest.eta = None;
        self.dest.segs_key.clear();
    }

    /// « Aller ici » / « Remplacer la destination » / « Aller au plus près ».
    fn dest_go(&mut self, nearest: bool) {
        let Some(pin) = self.dest.pin.take() else {
            return;
        };
        // « Aller ici » from the choice view: back to the runner and go.
        self.dest_choose(false);
        let Ok(r) = &pin.result else {
            self.dest.pin = Some(pin);
            return;
        };
        if r.outcome.blocked.is_some() && !nearest {
            self.dest.pin = Some(pin);
            return;
        }
        let (stop_pos, plan) = match (&r.outcome.blocked, nearest) {
            (Some(b), true) => match &b.nearest {
                Some(n) => {
                    let g = self.dest.graph.as_ref().expect("graph");
                    (*n.line(g).last().expect("line"), n.clone())
                }
                None => {
                    self.dest.pin = Some(pin);
                    return;
                }
            },
            _ => (r.outcome.pin, r.outcome.plan.clone()),
        };
        let estimate = r
            .eta
            .map(f64::from)
            .filter(|_| !nearest)
            .unwrap_or(plan.time_s);
        let simulated = r.eta.is_some() && !nearest;
        let name = pin.name.clone();
        let clock = self.dest_clock();
        if self.dest.guide.start.is_none() || self.trail_run().is_some_and(|r| !r.started()) {
            self.dest.guide.start = Some(self.dest_feet());
        }
        self.dest.guide.go(
            vec![Stop {
                pos: stop_pos,
                name: name.clone(),
            }],
            clock,
            estimate,
            simulated,
        );
        let line_end = self
            .dest
            .graph
            .as_ref()
            .map(|g| plan.line(g))
            .unwrap_or_default();
        self.dest_close_card();
        let profile = self.dest_profile(&name, &[&plan]);
        self.dest_launch(profile, vec![plan.length_m()], &line_end, estimate);
    }

    /// Follows `profile` as the run's route and starts (or keeps) the
    /// autoplay: ×1 from the manual or « Prête », the current multiplier in
    /// an autoplay (D37-12).
    fn dest_launch(
        &mut self,
        profile: Option<RouteProfile>,
        ends: Vec<f64>,
        line: &[[f64; 2]],
        estimate: f64,
    ) {
        let Some(profile) = profile else {
            ui::show_pill(&Refusal::NoRoute.text(), 3.0, false, now_s());
            return;
        };
        let now = now_s();
        let running_auto = self
            .trail_run()
            .is_some_and(|r| r.auto && r.phase == Phase::Running);
        let mult = go_multiplier(running_auto, self.sortie.mult_index);
        if mult != self.sortie.mult_index {
            // ×1 without overwriting the remembered multiplier (Y keeps it).
            self.sortie.mult_index = mult;
        }
        let g_off = self
            .dest
            .graph
            .as_ref()
            .map(|_| Vec::new())
            .unwrap_or_default();
        self.dest.guide.set_ends(ends);
        self.dest.active = Some(Active {
            line: line.to_vec(),
            off: g_off,
            total_m: profile.total_m(),
            estimate_s: estimate,
        });
        self.dest.segs_key.clear();
        self.sortie_follow_profile(profile, now);
        self.dest.guide_eta_due = true;
    }

    /// The active route recomputed from the runner through the stops left
    /// (resume after the hand was taken back, a waypoint added or removed).
    pub(super) fn dest_recompute(&mut self) -> bool {
        let stops: Vec<[f64; 2]> = self.dest.guide.stops.iter().map(|s| s.pos).collect();
        if stops.is_empty() {
            return false;
        }
        let from = self.dest_feet();
        let outcomes = match self.dest_plan(from, &stops, &HashSet::new()) {
            Ok(o) => o,
            Err(e) => {
                ui::show_pill(&e.text(), 4.0, false, now_s());
                return false;
            }
        };
        let plans: Vec<Plan> = outcomes.into_iter().map(|o| o.plan).collect();
        let mut ends = Vec::new();
        let mut d = 0.0;
        for pl in &plans {
            d += pl.length_m();
            ends.push(d);
        }
        let refs: Vec<&Plan> = plans.iter().collect();
        let name = self
            .dest
            .guide
            .destination()
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let line: Vec<[f64; 2]> = self
            .dest
            .graph
            .as_ref()
            .map(|g| plans.iter().flat_map(|pl| pl.line(g)).collect())
            .unwrap_or_default();
        let off = self
            .dest
            .graph
            .as_ref()
            .map(|g| {
                let mut base = 0.0;
                let mut out = Vec::new();
                for pl in &plans {
                    for (a, b) in pl.off_spans(g) {
                        out.push((a + base, b + base));
                    }
                    base += pl.length_m();
                }
                out
            })
            .unwrap_or_default();
        let profile = self.dest_profile(&name, &refs);
        let estimate = plans.iter().map(|pl| pl.time_s).sum();
        self.dest.guide.kept = false;
        self.dest_launch(profile, ends, &line, estimate);
        if let Some(a) = self.dest.active.as_mut() {
            a.off = off;
        }
        true
    }

    /// « Ajouter une étape »: at the end of the list, the route recomputed.
    fn dest_add_step(&mut self) {
        let Some(pin) = self.dest.pin.take() else {
            return;
        };
        let stop = Stop {
            pos: pin
                .result
                .as_ref()
                .map(|r| r.outcome.pin)
                .unwrap_or(pin.pos),
            name: pin.name.clone(),
        };
        match self.dest.guide.add_step(stop, p().destination.etapes_max) {
            Ok(()) => {
                self.dest_close_card();
                if self.trail_run().is_some_and(|r| r.auto) {
                    self.dest_recompute();
                } else {
                    self.dest.guide.kept = true;
                }
            }
            Err(e) => {
                ui::show_pill(e, 3.0, false, now_s());
                self.dest.pin = Some(pin);
            }
        }
    }

    /// « × Annuler » (never Échap, D37-14).
    fn dest_cancel(&mut self) {
        let clock = self.dest_clock();
        let autoplay = self
            .trail_run()
            .is_some_and(|r| r.auto && matches!(r.phase, Phase::Running | Phase::Paused));
        let fallback = self.sortie.route.is_some() || self.sortie_active_track().is_some();
        let effect = self.dest.guide.cancel(clock, fallback, autoplay);
        self.dest.active = None;
        self.dest.pin_menu = None;
        self.dest.segs_key.clear();
        self.dest.guide_eta = None;
        let now = now_s();
        match effect {
            Cancel::Fallback => self.sortie_follow_fallback(now),
            Cancel::Pause => {
                if let Some(run) = self.trail_run_mut() {
                    run.set_auto(false, 1.0);
                    run.pause();
                    run.follow_route(None);
                }
                ui::show_pill(CANCELLED_PILL, 6.0, false, now);
            }
            Cancel::Nothing => {
                if let Some(run) = self.trail_run_mut() {
                    if !run.auto {
                        run.follow_route(None);
                    }
                }
            }
        }
    }

    /// « Revenir au départ » (`other`: « Autre chemin »).
    fn dest_back(&mut self, other: bool) {
        let Some(start) = self.dest.guide.start else {
            return;
        };
        let travelled: HashSet<usize> = if other {
            self.dest_travelled()
        } else {
            HashSet::new()
        };
        let from = self.dest_feet();
        let Ok(mut o) = self.dest_plan(from, &[start], &travelled) else {
            ui::show_pill(&Refusal::NoRoute.text(), 3.0, false, now_s());
            return;
        };
        let o = o.remove(0);
        let clock = self.dest_clock();
        self.dest.guide.go(
            vec![Stop {
                pos: start,
                name: "Départ de la sortie".into(),
            }],
            clock,
            o.plan.time_s,
            false,
        );
        let line = self
            .dest
            .graph
            .as_ref()
            .map(|g| o.plan.line(g))
            .unwrap_or_default();
        self.dest_close_card();
        let profile = self.dest_profile("Départ de la sortie", &[&o.plan]);
        self.dest_launch(profile, vec![o.plan.length_m()], &line, o.plan.time_s);
    }

    /// Edges the run went along (« Autre chemin »): every edge within 8 m
    /// of a sample.
    fn dest_travelled(&self) -> HashSet<usize> {
        let mut out = HashSet::new();
        let (Some(g), Some(run)) = (self.dest.graph.as_ref(), self.trail_run()) else {
            return out;
        };
        for q in run.samples.iter().step_by(10) {
            if let Some(a) = g.nearest([q.x, q.y], 8.0) {
                out.insert(a.edge);
            }
        }
        out
    }

    /// Both « Revenir au départ » times for the arrival card.
    fn dest_back_times(&mut self) -> Option<(u32, Option<u32>)> {
        let start = self.dest.guide.start?;
        let from = self.dest_feet();
        let same = self.dest_plan(from, &[start], &HashSet::new()).ok()?;
        let travelled = self.dest_travelled();
        let other = self.dest_plan(from, &[start], &travelled).ok();
        let s = same[0].plan.time_s as u32;
        let o = other
            .filter(|o| o[0].plan.edges != same[0].plan.edges)
            .map(|o| o[0].plan.time_s as u32);
        Some((s, o))
    }

    // --- guidance hooks (called by app_sortie) ------------------------------

    /// The run is over: the destination goes with it (its bilan was
    /// written).
    pub(super) fn dest_reset(&mut self) {
        self.dest.guide = Guide::default();
        self.dest.active = None;
        self.dest.arrival = None;
        self.dest.guide_eta = None;
        self.dest.eta_guide = None;
        self.dest.pin_menu = None;
        self.dest.segs_key.clear();
    }

    /// A direction key or « Manuel » during the guidance: kept.
    pub(super) fn dest_take_back(&mut self) {
        self.dest.guide.take_back();
        self.dest.segs_key.clear();
    }

    /// What Y / « Autoplay » follows (D37-13; D32-6: nothing → message,
    /// Découvrir not opened).
    pub(super) fn dest_follow_kind(&self) -> Follow {
        follow(
            self.dest_active(),
            self.sortie.route.is_some(),
            self.sortie_active_track().is_some(),
        )
    }

    pub(super) fn dest_nothing_pill(&self) {
        ui::show_pill(NOTHING_TO_FOLLOW, 6.0, false, now_s());
    }

    // --- the frame ------------------------------------------------------------

    /// Once per frame (before the bar and the dock are painted).
    pub(super) fn dest_frame(&mut self, view_proj: Mat4) {
        if !self.dest.wired {
            self.dest.wired = true;
            wire();
        }
        let realistic = self.trail_realiste_active() && self.mode == CameraMode::Trail;
        for (kind, value) in ACTIONS.with(|a| std::mem::take(&mut *a.borrow_mut())) {
            self.dest_action(&kind, &value);
        }
        if !realistic {
            if self.dest.pin.is_some() || self.dest.choosing.is_some() {
                self.dest_close_card();
                self.dest.choosing = None;
            }
            if !self.dest.segs_key.is_empty() {
                self.dest.segs_key.clear();
                self.gpu.set_destination_route(&[]);
            }
            paint_html("dest-card", None, &mut self.dest.card);
            paint_html("actions-rail", None, &mut self.dest.rail);
            set_root_px("--ux-rail-top", None);
            self.dest_paint_pins(view_proj, false);
            ESC.with(|e| e.set(false));
            self.dest_publish();
            return;
        }
        self.dest_fiche();
        self.dest_eta_frame();
        self.dest_progress();
        self.dest_jk();
        self.dest_upload();
        let hidden = self.trail_realiste_hidden();
        self.dest_paint_pins(view_proj, !hidden);
        self.dest_paint_card(view_proj, !hidden);
        self.dest_paint_rail(!hidden);
        ESC.with(|e| e.set(self.dest_card_open() || self.dest_choosing()));
        self.dest_publish();
    }

    /// A summit or refuge card opened in the Réaliste: its pin and route,
    /// with « Aller ici » and the arrival time (D37-5).
    fn dest_fiche(&mut self) {
        let sig = if let Some(id) = self.label_layout.selected() {
            Some(format!("sommet:{id}"))
        } else {
            self.refuge_state.selected.map(|i| format!("refuge:{i}"))
        };
        if sig == self.dest.fiche {
            return;
        }
        self.dest.fiche = sig.clone();
        let Some(sig) = sig else {
            if self.dest.pin.as_ref().is_some_and(|p| p.source.is_some()) {
                self.dest_close_card();
            }
            return;
        };
        let projection = self.layout.projection;
        let (q, name, kind) = if let Some(id) = sig.strip_prefix("sommet:") {
            let Some(peak) = self.peaks.iter().find(|p| p.id.to_string() == id) else {
                return;
            };
            let (x, y) = projection.to_local(peak.lon, peak.lat);
            ([x, y], peak.name_es.clone(), "sommet")
        } else {
            let i: usize = sig[7..].parse().unwrap_or(0);
            let Some(r) = self.refuge_state.refuges.get(i) else {
                return;
            };
            let (x, y) = projection.to_local(r.lon, r.lat);
            ([x, y], r.name.clone(), "refuge")
        };
        self.dest_pin_at(q, kind, None, None, None);
        if let Some(pin) = self.dest.pin.as_mut() {
            pin.name = name;
            pin.source = Some(sig);
        }
    }

    /// The simulations, time-sliced.
    fn dest_eta_frame(&mut self) {
        let t0 = super::now_ms();
        if let Some(job) = self.dest.eta.as_mut() {
            while !job.done && super::now_ms() - t0 < SLICE_MS {
                job.run(200);
            }
            self.dest.eta_ms += super::now_ms() - t0;
            if job.done {
                let total = job.total_s();
                let stop = self.dest.eta.take().and_then(|j| j.stop);
                if let Some(r) = self.dest.pin.as_mut().and_then(|p| p.result.as_mut().ok()) {
                    r.eta = total;
                    r.eta_failed = total.is_none();
                    r.eta_stop = stop;
                }
            }
        }
        // The guidance: every 60 simulated seconds, and after an event.
        let Some(run) = self.trail_run() else {
            return;
        };
        let active = self.dest.guide.active() && run.auto && run.route.is_some();
        if !active {
            self.dest.eta_guide = None;
            return;
        }
        let every = p().destination.recalcul_eta_s as u32;
        let due = self.dest.guide_eta_due || run.clock_s >= self.dest.guide_eta_at + every.max(1);
        if due && self.dest.eta_guide.is_none() && run.phase == Phase::Running {
            let f = self.trail_feet();
            let job = EtaRun::new(run, None, [f[0], f[2], f[1]], 0.0, None, None);
            self.dest.eta_guide = Some(job);
            self.dest.guide_eta_due = false;
        }
        let t1 = super::now_ms();
        if let Some(job) = self.dest.eta_guide.as_mut() {
            while !job.done && super::now_ms() - t1 < SLICE_MS {
                job.run(200);
            }
            if job.done {
                let from = job.from_s;
                let total = job.total_s();
                self.dest.eta_guide = None;
                if let Some(t) = total {
                    self.dest.guide_eta = Some(t);
                    self.dest.guide_eta_at = from;
                    // The ≈ recorded at « Aller ici » is replaced once.
                    let rows = &self.dest.guide.bilan.rows;
                    if let Some(r) = rows.last().filter(|r| !r.simulated && r.go_s == from) {
                        let _ = r;
                        self.dest.guide.refine(f64::from(t));
                    }
                }
            }
        }
    }

    /// Waypoints passed (no pause) and the arrival at the last stop.
    fn dest_progress(&mut self) {
        let Some((cursor, clock, arrived, auto)) = self
            .trail_run()
            .map(|r| (r.cursor_d, r.clock_s, r.arrived, r.auto))
        else {
            return;
        };
        if !self.dest.guide.active() {
            return;
        }
        if auto || arrived {
            for text in self.dest.guide.progress(cursor, clock) {
                ui::show_pill(&text, 3.0, false, now_s());
            }
        }
        if arrived && self.dest.guide.stops.len() == 1 && !self.dest.guide.kept {
            if let Some(name) = self.dest.guide.arrive(clock) {
                ui::show_pill(
                    &format!("Arrivée · {name} · X pour terminer, Espace pour continuer à la main"),
                    8.0,
                    false,
                    now_s(),
                );
                self.dest.arrival = Some(name);
                self.dest.active = None;
                self.dest.segs_key.clear();
                self.dest.back = self.dest_back_times();
            }
        }
    }

    /// J / K: the piloted control gets the accent for 300 ms (D37-20).
    fn dest_jk(&mut self) {
        let j = self.keys.contains("KeyJ");
        let k = self.keys.contains("KeyK");
        if (j && !self.dest.jk_prev.0) || (k && !self.dest.jk_prev.1) {
            let auto = self.trail_run().is_some_and(|r| r.auto && r.started());
            let target = match act::jk_drives(auto) {
                act::JkDrives::Effort => "ef-block",
                act::JkDrives::Time => "so-time",
            };
            self.dest.jk_flash = Some((target, now_s() + JK_FLASH_S));
            if !auto {
                if let Some(run) = self.trail_run_mut() {
                    run.relance = false;
                }
            }
            self.dest.guide_eta_due = true;
        }
        self.dest.jk_prev = (j, k);
        let flash = self.dest.jk_flash.filter(|(_, until)| now_s() < *until);
        for id in ["ef-block", "so-time"] {
            if let Some(el) = element(id) {
                let on = flash.is_some_and(|(t, _)| t == id);
                let _ = el.class_list().toggle_with_force("is-jk", on);
            }
        }
    }

    // --- rendering --------------------------------------------------------------

    /// The route ribbon: preview 70 %, active 85 %, travelled 50 %, off
    /// trail dashed 6 / 4 px, the kept destination at 50 % (D37-17); in the
    /// accent with the #0B1018 casing, whatever the « Sentiers » layer.
    fn dest_upload(&mut self) {
        let cursor = self.trail_run().map_or(0.0, |r| r.cursor_d);
        let key = format!(
            "{}|{}|{}|{}",
            self.dest
                .pin
                .as_ref()
                .map_or(0, |p| p.result.is_ok() as u8 + 1),
            self.dest.active.as_ref().map_or(0.0, |a| a.total_m) as i64,
            (cursor / 10.0) as i64,
            self.dest.guide.kept
        );
        if key == self.dest.segs_key {
            return;
        }
        self.dest.segs_key = key;
        let mut segs = Vec::new();
        if let Some(Ok(r)) = self.dest.pin.as_ref().map(|p| &p.result) {
            self.push_dest_line(&mut segs, &r.line, &r.off, 0.0, 0.70);
        }
        if let Some(a) = self.dest.active.as_ref() {
            let kept = self.dest.guide.kept;
            let alpha = if kept { 0.5 } else { 0.85 };
            // Travelled part at 50 %, the rest at 85 %.
            let (done, rest) = split_line(&a.line, if kept { 0.0 } else { cursor });
            self.push_dest_line(&mut segs, &done, &[], 0.0, 0.5);
            let off: Vec<(f64, f64)> = a
                .off
                .iter()
                .map(|(s, e)| (s - cursor, e - cursor))
                .collect();
            self.push_dest_line(&mut segs, &rest, &off, 0.0, alpha);
        }
        self.gpu.set_destination_route(&segs);
    }

    fn push_dest_line(
        &self,
        out: &mut Vec<TrailSegment>,
        line: &[[f64; 2]],
        off: &[(f64, f64)],
        _from: f64,
        alpha: f32,
    ) {
        if line.len() < 2 {
            return;
        }
        let colour = hex_to_linear_rgba(ACCENT, alpha);
        // Split into solid and dashed runs by distance along the line.
        let mut d = 0.0;
        let mut run: Vec<[f32; 3]> = Vec::new();
        let mut run_off = false;
        let mut last_h = 0.0f32;
        let flush = |pts: &mut Vec<[f32; 3]>, dashed: bool, out: &mut Vec<TrailSegment>| {
            if pts.len() >= 2 {
                let first = out.len();
                push_trail_segments(out, pts, Difficulty::T2, 0.0);
                for s in &mut out[first..] {
                    s.style = if dashed {
                        [ROUTE_PX, 6.0, 4.0, 1.0]
                    } else {
                        [ROUTE_PX, 0.0, 0.0, 0.0]
                    };
                    s.color = colour;
                }
            }
            let keep = pts.last().copied();
            pts.clear();
            if let Some(k) = keep {
                pts.push(k);
            }
        };
        let is_off = |d: f64| off.iter().any(|(a, b)| d >= *a - 1e-6 && d <= *b + 1e-6);
        for w in line.windows(2) {
            let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = ((len / DRAW_STEP_M).ceil() as usize).max(1);
            for k in 0..n {
                let t = k as f64 / n as f64;
                let x = w[0][0] + (w[1][0] - w[0][0]) * t;
                let y = w[0][1] + (w[1][1] - w[0][1]) * t;
                let dd = d + len * t;
                let o = is_off(dd + len / n as f64 * 0.5);
                if o != run_off && run.len() >= 2 {
                    flush(&mut run, run_off, out);
                }
                run_off = o;
                let h = ground_height(&self.layout, &self.heights, x, y).unwrap_or(last_h);
                last_h = h;
                run.push([x as f32, h + RIBBON_LIFT_M, y as f32]);
            }
            d += len;
        }
        if let Some(q) = line.last() {
            let h = ground_height(&self.layout, &self.heights, q[0], q[1]).unwrap_or(last_h);
            run.push([q[0] as f32, h + RIBBON_LIFT_M, q[1] as f32]);
        }
        flush(&mut run, run_off, out);
    }

    /// The pins (DOM): the provisional one (outline), the active stops
    /// (filled, numbered); 50 % behind a ridge; hidden with the HUD (U).
    fn dest_paint_pins(&mut self, view_proj: Mat4, visible: bool) {
        let mut want: Vec<([f64; 2], String, &'static str)> = Vec::new();
        if visible {
            if let Some(pin) = &self.dest.pin {
                let pos = pin.result.as_ref().map_or(pin.pos, |r| r.outcome.pin);
                let class = if pin.result.is_ok() {
                    "dp is-preview"
                } else {
                    "dp is-refused"
                };
                want.push((pos, String::new(), class));
            }
            let n = self.dest.guide.stops.len();
            for (i, s) in self.dest.guide.stops.iter().enumerate() {
                let label = if n > 1 && i + 1 < n {
                    (i + 1).to_string()
                } else {
                    String::new()
                };
                let class = if self.dest.guide.kept {
                    "dp is-active is-kept"
                } else {
                    "dp is-active"
                };
                want.push((s.pos, label, class));
            }
        }
        let Some(host) = element("dest-pins") else {
            return;
        };
        while self.dest.pins.len() < want.len() {
            let Some(el) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.create_element("button").ok())
            else {
                return;
            };
            let _ = el.set_attribute("type", "button");
            let _ = host.append_child(&el);
            self.dest.pins.push(el);
        }
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let eye = self.camera.position;
        let layout = &self.layout;
        let heights = &self.heights;
        let sample = |x: f64, y: f64| ground_height(layout, heights, x, y);
        for (i, el) in self.dest.pins.iter().enumerate() {
            let Some((q, label, class)) = want.get(i) else {
                let _ = el.set_attribute("hidden", "");
                continue;
            };
            let g = sample(q[0], q[1]).unwrap_or(0.0);
            let at = project_css(
                view_proj,
                Vec3::new(q[0] as f32, g + MARKER_LIFT_M, q[1] as f32),
                css_w,
                css_h,
            );
            let Some((x, y)) = at else {
                let _ = el.set_attribute("hidden", "");
                continue;
            };
            let behind = occluded_by_ridge([eye.x, eye.y, eye.z], q[0], q[1], g, sample);
            let class = if behind {
                format!("{class} is-behind")
            } else {
                class.to_string()
            };
            let _ = el.remove_attribute("hidden");
            if el.get_attribute("class").as_deref() != Some(class.as_str()) {
                let _ = el.set_attribute("class", &class);
            }
            let stop = if class.contains("is-active") {
                (i - usize::from(self.dest.pin.is_some())).to_string()
            } else {
                String::new()
            };
            let _ = el.set_attribute("data-dest", "pin");
            let _ = el.set_attribute("data-i", &stop);
            let _ = el.set_attribute(
                "aria-label",
                if stop.is_empty() {
                    "Épingle provisoire"
                } else {
                    "Épingle de destination"
                },
            );
            if el.text_content().as_deref() != Some(label.as_str()) {
                el.set_text_content(Some(label));
            }
            let style = format!("left:{x:.1}px;top:{y:.1}px");
            if el.get_attribute("style").as_deref() != Some(style.as_str()) {
                let _ = el.set_attribute("style", &style);
            }
        }
    }

    /// The scene time now and the sunset, Unix s.
    fn dest_sun(&self) -> (Option<f64>, f64) {
        let start = self
            .refuge_start_override()
            .unwrap_or(self.scene_unix_ms() / 1_000.0);
        let lat = self.layout.projection.center_lat_deg;
        let lon = self.layout.projection.center_lon_deg;
        (
            pyren3d_terrain::trail_mode::daylight::sun_times(start * 1_000.0, lat, lon)
                .map(|(_, set)| set / 1_000.0),
            start,
        )
    }

    /// « 12:14 » at `s` simulated seconds from now.
    /// US-33 (S-3a): the night banner for an arrival `s` simulated seconds
    /// from now (`approx`: immediate estimate), from the ephemeris of the
    /// arrival's day at the simulated date.
    pub(super) fn dest_night(&self, s: f64, approx: bool) -> Option<String> {
        let now = match self.trail_run().filter(|r| r.started()) {
            Some(r) => r.scene_unix_s(),
            None => self.dest_sun().1,
        };
        let at = now + s;
        let lat = self.layout.projection.center_lat_deg;
        let lon = self.layout.projection.center_lon_deg;
        let sun = pyren3d_terrain::trail_mode::daylight::sun_times(at * 1_000.0, lat, lon)
            .map(|(rise, set)| (rise / 1_000.0, set / 1_000.0));
        dui::night_arrival_text(at, sun, approx)
    }

    fn dest_clock_text(&self, s: f64) -> (String, bool) {
        let now = match self.trail_run().filter(|r| r.started()) {
            Some(r) => r.scene_unix_s(),
            None => self.dest_sun().1,
        };
        let at = now + s;
        let c = pyren3d_terrain::fantome::tz::paris_civil(at as i64);
        let late = self.dest_sun().0.is_some_and(|set| at > set);
        (format!("{}:{:02}", c.h, c.mi), late)
    }

    fn dest_preview_view(&mut self) -> Option<dui::Preview> {
        if let Some(name) = self.dest.arrival.clone() {
            let back = self
                .dest
                .back
                .map(|(s, o)| (duration(f64::from(s)), o.map(|o| duration(f64::from(o)))));
            return Some(dui::Preview {
                kicker: "ARRIVÉE".into(),
                title: name,
                arrival_card: true,
                back: back.or(Some((String::new(), None))),
                coords: String::new(),
                ..dui::Preview::default()
            });
        }
        if let Some(i) = self.dest.pin_menu {
            let s = self.dest.guide.stops.get(i)?;
            let is_dest = i + 1 == self.dest.guide.stops.len();
            return Some(dui::Preview {
                kicker: if is_dest {
                    "DESTINATION".into()
                } else {
                    format!("ÉTAPE {}", i + 1)
                },
                title: s.name.clone(),
                pin_menu: Some((i, is_dest)),
                active: true,
                back: (is_dest && self.dest.guide.start.is_some()).then(|| (String::new(), None)),
                ..dui::Preview::default()
            });
        }
        let pin = self.dest.pin.as_ref()?;
        let active = self.dest.guide.active();
        let started = self.trail_run().is_some_and(|r| r.started());
        let (lon, lat) = self.layout.projection.to_wgs84(pin.pos[0], pin.pos[1]);
        let coords = format!("{lat:.5}, {lon:.5}");
        let h = ground_height(&self.layout, &self.heights, pin.pos[0], pin.pos[1]).unwrap_or(0.0);
        let mut v = dui::Preview {
            kicker: "APERÇU DE DESTINATION".into(),
            title: pin.name.clone(),
            active,
            can_step: active,
            menu_open: self.dest.menu_open,
            ghost_ready: !started,
            coords,
            fiche: pin.source.as_ref().map(|s| {
                if s.starts_with("sommet") {
                    "Fiche du sommet".to_string()
                } else {
                    "Fiche du refuge".to_string()
                }
            }),
            ..dui::Preview::default()
        };
        match &pin.result {
            Err(e) => {
                v.refusal = Some(e.text());
                v.sub = format!("{}\u{202f}m", thousands(f64::from(h)));
            }
            Ok(r) => {
                let o = &r.outcome;
                let plan = &o.plan;
                let mut sub = vec![format!("{}\u{202f}m", thousands(f64::from(h)))];
                if plan.off_m > 0.5 {
                    sub.push(format!("hors sentier {}", km(plan.off_m)));
                    sub.push(format!("pente max {:.0}°", plan.max_off_slope_deg));
                }
                v.sub = sub.join(" · ");
                let (total, simulated) = match r.eta {
                    Some(t) => (f64::from(t), true),
                    None => (plan.time_s, false),
                };
                v.duration = duration(total);
                let (clock, _late) = self.dest_clock_text(total);
                v.night = self.dest_night(total, !simulated);
                v.arrival = if simulated {
                    format!("arrivée {clock} (heure simulée)")
                } else {
                    format!("arrivée ≈ {clock} (heure simulée)")
                };
                v.facts = format!(
                    "{} · D+ {:.0}\u{202f}m · D\u{2212} {:.0}\u{202f}m · effort Z{}",
                    km(plan.length_m()),
                    plan.ascent_m,
                    plan.descent_m,
                    pin.zone
                );
                v.has_trail = plan.graph_m > 0.5;
                v.has_off = plan.off_m > 0.5;
                v.trail_label = match plan
                    .last_edge()
                    .and_then(|e| self.dest.graph.as_ref().map(|g| g.edges[e].way))
                    .and_then(|w| self.trail_state.trails.get(w))
                {
                    Some(t) => format!("sentier {}", t.difficulty.grade().unwrap_or("non coté")),
                    None => "sentier".into(),
                };
                let mut warn = Vec::new();
                if let Some(n) = &o.pin_note {
                    warn.push(n.clone());
                }
                warn.extend(o.notes.iter().cloned());
                if let Some(n) = &pin.note {
                    warn.push(n.clone());
                }
                if let Some(rname) = self.sortie.route.as_ref().map(|r| r.name.clone()) {
                    if !active {
                        warn.push(format!("Remplace « {rname} » pour cette sortie"));
                    }
                }
                if let Some(b) = &o.blocked {
                    v.go_disabled = Some(b.reason.clone());
                    v.nearest = b.nearest.is_some();
                    warn.push(b.reason.clone());
                }
                v.warnings = warn;
                v.note = if simulated {
                    "Estimation simulée depuis l’état actuel · gestion auto".into()
                } else if let Some(st) = r.eta_stop.as_ref().filter(|_| r.eta_failed) {
                    format!("Estimation immédiate (≈) · {}", st.text())
                } else if r.eta_failed {
                    "Estimation immédiate (≈) · la simulation n’arrive pas".into()
                } else {
                    "Estimation immédiate (≈) · simulation en cours".into()
                };
            }
        }
        Some(v)
    }

    /// The preview card, anchored to its pin, on the side with room, never
    /// under the bar nor the rail; no focus taken (D37-24).
    fn dest_paint_card(&mut self, view_proj: Mat4, visible: bool) {
        let view = if visible {
            self.dest_preview_view()
        } else {
            None
        };
        let markup = view.as_ref().map(dui::preview_markup);
        paint_html("dest-card", markup.as_deref(), &mut self.dest.card);
        let Some(el) = element("dest-card").filter(|_| markup.is_some()) else {
            return;
        };
        let anchor = self
            .dest
            .pin
            .as_ref()
            .map(|p| p.result.as_ref().map_or(p.pos, |r| r.outcome.pin))
            .or_else(|| {
                self.dest
                    .pin_menu
                    .and_then(|i| self.dest.guide.stops.get(i).map(|s| s.pos))
            });
        let css_w = f64::from(self.canvas.client_width().max(1));
        let css_h = f64::from(self.canvas.client_height().max(1));
        let rect = el.get_bounding_client_rect();
        // US-33: the natural height is the inner card's (the box may be
        // clipped to the room above the bar, see below).
        let natural = el
            .first_element_child()
            .map_or(rect.height(), |c| c.get_bounding_client_rect().height());
        let (w, h) = (rect.width().max(250.0), natural.max(120.0));
        let bar_top = element("sortie-bar")
            .map(|b| b.get_bounding_client_rect().top())
            .filter(|t| *t > 0.0)
            .unwrap_or(css_h);
        let rail_left = element("actions-rail")
            .filter(|r| !r.has_attribute("hidden"))
            .map(|r| r.get_bounding_client_rect().left())
            .filter(|l| *l > 0.0)
            .unwrap_or(css_w);
        // US-33 (S-1): never under the « Réglages » drawer.
        let right_edge = drawer_left(css_w);
        let screen = anchor.and_then(|q| {
            let g = ground_height(&self.layout, &self.heights, q[0], q[1]).unwrap_or(0.0);
            project_css(
                view_proj,
                Vec3::new(q[0] as f32, g + MARKER_LIFT_M, q[1] as f32),
                css_w as f32,
                css_h as f32,
            )
        });
        let (mut left, mut top) = match screen {
            Some((x, y)) => {
                let (x, y) = (f64::from(x), f64::from(y));
                let right = x + 28.0;
                let left = if right + w < rail_left - 8.0 {
                    right
                } else {
                    x - 28.0 - w
                };
                (left, y - h * 0.6)
            }
            None => ((css_w - w) / 2.0, 72.0),
        };
        left = left.clamp(8.0, (right_edge - w - 8.0).max(8.0));
        top = top.clamp(56.0, (bar_top - h - 12.0).max(8.0));
        // US-33 (S-1): never on the weather pill nor a card of the right
        // column: to its left when there is room, else below it.
        let obstacles = [
            "meteo-pill",
            "refuge-card",
            "fiche",
            "photo-card",
            "trail-card",
            "track-card",
            "summit-search",
            "profil-pill",
            "discover-toggle",
        ];
        let rects: Vec<(f64, f64, f64, f64)> = obstacles
            .iter()
            .filter_map(|id| element(id).filter(|o| !o.has_attribute("hidden")))
            .map(|o| o.get_bounding_client_rect())
            .filter(|r| r.width() > 0.0 && r.height() > 0.0)
            .map(|r| (r.left(), r.top(), r.right(), r.bottom()))
            .collect();
        let hits = |l: f64, t: f64| {
            rects
                .iter()
                .any(|&(x0, y0, x1, y1)| l < x1 && x0 < l + w && t < y1 && y0 < t + h)
        };
        let fits = |l: f64| l >= 8.0 && l + w <= right_edge - 8.0;
        if hits(left, top) {
            // Columns to try: here, the left edge, beside each obstacle. In
            // each, the card drops below what it meets; the spot with the
            // most room above the bar wins (closest to the pin on a tie).
            let mut lefts = vec![left, 8.0];
            for &(x0, _, x1, _) in &rects {
                lefts.push(x0 - w - 8.0);
                lefts.push(x1 + 8.0);
            }
            let start = top;
            let mut best: Option<(f64, f64, f64, f64)> = None;
            for l in lefts.into_iter().filter(|&l| fits(l)) {
                let mut t = start;
                for _ in 0..=rects.len() {
                    let below = rects
                        .iter()
                        .filter(|&&(x0, y0, x1, y1)| l < x1 && x0 < l + w && t < y1 && y0 < t + h)
                        .map(|&(_, _, _, y1)| y1 + 8.0)
                        .reduce(f64::max);
                    match below {
                        Some(y) => t = y,
                        None => break,
                    }
                }
                let room = (bar_top - 12.0 - t).min(h);
                if hits(l, t) || room < 120.0 {
                    continue;
                }
                let near = -(l - left).abs() - (t - start).abs();
                if best.is_none_or(|(r, n, _, _)| (room, near) > (r, n)) {
                    best = Some((room, near, l, t));
                }
            }
            if let Some((_, _, l, t)) = best {
                (left, top) = (l, t);
            }
        }
        // Below an obstacle with too little room above the bar: the card
        // keeps its place and scrolls inside.
        let room = bar_top - 12.0 - top;
        let style = if room < h {
            format!(
                "left:{left:.0}px;top:{top:.0}px;max-height:{:.0}px;overflow-y:auto",
                room.max(120.0)
            )
        } else {
            format!("left:{left:.0}px;top:{top:.0}px")
        };
        if el.get_attribute("style").as_deref() != Some(style.as_str()) {
            let _ = el.set_attribute("style", &style);
        }
    }

    // --- the effort slider and the rail -----------------------------------------

    /// The effort block of the dock (replaces the Zone block, D37-18).
    pub(super) fn dest_slider_markup(&self) -> Option<String> {
        let run = self.trail_run()?;
        let rt = &run.rt;
        let auto = run.auto && run.started();
        let a = &rt.engine.athlete;
        let b = &rt.engine.zones.bounds;
        let bpm = |z: usize| {
            let lo = a.hr_rest + b[z - 1] * (a.hr_max - a.hr_rest);
            let hi = a.hr_rest + b[z] * (a.hr_max - a.hr_rest);
            format!("{:.0}–{:.0}", lo, hi)
        };
        let e = Effort {
            target: rt.control.target,
            relance: run.relance,
            souffle: rt.state.souffle,
            souffle_empty: rt.state.souffle_empty,
        };
        // The structure stays stable: the % goes to the field `ef-rr`, the
        // actual zone to the classes (`trail_realiste_dock`).
        let reason = act::relance_reason(p(), &e).map(|_| "Souffle en recharge".to_string());
        let actual = 0;
        let minus = run.pending.is_some_and(|a| {
            matches!(
                a.kind,
                pyren3d_terrain::sortie::sim::AlertKind::SouffleTwice
            )
        });
        Some(dui::slider_markup(&dui::SliderView {
            target: rt.control.target,
            relance: run.relance,
            actual,
            bpm: [bpm(1), bpm(2), bpm(3), bpm(4), bpm(5)],
            relance_reason: reason.as_deref(),
            jk_here: !auto,
            minus_hint: minus,
        }))
    }

    /// « Souffle en recharge (18 %) » next to the slider's label.
    pub(super) fn dest_relance_text(&self) -> String {
        self.trail_run()
            .and_then(|r| {
                act::relance_reason(
                    p(),
                    &Effort {
                        target: r.rt.control.target,
                        relance: r.relance,
                        souffle: r.rt.state.souffle,
                        souffle_empty: r.rt.state.souffle_empty,
                    },
                )
            })
            .unwrap_or_default()
    }

    /// « Effort · cible Z2 » (the field of the dock).
    pub(super) fn dest_slider_head(&self) -> Option<String> {
        let run = self.trail_run()?;
        Some(dui::slider_head(run.rt.control.target, run.relance))
    }

    fn dest_effort(&mut self, value: &str) {
        let Some(run) = self.trail_run_mut() else {
            return;
        };
        let mut e = Effort {
            target: run.rt.control.target,
            relance: run.relance,
            souffle: run.rt.state.souffle,
            souffle_empty: run.rt.state.souffle_empty,
        };
        let r = match value {
            "up" => act::step(p(), &mut e, true),
            "down" => act::step(p(), &mut e, false),
            v => match Notch::parse(v) {
                Some(n) => act::press(p(), &mut e, n),
                None => return,
            },
        };
        match r {
            Ok(()) => {
                run.rt.control.set(e.target);
                run.setup.zone = e.target;
                run.relance = e.relance;
                self.dest.guide_eta_due = true;
                if let Some(pin) = self.dest.pin.as_ref() {
                    if pin.zone != e.target && pin.result.is_ok() {
                        // The preview at the new zone.
                        let (q, kind, trail, water) = (pin.pos, pin.kind, pin.trail, pin.water);
                        let name = pin.name.clone();
                        self.dest_pin_at(q, kind, trail, water, None);
                        if let Some(np) = self.dest.pin.as_mut() {
                            np.name = name;
                        }
                    }
                }
            }
            Err(reason) => ui::show_pill(&reason, 3.0, false, now_s()),
        }
    }

    /// What the rail reads (the run, the Sac, the water, the refuges).
    fn dest_rail_input(&self) -> Option<RailInput> {
        let run = self.trail_run()?;
        let rt = &run.rt;
        let h = rt.hydration.as_ref();
        let water_l = h.filter(|h| h.has_containers()).map(|h| h.water_left_l());
        let gorgee = p().hydratation.gorgee_ml / 1_000.0;
        let min = p().actions.boire_min_ml / 1_000.0;
        let want = run.loss_since_drink_l().max(min);
        let drink_l = ((want / gorgee).ceil() * gorgee).min(water_l.unwrap_or(0.0));
        let food = rt
            .fuel
            .stock
            .iter()
            .find(|s| s.left > 0)
            .map(|s| (s.nom.clone(), s.left));
        let layers = rt.thermal.as_ref().filter(|t| t.has_layers()).map(|t| {
            run.suggested_layer()
                .and_then(|(i, on)| t.layers.get(i).map(|l| (l.nom.clone(), on)))
        });
        // The same rule as the ▾ list's items (`dest_list_items`).
        let layer_choices = rt
            .thermal
            .as_ref()
            .filter(|t| !t.changing())
            .map_or(0, |t| t.layers.len());
        // The stop in progress (one at a time).
        let stop = if let Some(t) = rt.thermal.as_ref().filter(|t| t.changing()) {
            Some(StopNow {
                key: Key::Vetement,
                total_s: p().vetements.changement_s,
                left_s: t.change_left_s,
            })
        } else if let Some(g) = rt.gear.as_ref().filter(|g| g.busy()) {
            let key = match g.current.map(|c| c.0) {
                Some(GearGesture::Chausser | GearGesture::Dechausser) => Key::Crampons,
                Some(GearGesture::SortirPiolet | GearGesture::RangerPiolet { .. }) => Key::Piolet,
                _ => Key::Batons,
            };
            let total = g.current.map_or(0.0, |c| c.0.duration_s())
                + g.queue.iter().map(|q| q.duration_s()).sum::<f64>();
            Some(StopNow {
                key,
                total_s: total,
                left_s: g.left_s(),
            })
        } else if let Some(s) = rt.refuge.as_ref() {
            let total = s.access_s + s.per_unit_s * f64::from(s.units) + s.supply_s;
            Some(StopNow {
                key: Key::Ravitailler,
                total_s: total,
                left_s: (total - s.elapsed_s).max(0.0),
            })
        } else if let Some(h) = h.filter(|h| h.refilling()) {
            let total = (h.refill_left_s / p().hydratation.remplissage_s_par_contenant).ceil()
                * p().hydratation.remplissage_s_par_contenant;
            Some(StopNow {
                key: Key::Ravitailler,
                total_s: total.max(h.refill_left_s),
                left_s: h.refill_left_s,
            })
        } else {
            None
        };
        let gear = rt.gear.as_ref();
        let item = |carried: bool, on: bool, g_on: GearGesture, g_off: GearGesture| GearItem {
            carried,
            on,
            gesture_s: if on {
                g_off.duration_s()
            } else {
                g_on.duration_s()
            },
        };
        let sac = gear
            .map(|g| g.sac.clone())
            .unwrap_or_else(crate::sac::materiel);
        let equip = gear.map(|g| g.equip).unwrap_or_default();
        let crampons = item(
            sac.crampons.emporte,
            equip.crampons,
            GearGesture::Chausser,
            GearGesture::Dechausser,
        );
        let piolet = item(
            sac.piolet.emporte,
            equip.piolet,
            GearGesture::SortirPiolet,
            GearGesture::RangerPiolet { batons: false },
        );
        let batons = item(
            sac.batons.emporte,
            equip.batons,
            GearGesture::SortirBatons,
            GearGesture::RangerBatons,
        );
        // Ravitailler: the refuge in the radius, else the water point.
        let units = h.map_or(0, |h| h.units_to_fill());
        let refuge = run.refuge_view().and_then(|v| {
            let site = run.refuges.sites.get(v.site)?;
            if !site.guarded() {
                return None;
            }
            let planned = !run.refuges.planned_for(site).is_empty();
            let rp = &p().refuges;
            let stop_s = rp.acces_eau_s
                + units as f64 * p().hydratation.remplissage_s_par_contenant
                + if planned { rp.ravitaillement_s } else { 0.0 };
            // Handled (the autoplay's passage, used, ignored): the water
            // point rule applies.
            if v.handled && v.etat.usable() {
                return None;
            }
            Some((
                site.name.clone(),
                v.etat.usable(),
                v.etat.pill(site.kind),
                planned,
                stop_s,
            ))
        });
        let (near, _) = self.water_near();
        let water = near.map(|n| (n.title.clone(), n.distance_m, n.potable));
        Some(RailInput {
            phase: Some(run.phase),
            water_l,
            drink_l,
            food,
            food_capped: false,
            layers,
            layer_choices,
            stop,
            crampons,
            piolet,
            batons,
            supply: Supply {
                refuge,
                water,
                units_to_fill: units,
                refill_s: units as f64 * p().hydratation.remplissage_s_par_contenant,
            },
            reach_m: p().hydratation.remplir_m,
        })
    }

    fn dest_list_items(&self, key: &str) -> Vec<(String, String, bool)> {
        let Some(run) = self.trail_run() else {
            return Vec::new();
        };
        match key {
            "manger" => run
                .rt
                .fuel
                .stock
                .iter()
                .map(|s| {
                    (
                        s.nom.clone(),
                        format!("{}\u{202f}g · reste {}", comma(s.glucides_g, 0), s.left),
                        s.left > 0,
                    )
                })
                .collect(),
            "vetement" => run
                .rt
                .thermal
                .as_ref()
                .map(|t| {
                    t.layers
                        .iter()
                        .map(|l| {
                            (
                                l.nom.clone(),
                                if l.worn {
                                    "Enlever".to_string()
                                } else {
                                    "Mettre".to_string()
                                },
                                !t.changing(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn dest_paint_rail(&mut self, visible: bool) {
        let markup = if visible {
            self.dest_rail_input().map(|input| {
                let buttons = rail(&input);
                let list_key = self.dest.list.clone();
                let items = list_key
                    .as_deref()
                    .map(|k| self.dest_list_items(k))
                    .unwrap_or_default();
                let mut m =
                    dui::rail_markup(&buttons, list_key.as_deref().map(|k| (k, items.as_slice())));
                if self.dest.confirm {
                    if let Some(s) = input.stop {
                        let label = buttons
                            .iter()
                            .find(|b| b.key == s.key)
                            .map(|b| b.label.clone())
                            .unwrap_or_default();
                        m.push_str(&dui::cancel_markup(&format!("Annuler · {label} ?")));
                    } else {
                        self.dest.confirm = false;
                    }
                }
                m
            })
        } else {
            None
        };
        paint_html("actions-rail", markup.as_deref(), &mut self.dest.rail);
        // Right of the dock, bottoms aligned.
        if let (Some(rail), Some(dock), Some(win)) = (
            element("actions-rail").filter(|_| markup.is_some()),
            element("trail-dock").filter(|d| !d.has_attribute("hidden")),
            web_sys::window(),
        ) {
            let r = dock.get_bounding_client_rect();
            let h = win
                .inner_height()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let w = win
                .inner_width()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            // US-33 (S-1): left of the « Réglages » drawer when it is open.
            let left = (r.right() + 8.0).min((drawer_left(w) - 158.0).max(0.0));
            let style = format!(
                "left:{:.0}px;bottom:{:.0}px",
                left,
                (h - r.bottom()).max(8.0)
            );
            if rail.get_attribute("style").as_deref() != Some(style.as_str()) {
                let _ = rail.set_attribute("style", &style);
            }
        }
        // US-33 (P0-3): the rail's top for the refuge card above it.
        let top = element("actions-rail")
            .filter(|r| markup.is_some() && !r.has_attribute("hidden"))
            .map(|r| r.get_bounding_client_rect().top())
            .filter(|t| *t > 0.0);
        set_root_px("--ux-rail-top", top);
    }

    /// A rail button (the same functions as the Sac, D37-18).
    fn dest_rail_action(&mut self, key: &str, value: &str) {
        let Some(input) = self.dest_rail_input() else {
            return;
        };
        let buttons = rail(&input);
        let now = now_s();
        let clock = self.dest_clock();
        let before = self.trail_run().map_or(0, |r| r.events.len());
        match key {
            "list" => {
                let open = self.dest.list.as_deref() != Some(value);
                self.dest.list = open.then(|| value.to_string());
                self.dest.list_open = open;
                return;
            }
            "item" => return,
            "cancel-stop" => {
                self.dest.confirm = false;
                if let Some(run) = self.trail_run_mut() {
                    if let Some(what) = run.cancel_stop() {
                        ui::show_pill(&format!("Arrêt annulé · {what}"), 3.0, false, now);
                    }
                }
                return;
            }
            "keep-stop" => {
                self.dest.confirm = false;
                return;
            }
            _ => {}
        }
        let Some(k) = Key::parse(key) else {
            return;
        };
        let Some(b) = buttons.iter().find(|b| b.key == k) else {
            return;
        };
        if b.progress.is_some() {
            // The stop in progress: « Annuler » to confirm.
            self.dest.confirm = true;
            return;
        }
        if !b.enabled {
            if b.pins_water {
                if let Some((i, _)) = self.water.nearest {
                    let note = Some("Aller remplir".to_string());
                    self.dest_pin_water(i, note);
                }
            } else {
                ui::show_pill(&b.state, 3.0, false, now);
            }
            return;
        }
        let result: Result<(), String> = match k {
            Key::Boire => {
                let min = p().actions.boire_min_ml / 1_000.0;
                self.trail_run_mut()
                    .map_or(Ok(()), |r| r.drink_by_hand(min).map(|_| ()))
                    .map_err(str::to_string)
            }
            Key::Manger => {
                let i = self
                    .trail_run()
                    .and_then(|r| r.rt.fuel.stock.iter().position(|s| s.left > 0));
                match i {
                    Some(i) => self
                        .trail_run_mut()
                        .map_or(Ok(()), |r| r.eat_by_hand(i).map(|_| ()))
                        .map_err(str::to_string),
                    None => Err("Sac vide".into()),
                }
            }
            Key::Vetement => {
                let i = self
                    .trail_run()
                    .and_then(|r| r.suggested_layer())
                    .map(|s| s.0);
                match i {
                    Some(i) => self
                        .trail_run_mut()
                        .map_or(Ok(()), |r| r.layer_by_hand(i).map(|_| ()))
                        .map_err(str::to_string),
                    None => {
                        self.dest.list = Some("vetement".into());
                        Ok(())
                    }
                }
            }
            Key::Crampons | Key::Piolet | Key::Batons => {
                let item = match k {
                    Key::Crampons => input.crampons,
                    Key::Piolet => input.piolet,
                    _ => input.batons,
                };
                let g = match (k, item.on) {
                    (Key::Crampons, false) => GearGesture::Chausser,
                    (Key::Crampons, true) => GearGesture::Dechausser,
                    (Key::Piolet, false) => GearGesture::SortirPiolet,
                    (Key::Piolet, true) => GearGesture::RangerPiolet { batons: false },
                    (_, false) => GearGesture::SortirBatons,
                    (_, true) => GearGesture::RangerBatons,
                };
                self.gear_gesture_by_hand(&[g]);
                Ok(())
            }
            Key::Ravitailler => {
                if let Some((_, true, _, planned, _)) = &input.supply.refuge {
                    self.ravit_do(if *planned { "supply" } else { "water" });
                } else {
                    self.sac_refill_now();
                }
                Ok(())
            }
        };
        if let Err(e) = result {
            ui::show_pill(&e, 3.0, false, now);
        }
        self.dest_note_manual(before, clock);
    }

    /// The gestures the rail made, marked « manuel » in the bilan; the ETA
    /// is recomputed after an action.
    fn dest_note_manual(&mut self, before: usize, clock: u32) {
        let labels: Vec<String> = self
            .trail_run()
            .map(|r| {
                r.events
                    .iter()
                    .skip(before)
                    .filter_map(|e| event_label(&e.kind))
                    .collect()
            })
            .unwrap_or_default();
        for l in labels {
            self.dest.guide.note_manual(clock, l);
        }
        self.dest.guide_eta_due = true;
    }

    fn dest_list_item(&mut self, key: &str, i: usize) {
        let clock = self.dest_clock();
        let before = self.trail_run().map_or(0, |r| r.events.len());
        let r = match key {
            "manger" => self.trail_run_mut().map(|r| r.eat_by_hand(i).map(|_| ())),
            "vetement" => self.trail_run_mut().map(|r| r.layer_by_hand(i).map(|_| ())),
            _ => None,
        };
        if let Some(Err(e)) = r {
            ui::show_pill(e, 3.0, false, now_s());
        }
        self.dest.list = None;
        self.dest.list_open = false;
        self.dest_note_manual(before, clock);
    }

    // --- « Choisir sur la carte » ----------------------------------------------

    /// Opens the choice view: the camera climbs to the orbit 1 500 m above
    /// the runner, 40° tilt, in 1,2 s (0,4 s reduced motion); the run pauses
    /// (`sortie_auto_pause`), resumes 0,5 s after the return.
    fn dest_choose(&mut self, on: bool) {
        if !on {
            if self.dest.choosing.take().is_some() {
                self.stop_motion();
                self.trail.camera.snap();
            }
            return;
        }
        if self.dest.choosing.is_some() {
            return;
        }
        let d = &p().destination;
        let f = self.trail_feet();
        let tilt = d.vue_choix_inclinaison_deg.to_radians();
        let back = d.vue_choix_hauteur_m / tilt.tan();
        let heading = self.trail.camera.heading.to_radians();
        let eye = Vec3::new(
            (f[0] - back * heading.sin()) as f32,
            (f[1] + d.vue_choix_hauteur_m) as f32,
            (f[2] - back * heading.cos()) as f32,
        );
        let to = super::Camera {
            position: eye,
            heading_deg: self.trail.camera.heading as f32,
            pitch_deg: -(d.vue_choix_inclinaison_deg as f32),
            fov_y_deg: self.camera.fov_y_deg,
        };
        let duration = if super::app_map::reduced_motion() {
            0.4
        } else {
            1.2
        };
        self.dest.choosing = Some(now_s());
        self.flight = Some(super::SummitFlight {
            from: self.camera,
            to,
            clock: pyren3d_terrain::GotoFlight::new(duration),
            kind: super::FlightKind::Goto,
            focus: Some([f[0], f[1], f[2]]),
        });
    }

    // --- actions, hooks -----------------------------------------------------------

    fn dest_action(&mut self, kind: &str, value: &str) {
        match kind {
            "go" => self.dest_go(false),
            "nearest" => self.dest_go(true),
            "step" => self.dest_add_step(),
            "close" => self.dest_close_card(),
            "escape" => {
                if self.dest_card_open() {
                    self.dest_close_card();
                } else if self.dest_choosing() {
                    self.dest_choose(false);
                }
            }
            "menu" => self.dest.menu_open = !self.dest.menu_open,
            "cancel" => self.dest_cancel(),
            "pin" => {
                if let Ok(i) = value.parse::<usize>() {
                    self.dest.pin = None;
                    self.dest.pin_menu = Some(i);
                }
            }
            "remove-step" => {
                if let Ok(i) = value.parse::<usize>() {
                    if self.dest.guide.remove_step(i) {
                        self.dest.pin_menu = None;
                        if self.trail_run().is_some_and(|r| r.auto) {
                            self.dest_recompute();
                        }
                    }
                }
            }
            "back-same" => self.dest_back(false),
            "back-other" => self.dest_back(true),
            "choose" => {
                let on = !self.dest_choosing();
                self.dest_choose(on);
            }
            "ghost" => {
                if let Some(profile) = self
                    .dest
                    .pin
                    .as_ref()
                    .and_then(|p| p.result.as_ref().ok())
                    .and_then(|r| r.profile.clone())
                {
                    self.dest.menu_open = false;
                    self.sortie_ghost_destination(profile);
                }
            }
            "fiche" => {
                if let Some(src) = self.dest.pin.as_ref().and_then(|p| p.source.clone()) {
                    if let Some(id) = src.strip_prefix("sommet:").and_then(|i| i.parse().ok()) {
                        crate::overlay::request_select(Some(id));
                    }
                }
            }
            "coords" => {
                if let Some(pin) = self.dest.pin.as_ref() {
                    let (lon, lat) = self.layout.projection.to_wgs84(pin.pos[0], pin.pos[1]);
                    copy_text(&format!("{lat:.5}, {lon:.5}"));
                    ui::show_pill("Coordonnées copiées", 2.0, false, now_s());
                }
                self.dest.menu_open = false;
            }
            "effort" => self.dest_effort(value),
            "effort-up" => self.dest_effort("up"),
            "effort-down" => self.dest_effort("down"),
            "rail" => {
                let (k, v) = value.split_once(':').unwrap_or((value, ""));
                if k == "item" {
                    let (key, i) = v.split_once(':').unwrap_or(("", ""));
                    if let Ok(i) = i.parse::<usize>() {
                        self.dest_list_item(key, i);
                    }
                } else {
                    self.dest_rail_action(k, v);
                }
            }
            "debug" => self.dest_debug(value),
            _ => {}
        }
    }

    /// `pyren3dDestSet({...})`: `click: [lon, lat]` or `screen: [x, y]`
    /// (a click there), `go`, `nearest`, `step`, `cancel`, `close`,
    /// `choose: bool`, `back: "same" | "other"`, `pinWater: index`,
    /// `effort: "1"…"5" | "relance" | "up" | "down"`, `action: name`,
    /// `list: name`, `item: [name, i]`, `confirm: bool`.
    fn dest_debug(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if let Some(a) = v["click"].as_array() {
            if let (Some(lon), Some(lat)) = (
                a.first().and_then(|x| x.as_f64()),
                a.get(1).and_then(|x| x.as_f64()),
            ) {
                let (x, y) = self.layout.projection.to_local(lon, lat);
                self.dest_pin_at([x, y], "terrain", None, None, None);
            }
        }
        if let Some(a) = v["screen"].as_array() {
            if let (Some(x), Some(y)) = (
                a.first().and_then(|x| x.as_f64()),
                a.get(1).and_then(|x| x.as_f64()),
            ) {
                self.dest_click(x as f32, y as f32, Release::default());
            }
        }
        if let Some(i) = v["pinWater"].as_u64() {
            self.dest_pin_water(i as usize, None);
        }
        if v["go"].as_bool() == Some(true) {
            self.dest_go(false);
        }
        if v["nearest"].as_bool() == Some(true) {
            self.dest_go(true);
        }
        if v["step"].as_bool() == Some(true) {
            self.dest_add_step();
        }
        if v["cancel"].as_bool() == Some(true) {
            self.dest_cancel();
        }
        if v["close"].as_bool() == Some(true) {
            self.dest_close_card();
        }
        if let Some(b) = v["choose"].as_bool() {
            self.dest_choose(b);
        }
        if let Some(b) = v["back"].as_str() {
            self.dest_back(b == "other");
        }
        if let Some(e) = v["effort"].as_str() {
            self.dest_effort(e);
        }
        if let Some(a) = v["list"].as_str() {
            self.dest_rail_action("list", a);
        }
        if let Some(a) = v["action"].as_str() {
            self.dest_rail_action(a, "");
        }
        if let Some(a) = v["item"].as_array() {
            if let (Some(k), Some(i)) = (
                a.first().and_then(|x| x.as_str()),
                a.get(1).and_then(|x| x.as_u64()),
            ) {
                let k = k.to_string();
                self.dest_list_item(&k, i as usize);
            }
        }
        if let Some(c) = v["confirm"].as_bool() {
            self.dest_rail_action(if c { "cancel-stop" } else { "keep-stop" }, "");
        }
    }

    fn dest_publish(&self) {
        let pin = self.dest.pin.as_ref().map(|pin| {
            let (lon, lat) = self.layout.projection.to_wgs84(pin.pos[0], pin.pos[1]);
            let route = pin.result.as_ref().ok().map(|r| {
                let o = &r.outcome;
                let (plon, plat) = self.layout.projection.to_wgs84(o.pin[0], o.pin[1]);
                serde_json::json!({
                    "graphM": o.plan.graph_m,
                    "offM": o.plan.off_m,
                    "lengthM": o.plan.length_m(),
                    "ascentM": o.plan.ascent_m,
                    "descentM": o.plan.descent_m,
                    "maxOffSlopeDeg": o.plan.max_off_slope_deg,
                    "approxS": o.plan.time_s,
                    "simulatedS": r.eta,
                    "simulationFailed": r.eta_failed,
                    "simulationStop": r.eta_stop.as_ref().map(|st| serde_json::json!({
                        "alert": st.alert.map(|a| format!("{:?}", a.kind)),
                        "alertS": st.alert.map(|a| a.t_s),
                        "alertM": st.alert.map(|a| a.d_m),
                        "tooLong": st.too_long,
                        "phase": st.phase,
                        "clockS": st.clock_s,
                        "cursorM": st.cursor_m,
                        "totalM": st.total_m,
                        "text": st.text(),
                    })),
                    "pin": [plon, plat],
                    "pinNote": o.pin_note,
                    "notes": o.notes,
                    "blocked": o.blocked.as_ref().map(|b| serde_json::json!({
                        "reason": b.reason,
                        "lengthM": b.length_m,
                        "nearest": b.nearest.is_some(),
                    })),
                    "pieces": o.plan.pieces.len(),
                    "points": r.line.len(),
                    "profileM": r.profile.as_ref().map(|p| p.total_m()),
                })
            });
            serde_json::json!({
                "lonLat": [lon, lat],
                "name": pin.name,
                "kind": pin.kind,
                "zone": pin.zone,
                "route": route,
                "refusal": pin.result.as_ref().err().map(|e| e.text()),
                "refusalKey": pin.result.as_ref().err().map(|e| e.key()),
                "source": pin.source,
            })
        });
        let g = &self.dest.guide;
        let card = element("dest-card")
            .filter(|e| !e.has_attribute("hidden"))
            .and_then(|e| e.text_content());
        let buttons: Vec<String> = element("dest-card")
            .and_then(|e| e.query_selector_all("[data-dest]").ok())
            .map(|list| {
                (0..list.length())
                    .filter_map(|i| list.item(i))
                    .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
                    .map(|e| {
                        format!(
                            "{}{}",
                            e.get_attribute("data-dest").unwrap_or_default(),
                            if e.has_attribute("disabled") {
                                ":off"
                            } else {
                                ""
                            }
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let run = self.trail_run();
        let json = serde_json::json!({
            "realiste": self.trail_realiste_active(),
            "pin": pin,
            "card": card,
            "cardButtons": buttons,
            "stops": g.stops.iter().map(|s| &s.name).collect::<Vec<_>>(),
            "active": g.active(),
            "kept": g.kept,
            "arrived": g.arrived,
            "arrival": self.dest.arrival,
            "choosing": self.dest_choosing(),
            "follow": match self.dest_follow_kind() {
                Follow::Destination => "destination",
                Follow::Itinerary => "itineraire",
                Follow::Track => "trace",
                Follow::Nothing => "rien",
            },
            "guideEtaS": self.dest.guide_eta,
            "guideEtaAt": self.dest.guide_eta_at,
            "routeMs": self.dest.route_ms,
            "graphMs": self.dest.graph_ms,
            "etaMs": self.dest.eta_ms,
            "needsMs": self.dest.needs_ms,
            "graphEdges": self.dest.graph.as_ref().map(|g| g.edges.len()),
            "lastClick": self.dest.last_click,
            "lastRefusal": self.dest.last_refusal,
            "cursor": self.dest.cursor,
            "run": run.map(|r| serde_json::json!({
                "phase": r.phase.key(),
                "auto": r.auto,
                "multIndex": self.sortie.mult_index,
                "clockS": r.clock_s,
                "cursorM": r.cursor_d,
                "routeM": r.route.as_ref().map(|p| p.total_m()),
                "routeName": r.route.as_ref().and_then(|p| p.name.clone()),
                "arrived": r.arrived,
            })),
            "bilan": g.bilan().map(|b| serde_json::to_value(&b).unwrap_or_default()),
        });
        INFO.with(|i| *i.borrow_mut() = json.to_string());
        let rail_json = self.dest_rail_input().map(|input| {
            let buttons = rail(&input);
            let e = run.map(|r| Effort {
                target: r.rt.control.target,
                relance: r.relance,
                souffle: r.rt.state.souffle,
                souffle_empty: r.rt.state.souffle_empty,
            });
            serde_json::json!({
                "effort": run.map(|r| if r.relance { "relance".to_string() } else { format!("Z{}", r.rt.control.target) }),
                "relanceReason": e.and_then(|e| act::relance_reason(p(), &e)),
                "jkDrives": match act::jk_drives(run.is_some_and(|r| r.auto && r.started())) {
                    act::JkDrives::Effort => "effort",
                    act::JkDrives::Time => "temps",
                },
                "list": self.dest.list,
                "confirm": self.dest.confirm,
                "buttons": buttons.iter().map(|b| serde_json::json!({
                    "key": b.key.key(),
                    "label": b.label,
                    "state": b.state,
                    "enabled": b.enabled,
                    "progress": b.progress,
                    "amber": b.amber,
                    "pinsWater": b.pins_water,
                })).collect::<Vec<_>>(),
            })
        });
        AINFO.with(|i| {
            *i.borrow_mut() = rail_json.map_or_else(|| "{}".to_string(), |j| j.to_string())
        });
    }

    /// The cursor of the Trail · Réaliste (§ 1.1), at most every 100 ms.
    pub(super) fn dest_cursor(&mut self, x: f32, y: f32, dragging: bool) {
        if !self.trail_realiste_active() {
            if !self.dest.cursor.is_empty() {
                self.dest.cursor = "";
                let _ = self.canvas.remove_attribute("data-cursor");
            }
            return;
        }
        let now = now_s();
        if !dragging && now - self.dest.cursor_at < 0.1 {
            return;
        }
        self.dest.cursor_at = now;
        let u = if dragging {
            Under::default()
        } else {
            Under {
                trail: self.pick_trail(x, y).is_some(),
                water: self.dest_pick_water(x, y).is_some(),
                terrain: self.terrain_under(f64::from(x), f64::from(y)).is_some(),
                ..Under::default()
            }
        };
        let c = pyren3d_terrain::destination::click::cursor(&u, dragging);
        if c != self.dest.cursor {
            self.dest.cursor = c;
            let _ = self.canvas.set_attribute("data-cursor", c);
        }
    }

    /// The destination line of the bar: its text and the right part.
    pub(super) fn dest_line_fields(&self) -> (String, String, String) {
        let g = &self.dest.guide;
        let run = self.trail_run();
        let name = g.destination().map(|s| s.name.as_str());
        let mut night = None;
        let (left, arrival) = match (run, name) {
            (Some(r), Some(_)) if !g.kept => {
                let left = r
                    .route
                    .as_ref()
                    .map(|p| format!("reste {}", km((p.total_m() - r.cursor_d).max(0.0))))
                    .unwrap_or_default();
                let arrival = self
                    .dest
                    .guide_eta
                    .map(|t| {
                        let elapsed = r.clock_s.saturating_sub(self.dest.guide_eta_at);
                        let rest = f64::from(t.saturating_sub(elapsed));
                        night = self.dest_night(rest, false);
                        format!("arrivée {} (simulée)", self.dest_clock_text(rest).0)
                    })
                    .or_else(|| {
                        self.dest.active.as_ref().map(|a| {
                            let done = r.cursor_d / a.total_m.max(1.0);
                            let rest = a.estimate_s * (1.0 - done).max(0.0);
                            night = self.dest_night(rest, true);
                            format!("arrivée ≈ {}", self.dest_clock_text(rest).0)
                        })
                    })
                    .unwrap_or_default();
                (left, arrival)
            }
            _ => (String::new(), String::new()),
        };
        let mut text = dui::line_text(name, &left, &arrival, g.kept);
        if g.stops.len() > 1 {
            let n = g.stops.len() - 1;
            text.push_str(&format!(" · {n} étape{}", if n > 1 { "s" } else { "" }));
        }
        let right = match run.filter(|r| r.started()) {
            Some(r) if !g.active() => {
                let s = &r.rt.session;
                format!(
                    "Sortie libre · {} · D+ {:.0}\u{202f}m",
                    km(s.distance_m),
                    s.ascent_m
                )
            }
            _ => String::new(),
        };
        (text, right, night.unwrap_or_default())
    }

    /// Effort changes reach the preview (anti-rebond), the J / K relance
    /// flag: when the Relance notch ended this step.
    pub(super) fn dest_relance_ended(&mut self, target: u8) {
        ui::show_pill(&relance_ended_text(target), 3.0, false, now_s());
    }
}

/// US-33: the rail's top as `--ux-rail-top` on `<html>` (its only inline
/// style; `None` removes it), for the refuge card in the Trail.
fn set_root_px(name: &str, px: Option<f64>) {
    thread_local! {
        static LAST: std::cell::Cell<Option<Option<i64>>> = const { std::cell::Cell::new(None) };
    }
    let key = px.map(|v| v.round() as i64);
    if LAST.with(std::cell::Cell::get) == Some(key) {
        return;
    }
    LAST.with(|l| l.set(Some(key)));
    let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    else {
        return;
    };
    match key {
        Some(v) => {
            let _ = root.set_attribute("style", &format!("{name}:{v}px"));
        }
        None => {
            let _ = root.remove_attribute("style");
        }
    }
}

/// US-33 (S-1): the left edge of the open « Réglages » drawer, minus its
/// 12 px gap, or `css_w` when it is closed.
fn drawer_left(css_w: f64) -> f64 {
    element("reglages-drawer")
        .filter(|d| !d.has_attribute("hidden"))
        .map(|d| d.get_bounding_client_rect().left() - 12.0)
        .filter(|l| *l > 0.0)
        .map_or(css_w, |l| l.min(css_w))
}

/// A pointer event on the US-37 HUD (card, rail, pins): not a terrain
/// click.
pub(super) fn pointer_on_ui(event: &web_sys::PointerEvent) -> bool {
    event
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|el| {
            el.closest("#dest-card, #actions-rail, #dest-pins")
                .ok()
                .flatten()
        })
        .is_some()
}

/// Splits a polyline at distance `d`: (`[..d]`, `[d..]`).
fn split_line(line: &[[f64; 2]], d: f64) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    if d <= 0.0 || line.len() < 2 {
        return (Vec::new(), line.to_vec());
    }
    let mut acc = 0.0;
    for i in 0..line.len() - 1 {
        let (a, b) = (line[i], line[i + 1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if acc + len >= d {
            let t = ((d - acc) / len.max(1e-9)).clamp(0.0, 1.0);
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let mut head = line[..=i].to_vec();
            head.push(q);
            let mut tail = vec![q];
            tail.extend_from_slice(&line[i + 1..]);
            return (head, tail);
        }
        acc += len;
    }
    (line.to_vec(), Vec::new())
}

/// « 2 640 ».
fn thousands(v: f64) -> String {
    let n = v.round().max(0.0) as u64;
    if n >= 1_000 {
        format!("{}\u{202f}{:03}", n / 1_000, n % 1_000)
    } else {
        n.to_string()
    }
}

fn element(id: &str) -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

/// Shows `markup` in `id` (rewritten only when it changes); `None` hides.
fn paint_html(id: &str, markup: Option<&str>, last: &mut String) {
    let Some(el) = element(id) else {
        return;
    };
    match markup {
        Some(m) => {
            if last != m {
                el.set_inner_html(m);
                *last = m.to_string();
            }
            if el.has_attribute("hidden") {
                let _ = el.remove_attribute("hidden");
            }
        }
        None => {
            if !el.has_attribute("hidden") {
                let _ = el.set_attribute("hidden", "");
            }
            last.clear();
        }
    }
}

fn copy_text(text: &str) {
    // `navigator.clipboard.writeText(text)` (no extra web-sys feature).
    let Some(nav) = web_sys::window().map(|w| w.navigator()) else {
        return;
    };
    let Ok(clip) = js_sys::Reflect::get(&nav, &"clipboard".into()) else {
        return;
    };
    if let Ok(f) = js_sys::Reflect::get(&clip, &"writeText".into()) {
        if let Some(f) = f.dyn_ref::<js_sys::Function>() {
            let _ = f.call1(&clip, &JsValue::from_str(text));
        }
    }
}

/// Clicks on `[data-dest]` (card, pins, bar line), `[data-act]` (rail) and
/// `[data-ta^="effort"]` (dock), capture phase; Échap on the card or the
/// choice view (never cancels a destination); the hooks.
fn wire() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
        let Some(el) = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|t| {
                t.closest("[data-dest], [data-act], [data-ta^=\"effort\"]")
                    .ok()
                    .flatten()
            })
        else {
            return;
        };
        event.prevent_default();
        event.stop_propagation();
        // After a mouse click the focus goes back to the canvas: Space
        // pauses, never presses the button again (D37-24).
        if event.detail() > 0 {
            if let Some(b) = el.dyn_ref::<web_sys::HtmlElement>() {
                let _ = b.blur();
            }
            if let Some(c) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("viewport"))
                .and_then(|c| c.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = c.focus();
            }
        }
        if el.has_attribute("disabled") {
            return;
        }
        let action = if let Some(k) = el.get_attribute("data-dest") {
            let v = el.get_attribute("data-i").unwrap_or_default();
            (k, v)
        } else if let Some(k) = el.get_attribute("data-act") {
            let v = match k.as_str() {
                "item" => format!(
                    "item:{}:{}",
                    el.get_attribute("data-k").unwrap_or_default(),
                    el.get_attribute("data-i").unwrap_or_default()
                ),
                "list" => format!("list:{}", el.get_attribute("data-v").unwrap_or_default()),
                _ => k.clone(),
            };
            ("rail".to_string(), v)
        } else {
            let k = el.get_attribute("data-ta").unwrap_or_default();
            let v = el.get_attribute("data-v").unwrap_or_default();
            (k, v)
        };
        ACTIONS.with(|a| a.borrow_mut().push(action));
    });
    let _ = window.add_event_listener_with_callback_and_bool(
        "click",
        click.as_ref().unchecked_ref(),
        true,
    );
    click.forget();
    let key = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(|event: web_sys::KeyboardEvent| {
        if event.code() != "Escape"
            || !ESC.with(Cell::get)
            || crate::sac::is_open()
            || crate::sortie::bilan_open()
        {
            return;
        }
        event.stop_immediate_propagation();
        event.prevent_default();
        ACTIONS.with(|a| a.borrow_mut().push(("escape".into(), String::new())));
    });
    let _ = window.add_event_listener_with_callback_and_bool(
        "keydown",
        key.as_ref().unchecked_ref(),
        true,
    );
    key.forget();
    let push = |name: &'static str| {
        Closure::<dyn FnMut(JsValue)>::new(move |value: JsValue| {
            let text = js_sys::JSON::stringify(&value)
                .ok()
                .and_then(|s| s.as_string())
                .unwrap_or_default();
            ACTIONS.with(|a| a.borrow_mut().push((name.to_string(), text)));
        })
    };
    let set = push("debug");
    let _ = js_sys::Reflect::set(&window, &"pyren3dDestSet".into(), set.as_ref());
    set.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dDestInfo".into(), info.as_ref());
    info.forget();
    let ainfo = Closure::<dyn FnMut() -> String>::new(|| AINFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dActionsInfo".into(), ainfo.as_ref());
    ainfo.forget();
    // Tests: `pyren3dPeakScreen(name)` → `[x, y]` (CSS px) of the centre of
    // the visible label row of that summit (its dot when only the dot
    // shows), or `null`; a script clicks there with the real mouse.
    let peak = Closure::<dyn FnMut(String) -> JsValue>::new(|name: String| {
        peak_screen(&name).map_or(JsValue::NULL, |(x, y)| {
            let a = js_sys::Array::new();
            a.push(&x.into());
            a.push(&y.into());
            a.into()
        })
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dPeakScreen".into(), peak.as_ref());
    peak.forget();
    // Shortcuts: `pyren3dDestClick(lon, lat)`, `pyren3dDestGo()`,
    // `pyren3dDestAddStep()`, `pyren3dDestCancel()`,
    // `pyren3dActionPress(name)`.
    let click_ll = Closure::<dyn FnMut(f64, f64)>::new(|lon: f64, lat: f64| {
        let text = format!("{{\"click\":[{lon},{lat}]}}");
        ACTIONS.with(|a| a.borrow_mut().push(("debug".into(), text)));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dDestClick".into(), click_ll.as_ref());
    click_ll.forget();
    for (name, kind) in [
        ("pyren3dDestGo", "go"),
        ("pyren3dDestAddStep", "step"),
        ("pyren3dDestCancel", "cancel"),
    ] {
        let f = Closure::<dyn FnMut()>::new(move || {
            ACTIONS.with(|a| a.borrow_mut().push((kind.to_string(), String::new())));
        });
        let _ = js_sys::Reflect::set(&window, &name.into(), f.as_ref());
        f.forget();
    }
    let press = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        if let Some(name) = value.as_string() {
            ACTIONS.with(|a| a.borrow_mut().push(("rail".into(), name)));
        }
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dActionPress".into(), press.as_ref());
    press.forget();
}

/// The centre of the visible label of the summit `name` (see
/// `pyren3dPeakScreen`): the row whose name matches, else the dot of a
/// label with that member; inside the window and on top at its centre.
fn peak_screen(name: &str) -> Option<(f64, f64)> {
    let window = web_sys::window()?;
    let document = window.document()?;
    let (w, h) = (
        window.inner_width().ok()?.as_f64()?,
        window.inner_height().ok()?.as_f64()?,
    );
    let rows = document.query_selector_all("#labels .row").ok()?;
    let visible = |el: &web_sys::Element| -> Option<(f64, f64)> {
        let r = el.get_bounding_client_rect();
        let (x, y) = (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0);
        let inside = r.width() > 0.0 && r.height() > 0.0 && x > 0.0 && y > 0.0 && x < w && y < h;
        // The element on top there is the label (hidden or covered: not).
        let top = document
            .element_from_point(x as f32, y as f32)
            .is_some_and(|hit| el.contains(Some(&hit)));
        (inside && top).then_some((x, y))
    };
    for i in 0..rows.length() {
        let Some(row) = rows
            .item(i)
            .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
        else {
            continue;
        };
        let text = row
            .query_selector(".name")
            .ok()
            .flatten()
            .and_then(|n| n.text_content())
            .unwrap_or_default();
        if text.trim() != name {
            continue;
        }
        if let Some(p) = visible(&row) {
            return Some(p);
        }
        // Only the dot shows: its label's dot.
        let id = row.get_attribute("data-id")?;
        if let Some(dot) = document
            .query_selector(&format!("#labels .dot[data-id=\"{id}\"]"))
            .ok()
            .flatten()
        {
            if let Some(p) = visible(&dot) {
                return Some(p);
            }
        }
    }
    None
}
