//! Contact targets are calculated after locomotion, foot IK and head motion.
//! The item uses the *resulting* palm, even at the limit of the arm's reach.
use super::*;
use std::f32::consts::FRAC_PI_2;

impl Details {
    pub(in crate::outfit) fn takes_flask(self, side: f32) -> bool {
        if (side > 0.) == (self.hand == 0) {
            self.item.kind == "trail-flask"
        } else {
            self.second.kind == "trail-flask"
        }
    }

    pub(in crate::outfit) fn carries(self, id: &str) -> bool {
        !id.is_empty() && (self.item.id == id || self.second.id == id)
    }
}

fn article(id: &'static str) -> Article {
    Pack::public_model(id)
        .map(|(id, kind, capacity)| Article { id, kind, capacity })
        .unwrap_or_default()
}

impl Motion {
    fn details(self, look: &Outfit) -> Details {
        let act = self.action;
        let mut item = article(act.id);
        let mut second = Article::default();
        match act.gesture {
            Act::Drink if act.slot == "hose" => item.kind = "hose",
            Act::Cup => item.kind = "cup",
            Act::Eat if act.id == "banane" => item.kind = "banana",
            Act::Drink | Act::Fill if look.adventure.is_none() => item.kind = "trail-flask",
            Act::Light => item = Article::default(), // Already attached to the head.
            Act::Mix => {
                if act.id == "pastille-eau" {
                    item.id = act.id;
                    item.kind = "tablet";
                }
                if act.target != act.id
                    && look.poles != Place::On
                    && look.axe != Place::On
                    && look.adventure.is_none_or(|a| {
                        let other = a.hands[1 - self.hand()].id;
                        other.is_empty() || other == act.target
                    })
                {
                    second = article(act.target);
                    if look.adventure.is_none() && look.flasks > 0 && !second.id.is_empty() {
                        second.kind = "trail-flask";
                    }
                }
            }
            Act::Move => {
                // A tool already rigged to the walking joints keeps its shaft.
                if (item.kind == "poles" && look.poles == Place::On)
                    || (item.kind == "axe" && look.axe == Place::On)
                    || (item.kind == "crampons" && look.spikes == Place::On)
                    || (item.kind == "bag" && look.pack)
                {
                    item = Article::default();
                }
            }
            _ => {}
        }
        Details {
            item,
            second,
            hand: self.hand(),
            opening: if self.quick() { "" } else { act.slot },
        }
    }

    pub fn prepare(self, look: &mut Outfit) {
        let act = self.action;
        look.handling = Some(self.details(look));
        if let Some(a) = look.adventure.as_mut() {
            if self.lift() > 0. {
                for attached in [
                    &mut a.strapped_spikes,
                    &mut a.strapped_poles,
                    &mut a.strapped_axe,
                ] {
                    if *attached == act.id {
                        *attached = "";
                    }
                }
            }
        }
    }

    fn pocket(self, slot: &str, look: Outfit) -> Vec3 {
        let side = self.side();
        match slot {
            "pocket" | "flaskright" => {
                let s = if slot == "pocket" { 1. } else { -1. };
                look.adventure
                    .map_or(v(s * 0.107, 1.341, 0.13), |a| a.flask_anchor(s))
            }
            "jacket" => v(0.085, 1.31, 0.15),
            "coatleft" => v(0.154, 1.133, 0.105),
            "coatright" => v(-0.154, 1.133, 0.105),
            "shortleft" => v(0.187, 0.927, 0.046),
            "shortright" => v(-0.187, 0.927, 0.046),
            "shortback" | "bag" | "rear" => v(side * 0.106, 1.015, -0.164),
            "sideleft" => v(0.181, 1.17, -0.158),
            "sideright" => v(-0.181, 1.17, -0.158),
            "strap" => v(side * 0.181, 1.26, -0.158),
            "cup" => v(side * 0.345, 1.043, 0.36),
            "worn" => v(side * 0.115, 1.355, 0.15),
            _ => v(side * 0.082, 1.073, 0.159),
        }
    }

