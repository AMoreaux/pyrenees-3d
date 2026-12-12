//! The itinerary to a pin (§ 1.4, D37-7 to D37-10, choice PO 37.1 A).
//!
//! **Weights.** The US-25 estimated time of each 25 m piece of the US-19
//! graph, `d × C(i) × m_tech / Ė`, at the current zone, in the direction of
//! travel (oriented edges: up and down differ) — the same engine as the
//! US-27 estimates, through the `speed` closure the caller builds from it
//! ([`super::eta::piece_speed`]). A* with the heuristic `horizontal
//! distance / 5 m/s` (the US-25 descent cap), admissible.
//!
//! **Anchoring.** A runner or a pin within 8 m of a trail (US-22 snap)
//! starts or ends at the nearest profile point of the graph (25 m pieces).
//! Otherwise a straight line draped on the DEM, resampled every 1 m like
//! the route profile (D32-16), reaches the nearest point of each of the 8
//! nearest edges within 1 km (`destination.candidats`,
//! `destination.rayon_hors_sentier_m`), plus the direct line when both ends
//! are off trail within 1 km of each other. Each approach is checked: the
//! slope smoothed over 25 m at most 50° (US-22, both ways), no
//! `natural=water` crossed, the US-34 gear of the Sac where it asks some,
//! entirely on the loaded DEM. Its cost uses `destination.m_tech_hors_sentier`
//! (1,25) plus the surface malus of the US-25 table.
//!
//! **Gear.** Edges and approaches that ask gear absent from the Sac are
//! excluded; when that leaves no route, the route ignoring the gear is shown
//! with the blocked part, « Aller ici » disabled and « Aller au plus près »
//! (the last reachable point before it). The need reads the weather at the
//! departure ([`need_now`]), as the run does before its first step: a névé
//! already frozen asks crampons (else the simulation would stop on it).
//!
//! **« Autre chemin ».** The edges already travelled cost ×2
//! (`destination.penalite_deja_parcouru`).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use crate::discover::graph::{Anchor, Graph, Leg};
use crate::physio::materiel::{evaluate, Equip, Ground, Need, RoutePoint};
use crate::physio::model::{m_tech, Surface};
use crate::physio::params::Params;
use crate::sortie::meteo::WxAt;
use crate::sortie::route::GraphTech;
use crate::sortie::text::{duration, km};
use crate::trail_mode::spec::{SNAP_RADIUS_M, START_SEARCH_M};

/// Approach pieces (same as the graph's profile step).
const PIECE_M: f64 = 25.0;
/// Gear sampled every this much along an approach.
const GEAR_STEP_M: f64 = 5.0;
/// Rings of the search for a valid pin, m, and directions per ring.
const RING_STEP_M: f64 = 2.0;
const RING_DIRECTIONS: usize = 32;
/// Beyond the approach radius, the distance to the nearest trail is
/// searched this far (for the refusal text).
const FAR_SEARCH_M: f64 = 5_000.0;

/// What the router reads of the world (DEM, OSM areas, US-34 ground).
pub trait Terrain {
    /// DEM height (`None` off the loaded DEM).
    fn height(&self, x: f64, y: f64) -> Option<f64>;
    /// Inside a `natural=water` polygon (lake).
    fn water(&self, x: f64, y: f64) -> bool;
    /// Ground under a point (scree, glacier…), for `m_tech`.
    fn surface(&self, _x: f64, _y: f64) -> Surface {
        Surface::Normal
    }
    /// What the point asks of a runner without gear (US-34).
    fn need(&self, _x: f64, _y: f64) -> Need {
        Need::None
    }
}

/// What a point of ground `g` at height `h` asks of a runner without gear,
/// with the weather `wx` of the departure: the larger of the dry need
/// ([`crate::physio::materiel::need_at`]) and the need the run reads with
/// that weather (a névé or snow frozen, verglas).
pub fn need_now(g: Ground, h: f64, wx: Option<&WxAt>) -> Need {
    let mp = &Params::v1().materiel;
    let dry = crate::physio::materiel::need_at(mp, g);
    match wx {
        Some(w) => dry.max(evaluate(mp, g, Some(w.wx(h)), Equip::default()).need),
        None => dry,
    }
}

/// The need of sampled points ([`need_now`] at each).
pub fn route_need_now(points: &[RoutePoint], wx: Option<&WxAt>) -> Need {
    points
        .iter()
        .map(|q| need_now(q.ground, q.h, wx))
        .max()
        .unwrap_or(Need::None)
}

