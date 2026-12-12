//! « Découvrir » inside the app (US-27): the network built on demand, the
//! routes of the start, the strict filters and the sort, the routes drawn
//! on the map in the accent (whatever the « Sentiers » layer), the start
//! marker and the destination label, « Voir » and « Partir en Réaliste ».
//!
//! Child module of `app`, so it reads the trails, the refuges, the summits
//! and the heightmap directly. Graph, routes, times and markup are
//! `pyren3d_terrain::discover`; the page side is `discover`.
//!
//! Work is off the per-frame path: the network once (first opening), the
//! routes when the start or the profile changes, the filters and the sort
//! when a control moves; per frame only the two markers are projected.

use glam::{Mat4, Vec3};
use pyren3d_terrain::discover::ui::{self as dui, ListState, StartOption};
use pyren3d_terrain::discover::{
    name_parkings, places_from_peaks, places_from_refuges, routable, Filters, Limits, Network,
    Place, PlaceKind, Route, RouteKind, SortKey, TimeSource, WayInput, DESTINATION_KINDS,
};
use pyren3d_terrain::fold_name;
use pyren3d_terrain::physio::model::{Engine, Surface};
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::points_eau::{route_water, RouteWater};
use pyren3d_terrain::{
    ground_height, hex_to_linear_rgba, push_trail_segments, CameraMode, Difficulty, OsmAreas,
    TrailSegment, RIBBON_LIFT_M,
};

use super::{now_ms, App};
use crate::discover::{self as page, Controls, DiscoverAction};
use crate::project::project_css;

/// Width of the routes passing the filters, and of the one in focus, CSS
/// pixels; their opacity.
const ROUTES_PX: f32 = 3.0;
const ROUTES_ALPHA: f32 = 0.7;
const FOCUS_PX: f32 = 5.0;
/// Draped points of the drawn routes, at most this far apart, metres.
const DRAW_STEP_M: f64 = 10.0;

#[derive(Clone, Debug, PartialEq)]
enum Start {
    None,
    Place(usize),
    Position,
}

pub(super) struct DiscoverState {
    pub open: bool,
    /// The extract of cols, car parks and lakes (empty when unavailable).
    places: Option<Vec<Place>>,
    places_failed: bool,
    net: Option<Network>,
    start: Start,
    /// A start asked before the network exists (id, name or `position`).
    wanted: Option<String>,
    start_node: Option<usize>,
    routes: Vec<Route>,
    /// Start, profile version, whether a profile was there, the weather's
    /// grip signature (US-30; 0 when dry) and the Sac's carbohydrates
    /// (US-28, bits of the grams), and the water extract's version (US-29).
    routes_key: Option<(Start, u64, bool, u64, u64, u64)>,
    /// US-29: water points within 15 m of each route (`water[i]` for
    /// `routes[i]`); the times and badges never depend on them (v1).
    water: Vec<RouteWater>,
    /// US-36: the refuges of each route at their estimated passage
    /// (`refuges[i]` for `routes[i]`), and what they were computed from
    /// (routes, sites, start minute).
    refuges: Vec<pyren3d_terrain::ravitaillement::proximite::RouteRefuges>,
    refuges_sig: (usize, usize, i64),
    /// US-34: the gear each route asks (`gear[i]` for `routes[i]`), the
    /// sampled ground of each graph edge (computed once), the Sac version
    /// the badges were painted with.
    gear: Vec<pyren3d_terrain::physio::materiel::RouteNeed>,
    gear_edges:
        std::collections::HashMap<usize, Vec<pyren3d_terrain::physio::materiel::RoutePoint>>,
    gear_sac: u64,
    pub(super) gear_ms: f64,
    source: TimeSource,
    filters: Filters,
    sort: SortKey,
    /// Indices of the routes passing the filters, sorted.
    shown: Vec<usize>,
    hover: Option<usize>,
    selected: Option<usize>,
    /// Results and drawn routes to rebuild.
    dirty: bool,
    focus_dirty: bool,
    controls_dirty: bool,
    info_dirty: bool,
    all_segments: Vec<TrailSegment>,
    focus_segments: usize,
    /// Start of the routes, and destination of the one in focus with its
    /// label, viewer frame.
    marker_start: Option<Vec3>,
    marker_dest: Option<(Vec3, String)>,
    traces_open: bool,
    online_open: bool,
    /// « Sentiers » layer as last published (the info says it).
    trails_visible: bool,
    build_ms: f64,
    compute_ms: f64,
}

impl DiscoverState {
    pub fn new() -> Self {
        Self {
            open: false,
            places: None,
            places_failed: false,
            net: None,
            start: Start::None,
            wanted: None,
            start_node: None,
            routes: Vec::new(),
            routes_key: None,
            water: Vec::new(),
            refuges: Vec::new(),
            refuges_sig: (0, 0, 0),
            gear: Vec::new(),
            gear_edges: std::collections::HashMap::new(),
            gear_sac: 0,
            gear_ms: 0.0,
            source: TimeSource::Tobler,
            filters: Filters::default(),
            sort: SortKey::Time,
            shown: Vec::new(),
            hover: None,
            selected: None,
            dirty: true,
            focus_dirty: true,
            controls_dirty: true,
            info_dirty: true,
            all_segments: Vec::new(),
            focus_segments: 0,
            marker_start: None,
            marker_dest: None,
            traces_open: false,
            online_open: false,
            trails_visible: true,
            build_ms: 0.0,
            compute_ms: 0.0,
        }
    }

    /// The route in focus: under the pointer, else the clicked one.
    fn focus(&self) -> Option<&Route> {
        let rank = self.hover.or(self.selected)?;
        self.routes.get(*self.shown.get(rank)?)
    }
}

fn surface_at(areas: Option<&OsmAreas>, x: f64, y: f64) -> Surface {
    // Same reading as the Réaliste (app_trail.rs).
    match areas.map(|a| a.flags_at(x, y)) {
        Some(f) if f.glacier => Surface::Glacier,
        Some(f) if f.scree => Surface::Scree,
        Some(f) if f.bare_rock => Surface::Rock,
        _ => Surface::Normal,
    }
}

