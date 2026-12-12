//! Where the refuges are for the run: the sites in local metres, the
//! manual proximity with its hysteresis (enter at 30 m, leave beyond 40 m,
//! D36-4), the passages of a route (D32-16: the refuges within 30 m of the
//! route, one passage per entry in the radius, at the nearest metre — no
//! detour), the source pointer of a non-guarded refuge (D36-1, ≤ 100 m)
//! and the counters of the Sac and of Découvrir (D36-9).

use crate::physio::params::Refuges as RParams;
use crate::refuges::{Refuge, RefugeKind};

use super::saisons::{etat_v1, Etat};

/// A refuge of the US-20 extract, in local metres.
#[derive(Clone, Debug, PartialEq)]
pub struct RefugeSite {
    /// OSM id (`way/220270171`), the key of the seasons file.
    pub id: String,
    pub name: String,
    pub kind: RefugeKind,
    /// Local metres (east, north) of the OSM point (node, or centre of the
    /// building: the extract stores a point).
    pub xy: [f64; 2],
}

impl RefugeSite {
    pub fn of(r: &Refuge, xy: [f64; 2]) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            kind: r.kind,
            xy,
        }
    }

    /// Refuge gardé or gîte (water and food when open).
    pub fn guarded(&self) -> bool {
        matches!(self.kind, RefugeKind::Garde | RefugeKind::Gite)
    }

    /// Its state at Unix second `unix_s` (embedded seasons and parameters).
    pub fn etat(&self, unix_s: f64) -> Etat {
        etat_v1(&self.id, self.kind, unix_s)
    }

    pub fn dist(&self, p: [f64; 2]) -> f64 {
        (self.xy[0] - p[0]).hypot(self.xy[1] - p[1])
    }
}

/// What a proximity update changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Entered(usize),
    Left(usize),
}

/// By hand (and under the autoplay, to keep the passages in step): the
/// refuge whose radius the runner is in, with the 30 / 40 m hysteresis.
/// « Une seule fois par passage dans le rayon »: once used or ignored, the
/// passage is `handled` until the runner leaves beyond 40 m.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proximity {
    /// Index in the sites.
    pub current: Option<usize>,
    pub dist_m: f64,
    /// The proposal of this passage was used, ignored, or played by the
    /// autoplay.
    pub handled: bool,
    /// The run started inside this radius (no proposal at « Prête », none
    /// until the runner leaves: it reappears at the return of a loop).
    pub departure: bool,
    /// Entries counted since the start.
    pub entries: u32,
}

impl Proximity {
    pub fn update(&mut self, p: &RParams, sites: &[RefugeSite], pos: [f64; 2]) -> Option<Change> {
        if let Some(i) = self.current {
            let d = sites.get(i).map_or(f64::INFINITY, |s| s.dist(pos));
            if d > p.hysteresis_m {
                self.current = None;
                self.handled = false;
                self.departure = false;
                self.dist_m = d;
                return Some(Change::Left(i));
            }
            self.dist_m = d;
            return None;
        }
        let near = sites
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.dist(pos)))
            .filter(|(_, d)| *d <= p.rayon_m)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let (i, d) = near?;
        self.current = Some(i);
        self.dist_m = d;
        self.handled = false;
        self.departure = false;
        self.entries += 1;
        Some(Change::Entered(i))
    }

    /// The start of a run at `pos`: inside a radius, that passage is the
    /// departure (handled, no proposal).
    pub fn start_at(&mut self, p: &RParams, sites: &[RefugeSite], pos: [f64; 2]) {
        *self = Proximity::default();
        if self.update(p, sites, pos).is_some() {
            self.handled = true;
            self.departure = true;
        }
    }

    /// The proposal may show: inside a radius, not handled.
    pub fn open(&self) -> Option<usize> {
        self.current.filter(|_| !self.handled)
    }
}

/// One passage of a route in a refuge's radius (D32-16).
#[derive(Clone, Debug, PartialEq)]
pub struct RoutePassage {
    /// Index in the sites.
    pub site: usize,
    pub id: String,
    pub name: String,
    pub kind: RefugeKind,
    /// Distance along the route of the nearest metre of the passage, m
    /// (where the autoplay stops: no detour).
    pub d: f64,
    /// Distance from the route there, m.
    pub off_m: f64,
    /// The route starts inside the radius (« Départ : refuge gardé »).
    pub departure: bool,
}

