//! Native preparation of the Maladeta heightmap quadtree.

mod detail;
mod geotiff;
mod mosaic;
mod tileset;
mod wcs;

pub use detail::{add_detail, coverage_of, DetailOptions};
pub use geotiff::{ensure_geographic, georeference, read_dem, samples_from, GeoRef};
pub use mosaic::{mosaic, MosaicReport};
pub use tileset::write_tileset;
pub use wcs::{
    plan_strips, Strip, MDT05_COVERAGE_ID, MDT05_PIXEL_DEG, STRIP_OVERLAP_DEG, WCS_ENDPOINT,
    WCS_MAX_PX,
};

pub const GLO30_TILE_NAME: &str = "Copernicus_DSM_COG_10_N42_00_E000_00_DEM";
pub const GLO30_URL: &str = "https://copernicus-dem-30m.s3.eu-central-1.amazonaws.com/Copernicus_DSM_COG_10_N42_00_E000_00_DEM/Copernicus_DSM_COG_10_N42_00_E000_00_DEM.tif";

pub const MDT05_PRODUCT: &str = "MDT05, IGN / CNIG (1.ª cobertura PNOA-LiDAR, 5 m)";
pub const MDT05_LICENCE: &str = "Orden FOM/2807/2015, IGN data policy: licence compatible with CC-BY 4.0, attribution required; « Obra derivada de » for a derived work. https://www.ign.es/web/ign/portal/politica-datos";
/// MTN50 sheets that cover the Maladeta box.
pub const MDT05_SHEETS: [&str; 2] = ["MTN50 0180 Benasque (32-09)", "MTN50 0148 Vielha (32-08)"];
/// What is known, and not known, about the height reference. Nothing is shifted.
pub const MDT05_VERTICAL_DATUM: &str = "Orthometric heights (IGN: « alturas ortométricas », REDNAP, mean sea level at Alicante). The geoid model is not named in the product pages consulted. Not converted to the EGM2008 of the GLO-30 base and not shifted: MDT05 minus GLO-30 over the Maladeta box measured mean +0.07 m, median +0.44 m, std 9.6 m (see data/MDT05.md).";
