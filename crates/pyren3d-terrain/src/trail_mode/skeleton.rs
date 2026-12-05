//! The runner's skeleton: clip sampling, blending, the procedural climb and
//! descent adjustments, two-bone foot IK on the DEM, and the joint matrices
//! the vertex shader skins with.
//!
//! Model space is the glTF one: Y up, the runner faces +Z, its left is +X,
//! feet on y = 0, metres.

use glam::{Mat4, Quat, Vec3};

use super::anim::AnimWeights;
use super::glb::{Glb, Track, Trs};
use super::spec::FOOT_TILT_MAX_DEG;

/// The four clips the runner uses, in the order of [`AnimWeights`].
pub const CLIP_NAMES: [&str; 4] = ["Idle_Loop", "Walk_Loop", "Climb_Loop", "Jog_Fwd_Loop"];

#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub speed_mps: f32,
    rot: Vec<Option<Track>>,
    tr: Vec<Option<Track>>,
}

/// A local pose: per joint translation and rotation (scale is 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub t: Vec<Vec3>,
    pub r: Vec<Quat>,
}

#[derive(Clone, Copy, Debug)]
struct Leg {
    thigh: usize,
    calf: usize,
    foot: usize,
}

/// Skeleton and clips of the runner.
#[derive(Clone, Debug)]
pub struct Rig {
    pub names: Vec<String>,
    pub parent: Vec<Option<usize>>,
    pub rest: Pose,
    /// Transform of the nodes above the skeleton (the armature).
    pub base: Mat4,
    pub inverse_bind: Vec<Mat4>,
    /// Clips in [`CLIP_NAMES`] order.
    pub clips: Vec<Clip>,
    order: Vec<usize>,
    pelvis: usize,
    spine: usize,
    legs: [Leg; 2],
}

fn trs_to(trs: &Trs) -> (Vec3, Quat) {
    (Vec3::from(trs.t), Quat::from_array(trs.r).normalize())
}

fn sample_track(track: &Track, time: f32, quat: bool) -> [f32; 4] {
    let n = track.times.len();
    if n == 0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    if n == 1 || time <= track.times[0] {
        return track.values[0];
    }
    if time >= track.times[n - 1] {
        return track.values[n - 1];
    }
    let i = track
        .times
        .partition_point(|&t| t <= time)
        .saturating_sub(1)
        .min(n - 2);
    let (t0, t1) = (track.times[i], track.times[i + 1]);
    let u = if t1 > t0 {
        (time - t0) / (t1 - t0)
    } else {
        0.0
    };
    let (a, b) = (track.values[i], track.values[i + 1]);
    if quat {
        Quat::from_array(a)
            .normalize()
            .slerp(Quat::from_array(b).normalize(), u)
            .to_array()
    } else {
        [
            a[0] + (b[0] - a[0]) * u,
            a[1] + (b[1] - a[1]) * u,
            a[2] + (b[2] - a[2]) * u,
            0.0,
        ]
    }
}

