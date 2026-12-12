//! Routes from a start on the trail graph: generation (aller simple,
//! aller-retour, boucle), metrics, estimated time (US-25 engine at the
//! middle of Z2, or the generic Tobler estimate without a profile), strict
//! filters and one sort chosen by the user (choice 6.7 A: no composite
//! score).

use std::collections::HashMap;

use super::graph::{Graph, Leg};
use super::places::PlaceKind;
use crate::physio::estimate::{estimate, estimate_with_intake, Segment};
use crate::physio::model::{Engine, Modifiers};
use crate::physio::params::Params;
use crate::search::fold_name;
use crate::trails::Difficulty;
use crate::weather::openmeteo::CellValues;
use crate::weather::{grip_at, m_tech_with_grip, Grip, MeteoParams};

/// Shape of a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RouteKind {
    Loop,
    OutAndBack,
    OneWay,
}

impl RouteKind {
    pub const ALL: [RouteKind; 3] = [RouteKind::Loop, RouteKind::OutAndBack, RouteKind::OneWay];

    pub fn index(self) -> usize {
        match self {
            RouteKind::Loop => 0,
            RouteKind::OutAndBack => 1,
            RouteKind::OneWay => 2,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            RouteKind::Loop => "boucle",
            RouteKind::OutAndBack => "aller-retour",
            RouteKind::OneWay => "aller-simple",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        RouteKind::ALL.into_iter().find(|k| k.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            RouteKind::Loop => "Boucle",
            RouteKind::OutAndBack => "Aller-retour",
            RouteKind::OneWay => "Aller simple",
        }
    }
}

/// The destination kinds of the page, in the order of the filter.
pub const DESTINATION_KINDS: [PlaceKind; 4] = [
    PlaceKind::Peak,
    PlaceKind::Lake,
    PlaceKind::Refuge,
    PlaceKind::Col,
];

fn destination_index(kind: PlaceKind) -> Option<usize> {
    DESTINATION_KINDS.iter().position(|&k| k == kind)
}

/// A place anchored on the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Destination {
    /// Index in the caller's place list.
    pub place: usize,
    pub kind: PlaceKind,
    pub name: String,
    pub node: usize,
    /// Altitude of the place itself (a summit's), when known.
    pub altitude_m: Option<f64>,
}

/// Bounds of the search (designer choices, `docs/decouverte.md`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Longest aller simple, and longest way out of a loop, metres.
    pub max_one_way_m: f64,
    /// Longest route (aller-retour, boucle), metres.
    pub max_total_m: f64,
    /// Destinations kept per kind, nearest first.
    pub per_kind: usize,
    /// A destination nearer than this to the start is not one, metres.
    pub min_destination_m: f64,
    /// Cost factor of the way out when looking for the way back.
    pub loop_penalty: f64,
    /// Largest share of the way back on the way out for a « boucle ».
    pub loop_max_overlap: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_one_way_m: 25_000.0,
            max_total_m: 40_000.0,
            per_kind: 20,
            min_destination_m: 250.0,
            loop_penalty: 6.0,
            loop_max_overlap: 0.25,
        }
    }
}

/// Where the time comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeSource {
    /// US-25 engine, the visitor's or the account's profile, Z2.
    Profile,
    /// Generic estimate, no profile (Tobler 1993).
    Tobler,
}

impl TimeSource {
    pub fn key(self) -> &'static str {
        match self {
            TimeSource::Profile => "profile",
            TimeSource::Tobler => "tobler",
        }
    }
}

/// The estimated moving time of a route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteTime {
    pub seconds: f64,
    pub source: TimeSource,
    /// « Ravitaillement nécessaire » (profile only).
    pub refuel_needed: bool,
    pub refuel_at_m: Option<f64>,
    pub out_of_domain: bool,
    pub altitude_extrapolated: bool,
}

impl Default for RouteTime {
    fn default() -> Self {
        Self {
            seconds: 0.0,
            source: TimeSource::Tobler,
            refuel_needed: false,
            refuel_at_m: None,
            out_of_domain: false,
            altitude_extrapolated: false,
        }
    }
}

/// One proposed route.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// Stable within one generation.
    pub id: usize,
    pub kind: RouteKind,
    /// Index in the destination list given to [`generate`].
    pub dest: usize,
    pub dest_kind: PlaceKind,
    pub dest_name: String,
    pub name: String,
    pub legs: Vec<Leg>,
    /// The first `out_legs` legs reach the destination.
    pub out_legs: usize,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    pub max_altitude_m: f64,
    /// Hardest graded stretch (`Unrated` when nothing is graded).
    pub difficulty: Difficulty,
    /// Some stretches are not graded.
    pub partly_unrated: bool,
    pub time: RouteTime,
}

/// Segments of the legs, one per profile piece (≤ 25 m), for the estimate.
pub fn route_segments(graph: &Graph, legs: &[Leg]) -> Vec<Segment> {
    route_segments_with(graph, legs, None)
}

/// The same with the weather's grip (US-30) at each piece's altitude: wet
/// rock and scree +0,05, fresh snow above the 0 °C isotherm counted as
/// snow (`weather::m_tech_with_grip`, technicity table of
/// `modele-physio.v1.json`). `None`, or a dry piece: the graph's `m_tech`,
/// exactly as [`route_segments`].
pub fn route_segments_with(
    graph: &Graph,
    legs: &[Leg],
    weather: Option<&CellValues>,
) -> Vec<Segment> {
    let meteo = MeteoParams::v1();
    let mut out = Vec::new();
    for leg in legs {
        let e = &graph.edges[leg.edge];
        let n = e.pieces();
        for i in 0..n {
            let k = if leg.forward { i } else { n - 1 - i };
            let (h0, h1) = if leg.forward {
                (e.heights[k], e.heights[k + 1])
            } else {
                (e.heights[k + 1], e.heights[k])
            };
            let altitude_m = 0.5 * (h0 + h1);
            let grip = weather.map_or(Grip::default(), |v| grip_at(meteo, v, altitude_m));
            let m_tech = match e.surface.get(k) {
                Some(&surface) if !grip.neutral() => {
                    m_tech_with_grip(Params::v1(), meteo, Some(e.difficulty), surface, grip)
                }
                _ => e.tech[k],
            };
            out.push(Segment {
                length_m: e.step_m,
                slope: (h1 - h0) / e.step_m,
                altitude_m,
                m_tech,
            });
        }
    }
    out
}

