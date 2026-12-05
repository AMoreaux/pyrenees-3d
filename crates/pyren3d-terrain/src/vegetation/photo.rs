//! Classification of the orthophoto the terrain displays (US-21).
//!
//! The viewer composites each 256 px WMTS tile on the CPU (PNOA, plus IGN
//! France where PNOA has no data) before uploading it. At that moment it
//! hands the RGBA here and keeps the small [`PhotoGrid`] that comes back:
//! one byte of class and confidence and one byte of canopy cover per cell
//! of about 2 m, a 16 × 16 mean colour for the 60 / 40 tint, and the
//! source. The placement reads the same photo the display shows, without
//! reading the GPU back.
//!
//! Classes: canopy, grass, rock (grey), mineral (bare soil, ochre scree),
//! snow, water and shadow. Each pixel gets a score per class from smooth
//! ramps around starting thresholds (separate for PNOA and BD ORTHO, which
//! is greener and more saturated); the confidence is the best score minus
//! half the second. A cell takes the majority class of its pixels.

use std::collections::HashMap;

use super::smoothstep;
use super::spec::*;
use crate::ortho::{
    ground_resolution, lonlat_to_mercator, mercator_to_lonlat, tile_bounds, WmtsKey, ORIGIN_SHIFT_M,
};

/// Nature of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhotoClass {
    /// No photo here (no data in both sources).
    NoPhoto = 0,
    Canopy = 1,
    Grass = 2,
    Rock = 3,
    Mineral = 4,
    Snow = 5,
    Water = 6,
    Shadow = 7,
}

impl PhotoClass {
    fn from_code(code: u8) -> Self {
        match code & 7 {
            1 => PhotoClass::Canopy,
            2 => PhotoClass::Grass,
            3 => PhotoClass::Rock,
            4 => PhotoClass::Mineral,
            5 => PhotoClass::Snow,
            6 => PhotoClass::Water,
            7 => PhotoClass::Shadow,
            _ => PhotoClass::NoPhoto,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PhotoClass::NoPhoto => "none",
            PhotoClass::Canopy => "canopy",
            PhotoClass::Grass => "grass",
            PhotoClass::Rock => "rock",
            PhotoClass::Mineral => "mineral",
            PhotoClass::Snow => "snow",
            PhotoClass::Water => "water",
            PhotoClass::Shadow => "shadow",
        }
    }
}

/// Which orthophoto a pixel comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoSource {
    Pnoa,
    BdOrtho,
}

/// Starting thresholds of the classification, on sRGB bytes. To be
/// calibrated on each source (design spec).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassThresholds {
    /// Snow: luma above, saturation below.
    pub snow_min_luma: f32,
    pub snow_max_saturation: f32,
    /// Shadow: luma below (nature unknown).
    pub shadow_max_luma: f32,
    /// Vegetation: excess green `2g − r − b` above.
    pub veg_min_excess_green: f32,
    /// Canopy is the darker vegetation, grass the brighter.
    pub canopy_max_luma: f32,
    /// Grey rock: saturation below.
    pub rock_max_saturation: f32,
    /// Bare soil, ochre scree: red over blue above.
    pub mineral_min_red_blue: f32,
    /// Water: blue over max(red, green) above, luma below.
    pub water_min_blue_excess: f32,
    pub water_max_luma: f32,
}

/// PNOA (Spain): warm and rather pale.
pub const PNOA_THRESHOLDS: ClassThresholds = ClassThresholds {
    snow_min_luma: 195.0,
    snow_max_saturation: 0.12,
    shadow_max_luma: 38.0,
    veg_min_excess_green: 10.0,
    canopy_max_luma: 92.0,
    rock_max_saturation: 0.14,
    mineral_min_red_blue: 18.0,
    water_min_blue_excess: 4.0,
    water_max_luma: 110.0,
};

