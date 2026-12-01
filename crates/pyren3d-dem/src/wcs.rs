//! Plan the requests that fetch MDT05 from the public INSPIRE WCS of the IGN.
//!
//! The service rejects a raster wider or taller than 4096 px. A box is cut
//! into a grid of strips, each below that limit and overlapping its neighbour
//! by a few hundred metres, so the CLI can join them without a seam.

use anyhow::{bail, Result};
use pyren3d_terrain::Wgs84Bounds;

pub const WCS_ENDPOINT: &str = "https://servicios.idee.es/wcs-inspire/mdt";
pub const MDT05_COVERAGE_ID: &str = "Elevacion4258_5";
/// Largest side the service accepts, in pixels.
pub const WCS_MAX_PX: usize = 4096;
/// Pixels kept in reserve so rounding on the server side cannot tip a strip over.
pub const WCS_SAFETY_PX: usize = 8;
/// Native pixel of the coverage: 0.000045° (5 m of latitude).
pub const MDT05_PIXEL_DEG: f64 = 0.000_045;
/// Overlap between neighbouring strips, degrees (about 111 pixels).
pub const STRIP_OVERLAP_DEG: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub row: usize,
    pub col: usize,
    pub bounds: Wgs84Bounds,
    pub width_px: usize,
    pub height_px: usize,
}

impl Strip {
    pub fn file_name(&self) -> String {
        format!("mdt05-strip-{}-{}.tif", self.row, self.col)
    }

    /// WCS 2.0.1 GetCoverage, GeoTIFF, trimmed to this strip.
    pub fn url(&self) -> String {
        format!(
            "{WCS_ENDPOINT}?service=WCS&version=2.0.1&request=GetCoverage&CoverageId={MDT05_COVERAGE_ID}&format=image/tiff&subset=Lat({:.6},{:.6})&subset=Long({:.6},{:.6})",
            self.bounds.south, self.bounds.north, self.bounds.west, self.bounds.east
        )
    }
}

fn split(span_deg: f64, pixel_deg: f64, max_px: usize, overlap_deg: f64) -> usize {
    let usable = (max_px.saturating_sub(WCS_SAFETY_PX)) as f64 * pixel_deg;
    let mut count = 1usize;
    // n strips of core width span/n; a middle strip reaches half the overlap
    // beyond its core on each side.
    while span_deg / count as f64 + if count > 1 { overlap_deg } else { 0.0 } > usable && count < 64
    {
        count += 1;
    }
    count
}

