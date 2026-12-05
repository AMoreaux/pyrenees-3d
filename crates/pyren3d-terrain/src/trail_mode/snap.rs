//! Snapping the free runner to the OSM trails (US-19): attraction within
//! 8 m, pulled on in 0.6 s, movement projected on the tangent, the branch
//! closest to the asked heading at a fork, detached after pushing more than
//! 35° off the tangent for 0.5 s, no new attachment for 2 s after that.

use std::collections::HashMap;

use super::spec::*;
use super::speed::{delta_deg, wrap_deg};

/// Grid cell of the segment index, metres.
const CELL_M: f64 = 32.0;
/// A way further than this from the snapped runner is lost (dead end).
const LOSE_M: f64 = SNAP_RADIUS_M;
/// Penalty of a segment that ends in the direction of travel, degrees: the
/// next segment (or the next way at a junction) takes over.
const END_PENALTY_DEG: f64 = 90.0;
/// Penalty of a candidate per metre of distance, degrees.
const DISTANCE_PENALTY_DEG_PER_M: f64 = 4.0;
/// Staying on the current way is worth this much, degrees.
const SAME_WAY_BONUS_DEG: f64 = 15.0;

/// One straight piece of a way, local metres (east, north).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapSegment {
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// Index of the way in the trails list.
    pub way: usize,
}

/// Segments of every way, bucketed on a 32 m grid.
#[derive(Clone, Debug, Default)]
pub struct SnapIndex {
    segments: Vec<SnapSegment>,
    cells: HashMap<(i64, i64), Vec<u32>>,
}

/// Nearest point of a segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub segment: usize,
    pub way: usize,
    pub point: [f64; 2],
    pub distance: f64,
    /// Direction of the segment a → b, degrees.
    pub tangent_deg: f64,
    /// Nearest point at the start (a) or the end (b) of the segment.
    pub at_a: bool,
    pub at_b: bool,
}

impl Candidate {
    /// The way stops here for someone going along `heading`: the nearest
    /// point is the end of the segment in that direction.
    pub fn ends_toward(&self, heading: f64) -> bool {
        if delta_deg(self.tangent_deg, heading).abs() <= 90.0 {
            self.at_b
        } else {
            self.at_a
        }
    }
}

fn cell(v: f64) -> i64 {
    (v / CELL_M).floor() as i64
}

impl SnapIndex {
    /// `ways` are polylines in local metres.
    pub fn new(ways: &[Vec<[f64; 2]>]) -> Self {
        let mut index = SnapIndex::default();
        for (way, line) in ways.iter().enumerate() {
            for pair in line.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if (b[0] - a[0]).hypot(b[1] - a[1]) < 1e-6 {
                    continue;
                }
                let id = index.segments.len() as u32;
                index.segments.push(SnapSegment { a, b, way });
                let (x0, x1) = (cell(a[0].min(b[0])), cell(a[0].max(b[0])));
                let (y0, y1) = (cell(a[1].min(b[1])), cell(a[1].max(b[1])));
                for cx in x0..=x1 {
                    for cy in y0..=y1 {
                        index.cells.entry((cx, cy)).or_default().push(id);
                    }
                }
            }
        }
        index
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn segment(&self, i: usize) -> SnapSegment {
        self.segments[i]
    }

