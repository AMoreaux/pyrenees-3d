//! The shared route profile (D32-16): the followed route or track becomes,
//! once before the start, a polyline resampled every 1 m with the height of
//! the reference DEM, the slope smoothed over 25 m, the technicity and
//! surface (US-19) and the water points within 15 m (US-29). The autoplay
//! and the ghost read only this profile, never the rendered tile.
//!
//! Gaps between parts (`<trkseg>`) of at most 500 m are crossed in a
//! straight draped line (« Liaison de 340 m en ligne droite »); beyond, or
//! where the DEM has no height, the profile stops at the last covered point
//! and is « Partiel ».

use crate::discover::graph::{Graph, Leg};
use crate::physio::materiel::Ground;
use crate::physio::model::Surface;
use crate::physio::params::{Refuges as RefugesParams, Sortie as SParams};
use crate::physio::points_eau::polyline_distance;
use crate::ravitaillement::proximite::{route_passages, RefugeSite, RoutePassage};
use crate::trails::Difficulty;

/// One metre of the route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfilePoint {
    /// Local metres (east, north).
    pub x: f64,
    pub y: f64,
    /// DEM height, m.
    pub h: f64,
    /// Horizontal distance from the start, m.
    pub d: f64,
    /// tan of the slope smoothed over 25 m.
    pub slope: f64,
    /// Trail grade (`None` off trail) and ground, for `m_tech`.
    pub difficulty: Option<Difficulty>,
    pub surface: Surface,
    /// US-34: the winter class fixed before the start and θ, the steepest
    /// terrain slope over 25 m ([`RouteProfile::enrich_ground`]).
    pub ground: Ground,
}

/// A water point within reach of the route (≤ 15 m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteWaterPoint {
    /// Distance along the route of the nearest metre, m.
    pub d: f64,
    /// Index in the water-point extract.
    pub index: usize,
    pub potable: bool,
    /// Distance from the route, m.
    pub off_m: f64,
}

/// Why the profile stops before the end of the route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Partial {
    /// No DEM height from `at_m`.
    OffDem { at_m: f64 },
    /// A gap between two parts longer than 500 m.
    Gap { at_m: f64, gap_m: f64 },
}

/// A straight draped link between two parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    pub at_m: f64,
    pub length_m: f64,
}

/// The profile. Never empty (at least one point) when built from a route
/// with a point on the DEM.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteProfile {
    /// Name of the route or track (`None`: « Sortie libre »).
    pub name: Option<String>,
    pub pts: Vec<ProfilePoint>,
    pub water: Vec<RouteWaterPoint>,
    /// US-36: the refuges within 30 m of the route, one entry per passage
    /// in their radius, with their type ([`RouteProfile::enrich_refuges`]);
    /// their state is computed in the step at the simulated date and time.
    pub refuges: Vec<RoutePassage>,
    pub links: Vec<Link>,
    pub partial: Option<Partial>,
    /// A loop: ends at the return to the start, after the full loop.
    pub is_loop: bool,
    /// US-37: the technicity of the metres off trail (`difficulty` `None`)
    /// of a destination's straight approach (`destination.m_tech_hors_sentier`,
    /// 1,25); `None` keeps the US-25 `off_trail` value (tracks, US-27).
    pub off_trail_m_tech: Option<f64>,
}

/// `(start, end, grade, ground per piece, piece length)`.
type Span = (f64, f64, Option<Difficulty>, Vec<Surface>, f64);

/// Technicity spans of a US-27 route: `(start, end distance, grade, ground
/// per piece, piece length)`; US-37: a grade `None` is a straight approach
/// off trail.
#[derive(Clone, Debug, Default)]
pub struct GraphTech {
    spans: Vec<Span>,
}

impl GraphTech {
    /// The legs' edges in order, with their length along the path.
    pub fn of(graph: &Graph, legs: &[Leg]) -> Self {
        let mut d = 0.0;
        let mut spans = Vec::new();
        for leg in legs {
            let e = &graph.edges[leg.edge];
            let mut s = e.surface.clone();
            if !leg.forward {
                s.reverse();
            }
            spans.push((d, d + e.length_m, Some(e.difficulty), s, e.step_m.max(1e-6)));
            d += e.length_m;
        }
        Self { spans }
    }

