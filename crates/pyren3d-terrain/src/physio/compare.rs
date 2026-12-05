//! « Comparer à cette trace » (US-26): a Réaliste run against a real track
//! (US-11 import or US-12b sync) of the same segment. No score, no ranking,
//! no calibration of the engine: it prepares a later recalibration.
//!
//! **Matching.** The run's breadcrumb ([`Crumb`]) matches a track when
//! * its first and last points lie within [`START_END_TOL_M`] (50 m,
//!   horizontal) of the track: the run's start and end are on the track,
//!   either direction of travel;
//! * at least [`MIN_COVERAGE`] (80 %, designer threshold) of the run's
//!   length lies within the corridor [`CORRIDOR_M`] (25 m) of the track;
//! * the common section is at least [`MIN_COMMON_M`] long.
//!
//! The page says « sur les mêmes segments US-19 »; the trails graph is not
//! segment-addressed along a GPX, so a geometric corridor along the track
//! polyline is used instead (deviation, documented in the PR).
//!
//! **Alignment.** Every crumb is projected on the track within the corridor
//! (a 50 m grid finds candidates); when the track passes the same place more
//! than once, the projection nearest along the track to the previous one is
//! kept (continuity). Each distinct place near the run's start is tried as
//! the start; the best coverage wins, forward direction first on a tie.
//!
//! **Statistics** over the common section: time gap (run moving time −
//! track elapsed time), D+ of each (US-11 rule, 5 m hysteresis), average
//! pace of each, and profiles of altitude and pace against the distance
//! along the run. A track without timestamps gives the altitude only.

use std::collections::HashMap;

use super::session::Crumb;
use crate::track::{elevation_gain, DrapedPoint, ELEVATION_THRESHOLD_M};
use crate::trail_mode::replay::{fill_times, is_timestamped, PartTimes};

/// Start and end of the run within this of the track, m.
pub const START_END_TOL_M: f64 = 50.0;
/// Corridor around the track, m.
pub const CORRIDOR_M: f64 = 25.0;
/// Share of the run's length inside the corridor (designer threshold).
pub const MIN_COVERAGE: f64 = 0.80;
/// Shortest common section, m.
pub const MIN_COMMON_M: f64 = 50.0;
/// Pace profiles: time differences over this window, m.
pub const PACE_WINDOW_M: f64 = 100.0;
/// Profile samples at most.
pub const PROFILE_SAMPLES: usize = 120;
const CELL_M: f64 = 50.0;

/// A track as the comparison needs it: one polyline (parts kept apart),
/// draped heights, distance along it, and times when it is timestamped.
#[derive(Clone, Debug, PartialEq)]
pub struct RefTrack {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub h: Vec<f64>,
    /// Distance along the track (gaps between parts not counted), m.
    pub d: Vec<f64>,
    /// Seconds since the first point, when timestamped.
    pub t: Option<Vec<f64>>,
    part: Vec<u32>,
    grid: HashMap<(i64, i64), Vec<u32>>,
}

impl RefTrack {
    /// From the US-11 draped parts and, per non-empty part, the stored
    /// points' distance and time (as for the Rejeu timeline).
    pub fn from_parts(draped: &[Vec<DrapedPoint>], times: &[PartTimes]) -> Self {
        let parts: Vec<&Vec<DrapedPoint>> = draped.iter().filter(|p| !p.is_empty()).collect();
        let (mut x, mut y, mut h, mut d, mut part) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (k, p) in parts.iter().enumerate() {
            for q in p.iter() {
                x.push(q.x);
                y.push(q.y);
                h.push(f64::from(q.h));
                d.push(q.d);
                part.push(k as u32);
            }
        }
        let all: Vec<Option<f64>> = times.iter().flat_map(|p| p.t.iter().copied()).collect();
        let t = (times.len() == parts.len() && is_timestamped(&all)).then(|| {
            let kd: Vec<f64> = times.iter().flat_map(|p| p.d.iter().copied()).collect();
            let kt = fill_times(&kd, &all);
            let at = |dd: f64| interp(&kd, &kt, dd);
            let t0 = d.first().map_or(0.0, |&d0| at(d0));
            d.iter().map(|&dd| at(dd) - t0).collect()
        });
        Self::build(x, y, h, d, t, part)
    }

