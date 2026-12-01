//! Cropped Copernicus heightfield and the quadtree built from it.
//!
//! `PYR3DEM1` is the local extract of GLO-30: north-west sample first, rows
//! running south, little-endian metres. The quadtree re-samples that grid so
//! coarser levels still land on source posts (they do not average a ridge away).

use std::fs;
use std::path::Path;

const MAGIC: &[u8; 8] = b"PYR3DEM1";

#[derive(Clone, Debug)]
pub struct HeightGrid {
    /// Longitude of the centre of sample column 0.
    pub lon0: f64,
    /// Latitude of the centre of sample row 0 (the northern row).
    pub lat0: f64,
    /// Degrees of longitude per column, positive east.
    pub dlon: f64,
    /// Degrees of latitude per row, positive south.
    pub dlat: f64,
    pub width: u32,
    pub height: u32,
    samples: Vec<f32>,
}

impl HeightGrid {
    pub fn from_samples(
        lon0: f64,
        lat0: f64,
        dlon: f64,
        dlat: f64,
        width: u32,
        height: u32,
        samples: Vec<f32>,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("height grid is empty".into());
        }
        if samples.len() != (width as usize) * (height as usize) {
            return Err(format!(
                "expected {} samples, got {}",
                width * height,
                samples.len()
            ));
        }
        Ok(Self {
            lon0,
            lat0,
            dlon,
            dlat,
            width,
            height,
            samples,
        })
    }

    pub fn read_pyr(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 48 || &bytes[0..8] != MAGIC {
            return Err("not a PYR3DEM1 heightfield".into());
        }
        let width = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let height = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let lon0 = f64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let lat0 = f64::from_le_bytes(bytes[24..32].try_into().unwrap());
        let dlon = f64::from_le_bytes(bytes[32..40].try_into().unwrap());
        let dlat = f64::from_le_bytes(bytes[40..48].try_into().unwrap());
        let rest = &bytes[48..];
        if rest.len() != (width as usize) * (height as usize) * 4 {
            return Err(format!(
                "PYR3DEM1 payload is {} bytes for a {width}×{height} grid",
                rest.len()
            ));
        }
        let mut samples = Vec::with_capacity((width * height) as usize);
        for chunk in rest.chunks_exact(4) {
            samples.push(f32::from_le_bytes(chunk.try_into().unwrap()));
        }
        Self::from_samples(lon0, lat0, dlon, dlat, width, height, samples)
    }

    pub fn read_pyr_path(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        Self::read_pyr(&bytes)
    }

    pub fn write_pyr(&self, path: &Path) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(48 + self.samples.len() * 4);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.width.to_le_bytes());
        bytes.extend_from_slice(&self.height.to_le_bytes());
        bytes.extend_from_slice(&self.lon0.to_le_bytes());
        bytes.extend_from_slice(&self.lat0.to_le_bytes());
        bytes.extend_from_slice(&self.dlon.to_le_bytes());
        bytes.extend_from_slice(&self.dlat.to_le_bytes());
        for s in &self.samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(path, bytes).map_err(|e| format!("writing {}: {e}", path.display()))
    }

    pub fn at(&self, row: i32, col: i32) -> f32 {
        self.samples[(row as u32 * self.width + col as u32) as usize]
    }

    pub fn sample_lonlat(&self, lon: f64, lat: f64) -> Option<f32> {
        let c = (lon - self.lon0) / self.dlon;
        let r = (self.lat0 - lat) / self.dlat;
        if c < 0.0 || r < 0.0 || c > (self.width - 1) as f64 || r > (self.height - 1) as f64 {
            return None;
        }
        Some(self.bilinear(c, r))
    }

    fn bilinear(&self, c: f64, r: f64) -> f32 {
        let c0 = c.floor() as i32;
        let r0 = r.floor() as i32;
        let c1 = (c0 + 1).min(self.width as i32 - 1);
        let r1 = (r0 + 1).min(self.height as i32 - 1);
        let dc = (c - f64::from(c0)) as f32;
        let dr = (r - f64::from(r0)) as f32;
        let v00 = self.at(r0, c0);
        let v10 = self.at(r0, c1);
        let v01 = self.at(r1, c0);
        let v11 = self.at(r1, c1);
        let top = v00 * (1.0 - dc) + v10 * dc;
        let bot = v01 * (1.0 - dc) + v11 * dc;
        top * (1.0 - dr) + bot * dr
    }

    /// Highest post within `radius_m` of the geographic point.
    pub fn max_within_m(&self, lon: f64, lat: f64, radius_m: f64) -> Option<f32> {
        let m_lat = 111_132.0;
        let m_lon = 111_132.0 * lat.to_radians().cos();
        let c = (lon - self.lon0) / self.dlon;
        let r = (self.lat0 - lat) / self.dlat;
        let rad_c = (radius_m / (self.dlon * m_lon)).ceil() as i32 + 1;
        let rad_r = (radius_m / (self.dlat * m_lat)).ceil() as i32 + 1;
        let ci = c.round() as i32;
        let ri = r.round() as i32;
        let mut best: Option<f32> = None;
        for row in (ri - rad_r)..=(ri + rad_r) {
            for col in (ci - rad_c)..=(ci + rad_c) {
                if row < 0 || col < 0 || row >= self.height as i32 || col >= self.width as i32 {
                    continue;
                }
                let lon_s = self.lon0 + f64::from(col) * self.dlon;
                let lat_s = self.lat0 - f64::from(row) * self.dlat;
                let de = (lon_s - lon) * m_lon;
                let dn = (lat_s - lat) * m_lat;
                if de * de + dn * dn <= radius_m * radius_m {
                    let h = self.at(row, col);
                    best = Some(best.map_or(h, |b| b.max(h)));
                }
            }
        }
        best
    }

    /// Label anchor: the DEM rounds sharp summits off, so the marker sits on the
    /// highest post within 45 m, four metres above the surface. The text still
    /// shows the official altitude, not this value.
    pub fn anchor_m(&self, lon: f64, lat: f64) -> Option<f32> {
        self.max_within_m(lon, lat, 45.0).map(|h| h + 4.0)
    }

    pub fn max_sample(&self) -> f32 {
        self.samples.iter().copied().fold(f32::MIN, f32::max)
    }

    /// Quadtree of `tile` intervals per tile (tiles overlap by one post so
    /// neighbouring chunks share an edge). Level 0 is the source grid.
    pub fn quadtree(&self, tile: u32) -> Quadtree {
        assert!(tile >= 2, "tile must cover at least two posts");
        let mut levels = Vec::new();
        let mut step = 1u32;
        loop {
            let w = (self.width - 1) / step + 1;
            let h = (self.height - 1) / step + 1;
            if w < 2 || h < 2 {
                break;
            }
            let mut tiles = Vec::new();
            let mut origin_row = 0u32;
            let mut ty = 0u32;
            loop {
                let mut origin_col = 0u32;
                let mut tx = 0u32;
                loop {
                    let tw = (origin_col + tile + 1).min(w) - origin_col;
                    let th = (origin_row + tile + 1).min(h) - origin_row;
                    let mut samples = Vec::with_capacity((tw * th) as usize);
                    for row in 0..th {
                        for col in 0..tw {
                            let src_r = (origin_row + row) * step;
                            let src_c = (origin_col + col) * step;
                            samples.push(self.at(src_r as i32, src_c as i32));
                        }
                    }
                    tiles.push(QuadTile {
                        x: tx,
                        y: ty,
                        origin_col,
                        origin_row,
                        width: tw,
                        height: th,
                        samples,
                    });
                    if origin_col + tile >= w {
                        break;
                    }
                    origin_col += tile;
                    tx += 1;
                }
                if origin_row + tile >= h {
                    break;
                }
                origin_row += tile;
                ty += 1;
            }
            let tiles_x = tiles.iter().map(|t| t.x).max().unwrap_or(0) + 1;
            let tiles_y = tiles.iter().map(|t| t.y).max().unwrap_or(0) + 1;
            levels.push(QuadLevel {
                step,
                width: w,
                height: h,
                tiles_x,
                tiles_y,
                tiles,
            });
            if w <= tile + 1 && h <= tile + 1 {
                break;
            }
            step = step.saturating_mul(2);
            if step >= self.width.max(self.height) {
                break;
            }
        }
        Quadtree { tile, levels }
    }
}

