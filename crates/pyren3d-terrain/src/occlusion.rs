//! Ridge occlusion and summit anchoring on the u16 quadtree.
//!
//! WebGL2 has no reliable, cheap depth readback, so the CPU marches from the
//! camera to the anchor (lifted 15 m, so a summit the DEM has rounded off is
//! not hidden by its own post). Steps are 20 m. The first and last slices of
//! the segment are ignored so the camera's own ground and the summit cell do
//! not count as a blocking crest. A missing sample does not occlude.

/// Highest sample within 45 m of `(east, north)`, plus 4 m.
///
/// `sample` takes local metres (X east, Y north) and returns orthometric
/// metres, or `None` where the heightfield has no data.
pub fn anchor_metres(
    east: f64,
    north: f64,
    sample: impl Fn(f64, f64) -> Option<f32> + Copy,
) -> Option<f32> {
    const RADIUS: f64 = 45.0;
    const STEP: f64 = 15.0;
    let mut best: Option<f32> = None;
    let mut dy = -RADIUS;
    while dy <= RADIUS + 1e-6 {
        let mut dx = -RADIUS;
        while dx <= RADIUS + 1e-6 {
            if dx * dx + dy * dy <= RADIUS * RADIUS + 1e-6 {
                if let Some(height) = sample(east + dx, north + dy) {
                    best = Some(best.map_or(height, |so_far| so_far.max(height)));
                }
            }
            dx += STEP;
        }
        dy += STEP;
    }
    best.map(|height| height + 4.0)
}

/// Leading part of the ray that is ignored, metres.
const NEAR_SKIP_M: f32 = 25.0;

