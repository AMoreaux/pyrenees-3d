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
/// Native pixel of the coverage: 5 m of latitude at 111 km/°, i.e. 1/22 200°
/// (4.5045…e-05°). The WCS stretches a subset over an integer pixel width, so
/// requests must fall on this grid or neighbouring strips will not join.
pub const MDT05_PIXEL_DEG: f64 = 1.0 / 22_200.0;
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
            "{WCS_ENDPOINT}?service=WCS&version=2.0.1&request=GetCoverage&CoverageId={MDT05_COVERAGE_ID}&format=image/tiff&subset=Lat({:.12},{:.12})&subset=Long({:.12},{:.12})",
            self.bounds.south, self.bounds.north, self.bounds.west, self.bounds.east
        )
    }
}

/// Map a longitude or latitude onto the coverage grid.
/// Values already on a pixel edge (within 1e-6 px) snap to that index so
/// binary rounding of e.g. 0.73° does not shift the box by a whole pixel.
fn deg_to_px(deg: f64, pixel_deg: f64, ceil: bool) -> i64 {
    let n = deg / pixel_deg;
    let rounded = n.round();
    if (n - rounded).abs() < 1e-6 {
        return rounded as i64;
    }
    if ceil {
        n.ceil() as i64
    } else {
        n.floor() as i64
    }
}

fn px_to_deg(px: i64, pixel_deg: f64) -> f64 {
    px as f64 * pixel_deg
}

fn split_px(span_px: usize, max_px: usize, overlap_px: usize) -> usize {
    let usable = max_px.saturating_sub(WCS_SAFETY_PX);
    let mut count = 1usize;
    // n strips of core width span/n; a middle strip reaches the overlap
    // beyond its core, in total, on both sides combined.
    while count < 64 {
        let core = span_px.div_ceil(count);
        let width = core + if count > 1 { overlap_px } else { 0 };
        if width <= usable {
            return count;
        }
        count += 1;
    }
    count
}

/// Integer core widths that sum to `span_px`. The first `span_px % n` cores
/// are one pixel wider so the split stays on the grid.
fn core_widths(span_px: usize, n: usize) -> Vec<usize> {
    let base = span_px / n;
    let rem = span_px % n;
    (0..n).map(|i| base + usize::from(i < rem)).collect()
}

