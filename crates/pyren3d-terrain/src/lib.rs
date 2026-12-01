//! Shared terrain model for the Maladeta heightmap quadtree.
//!
//! The native CLI writes this format. The wasm viewer reads it. Neither side
//! owns a second copy of the projection, the tile indexing, or the mesh build.

mod card;
mod encoding;
mod labels;
mod lod;
mod mesh;
mod occlusion;
mod peaks;
mod projection;
mod quadtree;
mod raster;
mod search;
mod tileindex;

pub use card::{
    card_markup, key_closes_card, panel_rect, peak_card, Figure, PeakCard, OSM_ELE_SOURCE,
    OSM_NODE_SOURCE, PANEL_MARGIN_PX, PANEL_WIDTH_PX, UIAA_SOURCE,
};
pub use encoding::{decode_u16_le, encode_u16_le, meters_to_u16, u16_to_meters, NODATA_U16};
pub use labels::{
    altitude_tooltip, format_distance_km, visibility, LabelInput, LabelLayout, LabelMember,
    LabelMode, LeaderStyle, PlacedLabel,
};
pub use lod::select_tiles;
pub use mesh::{build_mesh, MeshError, TerrainMesh, TerrainVertex};
pub use occlusion::{anchor_metres, occluded_by_ridge};
pub use peaks::{
    format_metres, peaks_from_geojson, peaks_from_overpass, peaks_to_geojson, tier_of, Peak, Tier,
};
pub use projection::LocalProjection;
pub use quadtree::{LayoutError, QuadtreeLayout, TileId, DEFAULT_SEGMENTS, TARGET_SPACING_M};
pub use raster::{DemRaster, RasterError};
pub use search::{fold_name, search_peaks, SEARCH_LIMIT};
pub use tileindex::{
    IndexMeta, TileIndex, Wgs84Bounds, ATTRIBUTION_WORLDDEM30, ENCODING_U16_DECIMETERS,
    FORMAT_NAME, FORMAT_VERSION,
};
