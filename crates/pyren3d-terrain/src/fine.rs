//! Fine quadtree levels (US-15): which tiles exist, and how the fine heights
//! meet the GLO-30 base.
//!
//! MDT05 and GLO-30 do not agree to better than several metres (a 5 m grid
//! against a 30 m one, plus two vertical datums). No constant offset is
//! applied between them. Where the MDT05 raster ends, the fine heights are
//! blended toward the GLO-30 parent over a narrow band so the terrain does not
//! step at the edge of the coverage.

use std::collections::HashMap;

use crate::encoding::{meters_to_u16, NODATA_U16};
use crate::quadtree::{QuadtreeLayout, TileId};
use crate::raster::DemRaster;
use crate::tileindex::{LevelRange, Wgs84Bounds};

/// First level served from MDT05. Levels below it are the complete GLO-30 base.
pub const FINE_MIN_LEVEL: u32 = 5;
/// Last level served from MDT05 (spacing about 4.6 m on the Maladeta root).
pub const FINE_MAX_LEVEL: u32 = 6;
/// Default width of the blend band inside the MDT05 edge, in metres.
pub const DEFAULT_FEATHER_M: f64 = 50.0;

/// Weight of the fine height, 0 at the raster edge and 1 from `band_m` inward
/// (smoothstep). A band of zero or less disables the blend.
pub fn feather_weight(inside_m: f64, band_m: f64) -> f32 {
    if band_m <= 0.0 {
        return 1.0;
    }
    let t = (inside_m / band_m).clamp(0.0, 1.0) as f32;
    t * t * (3.0 - 2.0 * t)
}

/// Fine height blended toward the base (parent) height. `weight` 1 keeps the
/// fine value, 0 keeps the parent. Missing data falls back to the other side;
/// nothing is added to either value.
pub fn blend_toward_parent(fine: Option<f32>, parent: Option<f32>, weight: f32) -> Option<f32> {
    match (fine, parent) {
        (Some(fine), Some(parent)) => {
            let w = weight.clamp(0.0, 1.0);
            Some(parent + (fine - parent) * w)
        }
        (Some(fine), None) => Some(fine),
        (None, parent) => parent,
    }
}

/// Distance in metres from a point to the nearest edge of `coverage`, positive
/// inside and negative outside. Uses the layout's local metres.
pub fn inside_distance_m(layout: &QuadtreeLayout, coverage: Wgs84Bounds, x: f64, y: f64) -> f64 {
    let (west, south) = layout.projection.to_local(coverage.west, coverage.south);
    let (east, north) = layout.projection.to_local(coverage.east, coverage.north);
    (x - west).min(east - x).min(y - south).min(north - y)
}

/// Tiles of `level` that touch `coverage`, inclusive.
fn touching(layout: &QuadtreeLayout, level: u32, coverage: Wgs84Bounds) -> LevelRange {
    let (west, south) = layout.projection.to_local(coverage.west, coverage.south);
    let (east, north) = layout.projection.to_local(coverage.east, coverage.north);
    let size = layout.tile_size(level);
    let last = layout.tiles_per_side(level) - 1;
    let index = |value: f64, origin: f64| -> u32 {
        (((value - origin) / size).floor().max(0.0) as u32).min(last)
    };
    LevelRange {
        level,
        x_min: index(west, layout.origin_x),
        x_max: index(east, layout.origin_x),
        y_min: index(south, layout.origin_y),
        y_max: index(north, layout.origin_y),
    }
}

/// The tiles written for levels `min_level..=max_level`.
///
/// `min_level` takes every tile that touches the coverage. Each deeper level
/// is the set of all children of the level above. A parent in the set then
/// always has its four children in it, so the viewer can split it without a
/// hole, even on the rim of the raster.
pub fn level_ranges(
    layout: &QuadtreeLayout,
    coverage: Wgs84Bounds,
    min_level: u32,
    max_level: u32,
) -> Vec<LevelRange> {
    let mut ranges = Vec::new();
    if min_level == 0 || max_level < min_level {
        return ranges;
    }
    // The parent level decides which tiles exist; its children follow.
    let parent = touching(layout, min_level - 1, coverage);
    let mut range = LevelRange {
        level: min_level,
        x_min: parent.x_min * 2,
        x_max: parent.x_max * 2 + 1,
        y_min: parent.y_min * 2,
        y_max: parent.y_max * 2 + 1,
    };
    ranges.push(range);
    for level in (min_level + 1)..=max_level {
        range = LevelRange {
            level,
            x_min: range.x_min * 2,
            x_max: range.x_max * 2 + 1,
            y_min: range.y_min * 2,
            y_max: range.y_max * 2 + 1,
        };
        ranges.push(range);
    }
    ranges
}