/// Whether ground `g` can ask gear under some weather: dry, or frozen with
/// fresh snow on a wet ground (the worst the matrix reads). Points that
/// cannot are dropped from the router's per-edge cache.
pub fn may_ask_gear(g: Ground) -> bool {
    let mp = &Params::v1().materiel;
    let worst = crate::physio::materiel::Wx {
        t_c: mp.gel_t_max_c - 20.0,
        wet_ground: true,
        fresh_snow: true,
    };
    crate::physio::materiel::need_at(mp, g).requires()
        || evaluate(mp, g, Some(worst), Equip::default())
            .need
            .requires()
}

/// The gear the Sac holds (worn or not: the US-34 gesture puts it on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gear {
    pub crampons: bool,
    pub piolet: bool,
}

impl Gear {
    pub fn allows(self, need: Need) -> bool {
        match need {
            Need::Crampons => self.crampons,
            Need::Piolet => self.crampons && self.piolet,
            _ => true,
        }
    }

    /// « Crampons et piolet requis », « Crampons requis ».
    pub fn missing_title(self, need: Need) -> &'static str {
        match need {
            Need::Piolet if !self.crampons => "Crampons et piolet requis",
            Need::Piolet => "Piolet requis",
            _ => "Crampons requis",
        }
    }
}

/// The oriented times of every piece of the graph, cumulated per edge.
#[derive(Clone, Debug, Default)]
pub struct Costs {
    /// `fw[e][k]`: time from point 0 to point `k` walking a → b.
    fw: Vec<Vec<f64>>,
    /// `bw[e][k]`: time from point `k` back to point 0 walking b → a.
    bw: Vec<Vec<f64>>,
    /// The zone the weights were computed at.
    pub zone: u8,
}

impl Costs {
    /// `speed(slope, altitude, m_tech)` in m/s for every piece, both ways.
    pub fn build(graph: &Graph, zone: u8, speed: &dyn Fn(f64, f64, f64) -> f64) -> Self {
        let mut fw = Vec::with_capacity(graph.edges.len());
        let mut bw = Vec::with_capacity(graph.edges.len());
        for e in &graph.edges {
            let n = e.pieces();
            let mut f = vec![0.0; n + 1];
            let mut b = vec![0.0; n + 1];
            for k in 0..n {
                let (h0, h1) = (e.heights[k], e.heights[k + 1]);
                let slope = (h1 - h0) / e.step_m.max(1e-6);
                let alt = 0.5 * (h0 + h1);
                let t = e.tech[k];
                f[k + 1] = f[k] + e.step_m / speed(slope, alt, t).max(0.05);
                b[k + 1] = b[k] + e.step_m / speed(-slope, alt, t).max(0.05);
            }
            fw.push(f);
            bw.push(b);
        }
        Self { fw, bw, zone }
    }

    /// Time from point `from_k` to point `to_k` of edge `e` (either way).
    pub fn span(&self, e: usize, from_k: usize, to_k: usize) -> f64 {
        if to_k >= from_k {
            self.fw[e][to_k] - self.fw[e][from_k]
        } else {
            self.bw[e][from_k] - self.bw[e][to_k]
        }
    }

    fn whole(&self, e: usize, forward: bool) -> f64 {
        let n = self.fw[e].len() - 1;
        if forward {
            self.span(e, 0, n)
        } else {
            self.span(e, n, 0)
        }
    }
}

/// A straight approach off trail, draped and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Approach {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub length_m: f64,
    pub time_s: f64,
    /// Largest slope smoothed over 25 m, degrees.
    pub max_slope_deg: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    /// Ground of each 25 m piece, for the profile's technicity.
    pub surface: Vec<Surface>,
    pub step_m: f64,
    /// Largest US-34 need met along it.
    pub need: Need,
}

/// Why an approach (or a pin) is not valid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bad {
    OffDem,
    Lake,
    Steep(f64),
    Gear(Need),
}

/// Why no destination is created (§ 1.4, « la raison la plus utile »).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    OutOfDem,
    Lake,
    Steep(u32),
    /// More than 1 km from any trail (the distance, m).
    TooFar(f64),
    /// The runner is off trail beyond 1 km.
    RunnerFar(f64),
    /// More than 24 simulated hours.
    TooLong,
    NoRoute,
}