    // Use the same lift and swallow as the prop. Moving a closed bar
    // between pockets must not trigger a bite.
    pub(in crate::outfit) fn taste(self) -> (f32, f32) {
        let near = ease(0.72, 0.99, self.lift()) * self.weight();
        match self.action.gesture {
            Act::Drink | Act::Cup => (near * (0.76 + 0.24 * self.swallow()), 0.),
            Act::Eat => (0., near * (1. - 0.68 * self.swallow())),
            Act::Care if self.action.id == "electrolytes" => (0., near),
            _ => (0., 0.),
        }
    }

    fn swallow(self) -> f32 {
        let t = self.progress();
        ease(0.45, 0.52, t) - ease(0.55, 0.63, t)
    }

    // Axis pointing from grip to neck. Raise the bottom while the mouth
    // stays in contact with the spout, then turn upright before stowing.
    fn turn(self, item: Article) -> Quat {
        let s = self.side();
        let lift = self.lift();
        let tilt = match self.action.gesture {
            Act::Drink => 1.41 + 0.32 * self.swallow(),
            Act::Cup => 1.06 + 0.32 * self.swallow(),
            Act::Eat => 1.145 + 0.11 * self.swallow(),
            Act::Mix => 2.67 + 0.085 * (self.progress() * 74.).sin(),
            Act::Fill => -0.52,
            Act::Gps => 0.63,
            Act::Battery | Act::Light => 1.2,
            Act::Sight => FRAC_PI_2,
            _ => 0.18,
        };
        let yaw = match self.action.gesture {
            Act::Drink | Act::Cup | Act::Eat => s * 0.28,
            Act::Gps => std::f32::consts::PI,
            Act::Mix => s * 1.17,
            _ => s * 0.72,
        };
        let bar = item.kind == "food"
            && pyren3d_terrain::catalogue::bundled()
                .get(item.id)
                .and_then(|e| e.alimentation.as_ref())
                .is_some_and(|f| f.forme == "barre");
        let roll = if bar { s * FRAC_PI_2 } else { 0. };
        Quat::from_rotation_y(yaw * lift)
            * Quat::from_rotation_x(-tilt * lift)
            * Quat::from_rotation_z(roll)
    }

    fn lip(self, item: Article) -> Vec3 {
        match item.kind {
            "trail-flask" => Vec3::Y * 0.137,
            "bottle" => Vec3::Y * (0.07 + 0.051 * (item.capacity as f32 / 500.).min(1.3)),
            "cup" => v(0., 0.058, -0.043),
            "food" => {
                let food = pyren3d_terrain::catalogue::bundled()
                    .get(item.id)
                    .and_then(|e| e.alimentation.as_ref());
                match food.map(|f| f.forme.as_str()) {
                    Some("barre") => Vec3::X * self.side() * 0.066,
                    Some("puree") => Vec3::Y * 0.095,
                    _ => Vec3::Y * 0.066,
                }
            }
            _ => Vec3::Y * 0.065,
        }
    }

    // A transfer between the open bag and clothing is one-way. Mirror the
    // path for packing, keeping the fingers at the fabric through release.
    fn transfer(self) -> Option<(&'static str, f32)> {
        let act = self.action;
        if self.quick() || act.gesture != Act::Move {
            return None;
        }
        let (slot, time) = if act.stowing {
            (act.source, self.inside())
        } else {
            (act.target, self.remaining())
        };
        matches!(
            slot,
            "coatleft"
                | "coatright"
                | "shortleft"
                | "shortright"
                | "shortback"
                | "jacket"
                | "waist"
        )
        .then_some((slot, time))
    }

    fn weight(self) -> f32 {
        let t = self.progress();
        if self.quick() {
            if self.action.source == "hand" && self.action.gesture != Act::Move {
                self.lift()
            } else {
                ease(0., 0.19, t) - ease(0.84, 1., t)
            }
        } else if let Some((_, time)) = self.transfer() {
            self.lift()
                .max(ease(0.30, 0.93, time) - ease(1.25, 1.8, time))
        } else {
            self.lift()
        }
    }

    fn mix_at(self, back: Mat4) -> Vec3 {
        let shake = (self.progress() * 54.).sin() * 0.023 * ease(0.67, 0.74, self.progress());
        back.transform_point3(v(-self.side() * 0.072, 1.16 + shake, 0.34))
    }