/// Cut `bounds` into strips of at most `max_px` pixels a side.
///
/// The box is snapped outward onto `pixel_deg` and every strip edge stays on
/// that grid, including the overlap. An odd overlap (111 px at the MDT05
/// pitch) is split as 55 px on one side and 56 px on the other, so edges
/// never land on a half-pixel. The WCS would otherwise stretch each subset
/// to a slightly different pitch and `mosaic` would refuse to join them.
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

    let west_px = deg_to_px(bounds.west, pixel_deg, false);
    let east_px = deg_to_px(bounds.east, pixel_deg, true);
    let south_px = deg_to_px(bounds.south, pixel_deg, false);
    let north_px = deg_to_px(bounds.north, pixel_deg, true);
    if east_px <= west_px || north_px <= south_px {
        bail!("bounds collapse after snapping to the pixel grid");
    }
    let span_x = (east_px - west_px) as usize;
    let span_y = (north_px - south_px) as usize;
    let overlap_px = (overlap_deg / pixel_deg).round().max(0.0) as usize;

    let cols = split_px(span_x, max_px, overlap_px);
    let rows = split_px(span_y, max_px, overlap_px);
    let col_widths = core_widths(span_x, cols);
    let row_heights = core_widths(span_y, rows);
    // Neighbours share `overlap_px` in total: the inward sides get floor and
    // ceil of half, which stays on the grid when the overlap is odd.
    let overlap_west = overlap_px / 2;
    let overlap_east = overlap_px - overlap_west;

    let mut strips = Vec::with_capacity(cols * rows);
    let mut core_north = north_px;
    for row in 0..rows {
        let core_south = core_north - row_heights[row] as i64;
        let north = core_north + if row > 0 { overlap_west as i64 } else { 0 };
        let south = core_south
            - if row + 1 < rows {
                overlap_east as i64
            } else {
                0
            };
        let mut core_west = west_px;
        for col in 0..cols {
            let core_east = core_west + col_widths[col] as i64;
            let west = core_west - if col > 0 { overlap_west as i64 } else { 0 };
            let east = core_east
                + if col + 1 < cols {
                    overlap_east as i64
                } else {
                    0
                };
            strips.push(Strip {
                row,
                col,
                bounds: Wgs84Bounds {
                    west: px_to_deg(west, pixel_deg),
                    south: px_to_deg(south, pixel_deg),
                    east: px_to_deg(east, pixel_deg),
                    north: px_to_deg(north, pixel_deg),
                },
                width_px: (east - west) as usize,
                height_px: (north - south) as usize,
            });
            core_west = core_east;
        }
        core_north = core_south;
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
        // 0.23° is 5 106 px at 1/22 200°: more than one request allows.
        assert!(((0.73 - 0.50) / MDT05_PIXEL_DEG) as usize > WCS_MAX_PX);
        for strip in &strips {
            assert!(strip.width_px <= WCS_MAX_PX, "{}", strip.width_px);
            assert!(strip.height_px <= WCS_MAX_PX, "{}", strip.height_px);
        }
        let (west, east) = (strips[0].bounds, strips[1].bounds);
        assert!((west.west - 0.50).abs() < 1e-12, "{}", west.west);
        assert!((east.east - 0.73).abs() < 1e-12, "{}", east.east);
        let overlap_px = (west.east - east.west) / MDT05_PIXEL_DEG;
        assert!((overlap_px - 111.0).abs() < 1e-6, "{overlap_px}");
        assert_eq!(strips[0].file_name(), "mdt05-strip-0-0.tif");
    }

    #[test]
    fn maladeta_strips_share_the_native_pixel_grid() {
        let strips =
            plan_strips(maladeta(), MDT05_PIXEL_DEG, WCS_MAX_PX, STRIP_OVERLAP_DEG).unwrap();
        assert_eq!(strips.len(), 2);
        for strip in &strips {
            for value in [
                strip.bounds.west,
                strip.bounds.east,
                strip.bounds.south,
                strip.bounds.north,
            ] {
                let n = value / MDT05_PIXEL_DEG;
                assert!((n - n.round()).abs() < 1e-6, "{value} -> {n}");
            }
            let width = (strip.bounds.east - strip.bounds.west) / MDT05_PIXEL_DEG;
            let height = (strip.bounds.north - strip.bounds.south) / MDT05_PIXEL_DEG;
            assert!((width - strip.width_px as f64).abs() < 1e-6, "{width}");
            assert!((height - strip.height_px as f64).abs() < 1e-6, "{height}");
        }
        // The previous plan put the inner edges on a half-pixel (0.6125° /
        // 0.6175°). The WCS then stretched each strip, and mosaic failed with
        // a 0.021 px residual. Neighbouring origins must be a whole number
        // of native pixels apart.
        let dx = (strips[1].bounds.west - strips[0].bounds.west) / MDT05_PIXEL_DEG;
        let dy = (strips[1].bounds.north - strips[0].bounds.north) / MDT05_PIXEL_DEG;
        assert!((dx - dx.round()).abs() < 1e-6, "{dx}");
        assert!((dy - dy.round()).abs() < 1e-6, "{dy}");
        assert!(dx.round().abs() > 0.0);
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
        // Already on the native grid, so snapping leaves the box unchanged.
        assert!((strips[0].bounds.west - small.west).abs() < 1e-12);
        assert!((strips[0].bounds.south - small.south).abs() < 1e-12);
        assert!((strips[0].bounds.east - small.east).abs() < 1e-12);
        assert!((strips[0].bounds.north - small.north).abs() < 1e-12);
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
        assert!((min_west - 0.0).abs() < 1e-12, "{min_west}");
        assert!((max_north - 42.5).abs() < 1e-12, "{max_north}");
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
        assert!(url.contains("subset=Lat(42.570000000000,42.710000000000)"));
        assert!(url.contains("subset=Long(0.500000000000,"));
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