fn minutes(v: Option<f64>) -> serde_json::Value {
    v.map_or(serde_json::Value::Null, |s| (s / 60.0).round().into())
}

impl App {
    /// Once per frame, after « En ligne » (exclusivity) and before drawing.
    pub(super) fn discover_frame(&mut self, view_proj: Mat4) {
        if let Some(result) = page::take_places() {
            let failed = result.is_err();
            self.discover.places = Some(result.unwrap_or_default());
            self.discover.places_failed = failed;
            self.discover.info_dirty = true;
        }
        for action in page::take_actions() {
            self.discover_action(action);
        }
        // Exclusive with « Traces · Photos » and « En ligne »: opening one
        // of them closes « Découvrir ».
        let traces = self.track_state.panel_open;
        let online = self.mp_panel_open();
        if self.discover.open
            && ((traces && !self.discover.traces_open) || (online && !self.discover.online_open))
        {
            self.discover_set_open(false);
        }
        self.discover.traces_open = traces;
        self.discover.online_open = online;
        page::paint_pill_slot();
        // US-34: « Matériel manquant dans le Sac » follows the Sac.
        let sac_version = crate::sac::version();
        if self.discover.gear_sac != sac_version {
            self.discover.gear_sac = sac_version;
            self.discover.dirty = true;
        }
        if self.discover.open {
            self.discover_ensure_network();
            self.discover_ensure_routes();
            if self.discover.dirty {
                self.discover.dirty = false;
                self.discover_results();
            }
            if self.discover.controls_dirty {
                self.discover.controls_dirty = false;
                self.discover_sync_controls();
            }
            if self.discover.focus_dirty {
                self.discover.focus_dirty = false;
                self.discover_upload();
            }
        }
        self.discover_markers(view_proj);
        let trails_visible = self.trail_state.toggle.visible;
        if self.discover.trails_visible != trails_visible {
            self.discover.trails_visible = trails_visible;
            self.discover.info_dirty = true;
        }
        if self.discover.info_dirty {
            self.discover.info_dirty = false;
            self.publish_discover_info();
        }
    }

    fn discover_set_open(&mut self, open: bool) {
        if self.discover.open == open {
            return;
        }
        self.discover.open = open;
        if open {
            // Exclusive: « Traces · Photos » and « En ligne » close.
            crate::tracks::push(crate::tracks::TrackAction::ClosePanel);
            crate::multiplayer::push(crate::multiplayer::MpAction::ClosePanel);
            page::load();
            self.discover.dirty = true;
            self.discover.controls_dirty = true;
            if self.discover.net.is_some() && self.discover.start == Start::None {
                self.discover.start = self.discover_default_start();
            }
        } else {
            self.discover.hover = None;
            self.discover.selected = None;
        }
        // Closing clears the routes on the map.
        self.discover.focus_dirty = true;
        if !open {
            self.discover_upload();
        }
        page::paint_open(open);
        self.discover.info_dirty = true;
    }

    fn discover_action(&mut self, action: DiscoverAction) {
        let d = &mut self.discover;
        // A pointer moving over the list sends the same row again and again.
        if !matches!(action, DiscoverAction::Hover(_)) {
            d.info_dirty = true;
        }
        match action {
            DiscoverAction::Toggle => {
                let open = !self.discover.open;
                self.discover_set_open(open);
            }
            DiscoverAction::Open(start) => {
                self.discover_set_open(true);
                if let Some(s) = start {
                    self.discover_set_start(&s);
                }
            }
            DiscoverAction::Close => self.discover_set_open(false),
            DiscoverAction::SetStart(s) => self.discover_set_start(&s),
            DiscoverAction::Reset => {
                d.filters = Filters::default();
                d.sort = SortKey::Time;
                d.filters_changed();
                d.controls_dirty = true;
            }
            DiscoverAction::DurationMin(m) => {
                d.filters.duration_min_s = (m > 0).then(|| f64::from(m) * 60.0);
                if let (Some(lo), Some(hi)) = (d.filters.duration_min_s, d.filters.duration_max_s) {
                    if lo > hi {
                        d.filters.duration_max_s = Some(lo);
                    }
                }
                if m >= dui::DURATION_MAX_MIN {
                    d.filters.duration_max_s = None;
                }
                d.filters_changed();
            }
            DiscoverAction::DurationMax(m) => {
                d.filters.duration_max_s = (m < dui::DURATION_MAX_MIN).then(|| f64::from(m) * 60.0);
                if let (Some(lo), Some(hi)) = (d.filters.duration_min_s, d.filters.duration_max_s) {
                    if hi < lo {
                        d.filters.duration_min_s = (hi > 0.0).then_some(hi);
                    }
                }
                d.filters_changed();
            }
            DiscoverAction::AscentMax(m) => {
                d.filters.ascent_max_m = (m < dui::ASCENT_TOP_M).then(|| f64::from(m));
                d.filters_changed();
            }
            DiscoverAction::AltitudeMax(m) => {
                d.filters.altitude_max_m = (m < dui::ALTITUDE_TOP_M).then(|| f64::from(m));
                d.filters_changed();
            }
            DiscoverAction::Technicity(g) => {
                let grade = dui::GRADES
                    .into_iter()
                    .find(|x| x.grade() == Some(g.as_str()));
                d.filters.technicity_max = if grade == d.filters.technicity_max {
                    None
                } else {
                    grade
                };
                d.filters_changed();
            }
            DiscoverAction::Kind(k) => {
                if let Some(kind) = RouteKind::from_key(&k) {
                    let i = kind.index();
                    d.filters.kinds[i] = !d.filters.kinds[i];
                    d.filters_changed();
                }
            }
            DiscoverAction::Destination(k) => {
                if let Some(i) = PlaceKind::from_key(&k)
                    .and_then(|kind| DESTINATION_KINDS.iter().position(|&x| x == kind))
                {
                    d.filters.destinations[i] = !d.filters.destinations[i];
                    d.filters_changed();
                }
            }
            DiscoverAction::Water => {
                d.filters.water_point = !d.filters.water_point;
                d.filters_changed();
            }
            DiscoverAction::Gear(k) => {
                if let Some(f) = pyren3d_terrain::physio::materiel::GearFilter::from_key(&k) {
                    d.filters.materiel = f;
                    d.filters_changed();
                }
            }
            DiscoverAction::Sort(k) => {
                if let Some(sort) = SortKey::from_key(&k) {
                    d.sort = sort;
                    d.filters_changed();
                }
            }
            DiscoverAction::Hover(rank) => {
                if d.hover != rank {
                    d.hover = rank;
                    d.focus_dirty = true;
                }
            }
            DiscoverAction::Select(rank) => {
                d.selected = if d.selected == Some(rank) {
                    None
                } else {
                    Some(rank)
                };
                d.dirty = true;
            }
            DiscoverAction::Voir(rank) => self.discover_voir(rank),
            DiscoverAction::Realiste(rank) => self.discover_realiste(rank),
            DiscoverAction::Profil => crate::profil::open(false),
            DiscoverAction::Debug(json) => self.discover_debug(&json),
        }
    }