impl Refusal {
    pub fn key(self) -> &'static str {
        match self {
            Refusal::OutOfDem => "hors-mnt",
            Refusal::Lake => "lac",
            Refusal::Steep(_) => "pente",
            Refusal::TooFar(_) => "trop-loin",
            Refusal::RunnerFar(_) => "coureur-loin",
            Refusal::TooLong => "trop-long",
            Refusal::NoRoute => "aucun-itineraire",
        }
    }

    pub fn text(self) -> String {
        match self {
            Refusal::OutOfDem => super::click::OUT_OF_DEM.to_string(),
            Refusal::Lake => "Lac : passage impossible".to_string(),
            Refusal::Steep(d) => format!("Pente trop raide ({d}°)"),
            Refusal::TooFar(m) => format!(
                "Trop loin d’un sentier ({}) · choisissez un point plus proche",
                if m.is_finite() {
                    km(m)
                } else {
                    format!("plus de {}", km(FAR_SEARCH_M))
                }
            ),
            Refusal::RunnerFar(m) => format!(
                "Coureur trop loin d’un sentier ({}) · rapprochez-vous",
                if m.is_finite() {
                    km(m)
                } else {
                    format!("plus de {}", km(FAR_SEARCH_M))
                }
            ),
            Refusal::TooLong => "Sortie de plus de 24\u{202f}h simulées".to_string(),
            Refusal::NoRoute => "Aucun itinéraire vers ce point".to_string(),
        }
    }
}

/// A piece of the itinerary.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Approach(Approach),
    /// Edge `edge` from profile point `from_k` to `to_k` (backward when
    /// `to_k < from_k`).
    Edge {
        edge: usize,
        from_k: usize,
        to_k: usize,
    },
}

/// An itinerary between two points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub pieces: Vec<Piece>,
    /// Sum of the weights (moving time at the zone, no penalty), s.
    pub time_s: f64,
    pub graph_m: f64,
    pub off_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    /// Largest smoothed slope of the approaches, degrees.
    pub max_off_slope_deg: f64,
    /// Largest piece slope on the trails beyond 50° (« Passage hors
    /// modèle (54°) »), degrees.
    pub steep_trail_deg: Option<f64>,
    /// Edges walked (for « Autre chemin »).
    pub edges: Vec<usize>,
}

/// The gear blocks every route: what is shown instead.
#[derive(Clone, Debug, PartialEq)]
pub struct Blocked {
    /// « Crampons et piolet requis sur 1,2 km · absents du Sac ».
    pub reason: String,
    pub length_m: f64,
    /// Distance along the plan where the blocked part starts, m.
    pub from_m: f64,
    /// « Aller au plus près »: the plan up to the last reachable point
    /// (`None` when the block starts at once).
    pub nearest: Option<Plan>,
}

/// The result for one pin.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub plan: Plan,
    /// The pin, moved to the nearest valid point if needed.
    pub pin: [f64; 2],
    /// « Épingle ramenée au rivage (18 m) ».
    pub pin_note: Option<String>,
    /// « Évite le glacier (pas de crampons) · +25 min », « Passage hors
    /// modèle (54°) ».
    pub notes: Vec<String>,
    pub blocked: Option<Blocked>,
}

/// What the router reads.
pub struct Ctx<'a> {
    pub p: &'static Params,
    pub graph: &'a Graph,
    pub costs: &'a Costs,
    pub terrain: &'a dyn Terrain,
    /// `speed(slope, altitude, m_tech)`, m/s (the same engine as `costs`).
    pub speed: &'a dyn Fn(f64, f64, f64) -> f64,
    pub gear: Gear,
    /// What each edge asks without gear (US-34; `Need::None` by default).
    pub edge_need: &'a dyn Fn(usize) -> Need,
    /// Edges already travelled, and their cost factor (1: none).
    pub travelled: &'a HashSet<usize>,
    pub penalty: f64,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: [f64; 2], b: [f64; 2], u: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]
}

/// Smoothed slope at a point (gradient over 25 m), degrees.
fn point_slope_deg(ctx: &Ctx<'_>, q: [f64; 2]) -> Option<f64> {
    let half = ctx.p.sortie.lissage_pente_m / 2.0;
    let t = ctx.terrain;
    let gx = (t.height(q[0] + half, q[1])? - t.height(q[0] - half, q[1])?) / (2.0 * half);
    let gy = (t.height(q[0], q[1] + half)? - t.height(q[0], q[1] - half)?) / (2.0 * half);
    Some(gx.hypot(gy).atan().to_degrees())
}

fn pin_bad(ctx: &Ctx<'_>, q: [f64; 2]) -> Option<Bad> {
    if ctx.terrain.height(q[0], q[1]).is_none() {
        return Some(Bad::OffDem);
    }
    if ctx.terrain.water(q[0], q[1]) {
        return Some(Bad::Lake);
    }
    match point_slope_deg(ctx, q) {
        Some(d) if d > ctx.p.sortie.pente_hors_modele_deg => Some(Bad::Steep(d)),
        _ => None,
    }
}

