//! Square quadtree laid over the geographic bounds in local metres.
//!
//! Level 0 is one tile. Level `n` splits each tile into four. Every tile stores
//! `segments + 1` samples along an edge so neighbouring tiles of the same level
//! share their boundary samples exactly (a one-sample overlap). The renderer
//! drops a geometric skirt from that border to hide cracks between levels.

use crate::encoding::meters_to_u16;
use crate::projection::LocalProjection;
use crate::raster::DemRaster;
use crate::tileindex::Wgs84Bounds;

/// Default interior resolution of one tile. 64 intervals, 65 samples.
pub const DEFAULT_SEGMENTS: u32 = 64;

/// Leaf spacing the CLI aims for. GLO-30 posts about 30 m.
pub const TARGET_SPACING_M: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileId {
    pub level: u32,
    pub x: u32,
    pub y: u32,
}

impl std::fmt::Display for TileId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.level, self.x, self.y)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuadtreeLayout {
    pub projection: LocalProjection,
    /// South-west corner of the root tile, local metres.
    pub origin_x: f64,
    pub origin_y: f64,
    pub root_size_m: f64,
    pub max_level: u32,
    pub segments: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    InvertedBounds,
    NonFiniteBounds,
    ZeroSegments,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::InvertedBounds => write!(f, "bounds are empty or inverted"),
            LayoutError::NonFiniteBounds => write!(f, "bounds must be finite"),
            LayoutError::ZeroSegments => write!(f, "a tile needs at least one segment"),
        }
    }
}

impl std::error::Error for LayoutError {}

impl QuadtreeLayout {
    /// Square root tile centred on `bounds`, expanded so the shorter side of
    /// the box is padded rather than stretched.
    pub fn for_bounds(
        bounds: Wgs84Bounds,
        segments: u32,
        max_level: Option<u32>,
        target_spacing_m: f64,
    ) -> Result<Self, LayoutError> {
        if segments == 0 {
            return Err(LayoutError::ZeroSegments);
        }
        let values = [bounds.west, bounds.south, bounds.east, bounds.north];
        if values.iter().any(|v| !v.is_finite()) {
            return Err(LayoutError::NonFiniteBounds);
        }
        if bounds.west >= bounds.east || bounds.south >= bounds.north {
            return Err(LayoutError::InvertedBounds);
        }
        let center_lon = (bounds.west + bounds.east) * 0.5;
        let center_lat = (bounds.south + bounds.north) * 0.5;
        let projection = LocalProjection::local_equirectangular(center_lon, center_lat);
        let (x0, y0) = projection.to_local(bounds.west, bounds.south);
        let (x1, y1) = projection.to_local(bounds.east, bounds.north);
        let root = (x1 - x0).abs().max((y1 - y0).abs());
        let max_level = max_level
            .unwrap_or_else(|| level_for_spacing(root, segments, target_spacing_m.max(1.0)));
        Ok(Self {
            projection,
            origin_x: -root * 0.5,
            origin_y: -root * 0.5,
            root_size_m: root,
            max_level,
            segments,
        })
    }

    pub fn samples(&self) -> u32 {
        self.segments + 1
    }

    pub fn tile_size(&self, level: u32) -> f64 {
        self.root_size_m / 2f64.powi(level as i32)
    }

    pub fn tiles_per_side(&self, level: u32) -> u32 {
        1u32 << level
    }

    /// South-west corner of `id` in local metres. Y increases north, X east.
    pub fn tile_origin(&self, id: TileId) -> (f64, f64) {
        let size = self.tile_size(id.level);
        (
            self.origin_x + id.x as f64 * size,
            self.origin_y + id.y as f64 * size,
        )
    }

    /// World position of sample `(col, row)`. Row 0 is the northern edge.
    pub fn sample_world(&self, id: TileId, col: u32, row_from_north: u32) -> (f64, f64) {
        let (ox, oy) = self.tile_origin(id);
        let size = self.tile_size(id.level);
        let step = size / self.segments as f64;
        let x = ox + col as f64 * step;
        let y = oy + size - row_from_north as f64 * step;
        (x, y)
    }

