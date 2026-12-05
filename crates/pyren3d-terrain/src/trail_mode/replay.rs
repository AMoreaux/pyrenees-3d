//! Rejeu: the timeline of a track and its playback.
//!
//! The runner follows the US-11 draped polyline (`DrapedTrack`), resampled
//! every metre and interpolated with Catmull-Rom, so it stays on the ribbon
//! and its feet at the ribbon's ground height. Time comes from the stored
//! points' timestamps when the track is « horodatée » (at least half of its
//! points carry an increasing time; the others are interpolated by
//! distance), else from Tobler × 2 along the track slope (decision 24).
//!
//! Distances are the US-11 ones (`DrapedPoint::d`, horizontal, gaps between
//! parts not counted) and the cumulative D+ replays `elevation_gain` on the
//! same smoothed heights, so the totals at the end equal the track card.

use super::spec::*;
use super::speed::{estimated_track_speed, wrap_deg};
use crate::track::{median_filter, DrapedPoint, ELEVATION_THRESHOLD_M, MEDIAN_WINDOW};

/// Whether a list of point times makes a « horodatée » track: at least half
/// of the points have a time, and those times increase.
pub fn is_timestamped(times: &[Option<f64>]) -> bool {
    let known: Vec<f64> = times.iter().flatten().copied().collect();
    if times.is_empty() || (known.len() as f64) < TIMESTAMPED_SHARE * times.len() as f64 {
        return false;
    }
    known.len() >= 2 && known.windows(2).all(|w| w[1] >= w[0]) && known.last() > known.first()
}

/// Times for every point: known ones kept, missing ones interpolated by
/// distance between their timed neighbours, and extrapolated at the mean
/// speed before the first and after the last timed point.
pub fn fill_times(d: &[f64], times: &[Option<f64>]) -> Vec<f64> {
    let timed: Vec<usize> = (0..times.len()).filter(|&i| times[i].is_some()).collect();
    let (Some(&first), Some(&last)) = (timed.first(), timed.last()) else {
        return vec![0.0; d.len()];
    };
    let t = |i: usize| times[i].unwrap_or(0.0);
    let span_d = d[last] - d[first];
    let span_t = t(last) - t(first);
    let mean = if span_t > 0.0 && span_d > 0.0 {
        span_d / span_t
    } else {
        f64::INFINITY
    };
    let mut out = vec![0.0; d.len()];
    for i in 0..d.len() {
        out[i] = if let Some(v) = times[i] {
            v
        } else if i < first {
            t(first) - (d[first] - d[i]) / mean
        } else if i > last {
            t(last) + (d[i] - d[last]) / mean
        } else {
            let k = timed.partition_point(|&j| j < i);
            let (a, b) = (timed[k - 1], timed[k]);
            let run = d[b] - d[a];
            let u = if run > 0.0 { (d[i] - d[a]) / run } else { 0.0 };
            t(a) + (t(b) - t(a)) * u
        };
    }
    out
}

/// One metre-spaced sample of the draped line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSample {
    pub x: f64,
    pub y: f64,
    pub h: f64,
    pub d: f64,
}

/// Resamples a draped part every `step` metres of horizontal distance (the
/// last point is kept). Heights and positions are linear between the
/// draped points, so the samples lie on the drawn ribbon.
pub fn resample(part: &[DrapedPoint], step: f64) -> Vec<PathSample> {
    let Some(first) = part.first() else {
        return Vec::new();
    };
    let to = |p: &DrapedPoint| PathSample {
        x: p.x,
        y: p.y,
        h: f64::from(p.h),
        d: p.d,
    };
    let mut out = vec![to(first)];
    let mut next = first.d + step;
    for pair in part.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        while next < b.d - 1e-9 {
            let u = if b.d > a.d {
                (next - a.d) / (b.d - a.d)
            } else {
                0.0
            };
            out.push(PathSample {
                x: a.x + (b.x - a.x) * u,
                y: a.y + (b.y - a.y) * u,
                h: f64::from(a.h) + f64::from(b.h - a.h) * u,
                d: next,
            });
            next += step;
        }
    }
    let last = to(part.last().expect("non-empty"));
    if out.len() == 1 || (out.last().expect("sample").d - last.d).abs() > 1e-9 {
        out.push(last);
    }
    out
}

/// Catmull-Rom between `p1` and `p2` (uniform parameter).
pub fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, u: f64) -> f64 {
    let u2 = u * u;
    let u3 = u2 * u;
    0.5 * (2.0 * p1
        + (-p0 + p2) * u
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * u3)
}

