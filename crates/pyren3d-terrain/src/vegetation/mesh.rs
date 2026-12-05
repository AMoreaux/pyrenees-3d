//! Procedural meshes of the elements (US-21), in unit size: a tree is 1
//! high (scaled by its height), a block or clast 1 across, a névé slab has
//! radius 1 and thickness 1 (the shader scales by the instance). Each
//! vertex carries `part`: 0 wood or stone, 1 foliage (tinted, swaying); for
//! a névé, 1 on the top and 0 on the buried rim.
//!
//! Full trees stay under 1 500 triangles, simplified ones under 120.

use super::place::Species;
use super::{mix64, CandidateRng};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VegVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub part: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VegMesh {
    pub vertices: Vec<VegVertex>,
    pub indices: Vec<u16>,
}

/// Tree detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreeLod {
    Full,
    Simplified,
}

impl VegMesh {
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    fn base(&self) -> u16 {
        self.vertices.len() as u16
    }

    fn push(&mut self, p: [f32; 3], part: f32) -> u16 {
        let i = self.base();
        self.vertices.push(VegVertex {
            position: p,
            normal: [0.0; 3],
            part,
        });
        i
    }

    fn tri(&mut self, a: u16, b: u16, c: u16) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    /// Smooth normals from the faces; `bulge` blends in the direction from
    /// `centre` (rounder foliage).
    fn finish(mut self, centre: Option<([f32; 3], f32)>) -> Self {
        let mut acc = vec![[0f32; 3]; self.vertices.len()];
        for t in self.indices.chunks(3) {
            let p: Vec<[f32; 3]> = t
                .iter()
                .map(|&i| self.vertices[i as usize].position)
                .collect();
            let u = sub(p[1], p[0]);
            let v = sub(p[2], p[0]);
            let n = cross(u, v);
            for &i in t {
                for k in 0..3 {
                    acc[i as usize][k] += n[k];
                }
            }
        }
        for (v, n) in self.vertices.iter_mut().zip(acc) {
            let mut n = normalize(n);
            if let Some((c, bulge)) = centre {
                if v.part > 0.5 {
                    let r = normalize(sub(v.position, c));
                    n = normalize([
                        n[0] * (1.0 - bulge) + r[0] * bulge,
                        n[1] * (1.0 - bulge) + r[1] * bulge,
                        n[2] * (1.0 - bulge) + r[2] * bulge,
                    ]);
                }
            }
            v.normal = n;
        }
        self
    }

    /// A frustum of `sides` from `y0` (radius `r0`) to `y1` (radius `r1`),
    /// closed at the top when `r1 > 0`. `ragged` makes a star outline.
    #[allow(clippy::too_many_arguments)]
    fn frustum(
        &mut self,
        centre: [f32; 2],
        y0: f32,
        r0: f32,
        y1: f32,
        r1: f32,
        sides: u32,
        part: f32,
        ragged: f32,
        rng: &mut CandidateRng,
    ) {
        let start = self.base();
        let turn = rng.next_f32() * std::f32::consts::TAU;
        for i in 0..sides {
            let a = turn + i as f32 / sides as f32 * std::f32::consts::TAU;
            let k = if i % 2 == 0 { 1.0 } else { 1.0 - ragged };
            let k = k * (1.0 - 0.15 * ragged * rng.next_f32());
            let (s, c) = a.sin_cos();
            self.push([centre[0] + c * r0 * k, y0, centre[1] + s * r0 * k], part);
            self.push([centre[0] + c * r1 * k, y1, centre[1] + s * r1 * k], part);
        }
        for i in 0..sides as u16 {
            let j = (i + 1) % sides as u16;
            let (a, b, c, d) = (
                start + 2 * i,
                start + 2 * i + 1,
                start + 2 * j,
                start + 2 * j + 1,
            );
            self.tri(a, b, c);
            if r1 > 0.0 {
                self.tri(b, d, c);
            }
        }
        // Underside of a crown tier (seen from below on foot).
        if part > 0.5 && r0 > 0.0 {
            let hub = self.push([centre[0], y0 + 0.01, centre[1]], part);
            for i in 0..sides as u16 {
                let j = (i + 1) % sides as u16;
                self.tri(start + 2 * i, start + 2 * j, hub);
            }
        }
    }

