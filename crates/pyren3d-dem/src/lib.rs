//! Native preparation of the Maladeta heightmap quadtree.

mod geotiff;
mod tileset;

pub use geotiff::{georeference, read_dem, GeoRef};
pub use tileset::write_tileset;

pub const GLO30_TILE_NAME: &str = "Copernicus_DSM_COG_10_N42_00_E000_00_DEM";
pub const GLO30_URL: &str = "https://copernicus-dem-30m.s3.eu-central-1.amazonaws.com/Copernicus_DSM_COG_10_N42_00_E000_00_DEM/Copernicus_DSM_COG_10_N42_00_E000_00_DEM.tif";