/// Tobler's hiking function (Tobler 1993), km/h, `slope` = dh / dx.
pub fn tobler_speed_kmh(slope: f64) -> f64 {
    6.0 * (-3.5 * (slope + 0.05).abs()).exp()
}

/// Generic time over `segments`, seconds: Σ length / Tobler speed.
pub fn tobler_seconds(segments: &[Segment]) -> f64 {
    segments
        .iter()
        .map(|s| s.length_m / (tobler_speed_kmh(s.slope) / 3.6))
        .sum()
}

/// The time of a route: the profile's engine (US-25 `estimate`, middle of
/// Z2, moving time) or, without a profile, Tobler.
pub fn route_time(engine: Option<&Engine>, segments: &[Segment]) -> RouteTime {
    match engine {
        Some(engine) => {
            let e = estimate(engine, segments, &Modifiers::default());
            RouteTime {
                seconds: e.moving_s,
                source: TimeSource::Profile,
                refuel_needed: e.refuel_needed,
                refuel_at_m: e.refuel_at_m,
                out_of_domain: e.out_of_domain,
                altitude_extrapolated: e.altitude_extrapolated,
            }
        }
        None => RouteTime {
            seconds: tobler_seconds(segments),
            source: TimeSource::Tobler,
            ..RouteTime::default()
        },
    }
}

fn reversed(legs: &[Leg]) -> Vec<Leg> {
    legs.iter()
        .rev()
        .map(|l| Leg {
            edge: l.edge,
            forward: !l.forward,
        })
        .collect()
}

fn legs_length(graph: &Graph, legs: &[Leg]) -> f64 {
    legs.iter().map(|l| graph.edges[l.edge].length_m).sum()
}

fn make_route(
    graph: &Graph,
    kind: RouteKind,
    dest: usize,
    d: &Destination,
    legs: Vec<Leg>,
    out_legs: usize,
) -> Route {
    let segments = route_segments(graph, &legs);
    let mut ascent = 0.0;
    let mut descent = 0.0;
    let mut distance = 0.0;
    for s in &segments {
        distance += s.length_m;
        let rise = s.slope * s.length_m;
        if rise > 0.0 {
            ascent += rise;
        } else {
            descent -= rise;
        }
    }
    let mut max_alt = f64::MIN;
    let mut difficulty = Difficulty::Unrated;
    let mut partly_unrated = false;
    for l in &legs {
        let e = &graph.edges[l.edge];
        max_alt = max_alt.max(e.max_altitude_m());
        if e.difficulty == Difficulty::Unrated {
            partly_unrated = true;
        }
        difficulty = difficulty.max(e.difficulty);
    }
    let name = match kind {
        RouteKind::Loop => format!("Boucle par {}", d.name),
        _ => d.name.clone(),
    };
    Route {
        id: 0,
        kind,
        dest,
        dest_kind: d.kind,
        dest_name: d.name.clone(),
        name,
        legs,
        out_legs,
        distance_m: distance,
        ascent_m: ascent,
        descent_m: descent,
        max_altitude_m: max_alt,
        difficulty,
        partly_unrated: partly_unrated && difficulty != Difficulty::Unrated,
        time: RouteTime::default(),
    }
}

/// Every route from `start` to the destinations within the limits:
/// shortest path out (aller simple), the same path back (aller-retour), and
/// a « boucle » when a way back that mostly avoids the way out exists
/// (shortest path back with the way out made `loop_penalty` times dearer,
/// kept when at most `loop_max_overlap` of it is on the way out). Times are
/// not filled in (see [`estimate_all`]).
pub fn generate(graph: &Graph, start: usize, dests: &[Destination], limits: &Limits) -> Vec<Route> {
    let tree = graph.shortest(start, limits.max_one_way_m, |_| 1.0);
    // Nearest per (kind, name), then `per_kind` per kind.
    let mut best: HashMap<(PlaceKind, String), usize> = HashMap::new();
    for (i, d) in dests.iter().enumerate() {
        if d.node == start || !tree.reached(d.node) || destination_index(d.kind).is_none() {
            continue;
        }
        if tree.cost[d.node] < limits.min_destination_m {
            continue;
        }
        let key = (d.kind, fold_name(&d.name));
        match best.get(&key) {
            Some(&j) if tree.cost[dests[j].node] <= tree.cost[d.node] => {}
            _ => {
                best.insert(key, i);
            }
        }
    }
    let mut chosen: Vec<usize> = best.into_values().collect();
    chosen.sort_by(|&i, &j| {
        tree.cost[dests[i].node]
            .total_cmp(&tree.cost[dests[j].node])
            .then(i.cmp(&j))
    });
    let mut per_kind: HashMap<PlaceKind, usize> = HashMap::new();
    chosen.retain(|&i| {
        let n = per_kind.entry(dests[i].kind).or_default();
        *n += 1;
        *n <= limits.per_kind
    });
    let mut routes = Vec::new();
    for i in chosen {
        let d = &dests[i];
        let Some(out) = graph.path(&tree, d.node) else {
            continue;
        };
        let out_len = tree.cost[d.node];
        routes.push(make_route(
            graph,
            RouteKind::OneWay,
            i,
            d,
            out.clone(),
            out.len(),
        ));
        if 2.0 * out_len <= limits.max_total_m {
            let mut legs = out.clone();
            legs.extend(reversed(&out));
            routes.push(make_route(
                graph,
                RouteKind::OutAndBack,
                i,
                d,
                legs,
                out.len(),
            ));
        }
        // The way back, avoiding the way out.
        let used: Vec<usize> = out.iter().map(|l| l.edge).collect();
        let budget = (limits.max_total_m - out_len).max(0.0);
        let back_tree = graph.shortest(d.node, budget * limits.loop_penalty, |e| {
            if used.contains(&e) {
                limits.loop_penalty
            } else {
                1.0
            }
        });
        let Some(back) = graph.path(&back_tree, start) else {
            continue;
        };
        let back_len = legs_length(graph, &back);
        if back_len <= 0.0 || out_len + back_len > limits.max_total_m {
            continue;
        }
        let shared: f64 = back
            .iter()
            .filter(|l| used.contains(&l.edge))
            .map(|l| graph.edges[l.edge].length_m)
            .sum();
        if shared / back_len > limits.loop_max_overlap {
            continue;
        }
        let mut legs = out.clone();
        legs.extend(back);
        routes.push(make_route(graph, RouteKind::Loop, i, d, legs, out.len()));
    }
    for (id, r) in routes.iter_mut().enumerate() {
        r.id = id;
    }
    routes
}