/// BD ORTHO (IGN France): greener, more saturated, darker forests.
pub const BDORTHO_THRESHOLDS: ClassThresholds = ClassThresholds {
    snow_min_luma: 200.0,
    snow_max_saturation: 0.10,
    shadow_max_luma: 34.0,
    veg_min_excess_green: 14.0,
    canopy_max_luma: 85.0,
    rock_max_saturation: 0.16,
    mineral_min_red_blue: 22.0,
    water_min_blue_excess: 6.0,
    water_max_luma: 105.0,
};

impl PhotoSource {
    pub fn thresholds(self) -> &'static ClassThresholds {
        match self {
            PhotoSource::Pnoa => &PNOA_THRESHOLDS,
            PhotoSource::BdOrtho => &BDORTHO_THRESHOLDS,
        }
    }
}

/// Class and confidence (0..1) of one pixel.
pub fn classify_pixel(rgb: [u8; 3], t: &ClassThresholds) -> (PhotoClass, f32) {
    let [r, g, b] = rgb.map(f32::from);
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
    let excess_green = 2.0 * g - r - b;
    let ramp = |v: f32, edge: f32, w: f32| smoothstep(edge - w, edge + w, v);

    let dark = 1.0 - ramp(luma, t.shadow_max_luma, 8.0);
    let lit = 1.0 - dark;
    let snow = ramp(luma, t.snow_min_luma, 12.0) * (1.0 - ramp(sat, t.snow_max_saturation, 0.04));
    let water = ramp(b - r.max(g), t.water_min_blue_excess, 4.0)
        * (1.0 - ramp(luma, t.water_max_luma, 15.0))
        * lit;
    let veg = ramp(excess_green, t.veg_min_excess_green, 6.0) * lit;
    let bright = ramp(luma, t.canopy_max_luma, 10.0);
    let canopy = veg * (1.0 - bright);
    let grass = veg * bright;
    let grey = 1.0 - ramp(sat, t.rock_max_saturation, 0.04);
    let not_other = (1.0 - veg) * (1.0 - snow) * (1.0 - water) * lit;
    let rock = grey * not_other;
    let mineral = (1.0 - grey) * ramp(r - b, t.mineral_min_red_blue, 8.0) * not_other;

    let scores = [
        (PhotoClass::Canopy, canopy),
        (PhotoClass::Grass, grass),
        (PhotoClass::Rock, rock),
        (PhotoClass::Mineral, mineral),
        (PhotoClass::Snow, snow),
        (PhotoClass::Water, water),
        (PhotoClass::Shadow, dark),
    ];
    let mut best = (PhotoClass::Shadow, -1.0f32);
    let mut second = 0.0f32;
    for (class, score) in scores {
        if score > best.1 {
            second = best.1.max(0.0);
            best = (class, score);
        } else if score > second {
            second = score;
        }
    }
    (best.0, (best.1 - 0.5 * second).clamp(0.0, 1.0))
}

/// A cell is undetermined below [`MIN_CONFIDENCE`].
pub fn is_determined(confidence: f32) -> bool {
    confidence >= MIN_CONFIDENCE
}

/// Density multiplier of a cell: halved where it is undetermined.
pub fn confidence_density(confidence: f32) -> f32 {
    if is_determined(confidence) {
        1.0
    } else {
        1.0 / UNDETERMINED_DENSITY_DIVISOR
    }
}

/// Pixels per cell side at zoom `z`: the largest power of two whose cell is
/// at most 2.5 m (so about 2 m from z16 to z18; one pixel when coarser).
pub fn pixels_per_cell(z: u8, lat_deg: f64) -> usize {
    let res = ground_resolution(z, lat_deg);
    let mut n = 1usize;
    while n < 64 && (n * 2) as f64 * res <= CLASS_CELL_M * 1.25 {
        n *= 2;
    }
    n
}

