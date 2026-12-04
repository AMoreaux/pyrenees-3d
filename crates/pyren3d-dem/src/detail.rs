//! Add the fine levels (MDT05, US-15) to a tileset that already holds the
//! GLO-30 base. Levels 0 to 4 are read, never rewritten.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{bail, Context, Result};
use pyren3d_terrain::{
    decode_u16_le, encode_fine_tile, encode_u16_le, level_ranges, tiles_in, u16_to_meters,
    DemRaster, DetailMeta, TileId, TileIndex, Wgs84Bounds, ATTRIBUTION_MDT05, FINE_MIN_LEVEL,
};

use crate::{
    MDT05_COVERAGE_ID, MDT05_LICENCE, MDT05_PRODUCT, MDT05_SHEETS, MDT05_VERTICAL_DATUM,
    WCS_ENDPOINT,
};

pub struct DetailOptions {
    /// Number of fine levels to add, starting right after the base.
    pub levels: u32,
    /// Blend band inside the raster edge, metres.
    pub feather_m: f64,
}

/// The raster's own extent, from its origin and pixel size.
pub fn coverage_of(dem: &DemRaster) -> Wgs84Bounds {
    Wgs84Bounds {
        west: dem.origin_lon,
        east: dem.origin_lon + dem.width as f64 * dem.pixel_size_lon,
        north: dem.origin_lat,
        south: dem.origin_lat - dem.height as f64 * dem.pixel_size_lat,
    }
}

