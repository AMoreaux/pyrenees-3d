//! Read a single-band elevation GeoTIFF into a [`DemRaster`].
//!
//! Copernicus GLO-30 COGs are deflate-compressed, tiled, and use the floating
//! point predictor. The `tiff` crate decodes that combination. The IGN MDT05
//! served by the INSPIRE WCS is a signed 16-bit integer band, so integer
//! samples are read too. Geographic placement comes from ModelTiepoint and
//! ModelPixelScale: raster coordinate `(i, j)` maps to `(lon, lat)`, and row
//! increases south. Projected rasters (the UTM sheets of the Centro de
//! Descargas) are refused rather than misplaced.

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

/// GDAL_NODATA, an ASCII number.
const GDAL_NODATA_TAG: u16 = 42113;
/// GeoKeyDirectoryTag.
const GEO_KEY_DIRECTORY_TAG: u16 = 34735;
const GT_MODEL_TYPE_KEY: u16 = 1024;
const MODEL_TYPE_PROJECTED: u16 = 1;

/// Refuse a projected raster. `keys` is the GeoKeyDirectory. A file without
/// one is accepted: its tiepoint is then trusted to be in degrees.
pub fn ensure_geographic(keys: &[u16]) -> Result<()> {
    let count = keys.get(3).copied().unwrap_or(0) as usize;
    for entry in keys.get(4..).unwrap_or(&[]).chunks_exact(4).take(count) {
        if entry[0] == GT_MODEL_TYPE_KEY && entry[1] == 0 && entry[3] == MODEL_TYPE_PROJECTED {
            bail!(
                "the GeoTIFF is in a projected CRS (UTM). Only geographic rasters are read: \
                 fetch the WCS strips with scripts/fetch-mdt05.sh, or reproject with \
                 `gdalwarp -t_srs EPSG:4326`"
            );
        }
    }
    Ok(())
}

/// Elevation samples as `f32` metres from any supported sample type. A value
/// equal to `nodata` becomes NaN, which the raster treats as missing.
pub fn samples_from(image: DecodingResult, nodata: Option<f64>) -> Result<Vec<f32>> {
    fn convert<T: Copy + Into<f64>>(values: Vec<T>, nodata: Option<f64>) -> Vec<f32> {
        values
            .into_iter()
            .map(|value| {
                let value: f64 = value.into();
                if nodata == Some(value) {
                    f32::NAN
                } else {
                    value as f32
                }
            })
            .collect()
    }
    Ok(match image {
        DecodingResult::F32(values) => convert(values, nodata),
        DecodingResult::F64(values) => convert(values, nodata),
        DecodingResult::I16(values) => convert(values, nodata),
        DecodingResult::U16(values) => convert(values, nodata),
        DecodingResult::I32(values) => convert(values, nodata),
        DecodingResult::U32(values) => convert(values, nodata),
        DecodingResult::I8(values) => convert(values, nodata),
        DecodingResult::U8(values) => convert(values, nodata),
        _ => bail!("expected an integer or floating-point elevation band"),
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
    if let Ok(keys) = decoder.get_tag_u32_vec(Tag::Unknown(GEO_KEY_DIRECTORY_TAG)) {
        let keys: Vec<u16> = keys.into_iter().map(|key| key as u16).collect();
        ensure_geographic(&keys)?;
    }
    let nodata = decoder
        .get_tag_ascii_string(Tag::Unknown(GDAL_NODATA_TAG))
        .ok()
        .and_then(|text| text.trim_end_matches('\0').trim().parse::<f64>().ok());
    let image = decoder.read_image().context("decode GeoTIFF")?;
    let samples = samples_from(image, nodata)?;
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

    /// A tiny geographic GeoTIFF in memory.
    fn encode<C: tiff::encoder::colortype::ColorType>(
        width: u32,
        height: u32,
        data: &[C::Inner],
        nodata: Option<&str>,
        model_type: Option<u16>,
    ) -> Vec<u8>
    where
        [C::Inner]: tiff::encoder::TiffValue,
    {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut encoder = tiff::encoder::TiffEncoder::new(&mut buffer).unwrap();
            let mut image = encoder.new_image::<C>(width, height).unwrap();
            let scale = [0.001f64, 0.001, 0.0];
            let tie = [0.0f64, 0.0, 0.0, 0.50, 42.71, 0.0];
            image
                .encoder()
                .write_tag(Tag::ModelPixelScaleTag, &scale[..])
                .unwrap();
            image
                .encoder()
                .write_tag(Tag::ModelTiepointTag, &tie[..])
                .unwrap();
            if let Some(text) = nodata {
                image
                    .encoder()
                    .write_tag(Tag::Unknown(GDAL_NODATA_TAG), text)
                    .unwrap();
            }
            if let Some(model) = model_type {
                let keys = [1u16, 1, 0, 1, GT_MODEL_TYPE_KEY, 0, 1, model];
                image
                    .encoder()
                    .write_tag(Tag::Unknown(GEO_KEY_DIRECTORY_TAG), &keys[..])
                    .unwrap();
            }
            image.write_data(data).unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn reads_a_signed_16_bit_mdt05_style_band() {
        use tiff::encoder::colortype::GrayI16;
        let data: Vec<i16> = vec![1_057, 1_058, 2_000, 3_404, -32_768, 100];
        let bytes = encode::<GrayI16>(3, 2, &data, Some("-32768"), Some(2));
        let dem = read_dem(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!((dem.width, dem.height), (3, 2));
        assert!((dem.origin_lon - 0.50).abs() < 1e-12);
        assert!((dem.origin_lat - 42.71).abs() < 1e-12);
        let samples = dem.samples();
        assert_eq!(samples[0], 1_057.0);
        assert_eq!(samples[3], 3_404.0);
        assert!(samples[4].is_nan(), "the declared nodata becomes missing");
        assert_eq!(samples[5], 100.0);
    }

    #[test]
    fn reads_a_float_band_as_before() {
        use tiff::encoder::colortype::Gray32Float;
        let data: Vec<f32> = vec![1_500.25, 2_000.5, 3_364.1, 941.7];
        let bytes = encode::<Gray32Float>(2, 2, &data, None, None);
        let dem = read_dem(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(dem.samples(), &data[..]);
        let mid = dem.sample_bilinear(0.5005, 42.7095).unwrap();
        assert!((mid - 1_500.25).abs() < 1.0, "{mid}");
    }

    #[test]
    fn integer_values_convert_exactly_and_nodata_is_optional() {
        let out = samples_from(DecodingResult::U16(vec![0, 7, 3_404]), None).unwrap();
        assert_eq!(out, vec![0.0, 7.0, 3_404.0]);
        let out = samples_from(DecodingResult::I16(vec![-9_999, 5]), Some(-9_999.0)).unwrap();
        assert!(out[0].is_nan());
        assert_eq!(out[1], 5.0);
        assert!(samples_from(DecodingResult::U64(vec![1]), None).is_err());
    }

    #[test]
    fn a_projected_raster_is_refused() {
        use tiff::encoder::colortype::GrayI16;
        let bytes = encode::<GrayI16>(2, 1, &[1, 2], None, Some(1));
        let err = read_dem(std::io::Cursor::new(bytes)).unwrap_err();
        assert!(format!("{err:#}").contains("projected"), "{err:#}");
        assert!(ensure_geographic(&[1, 1, 0, 1, 1024, 0, 1, 2]).is_ok());
        assert!(ensure_geographic(&[]).is_ok());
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
