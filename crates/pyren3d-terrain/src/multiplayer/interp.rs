//! Interpolation of another player's position.
//!
//! Each packet carries `t`, the sender's clock. The receiver estimates the
//! offset between the two clocks over the last 20 packets (the smallest
//! `local − t`, the least delayed packet) and draws the player at
//! `now − offset − D`, with `D` = ceiling period + 100 ms (300 ms at 5 Hz).
//! Positions are linear between samples, the heading takes the shortest
//! arc. Past the last sample: 200 ms of extrapolation, then frozen. When the
//! curve moves under the drawn position (a late packet after an
//! extrapolation), a correction up to 15 m is caught up in 250 ms; a jump
//! beyond 15 m (a flight, a search, a playhead jump) is a re-sync with a
//! 150 ms cross-fade. In Carte and Vol (a marker, no body) a fast camera
//! is simply interpolated: only a player on the ground jumps. Samples are
//! ordered by sequence; older ones dropped.

use std::collections::VecDeque;

use super::packet::Pose;
use super::spec::*;
use super::{heading_delta, PlayMode};

/// The clock offset `local − sender`, over the last 20 packets.
#[derive(Clone, Debug, Default)]
pub struct ClockOffset {
    window: VecDeque<f64>,
}

impl ClockOffset {
    pub fn push(&mut self, local_ms: f64, sender_ms: f64) {
        self.window.push_back(local_ms - sender_ms);
        while self.window.len() > OFFSET_WINDOW {
            self.window.pop_front();
        }
    }

    pub fn offset(&self) -> Option<f64> {
        self.window.iter().copied().reduce(f64::min)
    }
}

/// What is drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub x: f64,
    pub y: f64,
    pub heading_deg: f64,
    /// Opacity of the re-sync cross-fade (1 outside it).
    pub alpha: f64,
    /// Apparent speed, m/s, smoothed over 500 ms.
    pub speed: f64,
    pub mode: PlayMode,
    pub replay_step: u8,
    /// Past the extrapolation: the pose is frozen.
    pub frozen: bool,
}