/// Fills in the time of every route.
pub fn estimate_all(graph: &Graph, routes: &mut [Route], engine: Option<&Engine>) {
    estimate_all_with(graph, routes, engine, None);
}

/// The same under the weather's grip (US-30, [`route_segments_with`]).
pub fn estimate_all_with(
    graph: &Graph,
    routes: &mut [Route],
    engine: Option<&Engine>,
    weather: Option<&CellValues>,
) {
    for r in routes {
        let segments = route_segments_with(graph, &r.legs, weather);
        r.time = route_time(engine, &segments);
    }
}

/// US-28, « badge du 27 »: the Sac's packed carbohydrates `carbs_g` taken
/// at a constant `min(60 g/h, carbs / estimated time)` from the absorption
/// delay on. Only the glycogen badge (« Ravitaillement nécessaire ») of the
/// profile's routes changes; the times never do. An empty Sac changes
/// nothing (the routes stay exactly as [`estimate_all_with`] left them).
pub fn apply_packed_carbs(
    graph: &Graph,
    routes: &mut [Route],
    engine: &Engine,
    weather: Option<&CellValues>,
    carbs_g: f64,
) {
    if carbs_g <= 0.0 {
        return;
    }
    let a = &engine.params.alimentation;
    for r in routes
        .iter_mut()
        .filter(|r| r.time.source == TimeSource::Profile)
    {
        let rate = crate::physio::sac::estimate_intake_g_per_h(a, carbs_g, r.time.seconds);
        if rate <= 0.0 {
            continue;
        }
        let segments = route_segments_with(graph, &r.legs, weather);
        let e = estimate_with_intake(
            engine,
            &segments,
            &Modifiers::default(),
            rate,
            a.delai_absorption_s,
        );
        r.time.refuel_needed = e.refuel_needed;
        r.time.refuel_at_m = e.refuel_at_m;
    }
}

/// The strict filters (all ANDed). `None` or `true` everywhere is « all ».
#[derive(Clone, Debug, PartialEq)]
pub struct Filters {
    pub duration_min_s: Option<f64>,
    pub duration_max_s: Option<f64>,
    pub ascent_max_m: Option<f64>,
    /// Hardest grade allowed (stretches not graded never exclude a route).
    pub technicity_max: Option<Difficulty>,
    pub altitude_max_m: Option<f64>,
    /// By [`RouteKind::index`].
    pub kinds: [bool; 3],
    /// By [`DESTINATION_KINDS`].
    pub destinations: [bool; 4],
    /// US-29: « Point d'eau sur le parcours » — only routes passing within
    /// `remplir_m` (15 m) of a water point, any potability (off by default:
    /// the list is exactly the US-27 one). The water of each route is
    /// given to [`select_with_water`]. Hydration does not enter the
    /// estimated times nor the badges in v1.
    pub water_point: bool,
    /// US-34: « Matériel technique : aucun / crampons / crampons et
    /// piolet » (strict). The need of each route is given to
    /// [`select_with_gear`].
    pub materiel: crate::physio::materiel::GearFilter,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            duration_min_s: None,
            duration_max_s: None,
            ascent_max_m: None,
            technicity_max: None,
            altitude_max_m: None,
            kinds: [true; 3],
            destinations: [true; 4],
            water_point: false,
            materiel: crate::physio::materiel::GearFilter::All,
        }
    }
}

impl Filters {
    /// Whether `route` passes every active filter (bounds inclusive).
    pub fn passes(&self, route: &Route) -> bool {
        let t = route.time.seconds;
        self.duration_min_s.is_none_or(|m| t >= m)
            && self.duration_max_s.is_none_or(|m| t <= m)
            && self.ascent_max_m.is_none_or(|m| route.ascent_m <= m)
            && self.technicity_max.is_none_or(|m| route.difficulty <= m)
            && self
                .altitude_max_m
                .is_none_or(|m| route.max_altitude_m <= m)
            && self.kinds[route.kind.index()]
            && destination_index(route.dest_kind).is_some_and(|i| self.destinations[i])
    }

    /// Number of filters narrowing the list.
    pub fn active(&self) -> usize {
        [
            self.duration_min_s.is_some() || self.duration_max_s.is_some(),
            self.ascent_max_m.is_some(),
            self.technicity_max.is_some(),
            self.altitude_max_m.is_some(),
            self.kinds.iter().any(|k| !k),
            self.destinations.iter().any(|k| !k),
            self.water_point,
            self.materiel != crate::physio::materiel::GearFilter::All,
        ]
        .iter()
        .filter(|&&a| a)
        .count()
    }
}

/// The one sort criterion chosen by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortKey {
    /// Shortest estimated time first (default).
    Time,
    /// Shortest first.
    Distance,
    /// Least climbing first.
    Ascent,
    /// Highest point first.
    Altitude,
    /// Easiest first.
    Technicity,
}

impl SortKey {
    pub const ALL: [SortKey; 5] = [
        SortKey::Time,
        SortKey::Distance,
        SortKey::Ascent,
        SortKey::Altitude,
        SortKey::Technicity,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SortKey::Time => "temps",
            SortKey::Distance => "distance",
            SortKey::Ascent => "dplus",
            SortKey::Altitude => "altitude",
            SortKey::Technicity => "technicite",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        SortKey::ALL.into_iter().find(|k| k.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Time => "temps estimé",
            SortKey::Distance => "distance",
            SortKey::Ascent => "dénivelé positif",
            SortKey::Altitude => "altitude max (plus haut d’abord)",
            SortKey::Technicity => "technicité (plus facile d’abord)",
        }
    }
}