    /// One part from `(x, y, h)` points and optional times (tests, tools).
    pub fn from_points(points: &[[f64; 3]], times: Option<&[f64]>) -> Self {
        let mut d = Vec::with_capacity(points.len());
        let mut acc = 0.0;
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                let q = points[i - 1];
                acc += (p[0] - q[0]).hypot(p[1] - q[1]);
            }
            d.push(acc);
        }
        let t = times.map(|t| {
            let t0 = t.first().copied().unwrap_or(0.0);
            t.iter().map(|v| v - t0).collect()
        });
        Self::build(
            points.iter().map(|p| p[0]).collect(),
            points.iter().map(|p| p[1]).collect(),
            points.iter().map(|p| p[2]).collect(),
            d,
            t,
            vec![0; points.len()],
        )
    }

    fn build(
        x: Vec<f64>,
        y: Vec<f64>,
        h: Vec<f64>,
        d: Vec<f64>,
        t: Option<Vec<f64>>,
        part: Vec<u32>,
    ) -> Self {
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        let reach = START_END_TOL_M.max(CORRIDOR_M);
        for i in 0..x.len().saturating_sub(1) {
            if part[i] != part[i + 1] {
                continue;
            }
            let cell = |v: f64| (v / CELL_M).floor() as i64;
            let (x0, x1) = (x[i].min(x[i + 1]) - reach, x[i].max(x[i + 1]) + reach);
            let (y0, y1) = (y[i].min(y[i + 1]) - reach, y[i].max(y[i + 1]) + reach);
            for cx in cell(x0)..=cell(x1) {
                for cy in cell(y0)..=cell(y1) {
                    grid.entry((cx, cy)).or_default().push(i as u32);
                }
            }
        }
        Self {
            x,
            y,
            h,
            d,
            t,
            part,
            grid,
        }
    }

    pub fn timed(&self) -> bool {
        self.t.is_some()
    }

    pub fn length(&self) -> f64 {
        self.d.last().copied().unwrap_or(0.0) - self.d.first().copied().unwrap_or(0.0)
    }

    /// Projections of `(px, py)` on the segments within `tol`: `(distance
    /// to the track, distance along it)`.
    fn candidates(&self, px: f64, py: f64, tol: f64, out: &mut Vec<(f64, f64)>) {
        out.clear();
        let key = ((px / CELL_M).floor() as i64, (py / CELL_M).floor() as i64);
        let Some(segs) = self.grid.get(&key) else {
            return;
        };
        for &s in segs {
            let i = s as usize;
            let (ax, ay, bx, by) = (self.x[i], self.y[i], self.x[i + 1], self.y[i + 1]);
            let (vx, vy) = (bx - ax, by - ay);
            let len2 = vx * vx + vy * vy;
            let u = if len2 > 0.0 {
                (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dist = (ax + u * vx - px).hypot(ay + u * vy - py);
            if dist <= tol {
                out.push((dist, self.d[i] + u * (self.d[i + 1] - self.d[i])));
            }
        }
    }

    /// Height at distance `dd` along the track.
    pub fn height_at(&self, dd: f64) -> f64 {
        interp(&self.d, &self.h, dd)
    }

    /// Time at distance `dd`, when timestamped.
    pub fn time_at(&self, dd: f64) -> Option<f64> {
        self.t.as_ref().map(|t| interp(&self.d, t, dd))
    }
}

/// Linear interpolation of `ys` over increasing `xs`, clamped at the ends.
fn interp(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return 0.0;
    }
    if x <= xs[0] {
        return ys[0];
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    let k = xs[..n].partition_point(|&v| v <= x).clamp(1, n - 1);
    let (x0, x1) = (xs[k - 1], xs[k]);
    let u = if x1 > x0 { (x - x0) / (x1 - x0) } else { 0.0 };
    ys[k - 1] + u * (ys[k] - ys[k - 1])
}

/// The run matched on a track.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    /// Per crumb: `(distance to the track, distance along it)` when within
    /// the tolerance (50 m at the ends, the corridor elsewhere).
    pub proj: Vec<Option<(f64, f64)>>,
    /// Share of the run's length inside the corridor.
    pub coverage: f64,
    /// The run goes toward decreasing track distance.
    pub reversed: bool,
    pub start_d: f64,
    pub end_d: f64,
}