/// Cut `bounds` into strips of at most `max_px` pixels a side.
pub fn plan_strips(
    bounds: Wgs84Bounds,
    pixel_deg: f64,
    max_px: usize,
    overlap_deg: f64,
) -> Result<Vec<Strip>> {
    let values = [bounds.west, bounds.south, bounds.east, bounds.north];
    if values.iter().any(|v| !v.is_finite())
        || bounds.west >= bounds.east
        || bounds.south >= bounds.north
    {
        bail!("bounds are empty or not finite");
    }
    if pixel_deg <= 0.0 || max_px <= WCS_SAFETY_PX {
        bail!("pixel size and size limit must be positive");
    }
    if overlap_deg < 0.0 || overlap_deg > (max_px as f64) * pixel_deg * 0.25 {
        bail!("overlap must be between 0 and a quarter of a strip");
    }
    let cols = split(bounds.east - bounds.west, pixel_deg, max_px, overlap_deg);
    let rows = split(bounds.north - bounds.south, pixel_deg, max_px, overlap_deg);
    let core_w = (bounds.east - bounds.west) / cols as f64;
    let core_h = (bounds.north - bounds.south) / rows as f64;
    // Neighbours share `overlap_deg` in total: half comes from each side.
    let half = overlap_deg / 2.0;
    let mut strips = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let west = bounds.west + core_w * col as f64 - if col > 0 { half } else { 0.0 };
            let east =
                bounds.west + core_w * (col + 1) as f64 + if col + 1 < cols { half } else { 0.0 };
            // Row 0 is the northernmost.
            let north = bounds.north - core_h * row as f64 + if row > 0 { half } else { 0.0 };
            let south =
                bounds.north - core_h * (row + 1) as f64 - if row + 1 < rows { half } else { 0.0 };
            let strip = Strip {
                row,
                col,
                bounds: Wgs84Bounds {
                    west,
                    south,
                    east,
                    north,
                },
                width_px: ((east - west) / pixel_deg).ceil() as usize,
                height_px: ((north - south) / pixel_deg).ceil() as usize,
            };
            strips.push(strip);
        }
    }
    Ok(strips)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maladeta() -> Wgs84Bounds {
        Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        }
    }

    #[test]
    fn the_maladeta_box_needs_two_longitude_strips() {
        let strips =
            plan_strips(maladeta(), MDT05_PIXEL_DEG, WCS_MAX_PX, STRIP_OVERLAP_DEG).unwrap();
        assert_eq!(strips.len(), 2);
        // 0.23° is 5 112 px at 0.000045°: more than one request allows.
        assert!(((0.73 - 0.50) / MDT05_PIXEL_DEG) as usize > WCS_MAX_PX);
        for strip in &strips {
            assert!(strip.width_px <= WCS_MAX_PX, "{}", strip.width_px);
            assert!(strip.height_px <= WCS_MAX_PX, "{}", strip.height_px);
        }
        let (west, east) = (strips[0].bounds, strips[1].bounds);
        assert_eq!(west.west, 0.50);
        assert_eq!(east.east, 0.73);
        let overlap = west.east - east.west;
        assert!((overlap - STRIP_OVERLAP_DEG).abs() < 1e-12, "{overlap}");
        assert_eq!(strips[0].file_name(), "mdt05-strip-0-0.tif");
    }

    #[test]
    fn a_small_box_is_one_request() {
        let small = Wgs84Bounds {
            west: 0.60,
            south: 42.60,
            east: 0.65,
            north: 42.65,
        };
        let strips = plan_strips(small, MDT05_PIXEL_DEG, WCS_MAX_PX, STRIP_OVERLAP_DEG).unwrap();
        assert_eq!(strips.len(), 1);
        assert_eq!(strips[0].bounds, small);
    }

    #[test]
    fn a_large_box_is_cut_both_ways_and_still_covered() {
        let big = Wgs84Bounds {
            west: 0.0,
            south: 42.0,
            east: 0.5,
            north: 42.5,
        };
        let strips = plan_strips(big, MDT05_PIXEL_DEG, WCS_MAX_PX, STRIP_OVERLAP_DEG).unwrap();
        assert!(strips.len() >= 4);
        for strip in &strips {
            assert!(strip.width_px <= WCS_MAX_PX && strip.height_px <= WCS_MAX_PX);
        }
        let min_west = strips
            .iter()
            .map(|s| s.bounds.west)
            .fold(f64::MAX, f64::min);
        let max_north = strips
            .iter()
            .map(|s| s.bounds.north)
            .fold(f64::MIN, f64::max);
        assert_eq!((min_west, max_north), (0.0, 42.5));
    }

    #[test]
    fn requests_name_the_coverage_and_the_subset() {
        let strips =
            plan_strips(maladeta(), MDT05_PIXEL_DEG, WCS_MAX_PX, STRIP_OVERLAP_DEG).unwrap();
        let url = strips[0].url();
        assert!(url.starts_with("https://servicios.idee.es/wcs-inspire/mdt?"));
        assert!(url.contains("CoverageId=Elevacion4258_5"));
        assert!(url.contains("version=2.0.1"));
        assert!(url.contains("format=image/tiff"));
        assert!(url.contains("subset=Lat(42.570000,42.710000)"));
        assert!(url.contains("subset=Long(0.500000,"));
    }

    #[test]
    fn bad_input_is_refused() {
        let flipped = Wgs84Bounds {
            west: 1.0,
            south: 0.0,
            east: 0.0,
            north: 1.0,
        };
        assert!(plan_strips(flipped, MDT05_PIXEL_DEG, WCS_MAX_PX, 0.0).is_err());
        assert!(plan_strips(maladeta(), 0.0, WCS_MAX_PX, 0.0).is_err());
        assert!(plan_strips(maladeta(), MDT05_PIXEL_DEG, WCS_MAX_PX, 1.0).is_err());
    }
}