/// The routes passing `filters`, as indices into `routes`, in the order of
/// `sort`. Ties: estimated time, then name, then id (stable). Without
/// water data (see [`select_with_water`]) the water filter keeps nothing.
pub fn select(routes: &[Route], filters: &Filters, sort: SortKey) -> Vec<usize> {
    select_with_water(routes, &[], filters, sort)
}

/// [`select_with_water`] with the gear each route needs (`needs[i]` for
/// `routes[i]`, US-34): the filter « Matériel technique » keeps the
/// routes asking at most the chosen gear (a route without data asks
/// nothing).
pub fn select_with_gear(
    routes: &[Route],
    water: &[crate::physio::points_eau::RouteWater],
    needs: &[crate::physio::materiel::Need],
    filters: &Filters,
    sort: SortKey,
) -> Vec<usize> {
    let mut out = select_with_water(routes, water, filters, sort);
    out.retain(|&i| {
        filters
            .materiel
            .passes(needs.get(i).copied().unwrap_or_default())
    });
    out
}

/// [`select`] with the water points of each route (`water[i]` for
/// `routes[i]`, US-29); the filter « Point d'eau sur le parcours » keeps the
/// routes with at least one.
pub fn select_with_water(
    routes: &[Route],
    water: &[crate::physio::points_eau::RouteWater],
    filters: &Filters,
    sort: SortKey,
) -> Vec<usize> {
    let has_water = |i: usize| water.get(i).is_some_and(|w| w.points > 0);
    let mut out: Vec<usize> = (0..routes.len())
        .filter(|&i| filters.passes(&routes[i]) && (!filters.water_point || has_water(i)))
        .collect();
    out.sort_by(|&i, &j| {
        let (a, b) = (&routes[i], &routes[j]);
        let primary = match sort {
            SortKey::Time => a.time.seconds.total_cmp(&b.time.seconds),
            SortKey::Distance => a.distance_m.total_cmp(&b.distance_m),
            SortKey::Ascent => a.ascent_m.total_cmp(&b.ascent_m),
            SortKey::Altitude => b.max_altitude_m.total_cmp(&a.max_altitude_m),
            SortKey::Technicity => a.difficulty.cmp(&b.difficulty),
        };
        primary
            .then(a.time.seconds.total_cmp(&b.time.seconds))
            .then_with(|| a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::super::graph::tests::build_network;
    use super::super::graph::{Graph, WayInput};
    use super::*;
    use crate::physio::model::Conditions;
    use crate::physio::model::{Athlete, Surface};
    use crate::physio::params::Params;
    use crate::physio::session::{Realiste, StepInput};

    fn athlete() -> Athlete {
        Athlete {
            mass_kg: 70.0,
            vo2max: 50.0,
            hr_max: 190.0,
            hr_rest: 50.0,
            threshold_fcr: None,
            glycogen0_g: 540.0,
        }
    }

    fn node(g: &Graph, x: f64, y: f64) -> usize {
        g.nodes.iter().position(|n| n.x == x && n.y == y).unwrap()
    }

    fn dest(g: &Graph, place: usize, kind: PlaceKind, name: &str, x: f64, y: f64) -> Destination {
        Destination {
            place,
            kind,
            name: name.to_string(),
            node: node(g, x, y),
            altitude_m: None,
        }
    }

    fn route(
        kind: RouteKind,
        name: &str,
        t: f64,
        d: f64,
        up: f64,
        alt: f64,
        diff: Difficulty,
    ) -> Route {
        Route {
            id: 0,
            kind,
            dest: 0,
            dest_kind: PlaceKind::Peak,
            dest_name: name.to_string(),
            name: name.to_string(),
            legs: Vec::new(),
            out_legs: 0,
            distance_m: d,
            ascent_m: up,
            descent_m: up,
            max_altitude_m: alt,
            difficulty: diff,
            partly_unrated: false,
            time: RouteTime {
                seconds: t,
                ..RouteTime::default()
            },
        }
    }

    fn sample_routes() -> Vec<Route> {
        let mut v = vec![
            route(
                RouteKind::OutAndBack,
                "Lac",
                3.0 * 3600.0,
                8_000.0,
                800.0,
                2_500.0,
                Difficulty::T3,
            ),
            route(
                RouteKind::Loop,
                "Boucle",
                2.0 * 3600.0,
                7_000.0,
                400.0,
                2_300.0,
                Difficulty::T2,
            ),
            route(
                RouteKind::OneWay,
                "Col",
                1.0 * 3600.0,
                4_000.0,
                600.0,
                2_700.0,
                Difficulty::Unrated,
            ),
            route(
                RouteKind::OutAndBack,
                "Pic",
                5.0 * 3600.0,
                10_000.0,
                1_300.0,
                3_400.0,
                Difficulty::T4,
            ),
            // Same time as « Lac »: tie broken by name.
            route(
                RouteKind::OutAndBack,
                "Aiguille",
                3.0 * 3600.0,
                9_000.0,
                800.0,
                2_900.0,
                Difficulty::T3,
            ),
        ];
        v[2].dest_kind = PlaceKind::Col;
        v[0].dest_kind = PlaceKind::Lake;
        for (i, r) in v.iter_mut().enumerate() {
            r.id = i;
        }
        v
    }

    #[test]
    fn tobler_flat_and_slopes() {
        // 6 · e^(−0,175) ≈ 5,04 km/h on the flat.
        assert!((tobler_speed_kmh(0.0) - 5.036).abs() < 1e-3);
        // Fastest at −5 %: 6 km/h.
        assert!((tobler_speed_kmh(-0.05) - 6.0).abs() < 1e-12);
        // +20 %: 6 · e^(−0,875) ≈ 2,50 km/h.
        assert!((tobler_speed_kmh(0.2) - 2.501).abs() < 1e-3);
        let flat = [Segment {
            length_m: 5_036.0,
            slope: 0.0,
            altitude_m: 1_500.0,
            m_tech: 1.0,
        }];
        assert!((tobler_seconds(&flat) - 3_600.0).abs() < 1.0);
        let t = route_time(None, &flat);
        assert_eq!(t.source, TimeSource::Tobler);
        assert!(!t.refuel_needed);
    }

    #[test]
    fn profile_time_is_the_us25_estimate_on_the_same_segments() {
        let g = build_network();
        let legs = {
            let tree = g.shortest(node(&g, 0.0, 0.0), f64::INFINITY, |_| 1.0);
            g.path(&tree, node(&g, 0.0, 1_000.0)).unwrap()
        };
        let segments = route_segments(&g, &legs);
        assert_eq!(segments.len(), 40);
        let engine = Engine::new(athlete());
        let t = route_time(Some(&engine), &segments);
        let reference = estimate(&engine, &segments, &Modifiers::default());
        assert_eq!(t.source, TimeSource::Profile);
        assert_eq!(t.seconds, reference.moving_s);
        assert_eq!(t.refuel_needed, reference.refuel_needed);
        // Uphill at +10 %: slower than Tobler would say on the flat? Both
        // are positive and finite; the T3 stretch costs × 1,10.
        assert!(t.seconds > 0.0 && t.seconds.is_finite());
        assert!(segments[39].m_tech > segments[0].m_tech);
    }

    /// US-28: the badge with packed carbohydrates. An empty Sac leaves the
    /// routes identical; with food the times never change and the badge can
    /// only move later or go away.
    #[test]
    fn packed_carbs_move_the_badge_only() {
        let g = build_network();
        let a = node(&g, 0.0, 0.0);
        let dests = vec![
            dest(&g, 0, PlaceKind::Peak, "Pic D", 0.0, 1_000.0),
            dest(&g, 1, PlaceKind::Lake, "Lac E", 600.0, 500.0),
        ];
        // A tiny stock so the 19 min loop needs refuelling near its end
        // (≈ 33 g used at Z2); food helps only after the 15 min delay.
        let engine = Engine::new(Athlete {
            glycogen0_g: 42.0,
            ..athlete()
        });
        let mut routes = generate(&g, a, &dests, &Limits::default());
        estimate_all(&g, &mut routes, Some(&engine));
        assert!(routes.iter().any(|r| r.time.refuel_needed));
        let plain = routes.clone();
        apply_packed_carbs(&g, &mut routes, &engine, None, 0.0);
        assert_eq!(routes, plain, "empty Sac: identical");
        apply_packed_carbs(&g, &mut routes, &engine, None, 500.0);
        let mut changed = false;
        for (r, p) in routes.iter().zip(&plain) {
            assert_eq!(r.time.seconds, p.time.seconds, "times never change");
            if let (Some(x), Some(y)) = (r.time.refuel_at_m, p.time.refuel_at_m) {
                assert!(x >= y);
            }
            assert!(r.time.refuel_needed <= p.time.refuel_needed);
            changed |= r.time != p.time;
        }
        assert!(changed, "the food helps on some route");
    }

    #[test]
    fn generation_out_and_back_and_loops() {
        let g = build_network();
        let a = node(&g, 0.0, 0.0);
        let dests = vec![
            dest(&g, 0, PlaceKind::Peak, "Pic D", 0.0, 1_000.0),
            dest(&g, 1, PlaceKind::Lake, "Lac E", 600.0, 500.0),
            // The start itself is no destination.
            dest(&g, 2, PlaceKind::Refuge, "Refuge A", 0.0, 0.0),
            // A parking is never a destination.
            dest(&g, 3, PlaceKind::Parking, "Parking F", 600.0, 0.0),
        ];
        let routes = generate(&g, a, &dests, &Limits::default());
        let find = |kind: RouteKind, name: &str| {
            routes
                .iter()
                .find(|r| r.kind == kind && r.dest_name == name)
                .cloned()
        };
        let one = find(RouteKind::OneWay, "Pic D").unwrap();
        assert!((one.distance_m - 1_000.0).abs() < 1e-6);
        assert!((one.ascent_m - 100.0).abs() < 1e-6);
        assert!(one.descent_m.abs() < 1e-6);
        assert_eq!(one.difficulty, Difficulty::T3);
        assert_eq!(one.max_altitude_m, 1_100.0);
        let ar = find(RouteKind::OutAndBack, "Pic D").unwrap();
        // Aller-retour: twice the distance, D+ = D−.
        assert!((ar.distance_m - 2.0 * one.distance_m).abs() < 1e-6);
        assert!((ar.ascent_m - ar.descent_m).abs() < 1e-6);
        assert!((ar.ascent_m - one.ascent_m).abs() < 1e-6);
        assert_eq!(ar.out_legs, one.legs.len());
        // To D the way back must use D → G → C again (500 m of 2 200 m,
        // 23 %): a « raquette », a loop at the default 25 %, none at 20 %.
        let racket = find(RouteKind::Loop, "Pic D").unwrap();
        assert!((racket.distance_m - 3_200.0).abs() < 1e-6);
        let strict = Limits {
            loop_max_overlap: 0.2,
            ..Limits::default()
        };
        let strict_routes = generate(&g, a, &dests, &strict);
        assert!(!strict_routes
            .iter()
            .any(|r| r.kind == RouteKind::Loop && r.dest_name == "Pic D"));
        assert!(strict_routes
            .iter()
            .any(|r| r.kind == RouteKind::Loop && r.dest_name == "Lac E"));
        // Loop by E: out A → C → E (1 100 m), back E → F → A (1 100 m).
        let lp = find(RouteKind::Loop, "Lac E").unwrap();
        assert!((lp.distance_m - 2_200.0).abs() < 1e-6);
        assert!((lp.ascent_m - lp.descent_m).abs() < 1e-6);
        assert_eq!(lp.name, "Boucle par Lac E");
        let line = g.legs_line(&lp.legs);
        assert_eq!(line.first(), line.last());
        let mut edges: Vec<usize> = lp.legs.iter().map(|l| l.edge).collect();
        edges.sort();
        edges.dedup();
        assert_eq!(edges.len(), lp.legs.len(), "no stretch walked twice");
        // The unrated A–F stretch: hardest grade T2, partly unrated.
        assert_eq!(lp.difficulty, Difficulty::T2);
        assert!(lp.partly_unrated);
        assert!(routes
            .iter()
            .all(|r| r.dest_name != "Refuge A" && r.dest_name != "Parking F"));
        let ids: Vec<usize> = routes.iter().map(|r| r.id).collect();
        assert_eq!(ids, (0..routes.len()).collect::<Vec<_>>());
    }

    #[test]
    fn generation_respects_the_limits() {
        let g = build_network();
        let a = node(&g, 0.0, 0.0);
        let dests = vec![
            dest(&g, 0, PlaceKind::Peak, "Pic D", 0.0, 1_000.0),
            dest(&g, 1, PlaceKind::Lake, "Lac E", 600.0, 500.0),
            dest(&g, 2, PlaceKind::Col, "Col C", 0.0, 500.0),
        ];
        let limits = Limits {
            max_one_way_m: 1_050.0,
            max_total_m: 2_000.0,
            ..Limits::default()
        };
        let routes = generate(&g, a, &dests, &limits);
        // E (1 100 m) is beyond the one-way bound; D's aller-retour (2 000 m)
        // is at the total bound (kept), C's too.
        assert!(routes.iter().all(|r| r.dest_name != "Lac E"));
        assert!(routes
            .iter()
            .any(|r| r.dest_name == "Pic D" && r.kind == RouteKind::OutAndBack));
        // min_destination_m drops a destination too close.
        let near = Limits {
            min_destination_m: 600.0,
            ..Limits::default()
        };
        let routes = generate(&g, a, &dests, &near);
        assert!(routes.iter().all(|r| r.dest_name != "Col C"));
        // per_kind keeps the nearest of each kind.
        let dests = vec![
            dest(&g, 0, PlaceKind::Peak, "Pic D", 0.0, 1_000.0),
            dest(&g, 1, PlaceKind::Peak, "Pic C", 0.0, 500.0),
        ];
        let one = Limits {
            per_kind: 1,
            ..Limits::default()
        };
        let routes = generate(&g, a, &dests, &one);
        assert!(routes.iter().all(|r| r.dest_name == "Pic C"));
    }

    #[test]
    fn each_filter_passes_and_rejects_at_its_bounds() {
        let routes = sample_routes();
        let lac = &routes[0];
        let pass = |f: Filters| f.passes(lac);
        assert!(pass(Filters::default()));
        // Duration: bounds inclusive.
        assert!(pass(Filters {
            duration_min_s: Some(3.0 * 3600.0),
            duration_max_s: Some(3.0 * 3600.0),
            ..Filters::default()
        }));
        assert!(!pass(Filters {
            duration_min_s: Some(3.0 * 3600.0 + 1.0),
            ..Filters::default()
        }));
        assert!(!pass(Filters {
            duration_max_s: Some(3.0 * 3600.0 - 1.0),
            ..Filters::default()
        }));
        // D+ max.
        assert!(pass(Filters {
            ascent_max_m: Some(800.0),
            ..Filters::default()
        }));
        assert!(!pass(Filters {
            ascent_max_m: Some(799.0),
            ..Filters::default()
        }));
        // Technicity max: T3 passes T3 and T4, not T2.
        for (max, ok) in [
            (Difficulty::T2, false),
            (Difficulty::T3, true),
            (Difficulty::T4, true),
        ] {
            assert_eq!(
                pass(Filters {
                    technicity_max: Some(max),
                    ..Filters::default()
                }),
                ok
            );
        }
        // A route with no graded stretch passes any technicity.
        assert!(Filters {
            technicity_max: Some(Difficulty::T1),
            ..Filters::default()
        }
        .passes(&routes[2]));
        // Altitude max.
        assert!(pass(Filters {
            altitude_max_m: Some(2_500.0),
            ..Filters::default()
        }));
        assert!(!pass(Filters {
            altitude_max_m: Some(2_499.0),
            ..Filters::default()
        }));
        // Type.
        let mut kinds = [true; 3];
        kinds[RouteKind::OutAndBack.index()] = false;
        assert!(!pass(Filters {
            kinds,
            ..Filters::default()
        }));
        kinds = [false; 3];
        kinds[RouteKind::OutAndBack.index()] = true;
        assert!(pass(Filters {
            kinds,
            ..Filters::default()
        }));
        // Destination: « Lac » is index 1.
        let mut destinations = [true; 4];
        destinations[1] = false;
        assert!(!pass(Filters {
            destinations,
            ..Filters::default()
        }));
        destinations = [false, true, false, false];
        assert!(pass(Filters {
            destinations,
            ..Filters::default()
        }));
    }

    #[test]
    fn filters_are_anded() {
        let routes = sample_routes();
        let f = Filters {
            duration_max_s: Some(3.0 * 3600.0),
            ascent_max_m: Some(700.0),
            ..Filters::default()
        };
        // Lac (800 m) fails D+, Pic fails both, Boucle and Col pass both.
        let names: Vec<&str> = select(&routes, &f, SortKey::Time)
            .into_iter()
            .map(|i| routes[i].name.as_str())
            .collect();
        assert_eq!(names, vec!["Col", "Boucle"]);
        assert_eq!(f.active(), 2);
        assert_eq!(Filters::default().active(), 0);
        // Each filter alone would keep more.
        let only_time = Filters {
            duration_max_s: Some(3.0 * 3600.0),
            ..Filters::default()
        };
        assert_eq!(select(&routes, &only_time, SortKey::Time).len(), 4);
    }

    /// US-29: the water filter off changes nothing; on, only the routes
    /// with a point within 15 m stay; the order is the same.
    #[test]
    fn water_point_filter() {
        use crate::physio::points_eau::RouteWater;
        let routes = sample_routes();
        let water: Vec<RouteWater> = (0..routes.len())
            .map(|i| RouteWater {
                points: u32::from(i % 2 == 0),
                non_guaranteed: 0,
            })
            .collect();
        for key in SortKey::ALL {
            assert_eq!(
                select_with_water(&routes, &water, &Filters::default(), key),
                select(&routes, &Filters::default(), key),
                "off: identical"
            );
        }
        let on = Filters {
            water_point: true,
            ..Filters::default()
        };
        assert_eq!(on.active(), 1);
        let kept = select_with_water(&routes, &water, &on, SortKey::Time);
        assert!(!kept.is_empty());
        assert!(kept.iter().all(|&i| water[i].points > 0));
        let all = select(&routes, &Filters::default(), SortKey::Time);
        let expected: Vec<usize> = all.into_iter().filter(|&i| i % 2 == 0).collect();
        assert_eq!(kept, expected);
        assert!(
            select(&routes, &on, SortKey::Time).is_empty(),
            "no water data"
        );
    }

    #[test]
    fn each_sort_and_its_stable_tie_break() {
        let routes = sample_routes();
        let order = |key| -> Vec<&str> {
            select(&routes, &Filters::default(), key)
                .into_iter()
                .map(|i| routes[i].name.as_str())
                .collect()
        };
        // Time; « Aiguille » and « Lac » tie at 3 h: by name.
        assert_eq!(
            order(SortKey::Time),
            vec!["Col", "Boucle", "Aiguille", "Lac", "Pic"]
        );
        assert_eq!(
            order(SortKey::Distance),
            vec!["Col", "Boucle", "Lac", "Aiguille", "Pic"]
        );
        // D+: Aiguille and Lac tie at 800 m and 3 h: by name.
        assert_eq!(
            order(SortKey::Ascent),
            vec!["Boucle", "Col", "Aiguille", "Lac", "Pic"]
        );
        assert_eq!(
            order(SortKey::Altitude),
            vec!["Pic", "Aiguille", "Col", "Lac", "Boucle"]
        );
        // Technicity: non coté, T2, T3 (by time then name), T4.
        assert_eq!(
            order(SortKey::Technicity),
            vec!["Col", "Boucle", "Aiguille", "Lac", "Pic"]
        );
        for key in SortKey::ALL {
            assert_eq!(SortKey::from_key(key.key()), Some(key));
        }
        for kind in RouteKind::ALL {
            assert_eq!(RouteKind::from_key(kind.key()), Some(kind));
        }
    }

    /// Same route, same engine: the Réaliste run at constant Z2 (the US-26
    /// zone control, no stops, no relance), stepped at 10 Hz along the
    /// route's segments, against the estimate. Under 15 min the HR drift
    /// is nil and the zone gives exactly the reference effort; beyond, the
    /// zone control lowers the effort as the displayed HR drifts.
    fn realiste_run_s(engine: Engine, segments: &[Segment]) -> f64 {
        let mut rt = Realiste::new(engine);
        let dt = 0.1;
        let mut t = 0.0;
        for s in segments {
            let mut left = s.length_m;
            while left > 1e-9 {
                let at = Conditions {
                    slope: s.slope,
                    altitude_m: s.altitude_m,
                    m_tech: s.m_tech,
                    moving: true,
                };
                let (effort, _, _) = rt.effort(false);
                let v = rt.speed(effort, at).max(1e-3);
                let step_dt = if v * dt > left { left / v } else { dt };
                rt.step(StepInput {
                    at,
                    boost: false,
                    pos: [0.0; 3],
                    moved_m: v * step_dt,
                    dt: step_dt,
                });
                left -= v * step_dt;
                t += step_dt;
            }
        }
        t
    }

    fn synthetic_route() -> (Graph, Vec<Leg>) {
        // 3 km up at +12 % (T2), 2 km of T3 on a glacier-free plateau,
        // then back down the same way: an aller-retour of 10 km.
        let pts = vec![[0.0, 0.0], [0.0, 3_000.0], [2_000.0, 3_000.0]];
        let input = [WayInput {
            way: 0,
            points: &pts,
            difficulty: Difficulty::T3,
        }];
        let g = Graph::build(
            &input,
            |x, y| Some(1_600.0 + 0.12 * y.min(3_000.0) + 0.02 * x),
            |_, _| Surface::Normal,
            Params::v1(),
        );
        let mut legs = vec![Leg {
            edge: 0,
            forward: true,
        }];
        legs.extend(reversed(&legs));
        (g, legs)
    }

    #[test]
    fn estimate_matches_a_constant_z2_realiste_run_within_5_percent() {
        let engine = Engine::new(athlete());
        let (g, legs) = synthetic_route();
        let segments = route_segments(&g, &legs);
        let gap = |segs: &[Segment]| {
            let est = route_time(Some(&engine), segs).seconds;
            let run = realiste_run_s(engine, segs);
            println!(
                "estimate {:.1} min, Réaliste Z2 {:.1} min, gap {:+.2} %",
                est / 60.0,
                run / 60.0,
                (run - est) / est * 100.0
            );
            (run - est) / est
        };
        // A short route (under the 15 min without drift): the same to the
        // integration step.
        assert!(gap(&segments[..20]).abs() < 0.005);
        // The 10 km aller-retour (≈ 1 h 05) and twice it (≈ 2 h 10).
        assert!(gap(&segments).abs() < 0.05);
        let twice: Vec<Segment> = segments.iter().chain(&segments).copied().collect();
        assert!(gap(&twice).abs() < 0.05);
    }

    /// Known limit, reported in the PR: `physio::estimate` (US-25) holds the
    /// reference effort (0,65 VO2R) for the whole route, while the US-26
    /// zone control lowers the effort as the displayed HR drifts (+5 % per
    /// 100 min after 15 min). The run is slower, by about 5 % at 2 h 50 and
    /// 7 to 8 % at 4 h. Pinned here so that a change of either side shows.
    #[test]
    fn long_routes_drift_beyond_5_percent() {
        let engine = Engine::new(athlete());
        let (g, legs) = synthetic_route();
        let segments = route_segments(&g, &legs);
        let four: Vec<Segment> = (0..4).flat_map(|_| segments.iter().copied()).collect();
        let est = route_time(Some(&engine), &four).seconds;
        let run = realiste_run_s(engine, &four);
        let gap = (run - est) / est;
        println!(
            "4 × 10 km: estimate {:.0} min, run {:.0} min",
            est / 60.0,
            run / 60.0
        );
        assert!(est > 4.0 * 3_600.0);
        assert!(gap > 0.05 && gap < 0.10, "gap {:.2} %", gap * 100.0);
    }

    /// The US-30 run of the Réaliste: like [`realiste_run_s`], with the
    /// weather's modifiers (heat drift) at each segment's altitude.
    fn realiste_run_weather_s(
        engine: Engine,
        segments: &[Segment],
        weather: &crate::weather::openmeteo::CellValues,
    ) -> f64 {
        use crate::weather::{conditions_at, physio_modifiers, Source};
        let mut rt = Realiste::new(engine);
        let dt = 0.1;
        let mut t = 0.0;
        for s in segments {
            let c = conditions_at(MeteoParams::v1(), weather, Source::Fallback, s.altitude_m);
            rt.mods = physio_modifiers(Modifiers::default(), Some(&c));
            let mut left = s.length_m;
            while left > 1e-9 {
                let at = Conditions {
                    slope: s.slope,
                    altitude_m: s.altitude_m,
                    m_tech: s.m_tech,
                    moving: true,
                };
                let (effort, _, _) = rt.effort(false);
                let v = rt.speed(effort, at).max(1e-3);
                let step_dt = if v * dt > left { left / v } else { dt };
                rt.step(StepInput {
                    at,
                    boost: false,
                    pos: [0.0; 3],
                    moved_m: v * step_dt,
                    dt: step_dt,
                });
                left -= v * step_dt;
                t += step_dt;
            }
        }
        t
    }

    /// The synthetic aller-retour of [`synthetic_route`], on bare rock.
    fn rocky_route() -> (Graph, Vec<Leg>) {
        let pts = vec![[0.0, 0.0], [0.0, 3_000.0], [2_000.0, 3_000.0]];
        let input = [WayInput {
            way: 0,
            points: &pts,
            difficulty: Difficulty::T3,
        }];
        let g = Graph::build(
            &input,
            |x, y| Some(1_600.0 + 0.12 * y.min(3_000.0) + 0.02 * x),
            |_, _| Surface::Rock,
            Params::v1(),
        );
        let mut legs = vec![Leg {
            edge: 0,
            forward: true,
        }];
        legs.extend(reversed(&legs));
        (g, legs)
    }

    /// US-30: without weather, or under dry weather, the segments are
    /// exactly the US-27 ones (same `m_tech`, bit for bit).
    #[test]
    fn dry_weather_leaves_the_segments_unchanged() {
        use crate::weather::ScenarioId;
        let (g, legs) = rocky_route();
        let reference = route_segments(&g, &legs);
        assert_eq!(route_segments_with(&g, &legs, None), reference);
        for id in [
            ScenarioId::BeauFroid,
            ScenarioId::Chaud,
            ScenarioId::VentFort,
        ] {
            let v = id.scenario().values;
            assert_eq!(
                route_segments_with(&g, &legs, Some(&v)),
                reference,
                "{id:?}"
            );
        }
        let (g, legs) = synthetic_route();
        let v = ScenarioId::Pluie.scenario().values;
        // Pluie on a T3 path without rock or scree: unchanged too.
        assert_eq!(
            route_segments_with(&g, &legs, Some(&v)),
            route_segments(&g, &legs)
        );
    }

    /// US-30 grip in the US-27 estimate: wet rock is slower (+0,05 on
    /// m_tech: 1,15 → 1,20), fresh snow slower still above the isotherm.
    #[test]
    fn wet_rock_and_fresh_snow_slow_the_estimate() {
        use crate::weather::ScenarioId;
        let engine = Engine::new(athlete());
        let (g, legs) = rocky_route();
        let dry = route_segments(&g, &legs);
        let wet = route_segments_with(&g, &legs, Some(&ScenarioId::Pluie.scenario().values));
        assert!(dry.iter().all(|s| (s.m_tech - 1.15).abs() < 1e-12));
        assert!(wet.iter().all(|s| (s.m_tech - 1.20).abs() < 1e-12));
        let t_dry = route_time(Some(&engine), &dry).seconds;
        let t_wet = route_time(Some(&engine), &wet).seconds;
        assert!(t_wet > t_dry * 1.02, "{t_dry:.0} s → {t_wet:.0} s");
        // Neige: isotherm ≈ 1 900 m; the route runs 1 600 → 2 000 m: the
        // high pieces count as snow (1,10 + 0,15), the low ones are wet.
        let snow = route_segments_with(&g, &legs, Some(&ScenarioId::Neige.scenario().values));
        assert!(snow.iter().all(|s| if s.altitude_m > 1_903.0 {
            (s.m_tech - 1.25).abs() < 1e-12
        } else if s.altitude_m < 1_901.0 {
            (s.m_tech - 1.20).abs() < 1e-12
        } else {
            true
        }));
        assert!(route_time(Some(&engine), &snow).seconds > t_wet);
    }

    /// The US-27 rule « < 5 % » still holds under the same wet conditions,
    /// on the same range of routes as without weather (≈ 1 h 10 and its
    /// double), the Réaliste run getting the same grip and its heat drift.
    #[test]
    fn estimate_matches_the_realiste_within_5_percent_in_the_rain() {
        use crate::weather::ScenarioId;
        let engine = Engine::new(athlete());
        let (g, legs) = rocky_route();
        let v = ScenarioId::Pluie.scenario().values;
        let segments = route_segments_with(&g, &legs, Some(&v));
        let gap = |segs: &[Segment]| {
            let est = route_time(Some(&engine), segs).seconds;
            let run = realiste_run_weather_s(engine, segs, &v);
            println!(
                "Pluie, rock: estimate {:.1} min, Réaliste Z2 {:.1} min, gap {:+.2} %",
                est / 60.0,
                run / 60.0,
                (run - est) / est * 100.0
            );
            (run - est) / est
        };
        assert!(gap(&segments[..20]).abs() < 0.005);
        assert!(gap(&segments).abs() < 0.05);
        let twice: Vec<Segment> = segments.iter().chain(&segments).copied().collect();
        assert!(gap(&twice).abs() < 0.05);
    }
}
