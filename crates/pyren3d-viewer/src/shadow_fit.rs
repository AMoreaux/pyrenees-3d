//! Light projection of the sun's shadow map (US-18), kept free of the GPU so
//! it is tested natively.
//!
//! Same handedness as the camera (`project.rs`): a left-handed view looking
//! from the sun (`look_to_lh`) and a left-handed orthographic projection
//! (`orthographic_lh`, depth in `[0, 1]`). The box is fitted to the bounds of
//! the drawn terrain tiles, so it only changes with the sun or the tiles.

use glam::{Mat4, Vec3};

/// A fitted light: matrix, world size of one shadow texel and NDC depth per
/// metre along the light.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub struct LightFit {
    pub view_proj: Mat4,
    pub texel_m: f32,
    pub depth_per_m: f32,
}

/// Orthographic light toward `-sun` (unit vector toward the sun) covering the
/// axis-aligned box `lo..hi`, drawn into a `size`² map.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn fit_light(sun: Vec3, lo: Vec3, hi: Vec3, size: u32) -> LightFit {
    let sun = sun.normalize_or(Vec3::Y);
    let center = (lo + hi) * 0.5;
    let radius = ((hi - lo).length() * 0.5).max(1.0);
    let up = if sun.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let eye = center + sun * (radius + 100.0);
    let view = Mat4::look_to_lh(eye, -sun, up);
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        );
        let p = view.transform_point3(corner);
        min = min.min(p);
        max = max.max(p);
    }
    let near = min.z - 10.0;
    let far = max.z + 10.0;
    let proj = Mat4::orthographic_lh(min.x, max.x, min.y, max.y, near, far);
    let size = size.max(1) as f32;
    LightFit {
        view_proj: proj * view,
        texel_m: (max.x - min.x).max(max.y - min.y) / size,
        depth_per_m: 1.0 / (far - near),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    fn ndc(m: Mat4, p: Vec3) -> Vec3 {
        let c = m * Vec4::new(p.x, p.y, p.z, 1.0);
        c.truncate() / c.w
    }

    fn sun(az: f32, el: f32) -> Vec3 {
        let (az, el) = (az.to_radians(), el.to_radians());
        Vec3::new(az.sin() * el.cos(), el.sin(), az.cos() * el.cos())
    }

    #[test]
    fn box_fits_inside_the_map_and_depth_grows_away_from_the_sun() {
        let lo = Vec3::new(-12_000.0, 600.0, -10_000.0);
        let hi = Vec3::new(12_000.0, 3_400.0, 10_000.0);
        for (az, el) in [
            (85.0, 20.0),
            (180.0, 65.0),
            (265.0, 25.0),
            (290.0, 3.0),
            (0.0, 90.0),
        ] {
            let s = sun(az, el);
            let fit = fit_light(s, lo, hi, 2048);
            for i in 0..8 {
                let corner = Vec3::new(
                    if i & 1 == 0 { lo.x } else { hi.x },
                    if i & 2 == 0 { lo.y } else { hi.y },
                    if i & 4 == 0 { lo.z } else { hi.z },
                );
                let p = ndc(fit.view_proj, corner);
                assert!(p.x.abs() <= 1.0001 && p.y.abs() <= 1.0001, "{az} {el} {p}");
                assert!((0.0..=1.0).contains(&p.z), "{az} {el} {p}");
            }
            // A point raised toward the sun is nearer the light: smaller depth.
            let ground = Vec3::new(1_000.0, 2_000.0, -500.0);
            let raised = ground + s * 300.0;
            let (a, b) = (ndc(fit.view_proj, ground), ndc(fit.view_proj, raised));
            assert!(b.z < a.z);
            // Same shadow texel: they lie on one light ray.
            assert!((a.truncate() - b.truncate()).length() < 1e-3);
            assert!(((a.z - b.z) / 300.0 - fit.depth_per_m).abs() < 1e-7);
            assert!(fit.texel_m > 1.0 && fit.texel_m < 40.0, "{}", fit.texel_m);
        }
    }

    #[test]
    fn east_stays_east_in_the_map() {
        // Sun high in the south: east of the box maps to one side, west to
        // the other, and the map is not mirrored relative to a view from above
        // with north up (left-handed, like the camera).
        let lo = Vec3::new(-1_000.0, 0.0, -1_000.0);
        let hi = Vec3::new(1_000.0, 100.0, 1_000.0);
        let fit = fit_light(sun(180.0, 89.0), lo, hi, 1024);
        let east = ndc(fit.view_proj, Vec3::new(900.0, 50.0, 0.0));
        let west = ndc(fit.view_proj, Vec3::new(-900.0, 50.0, 0.0));
        let north = ndc(fit.view_proj, Vec3::new(0.0, 50.0, 900.0));
        assert!(east.x > west.x);
        assert!(north.y > 0.5);
    }
}