/// Position on resampled samples at distance `d` (Catmull-Rom).
pub fn path_at(samples: &[PathSample], d: f64) -> Option<PathSample> {
    let first = samples.first()?;
    let last = samples.last()?;
    if samples.len() == 1 || d <= first.d {
        return Some(*first);
    }
    if d >= last.d {
        return Some(*last);
    }
    let i = samples.partition_point(|s| s.d <= d).saturating_sub(1);
    let i = i.min(samples.len() - 2);
    let (a, b) = (samples[i], samples[i + 1]);
    let u = if b.d > a.d {
        (d - a.d) / (b.d - a.d)
    } else {
        0.0
    };
    let p0 = samples[i.saturating_sub(1)];
    let p3 = samples[(i + 2).min(samples.len() - 1)];
    Some(PathSample {
        x: catmull_rom(p0.x, a.x, b.x, p3.x, u),
        y: catmull_rom(p0.y, a.y, b.y, p3.y, u),
        h: catmull_rom(p0.h, a.h, b.h, p3.h, u),
        d,
    })
}

/// A recorded stop, track seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub t0: f64,
    pub t1: f64,
}

impl Stop {
    pub fn duration(&self) -> f64 {
        self.t1 - self.t0
    }
}

/// A GPS gap: two points more than 500 m or 10 min apart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    pub t0: f64,
    pub t1: f64,
    pub metres: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    t: f64,
    d: f64,
    part: usize,
}

/// Everything the playback needs, built once per track.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub timed: bool,
    /// Metre samples per part.
    pub parts: Vec<Vec<PathSample>>,
    keys: Vec<Key>,
    pub stops: Vec<Stop>,
    pub gaps: Vec<Gap>,
    /// Draped distance → cumulative D+ (US-11 rule), per draped point.
    ascent: Vec<(f64, f64)>,
    /// Real start time of the track (Unix seconds), when timed.
    pub start_unix_s: Option<f64>,
    pub distance_m: f64,
}

/// Input of [`Timeline::build`]: per part, the stored points' distance
/// along the draped track (same origin as `DrapedPoint::d`) and time.
pub struct PartTimes {
    pub d: Vec<f64>,
    pub t: Vec<Option<f64>>,
}

/// Distances of polyline vertices, starting at `d0`.
pub fn cumulative(points: &[(f64, f64)], d0: f64) -> Vec<f64> {
    let mut d = d0;
    let mut out = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            let q = points[i - 1];
            d += (p.0 - q.0).hypot(p.1 - q.1);
        }
        out.push(d);
    }
    out
}

