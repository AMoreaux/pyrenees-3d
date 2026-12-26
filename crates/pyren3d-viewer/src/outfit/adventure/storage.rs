//! One clock for shoulders, equipment, touch points and short audio grains.
//! Timed actions can be sampled at any tick, including after a reload.
use super::*;
use glam::vec3 as v;
use pyren3d_terrain::{
    aventure::{
        pack::{StorageAction, StorageGesture as Act},
        SPEED,
    },
    sortie::clock::FrameSteps,
    trail_mode::skeleton::Pose,
    vegetation::smoothstep as ease,
};

mod handling;
mod presence;
pub(crate) use presence::RemoteHandling;

mod sequence;
pub(crate) use sequence::StorageClock;
use sequence::{Edge, Transition};

// Quick interactions run on the unaccelerated clock. Timed access below
// remains tied to the simulation, including the fraction at which it started.
fn duration(action: StorageAction) -> f32 {
    match action.gesture {
        Act::Light => 1.1,
        Act::Drink | Act::Cup => 1.95,
        Act::Mix | Act::Battery | Act::Care | Act::Fill | Act::Cook => 2.45,
        _ => 1.65,
    }
}
// These are mesh cache keys, never continuous animation parameters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::outfit) struct Details {
    pub item: Article,
    pub opening: &'static str,
    pub second: Article,
    pub hand: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Motion {
    action: StorageAction,
    time: f32,
    transition: Transition,
}

impl Motion {
    pub(crate) fn from_event((action, fraction): (StorageAction, f32)) -> Self {
        Self {
            action,
            transition: Transition::default(),
            time: fraction.clamp(0., 1.) * duration(action),
        }
    }

    pub(crate) fn resolve_mix(&mut self, pack: &Pack, run: &pyren3d_terrain::sortie::sim::Sortie) {
        if self.action.gesture == Act::Mix {
            pack.resolve_mix(&mut self.action, run);
        }
    }

    pub fn quick(self) -> bool {
        self.action.total == 0
    }
    fn hand(self) -> usize {
        self.action.hand.unwrap_or(1)
    }
    fn side(self) -> f32 {
        if self.hand() == 0 {
            1.
        } else {
            -1.
        }
    }

    fn travel(self) -> f32 {
        let h = self.action.handling.max(1) as f32;
        let up = if self.transition.start == Edge::Back {
            self.time / h
        } else {
            1.
        };
        let down = if self.transition.end == Edge::Back {
            (self.action.total as f32 - self.time) / h
        } else {
            1. - ease(0.16, 1., self.release())
        };
        up.min(down).clamp(0., 1.)
    }

    // With the pack already down, spend the shoulder interval looking
    // through the contents. Keep the swallow at the original midpoint.
    fn search(self, t: f32, edge: Edge) -> f32 {
        let h = self.action.handling as f32;
        if edge == Edge::Back {
            t - h
        } else {
            (t - h).max(t.max(0.) * 2. / (h + 2.))
        }
    }
    fn inside(self) -> f32 {
        self.search(self.time, self.transition.start)
    }
    fn remaining(self) -> f32 {
        self.search(self.action.total as f32 - self.time, self.transition.end)
    }
    fn open(self) -> f32 {
        let start = if self.transition.start == Edge::Open {
            1.
        } else {
            ease(0., 0.78, self.inside())
        };
        let end = if self.transition.end == Edge::Open {
            1. - ease(0., 0.21, self.release())
        } else {
            ease(0., 0.78, self.remaining())
        };
        start.min(end)
    }
    fn progress(self) -> f32 {
        if self.quick() {
            (self.time / duration(self.action)).clamp(0., 1.)
        } else {
            // Reserve enough time for a sip even on the smallest trail pack.
            let span = self.action.total as f32 - 2. * self.action.handling as f32;
            ((self.time - self.action.handling as f32) / span.max(1.)).clamp(0., 1.)
        }
    }

    fn lift(self) -> f32 {
        let t = self.progress();
        if self.quick() {
            let from_hand = self.action.source == "hand";
            let to_hand = self.action.target == "hand";
            let up = if from_hand {
                ease(0., 0.37, t)
            } else {
                ease(0.20, 0.45, t)
            };
            let down = if from_hand || to_hand {
                ease(0.65, 1., t)
            } else {
                ease(0.62, 0.84, t)
            };
            up - down
        } else {
            ease(0.85, 1.85, self.inside()) * ease(0.72, 1.52, self.remaining())
        }
    }