/// The pin rule (D37-9, the US-22 start rule): a forbidden point (lake,
/// slope beyond 50°) slides to the nearest valid point within 50 m with
/// its mention; else the refusal.
pub fn place_pin(ctx: &Ctx<'_>, q: [f64; 2]) -> Result<([f64; 2], Option<String>), Refusal> {
    let Some(bad) = pin_bad(ctx, q) else {
        return Ok((q, None));
    };
    if bad == Bad::OffDem {
        return Err(Refusal::OutOfDem);
    }
    let mut r = RING_STEP_M;
    while r <= START_SEARCH_M + 1e-9 {
        for k in 0..RING_DIRECTIONS {
            let a = k as f64 / RING_DIRECTIONS as f64 * std::f64::consts::TAU;
            let c = [q[0] + r * a.sin(), q[1] + r * a.cos()];
            if pin_bad(ctx, c).is_none() {
                let note = match bad {
                    Bad::Lake => format!("Épingle ramenée au rivage ({:.0}\u{202f}m)", r),
                    _ => format!("Épingle ramenée hors de la pente ({:.0}\u{202f}m)", r),
                };
                return Ok((c, Some(note)));
            }
        }
        r += RING_STEP_M;
    }
    Err(match bad {
        Bad::Lake => Refusal::Lake,
        Bad::Steep(d) => Refusal::Steep(d.round() as u32),
        _ => Refusal::OutOfDem,
    })
}

/// The straight approach from `a` to `b`, draped every 1 m and checked.
pub fn approach(
    ctx: &Ctx<'_>,
    a: [f64; 2],
    b: [f64; 2],
    check_gear: bool,
) -> Result<Approach, Bad> {
    let p = ctx.p;
    let t = ctx.terrain;
    let length = dist(a, b);
    let step = p.sortie.reechantillonnage_m.max(0.1);
    let n = ((length / step).ceil() as usize).max(1);
    let mut h = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let q = lerp(a, b, i as f64 / n as f64);
        if t.water(q[0], q[1]) {
            return Err(Bad::Lake);
        }
        h.push(t.height(q[0], q[1]).ok_or(Bad::OffDem)?);
    }
    // Slope smoothed over 25 m, in the direction of travel (the same
    // central difference as the route profile).
    let ds = length / n as f64;
    let half = ((p.sortie.lissage_pente_m / 2.0) / ds.max(1e-6))
        .round()
        .max(1.0) as usize;
    let mut max_deg: f64 = 0.0;
    for i in 0..=n {
        let i0 = i.saturating_sub(half);
        let i1 = (i + half).min(n);
        let run = (i1 - i0) as f64 * ds;
        if run > 1e-6 {
            let deg = ((h[i1] - h[i0]) / run).abs().atan().to_degrees();
            max_deg = max_deg.max(deg);
        }
    }
    if max_deg > p.sortie.pente_hors_modele_deg {
        return Err(Bad::Steep(max_deg));
    }
    // US-34: the gear the ground asks.
    let mut need = Need::None;
    let gs = ((length / GEAR_STEP_M).ceil() as usize).max(1);
    for i in 0..=gs {
        let q = lerp(a, b, i as f64 / gs as f64);
        need = need.max(t.need(q[0], q[1]));
    }
    if check_gear && !ctx.gear.allows(need) {
        return Err(Bad::Gear(need));
    }
    // Time: 25 m pieces at the off-trail technicity.
    let pieces = ((length / PIECE_M).ceil() as usize).max(1);
    let pstep = length / pieces as f64;
    let mut time = 0.0;
    let mut surface = Vec::with_capacity(pieces);
    let (mut up, mut down) = (0.0, 0.0);
    let at = |s: f64| h[((s / ds).round() as usize).min(n)];
    for k in 0..pieces {
        let (s0, s1) = (k as f64 * pstep, (k + 1) as f64 * pstep);
        let (h0, h1) = (at(s0), at(s1));
        let mid = lerp(a, b, (s0 + s1) / 2.0 / length.max(1e-9));
        let surf = t.surface(mid[0], mid[1]);
        surface.push(surf);
        let tech =
            m_tech(p, None, surf) - p.technicity.off_trail + p.destination.m_tech_hors_sentier;
        let slope = (h1 - h0) / pstep.max(1e-6);
        time += pstep / (ctx.speed)(slope, 0.5 * (h0 + h1), tech).max(0.05);
        if h1 > h0 {
            up += h1 - h0;
        } else {
            down += h0 - h1;
        }
    }
    Ok(Approach {
        from: a,
        to: b,
        length_m: length,
        time_s: time,
        max_slope_deg: max_deg,
        ascent_m: up,
        descent_m: down,
        surface,
        step_m: pstep,
        need,
    })
}

