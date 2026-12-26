//! Blender parts in runner bind space. Roles let the same geometry follow the
//! catalogue's fabric, trim and headlamp state. Only outfit changes decode it.
use super::*;
use crate::blender;

fn linear([r, g, b, _]: [u8; 4]) -> Color {
    let c = |v: u8| {
        let v = f32::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    [c(r), c(g), c(b), 0.]
}

impl Kit<'_> {
    pub(super) fn part(&mut self, data: &[u8], anchor: Vec3, scale: Vec3, palette: [Color; 3]) {
        self.shaped_part(data, palette, |p| anchor + p * scale);
    }

    pub(super) fn trail_flask(&mut self, anchor: Vec3, fold: Compression) {
        self.shaped_part(blender::FLASK, [TEAL, BLUE, ICE], |p| {
            anchor + fold.flask(p)
        });
    }

    pub(super) fn shaped_part(
        &mut self,
        data: &[u8],
        palette: [Color; 3],
        shape: impl Fn(Vec3) -> Vec3,
    ) {
        let mut last = None;
        for (points, finish) in blender::triangles(data) {
            let [a, b, c] = points.map(&shape);
            let normal = (b - a).cross(c - a).normalize();
            let color = match last {
                Some((prev, color)) if prev == finish => color,
                _ => {
                    let color = match finish[3] {
                        1..=3 => palette[finish[3] as usize - 1],
                        _ => linear(finish),
                    };
                    last = Some((finish, color));
                    color
                }
            };
            let start = self.mesh.positions.len() as u32;
            for p in [a, b, c] {
                self.vertex(p, normal, color);
            }
            self.mesh.indices.extend([start, start + 1, start + 2]);
        }
    }

    pub(super) fn pole(&mut self, drop: f32, color: Color) {
        self.part(
            blender::POLE,
            Vec3::ZERO,
            Vec3::new(1., drop / 1.12, 1.),
            [color, LIME, ICE],
        );
    }

    pub(super) fn axe(&mut self, p: Vec3, packed: bool, length: f32, color: Color) {
        let flip = if packed { -1. } else { 1. };
        self.part(
            blender::AXE,
            p,
            Vec3::new(flip, flip * length / 0.60, 1.),
            [color, ICE, ICE],
        );
    }

    pub(super) fn crampon(&mut self, x: f32, color: Color) {
        self.part(blender::SPIKES, Vec3::X * x, Vec3::ONE, [color, RED, ICE]);
    }
}

impl Wardrobe {
    pub(super) fn runner_details(&self, m: &mut GlbMesh, outfit: Outfit) {
        let mut kit = Kit {
            mesh: m,
            joint: self.head,
        };
        if outfit.adventure.is_none_or(|a| a.has_cap()) {
            kit.part(blender::CAP, Vec3::ZERO, Vec3::ONE, [INK, YELLOW, ICE]);
        }
        if outfit.adventure.is_none() {
            kit.part(blender::SHADES, Vec3::ZERO, Vec3::ONE, [TEAL, YELLOW, ICE]);
            if let Some(wrist) = self.names.iter().position(|name| name == "lowerarm_l") {
                kit.joint = wrist as u8;
                kit.part(
                    blender::WATCH,
                    Vec3::new(0.667, 1.44, -0.064),
                    Vec3::ONE,
                    [TEAL, YELLOW, ICE],
                );
            }
        }
        // Bare feet are a real starting state in Adventure.
        if outfit.detail_mask() & 2 == 0 {
            return;
        }
        let palette = outfit
            .adventure
            .map_or([ICE, TEAL, INK], |a| a.shoe_palette());
        for (i, &foot) in self.feet.iter().enumerate() {
            kit.joint = foot;
            let start = kit.mesh.positions.len();
            let x = if i == 0 { 0.096 } else { -0.096 };
            kit.part(blender::SHOE, Vec3::X * x, Vec3::ONE, palette);
            if let Some(toe) = self.names.iter().position(|n| n == ["ball_l", "ball_r"][i]) {
                // Both sides of a shared edge get identical weights, even
                // where the sole and upper have separate material vertices.
                for k in start..kit.mesh.positions.len() {
                    let t = ((kit.mesh.positions[k][2] - 0.084) / 0.066).clamp(0., 1.);
                    kit.mesh.weights[k] = [1. - t, t, 0., 0.];
                    kit.mesh.joints[k][1] = toe as u8;
                }
            }
        }
    }
}

#[test]
fn trail_shoes_bend_with_the_toes_and_the_watch_follows_the_wrist() {
    use pyren3d_terrain::trail_mode::glb::parse_glb;
    let glb = parse_glb(include_bytes!("../../assets/runner.glb")).unwrap();
    let rig = Rig::from_glb(&glb).unwrap();
    let mut wardrobe = Wardrobe::new(&rig, &glb.meshes[0]).unwrap();
    let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    let look = Outfit::trail_vest();
    let mesh = wardrobe.update(look, &mut joints, |_, _| 0.).unwrap();
    let n = wardrobe.body_vertices();
    assert_eq!(mesh.positions[..n], glb.meshes[0].positions);
    assert_eq!(mesh.weights[..n], glb.meshes[0].weights);
    assert!(mesh.indices.len() / 3 < 12_000);
    let mut wrist = 0;
    let mut hinge = [0; 2];
    let mut toe = [0; 2];
    for i in n..mesh.positions.len() {
        let [first, second, _, _] = mesh.joints[i];
        let weights = mesh.weights[i];
        assert!((weights.iter().sum::<f32>() - 1.).abs() < 1e-6);
        assert!(usize::from(first) < JOINTS);
        if (portrait::EYES..=portrait::TAIL).contains(&first) {
            assert_eq!(weights[0], 1.);
            continue;
        }
        let side = match rig.names[first as usize].as_str() {
            "lowerarm_l" => {
                wrist += 1;
                continue;
            }
            "foot_l" => 0,
            "foot_r" => 1,
            _ => continue,
        };
        assert_eq!(rig.names[second as usize], ["ball_l", "ball_r"][side]);
        assert!(mesh.positions[i][1] >= 0.);
        if weights[1] == 1. {
            toe[side] += 1;
        } else if weights[1] > 0. {
            hinge[side] += 1;
        }
    }
    assert!(wrist > 0 && hinge.iter().chain(&toe).all(|n| *n > 0));
    assert!(wardrobe.update(look, &mut joints, |_, _| 0.).is_none());
}
