//! The accumulator loop (D32-4) and the autoplay multipliers.
//!
//! Each frame, the simulated time due (real time of the frame, clamped to
//! 0,1 s, × the multiplier) is consumed by whole 1 s steps, at most 3 per
//! frame. At the ceiling the surplus is dropped: speed is lost, never
//! correctness. When the loop stays saturated for more than 1 s of real
//! time (the « retard »), the multiplier falls one notch — never raised
//! again automatically. A missing fine tile under the runner counts as a
//! saturated frame (« même repli »). Interpretation: the 1 s of lag is
//! measured as continuous saturated real time, so a machine held under
//! 15 frames/s at ×50 falls a notch in about 1 s (criterion « en moins de
//! 2 s »).

use crate::physio::params::Sortie as SParams;

/// What a frame plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSteps {
    /// Whole 1 s steps to play now.
    pub steps: u32,
    /// Simulated seconds dropped this frame.
    pub dropped_s: f64,
    /// The multiplier fell one notch (the caller lowers it).
    pub fallback: bool,
    /// Interpolation factor between the last two steps, 0 … 1.
    pub alpha: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Accumulator {
    owed_s: f64,
    saturated_s: f64,
}

impl Accumulator {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// One frame of `real_dt` s at `multiplier`; `starved`: the fine tile
    /// under the runner is not ready.
    pub fn frame(
        &mut self,
        p: &SParams,
        real_dt: f64,
        multiplier: f64,
        starved: bool,
    ) -> FrameSteps {
        let real = if real_dt.is_finite() {
            real_dt.max(0.0)
        } else {
            0.0
        };
        let clamped = real.min(p.image_max_s);
        self.owed_s += clamped * multiplier.max(0.0);
        let due = self.owed_s.floor();
        let max = f64::from(p.pas_max_par_image);
        let steps = due.min(max);
        self.owed_s -= steps;
        let mut dropped = 0.0;
        if self.owed_s >= 1.0 {
            dropped = self.owed_s.floor();
            self.owed_s -= dropped;
        }
        // Saturated: the frame owed at least the ceiling of steps (or was
        // clamped, or the fine tile is missing).
        let saturated = due >= max || real > p.image_max_s || starved;
        if saturated {
            self.saturated_s += real;
        } else {
            self.saturated_s = 0.0;
        }
        let fallback = self.saturated_s > p.repli_retard_s;
        if fallback {
            self.saturated_s = 0.0;
        }
        FrameSteps {
            steps: steps as u32,
            dropped_s: dropped,
            fallback,
            alpha: self.owed_s.clamp(0.0, 1.0),
        }
    }
}

/// Index of `m` among the multipliers (×10 when unknown).
pub fn multiplier_index(p: &SParams, m: f64) -> usize {
    p.multiplicateurs
        .iter()
        .position(|x| (x - m).abs() < 1e-9)
        .or_else(|| {
            p.multiplicateurs
                .iter()
                .position(|x| (x - p.multiplicateur_defaut).abs() < 1e-9)
        })
        .unwrap_or(0)
}

/// J (down) / K (up), without wrapping.
pub fn step_index(p: &SParams, i: usize, up: bool) -> usize {
    let n = p.multiplicateurs.len();
    if up {
        (i + 1).min(n - 1)
    } else {
        i.saturating_sub(1)
    }
}

/// « ×20 », « ×1 ».
pub fn multiplier_text(m: f64) -> String {
    format!("×{}", m.round() as i64)
}

/// The fallback pill: « ×50 trop rapide pour cette machine · ×20 ».
pub fn fallback_text(from: f64, to: f64) -> String {
    format!(
        "{} trop rapide pour cette machine · {}",
        multiplier_text(from),
        multiplier_text(to)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physio::params::Params;

    fn sp() -> &'static SParams {
        &Params::v1().sortie
    }

    #[test]
    fn multipliers_and_notches_without_wrapping() {
        let p = sp();
        assert_eq!(p.multiplicateurs, vec![1.0, 2.0, 5.0, 10.0, 20.0, 50.0]);
        assert_eq!(multiplier_index(p, 20.0), 4);
        assert_eq!(multiplier_index(p, 7.0), 3, "×10 by default");
        assert_eq!(step_index(p, 0, false), 0);
        assert_eq!(step_index(p, 5, true), 5);
        assert_eq!(step_index(p, 3, true), 4);
        assert_eq!(multiplier_text(50.0), "×50");
        assert_eq!(
            fallback_text(50.0, 20.0),
            "×50 trop rapide pour cette machine · ×20"
        );
    }

    #[test]
    fn x1_at_60_fps_plays_one_step_per_second() {
        let mut a = Accumulator::default();
        let mut steps = 0;
        for _ in 0..600 {
            let f = a.frame(sp(), 1.0 / 60.0, 1.0, false);
            assert!(f.steps <= 1 && !f.fallback && f.dropped_s == 0.0);
            steps += f.steps;
        }
        assert!((9..=10).contains(&steps), "{steps}");
    }

    #[test]
    fn frame_is_clamped_steps_capped_surplus_dropped() {
        let mut a = Accumulator::default();
        // A 2 s hitch at ×1: clamped to 0,1 s, nothing owed beyond.
        let f = a.frame(sp(), 2.0, 1.0, false);
        assert_eq!(f.steps, 0);
        // ×50 at 60 fps: 0,83 s per frame, under the cap.
        let mut a = Accumulator::default();
        let mut total = 0;
        for _ in 0..60 {
            let f = a.frame(sp(), 1.0 / 60.0, 50.0, false);
            assert!(f.steps <= 3 && f.dropped_s == 0.0 && !f.fallback);
            total += f.steps;
        }
        assert!((49..=50).contains(&total), "{total}");
        // ×50 at 10 fps: 5 s due, 3 played, 2 dropped.
        let mut a = Accumulator::default();
        let f = a.frame(sp(), 0.1, 50.0, false);
        assert_eq!(f.steps, 3);
        assert_eq!(f.dropped_s, 2.0);
    }

    #[test]
    fn saturated_beyond_1_s_falls_one_notch_within_2_s() {
        // 14 fps at ×50: 3,57 s due per frame, saturated.
        let mut a = Accumulator::default();
        let mut t = 0.0;
        let mut fell = None;
        while t < 3.0 {
            let f = a.frame(sp(), 1.0 / 14.0, 50.0, false);
            t += 1.0 / 14.0;
            if f.fallback {
                fell = Some(t);
                break;
            }
        }
        let t = fell.expect("fallback");
        assert!(t > 1.0 && t < 2.0, "{t}");
        // Back to normal frames: no fallback, ever.
        for _ in 0..600 {
            assert!(!a.frame(sp(), 1.0 / 60.0, 20.0, false).fallback);
        }
        // A missing fine tile counts as saturated.
        let mut a = Accumulator::default();
        let fell = (0..120).any(|_| a.frame(sp(), 1.0 / 60.0, 20.0, true).fallback);
        assert!(fell);
    }
}