    /// US-37: appends `length_m` of edge pieces `pieces` (in the direction
    /// of travel) or, with `difficulty` `None`, of a straight approach.
    pub fn push(
        &mut self,
        length_m: f64,
        difficulty: Option<Difficulty>,
        pieces: Vec<Surface>,
        step_m: f64,
    ) {
        let d = self.spans.last().map_or(0.0, |s| s.1);
        self.spans
            .push((d, d + length_m, difficulty, pieces, step_m.max(1e-6)));
    }

    /// Total length of the spans, m.
    pub fn length_m(&self) -> f64 {
        self.spans.last().map_or(0.0, |s| s.1)
    }

    /// Grade and ground at distance `d` along the legs.
    pub fn at(&self, d: f64) -> (Option<Difficulty>, Surface) {
        let span = self.spans.iter().find(|s| d < s.1).or(self.spans.last());
        match span {
            Some((from, _, diff, surf, step)) => {
                let k = (((d - from) / step).floor().max(0.0) as usize)
                    .min(surf.len().saturating_sub(1));
                (*diff, surf.get(k).copied().unwrap_or_default())
            }
            None => (None, Surface::Normal),
        }
    }
}

/// What [`RouteProfile::build`] reads.
pub struct RouteInput<'a> {
    pub name: Option<String>,
    /// Parts in local metres, in the direction of travel.
    pub parts: &'a [Vec<[f64; 2]>],
    /// DEM height (`None` off the DEM).
    pub ground: &'a dyn Fn(f64, f64) -> Option<f64>,
    /// Grade and ground at `(x, y, d)`.
    pub tech: &'a dyn Fn(f64, f64, f64) -> (Option<Difficulty>, Surface),
    /// Water points (local metres) and their potability.
    pub water: &'a [[f64; 2]],
    pub potable: &'a [bool],
    /// Within this distance of the route (US-29 `remplir_m`, 15 m).
    pub water_radius_m: f64,
    pub is_loop: bool,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl RouteProfile {
    /// Resamples, drapes and smooths the route (see the module doc).
    pub fn build(p: &SParams, input: &RouteInput<'_>) -> Self {
        let step = p.reechantillonnage_m.max(0.1);
        let mut xy: Vec<[f64; 2]> = Vec::new();
        // Arc length of each resampled point (corners are not cut).
        let mut arc: Vec<f64> = Vec::new();
        let mut links = Vec::new();
        let mut partial = None;
        // 1 m positions along the parts; short gaps become straight links.
        let mut carry = 0.0;
        let mut length = 0.0;
        let mut end: Option<[f64; 2]> = None;
        'parts: for part in input.parts.iter().filter(|p| !p.is_empty()) {
            if let Some(last) = end {
                let gap = dist(last, part[0]);
                if gap > p.liaison_max_m {
                    partial = Some(Partial::Gap {
                        at_m: length,
                        gap_m: gap,
                    });
                    break 'parts;
                }
                if gap > 1e-6 {
                    links.push(Link {
                        at_m: length,
                        length_m: gap,
                    });
                }
                // The link is walked as a straight segment.
                let a = last;
                let mut s = step - carry;
                while s <= gap + 1e-9 {
                    let u = s / gap;
                    xy.push([
                        a[0] + u * (part[0][0] - a[0]),
                        a[1] + u * (part[0][1] - a[1]),
                    ]);
                    arc.push(length + s);
                    s += step;
                }
                carry = gap - (s - step);
                length += gap;
            }
            let mut prev = part[0];
            if xy.is_empty() {
                xy.push(prev);
                arc.push(0.0);
            }
            for &q in part.iter() {
                let seg = dist(prev, q);
                if seg < 1e-9 {
                    continue;
                }
                let mut s = step - carry;
                while s <= seg + 1e-9 {
                    let u = s / seg;
                    xy.push([
                        prev[0] + u * (q[0] - prev[0]),
                        prev[1] + u * (q[1] - prev[1]),
                    ]);
                    arc.push(length + s);
                    s += step;
                }
                carry = seg - (s - step);
                length += seg;
                prev = q;
            }
            end = Some(prev);
        }
        // The exact last point.
        if carry > 1e-6 {
            if let Some(&last) = input
                .parts
                .iter()
                .rev()
                .find(|p| !p.is_empty())
                .and_then(|p| p.last())
            {
                if partial.is_none() {
                    xy.push(last);
                    arc.push(length);
                }
            }
        }
        // Drape; stop at the first point without a height.
        let mut pts: Vec<ProfilePoint> = Vec::with_capacity(xy.len());
        for (i, q) in xy.iter().enumerate() {
            let d = arc[i];
            let Some(h) = (input.ground)(q[0], q[1]).filter(|h| h.is_finite()) else {
                partial = Some(Partial::OffDem { at_m: d });
                break;
            };
            let (difficulty, surface) = (input.tech)(q[0], q[1], d);
            pts.push(ProfilePoint {
                x: q[0],
                y: q[1],
                h,
                d,
                slope: 0.0,
                difficulty,
                surface,
                ground: Ground::default(),
            });
        }
        // Slope over 25 m: central difference of the heights 12,5 m apart.
        let n = pts.len();
        let half = ((p.lissage_pente_m / 2.0) / step).round().max(1.0) as usize;
        for i in 0..n {
            let a = i.saturating_sub(half);
            let b = (i + half).min(n.saturating_sub(1));
            let run = pts[b].d - pts[a].d;
            pts[i].slope = if run > 1e-6 {
                (pts[b].h - pts[a].h) / run
            } else {
                0.0
            };
        }
        links.retain(|l| pts.last().is_some_and(|q| l.at_m <= q.d));
        // Water points within reach, by distance along the route.
        let line: Vec<[f64; 2]> = pts.iter().map(|q| [q.x, q.y]).collect();
        let mut water = Vec::new();
        for (index, w) in input.water.iter().enumerate() {
            if line.is_empty() || polyline_distance(&line, *w) > input.water_radius_m {
                continue;
            }
            let (k, off) = line
                .iter()
                .enumerate()
                .map(|(k, q)| (k, dist(*q, *w)))
                .fold((0, f64::INFINITY), |b, c| if c.1 < b.1 { c } else { b });
            water.push(RouteWaterPoint {
                d: pts[k].d,
                index,
                potable: input.potable.get(index).copied().unwrap_or(false),
                off_m: off.min(polyline_distance(&line, *w)),
            });
        }
        water.sort_by(|a, b| a.d.total_cmp(&b.d));
        Self {
            name: input.name.clone(),
            pts,
            water,
            refuges: Vec::new(),
            links,
            partial,
            is_loop: input.is_loop,
            off_trail_m_tech: None,
        }
    }

    /// US-34 (D32-16): the winter class and θ of every metre, computed
    /// once before the start from the DEM, the OSM glaciers, the US-25
    /// `snow` surface and the US-21 Relief rule (`sample(x, y, surface)`,
    /// see `physio::materiel::ground_at`). The autoplay and the ghost read
    /// only these values.
    pub fn enrich_ground(&mut self, sample: &dyn Fn(f64, f64, Surface) -> Ground) {
        for q in &mut self.pts {
            q.ground = sample(q.x, q.y, q.surface);
        }
    }

    /// US-36 (D32-16): the passages of the route in the refuges' radius
    /// (30 m in, 40 m out), computed once before the start; the autoplay
    /// and the ghost read only these (no detour: the stop is at the
    /// nearest metre).
    pub fn enrich_refuges(&mut self, p: &RefugesParams, sites: &[RefugeSite]) {
        let pts: Vec<[f64; 3]> = self.pts.iter().map(|q| [q.x, q.y, q.d]).collect();
        self.refuges = route_passages(p, &pts, sites);
    }

    /// Length of the profile, m.
    pub fn total_m(&self) -> f64 {
        self.pts.last().map_or(0.0, |q| q.d)
    }

    /// Index of the last metre at or before `d`.
    pub fn index_at(&self, d: f64) -> usize {
        let n = self.pts.len();
        if n == 0 {
            return 0;
        }
        self.pts
            .partition_point(|q| q.d <= d)
            .saturating_sub(1)
            .min(n - 1)
    }

    /// The point at distance `d` (position and height interpolated; slope
    /// and technicity of the metre it lies in).
    pub fn at(&self, d: f64) -> ProfilePoint {
        let i = self.index_at(d);
        let a = self.pts[i];
        let Some(b) = self.pts.get(i + 1) else {
            return a;
        };
        let u = ((d - a.d) / (b.d - a.d).max(1e-9)).clamp(0.0, 1.0);
        ProfilePoint {
            x: a.x + u * (b.x - a.x),
            y: a.y + u * (b.y - a.y),
            h: a.h + u * (b.h - a.h),
            d: a.d + u * (b.d - a.d),
            ..a
        }
    }

    /// Heading (degrees, 0 = north, clockwise) at `d`.
    pub fn heading_at(&self, d: f64) -> f64 {
        let i = self.index_at(d);
        let (a, b) = match (self.pts.get(i), self.pts.get(i + 1)) {
            (Some(a), Some(b)) => (*a, *b),
            (Some(b), None) if i > 0 => (self.pts[i - 1], *b),
            _ => return 0.0,
        };
        (b.x - a.x).atan2(b.y - a.y).to_degrees().rem_euclid(360.0)
    }

    /// The nearest metre at or after `from_d` to `p`: `(d, distance)`.
    pub fn nearest_downstream(&self, p: [f64; 2], from_d: f64) -> Option<(f64, f64)> {
        let start = self.index_at(from_d);
        self.pts[start.min(self.pts.len())..]
            .iter()
            .map(|q| (q.d, dist([q.x, q.y], p)))
            .fold(None, |best: Option<(f64, f64)>, c| match best {
                Some(b) if b.1 <= c.1 => Some(b),
                _ => Some(c),
            })
    }

    /// The route as a polyline (local metres), for drawing.
    pub fn line(&self) -> Vec<[f64; 2]> {
        self.pts.iter().map(|q| [q.x, q.y]).collect()
    }
}