/// The passages of a route sampled as `(x, y, d)` (1 m for the profile):
/// for each refuge, an entry at 30 m or less starts a passage, which ends
/// beyond 40 m; one passage per entry, at its nearest point. Sorted along
/// the route.
pub fn route_passages(p: &RParams, pts: &[[f64; 3]], sites: &[RefugeSite]) -> Vec<RoutePassage> {
    let mut out = Vec::new();
    if pts.is_empty() {
        return out;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for q in pts {
        x0 = x0.min(q[0]);
        y0 = y0.min(q[1]);
        x1 = x1.max(q[0]);
        y1 = y1.max(q[1]);
    }
    let r = p.rayon_m;
    for (si, s) in sites.iter().enumerate() {
        let [sx, sy] = s.xy;
        if sx < x0 - r || sx > x1 + r || sy < y0 - r || sy > y1 + r {
            continue;
        }
        // (nearest d, nearest distance, entered at the first point)
        let mut inside: Option<(f64, f64, bool)> = None;
        for (k, q) in pts.iter().enumerate() {
            let dist = (q[0] - sx).hypot(q[1] - sy);
            match inside.as_mut() {
                None => {
                    if dist <= r {
                        inside = Some((q[2], dist, k == 0));
                    }
                }
                Some(cur) => {
                    if dist > p.hysteresis_m {
                        let (d, off, dep) = *cur;
                        out.push(passage(si, s, d, off, dep));
                        inside = None;
                    } else if dist < cur.1 {
                        cur.0 = q[2];
                        cur.1 = dist;
                    }
                }
            }
        }
        if let Some((d, off, dep)) = inside {
            out.push(passage(si, s, d, off, dep));
        }
    }
    out.sort_by(|a, b| a.d.total_cmp(&b.d));
    out
}

fn passage(site: usize, s: &RefugeSite, d: f64, off_m: f64, departure: bool) -> RoutePassage {
    RoutePassage {
        site,
        id: s.id.clone(),
        name: s.name.clone(),
        kind: s.kind,
        d,
        off_m,
        departure,
    }
}

/// A polyline sampled every `step` m as `(x, y, d)` (Découvrir's routes).
pub fn sample_line(line: &[[f64; 2]], step: f64) -> Vec<[f64; 3]> {
    let step = step.max(0.1);
    let mut out = Vec::new();
    let Some(first) = line.first() else {
        return out;
    };
    out.push([first[0], first[1], 0.0]);
    let mut d = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 1e-9 {
            continue;
        }
        let n = (len / step).ceil() as usize;
        for k in 1..=n {
            let u = k as f64 / n as f64;
            out.push([
                a[0] + u * (b[0] - a[0]),
                a[1] + u * (b[1] - a[1]),
                d + u * len,
            ]);
        }
        d += len;
    }
    out
}

/// D36-1: the nearest US-29 water point within 100 m of a non-guarded
/// refuge: `(index, distance, potable)`.
pub fn source_near(
    p: &RParams,
    site: [f64; 2],
    water: &[[f64; 2]],
    potable: &[bool],
) -> Option<(usize, f64, bool)> {
    water
        .iter()
        .enumerate()
        .map(|(i, q)| (i, (q[0] - site[0]).hypot(q[1] - site[1])))
        .filter(|(_, d)| *d <= p.source_proche_m)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, d)| (i, d, potable.get(i).copied().unwrap_or(false)))
}

/// The refuges of a route at their estimated passage (Sac, Découvrir).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteRefuges {
    /// Open at the estimated passage: `(name)`.
    pub open: Vec<String>,
    /// « Ouverture non vérifiée » at the estimated passage.
    pub unverified: Vec<String>,
    /// Closed at the estimated passage: `(name, Unix s of the passage)`.
    pub closed: Vec<(String, f64)>,
    /// The route starts at a guarded refuge or gîte: its name and its
    /// state at the start (« Départ : refuge gardé · eau disponible »).
    pub depart: Option<(String, Etat)>,
}

impl RouteRefuges {
    /// Refuges counted as water points (open or unverified).
    pub fn counted(&self) -> u32 {
        (self.open.len() + self.unverified.len()) as u32
    }
}

/// Counts the guarded refuges and gîtes of `passages` at their estimated
/// passage: start `start_unix_s` plus the estimated time `est_s` × the
/// share of the route `d / total_m` (moving time, US-27). Cabanes and
/// non-guarded refuges are not water points (D36-1).
pub fn route_refuges(
    passages: &[RoutePassage],
    sites: &[RefugeSite],
    start_unix_s: f64,
    est_s: f64,
    total_m: f64,
) -> RouteRefuges {
    let mut out = RouteRefuges::default();
    for ps in passages {
        let Some(site) = sites.get(ps.site).filter(|s| s.guarded()) else {
            continue;
        };
        let share = if total_m > 0.0 {
            (ps.d / total_m).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let at = start_unix_s + est_s.max(0.0) * share;
        let etat = site.etat(at);
        if ps.departure {
            if out.depart.is_none() {
                out.depart = Some((site.name.clone(), etat.clone()));
            }
            continue;
        }
        match etat {
            Etat::Ouvert { .. } => out.open.push(site.name.clone()),
            Etat::NonVerifie => out.unverified.push(site.name.clone()),
            Etat::Ferme { .. } | Etat::HorsHoraires { .. } => {
                out.closed.push((site.name.clone(), at))
            }
            Etat::NonGarde => {}
        }
    }
    out
}

/// Découvrir (US-27): the passages of a route polyline (sampled every
/// 5 m) and its refuges at the estimated passage.
pub fn route_refuges_of_line(
    p: &RParams,
    line: &[[f64; 2]],
    sites: &[RefugeSite],
    start_unix_s: f64,
    est_s: f64,
) -> RouteRefuges {
    let pts = sample_line(line, 5.0);
    let total = pts.last().map_or(0.0, |q| q[2]);
    let passages = route_passages(p, &pts, sites);
    route_refuges(&passages, sites, start_unix_s, est_s, total)
}