impl Rig {
    pub fn from_glb(glb: &Glb) -> Result<Self, String> {
        let joint_of = |node: usize| glb.joints.iter().position(|&j| j == node);
        let n = glb.joints.len();
        let mut names = Vec::with_capacity(n);
        let mut parent = Vec::with_capacity(n);
        let mut rest = Pose {
            t: Vec::with_capacity(n),
            r: Vec::with_capacity(n),
        };
        let mut base = Mat4::IDENTITY;
        for &node in &glb.joints {
            let gn = glb.nodes.get(node).ok_or("runner.glb: joint node")?;
            names.push(gn.name.clone());
            let p = gn.parent.and_then(joint_of);
            if p.is_none() {
                // Root of the skeleton: what is above it is the armature.
                let mut m = Mat4::IDENTITY;
                let mut up = gn.parent;
                while let Some(a) = up {
                    let node = &glb.nodes[a];
                    let (t, r) = trs_to(&node.trs);
                    m = Mat4::from_scale_rotation_translation(Vec3::from(node.trs.s), r, t) * m;
                    up = node.parent;
                }
                base = m;
            }
            parent.push(p);
            let (t, r) = trs_to(&gn.trs);
            rest.t.push(t);
            rest.r.push(r);
        }
        // Parents before children.
        let mut order = Vec::with_capacity(n);
        let mut placed = vec![false; n];
        while order.len() < n {
            let before = order.len();
            for j in 0..n {
                if !placed[j] && parent[j].is_none_or(|p| placed[p]) {
                    placed[j] = true;
                    order.push(j);
                }
            }
            if order.len() == before {
                return Err("runner.glb: joint cycle".into());
            }
        }
        let find = |name: &str| {
            names
                .iter()
                .position(|n| n == name)
                .ok_or_else(|| format!("runner.glb: joint {name} missing"))
        };
        let leg = |side: &str| -> Result<Leg, String> {
            Ok(Leg {
                thigh: find(&format!("thigh_{side}"))?,
                calf: find(&format!("calf_{side}"))?,
                foot: find(&format!("foot_{side}"))?,
            })
        };
        let mut clips = Vec::new();
        for name in CLIP_NAMES {
            let c = glb
                .clips
                .iter()
                .find(|c| c.name == name)
                .ok_or_else(|| format!("runner.glb: clip {name} missing"))?;
            clips.push(Clip {
                name: c.name.clone(),
                duration: c.duration.max(1e-3),
                speed_mps: c.speed_mps,
                rot: glb.joints.iter().map(|&j| c.rotations[j].clone()).collect(),
                tr: glb
                    .joints
                    .iter()
                    .map(|&j| c.translations[j].clone())
                    .collect(),
            });
        }
        Ok(Rig {
            pelvis: find("pelvis")?,
            spine: find("spine_01")?,
            legs: [leg("l")?, leg("r")?],
            inverse_bind: glb.inverse_bind.iter().map(Mat4::from_cols_array).collect(),
            names,
            parent,
            rest,
            base,
            clips,
            order,
        })
    }

    pub fn joint_count(&self) -> usize {
        self.names.len()
    }

    /// Local pose of clip `c` at `time` (looped).
    pub fn sample(&self, c: usize, time: f32) -> Pose {
        let clip = &self.clips[c];
        let time = time.rem_euclid(clip.duration);
        let mut pose = self.rest.clone();
        for j in 0..self.joint_count() {
            if let Some(track) = &clip.rot[j] {
                pose.r[j] = Quat::from_array(sample_track(track, time, true)).normalize();
            }
            if let Some(track) = &clip.tr[j] {
                let v = sample_track(track, time, false);
                pose.t[j] = Vec3::new(v[0], v[1], v[2]);
            }
        }
        pose
    }

    /// Weighted blend of the four clips at their own phases (0..1).
    pub fn blend(&self, weights: AnimWeights, phases: [f32; 4]) -> Pose {
        let w = weights.as_array();
        let mut out = Pose {
            t: vec![Vec3::ZERO; self.joint_count()],
            r: vec![Quat::from_xyzw(0.0, 0.0, 0.0, 0.0); self.joint_count()],
        };
        let mut total = 0.0f32;
        for (c, &wc) in w.iter().enumerate() {
            let wc = wc as f32;
            if wc <= 1e-4 {
                continue;
            }
            total += wc;
            let pose = self.sample(c, phases[c] * self.clips[c].duration);
            for j in 0..self.joint_count() {
                out.t[j] += pose.t[j] * wc;
                let q = if out.r[j].dot(pose.r[j]) < 0.0 {
                    -pose.r[j]
                } else {
                    pose.r[j]
                };
                out.r[j] += q * wc;
            }
        }
        if total <= 1e-6 {
            return self.sample(0, 0.0);
        }
        for j in 0..self.joint_count() {
            out.t[j] /= total;
            out.r[j] = out.r[j].normalize();
        }
        out
    }