#[derive(Clone, Copy, Debug)]
struct Raw {
    p: [f64; 2],
    heading: f64,
    v: [f64; 2],
    frozen: bool,
    mode: PlayMode,
    replay_step: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Interpolator {
    samples: VecDeque<Pose>,
    offset: ClockOffset,
    last_seq: Option<u64>,
    /// Last frame: the raw curve, the instant, the sequence of the last
    /// sample it was computed with, and `now − render time` then.
    prev: Option<(Raw, f64, u64, f64)>,
    correction: [f64; 2],
    correction_rate: f64,
    fade: Option<(f64, [f64; 2], f64)>,
    shown: Option<Shown>,
    speed: f64,
    /// Re-syncs started (debug hook and tests).
    pub resyncs: u64,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Two consecutive samples more than 15 m apart, on the ground.
fn is_jump(a: &Pose, b: &Pose) -> bool {
    (a.mode.on_ground() || b.mode.on_ground()) && dist([a.x, a.y], [b.x, b.y]) > CATCH_UP_MAX_M
}

impl Interpolator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a sample received at `local_ms`. Out-of-order or repeated
    /// sequences are dropped (`false`).
    pub fn push(&mut self, pose: Pose, local_ms: f64) -> bool {
        if self.last_seq.is_some_and(|last| pose.seq <= last) {
            return false;
        }
        self.last_seq = Some(pose.seq);
        self.offset.push(local_ms, pose.t_ms);
        // A sender clock that went back (a reloaded tab keeps its id only
        // for an account): start the curve again.
        if self
            .samples
            .back()
            .is_some_and(|last| pose.t_ms <= last.t_ms)
        {
            self.samples.clear();
            self.offset = ClockOffset::default();
            self.offset.push(local_ms, pose.t_ms);
        }
        self.samples.push_back(pose);
        while self.samples.len() > MAX_SAMPLES {
            self.samples.pop_front();
        }
        true
    }

    pub fn last(&self) -> Option<&Pose> {
        self.samples.back()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn shown(&self) -> Option<Shown> {
        self.shown
    }

    /// Render instant in the sender's clock.
    pub fn render_time(&self, now_ms: f64, period_ms: f64) -> Option<f64> {
        Some(now_ms - self.offset.offset()? - (period_ms + DELAY_EXTRA_MS))
    }

    /// The curve at `rt`, using the first `n` samples only.
    fn raw_at(&self, rt: f64, n: usize) -> Option<Raw> {
        let n = n.min(self.samples.len());
        let first = self.samples.front()?;
        let last = self.samples.get(n.checked_sub(1)?)?;
        let still = |s: &Pose, frozen: bool| Raw {
            p: [s.x, s.y],
            heading: s.heading_deg,
            v: [0.0, 0.0],
            frozen,
            mode: s.mode,
            replay_step: s.replay_step,
        };
        if rt <= first.t_ms {
            return Some(still(first, false));
        }
        if rt >= last.t_ms {
            let ahead = rt - last.t_ms;
            let before = (n >= 2).then(|| &self.samples[n - 2]);
            let v = match before {
                Some(b) if !is_jump(b, last) && last.t_ms > b.t_ms => {
                    let dt = (last.t_ms - b.t_ms) / 1_000.0;
                    [(last.x - b.x) / dt, (last.y - b.y) / dt]
                }
                _ => [0.0, 0.0],
            };
            let k = ahead.min(EXTRAPOLATE_MS) / 1_000.0;
            let frozen = ahead > EXTRAPOLATE_MS;
            return Some(Raw {
                p: [last.x + v[0] * k, last.y + v[1] * k],
                heading: last.heading_deg,
                v: if frozen { [0.0, 0.0] } else { v },
                frozen,
                mode: last.mode,
                replay_step: last.replay_step,
            });
        }
        let i = self
            .samples
            .iter()
            .take(n)
            .rposition(|s| s.t_ms <= rt)
            .unwrap_or(0)
            .min(n - 2);
        let (a, b) = (&self.samples[i], &self.samples[i + 1]);
        if is_jump(a, b) {
            // A jump: hold, then re-sync when the next sample is due.
            return Some(still(a, false));
        }
        let span = (b.t_ms - a.t_ms).max(1e-6);
        let u = ((rt - a.t_ms) / span).clamp(0.0, 1.0);
        let dt = span / 1_000.0;
        Some(Raw {
            p: [a.x + (b.x - a.x) * u, a.y + (b.y - a.y) * u],
            heading: a.heading_deg + heading_delta(a.heading_deg, b.heading_deg) * u,
            v: [(b.x - a.x) / dt, (b.y - a.y) / dt],
            frozen: false,
            mode: a.mode,
            replay_step: a.replay_step,
        })
    }

    /// The pose drawn at `now_ms` (this tab's clock), `period_ms` being the
    /// sender's ceiling period.
    pub fn update(&mut self, now_ms: f64, period_ms: f64) -> Option<Shown> {
        let rt = self.render_time(now_ms, period_ms)?;
        let lag = now_ms - rt;
        let raw = self.raw_at(rt, self.samples.len())?;
        let last_seq = self.samples.back().map_or(0, |s| s.seq);
        let mut p = raw.p;
        let mut alpha = 1.0;
        if let Some((prev, prev_ms, prev_seq, prev_lag)) = self.prev {
            let dt = ((now_ms - prev_ms) / 1_000.0).max(0.0);
            let shown_prev = [
                prev.p[0] + self.correction[0],
                prev.p[1] + self.correction[1],
            ];
            let ground = raw.mode.on_ground() || prev.mode.on_ground();
            if ground && dist(raw.p, prev.p) > CATCH_UP_MAX_M {
                // Re-sync: fade out where it was, fade in where it is.
                self.fade = Some((now_ms, shown_prev, prev.heading));
                self.correction = [0.0, 0.0];
                self.resyncs += 1;
            } else {
                // New samples, a new clock offset or a new period moved the
                // curve under the drawn position: what the previous curve
                // gives now, minus the new one.
                let old = self
                    .samples
                    .iter()
                    .rposition(|s| s.seq == prev_seq)
                    .filter(|&i| i + 1 < self.samples.len() || prev_lag != lag)
                    .and_then(|i| self.raw_at(now_ms - prev_lag, i + 1));
                let gap = old.map_or([0.0, 0.0], |o| [o.p[0] - raw.p[0], o.p[1] - raw.p[1]]);
                if gap[0].hypot(gap[1]) > 0.05 && gap[0].hypot(gap[1]) <= CATCH_UP_MAX_M {
                    self.correction[0] += gap[0];
                    self.correction[1] += gap[1];
                    self.correction_rate =
                        self.correction[0].hypot(self.correction[1]) / (CATCH_UP_MS / 1_000.0);
                }
                let length = self.correction[0].hypot(self.correction[1]);
                if length > 0.0 {
                    let left = (length - self.correction_rate * dt).max(0.0);
                    let k = left / length;
                    self.correction = [self.correction[0] * k, self.correction[1] * k];
                }
            }
            let speed = if raw.frozen {
                0.0
            } else {
                raw.v[0].hypot(raw.v[1])
            };
            let k = (dt * 1_000.0 / SPEED_SMOOTH_MS).min(1.0);
            self.speed += (speed - self.speed) * k;
        }
        p[0] += self.correction[0];
        p[1] += self.correction[1];
        let mut heading = raw.heading;
        if let Some((start, from, from_heading)) = self.fade {
            let t = now_ms - start;
            let half = RESYNC_FADE_MS / 2.0;
            if t < half {
                p = from;
                heading = from_heading;
                alpha = 1.0 - t / half;
            } else if t < RESYNC_FADE_MS {
                alpha = (t - half) / half;
            } else {
                self.fade = None;
            }
        }
        self.prev = Some((raw, now_ms, last_seq, lag));
        let shown = Shown {
            x: p[0],
            y: p[1],
            heading_deg: heading.rem_euclid(360.0),
            alpha,
            speed: self.speed,
            mode: raw.mode,
            replay_step: raw.replay_step,
            frozen: raw.frozen,
        };
        self.shown = Some(shown);
        Some(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(seq: u64, t: f64, x: f64, y: f64) -> Pose {
        Pose {
            seq,
            t_ms: t,
            x,
            y,
            heading_deg: 90.0,
            mode: PlayMode::Ground,
            replay_step: 0,
        }
    }

    /// Simple deterministic jitter in [-1, 1].
    fn jitter(i: u64) -> f64 {
        let h = crate::multiplayer::fnv1a32(&i.to_le_bytes());
        f64::from(h % 2001) / 1000.0 - 1.0
    }

    #[test]
    fn clock_offset_takes_the_least_delayed_of_20() {
        let mut c = ClockOffset::default();
        for i in 0..30 {
            c.push(
                10_000.0 + f64::from(i) * 200.0 + 100.0 + f64::from(i % 7) * 10.0,
                f64::from(i) * 200.0,
            );
        }
        assert_eq!(c.offset(), Some(10_100.0));
    }

    #[test]
    fn smooth_at_5_hz_with_100_ms_latency_and_jitter() {
        // A runner at 4 m/s, packets at 5 Hz, latency 100 ± 40 ms, 60 fps.
        let mut it = Interpolator::new();
        let skew = 123_456.0;
        let mut packets: Vec<(f64, Pose)> = (0..100u64)
            .map(|i| {
                let t = i as f64 * 200.0;
                let arrive = skew + t + 100.0 + 40.0 * jitter(i);
                (arrive, pose(i + 1, t, t / 1000.0 * 4.0, 0.0))
            })
            .collect();
        packets.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut next = 0;
        let mut last: Option<Shown> = None;
        let mut max_step: f64 = 0.0;
        let mut now = skew + 500.0;
        while now < skew + 19_000.0 {
            while next < packets.len() && packets[next].0 <= now {
                it.push(packets[next].1, packets[next].0);
                next += 1;
            }
            if let Some(s) = it.update(now, 200.0) {
                if let Some(l) = last {
                    max_step = max_step.max((s.x - l.x).hypot(s.y - l.y));
                }
                // Behind the truth by about D + latency, never ahead.
                let truth = (now - skew) / 1000.0 * 4.0;
                assert!(s.x <= truth + 0.01);
                assert!(truth - s.x < 4.0 * 0.6, "lag {}", truth - s.x);
                last = Some(s);
            }
            now += 1000.0 / 60.0;
        }
        assert!(max_step <= 0.5, "max step {max_step}");
        assert_eq!(it.resyncs, 0);
        let speed = last.unwrap().speed;
        assert!((speed - 4.0).abs() < 0.3, "speed {speed}");
    }

    #[test]
    fn extrapolates_200_ms_then_freezes() {
        let mut it = Interpolator::new();
        it.push(pose(1, 0.0, 0.0, 0.0), 1_000.0);
        it.push(pose(2, 200.0, 1.0, 0.0), 1_200.0);
        // render time = now − 1000 − 300.
        let s = it.update(1_600.0, 200.0).unwrap();
        assert!((s.x - 1.5).abs() < 1e-9, "{}", s.x);
        assert!(!s.frozen);
        let s = it.update(1_700.0, 200.0).unwrap();
        assert!((s.x - 2.0).abs() < 1e-6, "{}", s.x);
        let s = it.update(2_500.0, 200.0).unwrap();
        assert!(s.frozen);
        assert!((s.x - 2.0).abs() < 1e-6);
    }

    #[test]
    fn a_small_correction_is_caught_up_in_250_ms() {
        let mut it = Interpolator::new();
        it.push(pose(1, 0.0, 0.0, 0.0), 1_000.0);
        it.push(pose(2, 200.0, 1.0, 0.0), 1_200.0);
        let mut now = 1_500.0;
        while now < 2_400.0 {
            it.update(now, 200.0);
            now += 16.0;
        }
        // Frozen at 2 m; the player actually stopped at 1 m, 8 m away later.
        it.push(pose(3, 1_200.0, 4.0, 0.0), 2_400.0);
        let before = it.shown().unwrap();
        let mut steps = Vec::new();
        let mut prev = before;
        for _ in 0..30 {
            now += 16.0;
            let s = it.update(now, 200.0).unwrap();
            steps.push((s.x - prev.x).abs());
            prev = s;
        }
        assert_eq!(it.resyncs, 0);
        // No jump at the packet; the drawn position reaches the curve.
        assert!(steps[0] < 0.6, "{steps:?}");
        let s = it.update(now + 300.0, 200.0).unwrap();
        // 3 m/s from the last two samples, 200 ms of extrapolation.
        assert!(s.frozen);
        assert!((s.x - 4.6).abs() < 1e-6, "{}", s.x);
    }

    #[test]
    fn a_jump_beyond_15_m_cross_fades_in_150_ms() {
        let mut it = Interpolator::new();
        for i in 0..5u64 {
            it.push(
                pose(i + 1, i as f64 * 200.0, i as f64 * 0.5, 0.0),
                1_000.0 + i as f64 * 200.0,
            );
        }
        it.push(pose(6, 1_000.0, 500.0, 0.0), 2_000.0);
        let mut now = 1_500.0;
        let mut alphas = Vec::new();
        while now < 2_700.0 {
            let s = it.update(now, 200.0).unwrap();
            alphas.push((now, s.x, s.alpha));
            now += 10.0;
        }
        assert_eq!(it.resyncs, 1);
        let faded: Vec<_> = alphas.iter().filter(|(_, _, a)| *a < 1.0).collect();
        let span = faded.last().unwrap().0 - faded.first().unwrap().0;
        assert!((120.0..=150.0).contains(&span), "{span}");
        assert!(alphas.last().unwrap().1 == 500.0);
    }

    #[test]
    fn samples_are_ordered_by_sequence() {
        let mut it = Interpolator::new();
        assert!(it.push(pose(5, 1_000.0, 0.0, 0.0), 0.0));
        assert!(!it.push(pose(4, 800.0, 9.0, 0.0), 0.0));
        assert!(!it.push(pose(5, 1_000.0, 9.0, 0.0), 0.0));
        assert!(it.push(pose(6, 1_200.0, 1.0, 0.0), 0.0));
        assert_eq!(it.last().unwrap().seq, 6);
    }

    #[test]
    fn heading_takes_the_shortest_arc() {
        let mut it = Interpolator::new();
        let mut a = pose(1, 0.0, 0.0, 0.0);
        a.heading_deg = 350.0;
        let mut b = pose(2, 200.0, 0.0, 0.0);
        b.heading_deg = 10.0;
        it.push(a, 1_000.0);
        it.push(b, 1_200.0);
        let s = it.update(1_400.0, 200.0).unwrap();
        assert!((s.heading_deg - 0.0).abs() < 1e-6 || (s.heading_deg - 360.0).abs() < 1e-6);
    }
}