/// A way onto (or off) the graph.
#[derive(Clone, Debug)]
struct End {
    anchor: Anchor,
    approach: Option<Approach>,
}

impl End {
    fn t0(&self) -> f64 {
        self.approach.as_ref().map_or(0.0, |a| a.time_s)
    }
}

/// The ends near `at`: snapped within 8 m, else the checked approaches to
/// the nearest point of the nearest edges. `start`: the approach goes
/// from `at` to the graph. Returns the ends, the distance to the nearest
/// trail and the first approach failure.
fn ends(
    ctx: &Ctx<'_>,
    at: [f64; 2],
    start: bool,
    check_gear: bool,
) -> (Vec<End>, f64, Option<Bad>) {
    let g = ctx.graph;
    let usable = |e: usize| !check_gear || ctx.gear.allows((ctx.edge_need)(e));
    if let Some(a) = g.nearest(at, SNAP_RADIUS_M).filter(|a| usable(a.edge)) {
        let d = a.distance_m;
        return (
            vec![End {
                anchor: a,
                approach: None,
            }],
            d,
            None,
        );
    }
    let d = &ctx.p.destination;
    let all = g.nearest_per_edge(at, d.rayon_hors_sentier_m);
    let nearest = all.first().map(|a| a.distance_m).unwrap_or_else(|| {
        g.nearest(at, FAR_SEARCH_M)
            .map_or(f64::INFINITY, |a| a.distance_m)
    });
    let mut out = Vec::new();
    let mut first_bad = None;
    for a in all.into_iter().filter(|a| usable(a.edge)).take(d.candidats) {
        let q = g.point_at(a.edge, a.k);
        let r = if start {
            approach(ctx, at, q, check_gear)
        } else {
            approach(ctx, q, at, check_gear)
        };
        match r {
            Ok(ap) => out.push(End {
                anchor: a,
                approach: Some(ap),
            }),
            Err(b) => {
                if first_bad.is_none() {
                    first_bad = Some(b);
                }
            }
        }
    }
    (out, nearest, first_bad)
}

#[derive(Clone, Copy, PartialEq)]
struct Item(f64, usize);

impl Eq for Item {}

impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Item {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Via {
    None,
    Src(usize),
    Leg(Leg),
}

/// The best way found.
enum Best {
    /// Through the graph: the node, the goal end and its endpoint.
    Node(usize, usize),
    /// Source and goal on the same edge.
    Same(usize, usize),
    /// The direct line (both ends off trail).
    Direct(Approach),
}

fn endpoint_k(g: &Graph, e: usize, node: usize) -> usize {
    if g.edges[e].a == node {
        0
    } else {
        g.edges[e].pieces()
    }
}

/// One itinerary from `from` to `to`, gear checked or not.
fn search(ctx: &Ctx<'_>, from: [f64; 2], to: [f64; 2], check_gear: bool) -> Result<Plan, Refusal> {
    let g = ctx.graph;
    let costs = ctx.costs;
    let d = &ctx.p.destination;
    let (srcs, runner_far, src_bad) = ends(ctx, from, true, check_gear);
    let (goals, pin_far, goal_bad) = ends(ctx, to, false, check_gear);
    let off_both = srcs.first().is_none_or(|s| s.approach.is_some())
        && goals.first().is_none_or(|s| s.approach.is_some());
    let mut best: Option<(f64, Best)> = None;
    // The direct line.
    let mut direct_bad = None;
    if off_both && dist(from, to) <= d.rayon_hors_sentier_m {
        match approach(ctx, from, to, check_gear) {
            Ok(a) => best = Some((a.time_s, Best::Direct(a))),
            Err(b) => direct_bad = Some(b),
        }
    }
    if best.is_none() && (srcs.is_empty() || goals.is_empty()) {
        let bad = if goals.is_empty() {
            goal_bad.or(direct_bad)
        } else {
            src_bad.or(direct_bad)
        };
        return Err(match bad {
            Some(Bad::Lake) => Refusal::Lake,
            Some(Bad::Steep(deg)) => Refusal::Steep(deg.round() as u32),
            Some(Bad::OffDem) => Refusal::OutOfDem,
            Some(Bad::Gear(_)) => Refusal::NoRoute,
            None if goals.is_empty() => Refusal::TooFar(pin_far),
            None => Refusal::RunnerFar(runner_far),
        });
    }
    // Same edge.
    for (i, s) in srcs.iter().enumerate() {
        for (j, t) in goals.iter().enumerate() {
            if s.anchor.edge == t.anchor.edge {
                let c = s.t0() + costs.span(s.anchor.edge, s.anchor.k, t.anchor.k) + t.t0();
                if best.as_ref().is_none_or(|b| c < b.0) {
                    best = Some((c, Best::Same(i, j)));
                }
            }
        }
    }
    // A* over the nodes.
    let n = g.nodes.len();
    let mut cost = vec![f64::INFINITY; n];
    let mut via = vec![Via::None; n];
    let mut heap = BinaryHeap::new();
    let vmax = ctx.p.descent_cap_mps.max(0.1);
    let h = |u: usize| dist([g.nodes[u].x, g.nodes[u].y], to) / vmax;
    for (i, s) in srcs.iter().enumerate() {
        let e = s.anchor.edge;
        let edge = &g.edges[e];
        for (node, k) in [(edge.a, 0), (edge.b, edge.pieces())] {
            let c = s.t0() + costs.span(e, s.anchor.k, k);
            if c < cost[node] {
                cost[node] = c;
                via[node] = Via::Src(i);
                heap.push(Item(c + h(node), node));
            }
        }
    }
    // Goal ends per node.
    let mut goal_at: Vec<(usize, usize, f64)> = Vec::new();
    for (j, t) in goals.iter().enumerate() {
        let e = t.anchor.edge;
        let edge = &g.edges[e];
        for (node, k) in [(edge.a, 0), (edge.b, edge.pieces())] {
            goal_at.push((node, j, costs.span(e, k, t.anchor.k) + t.t0()));
        }
    }
    goal_at.sort_by_key(|x| x.0);
    while let Some(Item(f, u)) = heap.pop() {
        if best.as_ref().is_some_and(|b| f >= b.0) {
            break;
        }
        let c = cost[u];
        if f > c + h(u) + 1e-9 {
            continue;
        }
        let lo = goal_at.partition_point(|x| x.0 < u);
        for &(_, j, extra) in goal_at[lo..].iter().take_while(|x| x.0 == u) {
            let total = c + extra;
            if best.as_ref().is_none_or(|b| total < b.0) {
                best = Some((total, Best::Node(u, j)));
            }
        }
        for &e in g.edges_of(u) {
            if check_gear && !ctx.gear.allows((ctx.edge_need)(e)) {
                continue;
            }
            let Some((v, leg)) = g.across(e, u) else {
                continue;
            };
            let mut w = costs.whole(e, leg.forward);
            if ctx.travelled.contains(&e) {
                w *= ctx.penalty.max(1.0);
            }
            let next = c + w;
            if next < cost[v] {
                cost[v] = next;
                via[v] = Via::Leg(leg);
                heap.push(Item(next + h(v), v));
            }
        }
    }
    let Some((_, way)) = best else {
        return Err(Refusal::NoRoute);
    };
    let mut pieces = Vec::new();
    match way {
        Best::Direct(a) => pieces.push(Piece::Approach(a)),
        Best::Same(i, j) => {
            let (s, t) = (&srcs[i], &goals[j]);
            if let Some(a) = &s.approach {
                pieces.push(Piece::Approach(a.clone()));
            }
            pieces.push(Piece::Edge {
                edge: s.anchor.edge,
                from_k: s.anchor.k,
                to_k: t.anchor.k,
            });
            if let Some(a) = &t.approach {
                pieces.push(Piece::Approach(a.clone()));
            }
        }
        Best::Node(node, j) => {
            let mut legs = Vec::new();
            let mut at = node;
            let src = loop {
                match via[at] {
                    Via::Leg(leg) => {
                        legs.push(leg);
                        let e = &g.edges[leg.edge];
                        at = if leg.forward { e.a } else { e.b };
                        if legs.len() > g.edges.len() {
                            return Err(Refusal::NoRoute);
                        }
                    }
                    Via::Src(i) => break i,
                    Via::None => return Err(Refusal::NoRoute),
                }
            };
            legs.reverse();
            let s = &srcs[src];
            if let Some(a) = &s.approach {
                pieces.push(Piece::Approach(a.clone()));
            }
            let se = s.anchor.edge;
            pieces.push(Piece::Edge {
                edge: se,
                from_k: s.anchor.k,
                to_k: endpoint_k(g, se, at),
            });
            for leg in legs {
                let n = g.edges[leg.edge].pieces();
                let (from_k, to_k) = if leg.forward { (0, n) } else { (n, 0) };
                pieces.push(Piece::Edge {
                    edge: leg.edge,
                    from_k,
                    to_k,
                });
            }
            let t = &goals[j];
            let te = t.anchor.edge;
            pieces.push(Piece::Edge {
                edge: te,
                from_k: endpoint_k(g, te, node),
                to_k: t.anchor.k,
            });
            if let Some(a) = &t.approach {
                pieces.push(Piece::Approach(a.clone()));
            }
        }
    }
    pieces.retain(|p| !matches!(p, Piece::Edge { from_k, to_k, .. } if from_k == to_k));
    Ok(Plan::of(ctx, pieces))
}

impl Plan {
    /// The totals of `pieces` (weights without the penalty).
    fn of(ctx: &Ctx<'_>, pieces: Vec<Piece>) -> Plan {
        let g = ctx.graph;
        let mut plan = Plan::default();
        let steep_tan = ctx.p.sortie.pente_hors_modele_deg.to_radians().tan();
        for piece in &pieces {
            match piece {
                Piece::Approach(a) => {
                    plan.time_s += a.time_s;
                    plan.off_m += a.length_m;
                    plan.ascent_m += a.ascent_m;
                    plan.descent_m += a.descent_m;
                    plan.max_off_slope_deg = plan.max_off_slope_deg.max(a.max_slope_deg);
                }
                &Piece::Edge { edge, from_k, to_k } => {
                    let e = &g.edges[edge];
                    plan.time_s += ctx.costs.span(edge, from_k, to_k);
                    plan.graph_m += from_k.abs_diff(to_k) as f64 * e.step_m;
                    let (lo, hi) = (from_k.min(to_k), from_k.max(to_k));
                    for k in lo..hi {
                        let rise = e.heights[k + 1] - e.heights[k];
                        let rise = if to_k >= from_k { rise } else { -rise };
                        if rise > 0.0 {
                            plan.ascent_m += rise;
                        } else {
                            plan.descent_m -= rise;
                        }
                        let s = rise.abs() / e.step_m.max(1e-6);
                        if s > steep_tan {
                            let deg = s.atan().to_degrees();
                            plan.steep_trail_deg =
                                Some(plan.steep_trail_deg.map_or(deg, |d| d.max(deg)));
                        }
                    }
                    if !plan.edges.contains(&edge) {
                        plan.edges.push(edge);
                    }
                }
            }
        }
        plan.pieces = pieces;
        plan
    }

    pub fn length_m(&self) -> f64 {
        self.graph_m + self.off_m
    }

    /// The polyline (local metres), in the direction of travel.
    pub fn line(&self, g: &Graph) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = Vec::new();
        let mut push = |q: [f64; 2]| {
            if out.last().is_none_or(|l| dist(*l, q) > 1e-6) {
                out.push(q);
            }
        };
        for piece in &self.pieces {
            match piece {
                Piece::Approach(a) => {
                    push(a.from);
                    push(a.to);
                }
                &Piece::Edge { edge, from_k, to_k } => {
                    for q in sub_line(g, edge, from_k, to_k) {
                        push(q);
                    }
                }
            }
        }
        out
    }

    /// The technicity spans for the route profile (D32-16).
    pub fn tech(&self, g: &Graph) -> GraphTech {
        let mut t = GraphTech::default();
        self.push_tech(g, &mut t);
        t
    }

    pub fn push_tech(&self, g: &Graph, t: &mut GraphTech) {
        for piece in &self.pieces {
            match piece {
                Piece::Approach(a) => t.push(a.length_m, None, a.surface.clone(), a.step_m),
                &Piece::Edge { edge, from_k, to_k } => {
                    let e = &g.edges[edge];
                    let (lo, hi) = (from_k.min(to_k), from_k.max(to_k));
                    let mut s: Vec<Surface> = e.surface[lo..hi].to_vec();
                    if to_k < from_k {
                        s.reverse();
                    }
                    t.push((hi - lo) as f64 * e.step_m, Some(e.difficulty), s, e.step_m);
                }
            }
        }
    }

    /// Distance ranges off trail `(from, to)` along the plan (dashed).
    pub fn off_spans(&self, g: &Graph) -> Vec<(f64, f64)> {
        let mut d = 0.0;
        let mut out = Vec::new();
        for piece in &self.pieces {
            let len = match piece {
                Piece::Approach(a) => {
                    out.push((d, d + a.length_m));
                    a.length_m
                }
                &Piece::Edge { edge, from_k, to_k } => {
                    from_k.abs_diff(to_k) as f64 * g.edges[edge].step_m
                }
            };
            d += len;
        }
        out
    }

    /// The first edge of the plan (its trail names the preview), if any.
    pub fn first_edge(&self) -> Option<usize> {
        self.pieces.iter().find_map(|p| match p {
            Piece::Edge { edge, .. } => Some(*edge),
            _ => None,
        })
    }

    /// The last edge (the trail of a pin on a trail).
    pub fn last_edge(&self) -> Option<usize> {
        self.pieces.iter().rev().find_map(|p| match p {
            Piece::Edge { edge, .. } => Some(*edge),
            _ => None,
        })
    }
}