/// Sample one fine tile from `dem`, blended toward the base tiles.
///
/// `base` holds the complete GLO-30 levels. Each post takes the fine height,
/// pulled toward the base height by [`feather_weight`] within `feather_m` of
/// the raster edge; outside the raster, or where the fine DEM has no value,
/// it is the base height. Every post is a function of its world position
/// alone, so tiles of one level share their edge posts exactly.
pub fn encode_fine_tile(
    layout: &QuadtreeLayout,
    dem: &DemRaster,
    base: &HashMap<TileId, Vec<u16>>,
    coverage: Wgs84Bounds,
    feather_m: f64,
    id: TileId,
) -> Vec<u16> {
    let n = layout.samples();
    let mut samples = Vec::with_capacity((n * n) as usize);
    for row in 0..n {
        for col in 0..n {
            let (x, y) = layout.sample_world(id, col, row);
            let (lon, lat) = layout.projection.to_wgs84(x, y);
            let fine = dem.sample_bilinear(lon, lat);
            let weight = match fine {
                Some(_) => feather_weight(inside_distance_m(layout, coverage, x, y), feather_m),
                None => 0.0,
            };
            let parent = if weight < 1.0 {
                layout.sample_elevation(base, x, y)
            } else {
                None
            };
            samples
                .push(blend_toward_parent(fine, parent, weight).map_or(NODATA_U16, meters_to_u16));
        }
    }
    samples
}

