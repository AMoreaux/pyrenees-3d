//! JSON manifest written next to the `.u16` tiles.

use serde::{Deserialize, Serialize};

use crate::projection::LocalProjection;
use crate::quadtree::QuadtreeLayout;

pub const FORMAT_NAME: &str = "pyren3d-height-quadtree";
pub const FORMAT_VERSION: u32 = 1;
pub const ENCODING_U16_DECIMETERS: &str = "u16le_decimeters";

/// Licence line required once a Copernicus WorldDEM-30 raster has been adapted.
pub const ATTRIBUTION_WORLDDEM30: &str = "Produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018, provided under COPERNICUS by the European Union and ESA, all rights reserved.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wgs84Bounds {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IndexMeta {
    pub name: String,
    pub attribution: String,
    pub product: String,
    pub tile: String,
    pub url: String,
    pub vertical_datum: String,
    pub bounds: Wgs84Bounds,
    pub elevation_min_m: f32,
    pub elevation_max_m: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileIndex {
    pub format: String,
    pub format_version: u32,
    pub name: String,
    pub attribution: String,
    pub source: SourceMeta,
    pub vertical_datum: String,
    pub bounds_wgs84: Wgs84Bounds,
    pub projection: ProjectionMeta,
    pub origin_x_m: f64,
    pub origin_y_m: f64,
    pub root_size_m: f64,
    pub max_level: u32,
    pub segments: u32,
    pub samples: u32,
    /// `"u16le_decimeters"`: little-endian `u16`, decimetres above the geoid, `65535` = nodata.
    pub encoding: String,
    pub nodata: u16,
    pub elevation_min_m: f32,
    pub elevation_max_m: f32,
    /// File row 0 is the northern edge of the tile.
    pub row_order: String,
    /// Tile `y` increases toward north. Tile `x` increases toward east.
    pub tile_axes: String,
    /// Relative URL pattern from the directory that contains `index.json`.
    pub tile_url_pattern: String,
    /// Finer levels added by `pyren3d-dem detail` (US-15). Absent on a plain
    /// GLO-30 tileset: `max_level` is then the last level there is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<DetailMeta>,
}

/// Credit required once MDT05 tiles are on screen (Orden FOM/2807/2015).
pub const ATTRIBUTION_MDT05: &str =
    "Obra derivada de MDT05 (1.ª cobertura PNOA-LiDAR) © Instituto Geográfico Nacional / CNIG.";

/// Tiles of one level that exist on disk, as an inclusive rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelRange {
    pub level: u32,
    pub x_min: u32,
    pub x_max: u32,
    pub y_min: u32,
    pub y_max: u32,
}

impl LevelRange {
    pub fn contains(&self, id: crate::quadtree::TileId) -> bool {
        id.level == self.level
            && (self.x_min..=self.x_max).contains(&id.x)
            && (self.y_min..=self.y_max).contains(&id.y)
    }

    pub fn tile_count(&self) -> u64 {
        u64::from(self.x_max - self.x_min + 1) * u64::from(self.y_max - self.y_min + 1)
    }
}

/// Levels `min_level..=max_level` come from a finer DEM than the base levels.
/// Only the tiles listed in `levels` exist; the base levels stay complete.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DetailMeta {
    pub min_level: u32,
    pub max_level: u32,
    pub product: String,
    pub coverage_id: String,
    pub url: String,
    /// MTN50 sheets the raster covers.
    pub sheets: Vec<String>,
    pub licence: String,
    pub attribution: String,
    pub vertical_datum: String,
    /// Extent of the source raster. Outside it the tiles repeat the base levels.
    pub coverage_wgs84: Wgs84Bounds,
    /// Width of the band, inside the raster edge, where the fine heights are
    /// blended toward the base levels.
    pub feather_m: f64,
    pub levels: Vec<LevelRange>,
}