    /// Every segment within `radius` of `p`, nearest point first.
    pub fn near(&self, p: [f64; 2], radius: f64) -> Vec<Candidate> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for cx in cell(p[0] - radius)..=cell(p[0] + radius) {
            for cy in cell(p[1] - radius)..=cell(p[1] + radius) {
                let Some(ids) = self.cells.get(&(cx, cy)) else {
                    continue;
                };
                for &id in ids {
                    if !seen.insert(id) {
                        continue;
                    }
                    let s = self.segments[id as usize];
                    let (point, distance) = nearest_on_segment(p, s.a, s.b);
                    if distance <= radius {
                        let near = |q: [f64; 2]| (q[0] - point[0]).hypot(q[1] - point[1]) < 1e-6;
                        out.push(Candidate {
                            segment: id as usize,
                            way: s.way,
                            at_a: near(s.a),
                            at_b: near(s.b),
                            point,
                            distance,
                            tangent_deg: wrap_deg(
                                (s.b[0] - s.a[0]).atan2(s.b[1] - s.a[1]).to_degrees(),
                            ),
                        });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        out
    }

    /// Nearest point of any way within `radius` (start of the free run).
    pub fn nearest(&self, p: [f64; 2], radius: f64) -> Option<Candidate> {
        self.near(p, radius).into_iter().next()
    }
}

/// Nearest point of segment `a`–`b` to `p`, and its distance.
pub fn nearest_on_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> ([f64; 2], f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = [a[0] + dx * t, a[1] + dy * t];
    (q, (p[0] - q[0]).hypot(p[1] - q[1]))
}

/// Angle between a heading and a line (either way along it), 0..=90°.
pub fn off_line_deg(heading: f64, line_deg: f64) -> f64 {
    let d = delta_deg(line_deg, heading).abs();
    d.min(180.0 - d)
}

/// The tangent oriented along `heading`.
pub fn oriented(line_deg: f64, heading: f64) -> f64 {
    if delta_deg(line_deg, heading).abs() <= 90.0 {
        line_deg
    } else {
        wrap_deg(line_deg + 180.0)
    }
}

/// State shown in the dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapStatus {
    /// « Accrochage désactivé » (switch off).
    Off,
    /// The Sentiers layer is hidden: switch greyed, « Sentiers masqués (L) ».
    TrailsHidden,
    /// « Hors sentier ».
    Free,
    /// « Sur sentier · T2 », with the way index.
    On(usize),
}

/// What the snapper tells the free run this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    /// Direction to move along, degrees.
    pub tangent_deg: f64,
    /// Displacement toward the way this frame, metres.
    pub pull: [f64; 2],
    pub way: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Free { cooldown: f64 },
    Snapped { way: usize, pushing: f64 },
}

/// The snapping state machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapper {
    /// The user's switch (I or the dock), remembered locally.
    pub enabled: bool,
    state: State,
}

impl Default for Snapper {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Snapper {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            state: State::Free { cooldown: 0.0 },
        }
    }

    pub fn toggle(&mut self) {
        self.enabled = !self.enabled;
        self.state = State::Free { cooldown: 0.0 };
    }

    pub fn release(&mut self) {
        self.state = State::Free { cooldown: 0.0 };
    }

    pub fn status(&self, trails_visible: bool) -> SnapStatus {
        if !trails_visible {
            SnapStatus::TrailsHidden
        } else if !self.enabled {
            SnapStatus::Off
        } else {
            match self.state {
                State::Snapped { way, .. } => SnapStatus::On(way),
                State::Free { .. } => SnapStatus::Free,
            }
        }
    }

    /// One frame. `asked` is the direction the keys ask (`None` at rest).
    pub fn update(
        &mut self,
        index: &SnapIndex,
        trails_visible: bool,
        p: [f64; 2],
        asked: Option<f64>,
        dt: f64,
    ) -> Option<Guide> {
        if !self.enabled || !trails_visible || index.is_empty() {
            self.state = State::Free { cooldown: 0.0 };
            return None;
        }
        let dt = dt.max(0.0);
        match self.state {
            State::Free { cooldown } => {
                let cooldown = (cooldown - dt).max(0.0);
                self.state = State::Free { cooldown };
                if cooldown > 0.0 {
                    return None;
                }
                // Any way within 8 m attracts, whatever the asked heading
                // (at rest too); pushing off it is what detaches.
                let best = choose(&index.near(p, SNAP_RADIUS_M), asked, None)?;
                self.state = State::Snapped {
                    way: best.way,
                    pushing: 0.0,
                };
                let heading = asked?;
                Some(guide(best, p, heading, dt))
            }
            State::Snapped { way, pushing } => {
                let candidates = index.near(p, LOSE_M);
                let Some(heading) = asked else {
                    // At rest: stay snapped, no pull.
                    return candidates.first().map(|c| Guide {
                        tangent_deg: c.tangent_deg,
                        pull: [0.0, 0.0],
                        way,
                    });
                };
                let Some(best) = choose(&candidates, Some(heading), Some(way)) else {
                    self.state = State::Free { cooldown: 0.0 };
                    return None;
                };
                let pushing = if off_line_deg(heading, best.tangent_deg) > SNAP_DETACH_DEG {
                    pushing + dt
                } else {
                    0.0
                };
                if pushing >= SNAP_DETACH_S {
                    self.state = State::Free {
                        cooldown: SNAP_RESNAP_S,
                    };
                    return None;
                }
                self.state = State::Snapped {
                    way: best.way,
                    pushing,
                };
                if pushing > 0.0 {
                    // Pushing off: the runner follows the keys meanwhile.
                    return None;
                }
                Some(guide(best, p, heading, dt))
            }
        }
    }
}

