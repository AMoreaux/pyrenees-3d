//! Read the existing fatigue gauges once per frame. The simulator still
//! owns speed and recovery. Footprints, sounds and poles share the leg phase.
use glam::Vec3;
use pyren3d_terrain::{
    physio::performance::Fatigue,
    trail_mode::skeleton::{Pose, Rig, WalkFrame},
    vegetation::smoothstep,
};

#[derive(Default)]
pub(crate) struct EffortPose {
    legs: f32,
    cardio: f32,
}

impl EffortPose {
    pub fn new(fatigue: Fatigue) -> Self {
        Self {
            legs: smoothstep(0.08, 0.9, fatigue.legs as f32),
            cardio: smoothstep(0.1, 0.85, fatigue.cardio as f32),
        }
    }

    /// Take up to 10% shorter steps at the same speed.
    pub fn cadence(&self) -> f64 {
        1. / (1. - 0.1 * f64::from(self.legs))
    }

    pub fn walk_pace(&self, rig: &Rig, speed: f64, slope: f64, multiplier: f64) -> (f64, f32) {
        let (pace, stride) = WalkFrame::pace(rig, speed, slope, multiplier);
        if self.legs == 0. {
            return (pace, stride);
        }
        // Reuse the walker's cadence limits, including accelerated time.
        // Only shorten the step by the increase the clip can actually take.
        let (quick, _) = WalkFrame::pace(rig, speed, slope, multiplier * self.cadence());
        (quick, stride * (pace / quick) as f32)
    }

    /// Only affect the unfitted part of the clip, before foot IK. The
    /// planted walk uses its stride in metres instead of these rotations.
    pub fn shorten(&self, rig: &Rig, pose: &mut Pose, weight: f32) {
        let amount = 0.1 * self.legs * weight;
        if amount <= 0. {
            return;
        }
        for (i, name) in rig.names.iter().enumerate() {
            if matches!(name.as_str(), "thigh_l" | "thigh_r" | "calf_l" | "calf_r") {
                pose.r[i] = pose.r[i].slerp(rig.rest.r[i], amount).normalize();
            }
        }
    }

    /// Sink into each loaded knee before solving the soles. Keep this
    /// visible when the accelerated walk is already at its cadence limit.
    pub fn compression(&self, angle: f32, weight: f32) -> f32 {
        self.legs * weight * (0.014 + 0.006 * (2. * angle).cos())
    }

    /// Degrees forward. The additional lean transfers weight to both grips
    /// over the same walk-to-idle blend that settles the feet.
    pub fn lean(&self, weight: f32, rest: f32) -> f32 {
        (3.8 * self.legs + 1.2 * self.cardio) * weight + 4. * rest
    }
}

