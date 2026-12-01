//! Camera projection shared by the label layout tests and the viewer.
//!
//! The matrix is the WebGPU right-handed perspective (clip z in 0..1), which is
//! what wgpu writes into the vertex shader.

use glam::{Mat4, Vec2, Vec3, Vec4};

#[derive(Clone, Copy, Debug)]
pub struct CameraPose {
    pub lon: f64,
    pub lat: f64,
    pub height_m: f64,
    pub heading_deg: f32,
    pub pitch_deg: f32,
    pub fov_y_deg: f32,
}

/// Opening frame from the visual spec: north of the Besurta, looking south
/// toward the Aneto.
pub fn opening_view() -> CameraPose {
    CameraPose {
        lon: 0.660,
        lat: 42.712,
        height_m: 4100.0,
        heading_deg: 185.0,
        pitch_deg: -10.0,
        fov_y_deg: 55.0,
    }
}

pub struct OpeningView;

impl OpeningView {
    pub fn pose() -> CameraPose {
        opening_view()
    }
}

pub fn perspective_wgpu(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let r = far / (near - far);
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, -1.0),
        Vec4::new(0.0, 0.0, r * near, 0.0),
    )
}

/// Project a world point to CSS pixels (origin top-left). `None` when the
/// point is behind the camera.
pub fn project_to_screen(view_proj: Mat4, world: Vec3, viewport: Vec2) -> Option<Vec2> {
    let clip = view_proj * world.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    Some(Vec2::new(
        (ndc.x + 1.0) * 0.5 * viewport.x,
        (1.0 - (ndc.y + 1.0) * 0.5) * viewport.y,
    ))
}

pub fn view_matrix(eye: Vec3, heading_deg: f32, pitch_deg: f32) -> Mat4 {
    let heading = heading_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let forward = Vec3::new(
        heading.sin() * pitch.cos(),
        pitch.sin(),
        heading.cos() * pitch.cos(),
    );
    Mat4::look_at_rh(eye, eye + forward, Vec3::Y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_straight_ahead_lands_on_the_centre() {
        let eye = Vec3::new(0.0, 0.0, 20.0);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let proj = perspective_wgpu(60_f32.to_radians(), 1.0, 0.1, 100.0);
        let p = project_to_screen(proj * view, Vec3::ZERO, Vec2::new(400.0, 400.0)).unwrap();
        assert!((p.x - 200.0).abs() < 0.5, "{p:?}");
        assert!((p.y - 200.0).abs() < 0.5, "{p:?}");
    }

    #[test]
    fn the_opening_view_frames_aneto_and_maladeta() {
        use crate::geo::LocalFrame;
        let frame = LocalFrame::MALADETA;
        let pose = opening_view();
        let eye_d = frame.enu(pose.lon, pose.lat, pose.height_m);
        let eye = Vec3::new(eye_d.x as f32, eye_d.y as f32, eye_d.z as f32);
        let vp = perspective_wgpu(pose.fov_y_deg.to_radians(), 16.0 / 9.0, 5.0, 80_000.0)
            * view_matrix(eye, pose.heading_deg, pose.pitch_deg);
        for (lon, lat, h, name) in [
            (0.65665, 42.63115, 3369.0, "Aneto"),
            (0.64028, 42.64643, 3290.0, "Maladeta"),
        ] {
            let p = frame.enu(lon, lat, h);
            let screen = project_to_screen(
                vp,
                Vec3::new(p.x as f32, p.y as f32, p.z as f32),
                Vec2::new(960.0, 540.0),
            )
            .unwrap_or_else(|| panic!("{name} is behind the camera"));
            assert!(
                (40.0..920.0).contains(&screen.x) && (30.0..510.0).contains(&screen.y),
                "{name} at {screen:?}"
            );
        }
    }

    #[test]
    fn a_point_behind_the_camera_is_not_projected() {
        let eye = Vec3::new(0.0, 0.0, 0.0);
        let view = Mat4::look_at_rh(eye, Vec3::new(0.0, 0.0, -1.0), Vec3::Y);
        let proj = perspective_wgpu(60_f32.to_radians(), 1.0, 0.1, 100.0);
        assert!(project_to_screen(
            proj * view,
            Vec3::new(0.0, 0.0, 5.0),
            Vec2::new(100.0, 100.0)
        )
        .is_none());
    }
}