    pub fn sound(self) -> serde_json::Value {
        let (zip, cloth, drop) = if self.quick() {
            let t = self.progress();
            (
                0.,
                if self.action.source == "hand" || self.action.slot == "hose" {
                    0.
                } else {
                    0.65 * (ease(0.09, 0.27, t) - ease(0.34, 0.47, t) + ease(0.67, 0.79, t)
                        - ease(0.8, 0.94, t))
                },
                false,
            )
        } else {
            let arc = self.travel();
            let rub = ease(0.16, 0.38, arc) - ease(0.61, 0.9, arc);
            let search = ease(0.64, 1., self.inside()) - ease(1.62, 2.15, self.inside());
            (
                self.open(),
                rub + search,
                self.transition.start == Edge::Back && (-0.2..0.22).contains(&self.inside()),
            )
        };
        serde_json::json!({"time":self.time,"zip":zip,"cloth":cloth,"drop":drop})
    }

    fn destination(self, back: Mat4, height: f32, ground: f32) -> Mat4 {
        let pivot = v(0., 1.292, -0.147);
        let swing = ease(0.3, 0.95, self.travel());
        if swing == 0. {
            return back;
        }
        let arc = (std::f32::consts::PI * swing).sin();
        let pos = back
            .transform_point3(pivot)
            .lerp(v(0.035, height + ground, 0.615), swing)
            + v(0.53, 0.19, -0.035) * arc;
        let rot = Quat::from_rotation_z(-0.42 * arc)
            * Quat::from_rotation_y(-0.56 * arc)
            * Quat::from_mat4(&back)
                .normalize()
                .slerp(Quat::IDENTITY, swing);
        Mat4::from_rotation_translation(rot, pos - rot * pivot)
    }

    // Place the bag and brace on its rim before the normal foot IK pass.
    // Re-target the working hand afterwards against the final head transform.
    pub fn pose(self, rig: &Rig, pose: &mut Pose, look: Outfit, ground: f32) {
        if self.quick() {
            self.contact(rig, pose, look);
            return;
        }
        let Some(a) = look.adventure else { return };
        let arc = self.travel();
        let grip = ease(0.13, 0.33, arc);
        let down = ease(0.47, 0.94, arc);
        let open = self.open();
        let lift = self.lift();
        let seek = open * (1. - lift);
        let wave = (self.inside() * 9.).sin() * seek;
        // Both hands return to the same neutral handles between pockets,
        // even if the next item requires switching hands.
        let mut working = 1_f32;
        if self.transition.start != Edge::Back {
            working *= ease(0., 0.48, self.inside());
        }
        if self.transition.end != Edge::Back {
            working *= ease(0., 0.48, self.remaining());
        }
        let height = a.bag.height();
        let reach = ease(0., 0.18, arc);
        // The camp pose reaches down to a tent peg. Keep the face clear
        // of a raised lid, especially on the expedition model.
        // Come upright to swallow, then lean back over the pocket to zip it.
        let rise = if self.action.consuming {
            18. * lift
        } else {
            0.
        };
        rig.apply_posture(pose, 0., (6. + height * 12.) * down + rise);
        rig.pack_shelter(pose, 0.88 * down, reach, |back| {
            let bag = self.destination(back, height, ground);
            let rim = bag.transform_point3(match self.action.slot {
                "rear" | "strap" => v(0., 1.33, a.bag.rear(look.load.bag) - 0.01),
                "sideleft" => v(0.157, 1.33, -0.155),
                "sideright" => v(-0.157, 1.33, -0.155),
                _ => v(0., a.bag.top(), -0.155),
            });
            [1., -1.].map(|s| {
                let set_down = v(s * 0.43, 1.088, 0.09);
                let strap = bag.transform_point3(v(s * 0.129, 1.393, 0.143));
                let handle = bag.transform_point3(v(s * 0.122, a.bag.top() - 0.02, -0.152));
                let follow = strap.lerp(handle, ease(if s > 0. { 0.4 } else { 0.52 }, 0.8, arc));
                let work = if s != self.side() {
                    rim + v(s * 0.127, 0.039, 0.014)
                } else {
                    let zip = rim + v(s * (0.117 - 0.193 * open), 0.047, -0.028);
                    let search =
                        rim + v(s * (0.042 - 0.055 * wave), -0.032 + 0.041 * wave.abs(), 0.);
                    zip.lerp(search, open)
                };
                set_down
                    .lerp(follow, grip)
                    .lerp(work, working * ease(0.82, 1., arc))
            })
        });
        rig.glance(pose, 0., -0.42 * down * (1. - lift));
    }
}