    /// Model-space matrices of every joint.
    pub fn globals(&self, pose: &Pose) -> Vec<Mat4> {
        let mut g = vec![Mat4::IDENTITY; self.joint_count()];
        for &j in &self.order {
            let local = Mat4::from_rotation_translation(pose.r[j], pose.t[j]);
            g[j] = match self.parent[j] {
                Some(p) => g[p] * local,
                None => self.base * local,
            };
        }
        g
    }

    fn parent_rotation(&self, g: &[Mat4], j: usize) -> Quat {
        let m = self.parent[j].map_or(self.base, |p| g[p]);
        Quat::from_mat4(&m).normalize()
    }

    /// Rotates joint `j` by `rot` in model space.
    fn rotate_global(&self, pose: &mut Pose, g: &[Mat4], j: usize, rot: Quat) {
        let pr = self.parent_rotation(g, j);
        pose.r[j] = (pr.inverse() * rot * pr * pose.r[j]).normalize();
    }

    /// Descent posture: pelvis moved by `pelvis_m` along model Y, torso
    /// rotated back by `torso_deg` around the model's lateral axis.
    pub fn apply_posture(&self, pose: &mut Pose, pelvis_m: f32, torso_deg: f32) {
        let g = self.globals(pose);
        if pelvis_m != 0.0 {
            let pr = self.parent_rotation(&g, self.pelvis);
            pose.t[self.pelvis] += pr.inverse() * Vec3::new(0.0, pelvis_m, 0.0);
        }
        if torso_deg != 0.0 {
            // +X is the left: a negative angle around it leans back.
            let back = Quat::from_axis_angle(Vec3::X, -torso_deg.to_radians());
            self.rotate_global(pose, &g, self.spine, back);
        }
    }

    /// Ankle heights of the pose, model space (left, right).
    pub fn ankles(&self, pose: &Pose) -> [Vec3; 2] {
        let g = self.globals(pose);
        [0, 1].map(|i| g[self.legs[i].foot].w_axis.truncate())
    }

    /// Foot IK. `ground(x, z)` is the DEM height under a model-space point
    /// relative to the runner's feet plane, `normal(x, z)` the DEM normal in
    /// model space; `amount` fades the IK in and out (0..1). The pelvis is
    /// lowered by the lower foot's offset, each leg solved with two bones,
    /// each foot tilted onto the normal within ±30°.
    pub fn foot_ik(
        &self,
        pose: &mut Pose,
        ground: &impl Fn(f32, f32) -> f32,
        normal: &impl Fn(f32, f32) -> Vec3,
        amount: f32,
    ) {
        if amount <= 0.0 {
            return;
        }
        let g = self.globals(pose);
        let ankles = [0, 1].map(|i| g[self.legs[i].foot].w_axis.truncate());
        let offsets = ankles.map(|a| ground(a.x, a.z) * amount);
        let drop = offsets[0].min(offsets[1]).clamp(-0.4, 0.1);
        let pr = self.parent_rotation(&g, self.pelvis);
        pose.t[self.pelvis] += pr.inverse() * Vec3::new(0.0, drop, 0.0);
        for (i, leg) in self.legs.iter().enumerate() {
            let g = self.globals(pose);
            let target = ankles[i] + Vec3::new(0.0, offsets[i], 0.0);
            self.two_bone(pose, &g, *leg, target);
            let g = self.globals(pose);
            let n = normal(target.x, target.z).normalize_or(Vec3::Y);
            let angle = Vec3::Y.angle_between(n);
            let max = FOOT_TILT_MAX_DEG.to_radians() as f32;
            if angle > 1e-4 {
                let axis = Vec3::Y.cross(n).normalize_or_zero();
                let tilt = Quat::from_axis_angle(axis, angle.min(max) * amount);
                self.rotate_global(pose, &g, leg.foot, tilt);
            }
        }
    }

