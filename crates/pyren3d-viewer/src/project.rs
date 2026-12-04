//! Project a local-frame point into CSS pixels with the same matrix the GPU uses.
//!
//! The drawing uses a left-handed view and projection (`look_to_lh`, i.e. `look_at_lh`,
//! `perspective_lh`, wgpu depth range z in `[0, 1]`). The local frame is
//! (X east, Y up, Z north). A right-handed `look_at` puts the camera's right
//! at `forward × up`, which is west when looking north: the world came out
//! mirrored east-west (reported at Port de Vénasque). The left-handed
//! `look_at` puts it at `up × forward`, east when looking north. View and
//! projection must both be left-handed: mixing them reverses the depth range
//! and turns the camera around.
//! The drawing buffer may be larger than the CSS box; labels are positioned in
//! CSS pixels, so NDC is mapped with the canvas client size.

use glam::{Mat4, Vec3, Vec4};

/// Forward direction for a compass heading (0° north, 90° east) and a pitch.
pub fn camera_forward(heading_deg: f32, pitch_deg: f32) -> Vec3 {
    let heading = heading_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    Vec3::new(
        heading.sin() * pitch.cos(),
        pitch.sin(),
        heading.cos() * pitch.cos(),
    )
}

/// View-projection of the viewer camera, shared by the GPU, the labels, the
/// track and photo overlays, and click-to-terrain picking (through its
/// inverse). Left-handed so that east is on the right when looking north.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn camera_view_proj(
    position: Vec3,
    heading_deg: f32,
    pitch_deg: f32,
    fov_y_deg: f32,
    aspect: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    let forward = camera_forward(heading_deg, pitch_deg);
    // `look_to_lh` is `look_at_lh(position, position + forward, up)` without
    // forming `position + forward` in f32: ~8 km from the origin that sum
    // rounds the view direction by ~5e-4 rad (half a pixel), enough to make
    // a grabbed point slide under the cursor in Map mode (US-16).
    let view = Mat4::look_to_lh(position, forward, Vec3::Y);
    let proj = Mat4::perspective_lh(fov_y_deg.to_radians(), aspect, near, far);
    proj * view
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn project_css(view_proj: Mat4, world: Vec3, css_w: f32, css_h: f32) -> Option<(f32, f32)> {
    let clip = view_proj * Vec4::new(world.x, world.y, world.z, 1.0);
    if clip.w <= 1.0e-5 {
        return None;
    }
    let ndc_x = clip.x / clip.w;
    let ndc_y = clip.y / clip.w;
    let ndc_z = clip.z / clip.w;
    if !(0.0..=1.0).contains(&ndc_z) || !ndc_x.is_finite() || !ndc_y.is_finite() {
        return None;
    }
    Some((
        (ndc_x + 1.0) * 0.5 * css_w,
        (1.0 - (ndc_y + 1.0) * 0.5) * css_h,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSS: (f32, f32) = (1440.0, 900.0);

    fn view_proj(eye: Vec3, heading_deg: f32, pitch_deg: f32) -> Mat4 {
        camera_view_proj(
            eye,
            heading_deg,
            pitch_deg,
            55.0,
            CSS.0 / CSS.1,
            1.0,
            80_000.0,
        )
    }

    fn screen(vp: Mat4, world: Vec3) -> (f32, f32) {
        project_css(vp, world, CSS.0, CSS.1).expect("the point is in front of the camera")
    }

    /// Maladeta local frame (X east, Y up, Z north), origin at the centre of
    /// the tileset box, with the scales written in `tiles/index.json`
    /// (`LocalProjection::local_equirectangular(0.615, 42.64)`).
    fn world(lon: f64, lat: f64, height_m: f32) -> Vec3 {
        const METERS_PER_DEG_LON: f64 = 82_015.391_838_451_83;
        const METERS_PER_DEG_LAT: f64 = 111_085.725_887_996_22;
        Vec3::new(
            ((lon - 0.615) * METERS_PER_DEG_LON) as f32,
            height_m,
            ((lat - 42.64) * METERS_PER_DEG_LAT) as f32,
        )
    }

    const VENASQUE: (f64, f64, f32) = (0.6355, 42.7045, 2_448.0);
    const ANETO: (f64, f64, f32) = (0.656_651, 42.631_146, 3_404.0);
    const MINE: (f64, f64, f32) = (0.647_773, 42.694_068, 2_704.0);
    const SAUVEGARDE: (f64, f64, f32) = (0.630_909, 42.694_965, 2_736.0);

    fn venasque_eye() -> Vec3 {
        let eye = world(VENASQUE.0, VENASQUE.1, VENASQUE.2);
        eye + Vec3::Y * 1.7
    }

    #[test]
    fn a_point_due_north_lands_on_the_centre_of_the_css_box() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        let vp = view_proj(eye, 0.0, 0.0);
        let point = project_css(vp, Vec3::new(0.0, 100.0, 500.0), 800.0, 800.0)
            .expect("the point is in front of the camera");
        assert!(
            (point.0 - 400.0).abs() < 2.0 && (point.1 - 400.0).abs() < 2.0,
            "expected the centre, got {point:?}"
        );
    }

    #[test]
    fn a_point_behind_the_camera_is_not_labelled() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        let vp = view_proj(eye, 0.0, 0.0);
        assert!(project_css(vp, Vec3::new(0.0, 100.0, -500.0), 800.0, 800.0).is_none());
    }

    /// Looking north, east is on the right; looking south, east is on the left.
    #[test]
    fn east_is_on_the_right_looking_north_and_on_the_left_looking_south() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        let centre = CSS.0 * 0.5;
        let north_view = view_proj(eye, 0.0, 0.0);
        let east_ahead = Vec3::new(1_000.0, 100.0, 2_000.0);
        let west_ahead = Vec3::new(-1_000.0, 100.0, 2_000.0);
        assert!(screen(north_view, east_ahead).0 > centre);
        assert!(screen(north_view, west_ahead).0 < centre);

        let south_view = view_proj(eye, 180.0, 0.0);
        let east_ahead = Vec3::new(1_000.0, 100.0, -2_000.0);
        let west_ahead = Vec3::new(-1_000.0, 100.0, -2_000.0);
        assert!(screen(south_view, east_ahead).0 < centre);
        assert!(screen(south_view, west_ahead).0 > centre);
    }

    /// Up stays up: a higher point is higher on the screen.
    #[test]
    fn up_stays_up() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        let vp = view_proj(eye, 0.0, 0.0);
        let high = screen(vp, Vec3::new(0.0, 300.0, 2_000.0));
        let low = screen(vp, Vec3::new(0.0, 0.0, 2_000.0));
        assert!(high.1 < low.1, "high {high:?} low {low:?}");
    }

    /// wgpu depth: 0 at the near plane, 1 at the far plane, growing away.
    #[test]
    fn depth_runs_from_near_zero_to_far_one() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        for heading in [0.0, 90.0, 180.0, 270.0] {
            let vp = camera_view_proj(eye, heading, 0.0, 55.0, 1.0, 2.0, 50_000.0);
            let forward = camera_forward(heading, 0.0);
            let depth = |d: f32| {
                let clip = vp * (eye + forward * d).extend(1.0);
                clip.z / clip.w
            };
            assert!(depth(2.0).abs() < 1e-4, "near {}", depth(2.0));
            assert!(
                (depth(50_000.0) - 1.0).abs() < 1e-4,
                "far {}",
                depth(50_000.0)
            );
            assert!(depth(100.0) < depth(5_000.0));
        }
    }

    /// Aneto (42.6311 N, 0.6567 E) is east-south-east of Port de Vénasque
    /// (42.7045 N, 0.6355 E) in the world frame.
    #[test]
    fn aneto_is_east_south_east_of_port_de_venasque_in_world_space() {
        let venasque = world(VENASQUE.0, VENASQUE.1, VENASQUE.2);
        let aneto = world(ANETO.0, ANETO.1, ANETO.2);
        let east = aneto.x - venasque.x;
        let north = aneto.z - venasque.z;
        assert!(east > 1_500.0, "east {east}");
        assert!(north < -7_000.0, "north {north}");
        let bearing = east.atan2(north).to_degrees().rem_euclid(360.0);
        assert!((bearing - 168.0).abs() < 1.0, "bearing {bearing}");
    }

    /// On the ground at Port de Vénasque, looking south: Aneto and Pic de la
    /// Mine (south-east) on the left, Pic de Sauvegarde (south-west) on the
    /// right, as Antoine sees them on the spot.
    #[test]
    fn from_venasque_looking_south_aneto_and_mine_are_left_sauvegarde_right() {
        let vp = view_proj(venasque_eye(), 180.0, -4.0);
        let centre = CSS.0 * 0.5;
        let aneto = screen(vp, world(ANETO.0, ANETO.1, ANETO.2));
        let mine = screen(vp, world(MINE.0, MINE.1, MINE.2));
        let sauvegarde = screen(vp, world(SAUVEGARDE.0, SAUVEGARDE.1, SAUVEGARDE.2));
        assert!(aneto.0 < centre, "Aneto {aneto:?}");
        assert!(mine.0 < centre, "Mine {mine:?}");
        assert!(sauvegarde.0 > centre, "Sauvegarde {sauvegarde:?}");
    }

    /// Strafe right (D) moves toward screen right, in flight and on foot.
    #[test]
    fn strafing_right_moves_toward_screen_right() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        for heading in [0.0_f32, 75.0, 180.0, 250.0] {
            let vp = view_proj(eye, heading, 0.0);
            let h = heading.to_radians();
            // Flight and ground both use right = (cos h, 0, −sin h).
            let right = Vec3::new(h.cos(), 0.0, -h.sin());
            let forward = camera_forward(heading, 0.0);
            let ahead = eye + forward * 3_000.0;
            let strafe = screen(vp, ahead + right * 500.0);
            assert!(strafe.0 > CSS.0 * 0.5, "heading {heading}: {strafe:?}");
        }
    }

    /// Turning the heading clockwise (mouse right) swings the view toward
    /// what was on screen right: that point moves toward the centre from the
    /// right, never jumps to the left.
    #[test]
    fn increasing_the_heading_turns_toward_screen_right() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        let target = eye + camera_forward(20.0, 0.0) * 3_000.0;
        let before = screen(view_proj(eye, 0.0, 0.0), target).0;
        let after = screen(view_proj(eye, 10.0, 0.0), target).0;
        assert!(before > CSS.0 * 0.5);
        assert!(after < before, "before {before} after {after}");
    }

    /// US-16: the map camera in `pyren3d_terrain::map_camera` solves its
    /// gestures with closed forms of this projection. They must agree with
    /// the GPU matrix (and with `screen_ray` on its inverse), or the grabbed
    /// point would slide under the cursor.
    #[test]
    fn map_camera_closed_forms_match_the_gpu_matrix() {
        use pyren3d_terrain::{project, ray_through, screen_ray, Lens, MapPose};
        let lens = Lens {
            fov_y_deg: 55.0,
            width: f64::from(CSS.0),
            height: f64::from(CSS.1),
        };
        let eye = Vec3::new(3_200.0, 4_100.0, 7_900.0);
        for (heading, pitch) in [
            (185.0_f32, -10.0_f32),
            (0.0, -45.0),
            (250.0, -80.0),
            (75.0, -3.0),
        ] {
            let vp = view_proj(eye, heading, pitch);
            let inverse = vp.inverse().to_cols_array_2d();
            let pose = MapPose {
                eye: [f64::from(eye.x), f64::from(eye.y), f64::from(eye.z)],
                heading_deg: f64::from(heading),
                pitch_deg: f64::from(pitch),
            };
            for (x, y) in [
                (720.0, 450.0),
                (100.0, 80.0),
                (1_300.0, 860.0),
                (400.0, 700.0),
            ] {
                let (_, gpu) =
                    screen_ray(&inverse, pose.eye, x, y, f64::from(CSS.0), f64::from(CSS.1))
                        .expect("ray");
                let closed = ray_through(pose.heading_deg, pose.pitch_deg, &lens, x, y);
                let gap = (0..3)
                    .map(|i| (gpu[i] - closed[i]).abs())
                    .fold(0.0, f64::max);
                assert!(
                    gap < 1e-3,
                    "heading {heading} pitch {pitch} ({x}, {y}): {gap}"
                );
                let world = [
                    pose.eye[0] + closed[0] * 2_500.0,
                    pose.eye[1] + closed[1] * 2_500.0,
                    pose.eye[2] + closed[2] * 2_500.0,
                ];
                let (gx, gy) = screen(
                    vp,
                    Vec3::new(world[0] as f32, world[1] as f32, world[2] as f32),
                );
                let (cx, cy) = project(&pose, &lens, world).expect("in front");
                assert!(
                    (f64::from(gx) - cx).abs() < 0.05 && (f64::from(gy) - cy).abs() < 0.05,
                    "heading {heading} pitch {pitch}: gpu ({gx}, {gy}) closed ({cx}, {cy})"
                );
            }
        }
    }
}