impl Timeline {
    /// `draped` are the US-11 parts; `times` the stored points per part
    /// (same number of parts). An empty or mismatched `times` gives the
    /// estimated pace.
    pub fn build(draped: &[Vec<DrapedPoint>], times: &[PartTimes]) -> Self {
        let parts: Vec<Vec<PathSample>> = draped
            .iter()
            .filter(|p| !p.is_empty())
            .map(|p| resample(p, RESAMPLE_M))
            .collect();
        let all: Vec<Option<f64>> = times.iter().flat_map(|p| p.t.iter().copied()).collect();
        let timed = times.len() == parts.len() && is_timestamped(&all);
        let mut keys = Vec::new();
        let mut start_unix_s = None;
        if timed {
            let flat_d: Vec<f64> = times.iter().flat_map(|p| p.d.iter().copied()).collect();
            // Interpolate across parts by distance: parts share the d axis.
            let filled = fill_times(&flat_d, &all);
            let t0 = filled.first().copied().unwrap_or(0.0);
            start_unix_s = Some(t0);
            let mut k = 0;
            let mut last_t = 0.0f64;
            for (part, p) in times.iter().enumerate() {
                for &d in &p.d {
                    let t = (filled[k] - t0).max(last_t);
                    last_t = t;
                    keys.push(Key { t, d, part });
                    k += 1;
                }
            }
        } else {
            let mut t = 0.0;
            for (part, samples) in parts.iter().enumerate() {
                for (i, s) in samples.iter().enumerate() {
                    if i > 0 {
                        let run = s.d - samples[i - 1].d;
                        let slope = slope_on(samples, s.d - run * 0.5);
                        t += run / estimated_track_speed(slope);
                    }
                    keys.push(Key { t, d: s.d, part });
                }
            }
        }
        let mut stops = Vec::new();
        let mut gaps = Vec::new();
        if timed {
            let mut moving: Vec<f64> = keys
                .windows(2)
                .filter(|w| w[0].part == w[1].part && w[1].t > w[0].t)
                .map(|w| (w[1].d - w[0].d).abs() / (w[1].t - w[0].t))
                .filter(|&v| v >= STOP_SPEED_MPS)
                .collect();
            moving.sort_by(f64::total_cmp);
            let median = moving.get(moving.len() / 2).copied().unwrap_or(1.0);
            let mut slow_from: Option<f64> = None;
            let close = |from: Option<f64>, to: f64, stops: &mut Vec<Stop>| {
                if let Some(t0) = from {
                    if to - t0 > STOP_MIN_S {
                        stops.push(Stop { t0, t1: to });
                    }
                }
            };
            for pair in keys.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let dt = b.t - a.t;
                let dd = (b.d - a.d).abs();
                if a.part != b.part || dt <= 0.0 {
                    close(slow_from.take(), a.t, &mut stops);
                    continue;
                }
                if dd / dt < STOP_SPEED_MPS {
                    slow_from.get_or_insert(a.t);
                    continue;
                }
                close(slow_from.take(), a.t, &mut stops);
                let v = dd / dt;
                let odd = v > median * GAP_SPEED_RATIO || v < median / GAP_SPEED_RATIO;
                if (dd > GAP_M || dt > GAP_S) && odd {
                    gaps.push(Gap {
                        t0: a.t,
                        t1: b.t,
                        metres: dd,
                    });
                }
            }
            if let Some(last) = keys.last() {
                close(slow_from.take(), last.t, &mut stops);
            }
        }
        let mut ascent = Vec::new();
        let mut base = 0.0;
        for part in draped {
            let heights: Vec<f64> = part.iter().map(|p| f64::from(p.h)).collect();
            let smooth = median_filter(&heights, MEDIAN_WINDOW);
            let prefix = prefix_ascent(&smooth, ELEVATION_THRESHOLD_M);
            for (p, up) in part.iter().zip(&prefix) {
                ascent.push((p.d, base + up));
            }
            base += prefix.last().copied().unwrap_or(0.0);
        }
        let distance_m = draped
            .iter()
            .filter_map(|p| p.last())
            .map(|p| p.d)
            .fold(0.0, f64::max);
        Timeline {
            timed,
            parts,
            keys,
            stops,
            gaps,
            ascent,
            start_unix_s,
            distance_m,
        }
    }

    /// After a re-drape of the track (US-23): `draped` are the points of
    /// timeline part `part`, whose heights changed over the point indices
    /// `changed`. The metre samples that depend on them (from the point
    /// before the range to the point after) take their height again,
    /// interpolated as [`resample`] does. Positions, distances, timing keys, stops and the
    /// cumulative D+ are left as built, so the playhead, the direction and the
    /// speed of the playback are untouched and the D+ still ends on the track
    /// card's figure. Returns the number of samples refreshed.
    pub fn refresh_heights(
        &mut self,
        part: usize,
        draped: &[DrapedPoint],
        changed: std::ops::RangeInclusive<usize>,
    ) -> usize {
        let Some(samples) = self.parts.get_mut(part) else {
            return 0;
        };
        let (Some(first), Some(last)) = (draped.first(), draped.last()) else {
            return 0;
        };
        let lo = changed.start().saturating_sub(1).min(draped.len() - 1);
        let hi = (changed.end() + 1).min(draped.len() - 1);
        let (d0, d1) = (draped[lo].d, draped[hi].d);
        let mut count = 0;
        for s in samples.iter_mut().filter(|s| s.d >= d0 && s.d <= d1) {
            let j = draped.partition_point(|p| p.d <= s.d + 1e-9).max(1);
            s.h = if (s.d - first.d).abs() <= 1e-9 {
                f64::from(first.h)
            } else if j >= draped.len() {
                f64::from(last.h)
            } else {
                let (a, b) = (draped[j - 1], draped[j]);
                let u = if b.d > a.d {
                    (s.d - a.d) / (b.d - a.d)
                } else {
                    0.0
                };
                f64::from(a.h) + f64::from(b.h - a.h) * u
            };
            count += 1;
        }
        count
    }

    /// Track duration, seconds (recorded, or estimated).
    pub fn duration(&self) -> f64 {
        self.keys.last().map_or(0.0, |k| k.t)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.len() < 2 || self.parts.is_empty()
    }

    /// Index of the key segment holding `t` (keys[i].t <= t <= keys[i+1].t).
    fn segment(&self, t: f64) -> usize {
        let i = self.keys.partition_point(|k| k.t <= t).saturating_sub(1);
        i.min(self.keys.len().saturating_sub(2))
    }

    /// Where the runner is at track time `t`: part and distance. Between two
    /// parts (outside the covered area) it waits at the start of the next.
    pub fn locate(&self, t: f64) -> (usize, f64) {
        if self.keys.is_empty() {
            return (0, 0.0);
        }
        if self.keys.len() == 1 {
            return (self.keys[0].part, self.keys[0].d);
        }
        let i = self.segment(t.clamp(0.0, self.duration()));
        let (a, b) = (self.keys[i], self.keys[i + 1]);
        if a.part != b.part {
            return if t >= b.t {
                (b.part, b.d)
            } else {
                (a.part, a.d)
            };
        }
        let u = if b.t > a.t {
            ((t - a.t) / (b.t - a.t)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (a.part, a.d + (b.d - a.d) * u)
    }

    /// Recorded ground speed at `t`, m/s (0 in a stop).
    pub fn speed_at(&self, t: f64) -> f64 {
        if self.keys.len() < 2 || self.stop_at(t).is_some() {
            return 0.0;
        }
        let i = self.segment(t);
        let (a, b) = (self.keys[i], self.keys[i + 1]);
        if a.part != b.part || b.t <= a.t {
            return 0.0;
        }
        (b.d - a.d).abs() / (b.t - a.t)
    }

    /// The stop holding `t`.
    pub fn stop_at(&self, t: f64) -> Option<Stop> {
        self.stops.iter().copied().find(|s| t >= s.t0 && t < s.t1)
    }

    /// The part change (« Hors de la zone couverte ») between `from` and `to`.
    pub fn part_change(&self, from: f64, to: f64) -> bool {
        self.locate(from).0 != self.locate(to).0
    }

    /// Point at `t`.
    pub fn point(&self, t: f64) -> PathSample {
        let (part, d) = self.locate(t);
        self.parts
            .get(part)
            .and_then(|samples| path_at(samples, d))
            .unwrap_or(PathSample {
                x: 0.0,
                y: 0.0,
                h: 0.0,
                d,
            })
    }

    /// Heading smoothed over 3 s of track: from the point 1.5 s before to the
    /// one 1.5 s after. `previous` is kept while the runner stands still.
    pub fn heading_at(&self, t: f64, previous: f64) -> f64 {
        let half = HEADING_SMOOTH_S * 0.5;
        let (part, _) = self.locate(t);
        let a = self.point_in_part(t - half, part);
        let b = self.point_in_part(t + half, part);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        if dx.hypot(dy) < 0.2 {
            return previous;
        }
        wrap_deg(dx.atan2(dy).to_degrees())
    }

    fn point_in_part(&self, t: f64, part: usize) -> PathSample {
        let (p, d) = self.locate(t);
        let samples = &self.parts[part.min(self.parts.len() - 1)];
        let d = if p == part {
            d
        } else if p < part {
            samples.first().map_or(d, |s| s.d)
        } else {
            samples.last().map_or(d, |s| s.d)
        };
        path_at(samples, d).unwrap_or(self.point(t))
    }

    /// Signed slope of the track at `t`, degrees, over ±10 m.
    pub fn slope_deg(&self, t: f64) -> f64 {
        let (part, d) = self.locate(t);
        self.parts
            .get(part)
            .map_or(0.0, |s| slope_on(s, d).atan().to_degrees())
    }

    /// Cumulative D+ at draped distance `d`, metres.
    pub fn ascent_at(&self, d: f64) -> f64 {
        let i = self.ascent.partition_point(|(pd, _)| *pd <= d);
        if i == 0 {
            0.0
        } else {
            self.ascent[i - 1].1
        }
    }

    /// Track time at which the runner reaches distance `d` (first passage).
    pub fn time_at_distance(&self, d: f64) -> f64 {
        for pair in self.keys.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a.part == b.part && d >= a.d && d <= b.d {
                let u = if b.d > a.d {
                    (d - a.d) / (b.d - a.d)
                } else {
                    0.0
                };
                return a.t + (b.t - a.t) * u;
            }
        }
        if d <= self.keys.first().map_or(0.0, |k| k.d) {
            0.0
        } else {
            self.duration()
        }
    }

    /// Pace over the last 30 s of track, seconds per kilometre.
    pub fn pace_s_per_km(&self, t: f64) -> Option<f64> {
        let from = (t - PACE_WINDOW_S).max(0.0);
        let window = t - from;
        if window < 1.0 {
            return None;
        }
        let run = self.locate(t).1 - self.locate(from).1;
        (run > 1.0).then(|| window / run * 1_000.0)
    }
}