/// The geometry of edge `e` between two profile points.
fn sub_line(g: &Graph, e: usize, from_k: usize, to_k: usize) -> Vec<[f64; 2]> {
    let edge = &g.edges[e];
    let (lo, hi) = (from_k.min(to_k), from_k.max(to_k));
    let (s0, s1) = (lo as f64 * edge.step_m, hi as f64 * edge.step_m);
    let mut out = vec![g.point_at(e, lo)];
    let mut acc = 0.0;
    for w in edge.line.windows(2) {
        let len = dist(w[0], w[1]);
        let end = acc + len;
        if end > s0 + 1e-9 && end < s1 - 1e-9 {
            out.push(w[1]);
        }
        acc = end;
    }
    out.push(g.point_at(e, hi));
    if to_k < from_k {
        out.reverse();
    }
    out
}

/// The blocked part of a plan made ignoring the gear: its length, where it
/// starts, the largest need, the plan up to the last reachable point.
fn blocked_part(ctx: &Ctx<'_>, plan: &Plan) -> Option<(f64, f64, Need, Option<Plan>)> {
    let g = ctx.graph;
    let mut d = 0.0;
    let mut first: Option<(usize, f64)> = None;
    let mut length = 0.0;
    let mut need = Need::None;
    for (i, piece) in plan.pieces.iter().enumerate() {
        let (len, n) = match piece {
            Piece::Approach(a) => (a.length_m, a.need),
            &Piece::Edge { edge, from_k, to_k } => (
                from_k.abs_diff(to_k) as f64 * g.edges[edge].step_m,
                (ctx.edge_need)(edge),
            ),
        };
        if !ctx.gear.allows(n) {
            length += len;
            need = need.max(n);
            if first.is_none() {
                first = Some((i, d));
            }
        }
        d += len;
    }
    let (i, from_m) = first?;
    let nearest = (i > 0).then(|| Plan::of(ctx, plan.pieces[..i].to_vec()));
    Some((length, from_m, need, nearest))
}

