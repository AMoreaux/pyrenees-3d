//! Runner animation weights: idle, walk, climb (on the walk), run; their
//! 0.25 s transitions, the clip rate and the descent posture. The skeleton
//! side (sampling, blending, IK) is `super::skeleton`.

use super::spec::*;

/// Hermite smoothstep.
pub fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Weights of the four clips; they sum to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimWeights {
    pub idle: f64,
    pub walk: f64,
    pub climb: f64,
    pub run: f64,
}

impl AnimWeights {
    pub const IDLE: AnimWeights = AnimWeights {
        idle: 1.0,
        walk: 0.0,
        climb: 0.0,
        run: 0.0,
    };

    pub fn as_array(self) -> [f64; 4] {
        [self.idle, self.walk, self.climb, self.run]
    }

    fn from_array(a: [f64; 4]) -> Self {
        Self {
            idle: a[0],
            walk: a[1],
            climb: a[2],
            run: a[3],
        }
    }
}

/// Target weights for ground speed `v` (m/s) and slope (degrees, positive
/// climbs): idle below 0.2 m/s, walk to 2.2 m/s, walk → run to 2.6 m/s,
/// run beyond; the climb takes smoothstep(12°, 25°) of the walk.
pub fn target_weights(v: f64, slope_deg: f64) -> AnimWeights {
    if v < IDLE_BELOW_MPS {
        return AnimWeights::IDLE;
    }
    let run = ((v - WALK_UNTIL_MPS) / (RUN_FROM_MPS - WALK_UNTIL_MPS)).clamp(0.0, 1.0);
    let walking = 1.0 - run;
    let climb = smoothstep(CLIMB_FROM_DEG, CLIMB_FULL_DEG, slope_deg);
    AnimWeights {
        idle: 0.0,
        walk: walking * (1.0 - climb),
        climb: walking * climb,
        run,
    }
}

/// Moves the weights toward their target: a full switch takes 0.25 s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightBlender {
    pub current: AnimWeights,
}

impl Default for WeightBlender {
    fn default() -> Self {
        Self {
            current: AnimWeights::IDLE,
        }
    }
}

impl WeightBlender {
    pub fn update(&mut self, target: AnimWeights, dt: f64) -> AnimWeights {
        let step = (dt.max(0.0) / ANIM_BLEND_S).min(1.0);
        let mut w = self.current.as_array();
        let t = target.as_array();
        for (c, t) in w.iter_mut().zip(t) {
            *c += (t - *c).clamp(-step, step);
        }
        let sum: f64 = w.iter().sum();
        if sum > 1e-9 {
            for c in &mut w {
                *c /= sum;
            }
        } else {
            w = t;
        }
        self.current = AnimWeights::from_array(w);
        self.current
    }
}

/// Clip playback rate: `v / v_clip`, kept in 0.6–1.8.
pub fn clip_rate(v: f64, v_clip: f64) -> f64 {
    if v_clip <= 0.0 {
        return 1.0;
    }
    (v / v_clip).clamp(CLIP_RATE_MIN, CLIP_RATE_MAX)
}

/// Cadence factor in an accelerated replay: min(multiplier, 2).
pub fn cadence_factor(multiplier: f64) -> f64 {
    multiplier.clamp(0.0, CADENCE_MULT_CAP).max(1.0)
}

/// Speed the animation reads in Rejeu: the recorded speed, capped at a run
/// beyond 25 km/h (the track is the truth, the body stays a runner).
pub fn animated_track_speed(v: f64) -> f64 {
    if v * 3.6 > FAST_TRACK_KMH {
        TRAIL_SPEED_CAP_MPS
    } else {
        v
    }
}

/// Descent posture target: (pelvis offset m, torso straightening deg).
pub fn descent_posture(slope_deg: f64, moving: bool) -> (f64, f64) {
    if moving && slope_deg < DESCENT_FROM_DEG {
        (DESCENT_PELVIS_M, DESCENT_TORSO_DEG)
    } else {
        (0.0, 0.0)
    }
}

/// Foot IK runs below 4× and not at rest seen from afar.
pub fn ik_enabled(multiplier: f64, idle: bool, camera_distance_m: f64) -> bool {
    multiplier < IK_OFF_FROM_MULT && !(idle && camera_distance_m > IK_REST_FAR_M)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_thresholds() {
        assert_eq!(target_weights(0.1, 0.0), AnimWeights::IDLE);
        let walk = target_weights(1.0, 0.0);
        assert_eq!((walk.walk, walk.run), (1.0, 0.0));
        let mid = target_weights(2.4, 0.0);
        assert!((mid.walk - 0.5).abs() < 1e-9 && (mid.run - 0.5).abs() < 1e-9);
        assert_eq!(target_weights(2.8, 0.0).run, 1.0);
        // Climb on the walk: none at 12°, all at 25°, half at 18.5°.
        assert_eq!(target_weights(1.0, 12.0).climb, 0.0);
        assert!((target_weights(1.0, 18.5).climb - 0.5).abs() < 1e-9);
        assert_eq!(target_weights(1.0, 30.0).climb, 1.0);
        assert_eq!(target_weights(3.0, 30.0).climb, 0.0);
        for v in [0.0, 0.5, 2.3, 4.0] {
            let w = target_weights(v, 20.0).as_array();
            assert!((w.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn transitions_take_a_quarter_second() {
        let mut b = WeightBlender::default();
        let run = target_weights(3.0, 0.0);
        b.update(run, 0.125);
        assert!((b.current.run - 0.5).abs() < 1e-9, "{:?}", b.current);
        b.update(run, 0.125);
        assert!((b.current.run - 1.0).abs() < 1e-9);
    }

    #[test]
    fn clip_rate_and_cadence() {
        assert!((clip_rate(2.8, 3.67) - 2.8 / 3.67).abs() < 1e-12);
        assert_eq!(clip_rate(0.5, 3.67), 0.6);
        assert_eq!(clip_rate(5.0, 0.98), 1.8);
        assert_eq!(cadence_factor(0.5), 1.0);
        assert_eq!(cadence_factor(1.0), 1.0);
        assert_eq!(cadence_factor(64.0), 2.0);
        assert_eq!(animated_track_speed(3.0), 3.0);
        assert_eq!(animated_track_speed(10.0), 5.0);
    }

    #[test]
    fn descent_and_ik_rules() {
        assert_eq!(descent_posture(-20.0, true), (-0.03, 6.0));
        assert_eq!(descent_posture(-10.0, true), (0.0, 0.0));
        assert_eq!(descent_posture(-20.0, false), (0.0, 0.0));
        assert!(ik_enabled(2.0, false, 7.0));
        assert!(!ik_enabled(4.0, false, 7.0));
        assert!(!ik_enabled(1.0, true, 14.0));
        assert!(ik_enabled(1.0, true, 5.0));
    }
}