    fn discover_set_start(&mut self, key: &str) {
        let start = match self.discover.net {
            Some(_) => self.discover_resolve_start(key),
            None => {
                // Resolved once the network exists.
                self.discover.wanted = Some(key.to_string());
                return;
            }
        };
        self.discover.start = start;
        // Choosing a start again computes again (« position actuelle »
        // follows the camera or the runner only then).
        self.discover.routes_key = None;
        self.discover.controls_dirty = true;
    }

    /// A start by id, by name (folded), or `position`.
    fn discover_resolve_start(&self, key: &str) -> Start {
        if key == dui::POSITION_START {
            return Start::Position;
        }
        let Some(net) = &self.discover.net else {
            return Start::None;
        };
        if let Some(&i) = net.starts.iter().find(|&&i| net.places[i].id == key) {
            return Start::Place(i);
        }
        // US-33 (P0-1): a car park merged into a nearby one is its
        // representative.
        if let Some(i) = net.places.iter().position(|p| p.id == key) {
            let rep = net.start_of.get(i).copied().unwrap_or(i);
            if net.starts.contains(&rep) {
                return Start::Place(rep);
            }
        }
        let folded = fold_name(key.trim());
        net.starts
            .iter()
            .find(|&&i| !folded.is_empty() && fold_name(&net.places[i].name).contains(&folded))
            .map_or(Start::None, |&i| Start::Place(i))
    }

    /// Where « position actuelle » is: the runner, the walker, else the
    /// point at the centre of the view.
    fn discover_position(&self) -> [f64; 2] {
        if self.mode == CameraMode::Trail {
            let f = self.trail_feet();
            return [f[0], f[2]];
        }
        if let (CameraMode::Ground, Some((x, y))) = (self.mode, self.walker) {
            return [x, y];
        }
        self.centre_target().map_or(
            [
                f64::from(self.camera.position.x),
                f64::from(self.camera.position.z),
            ],
            |p| [p[0], p[2]],
        )
    }

    /// The start nearest to the centre of the view.
    fn discover_default_start(&self) -> Start {
        let Some(net) = &self.discover.net else {
            return Start::None;
        };
        let p = self.discover_position();
        net.starts
            .iter()
            .min_by(|&&i, &&j| {
                let d = |k: usize| {
                    let q = net.place_xy[k];
                    (q[0] - p[0]).hypot(q[1] - p[1])
                };
                d(i).total_cmp(&d(j))
            })
            .map_or(Start::None, |&i| Start::Place(i))
    }

    /// The network, once the trails, the refuges and the extract are in.
    fn discover_ensure_network(&mut self) {
        if self.discover.net.is_some() {
            return;
        }
        page::load();
        let trails_ready = self.trail_state.loaded || self.trail_state.failed;
        let refuges_ready = self.refuge_state.loaded || self.refuge_state.failed;
        if !trails_ready || !refuges_ready || self.discover.places.is_none() {
            return;
        }
        let t0 = now_ms();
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
        let mut places = places_from_refuges(&self.refuge_state.refuges);
        places.extend(places_from_peaks(&self.peaks));
        places.extend(self.discover.places.clone().unwrap_or_default());
        name_parkings(&mut places);
        let layout = &self.layout;
        let heights = &self.heights;
        let areas = self.trail_state.areas.clone();
        let net = Network::build(
            &ways,
            places,
            |lon, lat| {
                let (x, y) = projection.to_local(lon, lat);
                [x, y]
            },
            |x, y| ground_height(layout, heights, x, y).map(f64::from),
            |x, y| surface_at(areas.as_deref(), x, y),
            Params::v1(),
        );
        let starts: Vec<StartOption> = net
            .starts
            .iter()
            .map(|&i| StartOption::of(&net.places[i]))
            .collect();
        self.discover.net = Some(net);
        self.discover.build_ms = now_ms() - t0;
        page::paint_filters(&pyren3d_terrain::physio::materiel_ui::add_gear_filter(
            &dui::filters_markup(&starts),
            self.discover.filters.materiel,
        ));
        self.discover.start = match self.discover.wanted.take() {
            Some(key) => self.discover_resolve_start(&key),
            None => self.discover_default_start(),
        };
        self.discover.routes_key = None;
        self.discover.controls_dirty = true;
        self.discover.dirty = true;
        self.discover.info_dirty = true;
    }

