//! Project a local-frame point into CSS pixels with the same matrix the GPU uses.
//!
//! `Mat4::perspective_rh` in glam 0.30 is the wgpu depth range, z in `[0, 1]`.
//! The drawing buffer may be larger than the CSS box; labels are positioned in
//! CSS pixels, so NDC is mapped with the canvas client size.

use glam::{Mat4, Vec3, Vec4};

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

    fn view_proj(eye: Vec3, heading_deg: f32, pitch_deg: f32) -> Mat4 {
        let heading = heading_deg.to_radians();
        let pitch = pitch_deg.to_radians();
        let forward = Vec3::new(
            heading.sin() * pitch.cos(),
            pitch.sin(),
            heading.cos() * pitch.cos(),
        );
        let view = Mat4::look_at_rh(eye, eye + forward, Vec3::Y);
        let proj = Mat4::perspective_rh(55.0_f32.to_radians(), 1.0, 1.0, 10_000.0);
        proj * view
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
}
