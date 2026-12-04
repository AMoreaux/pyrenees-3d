//! IGN France orthophotos on the French side (US-17b): the pure part.
//!
//! PNOA (`ortho.rs`) has an olive placeholder north of the border. There the
//! viewer also fetches the IGN France WMTS (`ORTHOIMAGERY.ORTHOPHOTOS`,
//! « Photographies aériennes », tile matrix set `PM_0_19`). `PM_0_19` is the
//! same Web Mercator grid as PNOA's `GoogleMapsCompatible`: one `WmtsKey`
//! names the same ground in both services, so the two images of a key are
//! composited on the CPU into the one atlas slot of that key, and the shader,
//! the per-tile uniform and the bind groups do not change.
//!
//! Here: the URL, which keys need a French fetch, the detection of the white
//! placeholder IGN France draws outside France, the border rule (PNOA wins
//! where it has photo), and the credit rule. See `docs/ign-france.md`.

use crate::ortho::{
    components, dilate, mercator_to_lonlat, tile_bounds, write_coverage, CoverageReport, WmtsKey,
    BLOCK_PX,
};

pub const FR_WMTS_ENDPOINT: &str = "https://data.geopf.fr/wmts";
pub const FR_WMTS_LAYER: &str = "ORTHOIMAGERY.ORTHOPHOTOS";
pub const FR_WMTS_STYLE: &str = "normal";
pub const FR_WMTS_MATRIX_SET: &str = "PM_0_19";
/// Credit line shown while a French photo is visible (Licence Ouverte 2.0).
pub const ATTRIBUTION_IGN_FR: &str = "© IGN – Photographies aériennes";

/// Only tiles reaching north of this latitude are asked of IGN France. PNOA
/// has photo up to about 42.707° N in the terrain root and IGN France only
/// white placeholder south of about 42.682° N: 42.66° N leaves a margin
/// below the band where both have photo.
pub const FRENCH_FETCH_MIN_LAT_DEG: f64 = 42.66;

/// A white component is the placeholder only from this size, in 4×4 blocks
/// (1/32 of a tile).
pub const MIN_WHITE_COMPONENT_BLOCKS: usize = 128;
/// Its frontier with the photo must lie on one straight line: RMS distance of
/// the frontier blocks to their fitted line, in blocks. The placeholder ends
/// on a coverage polygon edge (≤ 0.9 on the probes); snowfields saturated to
/// pure white have ragged edges and rock islands (≥ 2.0).
pub const MAX_WHITE_FRONTIER_RMS: f64 = 1.25;

/// KVP `GetTile` URL of a tile on the IGN France WMTS.
pub fn french_url(key: WmtsKey) -> String {
    format!(
        "{FR_WMTS_ENDPOINT}?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER={FR_WMTS_LAYER}&STYLE={FR_WMTS_STYLE}&FORMAT=image/jpeg&TILEMATRIXSET={FR_WMTS_MATRIX_SET}&TILEMATRIX={}&TILEROW={}&TILECOL={}",
        key.z, key.row, key.col
    )
}

/// The tile may hold French photo PNOA lacks: its northern edge is north of
/// `FRENCH_FETCH_MIN_LAT_DEG`. Coarse tiles straddling the border qualify.
pub fn needs_french(key: WmtsKey) -> bool {
    let [_, _, _, max_y] = tile_bounds(key);
    let (_, north_lat) = mercator_to_lonlat(0.0, max_y);
    north_lat > FRENCH_FETCH_MIN_LAT_DEG
}

/// How a French tile request ended, from its HTTP status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrenchResponse {
    /// An image to decode.
    Image,
    /// 404 « No data found »: outside the coverage. Not a failure.
    NoPhoto,
    /// Anything else: retried with back-off.
    Failure,
}

impl FrenchResponse {
    pub fn from_status(status: u16) -> Self {
        match status {
            200..=299 => FrenchResponse::Image,
            404 => FrenchResponse::NoPhoto,
            _ => FrenchResponse::Failure,
        }
    }
}

