//! Frame-time regulator and tree range rule (US-21, decisions 18 and 19).
//!
//! [`FrameWindow`] keeps the frame times of the last 2 s and gives their
//! 90th percentile. [`Regulator`] steps down when that p90 exceeds 18.5 ms:
//!
//! | step | effect |
//! |------|--------|
//! | 1 | shorter element shadows (× 0.5) |
//! | 2 | LOD distances × 0.75 |
//! | 3 | density × 0.7 |
//! | 4 | impostors limited to 750 m |
//! | 5 | no full mesh |
//!
//! At step 5, still too slow: about 45 fps is accepted and the elements are
//! kept to 400 m, nothing further. The regulator never switches the layer
//! off. Not in the spec: after 15 s under 14 ms it climbs back one step (a
//! one-off stall, e.g. a tab coming back, would otherwise degrade for good).
//!
//! It is written for any layer (time base: the frame times it is fed); US-18
//! keeps its own shadow guard for now.
//!
//! [`TreeRange`] is the 1 500 ↔ 3 000 m rule of the impostor range.

use std::collections::VecDeque;

use super::spec::*;

/// Frame times of the last `span_ms`, by accumulated frame time.
#[derive(Clone, Debug)]
pub struct FrameWindow {
    span_ms: f64,
    frames: VecDeque<f64>,
    total_ms: f64,
}

impl FrameWindow {
    pub fn new(span_ms: f64) -> Self {
        Self {
            span_ms,
            frames: VecDeque::new(),
            total_ms: 0.0,
        }
    }

    /// Adds a frame; stalls (hidden tab) are left out. False when ignored.
    pub fn push(&mut self, frame_ms: f64) -> bool {
        if !frame_ms.is_finite() || frame_ms <= 0.0 || frame_ms > IGNORED_FRAME_MS {
            return false;
        }
        self.frames.push_back(frame_ms);
        self.total_ms += frame_ms;
        while self.frames.len() > 1 {
            let first = self.frames[0];
            if self.total_ms - first < self.span_ms {
                break;
            }
            self.total_ms -= first;
            self.frames.pop_front();
        }
        true
    }

    /// The window covers its whole span.
    pub fn full(&self) -> bool {
        self.total_ms >= self.span_ms
    }

    pub fn clear(&mut self) {
        self.frames.clear();
        self.total_ms = 0.0;
    }

    /// 90th percentile (nearest rank), `None` while empty.
    pub fn p90(&self) -> Option<f64> {
        if self.frames.is_empty() {
            return None;
        }
        let mut sorted: Vec<f64> = self.frames.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let rank = ((0.9 * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
        Some(sorted[rank - 1])
    }
}

/// What a regulator step changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Degradation {
    pub shadow_factor: f32,
    pub lod_factor: f32,
    pub density_factor: f32,
    pub impostor_cap_m: Option<f32>,
    pub full_mesh: bool,
    /// Last step and still slow: elements kept to 400 m.
    pub floor_range: bool,
}

impl Default for Degradation {
    fn default() -> Self {
        Self {
            shadow_factor: 1.0,
            lod_factor: 1.0,
            density_factor: 1.0,
            impostor_cap_m: None,
            full_mesh: true,
            floor_range: false,
        }
    }
}

impl Degradation {
    pub fn for_step(step: u8, floor_range: bool) -> Self {
        let mut d = Self::default();
        if step >= 1 {
            d.shadow_factor = REGULATOR_SHADOW_FACTOR;
        }
        if step >= 2 {
            d.lod_factor = REGULATOR_LOD_FACTOR;
        }
        if step >= 3 {
            d.density_factor = REGULATOR_DENSITY_FACTOR;
        }
        if step >= 4 {
            d.impostor_cap_m = Some(REGULATOR_IMPOSTOR_CAP_M);
        }
        if step >= 5 {
            d.full_mesh = false;
            d.floor_range = floor_range;
        }
        d
    }
}

/// Steps of the automatic degradation.
#[derive(Clone, Debug)]
pub struct Regulator {
    step: u8,
    floor_range: bool,
    window: FrameWindow,
    /// Frame time accumulated since the last change.
    since_change_ms: f64,
    /// Frame time spent continuously under the recovery threshold.
    calm_ms: f64,
}

impl Default for Regulator {
    fn default() -> Self {
        Self::new()
    }
}

impl Regulator {
    pub fn new() -> Self {
        Self {
            step: 0,
            floor_range: false,
            window: FrameWindow::new(REGULATOR_WINDOW_MS),
            since_change_ms: 0.0,
            calm_ms: 0.0,
        }
    }

    pub fn step(&self) -> u8 {
        self.step
    }

    /// At the last step and still slow: elements kept to 400 m.
    pub fn floor_range(&self) -> bool {
        self.floor_range
    }

    pub fn p90(&self) -> Option<f64> {
        self.window.p90()
    }

