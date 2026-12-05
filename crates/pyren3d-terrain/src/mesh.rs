//! Triangle mesh for one height tile, plus a vertical skirt.
//!
//! The skirt is generated at mesh-build time from the shared border samples,
//! so the file format stays a plain height grid. Back-face culling is left off
//! in the viewer: skirt winding is then visible from either side.

use crate::encoding::u16_to_meters;
use crate::quadtree::{QuadtreeLayout, TileId};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TerrainVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

pub struct TerrainMesh {
    pub vertices: Vec<TerrainVertex>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshError {
    Length { expected: usize, actual: usize },
    UnknownTile,
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshError::Length { expected, actual } => {
                write!(f, "mesh source has {actual} samples, expected {expected}")
            }
            MeshError::UnknownTile => write!(f, "tile is outside the quadtree"),
        }
    }
}

impl std::error::Error for MeshError {}

pub fn build_mesh(
    layout: &QuadtreeLayout,
    id: TileId,
    heights: &[u16],
) -> Result<TerrainMesh, MeshError> {
    build_mesh_strided(layout, id, heights, 1)
}

/// Like [`build_mesh`], keeping one post in `stride` along each axis (US-15,
/// the « Détail du relief » mesh density). A stride that does not divide the
/// segment count is lowered until it does, so the tile still ends on its edge
/// posts and shares them with its neighbours.
pub fn build_mesh_strided(
    layout: &QuadtreeLayout,
    id: TileId,
    heights: &[u16],
    stride: u32,
) -> Result<TerrainMesh, MeshError> {
    if !layout.contains_tile(id) {
        return Err(MeshError::UnknownTile);
    }
    let full_samples = layout.samples();
    let expected_full = (full_samples * full_samples) as usize;
    if heights.len() != expected_full {
        return Err(MeshError::Length {
            expected: expected_full,
            actual: heights.len(),
        });
    }
    let mut stride = stride.clamp(1, layout.segments.max(1));
    while stride > 1 && (layout.segments / stride) * stride != layout.segments {
        stride -= 1;
    }
    let segments = layout.segments / stride;
    let samples = segments + 1;
    let expected = (samples * samples) as usize;
    let (origin_x, origin_y) = layout.tile_origin(id);
    let size = layout.tile_size(id.level);
    let step = (size / f64::from(segments)) as f32;
    let skirt = skirt_depth(size);

    let mut height_m = vec![None; expected];
    for row in 0..samples {
        for col in 0..samples {
            let source = (row * stride * full_samples + col * stride) as usize;
            height_m[(row * samples + col) as usize] = u16_to_meters(heights[source]);
        }
    }

    let mut vertices = Vec::with_capacity(expected + (samples as usize) * 4);
    for row in 0..samples {
        for col in 0..samples {
            let h = height_m[(row * samples + col) as usize].unwrap_or(0.0);
            let position = [
                origin_x as f32 + col as f32 * step,
                h,
                origin_y as f32 + size as f32 - row as f32 * step,
            ];
            vertices.push(TerrainVertex {
                position,
                normal: grid_normal(&height_m, samples, col, row, step),
            });
        }
    }

    let mut indices = Vec::with_capacity((segments * segments * 6) as usize);
    let vid = |col: u32, row: u32| row * samples + col;
    for row in 0..segments {
        for col in 0..segments {
            let a = vid(col, row);
            let b = vid(col + 1, row);
            let c = vid(col, row + 1);
            let d = vid(col + 1, row + 1);
            if cell_is_real(&height_m, samples, col, row) {
                indices.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
    }

    // Skirts. Each edge gets its own lowered vertices so corners are not shared
    // across two outward normals.
    let edge_real = |ids: &[u32]| -> Vec<bool> {
        ids.iter()
            .map(|index| height_m[*index as usize].is_some())
            .collect()
    };
    let south: Vec<u32> = (0..samples).map(|col| vid(col, segments)).collect();
    let north: Vec<u32> = (0..samples).map(|col| vid(col, 0)).collect();
    let west: Vec<u32> = (0..samples).map(|row| vid(0, row)).collect();
    let east: Vec<u32> = (0..samples).map(|row| vid(segments, row)).collect();
    add_skirt(
        &mut vertices,
        &mut indices,
        skirt,
        &south,
        &edge_real(&south),
        [0.0, 0.35, -1.0],
    );
    add_skirt(
        &mut vertices,
        &mut indices,
        skirt,
        &north,
        &edge_real(&north),
        [0.0, 0.35, 1.0],
    );
    add_skirt(
        &mut vertices,
        &mut indices,
        skirt,
        &west,
        &edge_real(&west),
        [-1.0, 0.35, 0.0],
    );
    add_skirt(
        &mut vertices,
        &mut indices,
        skirt,
        &east,
        &edge_real(&east),
        [1.0, 0.35, 0.0],
    );

    Ok(TerrainMesh { vertices, indices })
}

/// Height of the drawn surface of a tile mesh at `(x, y)` (local metres):
/// the same triangles as [`build_mesh_strided`] (diagonal from the
/// north-east to the south-west post of each cell), so an element set on
/// it neither floats nor sinks. `None` outside the tile or on a cell with
/// nodata (not drawn).
pub fn mesh_height(
    layout: &QuadtreeLayout,
    id: TileId,
    heights: &[u16],
    stride: u32,
    x: f64,
    y: f64,
) -> Option<f32> {
    let full_samples = layout.samples();
    if !layout.contains_tile(id) || heights.len() != (full_samples * full_samples) as usize {
        return None;
    }
    let mut stride = stride.clamp(1, layout.segments.max(1));
    while stride > 1 && (layout.segments / stride) * stride != layout.segments {
        stride -= 1;
    }
    let segments = layout.segments / stride;
    let (ox, oy) = layout.tile_origin(id);
    let size = layout.tile_size(id.level);
    if size <= 0.0 || x < ox || y < oy || x > ox + size || y > oy + size {
        return None;
    }
    let step = size / f64::from(segments);
    let fx = ((x - ox) / step).clamp(0.0, f64::from(segments));
    let fr = ((oy + size - y) / step).clamp(0.0, f64::from(segments));
    let col = (fx.floor() as u32).min(segments - 1);
    let row = (fr.floor() as u32).min(segments - 1);
    let tx = (fx - f64::from(col)) as f32;
    let ty = (fr - f64::from(row)) as f32;
    let at = |c: u32, r: u32| -> Option<f32> {
        let source = (r * stride * full_samples + c * stride) as usize;
        u16_to_meters(heights[source])
    };
    let (a, b, c, d) = (
        at(col, row)?,
        at(col + 1, row)?,
        at(col, row + 1)?,
        at(col + 1, row + 1)?,
    );
    Some(if tx + ty <= 1.0 {
        a + tx * (b - a) + ty * (c - a)
    } else {
        d + (1.0 - tx) * (c - d) + (1.0 - ty) * (b - d)
    })
}

fn cell_is_real(heights: &[Option<f32>], samples: u32, col: u32, row: u32) -> bool {
    let at = |c: u32, r: u32| heights[(r * samples + c) as usize].is_some();
    at(col, row) && at(col + 1, row) && at(col, row + 1) && at(col + 1, row + 1)
}

fn grid_normal(heights: &[Option<f32>], samples: u32, col: u32, row: u32, step: f32) -> [f32; 3] {
    let at = |c: i32, r: i32| -> f32 {
        let cc = c.clamp(0, samples as i32 - 1) as u32;
        let rr = r.clamp(0, samples as i32 - 1) as u32;
        heights[(rr * samples + cc) as usize].unwrap_or(0.0)
    };
    let c = col as i32;
    let r = row as i32;
    let h = at(c, r);
    let dh_dx = if col == 0 {
        at(c + 1, r) - h
    } else if col + 1 == samples {
        h - at(c - 1, r)
    } else {
        (at(c + 1, r) - at(c - 1, r)) * 0.5
    };
    // Row decreases toward north (+Z). A positive dh_dz means the ground rises northward.
    let dh_dz = if row == 0 {
        h - at(c, r + 1)
    } else if row + 1 == samples {
        at(c, r - 1) - h
    } else {
        (at(c, r - 1) - at(c, r + 1)) * 0.5
    };
    let tx = [step, dh_dx, 0.0];
    let tz = [0.0, dh_dz, step];
    normalize(cross(tz, tx))
}

fn add_skirt(
    vertices: &mut Vec<TerrainVertex>,
    indices: &mut Vec<u32>,
    skirt: f32,
    edge: &[u32],
    real: &[bool],
    outward: [f32; 3],
) {
    let normal = normalize(outward);
    let base = vertices.len() as u32;
    for source in edge.iter().copied() {
        let mut position = vertices[source as usize].position;
        position[1] -= skirt;
        vertices.push(TerrainVertex { position, normal });
    }
    for i in 0..edge.len() - 1 {
        if !real[i] || !real[i + 1] {
            continue;
        }
        let s0 = edge[i];
        let s1 = edge[i + 1];
        let l0 = base + i as u32;
        let l1 = base + i as u32 + 1;
        indices.extend_from_slice(&[s0, l0, s1, s1, l0, l1]);
    }
}

pub fn skirt_depth(tile_size_m: f64) -> f32 {
    (tile_size_m * 0.05).clamp(40.0, 500.0) as f32
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-8 {
        [0.0, 1.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::meters_to_u16;
    use crate::projection::LocalProjection;
    use crate::quadtree::{QuadtreeLayout, TileId};

    fn flat_layout() -> QuadtreeLayout {
        QuadtreeLayout {
            projection: LocalProjection::local_equirectangular(0.0, 0.0),
            origin_x: 0.0,
            origin_y: 0.0,
            root_size_m: 640.0,
            max_level: 0,
            segments: 4,
        }
    }

    #[test]
    fn a_flat_tile_points_up_and_the_skirt_drops() {
        let layout = flat_layout();
        let n = layout.samples();
        let heights = vec![meters_to_u16(2_000.0); (n * n) as usize];
        let mesh = build_mesh(
            &layout,
            TileId {
                level: 0,
                x: 0,
                y: 0,
            },
            &heights,
        )
        .unwrap();
        let grid = (n * n) as usize;
        for vertex in &mesh.vertices[..grid] {
            assert!((vertex.position[1] - 2_000.0).abs() < 1e-3);
            assert!(vertex.normal[1] > 0.99, "{:?}", vertex.normal);
        }
        let skirt = skirt_depth(layout.root_size_m);
        assert!(mesh.vertices.len() > grid);
        for vertex in &mesh.vertices[grid..] {
            assert!((vertex.position[1] - (2_000.0 - skirt)).abs() < 1e-2);
        }
        let surface_tris = layout.segments * layout.segments * 2;
        assert!(mesh.indices.len() > (surface_tris * 3) as usize);
    }

    #[test]
    fn an_eastward_slope_leans_the_normal_west() {
        let layout = flat_layout();
        let n = layout.samples();
        let mut heights = Vec::with_capacity((n * n) as usize);
        for _row in 0..n {
            for col in 0..n {
                heights.push(meters_to_u16(1_000.0 + col as f32 * 50.0));
            }
        }
        let mesh = build_mesh(
            &layout,
            TileId {
                level: 0,
                x: 0,
                y: 0,
            },
            &heights,
        )
        .unwrap();
        let centre = (2 * n + 2) as usize;
        assert!(
            mesh.vertices[centre].normal[0] < -0.05,
            "{:?}",
            mesh.vertices[centre].normal
        );
        assert!(mesh.vertices[centre].normal[1] > 0.5);
    }

    #[test]
    fn a_stride_halves_the_grid_and_keeps_the_corners() {
        let layout = flat_layout();
        let n = layout.samples();
        let mut heights = Vec::with_capacity((n * n) as usize);
        for row in 0..n {
            for col in 0..n {
                heights.push(meters_to_u16(1_000.0 + (col * 10 + row) as f32));
            }
        }
        let id = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        let full = build_mesh(&layout, id, &heights).unwrap();
        let half = build_mesh_strided(&layout, id, &heights, 2).unwrap();
        let grid = |m: &TerrainMesh, side: u32| m.vertices[..(side * side) as usize].to_vec();
        let f = grid(&full, 5);
        let h = grid(&half, 3);
        assert_eq!(h.len(), 9);
        // The four corners of the tile are the same posts.
        for (hi, fi) in [(0usize, 0usize), (2, 4), (6, 20), (8, 24)] {
            assert_eq!(h[hi].position, f[fi].position);
        }
        assert!(half.indices.len() < full.indices.len());
        // A stride that does not divide the segments is lowered to 2, not 3.
        let odd = build_mesh_strided(&layout, id, &heights, 3).unwrap();
        assert_eq!(odd.vertices.len(), half.vertices.len());
        // Stride 1 is the plain mesh.
        let one = build_mesh_strided(&layout, id, &heights, 1).unwrap();
        assert_eq!(one.indices, full.indices);
    }

    #[test]
    fn nodata_cells_are_not_drawn() {
        let layout = flat_layout();
        let n = layout.samples();
        let heights = vec![crate::encoding::NODATA_U16; (n * n) as usize];
        let mesh = build_mesh(
            &layout,
            TileId {
                level: 0,
                x: 0,
                y: 0,
            },
            &heights,
        )
        .unwrap();
        assert!(mesh.indices.is_empty());
    }

    #[test]
    fn mesh_height_follows_the_drawn_triangles() {
        let layout = flat_layout();
        let n = layout.samples();
        let id = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        // A bumpy tile.
        let heights: Vec<u16> = (0..n * n)
            .map(|i| meters_to_u16(2_000.0 + ((i * 37) % 11) as f32 * 3.0))
            .collect();
        for stride in [1, 2] {
            let mesh = build_mesh_strided(&layout, id, &heights, stride).unwrap();
            // Every vertex and every triangle's centroid lie on mesh_height.
            let surface = crate::mesh::TerrainMesh {
                vertices: mesh.vertices.clone(),
                indices: mesh.indices.clone(),
            };
            let grid = ((layout.segments / stride) + 1).pow(2) as usize;
            for tri in surface.indices.chunks(3) {
                if tri.iter().any(|&i| i as usize >= grid) {
                    continue;
                }
                let p: Vec<[f32; 3]> = tri
                    .iter()
                    .map(|&i| surface.vertices[i as usize].position)
                    .collect();
                for w in [
                    [1.0, 0.0, 0.0],
                    [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
                    [0.5, 0.5, 0.0],
                ] {
                    let q: [f32; 3] =
                        std::array::from_fn(|k| p[0][k] * w[0] + p[1][k] * w[1] + p[2][k] * w[2]);
                    let h = mesh_height(
                        &layout,
                        id,
                        &heights,
                        stride,
                        f64::from(q[0]),
                        f64::from(q[2]),
                    )
                    .expect("inside");
                    assert!((h - q[1]).abs() < 0.05, "stride {stride}: {h} vs {}", q[1]);
                }
            }
        }
        assert!(mesh_height(&layout, id, &heights, 1, -1.0, 10.0).is_none());
    }
}
