//! Ridge occlusion by walking a ray on the heightfield.
//!
//! WebGL2 has no reliable, cheap depth readback, so the CPU marches from the
//! camera to the anchor (lifted 15 m, so a summit the DEM has rounded off is
//! not hidden by its own post). Steps are 20 m — a fixed budget of 48 steps
//! would skip a 30 m ridge on a long ray. The first and last slices of the
//! segment are ignored so the camera's own ground and the summit cell do not
//! count as a blocking crest.

use glam::Vec3;

use crate::geo::LocalFrame;
use crate::heightmap::HeightGrid;

pub fn occluded_by_ridge(
    grid: &HeightGrid,
    frame: &LocalFrame,
    camera_enu: Vec3,
    summit_lon: f64,
    summit_lat: f64,
    anchor_m: f32,
) -> bool {
    let target_xz = frame.enu(summit_lon, summit_lat, 0.0);
    let target = Vec3::new(target_xz.x as f32, anchor_m + 15.0, target_xz.z as f32);
    let dist = camera_enu.distance(target);
    if dist < 40.0 {
        return false;
    }
    let step = 20.0_f32;
    let n = ((dist / step).ceil() as i32).clamp(8, 4000);
    for i in 1..n {
        let t = i as f32 / n as f32;
        if !(0.06..0.90).contains(&t) {
            continue;
        }
        let p = camera_enu.lerp(target, t);
        let prev = camera_enu.lerp(target, (t - 0.5 / n as f32).max(0.0));
        let ground = ground(grid, frame, p).max(ground(grid, frame, prev));
        if p.y < ground {
            return true;
        }
    }
    false
}

fn ground(grid: &HeightGrid, frame: &LocalFrame, p: Vec3) -> f32 {
    let (lon, lat) = frame.lonlat(f64::from(p.x), f64::from(p.z));
    grid.sample_lonlat(lon, lat).unwrap_or(-1.0e6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::LocalFrame;
    use crate::heightmap::HeightGrid;

    fn ridge() -> (HeightGrid, LocalFrame) {
        let frame = LocalFrame {
            origin_lon: 0.0,
            origin_lat: 42.64,
        };
        let spacing = 10.0;
        let dlon = (spacing / (6_378_137.0 * frame.origin_lat.to_radians().cos())).to_degrees();
        let dlat = (spacing / 6_378_137.0).to_degrees();
        let width = 120u32;
        let height = 6u32;
        let mut samples = vec![1000.0_f32; (width * height) as usize];
        for row in 0..height {
            for col in 58..63 {
                samples[(row * width + col) as usize] = 2800.0;
            }
        }
        let grid =
            HeightGrid::from_samples(0.0, frame.origin_lat, dlon, dlat, width, height, samples)
                .unwrap();
        (grid, frame)
    }

    fn column_enu(grid: &HeightGrid, frame: &LocalFrame, col: u32, height_m: f32) -> Vec3 {
        let lon = grid.lon0 + f64::from(col) * grid.dlon;
        let lat = grid.lat0;
        let p = frame.enu(lon, lat, f64::from(height_m));
        Vec3::new(p.x as f32, height_m, p.z as f32)
    }

    #[test]
    fn a_ridge_between_the_camera_and_the_summit_hides_it() {
        let (grid, frame) = ridge();
        let camera = column_enu(&grid, &frame, 10, 1500.0);
        let lon = grid.lon0 + 100.0 * grid.dlon;
        let anchor = grid.anchor_m(lon, grid.lat0).unwrap();
        assert!(
            occluded_by_ridge(&grid, &frame, camera, lon, grid.lat0, anchor),
            "the ray crosses a 2800 m ridge"
        );
    }

    #[test]
    fn a_clear_line_of_sight_is_not_occluded() {
        let (grid, frame) = ridge();
        let camera = column_enu(&grid, &frame, 10, 6500.0);
        let lon = grid.lon0 + 100.0 * grid.dlon;
        let anchor = grid.anchor_m(lon, grid.lat0).unwrap();
        assert!(
            !occluded_by_ridge(&grid, &frame, camera, lon, grid.lat0, anchor),
            "from above the crest the summit stays visible"
        );
    }

    #[test]
    fn maladeta_dem_hides_vallibierna_from_the_valley_and_keeps_aneto() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/terrain/dem.pyr");
        let grid = HeightGrid::read_pyr_path(std::path::Path::new(path)).expect("dem.pyr");
        let frame = LocalFrame::MALADETA;
        // The GLO-30 post on the Aneto is about 3363 m, not the official 3404 m.
        let aneto = (0.65665, 42.63115);
        let anchor = grid.anchor_m(aneto.0, aneto.1).unwrap();
        assert!(
            (3360.0..3380.0).contains(&anchor),
            "anchor should sit on the rounded DEM, got {anchor}"
        );
        assert!(anchor < 3404.0 - 20.0);

        let maladeta_anchor = grid.anchor_m(0.64028, 42.64643).unwrap();
        let vall_anchor = grid.anchor_m(0.65309, 42.59404).unwrap();

        let north = frame.enu(0.66, 42.70, 3000.0);
        let north = Vec3::new(north.x as f32, 3000.0, north.z as f32);
        assert!(
            !occluded_by_ridge(&grid, &frame, north, aneto.0, aneto.1, anchor),
            "Aneto is in front from the north"
        );
        assert!(
            occluded_by_ridge(&grid, &frame, north, 0.65309, 42.59404, vall_anchor),
            "Vallibierna sits behind the Aneto crest"
        );

        let south = frame.enu(0.660, 42.600, 3200.0);
        let south = Vec3::new(south.x as f32, 3200.0, south.z as f32);
        assert!(!occluded_by_ridge(
            &grid, &frame, south, aneto.0, aneto.1, anchor
        ));
        assert!(
            occluded_by_ridge(&grid, &frame, south, 0.64028, 42.64643, maladeta_anchor),
            "from the south the Maladeta is behind the crest"
        );
    }

    #[test]
    fn the_summit_post_itself_does_not_hide_the_label() {
        let frame = LocalFrame {
            origin_lon: 0.0,
            origin_lat: 42.64,
        };
        let dlon = (20.0 / (6_378_137.0 * frame.origin_lat.to_radians().cos())).to_degrees();
        let dlat = (20.0_f64 / 6_378_137.0).to_degrees();
        let grid =
            HeightGrid::from_samples(0.0, frame.origin_lat, dlon, dlat, 40, 4, vec![1000.0; 160])
                .unwrap();
        let camera = column_enu(&grid, &frame, 5, 1400.0);
        let lon = grid.lon0 + 30.0 * grid.dlon;
        let anchor = grid.anchor_m(lon, grid.lat0).unwrap();
        assert!(!occluded_by_ridge(
            &grid, &frame, camera, lon, grid.lat0, anchor
        ));
    }
}