/// Slope `tan` of resampled samples at `d`, over ±10 m.
fn slope_on(samples: &[PathSample], d: f64) -> f64 {
    let (Some(a), Some(b)) = (
        path_at(samples, d - TRACK_SLOPE_PROBE_M),
        path_at(samples, d + TRACK_SLOPE_PROBE_M),
    ) else {
        return 0.0;
    };
    let run = b.d - a.d;
    if run > 0.5 {
        (b.h - a.h) / run
    } else {
        0.0
    }
}

/// D+ of every prefix of `heights` under the US-11 hysteresis rule: the
/// value at `i` equals `elevation_gain(&heights[..=i]).0`.
pub fn prefix_ascent(heights: &[f64], threshold_m: f64) -> Vec<f64> {
    #[derive(Clone, Copy, PartialEq)]
    enum Trend {
        Flat,
        Up,
        Down,
    }
    let Some(&first) = heights.first() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(heights.len());
    let mut up = 0.0;
    let mut extreme = first;
    let mut candidate = first;
    let mut trend = Trend::Flat;
    out.push(0.0);
    for &h in &heights[1..] {
        match trend {
            Trend::Flat => {
                if h - extreme > threshold_m {
                    trend = Trend::Up;
                    candidate = h;
                } else if extreme - h > threshold_m {
                    trend = Trend::Down;
                    candidate = h;
                }
            }
            Trend::Up => {
                if h > candidate {
                    candidate = h;
                } else if candidate - h > threshold_m {
                    up += candidate - extreme;
                    extreme = candidate;
                    candidate = h;
                    trend = Trend::Down;
                }
            }
            Trend::Down => {
                if h < candidate {
                    candidate = h;
                } else if h - candidate > threshold_m {
                    extreme = candidate;
                    candidate = h;
                    trend = Trend::Up;
                }
            }
        }
        out.push(if trend == Trend::Up {
            up + candidate - extreme
        } else {
            up
        });
    }
    out
}