/// The closest projection of each pass of the track near a point: the
/// candidates sorted by distance along the track, split where they are more
/// than `gap` apart (another pass), the nearest of each group kept.
fn passes(cands: &mut [(f64, f64)], gap: f64, out: &mut Vec<(f64, f64)>) {
    out.clear();
    cands.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut last_d = f64::NEG_INFINITY;
    for &(dist, dd) in cands.iter() {
        match out.last_mut() {
            Some(s) if dd - last_d <= gap => {
                if dist < s.0 {
                    *s = (dist, dd);
                }
            }
            _ => out.push((dist, dd)),
        }
        last_d = dd;
    }
}

/// Aligns the run starting from track distance `start_d`.
fn align(run: &[Crumb], track: &RefTrack, start_d: f64) -> Match {
    let mut proj = Vec::with_capacity(run.len());
    let mut cands = Vec::new();
    let mut groups = Vec::new();
    let mut prev = start_d;
    let last = run.len().saturating_sub(1);
    for (i, c) in run.iter().enumerate() {
        let tol = if i == 0 || i == last {
            START_END_TOL_M
        } else {
            CORRIDOR_M
        };
        track.candidates(c.x, c.y, tol, &mut cands);
        passes(&mut cands, 2.0 * START_END_TOL_M, &mut groups);
        let best = groups
            .iter()
            .copied()
            .min_by(|a, b| (a.1 - prev).abs().total_cmp(&(b.1 - prev).abs()));
        if let Some((_, dd)) = best {
            prev = dd;
        }
        proj.push(best);
    }
    let inside = |p: &Option<(f64, f64)>| p.is_some_and(|(dist, _)| dist <= CORRIDOR_M);
    let (mut total, mut covered) = (0.0, 0.0);
    for i in 1..run.len() {
        let len = run[i].d - run[i - 1].d;
        total += len;
        let k = u8::from(inside(&proj[i - 1])) + u8::from(inside(&proj[i]));
        covered += len * f64::from(k) / 2.0;
    }
    let coverage = if total > 0.0 { covered / total } else { 0.0 };
    let start = proj.first().copied().flatten().map_or(start_d, |p| p.1);
    let end = proj.last().copied().flatten().map_or(start, |p| p.1);
    Match {
        proj,
        coverage,
        reversed: end < start,
        start_d: start,
        end_d: end,
    }
}

/// Whether the run matches the track, and how (module doc).
pub fn match_track(run: &[Crumb], track: &RefTrack) -> Option<Match> {
    if run.len() < 2 || track.x.len() < 2 {
        return None;
    }
    let first = run[0];
    let mut cands = Vec::new();
    track.candidates(first.x, first.y, START_END_TOL_M, &mut cands);
    if cands.is_empty() {
        return None;
    }
    // Distinct places near the start: one per pass of the track.
    let mut starts = Vec::new();
    passes(&mut cands, 2.0 * START_END_TOL_M, &mut starts);
    let mut best: Option<Match> = None;
    for &(_, dd) in &starts {
        let m = align(run, track, dd);
        let better = match &best {
            None => true,
            Some(b) => {
                m.coverage > b.coverage + 1e-9
                    || ((m.coverage - b.coverage).abs() <= 1e-9 && b.reversed && !m.reversed)
            }
        };
        if better {
            best = Some(m);
        }
    }
    let m = best?;
    let ends_on_track =
        m.proj.first().is_some_and(Option::is_some) && m.proj.last().is_some_and(Option::is_some);
    (ends_on_track && m.coverage >= MIN_COVERAGE && (m.end_d - m.start_d).abs() >= MIN_COMMON_M)
        .then_some(m)
}