/// Every tile of `ranges`, row by row.
pub fn tiles_in(ranges: &[LevelRange]) -> Vec<TileId> {
    let mut tiles = Vec::new();
    for range in ranges {
        for y in range.y_min..=range.y_max {
            for x in range.x_min..=range.x_max {
                tiles.push(TileId {
                    level: range.level,
                    x,
                    y,
                });
            }
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::encode_u16_le;

    fn maladeta() -> Wgs84Bounds {
        Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        }
    }

    fn known_layout() -> QuadtreeLayout {
        QuadtreeLayout::for_bounds(maladeta(), 64, Some(4), 30.0).unwrap()
    }

    #[test]
    fn levels_five_and_six_match_mdt05_spacing() {
        let layout = known_layout();
        assert!((layout.root_size_m - 18_863.54).abs() < 0.01);
        let five = layout.tile_size(5) / f64::from(layout.segments);
        let six = layout.tile_size(6) / f64::from(layout.segments);
        assert!((five - 9.21).abs() < 0.01, "{five}");
        assert!((six - 4.605).abs() < 0.01, "{six}");
    }

    #[test]
    fn ranges_for_the_maladeta_box() {
        let layout = known_layout();
        let ranges = level_ranges(&layout, maladeta(), FINE_MIN_LEVEL, FINE_MAX_LEVEL);
        assert_eq!(ranges.len(), 2);
        // The box fills the root from west to east, so every column is used.
        for range in &ranges {
            assert_eq!(range.x_min, 0);
            assert_eq!(range.x_max, layout.tiles_per_side(range.level) - 1);
            assert!(range.y_min > 0 && range.y_max < layout.tiles_per_side(range.level) - 1);
        }
        let tiles = tiles_in(&ranges);
        assert_eq!(
            tiles.len() as u64,
            ranges.iter().map(LevelRange::tile_count).sum::<u64>()
        );
        // The brief estimates about 36 MB for the box (43.3 MB for the square).
        let bytes = tiles.len() * 65 * 65 * 2;
        assert!(
            (33_000_000..=40_000_000).contains(&bytes),
            "{} tiles, {bytes} bytes",
            tiles.len()
        );
        assert!(bytes < 43_264_000, "must be below the full square");
        // A full square would be 4^5 + 4^6 = 5120 tiles of 8450 bytes.
        assert_eq!(5_120 * 8_450, 43_264_000);
    }

    #[test]
    fn a_tile_is_8450_bytes() {
        let samples = vec![0u16; 65 * 65];
        assert_eq!(encode_u16_le(&samples).len(), 8_450);
    }

    #[test]
    fn a_split_parent_always_has_its_four_children() {
        let layout = known_layout();
        let ranges = level_ranges(&layout, maladeta(), FINE_MIN_LEVEL, FINE_MAX_LEVEL);
        let tiles = tiles_in(&ranges);
        let has = |id: TileId| ranges.iter().any(|range| range.contains(id));
        for id in tiles.iter().filter(|id| id.level == FINE_MIN_LEVEL) {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                assert!(has(TileId {
                    level: id.level + 1,
                    x: id.x * 2 + dx,
                    y: id.y * 2 + dy,
                }));
            }
        }
        // And level 4, the base, is complete, so each level-4 parent that
        // touches the box has its four level-5 children.
        let base = touching(&layout, 4, maladeta());
        for y in base.y_min..=base.y_max {
            for x in base.x_min..=base.x_max {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    assert!(has(TileId {
                        level: 5,
                        x: x * 2 + dx,
                        y: y * 2 + dy,
                    }));
                }
            }
        }
    }

    #[test]
    fn the_blend_is_the_parent_at_the_edge_and_the_fine_height_inside() {
        let band = 50.0;
        assert_eq!(feather_weight(0.0, band), 0.0);
        assert_eq!(feather_weight(-10.0, band), 0.0);
        assert_eq!(feather_weight(50.0, band), 1.0);
        assert_eq!(feather_weight(500.0, band), 1.0);
        let mid = feather_weight(25.0, band);
        assert!((mid - 0.5).abs() < 1e-6);
        let mut last = 0.0;
        for step in 0..=50 {
            let w = feather_weight(f64::from(step), band);
            assert!(w >= last, "monotone");
            last = w;
        }
        assert_eq!(feather_weight(1.0, 0.0), 1.0, "no band, no blend");

        // At the edge the result is the GLO-30 value, 12 m off the fine one.
        assert_eq!(
            blend_toward_parent(Some(2_012.0), Some(2_000.0), 0.0),
            Some(2_000.0)
        );
        assert_eq!(
            blend_toward_parent(Some(2_012.0), Some(2_000.0), 1.0),
            Some(2_012.0)
        );
        let half = blend_toward_parent(Some(2_012.0), Some(2_000.0), 0.5).unwrap();
        assert!((half - 2_006.0).abs() < 1e-4);
    }

    #[test]
    fn the_blend_invents_no_offset() {
        // Same height on both sides: the blend returns it for every weight.
        for step in 0..=10 {
            let w = step as f32 / 10.0;
            assert_eq!(
                blend_toward_parent(Some(1_234.5), Some(1_234.5), w),
                Some(1_234.5)
            );
        }
        // Missing data falls back to the other source, unchanged.
        assert_eq!(blend_toward_parent(None, Some(1_500.0), 1.0), Some(1_500.0));
        assert_eq!(blend_toward_parent(Some(1_700.0), None, 0.0), Some(1_700.0));
        assert_eq!(blend_toward_parent(None, None, 0.5), None);
    }

    #[test]
    fn the_height_step_across_the_edge_is_bounded_by_the_band() {
        // A 12 m disagreement between the sources, crossed over the band,
        // gives a slope no steeper than 1.5 × 12 / 50 (smoothstep maximum).
        let band = 50.0;
        let (fine, parent) = (2_012.0f32, 2_000.0f32);
        let mut previous = parent;
        for step in 0..=100 {
            let inside = f64::from(step) * 0.5;
            let h = blend_toward_parent(Some(fine), Some(parent), feather_weight(inside, band))
                .unwrap();
            let slope = (h - previous).abs() / 0.5;
            assert!(
                slope <= 1.5 * 12.0 / 50.0 + 1e-4,
                "slope {slope} at {inside}"
            );
            previous = h;
        }
        assert!((previous - fine).abs() < 1e-4);
    }

    #[test]
    fn inside_distance_is_signed() {
        let layout = known_layout();
        let cov = maladeta();
        let (cx, cy) = layout.projection.to_local(0.615, 42.64);
        let centre = inside_distance_m(&layout, cov, cx, cy);
        assert!((centre - 7_776.0).abs() < 10.0, "{centre}");
        let (wx, wy) = layout.projection.to_local(cov.west, 42.64);
        assert!(inside_distance_m(&layout, cov, wx, wy).abs() < 1e-6);
        assert!(inside_distance_m(&layout, cov, wx - 100.0, wy) < 0.0);
    }
}
