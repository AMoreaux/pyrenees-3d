//! Skin the original glove-free hands once. The artist's wrist pose and the
//! object anchor stay unchanged. Twelve short virtual bones per wrist follow
//! the final IK, including on frames when the wardrobe reuses its GPU mesh.
use super::*;
use pyren3d_terrain::vegetation::smoothstep;

const START: usize = 32;
const PER_HAND: usize = 12;
// Centre of the proximal knuckles, then the four sets of middle and distal
// phalanges, measured in the bind pose of runner.glb (+X is the left hand).
const KNUCKLE: f32 = 0.852;
const DIGITS: [[f32; 2]; 4] = [
    [0.898, 0.946],
    [0.901, 0.949],
    [0.895, 0.943],
    [0.885, 0.930],
];

// Camp interactions free both hands in Appearance even when an equipped
// tool remains in the player's inventory (Outfit::free_hands).
fn resting(look: &Outfit, i: usize) -> &'static str {
    if let Some(a) = &look.adventure {
        if !a.poles.is_empty() {
            "shaft"
        } else if i == 1 && !a.axe.is_empty() && a.hands[0].kind != "axe" {
            "axe"
        } else {
            a.hands[i].kind
        }
    } else if look.poles == Place::On || (look.axe == Place::On && i == 1) {
        "shaft"
    } else {
        ""
    }
}

fn active(look: &Outfit) -> bool {
    look.handling.is_some() || (0..2).any(|i| !resting(look, i).is_empty())
}

fn radius(kind: &str) -> f32 {
    match kind {
        "" | "hose" => 0.,
        "bottle" | "trail-flask" => 0.040,
        "cup" => 0.047,
        "gps" | "binoculars" => 0.029,
        "food" | "tablet" | "battery" | "care" => 0.015,
        _ => 0.021,
    }
}

// One shared palm, a common row of knuckles, two independent hinges per
// finger and an opposing thumb. Keep the existing forearm blend at the wrist.
fn bones([x, y, z]: [f32; 3], wrist: u8, first: u8) -> ([u8; 4], [f32; 4]) {
    let x = x.abs();
    let w = smoothstep(0.755, 0.776, x);
    let (a, b, t) = if z > -0.038 && y < 1.412 {
        (10, 11, smoothstep(0.810, 0.865, x))
    } else if x < KNUCKLE {
        (0, 1, smoothstep(0.816, KNUCKLE, x))
    } else {
        let digit = [-0.047, -0.073, -0.097].partition_point(|cut| z < *cut);
        let [mid, tip] = DIGITS[digit];
        let joint = 2 + digit as u8 * 2;
        if x < mid {
            (1, joint, smoothstep(KNUCKLE, mid, x))
        } else {
            (joint, joint + 1, smoothstep(mid, tip, x))
        }
    };
    (
        [first + a, first + b, wrist, 0],
        [w * (1. - t), w * t, 1. - w, 0.],
    )
}

impl Wardrobe {
    pub(in crate::outfit) fn grip(&self, mesh: &mut GlbMesh, look: Outfit) {
        if !active(&look) {
            return;
        }
        for (i, &p) in self.original.positions.iter().enumerate() {
            if p[0].abs() <= 0.755 {
                continue;
            }
            let side = usize::from(p[0] < 0.);
            let wrist = self.hands[side] as u8;
            if self.original.joints[i][0] != wrist {
                continue;
            }
            let first = (START + PER_HAND * side) as u8;
            (mesh.joints[i], mesh.weights[i]) = bones(p, wrist, first);
        }
    }