/// What the placement reads at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhotoSample {
    pub class: PhotoClass,
    pub confidence: f32,
    /// Share of canopy pixels around the point (3 × 3 cells), 0..1.
    pub canopy_cover: f32,
    /// The cell is sure snow in a patch of at least 50 m².
    pub snow_patch: bool,
    /// Mean photo colour around the point (sRGB).
    pub tint: [u8; 3],
    pub zoom: u8,
    pub source: PhotoSource,
}

/// Classification of one WMTS tile.
#[derive(Clone, Debug, PartialEq)]
pub struct PhotoGrid {
    pub key: WmtsKey,
    /// Cells per side.
    pub cells: usize,
    /// Per cell: class in bits 0–2, sure-snow patch in bit 3, confidence
    /// (0..15) in bits 4–7.
    pub class: Vec<u8>,
    /// Per cell: canopy weight 0..255 (its confidence when canopy).
    pub canopy: Vec<u8>,
    /// Mean colour, `TINT_GRID²` cells.
    pub tint: Vec<[u8; 3]>,
    /// Source of the most pixels.
    pub source: PhotoSource,
}

impl PhotoGrid {
    /// Classifies a 256 × 256 RGBA tile whose alpha is the photo coverage.
    /// `pnoa_alpha` is the PNOA coverage before IGN France was composited
    /// in (`None`: the tile is PNOA only); a cell without PNOA photo takes
    /// the BD ORTHO thresholds.
    ///
    /// Each cell is classified on the mean colour of its pixels (at least
    /// 2 × 2): 16 384 classifications for a tile, cheap enough for the main
    /// thread. The canopy cover of a point is the share of canopy cells
    /// around it ([`PhotoGrids::sample`]).
    pub fn classify(key: WmtsKey, rgba: &[u8], size: usize, pnoa_alpha: Option<&[u8]>) -> Self {
        let mut builder = PhotoGridBuilder::new(key, size);
        while !builder.step(rgba, pnoa_alpha, usize::MAX) {}
        builder.finish(rgba)
    }

    /// Class, confidence and patch flag of cell `(cx, cy)`.
    pub fn cell(&self, cx: usize, cy: usize) -> (PhotoClass, f32, bool) {
        let code = self.class[cy.min(self.cells - 1) * self.cells + cx.min(self.cells - 1)];
        decode(code)
    }

    /// Sample at a global pixel position of this tile's zoom.
    fn sample_px(&self, px: f64, py: f64) -> Option<PhotoSample> {
        let size = f64::from(crate::ortho::TILE_PX);
        let lx = px - f64::from(self.key.col) * size;
        let ly = py - f64::from(self.key.row) * size;
        if !(0.0..size).contains(&lx) || !(0.0..size).contains(&ly) {
            return None;
        }
        let per = size / self.cells as f64;
        let cx = ((lx / per) as usize).min(self.cells - 1);
        let cy = ((ly / per) as usize).min(self.cells - 1);
        let (class, confidence, snow_patch) = self.cell(cx, cy);
        if class == PhotoClass::NoPhoto {
            return None;
        }
        let mut cover = 0.0;
        let mut count = 0.0;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let x = cx as i32 + dx;
                let y = cy as i32 + dy;
                if x < 0 || y < 0 || x >= self.cells as i32 || y >= self.cells as i32 {
                    continue;
                }
                let i = y as usize * self.cells + x as usize;
                if self.class[i] & 7 == 0 {
                    continue;
                }
                cover += f32::from(self.canopy[i]) / 255.0;
                count += 1.0;
            }
        }
        let tx = ((lx / size * TINT_GRID as f64) as usize).min(TINT_GRID - 1);
        let ty = ((ly / size * TINT_GRID as f64) as usize).min(TINT_GRID - 1);
        Some(PhotoSample {
            class,
            confidence,
            canopy_cover: if count > 0.0 { cover / count } else { 0.0 },
            snow_patch,
            tint: self.tint[ty * TINT_GRID + tx],
            zoom: self.key.z,
            source: self.source,
        })
    }

    /// Approximate memory, bytes.
    pub fn bytes(&self) -> usize {
        self.class.len() + self.canopy.len() + self.tint.len() * 3 + 64
    }
}