/// The itinerary from `from` to the pin `to` (the pin rule first).
pub fn route(ctx: &Ctx<'_>, from: [f64; 2], to: [f64; 2]) -> Result<Outcome, Refusal> {
    let (pin, pin_note) = place_pin(ctx, to)?;
    let mut notes = Vec::new();
    let full = ctx.gear.crampons && ctx.gear.piolet;
    let checked = search(ctx, from, pin, true);
    let (plan, blocked) = match checked {
        Ok(plan) => {
            if !full {
                // « Évite le glacier »: a faster route needs the gear.
                if let Ok(free) = search(ctx, from, pin, false) {
                    if free.time_s + 1.0 < plan.time_s {
                        notes.push(format!(
                            "Évite le glacier (pas de {}) · +{}",
                            if ctx.gear.crampons {
                                "piolet"
                            } else {
                                "crampons"
                            },
                            duration(plan.time_s - free.time_s)
                        ));
                    }
                }
            }
            (plan, None)
        }
        Err(refusal) => {
            if full {
                return Err(refusal);
            }
            let free = search(ctx, from, pin, false).map_err(|_| refusal)?;
            let Some((length, from_m, need, nearest)) = blocked_part(ctx, &free) else {
                return Err(refusal);
            };
            let reason = format!(
                "{} sur {} · absents du Sac",
                ctx.gear.missing_title(need),
                km(length)
            );
            (
                free,
                Some(Blocked {
                    reason,
                    length_m: length,
                    from_m,
                    nearest,
                }),
            )
        }
    };
    if plan.time_s > ctx.p.fantome.duree_max_s {
        return Err(Refusal::TooLong);
    }
    if let Some(deg) = plan.steep_trail_deg {
        notes.push(format!("Passage hors modèle ({:.0}°)", deg));
    }
    Ok(Outcome {
        plan,
        pin,
        pin_note,
        notes,
        blocked,
    })
}