/// What happened during a frame of playback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReplayEvent {
    /// A stop is compressed: its real duration, seconds.
    StopCompressed(f64),
    /// A GPS gap starts: its length, metres.
    Gap(f64),
    /// The runner jumped to the next part (outside the covered area).
    OutsideSkipped,
    /// End of the track: paused, « Arrivée ».
    Arrived,
}

/// Playback state: playhead, multiplier, play / pause, end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playback {
    /// Track seconds since the start.
    pub t: f64,
    pub playing: bool,
    pub multiplier_index: usize,
    pub ended: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            t: 0.0,
            playing: false,
            multiplier_index: DEFAULT_MULTIPLIER_INDEX,
            ended: false,
        }
    }
}

/// Multiplier one step down (J) or up (K), without wrapping.
pub fn step_multiplier(index: usize, up: bool) -> usize {
    if up {
        (index + 1).min(MULTIPLIERS.len() - 1)
    } else {
        index.saturating_sub(1)
    }
}

impl Playback {
    pub fn multiplier(&self) -> f64 {
        MULTIPLIERS[self.multiplier_index.min(MULTIPLIERS.len() - 1)]
    }

    /// Space / ▶ / ❚❚. At the end, ▶ (« ↺ Rejouer ») starts over.
    pub fn toggle(&mut self) {
        if self.ended {
            self.t = 0.0;
            self.ended = false;
            self.playing = true;
        } else {
            self.playing = !self.playing;
        }
    }

    pub fn seek(&mut self, timeline: &Timeline, t: f64) {
        self.t = t.clamp(0.0, timeline.duration());
        self.ended = false;
    }

    /// ← / →: 1 % of the duration.
    pub fn step(&mut self, timeline: &Timeline, forward: bool) {
        let delta = timeline.duration() * SEEK_STEP_SHARE;
        let t = if forward {
            self.t + delta
        } else {
            self.t - delta
        };
        self.seek(timeline, t);
    }

    /// Track seconds per wall second at `t`: the multiplier, or a stop
    /// played in 2 s from 2× on (never slower than the multiplier).
    pub fn rate(&self, timeline: &Timeline) -> f64 {
        let m = self.multiplier();
        match timeline.stop_at(self.t) {
            Some(stop) if m >= STOP_COMPRESS_FROM => (stop.duration() / STOP_COMPRESSED_S).max(m),
            _ => m,
        }
    }