    /// The routes of the start, with the profile's times (or Tobler's).
    fn discover_ensure_routes(&mut self) {
        if self.discover.net.is_none() {
            return;
        }
        let profile = crate::profil::active_profile();
        // US-30: the same grip as the Réaliste (wet rock and scree, fresh
        // snow above the isotherm), per segment from its altitude.
        let weather = self.weather.resolved.map(|r| r.values);
        let grip_sig = pyren3d_terrain::weather::grip_signature(
            pyren3d_terrain::weather::MeteoParams::v1(),
            weather.as_ref(),
        );
        // US-28: the Sac's packed carbohydrates move the « Ravitaillement
        // nécessaire » badge (times unchanged; an empty Sac changes nothing).
        let carbs_g = crate::sac::current().carbs_g();
        let key = (
            self.discover.start.clone(),
            crate::profil::version(),
            profile.is_some(),
            grip_sig ^ weather.map_or(0, |v| v.t_c.to_bits().rotate_left(7)),
            carbs_g.to_bits(),
            self.water.version,
        );
        if self.discover.routes_key.as_ref() == Some(&key) {
            return;
        }
        let t0 = now_ms();
        let position = self.discover_position();
        let d = &mut self.discover;
        let Some(net) = d.net.as_mut() else {
            return;
        };
        let node = match d.start {
            Start::None => None,
            Start::Place(i) => net.node_of(i),
            Start::Position => net.anchor_point(position),
        };
        // The visitor's profile stays in the page: the estimate runs here.
        let engine = profile.map(|p| Engine::new(p.athlete(Params::v1())));
        d.source = if engine.is_some() {
            TimeSource::Profile
        } else {
            TimeSource::Tobler
        };
        d.start_node = node;
        d.routes = node
            .map(|n| {
                let w = weather.as_ref().filter(|_| grip_sig != 0);
                let mut routes = net.routes_with(n, engine.as_ref(), &Limits::default(), w);
                if let Some(engine) = engine.as_ref() {
                    pyren3d_terrain::discover::routes::apply_packed_carbs(
                        &net.graph,
                        &mut routes,
                        engine,
                        w,
                        carbs_g,
                    );
                }
                routes
            })
            .unwrap_or_default();
        // US-29: « Point d'eau sur le parcours » (15 m, any potability).
        let radius = Params::v1().hydratation.remplir_m;
        d.water = d
            .routes
            .iter()
            .map(|r| {
                let line = net.graph.legs_line(&r.legs);
                route_water(&line, &self.water.local, &self.water.potable, radius)
            })
            .collect();
        // US-34: the gear each route asks (badge, filter, amber line).
        let t1 = now_ms();
        let w = weather.as_ref();
        let layout = &self.layout;
        let heights = &self.heights;
        let areas = self.trail_state.areas.clone();
        d.gear = d
            .routes
            .iter()
            .map(|r| {
                let mut pts = Vec::new();
                for leg in &r.legs {
                    let edge = &net.graph.edges[leg.edge];
                    let sampled = d.gear_edges.entry(leg.edge).or_insert_with(|| {
                        super::app_materiel::sample_edge(
                            &edge.line,
                            &edge.surface,
                            edge.step_m,
                            &|x, y| ground_height(layout, heights, x, y).map(f64::from),
                            &|x, y| {
                                areas
                                    .as_deref()
                                    .map(|a| a.flags_at(x, y))
                                    .unwrap_or_default()
                            },
                        )
                    });
                    pts.extend_from_slice(sampled);
                }
                pyren3d_terrain::physio::materiel::route_need(&pts, w)
            })
            .collect();
        d.gear_ms = now_ms() - t1;
        d.routes_key = Some(key);
        d.hover = None;
        d.selected = None;
        d.dirty = true;
        d.controls_dirty = true;
        d.info_dirty = true;
        d.compute_ms = now_ms() - t0;
    }