/// Best candidate for `heading`; at rest (`None`) the nearest.
fn choose(
    candidates: &[Candidate],
    heading: Option<f64>,
    current: Option<usize>,
) -> Option<Candidate> {
    let Some(heading) = heading else {
        return candidates.first().copied();
    };
    candidates.iter().copied().min_by(|a, b| {
        let score = |c: &Candidate| {
            let mut s =
                off_line_deg(heading, c.tangent_deg) + c.distance * DISTANCE_PENALTY_DEG_PER_M;
            if Some(c.way) == current {
                s -= SAME_WAY_BONUS_DEG;
            }
            if c.ends_toward(heading) {
                s += END_PENALTY_DEG;
            }
            s
        };
        score(a).total_cmp(&score(b))
    })
}

fn guide(c: Candidate, p: [f64; 2], heading: f64, dt: f64) -> Guide {
    // A dead end: no pull back onto it, the runner goes on along the
    // tangent (and is released once more than 8 m away).
    if c.ends_toward(heading) {
        return Guide {
            tangent_deg: oriented(c.tangent_deg, heading),
            pull: [0.0, 0.0],
            way: c.way,
        };
    }
    // Exponential pull: 95 % of the offset closed in 0.6 s.
    let k = 1.0 - (-3.0 * dt / SNAP_PULL_S).exp();
    Guide {
        tangent_deg: oriented(c.tangent_deg, heading),
        pull: [(c.point[0] - p[0]) * k, (c.point[1] - p[1]) * k],
        way: c.way,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A north–south way along x = 0 and, from (0, 100), a fork to the
    /// north-east (way 1) and one to the north-west (way 2).
    fn fork() -> SnapIndex {
        SnapIndex::new(&[
            vec![[0.0, -200.0], [0.0, 100.0]],
            vec![[0.0, 100.0], [200.0, 300.0]],
            vec![[0.0, 100.0], [-200.0, 300.0]],
        ])
    }

    /// Runs the guide like the free run does (2.8 m/s).
    fn run(s: &mut Snapper, index: &SnapIndex, mut p: [f64; 2], asked: f64, secs: f64) -> [f64; 2] {
        let dt = 1.0 / 60.0;
        let mut t = 0.0;
        while t < secs {
            let g = s.update(index, true, p, Some(asked), dt);
            let dir = g.map_or(asked, |g| g.tangent_deg).to_radians();
            let pull = g.map_or([0.0, 0.0], |g| g.pull);
            p = [
                p[0] + dir.sin() * 2.8 * dt + pull[0],
                p[1] + dir.cos() * 2.8 * dt + pull[1],
            ];
            t += dt;
        }
        p
    }

    #[test]
    fn attracts_within_eight_metres_in_point_six_seconds() {
        let index = fork();
        let mut s = Snapper::new(true);
        // 6 m east of the way, running north (slightly off).
        let p = run(&mut s, &index, [6.0, -100.0], 10.0, 0.6);
        assert!(p[0].abs() < 0.4, "{p:?}");
        assert_eq!(s.status(true), SnapStatus::On(0));
        // 12 m away: not attracted.
        let mut far = Snapper::new(true);
        let q = run(&mut far, &index, [12.0, -100.0], 0.0, 1.0);
        assert!((q[0] - 12.0).abs() < 1e-9);
        assert_eq!(far.status(true), SnapStatus::Free);
    }

    #[test]
    fn movement_follows_the_tangent() {
        let index = fork();
        let mut s = Snapper::new(true);
        let p = run(&mut s, &index, [0.0, -100.0], 20.0, 1.0);
        assert!(p[0].abs() < 0.05, "{p:?}");
        assert!((p[1] + 100.0 - 2.8).abs() < 0.05);
    }

    #[test]
    fn fork_takes_the_branch_nearest_the_heading() {
        let index = fork();
        let mut s = Snapper::new(true);
        let p = run(&mut s, &index, [0.0, 80.0], 30.0, 20.0);
        assert!(p[0] > 20.0, "{p:?}");
        assert_eq!(s.status(true), SnapStatus::On(1));
        let mut w = Snapper::new(true);
        let q = run(&mut w, &index, [0.0, 80.0], 330.0, 20.0);
        assert!(q[0] < -20.0, "{q:?}");
        assert_eq!(w.status(true), SnapStatus::On(2));
    }

    #[test]
    fn detaches_after_half_a_second_off_tangent_and_resnaps_after_two() {
        let index = fork();
        let mut s = Snapper::new(true);
        run(&mut s, &index, [0.0, -100.0], 0.0, 0.5);
        assert_eq!(s.status(true), SnapStatus::On(0));
        let dt = 0.1;
        // Pushing east (90° off): still on after 0.4 s, off at 0.5 s.
        for _ in 0..4 {
            s.update(&index, true, [0.5, -98.0], Some(90.0), dt);
        }
        assert_eq!(s.status(true), SnapStatus::On(0));
        s.update(&index, true, [0.5, -98.0], Some(90.0), dt);
        s.update(&index, true, [0.5, -98.0], Some(90.0), 1e-3);
        assert_eq!(s.status(true), SnapStatus::Free);
        // Back to north at once: no snap during 2 s.
        for _ in 0..19 {
            assert!(s
                .update(&index, true, [1.0, -98.0], Some(0.0), dt)
                .is_none());
        }
        assert!(s
            .update(&index, true, [1.0, -98.0], Some(0.0), 0.11)
            .is_some());
        // 30° off the tangent does not detach.
        let mut k = Snapper::new(true);
        run(&mut k, &index, [0.0, -100.0], 30.0, 3.0);
        assert_eq!(k.status(true), SnapStatus::On(0));
    }

    /// US-22 review: a runner standing on a way, the keys asking 63° off its
    /// tangent (the camera still turned elsewhere), was never attached: the
    /// attachment wrongly required the asked heading within 35° of the way.
    #[test]
    fn attaches_within_eight_metres_whatever_the_heading() {
        let index = SnapIndex::new(&[vec![[0.0, 0.0], [49.9, 24.5], [100.0, 40.0]]]);
        // On the vertex, asking south (the way runs at 63.8°).
        let mut s = Snapper::new(true);
        assert!(s
            .update(&index, true, [0.0, 0.0], Some(180.0), 0.1)
            .is_some());
        assert_eq!(s.status(true), SnapStatus::On(0));
        // At rest within 8 m: on the trail too, nothing moves.
        let mut rest = Snapper::new(true);
        assert!(rest.update(&index, true, [20.0, 14.0], None, 0.1).is_none());
        assert_eq!(rest.status(true), SnapStatus::On(0));
        // Still pushing south for 0.5 s detaches, as the spec says.
        for _ in 0..5 {
            s.update(&index, true, [0.0, 0.0], Some(180.0), 0.1);
        }
        s.update(&index, true, [0.0, 0.0], Some(180.0), 0.01);
        assert_eq!(s.status(true), SnapStatus::Free);
    }

    #[test]
    fn chained_ways_and_dead_ends_do_not_hold_the_runner() {
        // Way 0 ends where way 1 starts, both northward; way 1 ends at 100 m.
        let index = SnapIndex::new(&[
            vec![[0.0, 0.0], [0.0, 30.0], [0.0, 50.0]],
            vec![[0.0, 50.0], [0.0, 100.0]],
        ]);
        let mut s = Snapper::new(true);
        let p = run(&mut s, &index, [0.0, 40.0], 0.0, 10.0);
        assert!(p[1] > 60.0, "{p:?}");
        assert_eq!(s.status(true), SnapStatus::On(1));
        let q = run(&mut s, &index, p, 0.0, 30.0);
        assert!(q[1] > 140.0, "{q:?}");
        assert_eq!(s.status(true), SnapStatus::Free);
    }

    #[test]
    fn disabled_when_off_or_trails_hidden() {
        let index = fork();
        let mut s = Snapper::new(true);
        assert!(s
            .update(&index, false, [1.0, 0.0], Some(0.0), 0.1)
            .is_none());
        assert_eq!(s.status(false), SnapStatus::TrailsHidden);
        s.toggle();
        assert!(!s.enabled);
        assert!(s.update(&index, true, [1.0, 0.0], Some(0.0), 0.1).is_none());
        assert_eq!(s.status(true), SnapStatus::Off);
        s.toggle();
        assert!(s.update(&index, true, [1.0, 0.0], Some(0.0), 0.1).is_some());
    }

    #[test]
    fn nearest_point_for_the_start() {
        let index = fork();
        let c = index.nearest([30.0, 0.0], 50.0).unwrap();
        assert_eq!(c.way, 0);
        assert!((c.distance - 30.0).abs() < 1e-9);
        assert!(index.nearest([300.0, -300.0], 50.0).is_none());
        assert!((off_line_deg(170.0, 0.0) - 10.0).abs() < 1e-9);
        assert_eq!(oriented(0.0, 170.0), 180.0);
    }
}