    pub fn contains_tile(&self, id: TileId) -> bool {
        let n = self.tiles_per_side(id.level);
        id.level <= self.max_level && id.x < n && id.y < n
    }

    pub fn all_tiles(&self) -> Vec<TileId> {
        let mut tiles = Vec::new();
        for level in 0..=self.max_level {
            let n = self.tiles_per_side(level);
            for y in 0..n {
                for x in 0..n {
                    tiles.push(TileId { level, x, y });
                }
            }
        }
        tiles
    }

    /// Sample the DEM into one tile. Row 0 is north. Shared edges use the same
    /// world positions on both tiles, so the encoded integers match.
    pub fn encode_tile(&self, dem: &DemRaster, id: TileId) -> Vec<u16> {
        let n = self.samples();
        let mut samples = Vec::with_capacity((n * n) as usize);
        for row in 0..n {
            for col in 0..n {
                let (x, y) = self.sample_world(id, col, row);
                let (lon, lat) = self.projection.to_wgs84(x, y);
                let encoded = match dem.sample_bilinear(lon, lat) {
                    Some(metres) => meters_to_u16(metres),
                    None => crate::encoding::NODATA_U16,
                };
                samples.push(encoded);
            }
        }
        samples
    }

    /// Bilinear height inside one decoded tile, in metres.
    pub fn sample_tile(&self, heights: &[u16], id: TileId, x: f64, y: f64) -> Option<f32> {
        let n = self.samples();
        if heights.len() != (n * n) as usize || !self.contains_tile(id) {
            return None;
        }
        let (ox, oy) = self.tile_origin(id);
        let size = self.tile_size(id.level);
        if size <= 0.0 || x < ox || y < oy || x > ox + size || y > oy + size {
            return None;
        }
        let seg = self.segments as f64;
        let fx = ((x - ox) / size * seg).clamp(0.0, seg);
        let row_f = ((oy + size - y) / size * seg).clamp(0.0, seg);
        let x0 = (fx.floor() as u32).min(self.segments);
        let y0 = (row_f.floor() as u32).min(self.segments);
        let x1 = (x0 + 1).min(self.segments);
        let y1 = (y0 + 1).min(self.segments);
        let tx = (fx - f64::from(x0)) as f32;
        let ty = (row_f - f64::from(y0)) as f32;
        let at = |col: u32, row: u32| -> Option<f32> {
            crate::encoding::u16_to_meters(heights[(row * n + col) as usize])
        };
        let top = blend(at(x0, y0), at(x1, y0), tx)?;
        let bottom = blend(at(x0, y1), at(x1, y1), tx)?;
        Some(top * (1.0 - ty) + bottom * ty)
    }

    /// Finest loaded tile that contains `(x, y)`, then a bilinear sample.
    pub fn sample_elevation(
        &self,
        tiles: &std::collections::HashMap<TileId, Vec<u16>>,
        x: f64,
        y: f64,
    ) -> Option<f32> {
        let mut id = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        if !tiles.contains_key(&id) {
            return None;
        }
        loop {
            if id.level >= self.max_level {
                break;
            }
            let child = self.child_containing(id, x, y)?;
            if tiles.contains_key(&child) {
                id = child;
            } else {
                break;
            }
        }
        self.sample_tile(tiles.get(&id)?, id, x, y)
    }

    fn child_containing(&self, parent: TileId, x: f64, y: f64) -> Option<TileId> {
        if parent.level >= self.max_level {
            return None;
        }
        let (ox, oy) = self.tile_origin(parent);
        let size = self.tile_size(parent.level);
        if x < ox || y < oy || x > ox + size || y > oy + size {
            return None;
        }
        let east = x >= ox + size * 0.5;
        let north = y >= oy + size * 0.5;
        Some(TileId {
            level: parent.level + 1,
            x: parent.x * 2 + u32::from(east),
            y: parent.y * 2 + u32::from(north),
        })
    }
}

fn blend(a: Option<f32>, b: Option<f32>, t: f32) -> Option<f32> {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    Some(a? * (1.0 - t) + b? * t)
}