    /// Analytic two-bone IK (hip, knee, ankle) toward `target`, keeping the
    /// knee in its current bending plane.
    fn two_bone(&self, pose: &mut Pose, g: &[Mat4], leg: Leg, target: Vec3) {
        let a = g[leg.thigh].w_axis.truncate();
        let b = g[leg.calf].w_axis.truncate();
        let c = g[leg.foot].w_axis.truncate();
        let lab = (b - a).length();
        let lcb = (c - b).length();
        if lab < 1e-4 || lcb < 1e-4 {
            return;
        }
        let eps = 1e-3;
        let lat = (target - a).length().clamp(eps, lab + lcb - eps);
        let acos = |x: f32| x.clamp(-1.0, 1.0).acos();
        let ac_ab_0 = acos((c - a).normalize().dot((b - a).normalize()));
        let ba_bc_0 = acos((a - b).normalize().dot((c - b).normalize()));
        let ac_at_0 = acos((c - a).normalize().dot((target - a).normalize()));
        let ac_ab_1 = acos((lcb * lcb - lab * lab - lat * lat) / (-2.0 * lab * lat));
        let ba_bc_1 = acos((lat * lat - lab * lab - lcb * lcb) / (-2.0 * lab * lcb));
        // Bending plane: from the knee's forward bend (+Z) when straight.
        let mut axis0 = (c - a).cross(b - a);
        if axis0.length_squared() < 1e-8 {
            axis0 = (c - a).cross(Vec3::Z);
        }
        let axis0 = axis0.normalize_or(Vec3::X);
        let axis1 = (c - a).cross(target - a).normalize_or(axis0);
        let a_gr = Quat::from_mat4(&g[leg.thigh]).normalize();
        let b_gr = Quat::from_mat4(&g[leg.calf]).normalize();
        let r0 = Quat::from_axis_angle(a_gr.inverse() * axis0, ac_ab_1 - ac_ab_0);
        let r1 = Quat::from_axis_angle(b_gr.inverse() * axis0, ba_bc_1 - ba_bc_0);
        let r2 = Quat::from_axis_angle(a_gr.inverse() * axis1, ac_at_0);
        pose.r[leg.thigh] = (pose.r[leg.thigh] * (r0 * r2)).normalize();
        pose.r[leg.calf] = (pose.r[leg.calf] * r1).normalize();
    }