#[derive(Clone, Debug)]
pub struct Quadtree {
    pub tile: u32,
    pub levels: Vec<QuadLevel>,
}

#[derive(Clone, Debug)]
pub struct QuadLevel {
    pub step: u32,
    pub width: u32,
    pub height: u32,
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub tiles: Vec<QuadTile>,
}

#[derive(Clone, Debug)]
pub struct QuadTile {
    pub x: u32,
    pub y: u32,
    pub origin_col: u32,
    pub origin_row: u32,
    pub width: u32,
    pub height: u32,
    pub samples: Vec<f32>,
}

impl Quadtree {
    /// Sample of the reduced grid at this level. Columns and rows are in that
    /// level's own index, not the source grid.
    pub fn sample(&self, level: usize, col: u32, row: u32) -> Option<f32> {
        let level = self.levels.get(level)?;
        let tile = level.tiles.iter().find(|t| {
            col >= t.origin_col
                && row >= t.origin_row
                && col < t.origin_col + t.width
                && row < t.origin_row + t.height
        })?;
        let local_c = col - tile.origin_col;
        let local_r = row - tile.origin_row;
        Some(tile.samples[(local_r * tile.width + local_c) as usize])
    }

    pub fn write_dir(&self, dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let meta = serde_json::json!({
            "format": "pyren3d-quadtree",
            "tile": self.tile,
            "levels": self.levels.iter().map(|level| serde_json::json!({
                "step": level.step,
                "width": level.width,
                "height": level.height,
                "tilesX": level.tiles_x,
                "tilesY": level.tiles_y,
                "tiles": level.tiles.len(),
            })).collect::<Vec<_>>(),
        });
        fs::write(
            dir.join("quadtree.json"),
            serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        for (zi, level) in self.levels.iter().enumerate() {
            for tile in &level.tiles {
                let path = dir
                    .join(zi.to_string())
                    .join(tile.x.to_string())
                    .join(format!("{}.f32", tile.y));
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut bytes = Vec::with_capacity(16 + tile.samples.len() * 4);
                bytes.extend_from_slice(&tile.width.to_le_bytes());
                bytes.extend_from_slice(&tile.height.to_le_bytes());
                bytes.extend_from_slice(&tile.origin_col.to_le_bytes());
                bytes.extend_from_slice(&tile.origin_row.to_le_bytes());
                for s in &tile.samples {
                    bytes.extend_from_slice(&s.to_le_bytes());
                }
                fs::write(&path, bytes).map_err(|e| format!("writing {}: {e}", path.display()))?;
            }
        }
        Ok(())
    }
}

/// Read a Copernicus GLO-30 GeoTIFF (or any north-up single-band float DEM
/// with ModelTiepoint / ModelPixelScale) and crop it to a lon/lat bbox.
pub fn crop_geotiff(
    bytes: &[u8],
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
) -> Result<HeightGrid, String> {
    use std::io::Cursor;
    use tiff::decoder::{Decoder, DecodingResult};

    let mut decoder = Decoder::new(Cursor::new(bytes)).map_err(|e| format!("tiff: {e}"))?;
    let (width, height) = decoder.dimensions().map_err(|e| format!("tiff: {e}"))?;
    let tie = tag_f64s(&mut decoder, tiff::tags::Tag::ModelTiepointTag)?;
    let scale = tag_f64s(&mut decoder, tiff::tags::Tag::ModelPixelScaleTag)?;
    if tie.len() < 6 || scale.len() < 2 {
        return Err("GeoTIFF is missing ModelTiepoint or ModelPixelScale".into());
    }
    // Tiepoint: (pixel i, pixel j, k, lon, lat, z) of the upper-left corner.
    let origin_lon = tie[3];
    let origin_lat = tie[4];
    let scale_x = scale[0];
    let scale_y = scale[1];
    if scale_y <= 0.0 {
        return Err("expected a north-up DEM (positive ModelPixelScale y)".into());
    }

    let image = decoder.read_image().map_err(|e| format!("tiff: {e}"))?;
    let full: Vec<f32> = match image {
        DecodingResult::F32(v) => v,
        DecodingResult::F64(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::I16(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::U16(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::I32(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::U32(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::U8(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::I8(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::U64(v) => v.into_iter().map(|s| s as f32).collect(),
        DecodingResult::I64(v) => v.into_iter().map(|s| s as f32).collect(),
    };
    if full.len() < (width as usize) * (height as usize) {
        return Err("tiff raster is shorter than its dimensions".into());
    }

    let col_of = |lon: f64| (lon - origin_lon) / scale_x;
    let row_of = |lat: f64| (origin_lat - lat) / scale_y;
    let c0 = col_of(min_lon).floor().max(0.0) as u32;
    let c1 = col_of(max_lon).ceil().min(f64::from(width)) as u32;
    let r0 = row_of(max_lat).floor().max(0.0) as u32;
    let r1 = row_of(min_lat).ceil().min(f64::from(height)) as u32;
    if c1 <= c0 || r1 <= r0 {
        return Err("bbox does not intersect the GeoTIFF".into());
    }
    let out_w = c1 - c0;
    let out_h = r1 - r0;
    let mut samples = Vec::with_capacity((out_w * out_h) as usize);
    for row in r0..r1 {
        for col in c0..c1 {
            samples.push(full[(row * width + col) as usize]);
        }
    }
    // Store sample centres, matching PYR3DEM1.
    let lon0 = origin_lon + (f64::from(c0) + 0.5) * scale_x;
    let lat0 = origin_lat - (f64::from(r0) + 0.5) * scale_y;
    HeightGrid::from_samples(lon0, lat0, scale_x, scale_y, out_w, out_h, samples)
}

fn tag_f64s<R: std::io::Read + std::io::Seek>(
    decoder: &mut tiff::decoder::Decoder<R>,
    tag: tiff::tags::Tag,
) -> Result<Vec<f64>, String> {
    use tiff::decoder::ifd::Value;
    match decoder
        .get_tag(tag)
        .map_err(|e| format!("tiff tag {tag:?}: {e}"))?
    {
        Value::Double(v) => Ok(vec![v]),
        Value::Float(v) => Ok(vec![f64::from(v)]),
        Value::List(v) => {
            let mut out = Vec::with_capacity(v.len());
            for item in v {
                match item {
                    Value::Double(n) => out.push(n),
                    Value::Float(n) => out.push(f64::from(n)),
                    other => {
                        return Err(format!("tiff tag {tag:?} list holds {other:?}"));
                    }
                }
            }
            Ok(out)
        }
        other => Err(format!(
            "tiff tag {tag:?} has an unexpected type: {other:?}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(fill: f32, spike: Option<(u32, u32, f32)>) -> HeightGrid {
        let width = 40u32;
        let height = 30u32;
        let mut samples = vec![fill; (width * height) as usize];
        if let Some((col, row, h)) = spike {
            samples[(row * width + col) as usize] = h;
        }
        let dlon = (30.0 / (6_378_137.0 * 42.64_f64.to_radians().cos())).to_degrees();
        let dlat = (30.0_f64 / 6_378_137.0).to_degrees();
        HeightGrid::from_samples(0.60, 42.70, dlon, dlat, width, height, samples).unwrap()
    }

    #[test]
    fn anchor_uses_the_highest_post_within_45m_plus_four() {
        let grid = flat(2000.0, Some((10, 10, 2100.0)));
        let lon = grid.lon0 + 10.0 * grid.dlon;
        let lat = grid.lat0 - 10.0 * grid.dlat;
        let anchor = grid.anchor_m(lon, lat).unwrap();
        assert!((anchor - 2104.0).abs() < 0.1, "{anchor}");
        let official = 3404.0;
        assert!(anchor < official - 100.0);
    }

    #[test]
    fn quadtree_finest_level_matches_the_source_posts() {
        let grid = flat(1500.0, Some((5, 6, 1800.0)));
        let tree = grid.quadtree(16);
        assert!(tree.levels.len() >= 2);
        assert_eq!(tree.sample(0, 5, 6), Some(1800.0));
        assert_eq!(tree.sample(0, 0, 0), Some(1500.0));
        let step = tree.levels[1].step;
        assert_eq!(step, 2);
        assert_eq!(tree.sample(1, 0, 0), Some(grid.at(0, 0)));
    }

    #[test]
    fn pyr_roundtrip_preserves_the_grid() {
        let grid = flat(1234.5, Some((3, 4, 2222.0)));
        let path = std::env::temp_dir().join(format!("pyren3d-dem-{}.pyr", std::process::id()));
        grid.write_pyr(&path).unwrap();
        let back = HeightGrid::read_pyr_path(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(back.width, grid.width);
        assert!((back.at(4, 3) - 2222.0).abs() < 1e-3);
        assert!((back.lon0 - grid.lon0).abs() < 1e-12);
    }
}