    /// US-34, `pyren3dMaterielInfo().discover`: the gear of each computed
    /// route (badge, need) and what the profile reads on it — the largest
    /// θ per class, the share of glacier above 10°, the steepest glacier
    /// point (WGS84) — for the recipe (« Aneto par le Portillón »).
    pub(super) fn discover_gear_report(&self) -> serde_json::Value {
        use pyren3d_terrain::physio::materiel::Winter;
        let d = &self.discover;
        let Some(net) = d.net.as_ref() else {
            return serde_json::Value::Null;
        };
        let routes: Vec<serde_json::Value> = d
            .routes
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let need = d.gear.get(i)?;
                let mut max = [0.0f64; 4];
                let (mut glacier, mut steep_glacier, mut piolet) = (0usize, 0usize, 0usize);
                let mut steepest: Option<(f64, [f64; 2])> = None;
                for leg in &r.legs {
                    let edge = &net.graph.edges[leg.edge];
                    let Some(pts) = d.gear_edges.get(&leg.edge) else {
                        continue;
                    };
                    for (k, q) in pts.iter().enumerate() {
                        let c = match q.ground.winter {
                            Winter::None => 0,
                            Winter::Snow => 1,
                            Winter::Neve => 2,
                            Winter::Glacier => 3,
                        };
                        max[c] = max[c].max(q.ground.theta_deg);
                        if c == 3 {
                            glacier += 1;
                            if q.ground.theta_deg > 10.0 {
                                steep_glacier += 1;
                            }
                            if q.ground.theta_deg > 30.0 {
                                piolet += 1;
                            }
                            if steepest.is_none_or(|s| q.ground.theta_deg > s.0) {
                                // Position: k-th sample of 5 m along the edge.
                                let p = point_along(&edge.line, k as f64 * super::app_materiel::EDGE_STEP_M);
                                steepest = Some((q.ground.theta_deg, p));
                            }
                        }
                    }
                }
                Some(serde_json::json!({
                    "name": r.name,
                    "badge": need.badge(),
                    "always": need.always.key(),
                    "weather": need.weather.key(),
                    "maxThetaDeg": { "dry": max[0], "snow": max[1], "neve": max[2], "glacier": max[3] },
                    "glacierSamples": glacier,
                    "glacierOver10": steep_glacier,
                    "glacierOver30": piolet,
                    "steepestGlacier": steepest.map(|(t, p)| {
                        let (lon, lat) = self.layout.projection.to_wgs84(p[0], p[1]);
                        serde_json::json!({ "thetaDeg": t, "lon": lon, "lat": lat })
                    }),
                }))
            })
            .collect();
        serde_json::json!({
            "computeMs": d.gear_ms,
            "edges": d.gear_edges.len(),
            "filter": d.filters.materiel.key(),
            "routes": routes,
        })
    }

    /// US-36: the refuges of each route at its estimated passage (start
    /// = the scene time now, the US-27 estimate spread along the route).
    fn discover_refuges_update(&mut self) {
        let start = self
            .refuge_start_override()
            .unwrap_or(self.scene_unix_ms() / 1_000.0);
        let sig = (
            self.discover.routes.len(),
            self.ravit.sites.len(),
            (start / 60.0).floor() as i64,
        );
        if sig == self.discover.refuges_sig && self.discover.refuges.len() == sig.0 {
            return;
        }
        let sites = &self.ravit.sites;
        let d = &mut self.discover;
        d.refuges_sig = sig;
        let Some(net) = d.net.as_ref() else {
            d.refuges.clear();
            return;
        };
        let p = &Params::v1().refuges;
        d.refuges = d
            .routes
            .iter()
            .map(|r| {
                let line = net.graph.legs_line(&r.legs);
                pyren3d_terrain::ravitaillement::proximite::route_refuges_of_line(
                    p,
                    &line,
                    sites,
                    start,
                    r.time.seconds,
                )
            })
            .collect();
    }

    /// US-36: the refuges of route `rank` (shown list).
    pub(super) fn discover_rank_refuges(
        &self,
        rank: usize,
    ) -> Option<pyren3d_terrain::ravitaillement::proximite::RouteRefuges> {
        let d = &self.discover;
        d.refuges.get(*d.shown.get(rank)?).cloned()
    }

    /// US-36: the refuges of the route in focus in the open panel.
    pub(super) fn discover_focus_refuges(
        &self,
    ) -> Option<pyren3d_terrain::ravitaillement::proximite::RouteRefuges> {
        let rank = self.discover.selected.filter(|_| self.discover.open)?;
        self.discover_rank_refuges(rank)
    }

    fn discover_results(&mut self) {
        self.discover_refuges_update();
        let d = &mut self.discover;
        let needs: Vec<_> = d.gear.iter().map(|n| n.max()).collect();
        // US-36: « Point d'eau sur le parcours » also counts the refuges
        // open at the estimated passage.
        let water: Vec<RouteWater> = d
            .water
            .iter()
            .enumerate()
            .map(|(i, w)| RouteWater {
                points: w.points + d.refuges.get(i).map_or(0, |r| r.open.len() as u32),
                ..*w
            })
            .collect();
        d.shown = pyren3d_terrain::discover::routes::select_with_gear(
            &d.routes, &water, &needs, &d.filters, d.sort,
        );
        page::sync_gear(d.filters.materiel.key());
        let state = if d.net.is_none() {
            ListState::Loading
        } else if d.start_node.is_none() {
            ListState::NoStart
        } else {
            ListState::Ready
        };
        if d.net.is_none() {
            page::paint_filters(&pyren3d_terrain::physio::materiel_ui::add_gear_filter(
                &dui::filters_markup(&[]),
                d.filters.materiel,
            ));
        }
        // US-32: « Générer un fantôme (GPX) », the third action of each card.
        let html =
            pyren3d_terrain::fantome::ui::add_discover_ghosts(&dui::results_markup_with_water(
                state, &d.routes, &d.water, &d.shown, d.sort, d.source, d.selected,
            ));
        // US-34: the gear badge and « Matériel manquant dans le Sac ».
        let gear_sac = crate::sac::materiel();
        let badges: Vec<(usize, String)> = d
            .shown
            .iter()
            .take(dui::MAX_ROWS)
            .enumerate()
            .filter_map(|(rank, &i)| {
                d.gear.get(i).map(|n| {
                    (
                        rank,
                        pyren3d_terrain::physio::materiel_ui::discover_badge_markup(*n, &gear_sac),
                    )
                })
            })
            .collect();
        // US-36: « Ravitaillement possible : Refuge de la Renclusa ».
        let mut badges = badges;
        for (rank, &i) in d.shown.iter().take(dui::MAX_ROWS).enumerate() {
            if let Some(r) = d.refuges.get(i) {
                let b = pyren3d_terrain::ravitaillement::ui::discover_badge(r);
                if !b.is_empty() {
                    badges.push((rank, b));
                }
            }
        }
        let html = pyren3d_terrain::physio::materiel_ui::add_discover_badges(&html, &badges);
        page::paint_results(&html);
        // The drawn routes follow the list.
        d.all_segments.clear();
        if let Some(net) = &d.net {
            let mut seen = vec![false; net.graph.edges.len()];
            let colour = hex_to_linear_rgba(dui::ACCENT, ROUTES_ALPHA);
            for &i in &d.shown {
                for leg in &d.routes[i].legs {
                    if !std::mem::replace(&mut seen[leg.edge], true) {
                        let line = &net.graph.edges[leg.edge].line;
                        push_route(
                            &mut d.all_segments,
                            line,
                            &self.layout,
                            &self.heights,
                            ROUTES_PX,
                            colour,
                        );
                    }
                }
            }
        }
        d.focus_dirty = true;
        d.info_dirty = true;
    }

    /// Uploads the routes and the one in focus (or nothing when closed).
    fn discover_upload(&mut self) {
        let d = &mut self.discover;
        let mut focus = Vec::new();
        d.marker_start = None;
        d.marker_dest = None;
        if d.open {
            if let (Some(net), Some(start)) = (&d.net, d.start_node) {
                let ground = |x: f64, y: f64| {
                    ground_height(&self.layout, &self.heights, x, y).unwrap_or(self.elevation_min)
                };
                let n = net.graph.nodes[start];
                d.marker_start = Some(Vec3::new(n.x as f32, ground(n.x, n.y), n.y as f32));
                if let Some(route) = d.focus() {
                    let colour = hex_to_linear_rgba(dui::ACCENT, 1.0);
                    let mut seen = vec![false; net.graph.edges.len()];
                    for leg in &route.legs {
                        if !std::mem::replace(&mut seen[leg.edge], true) {
                            push_route(
                                &mut focus,
                                &net.graph.edges[leg.edge].line,
                                &self.layout,
                                &self.heights,
                                FOCUS_PX,
                                colour,
                            );
                        }
                    }
                    let dest = &net.destinations[route.dest];
                    let node = net.graph.nodes[dest.node];
                    let altitude = dest.altitude_m.or(Some(node.h));
                    d.marker_dest = Some((
                        Vec3::new(node.x as f32, ground(node.x, node.y), node.y as f32),
                        dui::destination_label(&dest.name, altitude),
                    ));
                }
            }
        }
        d.focus_segments = focus.len();
        let all: &[TrailSegment] = if d.open { &d.all_segments } else { &[] };
        self.gpu.set_discover_routes(all, &focus);
        self.discover.info_dirty = true;
    }

    /// The start marker and the destination label, projected each frame.
    fn discover_markers(&self, view_proj: Mat4) {
        let d = &self.discover;
        if !d.open {
            page::paint_markers(None, None);
            return;
        }
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let at = |p: Vec3| project_css(view_proj, p + Vec3::Y * RIBBON_LIFT_M, css_w, css_h);
        let start = d.marker_start.and_then(at);
        let dest = d
            .marker_dest
            .as_ref()
            .and_then(|(p, label)| at(*p).map(|(x, y)| (x, y, label.as_str())));
        page::paint_markers(start, dest);
    }

    fn discover_sync_controls(&self) {
        let d = &self.discover;
        let (dmin, dmax, up, alt) = dui::slider_values(&d.filters);
        let start = match d.start {
            Start::Place(i) => d
                .net
                .as_ref()
                .map(|n| n.places[i].id.clone())
                .unwrap_or_default(),
            Start::Position => dui::POSITION_START.to_string(),
            Start::None => String::new(),
        };
        let note = match (&d.start, d.start_node, &d.net) {
            (Start::Position, None, Some(_)) => {
                Some("Aucun sentier à moins de 500 m de votre position.")
            }
            _ if d.places_failed => Some("Cols, lacs et parkings indisponibles."),
            _ => None,
        };
        let duration_text = dui::duration_range_text(dmin, dmax);
        let ascent_text = dui::limit_text(up, dui::ASCENT_TOP_M);
        let altitude_text = dui::limit_text(alt, dui::ALTITUDE_TOP_M);
        let kinds = RouteKind::ALL.map(|k| (k.key(), d.filters.kinds[k.index()]));
        let mut destinations = [("", true); 4];
        for (i, k) in DESTINATION_KINDS.iter().enumerate() {
            destinations[i] = (k.key(), d.filters.destinations[i]);
        }
        let summaries = dui::section_summaries(&d.filters);
        page::sync_controls(&Controls {
            summaries: &summaries,
            start: &start,
            start_note: note,
            duration_label: dui::duration_label(d.source),
            duration: (dmin, dmax, dui::DURATION_MAX_MIN),
            duration_text: &duration_text,
            ascent: up,
            ascent_text: &ascent_text,
            altitude: alt,
            altitude_text: &altitude_text,
            technicity: d.filters.technicity_max.and_then(Difficulty::grade),
            kinds,
            destinations,
            water: d.filters.water_point,
        });
    }

    /// The start of route `rank` and the direction of its first metres.
    fn discover_route_start(&self, rank: usize) -> Option<(f64, f64, f64)> {
        let d = &self.discover;
        let net = d.net.as_ref()?;
        let route = d.routes.get(*d.shown.get(rank)?)?;
        let n = net.graph.nodes[d.start_node?];
        let line = net.graph.legs_line(&route.legs);
        let ahead = line
            .iter()
            .find(|p| (p[0] - n.x).hypot(p[1] - n.y) > 5.0)
            .copied()
            .unwrap_or([n.x, n.y + 1.0]);
        let heading = (ahead[0] - n.x).atan2(ahead[1] - n.y).to_degrees();
        Some((n.x, n.y, heading.rem_euclid(360.0)))
    }

    /// US-32: the shared profile of route `rank` (`(key, name, profile)`),
    /// built once from its legs: what the autoplay and the ghost read.
    pub(super) fn discover_route_profile(
        &mut self,
        rank: usize,
    ) -> Option<(String, String, pyren3d_terrain::sortie::route::RouteProfile)> {
        let d = &self.discover;
        let net = d.net.as_ref()?;
        let route = d.routes.get(*d.shown.get(rank)?)?;
        let line = net.graph.legs_line(&route.legs);
        let tech = pyren3d_terrain::sortie::route::GraphTech::of(&net.graph, &route.legs);
        let legs: Vec<String> = route
            .legs
            .iter()
            .map(|l| format!("{}{}", l.edge, if l.forward { "+" } else { "-" }))
            .collect();
        let key = format!("route:{}", legs.join(","));
        let name = route.name.clone();
        let is_loop = route.kind == RouteKind::Loop;
        let p = self.sortie_route_profile(&key, &name, &line, &tech, is_loop)?;
        Some((key, name, p))
    }

    /// « Voir »: the flight of US-16 to the start of the route.
    fn discover_voir(&mut self, rank: usize) {
        let Some((x, y, _)) = self.discover_route_start(rank) else {
            return;
        };
        let h = ground_height(&self.layout, &self.heights, x, y).unwrap_or(self.elevation_min);
        self.discover.selected = Some(rank);
        self.discover.dirty = true;
        self.fly_to_point(Vec3::new(x as f32, h, y as f32));
    }

    /// « Partir en Réaliste »: the Trail, at the start, facing the route.
    /// The route stays drawn and in focus.
    fn discover_realiste(&mut self, rank: usize) {
        let Some((x, y, heading)) = self.discover_route_start(rank) else {
            return;
        };
        self.discover.selected = Some(rank);
        self.discover.dirty = true;
        let seconds = self.discover_route(rank).map(|r| r.time.seconds);
        let water = self.discover_rank_water(rank);
        let refuges = self.discover_rank_refuges(rank);
        // US-32: the route the autoplay follows (it wins over a track).
        let profile = self.discover_route_profile(rank);
        self.trail_start_realiste_at(x, y, heading);
        if let Some((key, name, p)) = profile.filter(|_| self.trail_realiste_active()) {
            self.sortie.route = Some(super::app_sortie::RouteChoice {
                key,
                name,
                source: "itineraire",
                estimate_s: seconds,
                track_id: None,
            });
            if let Some(run) = self.trail_run_mut() {
                run.route = Some(p);
            }
        }
        // US-28: the Sac's planned duration is this route's estimate, for
        // the session just started. US-29: its water points.
        if self.trail_realiste_active() {
            self.sac.route_s = seconds;
            self.sac.route_water = water;
            // US-36: its refuges at the estimated passage.
            self.sac.route_refuges = refuges;
        }
    }

    /// US-29: the water points of route `rank` (shown list).
    fn discover_rank_water(&self, rank: usize) -> Option<RouteWater> {
        let d = &self.discover;
        d.water.get(*d.shown.get(rank)?).copied()
    }

    /// US-29: the water points of the route in focus in the open panel
    /// (the Sac's « Points d'eau sur l'itinéraire »).
    pub(super) fn discover_focus_water(&self) -> Option<RouteWater> {
        let rank = self.discover.selected.filter(|_| self.discover.open)?;
        self.discover_rank_water(rank)
    }

    /// US-35: the US-27 estimated time of a shown route, s.
    pub(super) fn discover_route_seconds(&self, rank: usize) -> Option<f64> {
        self.discover_route(rank).map(|r| r.time.seconds)
    }

    fn discover_route(&self, rank: usize) -> Option<&Route> {
        let d = &self.discover;
        d.routes.get(*d.shown.get(rank)?)
    }

    /// US-28: the route in focus in the open panel, `(rank, name)`: where
    /// the Sac's « Partir en Réaliste » starts.
    pub(super) fn discover_focus(&self) -> Option<(usize, String)> {
        let rank = self.discover.selected.filter(|_| self.discover.open)?;
        self.discover_route(rank).map(|r| (rank, r.name.clone()))
    }

    /// The Sac's « Partir en Réaliste » on the route in focus.
    pub(super) fn discover_realiste_from_sac(&mut self, rank: usize) {
        self.discover_realiste(rank);
    }

    /// `pyren3dDecouvrirOpen` / `pyren3dDecouvrirSet`.
    fn discover_debug(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if v["close"].as_bool() == Some(true) || v["open"].as_bool() == Some(false) {
            self.discover_set_open(false);
            return;
        }
        if v["open"].as_bool() == Some(true) {
            self.discover_set_open(true);
        }
        if let Some(start) = v["start"].as_str() {
            self.discover_set_start(start);
        }
        let d = &mut self.discover;
        if v["reset"].as_bool() == Some(true) {
            d.filters = Filters::default();
            d.sort = SortKey::Time;
            d.filters_changed();
        }
        if let Some(f) = v.get("filters").and_then(|f| f.as_object()) {
            let num = |k: &str| f.get(k).map(|x| x.as_f64());
            if let Some(m) = num("durationMin") {
                d.filters.duration_min_s = m.filter(|m| *m > 0.0).map(|m| m * 60.0);
            }
            if let Some(m) = num("durationMax") {
                d.filters.duration_max_s = m.map(|m| m * 60.0);
            }
            if let Some(m) = num("ascentMax") {
                d.filters.ascent_max_m = m;
            }
            if let Some(m) = num("altitudeMax") {
                d.filters.altitude_max_m = m;
            }
            if let Some(t) = f.get("techMax") {
                d.filters.technicity_max = t
                    .as_str()
                    .and_then(|g| dui::GRADES.into_iter().find(|x| x.grade() == Some(g)));
            }
            if let Some(list) = f.get("types").and_then(|x| x.as_array()) {
                d.filters.kinds = [false; 3];
                for k in list
                    .iter()
                    .filter_map(|x| x.as_str())
                    .filter_map(RouteKind::from_key)
                {
                    d.filters.kinds[k.index()] = true;
                }
            }
            if let Some(list) = f.get("destinations").and_then(|x| x.as_array()) {
                d.filters.destinations = [false; 4];
                for k in list
                    .iter()
                    .filter_map(|x| x.as_str())
                    .filter_map(PlaceKind::from_key)
                {
                    if let Some(i) = DESTINATION_KINDS.iter().position(|&x| x == k) {
                        d.filters.destinations[i] = true;
                    }
                }
            }
            if let Some(w) = f.get("water").and_then(|x| x.as_bool()) {
                d.filters.water_point = w;
            }
            if let Some(g) = f
                .get("materiel")
                .and_then(|x| x.as_str())
                .and_then(pyren3d_terrain::physio::materiel::GearFilter::from_key)
            {
                d.filters.materiel = g;
            }
            d.filters_changed();
        }
        if let Some(sort) = v["sort"].as_str().and_then(SortKey::from_key) {
            d.sort = sort;
            d.filters_changed();
        }
        if let Some(h) = v.get("hover") {
            let rank = h.as_u64().map(|x| x as usize);
            if d.hover != rank {
                d.hover = rank;
                d.focus_dirty = true;
            }
        }
        if let Some(s) = v.get("select") {
            d.selected = s.as_u64().map(|x| x as usize);
            d.dirty = true;
        }
        if let Some(r) = v["voir"].as_u64() {
            self.discover_voir(r as usize);
        }
        if let Some(r) = v["realiste"].as_u64() {
            self.discover_realiste(r as usize);
        }
        self.discover.info_dirty = true;
    }

    /// `pyren3dDecouvrirInfo()`.
    fn publish_discover_info(&self) {
        let d = &self.discover;
        let start = match (&d.start, &d.net) {
            (Start::Place(i), Some(net)) => serde_json::json!({
                "id": net.places[*i].id,
                "name": net.places[*i].name,
                "kind": net.places[*i].kind.key(),
            }),
            (Start::Position, _) => serde_json::json!({ "id": "position" }),
            _ => serde_json::Value::Null,
        };
        let results: Vec<serde_json::Value> = d
            .shown
            .iter()
            .take(dui::MAX_ROWS)
            .enumerate()
            .map(|(rank, &i)| {
                let r = &d.routes[i];
                serde_json::json!({
                    "rank": rank,
                    "name": r.name,
                    "type": r.kind.key(),
                    "destination": r.dest_name,
                    "destinationKind": r.dest_kind.key(),
                    "distanceM": r.distance_m.round(),
                    "ascentM": r.ascent_m.round(),
                    "descentM": r.descent_m.round(),
                    "altitudeMaxM": r.max_altitude_m.round(),
                    "technicity": r.difficulty.grade().unwrap_or("non coté"),
                    "partlyUnrated": r.partly_unrated,
                    "timeS": r.time.seconds.round(),
                    "timeText": pyren3d_terrain::format_duration(r.time.seconds),
                    "source": r.time.source.key(),
                    "refuel": r.time.refuel_needed,
                    "waterPoints": d.water.get(i).map_or(0, |w| w.points),
                    "refugesOpen": d.refuges.get(i).map(|r| r.open.clone()),
                    "refugesUnverified": d.refuges.get(i).map(|r| r.unverified.clone()),
                    "refugesClosed": d.refuges.get(i).map(|r| r.closed.iter().map(|c| c.0.clone()).collect::<Vec<_>>()),
                    "refugeBadge": d.refuges.get(i).and_then(|r| r.open.first().map(|n| format!("Ravitaillement possible : {n}"))),
                    "gearNeed": d.gear.get(i).map(|n| n.max().key()),
                    "gearBadge": d.gear.get(i).and_then(|n| n.badge()),
                    "gearMissing": d.gear.get(i).map(|n| n.missing_items(&crate::sac::materiel()).iter().map(|x| x.key()).collect::<Vec<_>>()),
                    "waterNonGuaranteed": d.water.get(i).map_or(0, |w| w.non_guaranteed),
                })
            })
            .collect();
        let f = &d.filters;
        let info = serde_json::json!({
            "open": d.open,
            "ready": d.net.is_some(),
            "placesFailed": d.places_failed,
            "start": start,
            "startOnGraph": d.start_node.is_some(),
            "starts": d.net.as_ref().map_or(0, |n| n.starts.len()),
            "timeSource": d.source.key(),
            "filters": {
                "durationMin": minutes(f.duration_min_s),
                "durationMax": minutes(f.duration_max_s),
                "ascentMax": f.ascent_max_m,
                "techMax": f.technicity_max.and_then(Difficulty::grade),
                "altitudeMax": f.altitude_max_m,
                "types": RouteKind::ALL.iter().filter(|k| f.kinds[k.index()]).map(|k| k.key()).collect::<Vec<_>>(),
                "destinations": DESTINATION_KINDS.iter().enumerate().filter(|(i, _)| f.destinations[*i]).map(|(_, k)| k.key()).collect::<Vec<_>>(),
                "water": f.water_point,
                "materiel": f.materiel.key(),
                "active": f.active(),
            },
            "sort": d.sort.key(),
            "total": d.routes.len(),
            "count": d.shown.len(),
            "results": results,
            "hover": d.hover,
            "selected": d.selected,
            "focus": d.focus().map(|r| r.name.clone()),
            "highlighted": {
                "routes": if d.open { d.shown.len() } else { 0 },
                "segments": if d.open { d.all_segments.len() } else { 0 },
                "focusSegments": d.focus_segments,
                "trailsLayerVisible": self.trail_state.toggle.visible,
            },
            "graph": d.net.as_ref().map(|n| serde_json::json!({
                "nodes": n.graph.nodes.len(),
                "edges": n.graph.edges.len(),
                "destinations": n.destinations.len(),
            })),
            "buildMs": d.build_ms.round(),
            "computeMs": d.compute_ms.round(),
        });
        page::set_info_json(info.to_string());
    }
}

