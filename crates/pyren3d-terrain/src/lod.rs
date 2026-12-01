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
    let policy = SplitPolicy {
        max_level: layout.max_level,
        fine_min_level: u32::MAX,
        split_factor,
        fine_split_factor: split_factor,
    };
    select_gated(
        layout,
        [camera_x, camera_y, camera_z],
        reference_elevation_m,
        policy,
        &|_| true,
    )
    .leaves
}

/// How far the quadtree may split (US-15).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitPolicy {
    /// Deepest level a tile may be split into.
    pub max_level: u32,
    /// First level served from the fine DEM.
    pub fine_min_level: u32,
    pub split_factor: f64,
    /// Split factor for splits whose children are at `fine_min_level` or deeper.
    pub fine_split_factor: f64,
}

/// Result of [`select_gated`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// Tiles to draw. They partition the root.
    pub leaves: Vec<TileId>,
    /// Every tile the walk reached, leaves included. Tiles of a fine level in
    /// here are the ones worth keeping loaded.
    pub visited: Vec<TileId>,
}

/// Like [`select_tiles`], with a level cap and a gate. A tile splits only if
/// the camera is close enough, the cap allows it, and `has_tile` is true for
/// all four children. A child that is missing (not loaded yet, outside the
/// fine DEM, evicted) therefore leaves the parent in place: the base is
/// always complete, so the partition never has a hole.
pub fn select_gated(
    layout: &QuadtreeLayout,
    camera: [f64; 3],
    reference_elevation_m: f64,
    policy: SplitPolicy,
    has_tile: &dyn Fn(TileId) -> bool,
) -> Selection {
    let view = Viewpoint {
        x: camera[0],
        y: camera[1],
        z: camera[2],
        reference_elevation_m,
        policy: SplitPolicy {
            split_factor: policy.split_factor.max(0.1),
            fine_split_factor: policy.fine_split_factor.max(0.1),
            max_level: policy.max_level.min(layout.max_level),
            ..policy
        },
    };
    let mut out = Selection::default();
    select_node(
        layout,
        TileId {
            level: 0,
            x: 0,
            y: 0,
        },
        &view,
        has_tile,
        &mut out,
    );
    out
}

struct Viewpoint {
    x: f64,
    y: f64,
    z: f64,
    reference_elevation_m: f64,
    policy: SplitPolicy,
}

fn select_node(
    layout: &QuadtreeLayout,
    id: TileId,
    view: &Viewpoint,
    has_tile: &dyn Fn(TileId) -> bool,
    out: &mut Selection,
) {
    out.visited.push(id);
    let size = layout.tile_size(id.level);
    let distance = distance_to_tile(layout, id, view);
    let policy = &view.policy;
    let factor = if id.level + 1 >= policy.fine_min_level {
        policy.fine_split_factor
    } else {
        policy.split_factor
    };
    let kids = children(id);
    if id.level < policy.max_level
        && distance < size * factor
        && kids.iter().all(|child| has_tile(*child))
    {
        for child in kids {
            select_node(layout, child, view, has_tile, out);
        }
    } else {
        out.leaves.push(id);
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

    fn fine_layout() -> QuadtreeLayout {
        QuadtreeLayout::for_bounds(
            Wgs84Bounds {
                west: 0.50,
                south: 42.57,
                east: 0.73,
                north: 42.71,
            },
            8,
            Some(6),
            30.0,
        )
        .unwrap()
    }

    fn policy(max_level: u32) -> SplitPolicy {
        SplitPolicy {
            max_level,
            fine_min_level: 5,
            split_factor: 4.0,
            fine_split_factor: 2.5,
        }
    }

    fn area(layout: &QuadtreeLayout, tiles: &[TileId]) -> f64 {
        tiles
            .iter()
            .map(|id| layout.tile_size(id.level).powi(2))
            .sum()
    }

    #[test]
    fn the_cap_stops_the_split() {
        let layout = fine_layout();
        let near = [0.0, 2_300.0, 0.0];
        for cap in [4u32, 5, 6] {
            let out = select_gated(&layout, near, 2_200.0, policy(cap), &|_| true);
            let deepest = out.leaves.iter().map(|id| id.level).max().unwrap();
            assert_eq!(deepest, cap, "cap {cap}");
            assert!((area(&layout, &out.leaves) - layout.root_size_m.powi(2)).abs() < 1e-3);
        }
    }

    #[test]
    fn a_missing_child_keeps_the_parent_and_never_opens_a_hole() {
        let layout = fine_layout();
        let near = [0.0, 2_300.0, 0.0];
        // Only levels 0..=4 are loaded: the cap asks for 6, the gate refuses.
        let base_only = select_gated(&layout, near, 2_200.0, policy(6), &|id| id.level <= 4);
        assert_eq!(base_only.leaves.iter().map(|id| id.level).max(), Some(4));
        assert!((area(&layout, &base_only.leaves) - layout.root_size_m.powi(2)).abs() < 1e-3);

        // Fine tiles only in the east half: the west keeps level 4.
        let half = select_gated(&layout, near, 2_200.0, policy(6), &|id| {
            id.level <= 4 || id.x >= layout.tiles_per_side(id.level) / 2
        });
        assert!((area(&layout, &half.leaves) - layout.root_size_m.powi(2)).abs() < 1e-3);
    }

    #[test]
    fn lowering_the_cap_leaves_no_hole() {
        let layout = fine_layout();
        let near = [0.0, 2_300.0, 0.0];
        let mut previous = u32::MAX;
        for cap in [6u32, 5, 4] {
            let out = select_gated(&layout, near, 2_200.0, policy(cap), &|_| true);
            assert!((area(&layout, &out.leaves) - layout.root_size_m.powi(2)).abs() < 1e-3);
            let count = out.leaves.len() as u32;
            assert!(count <= previous || previous == u32::MAX);
            previous = count;
        }
    }

    #[test]
    fn a_high_camera_does_not_ask_for_fine_tiles() {
        let layout = fine_layout();
        let out = select_gated(&layout, [0.0, 4_100.0, 0.0], 2_200.0, policy(6), &|_| true);
        assert!(out.leaves.iter().all(|id| id.level < 6));
        let wanted = out.visited.iter().filter(|id| id.level >= 5).count();
        assert!(wanted < 400, "{wanted}");
    }

    #[test]
    fn the_visited_set_includes_the_leaves() {
        let layout = fine_layout();
        let out = select_gated(&layout, [0.0, 2_300.0, 0.0], 2_200.0, policy(6), &|_| true);
        for leaf in &out.leaves {
            assert!(out.visited.contains(leaf));
        }
    }

    fn tile_contains(layout: &QuadtreeLayout, id: TileId, x: f64, z: f64) -> bool {
        let (ox, oy) = layout.tile_origin(id);
        let size = layout.tile_size(id.level);
        x >= ox && z >= oy && x < ox + size && z < oy + size
    }
}