fn read_index(dir: &Path) -> Result<TileIndex> {
    let path = dir.join("index.json");
    let text = fs::read_to_string(&path)
        .with_context(|| format!("read {} (run `pyren3d-dem tile` first)", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

/// Levels `0..=base_max` as written by `tile`. A missing tile is an error: the
/// fine levels blend toward a complete base.
fn read_base(dir: &Path, index: &TileIndex, base_max: u32) -> Result<HashMap<TileId, Vec<u16>>> {
    let mut tiles = HashMap::new();
    let samples = (index.samples * index.samples) as usize;
    for level in 0..=base_max {
        let n = 1u32 << level;
        for y in 0..n {
            for x in 0..n {
                let path = dir.join(format!("{level}/{x}/{y}.u16"));
                let bytes = fs::read(&path)
                    .with_context(|| format!("read base tile {}", path.display()))?;
                let heights = decode_u16_le(&bytes, samples)
                    .map_err(|err| anyhow::anyhow!("{}: {err}", path.display()))?;
                tiles.insert(TileId { level, x, y }, heights);
            }
        }
    }
    Ok(tiles)
}

pub fn add_detail(dem: &DemRaster, dir: &Path, options: &DetailOptions) -> Result<TileIndex> {
    if options.levels == 0 {
        bail!("--levels must be at least 1");
    }
    if options.feather_m < 0.0 || !options.feather_m.is_finite() {
        bail!("--feather-m must be zero or more");
    }
    let mut index = read_index(dir)?;
    // A second run replaces the first: the base is whatever sits below it.
    let base_max = index
        .detail
        .as_ref()
        .map_or(index.max_level, |detail| detail.min_level - 1);
    let min_level = base_max + 1;
    let max_level = base_max + options.levels;
    if min_level != FINE_MIN_LEVEL {
        eprintln!(
            "note: the base ends at level {base_max}; the viewer expects fine levels to start at {FINE_MIN_LEVEL}"
        );
    }
    if max_level > 12 {
        bail!("level {max_level} is too deep");
    }
    let mut layout = index.layout();
    layout.max_level = max_level;
    let coverage = coverage_of(dem);
    let base = read_base(dir, &index, base_max)?;

    for level in min_level..16 {
        let path = dir.join(level.to_string());
        if path.exists() {
            fs::remove_dir_all(&path).with_context(|| format!("remove {}", path.display()))?;
        }
    }

    let ranges = level_ranges(&layout, coverage, min_level, max_level);
    let tiles = tiles_in(&ranges);
    for range in &ranges {
        eprintln!(
            "level {}: x {}..={}, y {}..={} ({} tiles), spacing {:.2} m",
            range.level,
            range.x_min,
            range.x_max,
            range.y_min,
            range.y_max,
            range.tile_count(),
            layout.tile_size(range.level) / f64::from(layout.segments)
        );
    }
    let mut min_m = index.elevation_min_m;
    let mut max_m = index.elevation_max_m;
    let mut bytes = 0u64;
    for id in &tiles {
        let samples = encode_fine_tile(&layout, dem, &base, coverage, options.feather_m, *id);
        for encoded in &samples {
            if let Some(metres) = u16_to_meters(*encoded) {
                min_m = min_m.min(metres);
                max_m = max_m.max(metres);
            }
        }
        let folder = dir.join(id.level.to_string()).join(id.x.to_string());
        fs::create_dir_all(&folder)?;
        let path = folder.join(format!("{}.u16", id.y));
        let encoded = encode_u16_le(&samples);
        bytes += encoded.len() as u64;
        fs::File::create(&path)
            .with_context(|| format!("create {}", path.display()))?
            .write_all(&encoded)?;
    }

    index.max_level = max_level;
    index.elevation_min_m = min_m;
    index.elevation_max_m = max_m;
    index.detail = Some(DetailMeta {
        min_level,
        max_level,
        product: MDT05_PRODUCT.to_string(),
        coverage_id: MDT05_COVERAGE_ID.to_string(),
        url: WCS_ENDPOINT.to_string(),
        sheets: MDT05_SHEETS.iter().map(|s| s.to_string()).collect(),
        licence: MDT05_LICENCE.to_string(),
        attribution: ATTRIBUTION_MDT05.to_string(),
        vertical_datum: MDT05_VERTICAL_DATUM.to_string(),
        coverage_wgs84: coverage,
        feather_m: options.feather_m,
        levels: ranges,
    });
    let index_path = dir.join("index.json");
    let mut file = fs::File::create(&index_path)
        .with_context(|| format!("create {}", index_path.display()))?;
    serde_json::to_writer_pretty(&mut file, &index)?;
    file.write_all(b"\n")?;
    eprintln!(
        "wrote {} fine tiles, {bytes} bytes ({:.2} MiB), elevation {min_m:.1}–{max_m:.1} m, into {}",
        tiles.len(),
        bytes as f64 / 1_048_576.0,
        dir.display()
    );
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_tileset;
    use pyren3d_terrain::Wgs84Bounds;

    const BOX: Wgs84Bounds = Wgs84Bounds {
        west: 0.50,
        south: 42.57,
        east: 0.73,
        north: 42.71,
    };

    /// Heights that rise 800 m per degree of longitude, plus `bias` metres.
    fn raster(west: f64, north: f64, cols: usize, rows: usize, pixel: f64, bias: f32) -> DemRaster {
        let mut samples = Vec::new();
        for _ in 0..rows {
            for col in 0..cols {
                let lon = west + (col as f64 + 0.5) * pixel;
                samples.push(1_500.0 + ((lon - 0.50) * 800.0) as f32 + bias);
            }
        }
        DemRaster::new(cols, rows, west, north, pixel, pixel, samples).unwrap()
    }

    fn base_tileset(dir: &Path) -> TileIndex {
        // 0.40–0.80 × 42.40–42.80 covers the box; a 30 m-ish base of one level.
        let glo = raster(0.40, 42.80, 120, 120, 0.4 / 120.0, 0.0);
        write_tileset(&glo, BOX, "test", 64, Some(1), 30.0, dir).unwrap()
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pyren3d-detail-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn read_tile(dir: &Path, id: &str) -> Vec<u16> {
        decode_u16_le(&fs::read(dir.join(format!("{id}.u16"))).unwrap(), 65 * 65).unwrap()
    }

    #[test]
    fn adds_levels_beside_the_base_without_touching_it() {
        let dir = temp("add");
        base_tileset(&dir);
        let before: Vec<Vec<u8>> = ["0/0/0", "1/0/0", "1/1/1"]
            .iter()
            .map(|id| fs::read(dir.join(format!("{id}.u16"))).unwrap())
            .collect();

        // MDT-like raster over the middle of the box, same ground, +7 m.
        let mdt = raster(0.55, 42.68, 3_000, 1_800, 0.000_045, 7.0);
        let index = add_detail(
            &mdt,
            &dir,
            &DetailOptions {
                levels: 2,
                feather_m: 50.0,
            },
        )
        .unwrap();

        // Base bytes are identical.
        for (id, bytes) in ["0/0/0", "1/0/0", "1/1/1"].iter().zip(&before) {
            assert_eq!(
                &fs::read(dir.join(format!("{id}.u16"))).unwrap(),
                bytes,
                "{id}"
            );
        }
        // Index.
        assert_eq!(index.max_level, 3);
        let detail = index.detail.as_ref().unwrap();
        assert_eq!((detail.min_level, detail.max_level), (2, 3));
        assert!(detail.attribution.starts_with("Obra derivada de MDT05"));
        assert_eq!(detail.coverage_id, "Elevacion4258_5");
        assert!(detail.vertical_datum.contains("REDNAP"));
        let on_disk: TileIndex =
            serde_json::from_str(&fs::read_to_string(dir.join("index.json")).unwrap()).unwrap();
        assert_eq!(on_disk, index);

        // Tile files: one per listed tile, 8450 bytes each, nothing else.
        let listed = tiles_in(&detail.levels);
        assert_eq!(
            listed.len() as u64,
            detail.levels.iter().map(|r| r.tile_count()).sum::<u64>()
        );
        for id in &listed {
            let len = fs::metadata(dir.join(format!("{}/{}/{}.u16", id.level, id.x, id.y)))
                .unwrap()
                .len();
            assert_eq!(len, 8_450, "{id}");
        }
        let on_disk_count = (2..=3u32)
            .map(|level| walk(&dir.join(level.to_string())))
            .sum::<usize>();
        assert_eq!(on_disk_count, listed.len());
        let _ = fs::remove_dir_all(&dir);
    }

    fn walk(dir: &Path) -> usize {
        let mut count = 0;
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                count += walk(&path);
            } else {
                count += 1;
            }
        }
        count
    }

    #[test]
    fn fine_heights_blend_toward_the_base_at_the_raster_edge_and_add_no_offset() {
        let dir = temp("blend");
        base_tileset(&dir);
        let mdt = raster(0.55, 42.68, 3_000, 1_800, 0.000_045, 7.0);
        // The test tiles are 37 m apart, so the band is made wider than a post.
        let band = 300.0;
        let index = add_detail(
            &mdt,
            &dir,
            &DetailOptions {
                levels: 2,
                feather_m: band,
            },
        )
        .unwrap();
        let layout = {
            let mut l = index.layout();
            l.max_level = 3;
            l
        };
        let base: HashMap<TileId, Vec<u16>> = [
            TileId {
                level: 0,
                x: 0,
                y: 0,
            },
            TileId {
                level: 1,
                x: 0,
                y: 0,
            },
            TileId {
                level: 1,
                x: 1,
                y: 0,
            },
            TileId {
                level: 1,
                x: 0,
                y: 1,
            },
            TileId {
                level: 1,
                x: 1,
                y: 1,
            },
        ]
        .into_iter()
        .map(|id| (id, read_tile(&dir, &id.to_string())))
        .collect();

        // Walk a west→east line across the raster's west edge (lon 0.55) in
        // the finest level. Heights follow the base at the edge and the
        // fine value (base + 7 m) once past the band.
        let coverage = coverage_of(&mdt);
        let lat = 42.65;
        let (edge_x, y) = layout.projection.to_local(coverage.west, lat);
        let height_at = |x: f64| -> f32 {
            let id = finest_tile(&layout, x, y);
            let tile = read_tile(&dir, &id.to_string());
            layout.sample_tile(&tile, id, x, y).unwrap()
        };
        let base_at = |x: f64| layout.sample_elevation(&base, x, y).unwrap();
        let outside = height_at(edge_x - 30.0);
        assert!(
            (outside - base_at(edge_x - 30.0)).abs() < 0.3,
            "outside is the base"
        );
        let at_edge = height_at(edge_x) - base_at(edge_x);
        assert!(
            at_edge.abs() < 0.5,
            "at the edge the base is kept: {at_edge}"
        );
        let inside = height_at(edge_x + band + 100.0) - base_at(edge_x + band + 100.0);
        assert!(
            (inside - 7.0).abs() < 0.5,
            "past the band the fine height is kept: {inside}"
        );
        // Halfway through the band: halfway to the fine value.
        let mid = height_at(edge_x + band / 2.0) - base_at(edge_x + band / 2.0);
        assert!((mid - 3.5).abs() < 0.6, "{mid}");
        // The blend rises steadily from the base to the fine height.
        let mut last = -1.0f32;
        for step in 0..=12 {
            let x = edge_x + f64::from(step) * band / 10.0;
            let d = height_at(x) - base_at(x);
            assert!(d >= last - 0.3, "monotone, got {d} after {last}");
            last = d;
        }

        // With no disagreement the fine levels equal the base everywhere.
        let _ = fs::remove_dir_all(&dir);
        let dir = temp("nooffset");
        base_tileset(&dir);
        let same = raster(0.55, 42.68, 3_000, 1_800, 0.000_045, 0.0);
        add_detail(
            &same,
            &dir,
            &DetailOptions {
                levels: 2,
                feather_m: band,
            },
        )
        .unwrap();
        let id = finest_tile(&layout, edge_x + 500.0, y);
        let tile = read_tile(&dir, &id.to_string());
        let x = edge_x + 500.0;
        let got = layout.sample_tile(&tile, id, x, y).unwrap();
        assert!((got - base_at(x)).abs() < 1.0, "{got} vs {}", base_at(x));
        let _ = fs::remove_dir_all(&dir);
    }

    fn finest_tile(layout: &pyren3d_terrain::QuadtreeLayout, x: f64, y: f64) -> TileId {
        let level = layout.max_level;
        let size = layout.tile_size(level);
        TileId {
            level,
            x: ((x - layout.origin_x) / size).floor() as u32,
            y: ((y - layout.origin_y) / size).floor() as u32,
        }
    }

    #[test]
    fn running_it_again_replaces_the_fine_levels() {
        let dir = temp("again");
        base_tileset(&dir);
        let mdt = raster(0.55, 42.68, 3_000, 1_800, 0.000_045, 0.0);
        let first = add_detail(
            &mdt,
            &dir,
            &DetailOptions {
                levels: 2,
                feather_m: 50.0,
            },
        )
        .unwrap();
        let second = add_detail(
            &mdt,
            &dir,
            &DetailOptions {
                levels: 1,
                feather_m: 50.0,
            },
        )
        .unwrap();
        assert_eq!(first.max_level, 3);
        assert_eq!(second.max_level, 2, "the base is still level 1");
        assert!(!dir.join("3").exists());
        assert!(dir.join("2").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_base_is_an_error() {
        let dir = temp("nobase");
        let mdt = raster(0.55, 42.68, 30, 20, 0.000_045, 0.0);
        let err = add_detail(
            &mdt,
            &dir,
            &DetailOptions {
                levels: 2,
                feather_m: 50.0,
            },
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("tile"), "{err:#}");
    }

    /// The MDT05-style fine levels use the same post order as the base. A
    /// synthetic fine raster rises 800 m per degree to the east and 500 m per
    /// degree to the south, over a flat base, so every fine mesh must have
    /// its eastern posts higher, its southern posts higher, and row 0 on the
    /// northern edge.
    #[test]
    fn fine_levels_keep_columns_west_to_east_and_rows_north_to_south() {
        use pyren3d_terrain::build_mesh;
        let dir = temp("columns");
        let (cols, rows, pixel) = (9_000usize, 9_000usize, 0.4 / 9_000.0);
        let mut samples = Vec::with_capacity(cols * rows);
        for row in 0..rows {
            for col in 0..cols {
                let lon = 0.40 + (col as f64 + 0.5) * pixel;
                let lat = 42.80 - (row as f64 + 0.5) * pixel;
                samples.push((1_500.0 + (lon - 0.50) * 800.0 + (42.65 - lat) * 500.0) as f32);
            }
        }
        let mdt = DemRaster::new(cols, rows, 0.40, 42.80, pixel, pixel, samples).unwrap();
        let flat = DemRaster::new(
            cols,
            rows,
            0.40,
            42.80,
            pixel,
            pixel,
            vec![1_500.0; cols * rows],
        )
        .unwrap();
        write_tileset(&flat, BOX, "test", 64, Some(1), 30.0, &dir).unwrap();
        let index = add_detail(
            &mdt,
            &dir,
            &DetailOptions {
                levels: 1,
                feather_m: 50.0,
            },
        )
        .unwrap();
        let detail = index.detail.as_ref().unwrap();
        assert!(detail.min_level >= 2);
        let layout = index.layout();
        let n = layout.samples();
        let mut tiles = 0;
        for id in tiles_in(&detail.levels) {
            let heights = read_tile(&dir, &format!("{}/{}/{}", id.level, id.x, id.y));
            let mesh = build_mesh(&layout, id, &heights).unwrap();
            for row in 0..n {
                for col in 1..n {
                    let w = mesh.vertices[(row * n + col - 1) as usize].position;
                    let e = mesh.vertices[(row * n + col) as usize].position;
                    assert!(e[0] > w[0]);
                    assert!(e[1] >= w[1], "{id}: fine height falls to the east");
                }
            }
            for col in 0..n {
                let north = mesh.vertices[col as usize].position;
                let south = mesh.vertices[((n - 1) * n + col) as usize].position;
                assert!(north[2] > south[2]);
                assert!(
                    south[1] >= north[1],
                    "{id}: fine height falls to the south col {col}: north {} south {}",
                    north[1],
                    south[1]
                );
            }
            tiles += 1;
        }
        assert!(tiles > 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