/// Detects the white placeholder of IGN France and writes the coverage into
/// the alpha channel, as `detect_coverage` does for PNOA.
///
/// 1. Blocks whose 16 pixels are all exactly (255, 255, 255) are candidates.
/// 2. A tile made only of candidates is the placeholder.
/// 3. Otherwise a connected group of candidates is the placeholder when it
///    touches the tile edge, holds at least `MIN_WHITE_COMPONENT_BLOCKS`, and
///    its frontier with the photo is one straight line. Saturated snow is
///    pure white too, in groups as large, but its edges are not straight.
/// 4. The mask grows by one block (JPEG ringing along the cut) and the
///    coverage ramps over `FEATHER_PX` on the photo side.
///
/// Conservative on purpose: French photo only counts where PNOA has none, on
/// French ground where IGN France has real imagery, so erasing snow would
/// show, while a missed placeholder corner lies under PNOA photo.
pub fn detect_french_coverage(rgba: &mut [u8], width: usize, height: usize) -> CoverageReport {
    let bw = width / BLOCK_PX;
    let bh = height / BLOCK_PX;
    if bw == 0 || bh == 0 || rgba.len() < width * height * 4 {
        return CoverageReport::default();
    }
    let mut candidate = vec![false; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            candidate[by * bw + bx] = (0..BLOCK_PX).all(|y| {
                let row = (by * BLOCK_PX + y) * width + bx * BLOCK_PX;
                rgba[row * 4..(row + BLOCK_PX) * 4]
                    .chunks_exact(4)
                    .all(|p| p[0] == 255 && p[1] == 255 && p[2] == 255)
            });
        }
    }
    let candidate_blocks = candidate.iter().filter(|&&c| c).count();
    let mut mask = vec![false; bw * bh];
    if candidate_blocks == bw * bh {
        mask.fill(true);
    } else if candidate_blocks >= MIN_WHITE_COMPONENT_BLOCKS {
        for (members, touches_edge) in components(&candidate, bw, bh) {
            if touches_edge
                && members.len() >= MIN_WHITE_COMPONENT_BLOCKS
                && frontier_rms(&members, bw, bh) <= MAX_WHITE_FRONTIER_RMS
            {
                for i in members {
                    mask[i] = true;
                }
            }
        }
        if mask.iter().any(|&m| m) {
            mask = dilate(&mask, bw, bh);
        }
    }
    let mut report = CoverageReport {
        blocks: bw * bh,
        candidate_blocks,
        nodata_blocks: mask.iter().filter(|&&m| m).count(),
        mean_coverage: 1.0,
        has_photo: true,
    };
    write_coverage(rgba, width, height, &mask, &mut report);
    report
}

/// RMS distance, in blocks, of the frontier blocks of a group (members with
/// a neighbour inside the tile that is not a member) to their total least
/// squares line. 0 when the group has no frontier.
fn frontier_rms(members: &[usize], bw: usize, bh: usize) -> f64 {
    let mut inside = vec![false; bw * bh];
    for &i in members {
        inside[i] = true;
    }
    let mut points = Vec::new();
    for &i in members {
        let (x, y) = (i % bw, i / bw);
        let open = (x > 0 && !inside[i - 1])
            || (x + 1 < bw && !inside[i + 1])
            || (y > 0 && !inside[i - bw])
            || (y + 1 < bh && !inside[i + bw]);
        if open {
            points.push((x as f64, y as f64));
        }
    }
    if points.len() < 2 {
        return 0.0;
    }
    let n = points.len() as f64;
    let mx = points.iter().map(|p| p.0).sum::<f64>() / n;
    let my = points.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for (x, y) in &points {
        sxx += (x - mx) * (x - mx);
        syy += (y - my) * (y - my);
        sxy += (x - mx) * (y - my);
    }
    // Smallest eigenvalue of the scatter matrix: squared residuals summed.
    let half = 0.5 * (sxx - syy);
    let smallest = 0.5 * (sxx + syy) - (half * half + sxy * sxy).sqrt();
    (smallest.max(0.0) / n).sqrt()
}