    pub(in crate::outfit) fn fingers(
        &self,
        look: Outfit,
        joints: &mut [[f32; 16]; JOINTS],
        motion: Option<storage::Motion>,
    ) {
        if !active(&look) {
            return;
        }
        for (i, &wrist) in self.hands.iter().enumerate() {
            let resting = resting(&look, i);
            let using = look.handling.map_or("", |d| {
                if i == d.hand || d.item.kind == "binoculars" {
                    d.item.kind
                } else {
                    d.second.kind
                }
            });
            let (take, keep, support) = motion.map_or((1., 1., 0.), |m| m.finger_contact(look, i));
            let grip = Rig::grip_anchor(i == 0);
            let mut anchor = grip;
            let (mut r, mut pressure) = if keep > 0. && radius(resting) > 0. {
                if look.adventure.is_some() && resting == "shaft" {
                    anchor = Vec3::new(grip.x.signum() * 0.835, 1.399, -0.062);
                }
                (radius(resting), keep)
            } else {
                (0.021, support)
            };
            // Transfer pressure from the handle to the item without snapping
            // the knuckles to a new radius or overriding the supporting hand.
            if radius(using) > 0. {
                r += (radius(using) - r) * take;
                pressure += (1. - pressure) * take;
                anchor = anchor.lerp(grip, take);
            }
            let hand = Mat4::from_cols_array(&joints[wrist]);
            let first = START + PER_HAND * i;
            pose_hand(
                &mut joints[first..first + PER_HAND],
                hand,
                anchor,
                r,
                pressure,
            );
        }
    }
}

