//! Small rigid controls in runner.glb bind space. No per-frame vertex edits.
//! The authored pivots are in tools/portrait.py. Only the local player uses
//! the physiological readout. A distant sip only requires the public action.
use super::*;
use crate::blender;
use glam::vec3 as v;
use pyren3d_terrain::vegetation::smoothstep;
use std::f32::consts::TAU;

pub(super) const EYES: u8 = 56;
const BROW_L: u8 = 57;
const BROW_R: u8 = 58;
pub(super) const LIPS: u8 = 59;
pub(super) const TAIL: u8 = 60;
// Same contact point as Rig::mouth, before applying the diorama scale.
pub(super) const MOUTH: Vec3 = v(0., 1.614, 0.115);
pub(super) const ORIGIN: Vec3 = v(0., 1.56, 0.);
pub(super) const SCALE: Vec3 = v(1.39, 1.25, 1.3);

impl Outfit {
    pub(super) fn complexion(self) -> Color {
        self.adventure
            .map_or([149. / 255., 82. / 255., 50. / 255., 0.], |a| a.skin_tone())
    }

    pub(super) fn on_head(self, p: Vec3) -> Vec3 {
        if self.diorama && !self.realistic {
            ORIGIN + (p - ORIGIN) * SCALE
        } else {
            p
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Expression {
    blink: f32,
    strain: f32,
    breath: f32,
    sip: f32,
    bite: f32,
    swing: Vec3,
}

impl Expression {
    pub fn handling(mut self, motion: Option<Handling>) -> Self {
        if let Some(m) = motion {
            (self.sip, self.bite) = m.taste();
        }
        self
    }
}

#[derive(Default)]
pub(crate) struct FaceClock {
    time: f32,
    breathing: f32,
    pose: Expression,
}

impl FaceClock {
    pub fn advance(&mut self, dt: f32, effort: f32, phase: f32, speed: f32) -> Expression {
        if dt <= 0. {
            return self.pose;
        }
        self.time = (self.time + dt) % 12.;
        let blink = [2.4, 6.9, 10.1]
            .into_iter()
            .map(|t| {
                smoothstep(t - 0.075, t, self.time) - smoothstep(t + 0.02, t + 0.13, self.time)
            })
            .fold(0., f32::max);
        let strain = self.pose.strain
            + (smoothstep(0.25, 0.95, effort) - self.pose.strain) * (1. - (-2.5 * dt).exp());
        self.breathing = (self.breathing + dt * (0.25 + 0.55 * strain)).fract();
        let stride = phase * TAU - 0.65;
        let bounce = smoothstep(0., 3., speed);
        self.pose = Expression {
            blink,
            strain,
            breath: strain * (0.62 - 0.38 * (TAU * self.breathing).cos()),
            swing: v(0.18 * (1. - (stride * 2.).cos()), 0., 0.29 * stride.sin()) * bounce,
            ..Default::default()
        };
        self.pose
    }
}

impl Wardrobe {
    pub(super) fn portrait(&self, mesh: &mut GlbMesh, look: Outfit) {
        let skin = look.complexion();
        let [r, g, b, _] = skin;
        let shade = [r * 0.71, g * 0.47, b * 0.52, 0.];
        let hair = look
            .adventure
            .map_or([0.06, 0.027, 0.022, 0.], |a| a.hair_tone());
        let palette = [skin, shade, hair.map(|x| x * 0.6)];
        let mut kit = Kit {
            mesh,
            joint: self.head,
        };
        kit.part(blender::PORTRAIT, Vec3::ZERO, Vec3::ONE, palette);
        kit.joint = EYES;
        kit.part(blender::EYES, Vec3::ZERO, Vec3::ONE, palette);
        kit.joint = LIPS;
        kit.part(blender::LIPS, Vec3::ZERO, Vec3::ONE, palette);
        kit.joint = BROW_L;
        let first = kit.mesh.positions.len();
        kit.part(blender::BROWS, Vec3::ZERO, Vec3::ONE, palette);
        for (p, j) in kit.mesh.positions[first..]
            .iter()
            .zip(&mut kit.mesh.joints[first..])
        {
            if p[0] < 0. {
                j[0] = BROW_R;
            }
        }
    }

    pub fn face(&self, look: Outfit, joints: &mut [[f32; 16]; JOINTS], e: Expression) {
        let head = joints[self.head as usize];
        if e == Expression::default() {
            joints[EYES as usize..=TAIL as usize].fill(head);
            return;
        }
        let mut control = |slot: u8, pivot, scale, rot, delta| {
            joints[slot as usize] = (Mat4::from_cols_array(&head)
                * Mat4::from_scale_rotation_translation(scale, rot, look.on_head(pivot + delta))
                * Mat4::from_translation(-look.on_head(pivot)))
            .to_cols_array();
        };
        control(
            EYES,
            v(0., 1.663, 0.),
            v(1., (1. - 0.94 * e.blink) * (1. - 0.18 * e.strain), 1.),
            Quat::IDENTITY,
            Vec3::ZERO,
        );
        for (slot, side) in [(BROW_L, 1.), (BROW_R, -1.)] {
            control(
                slot,
                v(side * 0.034, 1.687, 0.11),
                Vec3::ONE,
                Quat::from_rotation_z(side * 0.19 * e.strain),
                Vec3::Y * (-0.004 * e.strain - 0.0015 * e.blink),
            );
        }
        let open = e.breath * (1. - e.sip.max(e.bite)) + e.bite + 0.38 * e.sip;
        control(
            LIPS,
            MOUTH,
            v(1. - 0.47 * e.sip - 0.2 * e.breath, 1. + 1.26 * open, 1.),
            Quat::IDENTITY,
            v(0., -0.001 * open, 0.003 * e.sip),
        );
        control(
            TAIL,
            v(0., 1.7, -0.15),
            Vec3::ONE,
            Quat::from_rotation_x(e.swing.x) * Quat::from_rotation_z(e.swing.z),
            Vec3::ZERO,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyren3d_terrain::trail_mode::glb::parse_glb;

    #[test]
    fn blink_and_effort_stop_when_paused_and_ease_out_at_rest() {
        let mut clock = FaceClock::default();
        let blink = clock.advance(2.4, 1., 0.4, 3.);
        assert!(blink.blink > 0.98 && blink.strain > 0.95 && blink.breath > 0.2);
        assert!(blink.swing.length() > 0.1);
        assert_eq!(blink, clock.advance(0., 0., 0., 0.));
        let relaxed = clock.advance(2., 0., 0., 0.);
        assert_eq!(relaxed.blink, 0.);
        assert!(relaxed.strain < 0.02);
        assert_eq!(relaxed.swing, Vec3::ZERO);
    }

    #[test]
    fn portrait_follows_the_skull_and_resets_on_a_cache_hit() {
        let glb = parse_glb(include_bytes!("../../assets/runner.glb")).unwrap();
        let rig = Rig::from_glb(&glb).unwrap();
        let mut wardrobe = Wardrobe::new(&rig, &glb.meshes[0]).unwrap();
        let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
        let head = Mat4::from_rotation_translation(Quat::from_rotation_y(0.8), Vec3::X);
        joints[wardrobe.head as usize] = head.to_cols_array();
        let mut look = Outfit::trail_vest();
        for diorama in [false, true] {
            look.diorama = diorama;
            let mesh = wardrobe.update(look, &mut joints, |_, _| 0.).unwrap();
            for control in EYES..=LIPS {
                assert!(mesh.joints.iter().any(|j| j[0] == control));
            }
            let mut clock = FaceClock::default();
            wardrobe.face(look, &mut joints, clock.advance(2.4, 1., 0.1, 2.));
            let eyes = Mat4::from_cols_array(&joints[EYES as usize]);
            let eye = look.on_head(v(0.031, 1.663, 0.11));
            assert!(
                eyes.transform_point3(eye)
                    .distance(head.transform_point3(eye))
                    < 0.0001
            );
            assert!(eyes.y_axis.length() < 0.08);
            assert_ne!(joints[BROW_L as usize], joints[BROW_R as usize]);
            assert!(
                Mat4::from_cols_array(&joints[LIPS as usize])
                    .y_axis
                    .length()
                    > 1.2
            );
            assert!(wardrobe.update(look, &mut joints, |_, _| 0.).is_none());
            assert!(joints[EYES as usize..=TAIL as usize]
                .iter()
                .all(|m| *m == head.to_cols_array()));
        }
    }
}