impl DiscoverState {
    fn filters_changed(&mut self) {
        self.dirty = true;
        self.controls_dirty = true;
        self.hover = None;
        self.selected = None;
    }
}

/// Appends a route stretch (local metres), draped on the loaded heights
/// every `DRAW_STEP_M` at most, lifted like the trails, in `colour`.
fn push_route(
    out: &mut Vec<TrailSegment>,
    line: &[[f64; 2]],
    layout: &pyren3d_terrain::QuadtreeLayout,
    heights: &std::collections::HashMap<pyren3d_terrain::TileId, Vec<u16>>,
    width_px: f32,
    colour: [f32; 4],
) {
    let mut pts: Vec<[f32; 3]> = Vec::with_capacity(line.len() * 2);
    let mut last_h = 0.0f32;
    let mut add = |x: f64, y: f64, pts: &mut Vec<[f32; 3]>| {
        let h = ground_height(layout, heights, x, y).unwrap_or(last_h);
        last_h = h;
        pts.push([x as f32, h + RIBBON_LIFT_M, y as f32]);
    };
    for w in line.windows(2) {
        let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let n = ((len / DRAW_STEP_M).ceil() as usize).max(1);
        for k in 0..n {
            let t = k as f64 / n as f64;
            add(
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
                &mut pts,
            );
        }
    }
    if let Some(p) = line.last() {
        add(p[0], p[1], &mut pts);
    }
    let first = out.len();
    // A solid grade gives the solid stroke; width and colour are ours.
    push_trail_segments(out, &pts, Difficulty::T2, 0.0);
    for s in &mut out[first..] {
        s.style[0] = width_px;
        s.color = colour;
    }
}

/// The point at distance `d` along a polyline (its end beyond).
fn point_along(line: &[[f64; 2]], d: f64) -> [f64; 2] {
    let mut left = d;
    for w in line.windows(2) {
        let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        if left <= len && len > 1e-9 {
            let u = left / len;
            return [
                w[0][0] + u * (w[1][0] - w[0][0]),
                w[0][1] + u * (w[1][1] - w[0][1]),
            ];
        }
        left -= len;
    }
    line.last().copied().unwrap_or([0.0, 0.0])
}
