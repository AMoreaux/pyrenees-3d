//! Read a single-band floating-point GeoTIFF into a [`DemRaster`].
//!
//! Copernicus GLO-30 COGs are deflate-compressed, tiled, and use the floating
//! point predictor. The `tiff` crate decodes that combination. Geographic
//! placement comes from ModelTiepoint and ModelPixelScale: raster coordinate
//! `(i, j)` maps to `(lon, lat)`, and row increases south.

use std::io::{Read, Seek};

use anyhow::{anyhow, bail, Context, Result};
use pyren3d_terrain::DemRaster;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoRef {
    pub origin_lon: f64,
    pub origin_lat: f64,
    pub pixel_size_lon: f64,
    pub pixel_size_lat: f64,
}

/// `scale` is ModelPixelScale `(sx, sy, sz)`. `tie` is ModelTiepoint
/// `(i, j, k, lon, lat, z)` for one point. The returned origin is the outer
/// north-west corner of pixel `(0, 0)`.
pub fn georeference(scale: &[f64], tie: &[f64]) -> Result<GeoRef> {
    if scale.len() < 2 || tie.len() < 6 {
        bail!("GeoTIFF is missing ModelPixelScale or ModelTiepoint");
    }
    let scale_x = scale[0];
    let scale_y = scale[1];
    if scale_x <= 0.0 || scale_y <= 0.0 {
        bail!("GeoTIFF pixel scale must be positive, got {scale_x}, {scale_y}");
    }
    let i = tie[0];
    let j = tie[1];
    let lon = tie[3];
    let lat = tie[4];
    Ok(GeoRef {
        origin_lon: lon - i * scale_x,
        // Latitude falls as the row index rises.
        origin_lat: lat + j * scale_y,
        pixel_size_lon: scale_x,
        pixel_size_lat: scale_y,
    })
}

pub fn read_dem<R: Read + Seek>(reader: R) -> Result<DemRaster> {
    let mut decoder = Decoder::new(reader).context("open GeoTIFF")?;
    let (width, height) = decoder.dimensions().context("GeoTIFF dimensions")?;
    let scale = decoder
        .get_tag_f64_vec(Tag::ModelPixelScaleTag)
        .context("ModelPixelScale")?;
    let tie = decoder
        .get_tag_f64_vec(Tag::ModelTiepointTag)
        .context("ModelTiepoint")?;
    let geo = georeference(&scale, &tie)?;
    let image = decoder.read_image().context("decode GeoTIFF")?;
    let samples = match image {
        DecodingResult::F32(values) => values,
        DecodingResult::F64(values) => values.into_iter().map(|v| v as f32).collect(),
        _ => bail!("expected a floating-point elevation band"),
    };
    DemRaster::new(
        width as usize,
        height as usize,
        geo.origin_lon,
        geo.origin_lat,
        geo.pixel_size_lon,
        geo.pixel_size_lat,
        samples,
    )
    .map_err(|err| anyhow!(err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glo30_tiepoint_is_the_north_west_corner() {
        let scale = 1.0 / 3600.0;
        let geo = georeference(&[scale, scale, 0.0], &[0.0, 0.0, 0.0, 0.0, 43.0, 0.0]).unwrap();
        assert!((geo.origin_lon - 0.0).abs() < 1e-12);
        assert!((geo.origin_lat - 43.0).abs() < 1e-12);
        assert!((geo.pixel_size_lon - scale).abs() < 1e-15);
    }

    #[test]
    fn reads_the_copernicus_cog_when_requested() {
        let Ok(path) = std::env::var("PYREN3D_DEM") else {
            return;
        };
        let file = std::fs::File::open(&path).unwrap_or_else(|err| panic!("open {path}: {err}"));
        let dem = read_dem(file).unwrap();
        assert_eq!(dem.width, 3600);
        assert_eq!(dem.height, 3600);
        assert!((dem.origin_lon - 0.0).abs() < 1e-9);
        assert!((dem.origin_lat - 43.0).abs() < 1e-9);
        let aneto = dem.sample_bilinear(0.65665, 42.63115).unwrap();
        assert!((3_200.0..3_450.0).contains(&aneto), "Aneto posting {aneto}");
    }
}