/// [`PhotoGrid::classify`] a few rows of cells at a time, so the viewer
/// keeps its per-frame budget.
#[derive(Clone, Debug)]
pub struct PhotoGridBuilder {
    key: WmtsKey,
    size: usize,
    n: usize,
    cells: usize,
    next_row: usize,
    class: Vec<u8>,
    canopy: Vec<u8>,
    french_cells: usize,
    photo_cells: usize,
}

impl PhotoGridBuilder {
    pub fn new(key: WmtsKey, size: usize) -> Self {
        let lat = tile_center_lat(key);
        let n = pixels_per_cell(key.z, lat).max(2).min(size.max(1));
        let cells = (size / n).max(1);
        Self {
            key,
            size,
            n,
            cells,
            next_row: 0,
            class: vec![0u8; cells * cells],
            canopy: vec![0u8; cells * cells],
            french_cells: 0,
            photo_cells: 0,
        }
    }

    pub fn key(&self) -> WmtsKey {
        self.key
    }

    /// Classifies up to `rows` rows of cells. True once every row is done.
    pub fn step(&mut self, rgba: &[u8], pnoa_alpha: Option<&[u8]>, rows: usize) -> bool {
        let (n, size, cells) = (self.n, self.size, self.cells);
        let end = self.next_row.saturating_add(rows).min(cells);
        for cy in self.next_row..end {
            for cx in 0..cells {
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                let mut french = 0u32;
                for py in cy * n..(cy + 1) * n {
                    for px in cx * n..(cx + 1) * n {
                        let i = (py * size + px) * 4;
                        if i + 3 >= rgba.len() || rgba[i + 3] < 128 {
                            continue;
                        }
                        for c in 0..3 {
                            sum[c] += u32::from(rgba[i + c]);
                        }
                        count += 1;
                        if pnoa_alpha
                            .is_some_and(|a| a.get(py * size + px).is_some_and(|&v| v < 128))
                        {
                            french += 1;
                        }
                    }
                }
                if count == 0 {
                    continue;
                }
                let source = if french * 2 > count {
                    self.french_cells += 1;
                    PhotoSource::BdOrtho
                } else {
                    PhotoSource::Pnoa
                };
                self.photo_cells += 1;
                let mean = sum.map(|v| (v / count) as u8);
                let (c, confidence) = classify_pixel(mean, source.thresholds());
                let index = cy * cells + cx;
                self.class[index] = encode(c as u8, confidence, false);
                if c == PhotoClass::Canopy {
                    self.canopy[index] = (confidence.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        }
        self.next_row = end;
        end >= cells
    }

    /// The grid, once [`step`](Self::step) returned true.
    pub fn finish(mut self, rgba: &[u8]) -> PhotoGrid {
        let lat = tile_center_lat(self.key);
        let cell_m = ground_resolution(self.key.z, lat) * self.n as f64;
        mark_snow_patches(&mut self.class, self.cells, cell_m * cell_m);
        PhotoGrid {
            key: self.key,
            cells: self.cells,
            class: self.class,
            canopy: self.canopy,
            tint: tint_grid(rgba, self.size),
            source: if self.french_cells * 2 > self.photo_cells {
                PhotoSource::BdOrtho
            } else {
                PhotoSource::Pnoa
            },
        }
    }
}

fn encode(class: u8, confidence: f32, patch: bool) -> u8 {
    let q = (confidence.clamp(0.0, 1.0) * 15.0).round() as u8;
    (class & 7) | (u8::from(patch) << 3) | (q << 4)
}

fn decode(code: u8) -> (PhotoClass, f32, bool) {
    (
        PhotoClass::from_code(code),
        f32::from(code >> 4) / 15.0,
        code & 8 != 0,
    )
}

fn tile_center_lat(key: WmtsKey) -> f64 {
    let b = tile_bounds(key);
    mercator_to_lonlat(0.5 * (b[0] + b[2]), 0.5 * (b[1] + b[3])).1
}

/// Flags the sure-snow cells (confidence ≥ 0.7) whose 4-connected patch
/// covers at least 50 m². A patch cut by the tile edge is only counted on
/// this side: the rule stays on the safe side (no slab where unsure).
fn mark_snow_patches(class: &mut [u8], cells: usize, cell_area_m2: f64) {
    let sure = |code: u8| {
        let (c, conf, _) = decode(code);
        c == PhotoClass::Snow && conf >= SNOW_CONFIDENCE - 1e-3
    };
    let mut seen = vec![false; class.len()];
    for start in 0..class.len() {
        if seen[start] || !sure(class[start]) {
            continue;
        }
        let mut stack = vec![start];
        let mut patch = Vec::new();
        seen[start] = true;
        while let Some(i) = stack.pop() {
            patch.push(i);
            let (x, y) = (i % cells, i / cells);
            let mut push = |nx: usize, ny: usize| {
                let j = ny * cells + nx;
                if !seen[j] && sure(class[j]) {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(x - 1, y);
            }
            if x + 1 < cells {
                push(x + 1, y);
            }
            if y > 0 {
                push(x, y - 1);
            }
            if y + 1 < cells {
                push(x, y + 1);
            }
        }
        if patch.len() as f64 * cell_area_m2 >= SNOW_MIN_AREA_M2 {
            for i in patch {
                class[i] |= 8;
            }
        }
    }
}

fn tint_grid(rgba: &[u8], size: usize) -> Vec<[u8; 3]> {
    let mut out = vec![[0u8; 3]; TINT_GRID * TINT_GRID];
    let per = (size / TINT_GRID).max(1);
    for ty in 0..TINT_GRID {
        for tx in 0..TINT_GRID {
            let mut sum = [0u32; 3];
            let mut count = 0u32;
            for py in (ty * per..(ty + 1) * per).step_by(2) {
                for px in (tx * per..(tx + 1) * per).step_by(2) {
                    let i = (py * size + px) * 4;
                    if i + 3 >= rgba.len() || rgba[i + 3] < 128 {
                        continue;
                    }
                    for c in 0..3 {
                        sum[c] += u32::from(rgba[i + c]);
                    }
                    count += 1;
                }
            }
            if count > 0 {
                out[ty * TINT_GRID + tx] = sum.map(|s| (s / count) as u8);
            }
        }
    }
    out
}

/// The classified tiles the viewer keeps, by key.
#[derive(Clone, Debug, Default)]
pub struct PhotoGrids {
    grids: HashMap<WmtsKey, PhotoGrid>,
}

impl PhotoGrids {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, grid: PhotoGrid) {
        self.grids.insert(grid.key, grid);
    }

    pub fn remove(&mut self, key: WmtsKey) {
        self.grids.remove(&key);
    }

    pub fn len(&self) -> usize {
        self.grids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.grids.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.grids.values().map(PhotoGrid::bytes).sum()
    }

    /// Finest classified photo at a point, between [`PLACEMENT_MIN_ZOOM`]
    /// and [`PLACEMENT_MAX_ZOOM`]. `None`: no photo there (Relief rules).
    pub fn sample(&self, lon: f64, lat: f64) -> Option<PhotoSample> {
        if self.grids.is_empty() {
            return None;
        }
        let (mx, my) = lonlat_to_mercator(lon, lat);
        let size = f64::from(crate::ortho::TILE_PX);
        for z in (PLACEMENT_MIN_ZOOM..=PLACEMENT_MAX_ZOOM).rev() {
            let scale = size * 2f64.powi(i32::from(z)) / (2.0 * ORIGIN_SHIFT_M);
            let (px, py) = ((mx + ORIGIN_SHIFT_M) * scale, (ORIGIN_SHIFT_M - my) * scale);
            let key = WmtsKey::new(z, (px / size) as u32, (py / size) as u32);
            if let Some(grid) = self.grids.get(&key) {
                if let Some(sample) = grid.sample_px(px, py) {
                    return Some(sample);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class_of(rgb: [u8; 3]) -> (PhotoClass, f32) {
        classify_pixel(rgb, &PNOA_THRESHOLDS)
    }

    #[test]
    fn typical_colours_take_their_class() {
        let cases = [
            ([245, 247, 250], PhotoClass::Snow),
            ([38, 66, 34], PhotoClass::Canopy),
            ([125, 160, 82], PhotoClass::Grass),
            ([150, 150, 146], PhotoClass::Rock),
            ([160, 128, 92], PhotoClass::Mineral),
            ([28, 58, 92], PhotoClass::Water),
            ([12, 14, 16], PhotoClass::Shadow),
        ];
        for (rgb, want) in cases {
            let (class, conf) = class_of(rgb);
            assert_eq!(class, want, "{rgb:?}");
            assert!(is_determined(conf), "{rgb:?} confidence {conf}");
        }
        // Clean snow is « sure ».
        assert!(class_of([245, 247, 250]).1 >= SNOW_CONFIDENCE);
    }

    #[test]
    fn ambiguous_colours_are_undetermined_and_halve_the_density() {
        // Between canopy and grass (luma right on the threshold).
        let (_, conf) = class_of([84, 102, 72]);
        assert!(!is_determined(conf), "confidence {conf}");
        assert_eq!(confidence_density(conf), 0.5);
        assert_eq!(confidence_density(0.6), 1.0);
        assert_eq!(confidence_density(0.59), 0.5);
        // Off-white, faintly coloured: not sure snow.
        let (class, conf) = class_of([196, 192, 178]);
        assert!(
            class != PhotoClass::Snow || conf < SNOW_CONFIDENCE,
            "{class:?} {conf}"
        );
    }

    #[test]
    fn pnoa_and_bd_ortho_have_their_own_thresholds() {
        assert_ne!(PNOA_THRESHOLDS, BDORTHO_THRESHOLDS);
        // A greenish dark tone just above the PNOA vegetation threshold and
        // under the BD ORTHO one.
        let rgb = [70, 74, 66];
        let (pnoa, _) = classify_pixel(rgb, &PNOA_THRESHOLDS);
        let (fr, _) = classify_pixel(rgb, &BDORTHO_THRESHOLDS);
        assert_eq!(pnoa, PhotoClass::Canopy);
        assert_ne!(fr, PhotoClass::Canopy);
    }

    fn solid_tile(rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::with_capacity(256 * 256 * 4);
        for _ in 0..256 * 256 {
            out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        out
    }

    fn paint(tile: &mut [u8], x0: usize, y0: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let i = (y * 256 + x) * 4;
                tile[i..i + 3].copy_from_slice(&rgb);
            }
        }
    }

    #[test]
    fn grids_keep_two_metre_cells_and_canopy_cover() {
        let key = crate::ortho::tile_for_lonlat(0.64, 42.65, 17);
        let lat = tile_center_lat(key);
        assert_eq!(pixels_per_cell(17, lat), 2);
        assert_eq!(pixels_per_cell(18, lat), 4);
        assert_eq!(pixels_per_cell(15, lat), 1);
        let grid = PhotoGrid::classify(key, &solid_tile([38, 66, 34]), 256, None);
        assert_eq!(grid.cells, 128);
        let (class, conf, _) = grid.cell(10, 10);
        assert_eq!(class, PhotoClass::Canopy);
        assert!(conf > 0.6);
        assert!(grid.canopy[0] > 150);
        assert_eq!(grid.source, PhotoSource::Pnoa);
    }

    #[test]
    fn snow_patches_need_fifty_square_metres() {
        let key = crate::ortho::tile_for_lonlat(0.64, 42.65, 17);
        let mut tile = solid_tile([150, 150, 146]);
        // 4 × 4 px = 2 × 2 cells ≈ 12 m²: too small.
        paint(&mut tile, 10, 10, 4, 4, [248, 249, 250]);
        // 20 × 20 px = 10 × 10 cells ≈ 310 m²: a patch.
        paint(&mut tile, 100, 100, 20, 20, [248, 249, 250]);
        let grid = PhotoGrid::classify(key, &tile, 256, None);
        let (small, conf, small_patch) = grid.cell(5, 5);
        assert_eq!(small, PhotoClass::Snow);
        assert!(conf >= SNOW_CONFIDENCE);
        assert!(!small_patch);
        let (big, _, big_patch) = grid.cell(55, 55);
        assert_eq!(big, PhotoClass::Snow);
        assert!(big_patch);
    }

    #[test]
    fn no_data_is_no_photo_and_french_pixels_use_bd_ortho() {
        let key = crate::ortho::tile_for_lonlat(0.64, 42.69, 17);
        let mut tile = solid_tile([38, 66, 34]);
        for px in tile.chunks_exact_mut(4).take(256 * 128) {
            px[3] = 0;
        }
        // PNOA coverage: none anywhere; the composite came from IGN France.
        let pnoa_alpha = vec![0u8; 256 * 256];
        let grid = PhotoGrid::classify(key, &tile, 256, Some(&pnoa_alpha));
        assert_eq!(grid.cell(3, 3).0, PhotoClass::NoPhoto);
        assert_eq!(grid.cell(3, 100).0, PhotoClass::Canopy);
        assert_eq!(grid.source, PhotoSource::BdOrtho);
    }

    #[test]
    fn classification_in_steps_is_the_same() {
        let key = crate::ortho::tile_for_lonlat(0.64, 42.65, 17);
        let mut tile = solid_tile([150, 150, 146]);
        paint(&mut tile, 100, 100, 20, 20, [248, 249, 250]);
        paint(&mut tile, 0, 0, 60, 30, [38, 66, 34]);
        let whole = PhotoGrid::classify(key, &tile, 256, None);
        let mut b = PhotoGridBuilder::new(key, 256);
        let mut steps = 0;
        while !b.step(&tile, None, 5) {
            steps += 1;
        }
        assert!(steps > 20);
        assert_eq!(b.finish(&tile), whole);
    }

    #[test]
    fn grids_are_sampled_at_the_finest_zoom() {
        let (lon, lat) = (0.64, 42.65);
        let mut grids = PhotoGrids::new();
        assert!(grids.sample(lon, lat).is_none());
        let k15 = crate::ortho::tile_for_lonlat(lon, lat, 15);
        grids.insert(PhotoGrid::classify(
            k15,
            &solid_tile([150, 150, 146]),
            256,
            None,
        ));
        let s = grids.sample(lon, lat).expect("z15");
        assert_eq!((s.zoom, s.class), (15, PhotoClass::Rock));
        let k17 = crate::ortho::tile_for_lonlat(lon, lat, 17);
        grids.insert(PhotoGrid::classify(
            k17,
            &solid_tile([38, 66, 34]),
            256,
            None,
        ));
        let s = grids.sample(lon, lat).expect("z17");
        assert_eq!((s.zoom, s.class), (17, PhotoClass::Canopy));
        assert!(s.canopy_cover > 0.6);
        // Finer than the placement zoom: ignored (stable placement).
        let k18 = crate::ortho::tile_for_lonlat(lon, lat, 18);
        grids.insert(PhotoGrid::classify(
            k18,
            &solid_tile([150, 150, 146]),
            256,
            None,
        ));
        assert_eq!(grids.sample(lon, lat).expect("still z17").zoom, 17);
        grids.remove(k17);
        assert_eq!(grids.sample(lon, lat).expect("back to z15").zoom, 15);
    }
}
