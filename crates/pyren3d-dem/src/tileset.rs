//! Write the quadtree the viewer fetches as static files.

use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{bail, Context, Result};
use pyren3d_terrain::{
    encode_u16_le, u16_to_meters, DemRaster, IndexMeta, QuadtreeLayout, TileId, TileIndex,
    Wgs84Bounds, ATTRIBUTION_WORLDDEM30,
};

use crate::{GLO30_TILE_NAME, GLO30_URL};

pub fn write_tileset(
    dem: &DemRaster,
    bounds: Wgs84Bounds,
    name: &str,
    segments: u32,
    max_level: Option<u32>,
    target_spacing_m: f64,
    output: &Path,
) -> Result<TileIndex> {
    let layout = QuadtreeLayout::for_bounds(bounds, segments, max_level, target_spacing_m)
        .map_err(|err| anyhow::anyhow!(err))?;
    fs::create_dir_all(output).with_context(|| format!("create {}", output.display()))?;
    for level in 0..16 {
        let dir = output.join(level.to_string());
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .with_context(|| format!("remove previous {}", dir.display()))?;
        }
    }

    let mut min_m = f32::MAX;
    let mut max_m = f32::MIN;
    let mut valid = 0u64;
    let mut bytes = 0u64;
    for level in 0..=layout.max_level {
        let n = layout.tiles_per_side(level);
        eprintln!(
            "level {level}: {n}×{n} tiles, spacing {:.1} m",
            layout.tile_size(level) / f64::from(layout.segments)
        );
        for y in 0..n {
            for x in 0..n {
                let id = TileId { level, x, y };
                let samples = layout.encode_tile(dem, id);
                for encoded in &samples {
                    if let Some(metres) = u16_to_meters(*encoded) {
                        min_m = min_m.min(metres);
                        max_m = max_m.max(metres);
                        valid += 1;
                    }
                }
                let path = output.join(level.to_string()).join(x.to_string());
                fs::create_dir_all(&path)?;
                let file_path = path.join(format!("{y}.u16"));
                let encoded = encode_u16_le(&samples);
                bytes += encoded.len() as u64;
                let mut file = fs::File::create(&file_path)
                    .with_context(|| format!("create {}", file_path.display()))?;
                file.write_all(&encoded)?;
            }
        }
    }
    if valid == 0 {
        bail!("no elevation samples fell inside the DEM — check the bounding box");
    }

    let index = TileIndex::from_layout(
        &layout,
        IndexMeta {
            name: name.to_string(),
            attribution: ATTRIBUTION_WORLDDEM30.to_string(),
            product: "Copernicus DEM GLO-30".to_string(),
            tile: GLO30_TILE_NAME.to_string(),
            url: GLO30_URL.to_string(),
            vertical_datum: "EGM2008".to_string(),
            bounds,
            elevation_min_m: min_m,
            elevation_max_m: max_m,
        },
    );
    let index_path = output.join("index.json");
    let mut index_file = fs::File::create(&index_path)
        .with_context(|| format!("create {}", index_path.display()))?;
    serde_json::to_writer_pretty(&mut index_file, &index)?;
    index_file.write_all(b"\n")?;
    eprintln!(
        "wrote {} tiles ({:.2} MiB), elevation {:.1}–{:.1} m, into {}",
        layout.all_tiles().len(),
        bytes as f64 / 1_048_576.0,
        min_m,
        max_m,
        output.display()
    );
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyren3d_terrain::{decode_u16_le, DemRaster};

    #[test]
    fn writes_a_readable_pyramid_for_a_synthetic_dem() {
        let width = 48;
        let height = 48;
        let origin_lon = 0.40;
        let origin_lat = 42.80;
        let pixel_lon = 0.40 / width as f64;
        let pixel_lat = 0.30 / height as f64;
        let mut samples = Vec::new();
        for _row in 0..height {
            for col in 0..width {
                let lon = origin_lon + (col as f64 + 0.5) * pixel_lon;
                samples.push((1_500.0 + (lon - 0.50) * 800.0) as f32);
            }
        }
        let dem = DemRaster::new(
            width, height, origin_lon, origin_lat, pixel_lon, pixel_lat, samples,
        )
        .unwrap();
        let bounds = Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        };
        let dir = std::env::temp_dir().join(format!("pyren3d-tiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let index = write_tileset(&dem, bounds, "test", 4, Some(1), 30.0, &dir).unwrap();
        assert_eq!(index.max_level, 1);
        assert_eq!(index.samples, 5);
        assert!(index.elevation_max_m > index.elevation_min_m);
        assert!(index.attribution.contains("WorldDEM-30"));

        let bytes = fs::read(dir.join("1/0/0.u16")).unwrap();
        let heights = decode_u16_le(&bytes, 25).unwrap();
        assert_eq!(heights.len(), 25);
        let east = fs::read(dir.join("1/1/0.u16")).unwrap();
        let east_heights = decode_u16_le(&east, 25).unwrap();
        for row in 0..5 {
            assert_eq!(
                heights[row * 5 + 4],
                east_heights[row * 5],
                "shared edge row {row}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
