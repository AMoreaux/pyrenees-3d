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
    }
}