    /// Joint matrices for the shader: global × inverse bind, column-major.
    pub fn skin_matrices(&self, pose: &Pose) -> Vec<[f32; 16]> {
        self.globals(pose)
            .iter()
            .zip(&self.inverse_bind)
            .map(|(g, ib)| (*g * *ib).to_cols_array())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::anim::target_weights;
    use super::super::glb::parse_glb;
    use super::*;

    const RUNNER: &[u8] = include_bytes!("../../../pyren3d-viewer/assets/runner.glb");

    fn rig() -> (Glb, Rig) {
        let glb = parse_glb(RUNNER).expect("runner.glb parses");
        let rig = Rig::from_glb(&glb).expect("rig");
        (glb, rig)
    }

    #[test]
    fn asset_fits_the_budget() {
        let (glb, rig) = rig();
        assert!(RUNNER.len() < 1_500_000, "{} bytes", RUNNER.len());
        assert!(rig.joint_count() <= 48, "{}", rig.joint_count());
        assert_eq!(rig.joint_count(), 25);
        let lod0 = glb.meshes.iter().find(|m| m.name == "Mannequin").unwrap();
        let lod1 = glb
            .meshes
            .iter()
            .find(|m| m.name == "Mannequin_LOD1")
            .unwrap();
        assert!(
            lod0.triangles() <= 8_000 && lod0.triangles() >= 6_000,
            "{}",
            lod0.triangles()
        );
        assert!(lod1.triangles() <= 2_600, "{}", lod1.triangles());
        assert_eq!(rig.clips.len(), 4);
        for name in CLIP_NAMES {
            assert!(glb.clips.iter().any(|c| c.name == name), "{name}");
        }
        // Four influences, normalised.
        for w in &lod0.weights {
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        }
        let walk = &rig.clips[1];
        assert!(
            walk.speed_mps > 0.5 && walk.speed_mps < 1.5,
            "{}",
            walk.speed_mps
        );
        let jog = &rig.clips[3];
        assert!(
            jog.speed_mps > 2.6 && jog.speed_mps < 5.0,
            "{}",
            jog.speed_mps
        );
    }

    #[test]
    fn rest_pose_is_the_bind_pose() {
        let (_, rig) = rig();
        for m in rig.skin_matrices(&rig.rest) {
            let m = Mat4::from_cols_array(&m);
            assert!(m.abs_diff_eq(Mat4::IDENTITY, 1e-3), "{m:?}");
        }
    }

    #[test]
    fn clips_stand_on_the_ground_facing_z() {
        let (glb, rig) = rig();
        let head = rig.names.iter().position(|n| n == "Head").unwrap();
        for c in 0..4 {
            for k in 0..8 {
                let pose = rig.sample(c, rig.clips[c].duration * k as f32 / 8.0);
                let g = rig.globals(&pose);
                let ankles = rig.ankles(&pose);
                let low = ankles[0].y.min(ankles[1].y);
                // A jog has a flight phase: both feet up a moment.
                assert!(low > -0.05 && low < 0.3, "{} {low}", rig.clips[c].name);
                let h = g[head].w_axis.y;
                assert!(h > 1.3 && h < 1.75, "{} {h}", rig.clips[c].name);
            }
        }
        // Toes ahead of the heels: the model faces +Z.
        let mesh = &glb.meshes[0];
        let zmax = mesh.positions.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
        assert!(zmax > 0.15);
        // The climb leans the torso forward compared with the walk.
        let neck = rig.names.iter().position(|n| n == "neck_01").unwrap();
        let walk = rig.globals(&rig.sample(1, 0.0))[neck].w_axis.z;
        let climb = rig.globals(&rig.sample(2, 0.0))[neck].w_axis.z;
        assert!(climb > walk + 0.1, "{walk} {climb}");
    }

    #[test]
    fn blending_and_posture() {
        let (_, rig) = rig();
        let w = target_weights(2.4, 0.0);
        let pose = rig.blend(w, [0.0, 0.3, 0.3, 0.3]);
        assert!(pose.r.iter().all(|q| (q.length() - 1.0).abs() < 1e-4));
        let idle = rig.blend(AnimWeights::IDLE, [0.0; 4]);
        assert_eq!(idle, rig.sample(0, 0.0));
        let mut low = idle.clone();
        rig.apply_posture(&mut low, -0.03, 6.0);
        let pelvis = rig.names.iter().position(|n| n == "pelvis").unwrap();
        let dy = rig.globals(&low)[pelvis].w_axis.y - rig.globals(&idle)[pelvis].w_axis.y;
        assert!((dy + 0.03).abs() < 1e-4, "{dy}");
    }

    #[test]
    fn foot_ik_reaches_the_ground() {
        let (_, rig) = rig();
        let idle = rig.sample(0, 0.0);
        let before = rig.ankles(&idle);
        // Ground 10 cm higher under the left foot (+X), 5 cm lower under the right.
        let ground = |x: f32, _z: f32| if x > 0.0 { 0.10 } else { -0.05 };
        let normal = |_x: f32, _z: f32| Vec3::Y;
        let mut pose = idle.clone();
        rig.foot_ik(&mut pose, &ground, &normal, 1.0);
        let after = rig.ankles(&pose);
        assert!(
            (after[0].y - (before[0].y + 0.10)).abs() < 0.03,
            "{before:?} {after:?}"
        );
        assert!(
            (after[1].y - (before[1].y - 0.05)).abs() < 0.03,
            "{before:?} {after:?}"
        );
        // Off: unchanged.
        let mut same = idle.clone();
        rig.foot_ik(&mut same, &ground, &normal, 0.0);
        assert_eq!(same, idle);
        // A tilted normal is followed up to 30°.
        let steep = |_x: f32, _z: f32| Vec3::new(0.0, 1.0, -1.0).normalize();
        let mut tilted = idle.clone();
        rig.foot_ik(&mut tilted, &|_, _| 0.0, &steep, 1.0);
        assert!(tilted.r.iter().all(|q| q.is_finite()));
    }

    #[test]
    fn the_trail_outfit_is_baked_in_the_vertex_colours() {
        // US-23: tools/build_runner_glb.mjs writes COLOR_0 (linear RGB, u8)
        // with the tee-shirt mask in the alpha, and a cap skinned to Head.
        let (glb, rig) = rig();
        let head = rig.names.iter().position(|n| n == "Head").unwrap();
        let linear = |hex: u32| {
            let channel = |shift: u32| {
                let c = ((hex >> shift) & 0xFF) as f32 / 255.0;
                let l = if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                };
                (l * 255.0).round() / 255.0
            };
            [channel(16), channel(8), channel(0)]
        };
        let same = |c: [f32; 4], rgb: [f32; 3]| (0..3).all(|k| (c[k] - rgb[k]).abs() < 1e-3);
        let (skin, shorts, shoe, sole, cap) = (
            linear(0xC99A7A),
            linear(0x2B3440),
            linear(0xE6E9EE),
            linear(0x22C7E0),
            linear(0x1E2630),
        );
        for mesh in &glb.meshes {
            assert_eq!(mesh.colors.len(), mesh.positions.len(), "{}", mesh.name);
            let count = |rgb: [f32; 3]| {
                mesh.colors
                    .iter()
                    .filter(|c| c[3] == 0.0 && same(**c, rgb))
                    .count()
            };
            let tee = mesh.colors.iter().filter(|c| c[3] == 1.0).count();
            assert!(tee * 10 > mesh.colors.len(), "{}: tee {tee}", mesh.name);
            assert!(mesh.colors.iter().all(|c| c[3] == 0.0 || c[3] == 1.0));
            for (name, rgb) in [
                ("skin", skin),
                ("shorts", shorts),
                ("shoe", shoe),
                ("sole", sole),
            ] {
                assert!(count(rgb) > 10, "{}: {name}", mesh.name);
            }
            // The cap: rigidly on the head, above the skull.
            let top_of_body = mesh
                .positions
                .iter()
                .zip(&mesh.colors)
                .filter(|(_, c)| !same(**c, cap))
                .map(|(p, _)| p[1])
                .fold(0.0f32, f32::max);
            let caps: Vec<usize> = (0..mesh.positions.len())
                .filter(|&i| same(mesh.colors[i], cap))
                .collect();
            assert!(caps.len() >= 30, "{}: cap {}", mesh.name, caps.len());
            for &i in &caps {
                assert_eq!(usize::from(mesh.joints[i][0]), head, "{}", mesh.name);
                assert_eq!(mesh.weights[i], [1.0, 0.0, 0.0, 0.0]);
            }
            let cap_top = caps
                .iter()
                .map(|&i| mesh.positions[i][1])
                .fold(0.0f32, f32::max);
            assert!(
                cap_top > top_of_body,
                "{}: {cap_top} {top_of_body}",
                mesh.name
            );
            // Shoes low, shorts around the hips.
            for (i, c) in mesh.colors.iter().enumerate() {
                let y = mesh.positions[i][1];
                if c[3] == 0.0 && (same(*c, shoe) || same(*c, sole)) {
                    assert!(y < 0.25, "{} shoe at {y}", mesh.name);
                }
                if c[3] == 0.0 && same(*c, shorts) {
                    assert!(y > 0.6 && y < 1.15, "{} shorts at {y}", mesh.name);
                }
            }
        }
    }
}