    pub fn degradation(&self) -> Degradation {
        Degradation::for_step(self.step, self.floor_range)
    }

    /// The « simplifié automatiquement » message shows.
    pub fn simplified(&self) -> bool {
        self.step > 0
    }

    /// Back to step 0, e.g. when the layer is switched off.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Feeds one frame. True when the step (or the 400 m floor) changed.
    pub fn push(&mut self, frame_ms: f64) -> bool {
        if !self.window.push(frame_ms) {
            return false;
        }
        self.since_change_ms += frame_ms;
        let Some(p90) = self.window.p90() else {
            return false;
        };
        if p90 < REGULATOR_RECOVER_P90_MS {
            self.calm_ms += frame_ms;
        } else {
            self.calm_ms = 0.0;
        }
        // A full window measured after the last change.
        if !self.window.full() || self.since_change_ms < REGULATOR_WINDOW_MS {
            return false;
        }
        if p90 > REGULATOR_SLOW_P90_MS {
            if self.step < REGULATOR_LAST_STEP {
                self.step += 1;
            } else if !self.floor_range {
                self.floor_range = true;
            } else {
                // ≈ 45 fps accepted; nothing more is taken away.
                return false;
            }
            self.changed();
            return true;
        }
        if self.calm_ms >= REGULATOR_RECOVER_MS && (self.step > 0 || self.floor_range) {
            if self.floor_range {
                self.floor_range = false;
            } else {
                self.step -= 1;
            }
            self.changed();
            return true;
        }
        false
    }

    fn changed(&mut self) {
        self.since_change_ms = 0.0;
        self.calm_ms = 0.0;
        self.window.clear();
    }
}

/// Impostor range of the trees on foot: 1 500 m, 3 000 m while the machine
/// holds the budget.
#[derive(Clone, Debug, Default)]
pub struct TreeRange {
    extended: bool,
    ground_s: f64,
    good_s: f64,
    bad_s: f64,
    fell_once: bool,
}

impl TreeRange {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn extended(&self) -> bool {
        self.extended
    }

    /// 1 500 or 3 000 m, before the mode factor.
    pub fn range_m(&self) -> f32 {
        if self.extended {
            TREE_RANGE_EXTENDED_M
        } else {
            TREE_RANGE_DEFAULT_M
        }
    }