fn pose_hand(out: &mut [[f32; 16]], hand: Mat4, anchor: Vec3, radius: f32, pressure: f32) {
    if pressure <= 0. {
        out.fill(hand.to_cols_array());
        return;
    }
    let side = anchor.x.signum();
    let w = pressure.clamp(0., 1.);
    let joint = |x: f32, y: f32, dx: f32, dy: f32, angle: f32, pad: f32, dz: f32| {
        let from = Vec3::new(x * side, y, 0.);
        let to = Vec3::new(dx * side, dy, dz);
        let rotation = Quat::from_rotation_z(-side * angle);
        (hand
            * Mat4::from_scale_rotation_translation(
                Vec3::new(1., pad, 1.),
                rotation,
                to - rotation * (from * Vec3::new(1., pad, 1.)),
            ))
        .to_cols_array()
    };
    let ax = anchor.x.abs();
    let ay = anchor.y;
    let palm = 1.434;
    out[0] = joint(
        ax,
        palm,
        ax,
        palm + w * (ay + radius + 0.032 - palm),
        0.,
        1.,
        0.,
    );
    // The spine of the finger follows a circular arc around the item.
    // The fingertip pad flattens slightly on contact. Relax the outside
    // fingers first on release, without shifting the wrist or the prop.
    let bend = |x: f32, extra: f32, close: f32, pad: f32| {
        let distance = x - ax;
        let theta = distance * close / (radius + 0.013).max(0.044);
        let (sin, cos) = theta.sin_cos();
        let r = radius + 0.013 + extra;
        let scale = 1. + close * (r / (radius + 0.013).max(0.044) - 1.);
        let length = distance * scale;
        let (along, below) = if theta.abs() < 0.0001 {
            (1., 0.)
        } else {
            (sin / theta, (cos - 1.) / theta)
        };
        let tx = ax + length * along;
        let ty = palm + close * (ay + r - palm) + length * below;
        joint(x, palm, tx, ty, theta, 1. - pad * close, 0.)
    };
    out[1] = bend(KNUCKLE, 0.010, w, 0.);
    for (i, [mid, tip]) in DIGITS.into_iter().enumerate() {
        let close = w + (0.34 - 0.18 * i as f32) * w * (1. - w);
        out[2 + 2 * i] = bend(mid, 0., close, 0.2);
        out[3 + 2 * i] = bend(tip, -0.002, close, 0.2);
    }
    out[10] = joint(
        0.810,
        1.395,
        0.810 + w * (ax - radius - 0.023 - 0.810),
        1.395 + w * (ay + 0.003 - 1.395),
        0.06 * w,
        1.,
        -0.013 * w,
    );
    out[11] = joint(
        0.869,
        1.362,
        0.869 + w * (ax - 0.012 - 0.869),
        1.362 + w * (ay - radius - 0.020 - 1.362),
        -0.1 * w,
        1.,
        -0.035 * w,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyren3d_terrain::trail_mode::glb::parse_glb;

    fn skin(mesh: &GlbMesh, joints: &[[f32; 16]; JOINTS], i: usize) -> Vec3 {
        let p = Vec3::from_array(mesh.positions[i]);
        mesh.joints[i]
            .iter()
            .zip(mesh.weights[i])
            .map(|(&j, w)| Mat4::from_cols_array(&joints[j as usize]).transform_point3(p) * w)
            .sum()
    }

    #[test]
    fn drinking_closes_then_reopens_the_rotated_hand_without_another_upload() {
        use pyren3d_terrain::aventure::pack::{StorageAction, StorageGesture};
        let glb = parse_glb(include_bytes!("../../../assets/runner.glb")).unwrap();
        let rig = Rig::from_glb(&glb).unwrap();
        let mut model = Wardrobe::new(&rig, &glb.meshes[0]).unwrap();
        let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
        let mut look = Outfit::trail_vest();
        let action = StorageAction {
            gesture: StorageGesture::Drink,
            id: "salomon-soft-flask-500-42",
            slot: "flaskright",
            source: "flaskright",
            target: "",
            hand: Some(1),
            consuming: true,
            stowing: false,
            total: 0,
            handling: 0,
        };
        storage::Motion::from_event((action, 0.)).prepare(&mut look);
        let wrist = Mat4::from_rotation_y(0.7);
        joints[model.hands[1]] = wrist.to_cols_array();
        let mesh = model.update(look, &mut joints, |_, _| 0.).unwrap();
        let i = model
            .original
            .positions
            .iter()
            .position(|p| p[0] < -0.96)
            .unwrap();
        let [open, taking, held, releasing, free] = [0., 0.175, 0.5, 0.835, 1.].map(|t| {
            let motion = storage::Motion::from_event((action, t));
            assert!(model.update(look, &mut joints, |_, _| 0.).is_none());
            motion.equipment(&model, look, &mut joints, |_, _| 0.);
            skin(&mesh, &joints, i)
        });
        assert!(open.distance(wrist.transform_point3(mesh.positions[i].into())) < 1e-5);
        assert!(open.distance(free) < 1e-5 && taking.distance(releasing) < 1e-5);
        assert!(open.distance(taking) > 0.01 && held.distance(taking) > 0.01);
        assert!(open.distance(held) > 0.075);
    }

    #[test]
    fn fingers_follow_the_flask_and_tablet_independently_on_both_sides() {
        let glb = parse_glb(include_bytes!("../../../assets/runner.glb")).unwrap();
        let rig = Rig::from_glb(&glb).unwrap();
        let model = Wardrobe::new(&rig, &glb.meshes[0]).unwrap();
        for hand in [0, 1] {
            for (kind, second, radii) in [
                ("hose", "", [0., 0.]),
                ("trail-flask", "", [0.040, 0.]),
                ("tablet", "bottle", [0.015, 0.040]),
            ] {
                let mut look = Outfit::trail_vest();
                look.handling = Some(storage::Details {
                    item: Article {
                        kind,
                        ..Default::default()
                    },
                    second: Article {
                        kind: second,
                        ..Default::default()
                    },
                    hand,
                    opening: "",
                });
                let mut mesh = model.original.clone();
                model.grip(&mut mesh, look);
                let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
                model.fingers(look, &mut joints, None);
                let mut fingertips = [0; 2];
                for (i, &[x, ..]) in model.original.positions.iter().enumerate() {
                    let other = usize::from((x < 0.) != (hand == 1));
                    let radius = radii[other];
                    if x.abs() <= 0.755 || radius == 0. {
                        assert_eq!(mesh.positions[i], model.original.positions[i]);
                        assert_eq!(mesh.normals[i], model.original.normals[i]);
                    } else {
                        let anchor = Rig::grip_anchor(x > 0.);
                        let delta = skin(&mesh, &joints, i) - anchor;
                        let r = delta.truncate().length();
                        assert!(
                            r >= radius - 1e-5,
                            "index {i} p {:?} r {r}/{radius}",
                            mesh.positions[i]
                        );
                        assert!(Vec3::from_array(mesh.normals[i]).is_finite());
                        if x.abs() > 0.925 {
                            assert!(
                                r <= radius + 0.026 && delta.y < 0.,
                                "index {i} p {:?} delta {delta:?} r {r}/{radius}",
                                mesh.positions[i]
                            );
                            fingertips[other] += 1;
                        }
                    }
                }
                assert_eq!(fingertips.map(|count| count > 0), radii.map(|r| r > 0.));
            }
        }
    }
}