    pub fn contact(self, rig: &Rig, pose: &mut Pose, look: Outfit) {
        let act = self.action;
        let s = self.side();
        let t = self.progress();
        let lift = self.lift();
        let weight = self.weight();
        if weight <= 0. {
            return;
        }
        if act.slot == "hose" && act.gesture == Act::Drink {
            rig.glance(pose, -0.23 * weight, -0.37 * weight + 0.08 * self.swallow());
            return;
        }

        let details = self.details(&look);
        let item = details.item;
        let pitch = match act.gesture {
            Act::Drink | Act::Cup => {
                0.13 + 0.12 * self.swallow() + if self.quick() { 0. } else { 0.22 }
            }
            Act::Eat => -0.06 + 0.09 * self.swallow(),
            Act::Light | Act::Battery => -0.09,
            Act::Sight => 0.,
            Act::Gps => -0.32,
            Act::Fill | Act::Care => -0.54,
            _ => -0.39,
        };
        let glance = if self.quick() {
            -0.32 * (weight - lift)
        } else {
            0.
        };
        rig.glance(
            pose,
            s * (0.14 * weight - 0.11 * lift),
            glance + pitch * lift,
        );
        let g = rig.globals(pose);
        let skin = |name| {
            rig.names
                .iter()
                .position(|n| n == name)
                .map_or(Mat4::IDENTITY, |i| g[i] * rig.inverse_bind[i])
        };
        let back = skin("spine_03");
        let chest = |x, y, z| back.transform_point3(v(x, y, z));
        let head = |x, y, z| skin("Head").transform_point3(look.on_head(v(x, y, z)));
        let mouth = || skin("Head").transform_point3(look.on_head(portrait::MOUTH));
        let pocket = |slot| {
            let at = self.pocket(slot, look);
            if at.y < 1.05 {
                skin("pelvis").transform_point3(at)
            } else {
                back.transform_point3(at)
            }
        };
        let palm = |left| {
            skin(if left { "hand_l" } else { "hand_r" }).transform_point3(Rig::grip_anchor(left))
        };
        let left = self.hand() == 0;
        let turn = self.turn(item);
        let axis = turn
            * if act.gesture == Act::Eat {
                self.lip(item).normalize()
            } else {
                Vec3::Y
            };
        let prop = match act.gesture {
            Act::Eat | Act::Drink | Act::Cup => mouth() - turn * self.lip(item),
            Act::Light | Act::Battery => head(s * 0.043, 1.693, 0.128),
            Act::Sight => head(s * 0.067, 1.659, 0.175),
            Act::Gps => chest(s * 0.082, 1.366, 0.353),
            Act::Mix => self.mix_at(back) + v(s * 0.05, 0.218, 0.025),
            Act::Care if act.id == "electrolytes" => mouth() - turn * self.lip(item),
            Act::Care if act.id == "creme" => head(s * 0.082, 1.624, 0.093),
            Act::Care => chest(-s * 0.14, 1.165, 0.288),
            Act::Blanket => chest(s * 0.314, 1.398, 0.15),
            Act::Cook => chest(
                s * 0.108 + (t * 22.).cos() * 0.055,
                1.083,
                0.364 + (t * 22.).sin() * 0.055,
            ),
            Act::Fill => chest(s * 0.22, 0.932, 0.336),
            Act::Move if act.source == "hand" && act.target == "hand" => {
                chest(s * 0.042, 1.22, 0.327)
            }
            Act::Move => match article(act.id).kind {
                "lamp" => head(s * 0.052, 1.698, 0.13),
                "jacket" | "top" | "middle" | "bag" => chest(s * 0.138, 1.414, 0.138),
                "shoes" | "crampons" => skin("pelvis").transform_point3(v(s * 0.135, 0.697, 0.33)),
                _ => chest(s * 0.143, 1.22, 0.327),
            },
        };
        let middle = (std::f32::consts::PI * lift).sin();
        let from = if !self.quick() || act.source == "hand" {
            palm(left)
        } else {
            pocket(act.source)
        };
        let to = if act.gesture == Act::Move {
            if act.target == "hand" {
                palm(left)
            } else {
                pocket(act.target)
            }
        } else {
            from
        };
        let arc = if act.consuming {
            v(s * 0.106, 0.02, 0.115)
        } else {
            v(s * 0.09, 0.021, 0.07)
        };
        let target = from.lerp(to, ease(0.45, 0.62, t)).lerp(prop, lift) + arc * middle;
        let end = if let Some((slot, time)) = self.transfer() {
            let at = pocket(slot);
            let across = ease(1.04, 1.94, time);
            let out = (std::f32::consts::PI * across).sin();
            at.lerp(prop, across) + v(at.x.signum() * 0.11, 0.05, 0.08) * out
        } else if (act.source == "hand" && act.gesture != Act::Move) || !self.quick() {
            prop + arc * middle
        } else {
            target
        };
        rig.reach_grip(pose, left, end, axis, weight);
        let support = match act.gesture {
            Act::Mix if !details.second.id.is_empty() => Some(self.mix_at(back)),
            Act::Sight => Some(head(-s * 0.067, 1.659, 0.175)),
            Act::Battery => Some(head(-s * 0.059, 1.688, 0.111)),
            Act::Care if act.id != "electrolytes" && act.id != "creme" => {
                Some(chest(s * 0.036, 1.186, 0.293))
            }
            Act::Blanket => Some(chest(-s * 0.302, 1.381, 0.135)),
            Act::Move if act.source == "hand" && act.target == "hand" => {
                Some(chest(-s * 0.04, 1.22, 0.327))
            }
            _ => None,
        };
        if let Some(other) = support {
            rig.reach_grip(pose, !left, other, Vec3::Y, lift);
        }
    }
}