/// Weights of PNOA and IGN France at a pixel from their coverages (0..1).
/// PNOA wins wherever it has photo; IGN France fills what it lacks.
pub fn border_weights(cov_pnoa: f32, cov_fr: f32) -> (f32, f32) {
    let p = cov_pnoa.clamp(0.0, 1.0);
    let f = cov_fr.clamp(0.0, 1.0);
    (p, f * (1.0 - p))
}

/// One composited pixel: colour weighted by the two weights, combined
/// coverage in alpha. With no photo at all the PNOA pixel is kept, at 0.
pub fn blend_pixel(pnoa: [u8; 4], fr: [u8; 4]) -> [u8; 4] {
    let (wp, wf) = border_weights(f32::from(pnoa[3]) / 255.0, f32::from(fr[3]) / 255.0);
    let a = wp + wf;
    if a <= 0.0 {
        return [pnoa[0], pnoa[1], pnoa[2], 0];
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let v = (f32::from(pnoa[c]) * wp + f32::from(fr[c]) * wf) / a.max(1.0e-6);
        out[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
    out
}

/// Outcome of a composite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompositeReport {
    /// Some pixel carries photo, from either source.
    pub has_photo: bool,
    /// Some pixel takes a visible share (≥ 1/255) from IGN France.
    pub has_french: bool,
}

/// Composites the French tile (coverage in alpha) into the PNOA tile of the
/// same key, in place. Without a French image the PNOA tile stays as it is.
pub fn composite_sources(pnoa: &mut [u8], french: Option<&[u8]>) -> CompositeReport {
    let mut report = CompositeReport::default();
    match french {
        Some(fr) if fr.len() == pnoa.len() => {
            for (p, f) in pnoa.chunks_exact_mut(4).zip(fr.chunks_exact(4)) {
                let before = p[3];
                let out = blend_pixel([p[0], p[1], p[2], p[3]], [f[0], f[1], f[2], f[3]]);
                report.has_french |= out[3] > before;
                report.has_photo |= out[3] > 0;
                p.copy_from_slice(&out);
            }
        }
        _ => report.has_photo = pnoa.chunks_exact(4).any(|p| p[3] > 0),
    }
    report
}

/// The IGN France credit shows while a French photo contributes to the image.
pub fn french_credit_visible(factor: f32, french_on_screen: bool) -> bool {
    factor > 0.0 && french_on_screen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ortho::{tile_for_lonlat, ORIGIN_SHIFT_M};

    #[test]
    fn url_uses_the_french_layer_style_and_matrix_set() {
        let key = WmtsKey::new(16, 32861, 24155);
        let url = french_url(key);
        assert_eq!(
            url,
            "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&STYLE=normal&FORMAT=image/jpeg&TILEMATRIXSET=PM_0_19&TILEMATRIX=16&TILEROW=24155&TILECOL=32861"
        );
        // Same indices as the PNOA request of the key.
        let pnoa = key.url();
        for part in ["TILEMATRIX=16&", "TILEROW=24155&", "TILECOL=32861"] {
            assert!(pnoa.contains(part), "{pnoa}");
        }
    }

    #[test]
    fn french_tiles_cover_the_same_ground_as_pnoa() {
        // PM_0_19 from the capabilities: top-left corner and 256 px tiles of
        // 2·20 037 508.3427892 / 2^z metres, as GoogleMapsCompatible.
        let top_left = (-20_037_508.342_789_2, 20_037_508.342_789_2);
        for key in [
            WmtsKey::new(16, 32861, 24155),
            WmtsKey::new(13, 4109, 3019),
            WmtsKey::new(18, 131_452, 96_629),
        ] {
            let span = 2.0 * 20_037_508.342_789_2 / 2f64.powi(i32::from(key.z));
            let min_x = top_left.0 + f64::from(key.col) * span;
            let max_y = top_left.1 - f64::from(key.row) * span;
            let b = tile_bounds(key);
            assert!((b[0] - min_x).abs() < 1e-3 && (b[3] - max_y).abs() < 1e-3);
            assert!((b[2] - b[0] - span).abs() < 1e-6 && (b[3] - b[1] - span).abs() < 1e-6);
        }
        assert!((ORIGIN_SHIFT_M - 20_037_508.342_789_2).abs() < 1e-3);
    }

    #[test]
    fn only_tiles_reaching_the_french_strip_are_fetched() {
        // The French strip of the root, north of the PNOA placeholder edge.
        assert!(needs_french(tile_for_lonlat(0.615, 42.715, 16)));
        assert!(needs_french(tile_for_lonlat(0.55, 42.69, 18)));
        // The overlap margin is still asked for.
        assert!(needs_french(tile_for_lonlat(0.615, 42.662, 16)));
        // The Spanish side is not.
        assert!(!needs_french(tile_for_lonlat(0.615, 42.64, 16)));
        assert!(!needs_french(tile_for_lonlat(0.615, 42.57, 18)));
        // A coarse tile straddling the border is.
        let coarse = tile_for_lonlat(0.615, 42.60, 11);
        assert!(tile_bounds(coarse)[1] < crate::ortho::lonlat_to_mercator(0.0, 42.6).1);
        assert!(needs_french(coarse));
        // The filter is exact at the edge of a tile.
        let key = WmtsKey::new(16, 32861, 24155);
        let (_, north) = mercator_to_lonlat(0.0, tile_bounds(key)[3]);
        assert_eq!(needs_french(key), north > FRENCH_FETCH_MIN_LAT_DEG);
    }

    #[test]
    fn a_404_means_no_french_photo_not_a_failure() {
        assert_eq!(FrenchResponse::from_status(200), FrenchResponse::Image);
        assert_eq!(FrenchResponse::from_status(404), FrenchResponse::NoPhoto);
        assert_eq!(FrenchResponse::from_status(500), FrenchResponse::Failure);
        assert_eq!(FrenchResponse::from_status(503), FrenchResponse::Failure);
        assert_eq!(FrenchResponse::from_status(403), FrenchResponse::Failure);
    }

    // -- white placeholder ------------------------------------------------

    fn noise(seed: &mut u32) -> u8 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed >> 24) as u8
    }

    /// Rock and grass with texture, never pure white.
    fn textured() -> Vec<u8> {
        let mut seed = 0x9e37_79b9;
        let mut v = vec![0u8; 256 * 256 * 4];
        for px in v.chunks_exact_mut(4) {
            let n = noise(&mut seed) / 2;
            px.copy_from_slice(&[90 + n, 95 + n, 80 + n, 255]);
        }
        v
    }

    fn white_where(v: &mut [u8], inside: impl Fn(usize, usize) -> bool) {
        for y in 0..256 {
            for x in 0..256 {
                if inside(x, y) {
                    let i = (y * 256 + x) * 4;
                    v[i..i + 3].copy_from_slice(&[255, 255, 255]);
                }
            }
        }
    }

    fn alpha(v: &[u8], x: usize, y: usize) -> u8 {
        v[(y * 256 + x) * 4 + 3]
    }

    #[test]
    fn all_white_placeholder_has_no_coverage() {
        let mut v = vec![255u8; 256 * 256 * 4];
        let report = detect_french_coverage(&mut v, 256, 256);
        assert!(!report.has_photo);
        assert_eq!(report.mean_coverage, 0.0);
        assert!(v.chunks_exact(4).all(|p| p[3] == 0));
    }

    #[test]
    fn textured_french_image_keeps_full_coverage() {
        let mut v = textured();
        let report = detect_french_coverage(&mut v, 256, 256);
        assert_eq!(report.nodata_blocks, 0);
        assert!(v.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn white_snow_patches_are_kept() {
        // A round snowfield inside the photo, saturated to pure white.
        let mut v = textured();
        white_where(&mut v, |x, y| {
            let (dx, dy) = (x as f64 - 120.0, y as f64 - 110.0);
            dx * dx + dy * dy < 60.0 * 60.0
        });
        let report = detect_french_coverage(&mut v, 256, 256);
        assert!(report.candidate_blocks > 500);
        assert_eq!(report.nodata_blocks, 0);
        assert_eq!(alpha(&v, 120, 110), 255);
        // A large snowfield reaching the tile edge, ragged edge and a rock
        // island: still snow.
        let mut v = textured();
        white_where(&mut v, |x, y| {
            let edge = 150.0 + 30.0 * ((x as f64) / 9.0).sin() + 20.0 * ((x as f64) / 23.0).cos();
            let island = (x as f64 - 60.0).powi(2) + (y as f64 - 40.0).powi(2) < 400.0;
            (y as f64) < edge && !island
        });
        let report = detect_french_coverage(&mut v, 256, 256);
        assert!(report.candidate_blocks > 2000);
        assert_eq!(report.nodata_blocks, 0, "{report:?}");
    }

    #[test]
    fn white_beyond_a_straight_cut_is_removed_and_feathered() {
        // Southern part white from a slightly sloping line, as on the probes.
        let mut v = textured();
        white_where(&mut v, |x, y| y as f64 > 180.0 + x as f64 * 0.04);
        let report = detect_french_coverage(&mut v, 256, 256);
        assert!(report.nodata_blocks >= 15 * 64, "{report:?}");
        assert_eq!(alpha(&v, 128, 240), 0);
        assert_eq!(alpha(&v, 128, 188), 0);
        let ramp: Vec<u8> = (150..186).rev().map(|y| alpha(&v, 128, y)).collect();
        assert!(ramp.iter().any(|&a| a > 20 && a < 235), "{ramp:?}");
        assert!(ramp.windows(2).all(|w| w[1] >= w[0]));
        assert_eq!(alpha(&v, 128, 100), 255);
        assert!(report.has_photo);
        // A vertical cut on the eastern edge, as at the end of the coverage.
        let mut v = textured();
        white_where(&mut v, |x, _| x >= 200);
        let report = detect_french_coverage(&mut v, 256, 256);
        assert!(report.nodata_blocks >= 14 * 64);
        assert_eq!(alpha(&v, 230, 128), 0);
        assert_eq!(alpha(&v, 100, 128), 255);
    }

    // -- border rule ------------------------------------------------------

    #[test]
    fn pnoa_wins_where_it_has_photo() {
        let pnoa = [100, 120, 80, 255];
        let fr = [30, 60, 140, 255];
        assert_eq!(blend_pixel(pnoa, fr), pnoa);
        assert_eq!(border_weights(1.0, 1.0), (1.0, 0.0));
    }

    #[test]
    fn french_fills_where_pnoa_has_none() {
        let olive = [62, 73, 33, 0];
        let fr = [30, 60, 140, 255];
        assert_eq!(blend_pixel(olive, fr), fr);
        assert_eq!(border_weights(0.0, 1.0), (0.0, 1.0));
    }

    #[test]
    fn neither_source_leaves_the_relief() {
        let out = blend_pixel([62, 73, 33, 0], [255, 255, 255, 0]);
        assert_eq!(out[3], 0);
        assert_eq!(border_weights(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn the_pnoa_feather_mixes_smoothly_without_darkening() {
        let p = [200u8, 100, 50];
        let f = [40u8, 80, 160];
        let mut previous = None;
        for a in (0..=255).step_by(5) {
            let cov = a as f32 / 255.0;
            let (wp, wf) = border_weights(cov, 1.0);
            assert!(wp + wf <= 1.0 + 1e-6);
            let out = blend_pixel([p[0], p[1], p[2], a as u8], [f[0], f[1], f[2], 255]);
            // Full coverage across the feather: no dip toward the relief.
            assert_eq!(out[3], 255);
            for c in 0..3 {
                let expected = (f32::from(p[c]) * wp + f32::from(f[c]) * wf) / (wp + wf);
                assert!((f32::from(out[c]) - expected).abs() <= 0.5 + 1e-3);
            }
            // Red moves monotonically from the French to the PNOA value.
            if let Some(prev) = previous {
                assert!(out[0] >= prev);
            }
            previous = Some(out[0]);
        }
        // Partial coverage of both: weights still sum to at most one.
        for (cp, cf) in [(0.3, 0.5), (0.9, 0.9), (0.0, 0.4), (0.5, 0.0)] {
            let (wp, wf) = border_weights(cp, cf);
            assert!(wp + wf <= 1.0 + 1e-6 && wp + wf >= cp.max(cf) - 1e-6);
        }
    }

    #[test]
    fn composite_reports_french_contribution() {
        let mut pnoa = vec![0u8; 4 * 4];
        pnoa[..4].copy_from_slice(&[100, 100, 100, 255]);
        pnoa[4..8].copy_from_slice(&[62, 73, 33, 0]);
        pnoa[8..12].copy_from_slice(&[62, 73, 33, 0]);
        pnoa[12..16].copy_from_slice(&[62, 73, 33, 128]);
        let mut fr = vec![0u8; 4 * 4];
        fr[..4].copy_from_slice(&[10, 20, 30, 255]);
        fr[4..8].copy_from_slice(&[10, 20, 30, 255]);
        fr[8..12].copy_from_slice(&[255, 255, 255, 0]);
        fr[12..16].copy_from_slice(&[10, 20, 30, 255]);
        let report = composite_sources(&mut pnoa, Some(&fr));
        assert!(report.has_photo && report.has_french);
        assert_eq!(&pnoa[..4], &[100, 100, 100, 255]);
        assert_eq!(&pnoa[4..8], &[10, 20, 30, 255]);
        assert_eq!(pnoa[11], 0);
        assert_eq!(pnoa[15], 255);
        // French fully under PNOA photo: no contribution, no credit.
        let mut full = [100u8, 100, 100, 255].repeat(4);
        let report = composite_sources(&mut full, Some(&fr));
        assert!(report.has_photo && !report.has_french);
        // No French image: PNOA unchanged.
        let mut olive = vec![62, 73, 33, 0];
        let report = composite_sources(&mut olive, None);
        assert_eq!(report, CompositeReport::default());
        assert_eq!(olive, vec![62, 73, 33, 0]);
    }

    #[test]
    fn ign_credit_follows_french_photo_on_screen() {
        assert!(french_credit_visible(1.0, true));
        assert!(french_credit_visible(0.3, true));
        assert!(!french_credit_visible(0.0, true));
        assert!(!french_credit_visible(1.0, false));
    }

    /// Runs the white detector on IGN France tiles dumped as raw 256×256
    /// RGBA files (`*.rgba`) in `PYREN3D_IGN_SAMPLES`, then prints the share
    /// of no data per tile. `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn ign_probe_samples_report() {
        let Ok(dir) = std::env::var("PYREN3D_IGN_SAMPLES") else {
            return;
        };
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "rgba"))
            .collect();
        names.sort();
        for path in names {
            let Ok(mut v) = std::fs::read(&path) else {
                continue;
            };
            if v.len() != 256 * 256 * 4 {
                continue;
            }
            let r = detect_french_coverage(&mut v, 256, 256);
            println!(
                "{} candidates={} nodata={} coverage={:.3}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                r.candidate_blocks,
                r.nodata_blocks,
                r.mean_coverage
            );
        }
    }
}