/// Raccrochage (D32-6): within 30 m of the route, the nearest metre
/// downstream of `from_d`; else the distance to the route (« Itinéraire à
/// 420 m · rejoignez-le »).
pub fn snap(p: &SParams, profile: &RouteProfile, pos: [f64; 2], from_d: f64) -> Result<f64, f64> {
    match profile.nearest_downstream(pos, from_d) {
        Some((d, off)) if off <= p.raccrochage_m => Ok(d),
        Some((_, off)) => Err(off),
        None => Err(f64::INFINITY),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::physio::params::Params;

    pub fn sp() -> &'static SParams {
        &Params::v1().sortie
    }

    fn flat_tech(_: f64, _: f64, _: f64) -> (Option<Difficulty>, Surface) {
        (Some(Difficulty::T1), Surface::Normal)
    }

    /// A route along `parts` over a ground `h(x, y)`.
    pub fn profile_of(
        parts: &[Vec<[f64; 2]>],
        ground: &dyn Fn(f64, f64) -> Option<f64>,
        is_loop: bool,
    ) -> RouteProfile {
        RouteProfile::build(
            sp(),
            &RouteInput {
                name: Some("Essai".into()),
                parts,
                ground,
                tech: &flat_tech,
                water: &[],
                potable: &[],
                water_radius_m: 15.0,
                is_loop,
            },
        )
    }

    #[test]
    fn resampled_every_metre_with_the_exact_length() {
        let parts = vec![vec![[0.0, 0.0], [300.5, 0.0], [300.5, 200.0]]];
        let p = profile_of(&parts, &|_, _| Some(1_000.0), false);
        assert!((p.total_m() - 500.5).abs() < 1e-9);
        assert_eq!(p.pts.len(), 502, "0, 1 … 500 and the end");
        assert!(p
            .pts
            .windows(2)
            .all(|w| w[1].d > w[0].d && w[1].d - w[0].d <= 1.0 + 1e-9));
        assert!(p.partial.is_none());
        let q = p.at(300.5 + 100.0);
        assert!((q.x - 300.5).abs() < 1e-9 && (q.y - 100.0).abs() < 1e-9);
        assert!((p.heading_at(10.0) - 90.0).abs() < 1e-6);
        assert!(p.heading_at(400.0).abs() < 1e-6);
    }

    #[test]
    fn slope_is_smoothed_over_25_m() {
        // A 10 % ramp with a 1 m saw tooth: the smoothed slope stays 10 %.
        let parts = vec![vec![[0.0, 0.0], [1_000.0, 0.0]]];
        let g = |x: f64, _: f64| Some(0.1 * x + if (x as i64) % 2 == 0 { 0.5 } else { -0.5 });
        let p = profile_of(&parts, &g, false);
        for q in &p.pts[20..980] {
            assert!((q.slope - 0.1).abs() < 0.01, "{} {}", q.d, q.slope);
        }
    }

    #[test]
    fn short_gaps_are_linked_long_gaps_and_off_dem_are_partial() {
        let parts = vec![
            vec![[0.0, 0.0], [100.0, 0.0]],
            vec![[100.0, 340.0], [200.0, 340.0]],
        ];
        let p = profile_of(&parts, &|_, _| Some(0.0), false);
        assert_eq!(p.links.len(), 1);
        assert!((p.links[0].length_m - 340.0).abs() < 1e-9);
        assert!((p.total_m() - 540.0).abs() < 1e-6);
        assert!(p.partial.is_none());
        let parts = vec![
            vec![[0.0, 0.0], [100.0, 0.0]],
            vec![[100.0, 600.0], [200.0, 600.0]],
        ];
        let p = profile_of(&parts, &|_, _| Some(0.0), false);
        assert_eq!(
            p.partial,
            Some(Partial::Gap {
                at_m: 100.0,
                gap_m: 600.0
            })
        );
        assert!((p.total_m() - 100.0).abs() < 1e-6);
        let parts = vec![vec![[0.0, 0.0], [5_000.0, 0.0]]];
        let p = profile_of(&parts, &|x, _| (x < 3_200.0).then_some(0.0), false);
        match p.partial {
            Some(Partial::OffDem { at_m }) => assert!((at_m - 3_200.0).abs() < 1.0),
            other => panic!("{other:?}"),
        }
        assert!(p.total_m() < 3_200.0);
    }

    #[test]
    fn water_points_within_15_m_sorted_along_the_route() {
        let parts = vec![vec![[0.0, 0.0], [1_000.0, 0.0]]];
        let water = [[700.0, 10.0], [200.0, -14.0], [500.0, 40.0]];
        let potable = [true, false, true];
        let p = RouteProfile::build(
            sp(),
            &RouteInput {
                name: None,
                parts: &parts,
                ground: &|_, _| Some(0.0),
                tech: &flat_tech,
                water: &water,
                potable: &potable,
                water_radius_m: 15.0,
                is_loop: false,
            },
        );
        assert_eq!(p.water.len(), 2);
        assert_eq!((p.water[0].index, p.water[0].potable), (1, false));
        assert!((p.water[0].d - 200.0).abs() < 1e-9);
        assert_eq!((p.water[1].index, p.water[1].potable), (0, true));
    }

    #[test]
    fn snap_within_30_m_downstream_only() {
        let parts = vec![vec![[0.0, 0.0], [1_000.0, 0.0]]];
        let p = profile_of(&parts, &|_, _| Some(0.0), false);
        assert_eq!(snap(sp(), &p, [250.0, 20.0], 0.0), Ok(250.0));
        let far = snap(sp(), &p, [250.0, 420.0], 0.0).unwrap_err();
        assert!((far - 420.0).abs() < 1e-9);
        // Downstream of 600 m: the nearest metre ahead is 600 m away…
        assert!(snap(sp(), &p, [250.0, 0.0], 600.0).is_err());
        assert_eq!(snap(sp(), &p, [610.0, 5.0], 600.0), Ok(610.0));
    }
}