    /// An ellipsoid of `rings × segments`, displaced a little.
    #[allow(clippy::too_many_arguments)]
    fn blob(
        &mut self,
        c: [f32; 3],
        r: [f32; 3],
        rings: u32,
        segments: u32,
        part: f32,
        rough: f32,
        rng: &mut CandidateRng,
    ) {
        let start = self.base();
        for i in 0..=rings {
            let v = i as f32 / rings as f32 * std::f32::consts::PI;
            for j in 0..segments {
                let u = j as f32 / segments as f32 * std::f32::consts::TAU;
                let k = 1.0
                    + rough * (rng.next_f32() - 0.5) * if i == 0 || i == rings { 0.0 } else { 1.0 };
                self.push(
                    [
                        c[0] + r[0] * v.sin() * u.cos() * k,
                        c[1] - r[1] * v.cos() * k,
                        c[2] + r[2] * v.sin() * u.sin() * k,
                    ],
                    part,
                );
            }
        }
        for i in 0..rings as u16 {
            for j in 0..segments as u16 {
                let jn = (j + 1) % segments as u16;
                let a = start + i * segments as u16 + j;
                let b = start + i * segments as u16 + jn;
                let d = start + (i + 1) * segments as u16 + j;
                let e = start + (i + 1) * segments as u16 + jn;
                if i > 0 {
                    self.tri(a, d, b);
                }
                if i + 1 < rings as u16 {
                    self.tri(b, d, e);
                }
            }
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn rng_for(salt: u64) -> CandidateRng {
    CandidateRng::new(mix64(salt), 0, 0)
}

/// Trunks start this far under the ground (share of the height), so a tree
/// on a slope never floats.
pub const TRUNK_SINK: f32 = 0.06;

/// One tree model.
pub fn tree_mesh(species: Species, variant: u8, lod: TreeLod) -> VegMesh {
    let mut rng = rng_for(0x7EE0 + species as u64 * 16 + u64::from(variant));
    let v = f32::from(variant);
    let mut m = VegMesh::default();
    let full = lod == TreeLod::Full;
    let (trunk_sides, crown_sides) = if full { (8, 14) } else { (4, 7) };
    let y0 = -TRUNK_SINK;
    match species {
        Species::Fir | Species::HookPine => {
            let hook = species == Species::HookPine;
            let (crown_base, radius, tiers) = if hook {
                (0.12 + 0.03 * v, 0.17 + 0.02 * v, 8 + variant as u32)
            } else {
                (0.16 + 0.02 * v, 0.2 - 0.015 * v, 9 + variant as u32)
            };
            m.frustum(
                [0.0, 0.0],
                y0,
                0.016,
                0.5,
                0.008,
                trunk_sides,
                0.0,
                0.0,
                &mut rng,
            );
            if full {
                let span = 1.0 - crown_base;
                for t in 0..tiers {
                    let f = t as f32 / tiers as f32;
                    let base = crown_base + span * f * 0.92;
                    let r = radius * (1.0 - f).powf(if hook { 0.8 } else { 0.95 }) + 0.02;
                    let h = span * (0.2 + 0.08 * (1.0 - f));
                    let off = if hook {
                        0.015 * (rng.next_f32() - 0.5)
                    } else {
                        0.0
                    };
                    m.frustum(
                        [off, off],
                        base,
                        r,
                        (base + h).min(1.0),
                        0.0,
                        crown_sides,
                        1.0,
                        0.35,
                        &mut rng,
                    );
                }
            } else {
                m.frustum(
                    [0.0, 0.0],
                    crown_base,
                    radius,
                    1.0,
                    0.0,
                    crown_sides,
                    1.0,
                    0.25,
                    &mut rng,
                );
            }
            m.finish(Some(([0.0, 0.55, 0.0], 0.35)))
        }
        Species::Beech | Species::ScotsPine => {
            let pine = species == Species::ScotsPine;
            let trunk_top = if pine { 0.78 } else { 0.55 };
            m.frustum(
                [0.0, 0.0],
                y0,
                if pine { 0.016 } else { 0.02 },
                trunk_top,
                0.01,
                trunk_sides,
                0.0,
                0.0,
                &mut rng,
            );
            let (cy, rx, ry) = if pine {
                (0.84, 0.2 + 0.02 * v, 0.12)
            } else {
                (0.66, 0.3 + 0.03 * v, 0.3)
            };
            if full {
                let clumps = if pine {
                    4 + variant as u32
                } else {
                    6 + variant as u32
                };
                for i in 0..clumps {
                    let a = i as f32 / clumps as f32 * std::f32::consts::TAU + rng.next_f32();
                    let d = if i == 0 {
                        0.0
                    } else {
                        0.45 + 0.25 * rng.next_f32()
                    };
                    let s = 0.55 + 0.25 * rng.next_f32();
                    let lift = (rng.next_f32() - 0.4) * ry * 0.8;
                    m.blob(
                        [a.cos() * rx * d, cy + lift, a.sin() * rx * d],
                        [rx * s, ry * s * 1.1, rx * s],
                        6,
                        10,
                        1.0,
                        0.18,
                        &mut rng,
                    );
                }
            } else {
                m.blob(
                    [0.0, cy, 0.0],
                    [rx, ry * 1.15, rx],
                    4,
                    7,
                    1.0,
                    0.1,
                    &mut rng,
                );
            }
            m.finish(Some(([0.0, cy, 0.0], 0.55)))
        }
    }
}

/// A dead pine: a bare trunk with a few broken branches.
pub fn snag_mesh(lod: TreeLod) -> VegMesh {
    let mut rng = rng_for(0x5A6);
    let mut m = VegMesh::default();
    let sides = if lod == TreeLod::Full { 7 } else { 4 };
    m.frustum(
        [0.0, 0.0],
        -TRUNK_SINK,
        0.02,
        0.85,
        0.005,
        sides,
        0.0,
        0.1,
        &mut rng,
    );
    if lod == TreeLod::Full {
        for i in 0..5 {
            let y = 0.35 + 0.1 * i as f32;
            let a = i as f32 * 2.4;
            let (s, c) = a.sin_cos();
            let len = 0.12 - 0.015 * i as f32;
            // A thin branch as a slanted frustum: build vertical then shear.
            let start = m.vertices.len();
            m.frustum([0.0, 0.0], 0.0, 0.008, len, 0.002, 4, 0.0, 0.0, &mut rng);
            for vert in &mut m.vertices[start..] {
                let t = vert.position[1];
                vert.position = [
                    vert.position[0] + c * t,
                    y + t * 0.35,
                    vert.position[2] + s * t,
                ];
            }
        }
    }
    m.finish(None)
}

/// A boulder, three shapes: a rough flattened icosphere.
pub fn block_mesh(variant: u8) -> VegMesh {
    rock_mesh(
        0xB10C + u64::from(variant),
        2,
        0.35,
        [1.0, 0.6 + 0.08 * f32::from(variant), 0.85],
    )
}

/// A scree clast.
pub fn clast_mesh() -> VegMesh {
    rock_mesh(0xC1A5, 0, 0.3, [1.0, 0.5, 0.8])
}

fn rock_mesh(salt: u64, subdivisions: u32, rough: f32, scale: [f32; 3]) -> VegMesh {
    let mut rng = rng_for(salt);
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut pos: Vec<[f32; 3]> = vec![
        [-1.0, t, 0.0],
        [1.0, t, 0.0],
        [-1.0, -t, 0.0],
        [1.0, -t, 0.0],
        [0.0, -1.0, t],
        [0.0, 1.0, t],
        [0.0, -1.0, -t],
        [0.0, 1.0, -t],
        [t, 0.0, -1.0],
        [t, 0.0, 1.0],
        [-t, 0.0, -1.0],
        [-t, 0.0, 1.0],
    ]
    .into_iter()
    .map(normalize)
    .collect();
    let mut faces: Vec<[u16; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..subdivisions {
        let mut cache = std::collections::HashMap::new();
        let mut mid = |a: u16, b: u16, pos: &mut Vec<[f32; 3]>| -> u16 {
            let key = (a.min(b), a.max(b));
            *cache.entry(key).or_insert_with(|| {
                let (p, q) = (pos[a as usize], pos[b as usize]);
                pos.push(normalize([p[0] + q[0], p[1] + q[1], p[2] + q[2]]));
                (pos.len() - 1) as u16
            })
        };
        let mut next = Vec::with_capacity(faces.len() * 4);
        for [a, b, c] in faces {
            let ab = mid(a, b, &mut pos);
            let bc = mid(b, c, &mut pos);
            let ca = mid(c, a, &mut pos);
            next.extend_from_slice(&[[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        faces = next;
    }
    let mut m = VegMesh::default();
    for p in pos {
        let k = 1.0 + rough * (rng.next_f32() - 0.5);
        // Unit diameter; the lower third under the ground.
        m.push(
            [
                p[0] * 0.5 * k * scale[0],
                (p[1] * 0.5 * k + 0.18) * scale[1],
                p[2] * 0.5 * k * scale[2],
            ],
            0.0,
        );
    }
    for [a, b, c] in faces {
        m.tri(a, b, c);
    }
    m.finish(None)
}

/// A névé slab: a low dome of radius 1 and thickness 1 at the centre,
/// thinning to its rim, which goes under the ground (it is draped on the
/// slope by the shader).
pub fn neve_mesh() -> VegMesh {
    let mut rng = rng_for(0x2E7E);
    let mut m = VegMesh::default();
    let segments = 18u16;
    let rings: [(f32, f32, f32); 4] = [
        (0.35, 0.95, 1.0),
        (0.7, 0.7, 1.0),
        (1.0, 0.0, 1.0),
        (1.02, -0.6, 0.0),
    ];
    let top = m.push([0.0, 1.0, 0.0], 1.0);
    for (r, h, part) in rings {
        for j in 0..segments {
            let a = f32::from(j) / f32::from(segments) * std::f32::consts::TAU;
            let k = 1.0 + 0.18 * (rng.next_f32() - 0.5) * r;
            m.push([a.cos() * r * k, h, a.sin() * r * k], part);
        }
    }
    for j in 0..segments {
        let jn = (j + 1) % segments;
        m.tri(top, 1 + jn, 1 + j);
    }
    for ring in 0..rings.len() as u16 - 1 {
        let a0 = 1 + ring * segments;
        let b0 = a0 + segments;
        for j in 0..segments {
            let jn = (j + 1) % segments;
            m.tri(a0 + j, a0 + jn, b0 + j);
            m.tri(a0 + jn, b0 + jn, b0 + j);
        }
    }
    m.finish(None)
}

/// The impostor: one quad, x in [−0.5, 0.5], y in [0, 1] (the fragment
/// shader draws the silhouette).
pub fn impostor_mesh() -> VegMesh {
    let mut m = VegMesh::default();
    for (x, y) in [(-0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (-0.5, 1.0)] {
        m.vertices.push(VegVertex {
            position: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            part: 1.0,
        });
    }
    m.indices = vec![0, 1, 2, 0, 2, 3];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vegetation::spec::{TREE_FULL_MAX_TRIANGLES, TREE_SIMPLIFIED_MAX_TRIANGLES};

    fn check(m: &VegMesh) {
        assert!(!m.indices.is_empty());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        for v in &m.vertices {
            assert!(v.position.iter().all(|c| c.is_finite()));
            let n = v.normal;
            assert!(((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn trees_stay_within_their_triangle_budgets() {
        for species in Species::ALL {
            let mut shapes = Vec::new();
            for variant in 0..3 {
                let full = tree_mesh(species, variant, TreeLod::Full);
                let simple = tree_mesh(species, variant, TreeLod::Simplified);
                check(&full);
                check(&simple);
                assert!(
                    full.triangles() <= TREE_FULL_MAX_TRIANGLES,
                    "{species:?} {}",
                    full.triangles()
                );
                assert!(
                    simple.triangles() <= TREE_SIMPLIFIED_MAX_TRIANGLES,
                    "{species:?} {}",
                    simple.triangles()
                );
                assert!(full.triangles() > simple.triangles() * 2);
                // Unit height, trunk sunk under the ground.
                let top = full
                    .vertices
                    .iter()
                    .map(|v| v.position[1])
                    .fold(f32::MIN, f32::max);
                let bottom = full
                    .vertices
                    .iter()
                    .map(|v| v.position[1])
                    .fold(f32::MAX, f32::min);
                assert!((0.9..=1.05).contains(&top), "{top}");
                assert!(bottom < 0.0);
                // Side normals point away from the trunk axis.
                let side: Vec<_> = full
                    .vertices
                    .iter()
                    .filter(|v| v.position[0].hypot(v.position[2]) > 0.01)
                    .collect();
                let outward = side
                    .iter()
                    .filter(|v| v.normal[0] * v.position[0] + v.normal[2] * v.position[2] > 0.0)
                    .count();
                assert!(
                    outward * 10 > side.len() * 8,
                    "{species:?} {outward}/{}",
                    side.len()
                );
                shapes.push(full);
            }
            assert_ne!(shapes[0], shapes[1], "variants differ");
        }
        let snag = snag_mesh(TreeLod::Full);
        check(&snag);
        assert!(snag.vertices.iter().all(|v| v.part == 0.0));
        assert!(snag_mesh(TreeLod::Simplified).triangles() <= TREE_SIMPLIFIED_MAX_TRIANGLES);
    }

    #[test]
    fn rocks_slabs_and_impostor() {
        for v in 0..3 {
            let b = block_mesh(v);
            check(&b);
            assert_eq!(b.triangles(), 320);
            // Partly buried.
            assert!(b.vertices.iter().any(|p| p.position[1] < 0.0));
        }
        assert_eq!(clast_mesh().triangles(), 20);
        // Normals point outward.
        for m in [block_mesh(0), clast_mesh()] {
            let out = m
                .vertices
                .iter()
                .filter(|v| {
                    let c = [v.position[0], v.position[1] - 0.1, v.position[2]];
                    v.normal[0] * c[0] + v.normal[1] * c[1] + v.normal[2] * c[2] > 0.0
                })
                .count();
            assert!(
                out * 10 > m.vertices.len() * 9,
                "{out}/{}",
                m.vertices.len()
            );
        }
        let n = neve_mesh();
        check(&n);
        assert!(
            n.vertices.iter().any(|v| v.position[1] < 0.0),
            "rim under the ground"
        );
        assert_eq!(impostor_mesh().triangles(), 2);
    }
}
