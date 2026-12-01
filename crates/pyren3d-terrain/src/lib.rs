//! Shared terrain model for the Maladeta heightmap quadtree.
//!
//! The native CLI writes this format. The wasm viewer reads it. Neither side
//! owns a second copy of the projection, the tile indexing, or the mesh build.

mod encoding;
mod lod;
mod mesh;
mod projection;
mod quadtree;
mod raster;
mod tileindex;

pub use encoding::{decode_u16_le, encode_u16_le, meters_to_u16, u16_to_meters, NODATA_U16};
pub use lod::select_tiles;
pub use mesh::{build_mesh, MeshError, TerrainMesh, TerrainVertex};
pub use projection::LocalProjection;
pub use quadtree::{LayoutError, QuadtreeLayout, TileId, DEFAULT_SEGMENTS, TARGET_SPACING_M};
pub use raster::{DemRaster, RasterError};
pub use tileindex::{
    IndexMeta, TileIndex, Wgs84Bounds, ATTRIBUTION_WORLDDEM30, ENCODING_U16_DECIMETERS,
    FORMAT_NAME, FORMAT_VERSION,
};