impl DetailMeta {
    pub fn has_tile(&self, id: crate::quadtree::TileId) -> bool {
        self.levels.iter().any(|range| range.contains(id))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceMeta {
    pub product: String,
    pub tile: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectionMeta {
    pub kind: String,
    pub center_lon_deg: f64,
    pub center_lat_deg: f64,
    pub meters_per_deg_lon: f64,
    pub meters_per_deg_lat: f64,
    pub note: String,
}

impl TileIndex {
    pub fn from_layout(layout: &QuadtreeLayout, meta: IndexMeta) -> Self {
        Self {
            format: FORMAT_NAME.to_string(),
            format_version: FORMAT_VERSION,
            name: meta.name,
            attribution: meta.attribution,
            source: SourceMeta {
                product: meta.product,
                tile: meta.tile,
                url: meta.url,
            },
            vertical_datum: meta.vertical_datum,
            bounds_wgs84: meta.bounds,
            projection: ProjectionMeta {
                kind: "local_equirectangular".to_string(),
                center_lon_deg: layout.projection.center_lon_deg,
                center_lat_deg: layout.projection.center_lat_deg,
                meters_per_deg_lon: layout.projection.meters_per_deg_lon,
                meters_per_deg_lat: layout.projection.meters_per_deg_lat,
                note: "X east and Y north in metres, origin at the projection centre. Heights are orthometric metres on the DEM vertical datum, not ellipsoidal.".to_string(),
            },
            origin_x_m: layout.origin_x,
            origin_y_m: layout.origin_y,
            root_size_m: layout.root_size_m,
            max_level: layout.max_level,
            segments: layout.segments,
            samples: layout.samples(),
            encoding: ENCODING_U16_DECIMETERS.to_string(),
            nodata: crate::encoding::NODATA_U16,
            elevation_min_m: meta.elevation_min_m,
            elevation_max_m: meta.elevation_max_m,
            row_order: "north_to_south".to_string(),
            tile_axes: "x_east_y_north".to_string(),
            tile_url_pattern: "{level}/{x}/{y}.u16".to_string(),
            detail: None,
        }
    }

    pub fn layout(&self) -> QuadtreeLayout {
        QuadtreeLayout {
            projection: LocalProjection {
                center_lon_deg: self.projection.center_lon_deg,
                center_lat_deg: self.projection.center_lat_deg,
                meters_per_deg_lon: self.projection.meters_per_deg_lon,
                meters_per_deg_lat: self.projection.meters_per_deg_lat,
            },
            origin_x: self.origin_x_m,
            origin_y: self.origin_y_m,
            root_size_m: self.root_size_m,
            max_level: self.max_level,
            segments: self.segments,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quadtree::QuadtreeLayout;

    #[test]
    fn index_roundtrips_the_layout() {
        let bounds = Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        };
        let layout = QuadtreeLayout::for_bounds(bounds, 64, Some(4), 30.0).unwrap();
        let index = TileIndex::from_layout(
            &layout,
            IndexMeta {
                name: "maladeta".to_string(),
                attribution: ATTRIBUTION_WORLDDEM30.to_string(),
                product: "Copernicus DEM GLO-30".to_string(),
                tile: "Copernicus_DSM_COG_10_N42_00_E000_00_DEM".to_string(),
                url: "https://example.invalid/dem.tif".to_string(),
                vertical_datum: "EGM2008".to_string(),
                bounds,
                elevation_min_m: 1_000.0,
                elevation_max_m: 3_364.0,
            },
        );
        let json = serde_json::to_string(&index).unwrap();
        let parsed: TileIndex = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.layout(), layout);
        assert!(parsed.attribution.contains("Copernicus WorldDEM-30"));
        assert_eq!(parsed.samples, 65);
        assert!(parsed.detail.is_none());
        assert!(!json.contains("detail"), "a plain tileset stays unchanged");
    }

    #[test]
    fn an_index_from_before_us15_still_parses() {
        let text = include_str!("../tests/index-glo30.json");
        let parsed: TileIndex = serde_json::from_str(text).unwrap();
        assert_eq!(parsed.max_level, 4);
        assert!(parsed.detail.is_none());
    }

    #[test]
    fn level_range_membership() {
        use crate::quadtree::TileId;
        let range = LevelRange {
            level: 5,
            x_min: 2,
            x_max: 3,
            y_min: 4,
            y_max: 7,
        };
        assert_eq!(range.tile_count(), 8);
        assert!(range.contains(TileId {
            level: 5,
            x: 3,
            y: 7
        }));
        assert!(!range.contains(TileId {
            level: 5,
            x: 4,
            y: 7
        }));
        assert!(!range.contains(TileId {
            level: 6,
            x: 3,
            y: 7
        }));
    }
}