    /// Advances by `dt` wall seconds and reports what happened.
    pub fn advance(&mut self, timeline: &Timeline, dt: f64) -> Vec<ReplayEvent> {
        let mut events = Vec::new();
        if !self.playing || self.ended || dt <= 0.0 {
            return events;
        }
        let from = self.t;
        let mut remaining = dt;
        // Up to a few rate changes per frame (into or out of a stop).
        for _ in 0..4 {
            if remaining <= 0.0 {
                break;
            }
            let rate = self.rate(timeline);
            let boundary = timeline
                .stops
                .iter()
                .flat_map(|s| [s.t0, s.t1])
                .filter(|&b| b > self.t + 1e-9)
                .fold(f64::INFINITY, f64::min);
            let reach = self.t + rate * remaining;
            if reach > boundary {
                remaining -= (boundary - self.t) / rate;
                self.t = boundary;
            } else {
                self.t = reach;
                remaining = 0.0;
            }
        }
        let m = self.multiplier();
        for stop in &timeline.stops {
            if m >= STOP_COMPRESS_FROM && stop.t0 >= from && stop.t0 < self.t {
                events.push(ReplayEvent::StopCompressed(stop.duration()));
            }
        }
        for gap in &timeline.gaps {
            if gap.t0 >= from && gap.t0 < self.t {
                events.push(ReplayEvent::Gap(gap.metres));
            }
        }
        if timeline.part_change(from, self.t.min(timeline.duration())) {
            events.push(ReplayEvent::OutsideSkipped);
        }
        if self.t >= timeline.duration() {
            self.t = timeline.duration();
            self.playing = false;
            self.ended = true;
            events.push(ReplayEvent::Arrived);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{drape_track, elevation_gain};

    /// A straight track north, `n` points 10 m apart, climbing 1 m each.
    fn line(n: usize, from: f64) -> Vec<(f64, f64)> {
        (0..n).map(|i| (0.0, from + i as f64 * 10.0)).collect()
    }

    fn sample(_x: f64, y: f64) -> Option<f32> {
        Some((2_000.0 + y * 0.1) as f32)
    }

    fn build(parts: &[Vec<(f64, f64)>], times: &[Vec<Option<f64>>]) -> Timeline {
        let draped = drape_track(parts, sample, 0.0);
        let pt: Vec<PartTimes> = parts
            .iter()
            .zip(&draped.parts)
            .zip(times)
            .map(|((p, dp), t)| PartTimes {
                d: cumulative(p, dp[0].d),
                t: t.clone(),
            })
            .collect();
        Timeline::build(&draped.parts, &pt)
    }

    #[test]
    fn timestamp_detection() {
        assert!(is_timestamped(&[Some(0.0), None, Some(10.0)]));
        assert!(is_timestamped(&[Some(0.0), None, None, Some(10.0)]));
        assert!(!is_timestamped(&[Some(0.0), None, None, None, Some(1.0)]));
        assert!(!is_timestamped(&[Some(10.0), Some(5.0), Some(20.0)]));
        assert!(!is_timestamped(&[Some(3.0), Some(3.0)]));
        assert!(!is_timestamped(&[None, None]));
        assert!(!is_timestamped(&[]));
    }

    #[test]
    fn missing_times_are_interpolated_by_distance() {
        let d = [0.0, 10.0, 40.0, 50.0, 60.0];
        let t = fill_times(&d, &[None, Some(100.0), None, Some(140.0), None]);
        assert!((t[2] - 130.0).abs() < 1e-9);
        // Mean speed 1 m/s outside the timed span.
        assert!((t[0] - 90.0).abs() < 1e-9);
        assert!((t[4] - 150.0).abs() < 1e-9);
    }

    #[test]
    fn timed_track_plays_its_recorded_duration() {
        // 1 000 m in 1 000 s at 1 m/s.
        let parts = vec![line(101, 0.0)];
        let times = vec![(0..101).map(|i| Some(1_000.0 + i as f64 * 10.0)).collect()];
        let tl = build(&parts, &times);
        assert!(tl.timed);
        assert!((tl.duration() - 1_000.0).abs() < 1e-9);
        assert_eq!(tl.start_unix_s, Some(1_000.0));
        for (index, expect) in [(1usize, 1_000.0), (5, 1_000.0 / 16.0)] {
            let mut p = Playback {
                playing: true,
                multiplier_index: index,
                ..Playback::default()
            };
            let mut wall = 0.0f64;
            while !p.ended {
                p.advance(&tl, 1.0 / 60.0);
                wall += 1.0 / 60.0;
            }
            assert!((wall - expect).abs() / expect < 0.01, "{wall} vs {expect}");
        }
        assert!((tl.speed_at(500.0) - 1.0).abs() < 1e-9);
        let mid = tl.point(500.0);
        assert!(mid.x.abs() < 1e-9 && (mid.y - 500.0).abs() < 1e-6);
        assert!((mid.h - 2_050.0).abs() < 1e-6);
    }

    #[test]
    fn untimed_track_uses_tobler_times_two() {
        let parts = vec![(0..101).map(|i| (i as f64 * 10.0, 0.0)).collect::<Vec<_>>()];
        let flat = |_x: f64, _y: f64| Some(2_000.0f32);
        let draped = drape_track(&parts, flat, 0.0);
        let tl = Timeline::build(&draped.parts, &[]);
        assert!(!tl.timed);
        let v = tl.distance_m / tl.duration();
        assert!((v - 2.80).abs() < 0.05, "{v}");
        assert!(tl.stops.is_empty());
    }

    #[test]
    fn stops_are_detected_and_compressed_from_2x() {
        // 0–100 m in 100 s, then 600 s standing still, then 100 m in 100 s.
        let mut pts = line(11, 0.0);
        pts.extend(line(11, 100.0).into_iter().skip(1));
        let mut times: Vec<Option<f64>> = (0..11).map(|i| Some(i as f64 * 10.0)).collect();
        // The stop: the 11th point is reached at 100 s and left at 700 s.
        pts.insert(11, (0.0, 100.2));
        times.push(Some(700.0));
        times.extend((1..11).map(|i| Some(700.0 + i as f64 * 10.0)));
        let tl = build(&[pts], &[times]);
        assert_eq!(tl.stops.len(), 1, "{:?}", tl.stops);
        assert!((tl.stops[0].duration() - 600.0).abs() < 1e-6);
        assert_eq!(tl.speed_at(300.0), 0.0);
        // 1×: real time.
        let real = Playback {
            t: 150.0,
            ..Playback::default()
        };
        assert_eq!(real.rate(&tl), 1.0);
        // 2×: the 600 s stop takes 2 s.
        let mut p = Playback {
            t: 90.0,
            playing: true,
            multiplier_index: 2,
            ..Playback::default()
        };
        let mut wall = 0.0f64;
        let mut compressed = None;
        while p.t < 700.0 {
            for e in p.advance(&tl, 1.0 / 60.0) {
                if let ReplayEvent::StopCompressed(s) = e {
                    compressed = Some(s);
                }
            }
            wall += 1.0 / 60.0;
        }
        assert!((wall - (5.0 + 2.0)).abs() < 0.1, "{wall}");
        assert!((compressed.unwrap() - 600.0).abs() < 1e-6);
        // Short stops (< 60 s) are not stops.
        let short = build(&[line(3, 0.0)], &[vec![Some(0.0), Some(50.0), Some(60.0)]]);
        assert!(short.stops.is_empty());
    }

    #[test]
    fn gaps_are_detected() {
        // Walking 10 m every 10 s, then a jump of 690 m in 60 s, a stretch of
        // 340 m in 12 min, and a straight 800 m at the usual pace.
        let mut pts: Vec<(f64, f64)> = (0..20).map(|i| (0.0, i as f64 * 10.0)).collect();
        let mut times: Vec<Option<f64>> = (0..20).map(|i| Some(i as f64 * 10.0)).collect();
        pts.push((0.0, 880.0));
        times.push(Some(250.0));
        pts.push((0.0, 1_220.0));
        times.push(Some(250.0 + 720.0));
        pts.push((0.0, 2_020.0));
        times.push(Some(250.0 + 720.0 + 800.0));
        let tl = build(&[pts], &[times]);
        assert_eq!(tl.gaps.len(), 2, "{:?}", tl.gaps);
        assert!((tl.gaps[0].metres - 690.0).abs() < 1e-6);
        assert!((tl.gaps[1].metres - 340.0).abs() < 1e-6);
    }

    #[test]
    fn multiplier_steps_do_not_wrap() {
        let mut i = DEFAULT_MULTIPLIER_INDEX;
        for _ in 0..20 {
            i = step_multiplier(i, true);
        }
        assert_eq!(MULTIPLIERS[i], 64.0);
        for _ in 0..20 {
            i = step_multiplier(i, false);
        }
        assert_eq!(MULTIPLIERS[i], 0.5);
    }

    #[test]
    fn end_of_track_pauses_and_replays() {
        let tl = build(
            &[line(11, 0.0)],
            &[(0..11).map(|i| Some(i as f64)).collect()],
        );
        let mut p = Playback {
            playing: true,
            t: 9.9,
            ..Playback::default()
        };
        let events = p.advance(&tl, 0.5);
        assert!(events.contains(&ReplayEvent::Arrived));
        assert!(p.ended && !p.playing);
        assert_eq!(p.t, tl.duration());
        // No loop: more time does nothing.
        assert!(p.advance(&tl, 1.0).is_empty());
        p.toggle();
        assert!(p.playing && !p.ended && p.t == 0.0);
        // ← / → move 1 %, Home is a seek to 0.
        p.step(&tl, true);
        assert!((p.t - 0.1).abs() < 1e-9);
        p.seek(&tl, -5.0);
        assert_eq!(p.t, 0.0);
    }

    #[test]
    fn totals_match_the_track_card() {
        let parts = vec![
            (0..60)
                .map(|i| (i as f64 * 15.0, (i as f64 * 0.3).sin() * 40.0))
                .collect::<Vec<_>>(),
            (0..40).map(|i| (2_000.0 + i as f64 * 15.0, 0.0)).collect(),
        ];
        let hilly = |x: f64, y: f64| Some((2_000.0 + (x * 0.01).sin() * 60.0 + y * 0.2) as f32);
        let draped = drape_track(&parts, hilly, 0.0);
        let tl = Timeline::build(&draped.parts, &[]);
        assert!((tl.distance_m - draped.stats.distance_m).abs() < 1e-9);
        assert!((tl.ascent_at(tl.distance_m) - draped.stats.ascent_m).abs() < 1e-9);
        let end = tl.point(tl.duration());
        assert!((end.d - draped.stats.distance_m).abs() < 1e-6);
        // Parts: the runner jumps across the gap between them.
        let mut p = Playback {
            playing: true,
            multiplier_index: 7,
            ..Playback::default()
        };
        let mut skipped = false;
        while !p.ended {
            skipped |= p.advance(&tl, 0.1).contains(&ReplayEvent::OutsideSkipped);
        }
        assert!(skipped);
    }

    #[test]
    fn prefix_ascent_matches_elevation_gain() {
        let h: Vec<f64> = (0..200)
            .map(|i| (i as f64 * 0.17).sin() * 30.0 + i as f64 * 0.3)
            .collect();
        let prefix = prefix_ascent(&h, 5.0);
        for i in [0, 5, 37, 120, 199] {
            assert!(
                (prefix[i] - elevation_gain(&h[..=i], 5.0).0).abs() < 1e-9,
                "{i}"
            );
        }
    }

    #[test]
    fn resampling_and_catmull_rom_stay_on_the_line() {
        let parts = vec![vec![(0.0, 0.0), (0.0, 20.0), (20.0, 20.0)]];
        let draped = drape_track(&parts, |_, _| Some(100.0), 0.0);
        let s = resample(&draped.parts[0], 1.0);
        assert_eq!(s.len(), 41);
        assert!(s.windows(2).all(|w| (w[1].d - w[0].d - 1.0).abs() < 1e-9));
        // Catmull-Rom passes through the samples and stays within 0.3 m.
        for k in 0..400 {
            let d = k as f64 * 0.1;
            let p = path_at(&s, d).unwrap();
            let off = if p.y <= 20.0 && p.x <= 0.5 {
                p.x.abs().min((p.y - 20.0).abs())
            } else {
                (p.y - 20.0).abs()
            };
            assert!(off < 0.3, "{d} {p:?}");
            assert!((p.h - 100.0).abs() < 0.1);
        }
        let at = path_at(&s, 5.0).unwrap();
        assert!((at.y - 5.0).abs() < 1e-9 && at.x.abs() < 1e-9);
        assert!((catmull_rom(0.0, 1.0, 2.0, 3.0, 0.5) - 1.5).abs() < 1e-12);
    }

    #[test]
    fn refreshing_heights_follows_the_re_drape_and_keeps_the_playback() {
        let parts = vec![
            vec![(0.0, 0.0), (0.0, 400.0)],
            vec![(0.0, 600.0), (0.0, 800.0)],
        ];
        let mut draped = drape_track(&parts, |_, y| Some(1_000.0 + (y * 0.1) as f32), 0.0);
        let mut tl = Timeline::build(&draped.parts, &[]);
        let mut p = Playback {
            playing: true,
            multiplier_index: 3,
            ..Playback::default()
        };
        p.advance(&tl, 30.0);
        let (t, before) = (p.t, tl.point(p.t));
        let keys = tl.keys.clone();
        let ascent = tl.ascent.clone();
        // The fine tile lifts points 5..=10 of part 0 (y 100 to 200) by 6 m.
        for q in &mut draped.parts[0][5..=10] {
            q.h += 6.0;
        }
        let refreshed = tl.refresh_heights(0, &draped.parts[0], 5..=10);
        // Samples from point 4 (80 m) to point 11 (220 m).
        assert_eq!(refreshed, 141);
        // Same samples as a timeline resampled from scratch.
        let fresh = resample(&draped.parts[0], RESAMPLE_M);
        assert_eq!(tl.parts[0].len(), fresh.len());
        for (a, b) in tl.parts[0].iter().zip(&fresh) {
            assert!((a.h - b.h).abs() < 1e-6, "{a:?} {b:?}");
            assert_eq!((a.x, a.y, a.d), (b.x, b.y, b.d));
        }
        assert!((tl.parts[0][150].h - (1_015.0 + 6.0)).abs() < 1e-3);
        // Outside the span, and the other part, nothing moves.
        assert!((tl.parts[0][50].h - 1_005.0).abs() < 1e-3);
        assert!((tl.parts[0][250].h - 1_025.0).abs() < 1e-3);
        assert_eq!(tl.refresh_heights(7, &draped.parts[0], 5..=10), 0);
        // Timing, D+ and the playhead are the same: the runner stays put.
        assert_eq!(tl.keys, keys);
        assert_eq!(tl.ascent, ascent);
        assert_eq!(p.t, t);
        let after = tl.point(p.t);
        assert_eq!((after.x, after.y, after.d), (before.x, before.y, before.d));
    }

    #[test]
    fn heading_is_smoothed_over_three_seconds() {
        // North for 100 s, then east: heading turns around the corner.
        let parts = vec![vec![(0.0, 0.0), (0.0, 100.0), (100.0, 100.0)]];
        let times = vec![vec![Some(0.0), Some(100.0), Some(200.0)]];
        let tl = build(&parts, &times);
        assert!(tl.heading_at(50.0, 0.0).abs() < 1e-6);
        assert!((tl.heading_at(150.0, 0.0) - 90.0).abs() < 1e-6);
        let corner = tl.heading_at(100.0, 0.0);
        assert!((corner - 45.0).abs() < 1.0, "{corner}");
        let before = tl.heading_at(99.5, 0.0);
        assert!(before > 1.0 && before < 45.0, "{before}");
        assert_eq!(tl.heading_at(10.0, 0.0), tl.heading_at(10.0, 123.0));
    }

    #[test]
    fn seek_by_distance_and_pace() {
        let tl = build(
            &[line(101, 0.0)],
            &[(0..101).map(|i| Some(i as f64 * 6.0)).collect()],
        );
        // 10 m every 6 s: 10′00″/km.
        assert!((tl.time_at_distance(500.0) - 300.0).abs() < 1e-6);
        let pace = tl.pace_s_per_km(300.0).unwrap();
        assert!((pace - 600.0).abs() < 1e-6, "{pace}");
        assert!(tl.slope_deg(300.0) > 5.0);
    }
}
