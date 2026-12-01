//! Join GeoTIFF strips (the WCS refuses rasters wider than 4096 px) into one
//! raster. Strips must share a pixel size and sit on one pixel grid.

use anyhow::{bail, Result};
use pyren3d_terrain::DemRaster;

/// What the join found in the overlaps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MosaicReport {
    pub overlap_samples: u64,
    pub max_abs_diff_m: f32,
}

/// Largest offset from a whole pixel that is still one grid.
const GRID_TOLERANCE_PX: f64 = 0.02;

pub fn mosaic(strips: &[DemRaster]) -> Result<(DemRaster, MosaicReport)> {
    let Some(first) = strips.first() else {
        bail!("no strip to join");
    };
    if strips.len() == 1 {
        return Ok((first.clone(), MosaicReport::default()));
    }
    let (px, py) = (first.pixel_size_lon, first.pixel_size_lat);
    for strip in strips {
        if (strip.pixel_size_lon / px - 1.0).abs() > 1e-6
            || (strip.pixel_size_lat / py - 1.0).abs() > 1e-6
        {
            bail!("strips have different pixel sizes: cannot join them");
        }
    }
    let west = strips
        .iter()
        .map(|s| s.origin_lon)
        .fold(f64::INFINITY, f64::min);
    let north = strips
        .iter()
        .map(|s| s.origin_lat)
        .fold(f64::NEG_INFINITY, f64::max);
    let east = strips
        .iter()
        .map(|s| s.origin_lon + s.width as f64 * px)
        .fold(f64::NEG_INFINITY, f64::max);
    let south = strips
        .iter()
        .map(|s| s.origin_lat - s.height as f64 * py)
        .fold(f64::INFINITY, f64::min);
    let width = ((east - west) / px).round() as usize;
    let height = ((north - south) / py).round() as usize;
    if width == 0 || height == 0 || width.saturating_mul(height) > 400_000_000 {
        bail!("mosaic of {width}×{height} px is empty or too large");
    }
    let mut out = vec![f32::NAN; width * height];
    let mut report = MosaicReport::default();
    for strip in strips {
        let col0 = (strip.origin_lon - west) / px;
        let row0 = (north - strip.origin_lat) / py;
        if (col0 - col0.round()).abs() > GRID_TOLERANCE_PX
            || (row0 - row0.round()).abs() > GRID_TOLERANCE_PX
        {
            bail!("strips are not on the same pixel grid (offset {col0:.3}, {row0:.3} px)");
        }
        let (col0, row0) = (col0.round() as usize, row0.round() as usize);
        for row in 0..strip.height {
            let src = &strip.samples()[row * strip.width..(row + 1) * strip.width];
            let dst =
                &mut out[(row0 + row) * width + col0..(row0 + row) * width + col0 + strip.width];
            for (target, value) in dst.iter_mut().zip(src) {
                if target.is_finite() && value.is_finite() {
                    report.overlap_samples += 1;
                    report.max_abs_diff_m = report.max_abs_diff_m.max((*target - *value).abs());
                }
                if value.is_finite() || !target.is_finite() {
                    *target = *value;
                }
            }
        }
    }
    let raster = DemRaster::new(width, height, west, north, px, py, out)
        .map_err(|err| anyhow::anyhow!(err))?;
    Ok((raster, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(origin_lon: f64, width: usize, f: impl Fn(usize) -> f32) -> DemRaster {
        let mut samples = Vec::new();
        for _row in 0..2 {
            for col in 0..width {
                samples.push(f(col));
            }
        }
        DemRaster::new(width, 2, origin_lon, 42.0, 0.001, 0.001, samples).unwrap()
    }

    #[test]
    fn two_strips_with_an_overlap_join_without_a_seam() {
        // The west strip covers columns 0..6, the east strip columns 4..10.
        let value = |global: usize| 1_000.0 + global as f32 * 10.0;
        let west = strip(0.0, 6, value);
        let east = strip(0.004, 6, |col| value(col + 4));
        let (joined, report) = mosaic(&[west, east]).unwrap();
        assert_eq!((joined.width, joined.height), (10, 2));
        assert_eq!(report.overlap_samples, 2 * 2);
        assert_eq!(report.max_abs_diff_m, 0.0);
        for col in 0..10 {
            assert_eq!(joined.samples()[col], value(col), "column {col}");
            assert_eq!(
                joined.samples()[10 + col],
                value(col),
                "column {col}, row 1"
            );
        }
        assert!((joined.origin_lon - 0.0).abs() < 1e-12);
    }

    #[test]
    fn a_disagreement_in_the_overlap_is_reported() {
        let west = strip(0.0, 6, |_| 1_000.0);
        let east = strip(0.004, 6, |_| 1_003.0);
        let (_, report) = mosaic(&[west, east]).unwrap();
        assert_eq!(report.max_abs_diff_m, 3.0);
    }

    #[test]
    fn strips_off_the_grid_or_of_another_scale_are_refused() {
        let west = strip(0.0, 6, |_| 1.0);
        let shifted = strip(0.0045, 6, |_| 1.0);
        assert!(mosaic(&[west.clone(), shifted]).is_err());
        let coarse = DemRaster::new(2, 2, 0.006, 42.0, 0.002, 0.002, vec![1.0; 4]).unwrap();
        assert!(mosaic(&[west, coarse]).is_err());
        assert!(mosaic(&[]).is_err());
    }

    #[test]
    fn one_strip_is_returned_as_is() {
        let only = strip(0.0, 4, |c| c as f32);
        let (joined, report) = mosaic(std::slice::from_ref(&only)).unwrap();
        assert_eq!(joined.samples(), only.samples());
        assert_eq!(report, MosaicReport::default());
    }
}