/// `camera` is X east, Y up, Z north. The summit is in the same local frame.
/// `anchor_m` is the label height, not the official altitude.
pub fn occluded_by_ridge(
    camera: [f32; 3],
    summit_east: f64,
    summit_north: f64,
    anchor_m: f32,
    sample: impl Fn(f64, f64) -> Option<f32> + Copy,
) -> bool {
    let target = [summit_east as f32, anchor_m + 15.0, summit_north as f32];
    let dx = target[0] - camera[0];
    let dy = target[1] - camera[1];
    let dz = target[2] - camera[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist < 40.0 {
        return false;
    }
    let step = 20.0_f32;
    let n = ((dist / step).ceil() as i32).clamp(8, 4000);
    for i in 1..n {
        let t = i as f32 / n as f32;
        // Skip the camera's own ground by distance, not by fraction: 6 % of a
        // 10 km ray is 600 m, which let hillsides in front of a walker through.
        if t * dist < NEAR_SKIP_M || t >= 0.90 {
            continue;
        }
        let point = lerp3(camera, target, t);
        let prev = lerp3(camera, target, (t - 0.5 / n as f32).max(0.0));
        let ground = ground_at(sample, point).max(ground_at(sample, prev));
        if point[1] < ground {
            return true;
        }
    }
    false
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn ground_at(sample: impl Fn(f64, f64) -> Option<f32>, point: [f32; 3]) -> f32 {
    sample(f64::from(point[0]), f64::from(point[2])).unwrap_or(-1.0e6)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::encoding::meters_to_u16;
    use crate::quadtree::{QuadtreeLayout, TileId};
    use crate::tileindex::{TileIndex, Wgs84Bounds};
    use crate::ENCODING_U16_DECIMETERS;

    fn ridge(x: f64, y: f64) -> Option<f32> {
        if (500.0..560.0).contains(&x) && y.abs() < 400.0 {
            Some(2800.0)
        } else {
            Some(1000.0)
        }
    }

    #[test]
    fn a_ridge_between_the_camera_and_the_summit_hides_it() {
        let anchor = anchor_metres(1000.0, 0.0, ridge).unwrap();
        let camera = [100.0, 1500.0, 0.0];
        assert!(
            occluded_by_ridge(camera, 1000.0, 0.0, anchor, ridge),
            "the ray crosses a 2800 m ridge"
        );
    }

    #[test]
    fn a_hill_just_in_front_of_a_walker_hides_a_distant_summit() {
        let hill = |x: f64, y: f64| {
            if (150.0..260.0).contains(&x) && y.abs() < 400.0 {
                Some(1100.0)
            } else {
                Some(1000.0)
            }
        };
        let anchor = anchor_metres(20_000.0, 0.0, hill).unwrap();
        let eye = [0.0, 1001.7, 0.0];
        assert!(occluded_by_ridge(eye, 20_000.0, 0.0, anchor, hill));
    }

    #[test]
    fn a_clear_line_of_sight_is_not_occluded() {
        let anchor = anchor_metres(1000.0, 0.0, ridge).unwrap();
        let camera = [100.0, 6500.0, 0.0];
        assert!(
            !occluded_by_ridge(camera, 1000.0, 0.0, anchor, ridge),
            "from above the crest the summit stays visible"
        );
    }

    #[test]
    fn the_summit_post_itself_does_not_hide_the_label() {
        let flat = |_: f64, _: f64| Some(1000.0);
        let anchor = anchor_metres(600.0, 0.0, flat).unwrap();
        assert!((anchor - 1004.0).abs() < 0.05, "anchor {anchor}");
        let camera = [0.0, 1400.0, 0.0];
        assert!(!occluded_by_ridge(camera, 600.0, 0.0, anchor, flat));
    }

    #[test]
    fn anchor_uses_the_highest_sample_within_45_m() {
        let sample = |x: f64, y: f64| {
            if (x - 10.0).hypot(y) < 8.0 {
                Some(3364.9)
            } else {
                Some(3300.0)
            }
        };
        let anchor = anchor_metres(0.0, 0.0, sample).unwrap();
        assert!(
            (anchor - 3368.9).abs() < 0.2,
            "max within 45 m plus 4 m, got {anchor}"
        );
    }

    #[test]
    fn the_quadtree_sampler_hides_a_summit_behind_a_ridge() {
        let bounds = Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        };
        let layout = QuadtreeLayout::for_bounds(bounds, 8, Some(0), 30.0).unwrap();
        let n = layout.samples();
        let mut heights = vec![meters_to_u16(1000.0); (n * n) as usize];
        let mid = n / 2;
        for row in 0..n {
            for col in mid.saturating_sub(1)..=mid {
                heights[(row * n + col) as usize] = meters_to_u16(2800.0);
            }
        }
        let id = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        let mut tiles = HashMap::new();
        tiles.insert(id, heights);
        let sample = |x: f64, y: f64| layout.sample_elevation(&tiles, x, y);
        let (origin_x, origin_y) = layout.tile_origin(id);
        let size = layout.tile_size(0);
        let north = origin_y + size * 0.5;
        let summit_x = origin_x + size * 0.8;
        let anchor = anchor_metres(summit_x, north, sample).unwrap();
        let camera = [(origin_x + size * 0.2) as f32, 1500.0, north as f32];
        assert!(occluded_by_ridge(camera, summit_x, north, anchor, sample));
        let high = [(origin_x + size * 0.2) as f32, 6500.0, north as f32];
        assert!(!occluded_by_ridge(high, summit_x, north, anchor, sample));
    }

    /// Runs when `pyren3d-dem tile` has written `data/tiles/maladeta`. CI does
    /// not download GLO-30, so the assertions are skipped when the tree is absent.
    #[test]
    fn maladeta_tiles_occlude_vallibierna_and_keep_aneto() {
        let dir = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/tiles/maladeta"
        ));
        let Some((layout, tiles)) = load_maladeta(dir) else {
            eprintln!(
                "skipping Maladeta tile occlusion: {} is produced by `pyren3d-dem tile` and is gitignored",
                dir.display()
            );
            return;
        };
        let sample = |x: f64, y: f64| layout.sample_elevation(&tiles, x, y);
        let aneto = (0.65665_f64, 42.63115_f64);
        let (aneto_x, aneto_z) = layout.projection.to_local(aneto.0, aneto.1);
        let aneto_anchor = anchor_metres(aneto_x, aneto_z, sample).unwrap();
        assert!(
            (3360.0..3380.0).contains(&aneto_anchor),
            "anchor should sit on the rounded DEM, got {aneto_anchor}"
        );
        assert!(aneto_anchor < 3404.0 - 20.0);

        let (mal_x, mal_z) = layout.projection.to_local(0.64028, 42.64643);
        let mal_anchor = anchor_metres(mal_x, mal_z, sample).unwrap();
        let (vall_x, vall_z) = layout.projection.to_local(0.65309, 42.59404);
        let vall_anchor = anchor_metres(vall_x, vall_z, sample).unwrap();

        let (nx, nz) = layout.projection.to_local(0.66, 42.70);
        let north = [nx as f32, 3000.0, nz as f32];
        assert!(
            !occluded_by_ridge(north, aneto_x, aneto_z, aneto_anchor, sample),
            "Aneto is in front from the north"
        );
        assert!(
            occluded_by_ridge(north, vall_x, vall_z, vall_anchor, sample),
            "Vallibierna sits behind the Aneto crest"
        );

        let (sx, sz) = layout.projection.to_local(0.660, 42.600);
        let south = [sx as f32, 3200.0, sz as f32];
        assert!(!occluded_by_ridge(
            south,
            aneto_x,
            aneto_z,
            aneto_anchor,
            sample
        ));
        assert!(
            occluded_by_ridge(south, mal_x, mal_z, mal_anchor, sample),
            "from the south the Maladeta is behind the crest"
        );
    }

    fn load_maladeta(dir: &std::path::Path) -> Option<(QuadtreeLayout, HashMap<TileId, Vec<u16>>)> {
        let text = std::fs::read_to_string(dir.join("index.json")).ok()?;
        let index: TileIndex = serde_json::from_str(&text).ok()?;
        if index.encoding != ENCODING_U16_DECIMETERS {
            return None;
        }
        let layout = index.layout();
        let count = (layout.samples() * layout.samples()) as usize;
        let mut tiles = HashMap::new();
        for id in layout.all_tiles() {
            let path = dir.join(format!("{}/{}/{}.u16", id.level, id.x, id.y));
            let bytes = std::fs::read(path).ok()?;
            let decoded = crate::decode_u16_le(&bytes, count).ok()?;
            tiles.insert(id, decoded);
        }
        Some((layout, tiles))
    }
}