pub fn level_for_spacing(root_size_m: f64, segments: u32, target_spacing_m: f64) -> u32 {
    let mut level = 0u32;
    while level < 12 {
        let spacing = root_size_m / (f64::from(segments) * 2f64.powi(level as i32));
        if spacing <= target_spacing_m {
            break;
        }
        level += 1;
    }
    level
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::u16_to_meters;
    use crate::tileindex::Wgs84Bounds;

    fn maladeta() -> Wgs84Bounds {
        Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        }
    }

    #[test]
    fn square_covers_the_geographic_box() {
        let bounds = maladeta();
        let layout = QuadtreeLayout::for_bounds(bounds, 64, None, TARGET_SPACING_M).unwrap();
        assert!((3..=5).contains(&layout.max_level), "{}", layout.max_level);
        let leaf = layout.tile_size(layout.max_level) / f64::from(layout.segments);
        let parent = layout.tile_size(layout.max_level - 1) / f64::from(layout.segments);
        assert!(leaf <= TARGET_SPACING_M, "{leaf}");
        assert!(parent > TARGET_SPACING_M, "{parent}");
        for (lon, lat) in [
            (bounds.west, bounds.south),
            (bounds.east, bounds.north),
            (bounds.west, bounds.north),
            (bounds.east, bounds.south),
        ] {
            let (x, y) = layout.projection.to_local(lon, lat);
            assert!(x >= layout.origin_x - 1e-6);
            assert!(x <= layout.origin_x + layout.root_size_m + 1e-6);
            assert!(y >= layout.origin_y - 1e-6);
            assert!(y <= layout.origin_y + layout.root_size_m + 1e-6);
        }
    }

    #[test]
    fn shared_edges_quantise_to_the_same_samples() {
        let bounds = maladeta();
        let layout = QuadtreeLayout::for_bounds(bounds, 4, Some(1), 30.0).unwrap();
        let dem = analytic_dem();
        let west = layout.encode_tile(
            &dem,
            TileId {
                level: 1,
                x: 0,
                y: 0,
            },
        );
        let east = layout.encode_tile(
            &dem,
            TileId {
                level: 1,
                x: 1,
                y: 0,
            },
        );
        let n = layout.samples();
        for row in 0..n {
            let left = west[(row * n + layout.segments) as usize];
            let right = east[(row * n) as usize];
            assert_eq!(left, right, "row {row}");
        }
    }

    #[test]
    fn tile_sample_is_linear_between_posts() {
        let layout = QuadtreeLayout {
            projection: LocalProjection::local_equirectangular(0.0, 0.0),
            origin_x: 0.0,
            origin_y: 0.0,
            root_size_m: 1_000.0,
            max_level: 0,
            segments: 4,
        };
        let n = layout.samples();
        let mut heights = vec![meters_to_u16(1_000.0); (n * n) as usize];
        for row in 0..n {
            for col in 0..n {
                let metres = 1_000.0 + col as f32 * 100.0;
                heights[(row * n + col) as usize] = meters_to_u16(metres);
            }
        }
        let id = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        let on_post = layout.sample_tile(&heights, id, 250.0, 500.0).unwrap();
        assert!((on_post - 1_100.0).abs() < 1e-3, "{on_post}");
        let between = layout.sample_tile(&heights, id, 125.0, 100.0).unwrap();
        assert!((between - 1_050.0).abs() < 1e-3, "{between}");
        let _ = u16_to_meters(heights[0]);
    }

    fn analytic_dem() -> DemRaster {
        let width = 40;
        let height = 40;
        let origin_lon = 0.40;
        let origin_lat = 42.80;
        let pixel_lon = (0.80 - origin_lon) / width as f64;
        let pixel_lat = (origin_lat - 42.50) / height as f64;
        let mut samples = Vec::with_capacity(width * height);
        for _row in 0..height {
            for col in 0..width {
                let lon = origin_lon + (col as f64 + 0.5) * pixel_lon;
                samples.push((1_200.0 + (lon - 0.50) * 1_000.0) as f32);
            }
        }
        DemRaster::new(
            width, height, origin_lon, origin_lat, pixel_lon, pixel_lat, samples,
        )
        .unwrap()
    }
}
