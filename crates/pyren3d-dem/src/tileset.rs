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

    /// Column order through the tiling chain: a synthetic geographic GeoTIFF whose height
    /// grows to the east and to the south. In the written tiles, and in the
    /// meshes built from them, the eastern posts must be the higher ones and
    /// row 0 must be the northern edge. Guards against an east-west mirror in
    /// the tile data (the reported mirror came from the camera, not here).
    #[test]
    fn geotiff_columns_run_west_to_east_in_tiles_and_meshes() {
        use pyren3d_terrain::build_mesh;
        use tiff::encoder::colortype::GrayI16;

        let (width, height) = (400u32, 300u32);
        let (west, north) = (0.40f64, 42.80f64);
        let (sx, sy) = (0.001f64, 0.001f64);
        let value = |col: u32, row: u32| 1_000 + col as i16 * 3 + row as i16;
        let mut data = Vec::new();
        for row in 0..height {
            for col in 0..width {
                data.push(value(col, row));
            }
        }
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut encoder = tiff::encoder::TiffEncoder::new(&mut buffer).unwrap();
            let mut image = encoder.new_image::<GrayI16>(width, height).unwrap();
            image
                .encoder()
                .write_tag(tiff::tags::Tag::ModelPixelScaleTag, &[sx, sy, 0.0][..])
                .unwrap();
            image
                .encoder()
                .write_tag(
                    tiff::tags::Tag::ModelTiepointTag,
                    &[0.0, 0.0, 0.0, west, north, 0.0][..],
                )
                .unwrap();
            image.write_data(&data).unwrap();
        }
        let dem = crate::read_dem(std::io::Cursor::new(buffer.into_inner())).unwrap();

        let bounds = Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        };
        let dir = std::env::temp_dir().join(format!("pyren3d-columns-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let index = write_tileset(&dem, bounds, "test", 64, Some(2), 30.0, &dir).unwrap();
        let layout = index.layout();
        let n = layout.samples();

        let mut checked = 0;
        for id in layout.all_tiles() {
            let path = dir
                .join(id.level.to_string())
                .join(id.x.to_string())
                .join(format!("{}.u16", id.y));
            let heights = decode_u16_le(&fs::read(path).unwrap(), (n * n) as usize).unwrap();
            let mesh = build_mesh(&layout, id, &heights).unwrap();
            for row in 0..n {
                for col in 1..n {
                    let west_post = mesh.vertices[(row * n + col - 1) as usize].position;
                    let east_post = mesh.vertices[(row * n + col) as usize].position;
                    assert!(
                        east_post[0] > west_post[0],
                        "column {col} is not east of {}",
                        col - 1
                    );
                    assert!(
                        east_post[1] > west_post[1],
                        "{id}: height falls to the east at row {row}, col {col}"
                    );
                    checked += 1;
                }
            }
            for col in 0..n {
                let north_post = mesh.vertices[col as usize].position;
                let south_post = mesh.vertices[((n - 1) * n + col) as usize].position;
                assert!(
                    north_post[2] > south_post[2],
                    "row 0 is not the northern edge"
                );
                assert!(
                    south_post[1] > north_post[1],
                    "{id}: height falls to the south at col {col}"
                );
            }
            // Each mesh post sits where the source raster puts that lon/lat.
            for (col, row) in [(0, 0), (n - 1, 0), (0, n - 1), (n / 2, n / 3)] {
                let (x, y) = layout.sample_world(id, col, row);
                let (lon, lat) = layout.projection.to_wgs84(x, y);
                let source = dem.sample_bilinear(lon, lat).unwrap();
                let post = mesh.vertices[(row * n + col) as usize];
                assert!((post.position[0] as f64 - x).abs() < 0.5);
                assert!((post.position[2] as f64 - y).abs() < 0.5);
                assert!(
                    (post.position[1] - source).abs() < 0.2,
                    "{id}: {} vs {source}",
                    post.position[1]
                );
            }
        }
        assert!(checked > 1_000);
        let _ = fs::remove_dir_all(&dir);
    }
}