impl Motion {
    pub fn camera(self, feet: Vec3, bearing: f32, aspect: f32) -> Option<(Vec3, f32, f32)> {
        if self.quick() {
            return None;
        }
        let down = ease(0.47, 0.94, self.travel());
        let focus = feet
            + Vec3::Y * (0.91 - 0.40 * down)
            + Quat::from_rotation_y(bearing.to_radians()) * Vec3::Z * (0.26 * down);
        Some((
            focus,
            bearing - 110.,
            (2.62 - 0.45 * down).max(1.42 / aspect.max(0.35)),
        ))
    }

    pub fn equipment(
        self,
        wardrobe: &Wardrobe,
        look: Outfit,
        joints: &mut [[f32; 16]; JOINTS],
        ground: impl Fn(f32, f32) -> f32,
    ) {
        let back = Mat4::from_cols_array(&joints[BAG]);
        self.props(wardrobe, look, joints);
        if self.quick() {
            return;
        }
        let Some(a) = look.adventure else { return };
        let Some(details) = look.handling else { return };
        let arc = self.travel();
        let bag = self.destination(back, a.bag.height(), ground(0.035, 0.615));
        joints[BAG] = bag.to_cols_array();
        let loosen = ease(0.21, 0.56, arc);
        joints[STRAPS] = (bag
            * Mat4::from_translation(v(0., -0.077, -0.104) * loosen)
            * Mat4::from_scale(v(1. + 0.19 * loosen, 1., 1. - 0.62 * loosen)))
        .to_cols_array();
        let (hinge, turn) = match details.opening {
            "rear" | "strap" => (
                v(0., 1.164, a.bag.rear(look.load.bag) - 0.01),
                Quat::from_rotation_x(-0.88 * self.open()),
            ),
            "sideleft" | "sideright" => (
                v(0., 1.16, -0.155),
                Quat::from_rotation_z(
                    if details.opening == "sideleft" {
                        -0.42
                    } else {
                        0.42
                    } * self.open(),
                ),
            ),
            _ => (
                v(
                    0.,
                    a.bag.top() - 0.077,
                    a.bag.lid_z() + 0.87 * a.bag.depth(look.load.bag),
                ),
                Quat::from_rotation_x(1.17 * self.open()),
            ),
        };
        joints[FLAP] = (bag
            * Mat4::from_translation(hinge)
            * Mat4::from_quat(turn)
            * Mat4::from_translation(-hinge))
        .to_cols_array();
        for (i, side) in [1., -1.].into_iter().enumerate() {
            if a.poles.is_empty() && a.hands[i].id.is_empty() {
                continue;
            }
            if details.carries(a.hands[i].id)
                || (!details.second.id.is_empty() && i != details.hand)
            {
                continue;
            }
            let held = Mat4::from_cols_array(&joints[LEFT + i]);
            let x = side * 0.46;
            let y = ground(x, 0.07);
            let length = if !a.poles.is_empty() {
                a.pole_drop()
            } else if a.hands[i].kind == "axe" {
                length(a.axe, 0.6)
            } else {
                0.14
            };
            let w = ease(0., 0.18, arc);
            let pos = v(x, y + length, 0.07);
            let rot = Quat::from_mat4(&held)
                .normalize()
                .slerp(Quat::from_rotation_z(-side * 0.055), w);
            joints[LEFT + i] =
                Mat4::from_rotation_translation(rot, held.w_axis.truncate().lerp(pos, w))
                    .to_cols_array();
        }
    }
}