/// One sample of the superimposed profiles, against the distance along the
/// run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfilePoint {
    /// Distance along the run since its start, m.
    pub s: f64,
    pub run_h: f64,
    pub track_h: f64,
    /// s/km over [`PACE_WINDOW_M`].
    pub run_pace: Option<f64>,
    pub track_pace: Option<f64>,
}

/// The comparison view's numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub reversed: bool,
    pub coverage: f64,
    /// Length of the run and of the track over the common section, m.
    pub run_m: f64,
    pub track_m: f64,
    /// Run: moving time; track: elapsed time from its timestamps, s.
    pub run_time_s: f64,
    pub track_time_s: Option<f64>,
    /// Run − track, s (positive: the run was slower).
    pub gap_s: Option<f64>,
    pub run_ascent_m: f64,
    pub track_ascent_m: f64,
    pub run_pace_s_per_km: Option<f64>,
    pub track_pace_s_per_km: Option<f64>,
    pub timed: bool,
    pub profile: Vec<ProfilePoint>,
}

/// Matches then compares; `None` when the run does not match the track.
pub fn compare(run: &[Crumb], track: &RefTrack) -> Option<Comparison> {
    let m = match_track(run, track)?;
    Some(comparison(run, track, &m))
}

/// The statistics of a match.
pub fn comparison(run: &[Crumb], track: &RefTrack, m: &Match) -> Comparison {
    let first = run[0];
    let last = run[run.len() - 1];
    let run_m = last.d - first.d;
    let run_time_s = last.t - first.t;
    let track_m = (m.end_d - m.start_d).abs();
    let track_time_s = match (track.time_at(m.start_d), track.time_at(m.end_d)) {
        (Some(a), Some(b)) => Some((b - a).abs()),
        _ => None,
    };
    let pace = |t: f64, d: f64| (d > 0.0 && t > 0.0).then(|| t / d * 1_000.0);
    // Run D+ on its crumbs; track D+ on its points of the section, in the
    // run's direction of travel.
    let run_h: Vec<f64> = run.iter().map(|c| c.h).collect();
    let run_ascent_m = elevation_gain(&run_h, ELEVATION_THRESHOLD_M).0;
    let (lo, hi) = (m.start_d.min(m.end_d), m.start_d.max(m.end_d));
    let mut section = vec![track.height_at(lo)];
    section.extend(
        track
            .d
            .iter()
            .zip(&track.h)
            .filter(|(dd, _)| **dd > lo && **dd < hi)
            .map(|(_, h)| *h),
    );
    section.push(track.height_at(hi));
    if m.reversed {
        section.reverse();
    }
    let track_ascent_m = elevation_gain(&section, ELEVATION_THRESHOLD_M).0;
    // Run distance → track distance, through the aligned crumbs.
    let (ks, kd): (Vec<f64>, Vec<f64>) = run
        .iter()
        .zip(&m.proj)
        .filter_map(|(c, p)| p.map(|(_, dd)| (c.d - first.d, dd)))
        .unzip();
    let rs: Vec<f64> = run.iter().map(|c| c.d - first.d).collect();
    let rt: Vec<f64> = run.iter().map(|c| c.t).collect();
    let n = PROFILE_SAMPLES
        .min((run_m / 5.0).ceil() as usize + 1)
        .max(2);
    let half = PACE_WINDOW_M.min(run_m) / 2.0;
    let profile = (0..n)
        .map(|k| {
            let s = run_m * k as f64 / (n - 1) as f64;
            let td = interp(&ks, &kd, s);
            let (a, b) = ((s - half).max(0.0), (s + half).min(run_m));
            let run_pace = pace(interp(&rs, &rt, b) - interp(&rs, &rt, a), b - a);
            let (da, db) = (interp(&ks, &kd, a), interp(&ks, &kd, b));
            let track_pace = match (track.time_at(da), track.time_at(db)) {
                (Some(ta), Some(tb)) => pace((tb - ta).abs(), (db - da).abs()),
                _ => None,
            };
            ProfilePoint {
                s,
                run_h: interp(&rs, &run_h, s),
                track_h: track.height_at(td),
                run_pace,
                track_pace,
            }
        })
        .collect();
    Comparison {
        reversed: m.reversed,
        coverage: m.coverage,
        run_m,
        track_m,
        run_time_s,
        track_time_s,
        gap_s: track_time_s.map(|t| run_time_s - t),
        run_ascent_m,
        track_ascent_m,
        run_pace_s_per_km: pace(run_time_s, run_m),
        track_pace_s_per_km: track_time_s.and_then(|t| pace(t, track_m)),
        timed: track.timed(),
        profile,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight track east, 1 km, climbing 100 m, one point every 10 m,
    /// walked at 2 m/s.
    fn track(timed: bool) -> RefTrack {
        let pts: Vec<[f64; 3]> = (0..=100)
            .map(|k| [k as f64 * 10.0, 0.0, 1_000.0 + k as f64])
            .collect();
        let times: Vec<f64> = (0..=100).map(|k| 1.7e9 + k as f64 * 5.0).collect();
        RefTrack::from_points(&pts, timed.then_some(times.as_slice()))
    }

    /// A run along `y = offset` from `x0` to `x1`, at `v` m/s.
    fn run(x0: f64, x1: f64, offset: f64, v: f64) -> Vec<Crumb> {
        let n = ((x1 - x0).abs() / 10.0).round() as usize;
        (0..=n)
            .map(|k| {
                let d = k as f64 * 10.0;
                let x = x0 + (x1 - x0).signum() * d;
                Crumb {
                    x,
                    y: offset,
                    h: 1_000.0 + x / 10.0,
                    d,
                    t: d / v,
                }
            })
            .collect()
    }

    #[test]
    fn same_segment_matches_and_compares() {
        let t = track(true);
        let r = run(0.0, 400.0, 5.0, 2.5);
        let c = compare(&r, &t).expect("match");
        assert!(!c.reversed);
        assert!((c.coverage - 1.0).abs() < 1e-9);
        assert!((c.run_m - 400.0).abs() < 1e-9);
        assert!((c.track_m - 400.0).abs() < 1e-6);
        assert!((c.run_time_s - 160.0).abs() < 1e-9);
        assert!((c.track_time_s.unwrap() - 200.0).abs() < 1e-6);
        assert!(
            (c.gap_s.unwrap() + 40.0).abs() < 1e-6,
            "the run is 40 s faster"
        );
        assert!((c.run_pace_s_per_km.unwrap() - 400.0).abs() < 1e-6);
        assert!((c.track_pace_s_per_km.unwrap() - 500.0).abs() < 1e-6);
        assert!((c.run_ascent_m - 40.0).abs() < 1e-6, "{}", c.run_ascent_m);
        assert!(
            (c.track_ascent_m - 40.0).abs() < 1e-6,
            "{}",
            c.track_ascent_m
        );
        assert!(c.timed);
        assert!(c.profile.len() >= 2 && c.profile.len() <= PROFILE_SAMPLES);
        let mid = c.profile[c.profile.len() / 2];
        assert!((mid.run_h - mid.track_h).abs() < 1.0);
        assert!((mid.run_pace.unwrap() - 400.0).abs() < 1e-6);
        assert!((mid.track_pace.unwrap() - 500.0).abs() < 1e-6);
    }

    #[test]
    fn a_section_in_the_middle_matches() {
        let c = compare(&run(300.0, 700.0, -10.0, 2.0), &track(true)).expect("match");
        assert!((c.track_time_s.unwrap() - 200.0).abs() < 1e-6);
        assert!(c.gap_s.unwrap().abs() < 1e-6);
    }

    #[test]
    fn reversed_direction_matches() {
        let t = track(true);
        let c = compare(&run(800.0, 200.0, 0.0, 2.0), &t).expect("reversed match");
        assert!(c.reversed);
        assert!((c.track_m - 600.0).abs() < 1e-6);
        assert!((c.track_time_s.unwrap() - 300.0).abs() < 1e-6);
        // Downhill: no D+ for either.
        assert_eq!(c.run_ascent_m, 0.0);
        assert_eq!(c.track_ascent_m, 0.0);
    }

    #[test]
    fn start_or_end_off_the_track_is_rejected() {
        let t = track(true);
        // Starts 80 m north of the track.
        let mut r = run(0.0, 400.0, 0.0, 2.0);
        r[0].y = 80.0;
        assert!(match_track(&r, &t).is_none());
        // Ends past the end of the track by 200 m.
        assert!(match_track(&run(600.0, 1_200.0, 0.0, 2.0), &t).is_none());
        // Parallel 40 m away: outside both tolerances.
        assert!(match_track(&run(0.0, 400.0, 40.0, 2.0), &t).is_none());
        // Too short a common section.
        assert!(match_track(&run(0.0, 20.0, 0.0, 2.0), &t).is_none());
    }

    #[test]
    fn under_80_percent_overlap_is_rejected() {
        let t = track(true);
        // Start and end on the track, but a 120 m detour away from it in
        // a 400 m run: 70 % inside the corridor.
        let mut r = run(0.0, 400.0, 0.0, 2.0);
        for c in r.iter_mut().filter(|c| c.x > 100.0 && c.x < 230.0) {
            c.y = 60.0;
        }
        let m = align(&r, &t, 0.0);
        assert!(m.coverage < MIN_COVERAGE, "{}", m.coverage);
        assert!(match_track(&r, &t).is_none());
        // A shorter detour (40 m) stays above 80 %.
        let mut r = run(0.0, 400.0, 0.0, 2.0);
        for c in r.iter_mut().filter(|c| c.x > 100.0 && c.x < 150.0) {
            c.y = 60.0;
        }
        let m = match_track(&r, &t).expect("match");
        assert!(m.coverage >= MIN_COVERAGE && m.coverage < 1.0);
    }

    #[test]
    fn track_without_timestamps_gives_altitude_only() {
        let c = compare(&run(0.0, 400.0, 0.0, 2.0), &track(false)).expect("match");
        assert!(!c.timed);
        assert!(c.track_time_s.is_none() && c.gap_s.is_none());
        assert!(c.track_pace_s_per_km.is_none());
        assert!(c.run_pace_s_per_km.is_some());
        assert!(c.profile.iter().all(|p| p.track_pace.is_none()));
        assert!((c.track_ascent_m - 40.0).abs() < 1e-6);
    }

    /// Out and back on the same path: the run on the outward leg aligns
    /// forward with the outward times.
    #[test]
    fn out_and_back_prefers_the_forward_leg() {
        let mut pts: Vec<[f64; 3]> = (0..=50).map(|k| [k as f64 * 10.0, 0.0, 0.0]).collect();
        pts.extend((0..50).rev().map(|k| [k as f64 * 10.0, 0.0, 0.0]));
        let times: Vec<f64> = (0..pts.len()).map(|k| k as f64 * 4.0).collect();
        let t = RefTrack::from_points(&pts, Some(&times));
        let m = match_track(&run(0.0, 300.0, 0.0, 2.0), &t).expect("match");
        assert!(!m.reversed);
        assert!(m.start_d < 1.0 && (m.end_d - 300.0).abs() < 1.0);
    }

    #[test]
    fn from_parts_interpolates_times_by_distance() {
        let draped: Vec<DrapedPoint> = (0..=20)
            .map(|k| DrapedPoint {
                x: k as f64 * 5.0,
                y: 0.0,
                h: 500.0,
                d: k as f64 * 5.0,
            })
            .collect();
        let times = PartTimes {
            d: vec![0.0, 50.0, 100.0],
            t: vec![Some(100.0), Some(150.0), Some(300.0)],
        };
        let t = RefTrack::from_parts(std::slice::from_ref(&draped), &[times]);
        assert!(t.timed());
        assert!((t.time_at(25.0).unwrap() - 25.0).abs() < 1e-9);
        assert!((t.time_at(75.0).unwrap() - 125.0).abs() < 1e-9);
        assert!((t.length() - 100.0).abs() < 1e-9);
        let untimed = PartTimes {
            d: vec![0.0, 100.0],
            t: vec![None, None],
        };
        assert!(!RefTrack::from_parts(&[draped], &[untimed]).timed());
    }
}
