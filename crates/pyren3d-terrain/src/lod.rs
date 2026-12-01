//! Distance LOD for a chunked quadtree.
//!
//! A tile splits while the camera is closer than `split_factor` times the
//! tile size. Distance includes height above a reference elevation so a high
//! viewpoint stays on a coarse level. The result is a partition of the root:
//! tiles meet at edges and do not overlap.

use crate::quadtree::{QuadtreeLayout, TileId};

pub fn select_tiles(
    layout: &QuadtreeLayout,
    camera_x: f64,
    camera_y: f64,
    camera_z: f64,
    reference_elevation_m: f64,
    split_factor: f64,
) -> Vec<TileId> {
    let mut selected = Vec::new();
    let view = Viewpoint {
        x: camera_x,
        y: camera_y,
        z: camera_z,
        reference_elevation_m,
        split_factor: split_factor.max(0.1),
    };
    select_node(
        layout,
        TileId {
            level: 0,
            x: 0,
            y: 0,
        },
        &view,
        &mut selected,
    );
    selected
}

struct Viewpoint {
    x: f64,
    y: f64,
    z: f64,
    reference_elevation_m: f64,
    split_factor: f64,
}

fn select_node(layout: &QuadtreeLayout, id: TileId, view: &Viewpoint, out: &mut Vec<TileId>) {
    let size = layout.tile_size(id.level);
    let distance = distance_to_tile(layout, id, view);
    if id.level < layout.max_level && distance < size * view.split_factor {
        for child in children(id) {
            select_node(layout, child, view, out);
        }
    } else {
        out.push(id);
    }
}

fn children(id: TileId) -> [TileId; 4] {
    [
        TileId {
            level: id.level + 1,
            x: id.x * 2,
            y: id.y * 2,
        },
        TileId {
            level: id.level + 1,
            x: id.x * 2 + 1,
            y: id.y * 2,
        },
        TileId {
            level: id.level + 1,
            x: id.x * 2,
            y: id.y * 2 + 1,
        },
        TileId {
            level: id.level + 1,
            x: id.x * 2 + 1,
            y: id.y * 2 + 1,
        },
    ]
}

fn distance_to_tile(layout: &QuadtreeLayout, id: TileId, view: &Viewpoint) -> f64 {
    let (ox, oy) = layout.tile_origin(id);
    let size = layout.tile_size(id.level);
    let closest_x = view.x.clamp(ox, ox + size);
    let closest_z = view.z.clamp(oy, oy + size);
    let dx = view.x - closest_x;
    let dz = view.z - closest_z;
    let vertical = view.y - view.reference_elevation_m;
    (dx * dx + dz * dz + vertical * vertical).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quadtree::QuadtreeLayout;
    use crate::tileindex::Wgs84Bounds;

    fn layout() -> QuadtreeLayout {
        QuadtreeLayout::for_bounds(
            Wgs84Bounds {
                west: 0.50,
                south: 42.57,
                east: 0.73,
                north: 42.71,
            },
            8,
            Some(3),
            30.0,
        )
        .unwrap()
    }

    #[test]
    fn a_high_camera_keeps_the_root() {
        let layout = layout();
        let selected = select_tiles(&layout, 0.0, 80_000.0, 0.0, 2_000.0, 2.0);
        assert_eq!(
            selected,
            vec![TileId {
                level: 0,
                x: 0,
                y: 0
            }]
        );
    }

    #[test]
    fn selection_partitions_the_root() {
        let layout = layout();
        let selected = select_tiles(&layout, -2_000.0, 2_200.0, -4_000.0, 2_000.0, 1.5);
        let area: f64 = selected
            .iter()
            .map(|id| {
                let size = layout.tile_size(id.level);
                size * size
            })
            .sum();
        assert!((area - layout.root_size_m * layout.root_size_m).abs() < 1e-4);

        let mut fine = false;
        for i in 0..12 {
            for j in 0..12 {
                let x = layout.origin_x + (i as f64 + 0.37) / 12.0 * layout.root_size_m;
                let z = layout.origin_y + (j as f64 + 0.37) / 12.0 * layout.root_size_m;
                let hits = selected
                    .iter()
                    .filter(|id| tile_contains(&layout, **id, x, z))
                    .count();
                assert_eq!(hits, 1, "point {x},{z}");
                if selected.iter().any(|id| id.level == layout.max_level) {
                    fine = true;
                }
            }
        }
        assert!(fine, "a low camera should open the finest level somewhere");
    }

    fn tile_contains(layout: &QuadtreeLayout, id: TileId, x: f64, z: f64) -> bool {
        let (ox, oy) = layout.tile_origin(id);
        let size = layout.tile_size(id.level);
        x >= ox && z >= oy && x < ox + size && z < oy + size
    }
}