impl Motion {
    fn visible(self) -> f32 {
        let t = self.progress();
        if self.quick() {
            let take = if self.action.source == "hand" {
                1.
            } else {
                ease(0.13, 0.22, t)
            };
            let replace = if self.action.target == "hand"
                || (self.action.source == "hand" && !self.action.stowing)
            {
                1.
            } else {
                1. - ease(0.79, 0.88, t)
            };
            take * replace
        } else {
            let take = if self.action.source == "hand" {
                1.
            } else {
                ease(0.71, 1.04, self.inside())
            };
            let replace = if self.action.target == "hand" {
                1.
            } else {
                ease(0.58, 0.89, self.remaining())
            };
            let contact = self
                .transfer()
                .map_or(1., |(_, time)| ease(0.88, 1.06, time));
            take * replace * contact
        }
    }

    // Current item, previous tool and the handle of the lowered bag. Keep
    // pressure in pose space so it never invalidates a wardrobe cache key.
    pub(in crate::outfit) fn finger_contact(self, look: Outfit, i: usize) -> (f32, f32, f32) {
        let a = self.action;
        let t = self.progress();
        if self.quick() && a.gesture == Act::Move && a.source == "hand" && a.target == "hand" {
            let transfer = ease(0.43, 0.58, t);
            return if self.hand() == i {
                (1. - transfer, 0., 0.)
            } else {
                (0., transfer, 0.)
            };
        }
        let working = self.hand() == i || a.gesture == Act::Sight;
        let release = if a.gesture == Act::Eat
            && a.source == "hand"
            && look
                .adventure
                .is_some_and(|l| !l.hands.iter().any(|h| h.id == a.id))
        {
            ease(0.59, 0.76, t)
        } else {
            0.
        };
        let take = if working {
            self.visible() * (1. - release)
        } else {
            self.lift()
        };
        if self.quick() {
            let keep = if working && a.gesture == Act::Move && a.target == "hand" {
                0.
            } else if working && a.gesture != Act::Move {
                1. - self.weight()
            } else {
                1.
            };
            (take, keep, 0.)
        } else {
            let arc = self.travel();
            let support = ease(0.14, 0.32, arc) * (0.84 - 0.36 * ease(0.80, 1., arc));
            (take, 1. - ease(0., 0.14, arc), support)
        }
    }