/// Bring both tips down in front of the boots. Follow the actual slope
/// under each shaft during the transition, even on a cross slope.
pub(crate) fn rest_tips(
    mut tips: [Vec3; 2],
    rest: f32,
    slope: f32,
    ground: impl Fn(f32, f32) -> f32,
) -> [Vec3; 2] {
    if rest > 0. {
        let z = 0.27 - 0.13 * (slope / 22.).clamp(-1., 1.);
        for (tip, side) in tips.iter_mut().zip([1., -1.]) {
            let lift = if rest < 1. {
                (tip.y - ground(tip.x, tip.z)).max(0.) * (1. - rest)
            } else {
                0.
            };
            *tip = tip.lerp(Vec3::new(side * 0.37, 0., z), rest);
            tip.y = ground(tip.x, tip.z) + lift;
        }
    }
    tips
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyren3d_terrain::trail_mode::{anim::target_weights, glb::parse_glb};

    fn rig() -> Rig {
        Rig::from_glb(&parse_glb(include_bytes!("../assets/runner.glb")).unwrap()).unwrap()
    }

    fn tired(load: f64) -> EffortPose {
        EffortPose::new(Fatigue {
            legs: load,
            cardio: load,
            ..Default::default()
        })
    }

    #[test]
    fn shorter_steps_keep_the_travel_and_the_walkers_rate_limit() {
        let rig = rig();
        let normal = WalkFrame::pace(&rig, 1., 15., 1.);
        let fast = WalkFrame::pace(&rig, 1., 15., 4.);
        assert_eq!(tired(0.).walk_pace(&rig, 1., 15., 1.), normal);
        let mut last = normal;
        for load in [0.2, 0.5, 0.8, 1.] {
            let effort = tired(load);
            let step = effort.walk_pace(&rig, 1., 15., 1.);
            assert!(step.0 > last.0 && step.1 < last.1);
            let travel = |(rate, stride): (f64, f32)| rate * f64::from(stride);
            assert!((travel(step) - travel(normal)).abs() < 1e-6);
            assert_eq!(effort.walk_pace(&rig, 1., 15., 4.), fast);
            last = step;
        }
    }

    #[test]
    fn weary_jog_has_less_reach_before_foot_ik_without_retiming_one_leg() {
        let rig = rig();
        let mut fresh = 0.;
        let mut weary = 0.;
        for frame in 0..24 {
            let mut pose = rig.blend(target_weights(3., 0.), [frame as f32 / 24.; 4]);
            let original = pose.clone();
            tired(0.).shorten(&rig, &mut pose, 1.);
            tired(1.).shorten(&rig, &mut pose, 0.);
            assert_eq!(pose, original);
            let span = |pose: &Pose| {
                let [a, b] = rig.ankles(pose);
                (a.z - b.z).abs()
            };
            fresh += span(&pose);
            tired(1.).shorten(&rig, &mut pose, 1.);
            weary += span(&pose);
            assert_eq!(pose.t, original.t);
        }
        assert!(weary < fresh * 0.98 && weary > fresh * 0.8);
    }

    #[test]
    fn steep_fitted_walk_reaches_each_thigh_without_displacing_a_sole() {
        use glam::Mat4;
        use pyren3d_terrain::trail_mode::skeleton::WalkContacts;
        let rig = rig();
        let effort = tired(1.);
        let mut contacts = WalkContacts::default();
        let mut reached = [false; 2];
        let slope = 27.;
        let (_, stride) = effort.walk_pace(&rig, 0.44, slope, pyren3d_terrain::aventure::SPEED);
        for frame in 0..24 {
            let phase = frame as f32 / 24.;
            let weights = target_weights(0.8, slope);
            let mut pose = rig.blend(weights, [phase; 4]);
            let angle = std::f32::consts::TAU * phase;
            let load = effort.compression(angle, 1.);
            assert!(load > 0. && load <= 0.021);
            rig.apply_posture(&mut pose, -load, -effort.lean(1., 0.));
            let z = phase * stride;
            let grade = (slope as f32).to_radians().tan();
            contacts.fit(
                &rig,
                &mut pose,
                WalkFrame {
                    model: Mat4::from_translation(Vec3::new(0., z * grade, z)),
                    phase,
                    dt: 1. / 40.,
                    stride,
                },
                |_, z| z * grade,
            );
            let feet = rig.ankles(&pose);
            let hands = [0, 1].map(|i| rig.palm(&pose, i).unwrap());
            rig.uphill_push(&mut pose, weights.climb as f32);
            assert_eq!(rig.ankles(&pose), feet);
            for (i, knee) in ["calf_l", "calf_r"].iter().enumerate() {
                let j = rig.names.iter().position(|name| name == knee).unwrap();
                let at = rig.globals(&pose)[j].w_axis.truncate();
                let palm = rig.palm(&pose, i).unwrap();
                reached[i] |= palm.distance(at) < hands[i].distance(at) - 0.05;
            }
        }
        assert_eq!(reached, [true; 2]);
    }

    #[test]
    fn supporting_both_hands_keeps_the_boot_contacts_and_lowers_both_tips() {
        let ground = |x: f32, z: f32| 0.21 * x + 0.25 * z;
        let tips = [Vec3::new(0.44, 0.2, 0.), Vec3::new(-0.4, 0.1, -0.5)];
        assert_eq!(rest_tips(tips, 0., 16., ground), tips);
        let planted = rest_tips(tips, 1., 16., ground);
        for (i, point) in planted.iter().enumerate() {
            assert!(point.z > 0.);
            assert_eq!(point.y, ground(point.x, point.z));
            let mid = rest_tips(tips, 0.5, 16., ground)[i];
            assert!(mid.y > ground(mid.x, mid.z));
        }
        let rig = rig();
        let mut pose = rig.blend(target_weights(0., 16.), [0.; 4]);
        let feet = rig.ankles(&pose);
        assert!(tired(0.5).lean(1., 0.) < tired(1.).lean(1., 0.));
        assert_eq!(tired(1.).lean(0., 0.), 0.);
        rig.apply_posture(&mut pose, 0., -tired(1.).lean(1., 1.));
        rig.plant_poles(&mut pose, planted, 1.12, 16., 0.5);
        assert_eq!(rig.ankles(&pose), feet);
        for (i, point) in planted.iter().enumerate() {
            let grip = rig.palm(&pose, i).unwrap();
            assert!((grip.distance(*point) - 1.12).abs() < 0.1);
        }
    }
}