    /// One frame of `dt_s` seconds. `p90_ms` is the regulator's 2 s p90.
    /// True when the range changed.
    pub fn update(&mut self, dt_s: f64, on_ground: bool, step: u8, p90_ms: Option<f64>) -> bool {
        let dt = dt_s.max(0.0);
        self.ground_s = if on_ground { self.ground_s + dt } else { 0.0 };
        let p90 = p90_ms.unwrap_or(f64::INFINITY);
        if self.extended {
            self.bad_s = if p90 > RANGE_FALL_P90_MS {
                self.bad_s + dt
            } else {
                0.0
            };
            if step != 0 || self.bad_s >= RANGE_FALL_HOLD_S {
                self.extended = false;
                self.fell_once = true;
                self.good_s = 0.0;
                self.bad_s = 0.0;
                return true;
            }
            return false;
        }
        let rising = on_ground && step == 0 && p90 < RANGE_RISE_P90_MS;
        self.good_s = if rising { self.good_s + dt } else { 0.0 };
        let hold = if self.fell_once {
            RANGE_RISE_AFTER_FALL_S
        } else {
            RANGE_RISE_HOLD_S
        };
        if self.ground_s >= RANGE_RISE_GROUND_S && self.good_s >= hold {
            self.extended = true;
            self.bad_s = 0.0;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p90_over_two_seconds() {
        let mut w = FrameWindow::new(2_000.0);
        assert_eq!(w.p90(), None);
        for _ in 0..90 {
            w.push(10.0);
        }
        for _ in 0..10 {
            w.push(30.0);
        }
        assert!(!w.full());
        assert_eq!(w.p90(), Some(10.0));
        w.push(30.0);
        assert_eq!(w.p90(), Some(30.0));
        // Old frames leave the window.
        for _ in 0..200 {
            w.push(12.0);
        }
        assert!(w.full());
        assert_eq!(w.p90(), Some(12.0));
        // Stalls are ignored.
        assert!(!w.push(5_000.0));
        assert!(w.push(400.0));
        assert_eq!(w.p90(), Some(12.0));
    }

    /// Feeds `seconds` of frames of `ms`; returns the steps reached.
    fn run(r: &mut Regulator, ms: f64, seconds: f64) {
        let n = (seconds * 1_000.0 / ms).ceil() as usize;
        for _ in 0..n {
            r.push(ms);
        }
    }

    #[test]
    fn regulator_steps_every_two_slow_seconds_then_holds_400_m() {
        let mut r = Regulator::new();
        run(&mut r, 16.0, 10.0);
        assert_eq!(r.step(), 0);
        assert_eq!(r.degradation(), Degradation::default());
        // 25 ms frames (p90 > 18.5): the first step as soon as the p90
        // goes over (the window is full of earlier frames), then one per
        // fresh 2 s window.
        let mut n = 0;
        while r.step() == 0 {
            r.push(25.0);
            n += 1;
        }
        assert!(n < 25, "{n}");
        assert!(r.simplified());
        run(&mut r, 25.0, 1.95);
        assert_eq!(r.step(), 1);
        run(&mut r, 25.0, 0.05);
        assert_eq!(r.step(), 2);
        run(&mut r, 25.0, 6.0);
        assert_eq!(r.step(), 5);
        assert!(!r.floor_range());
        let d = r.degradation();
        assert_eq!(d.shadow_factor, 0.5);
        assert_eq!(d.lod_factor, 0.75);
        assert_eq!(d.density_factor, 0.7);
        assert_eq!(d.impostor_cap_m, Some(750.0));
        assert!(!d.full_mesh);
        // Still slow at the last step: 400 m kept, nothing more.
        run(&mut r, 25.0, 2.0);
        assert!(r.floor_range());
        run(&mut r, 25.0, 30.0);
        assert_eq!(r.step(), 5);
        assert!(r.degradation().floor_range);
        let ranges = crate::vegetation::lod::lod_distances(
            crate::CameraMode::Ground,
            3_000.0,
            &r.degradation(),
        );
        assert_eq!(ranges.trees[2], REGULATOR_FLOOR_RANGE_M);
        assert!(ranges.trees.iter().all(|&d| d <= 400.0));
        assert_eq!(ranges.trees[0], 0.0, "no full mesh");
        // 45 fps (22 ms) at the last step: never switched off, nothing more.
        run(&mut r, 22.0, 20.0);
        assert_eq!((r.step(), r.floor_range()), (5, true));
    }

    #[test]
    fn regulator_recovers_after_fifteen_calm_seconds() {
        let mut r = Regulator::new();
        run(&mut r, 25.0, 2.05);
        assert_eq!(r.step(), 1);
        run(&mut r, 10.0, 14.0);
        assert_eq!(r.step(), 1);
        run(&mut r, 10.0, 2.0);
        assert_eq!(r.step(), 0);
    }

    fn frames(range: &mut TreeRange, seconds: f64, ground: bool, step: u8, p90: f64) -> bool {
        let mut changed = false;
        let n = (seconds * 60.0).round() as usize;
        for _ in 0..n {
            changed |= range.update(1.0 / 60.0, ground, step, Some(p90));
        }
        changed
    }

    #[test]
    fn range_rises_after_fifteen_good_seconds_on_foot() {
        let mut r = TreeRange::new();
        assert_eq!(r.range_m(), 1_500.0);
        // Flying: never.
        frames(&mut r, 30.0, false, 0, 10.0);
        assert_eq!(r.range_m(), 1_500.0);
        frames(&mut r, 14.9, true, 0, 10.0);
        assert_eq!(r.range_m(), 1_500.0);
        frames(&mut r, 0.2, true, 0, 10.0);
        assert_eq!(r.range_m(), 3_000.0);
        // Not at step > 0, not when the p90 is 14 ms or more.
        let mut r = TreeRange::new();
        frames(&mut r, 30.0, true, 1, 10.0);
        assert!(!r.extended());
        frames(&mut r, 30.0, true, 0, 14.5);
        assert!(!r.extended());
        // A bad second restarts the 15 s count.
        frames(&mut r, 10.0, true, 0, 10.0);
        frames(&mut r, 1.0, true, 0, 15.0);
        frames(&mut r, 10.0, true, 0, 10.0);
        assert!(!r.extended());
        frames(&mut r, 5.1, true, 0, 10.0);
        assert!(r.extended());
    }

    #[test]
    fn range_falls_at_once_on_a_step_or_after_two_slow_seconds() {
        let mut r = TreeRange::new();
        frames(&mut r, 15.1, true, 0, 10.0);
        assert!(r.extended());
        // p90 over 16.7 ms: 1.9 s is not enough, 2 s is.
        frames(&mut r, 1.9, true, 0, 17.0);
        assert!(r.extended());
        frames(&mut r, 0.2, true, 0, 17.0);
        assert!(!r.extended());
        // A new rise needs 20 s under the rise conditions.
        frames(&mut r, 19.8, true, 0, 10.0);
        assert!(!r.extended());
        frames(&mut r, 0.3, true, 0, 10.0);
        assert!(r.extended());
        // The regulator leaving step 0: down on the same frame.
        assert!(r.update(1.0 / 60.0, true, 1, Some(10.0)));
        assert_eq!(r.range_m(), 1_500.0);
        // Between 14 and 16.7 ms: neither up nor down.
        let mut r = TreeRange::new();
        frames(&mut r, 15.1, true, 0, 10.0);
        frames(&mut r, 30.0, true, 0, 15.5);
        assert!(r.extended());
    }
}