    pub(super) fn props(self, wardrobe: &Wardrobe, look: Outfit, joints: &mut [[f32; 16]; JOINTS]) {
        let Some(details) = look.handling else { return };
        wardrobe.fingers(look, joints, Some(self));
        let act = self.action;
        let hand = details.hand;
        let back = Mat4::from_cols_array(&joints[BAG]);
        let head = Mat4::from_cols_array(&joints[wardrobe.head as usize]);
        let palm = |i: usize| {
            Mat4::from_cols_array(&joints[wardrobe.hands[i]])
                .transform_point3(Rig::grip_anchor(i == 0))
        };
        let lift = self.lift();
        if details.item.kind == "hose" {
            let start = back.transform_point3(v(-0.109, 1.431, 0.119));
            let end = back
                .transform_point3(v(-0.08, 1.514, 0.13))
                .lerp(head.transform_point3(look.on_head(portrait::MOUTH)), lift);
            let dir = end - start;
            joints[ITEM] = Mat4::from_scale_rotation_translation(
                v(1., dir.length().max(0.001), 1.),
                Quat::from_rotation_arc(Vec3::Y, dir.normalize_or(Vec3::Y)),
                start,
            )
            .to_cols_array();
            return;
        }
        let mut pos = palm(hand);
        let other = palm(1 - hand);
        let mut rot = self.turn(details.item);
        let mut show = self.visible();
        if act.gesture == Act::Sight {
            pos = (pos + other) * 0.5;
        }
        let a = look.adventure.unwrap_or_default();
        let pocket = |id| {
            a.pockets
                .iter()
                .position(|p| !p.id.is_empty() && p.id == id)
        };
        let anchor = |i| back.transform_point3(a.flask_anchor(if i == 0 { 1. } else { -1. }));
        let t = self.progress();
        let carry = ease(0.18, 0.23, t) - ease(0.81, 0.86, t);
        // Keep the outside flask in its sleeve until a palm reaches it. An
        // actual transfer finishes at the new slot instead of reversing.
        if self.quick() {
            let flask = matches!(details.item.kind, "bottle" | "trail-flask");
            let sleeve = if flask && matches!(act.source, "pocket" | "flaskright") {
                Some(back.transform_point3(self.pocket(act.source, look)))
            } else {
                None
            };
            let from = sleeve.or_else(|| {
                pocket(act.id)
                    .filter(|_| act.gesture != Act::Move)
                    .map(anchor)
            });
            let to = if act.gesture == Act::Move {
                pocket(act.id).map(anchor)
            } else {
                from
            };
            if let Some(at) = if t < 0.5 { from } else { to } {
                pos = at.lerp(pos, carry);
                rot = Quat::from_mat4(&back).normalize().slerp(rot, carry);
                show = 1.;
            }
            if act.source == "hand" && act.target == "hand" {
                pos = pos.lerp(other, ease(0.45, 0.62, t));
            }
        }
        if act.gesture == Act::Eat
            && act.source == "hand"
            && !a.hands.iter().any(|h| h.id == act.id)
        {
            show *= 1. - ease(0.59, 0.76, t);
        }
        let put = |pos, turn, scale: f32| {
            Mat4::from_scale_rotation_translation(Vec3::splat(scale.max(0.0001)), turn, pos)
                .to_cols_array()
        };
        joints[ITEM] = put(pos, rot, show);
        if !details.second.id.is_empty() {
            let at = if details.second.kind == "trail-flask" {
                Some(back.transform_point3(v(-self.side() * 0.107, 1.341, 0.13)))
            } else {
                pocket(details.second.id).map(anchor)
            };
            let center = at.map_or(other, |p| p.lerp(other, lift));
            let held = a.hands[1 - hand].id == details.second.id;
            let scale = if held || at.is_some() {
                1.
            } else {
                self.visible()
            };
            joints[LEFT + 1 - hand] = put(center, Quat::IDENTITY, scale);
        }
        if self.quick()
            && (look.poles == Place::On
                || (!a.hands[hand].id.is_empty() && a.hands[hand].id != act.id))
            && act.gesture != Act::Move
        {
            // At a serviced stop both hands may have held equipment. Park
            // the working grip by the other one until the action finishes.
            let w = ease(0., 0.17, t) - ease(0.84, 1., t);
            let from = Mat4::from_cols_array(&joints[LEFT + hand]);
            let to = Mat4::from_cols_array(&joints[LEFT + 1 - hand]);
            let at = from
                .w_axis
                .truncate()
                .lerp(to.w_axis.truncate() + v(self.side() * 0.045, 0., 0.02), w);
            let turn = Quat::from_mat4(&from)
                .normalize()
                .slerp(Quat::from_mat4(&to).normalize(), w);
            joints[LEFT + hand] = put(at, turn, 1.);
        }
    }
}
