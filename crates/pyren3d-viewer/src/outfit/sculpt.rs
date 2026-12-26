//! Diorama proportions in bind space. Dress first so attachments share the
//! transform of the body part beneath them, including lamps and crampons.
use super::*;

impl Wardrobe {
    pub(super) fn sculpt(&self, mesh: &mut GlbMesh, look: Outfit) {
        let v = Vec3::new;
        let mask = look.detail_mask();
        let mut kit = Kit {
            mesh,
            joint: self.head,
        };
        // A little colour on the cheeks remains legible at diorama scale.
        let [r, g, b, _] = look.complexion();
        for side in [-1., 1.] {
            kit.pad(
                v(0.043 * side, 1.636, 0.091),
                v(0.012, 0.005, 0.006),
                [r * 0.95, g * 0.63, b * 0.68, 0.],
            );
        }
        if mask & 1 != 0 && look.adventure.is_none() {
            kit.joint = self.back;
            let trim = match look.top {
                Some(TypeCouche::Veste) => BLUE,
                Some(TypeCouche::VesteIsolante) => YELLOW,
                Some(TypeCouche::MaillotLong) => MINT,
                _ => TEAL,
            };
            kit.bevel_trim(v(0., 1.493, -0.023), v(0.133, 0.075, 0.134), INK);
            kit.bevel_trim(v(0., 1.523, -0.023), v(0.124, 0.05, 0.13), trim);
            kit.pad(v(-0.068, 1.49, -0.126), v(0.047, 0.042, 0.047), trim);
            kit.rod(
                v(-0.069, 1.49, -0.133),
                v(-0.137, 1.39, -0.147),
                0.031,
                trim,
            );
        }
        for (i, side) in [1., -1.].into_iter().enumerate() {
            let suffix = if i == 0 { "l" } else { "r" };
            let joint = |prefix: &str| {
                let bone = format!("{prefix}_{suffix}");
                self.names.iter().position(|name| name == &bone)
            };
            if let Some(j) = joint("lowerarm").filter(|_| i == 1 && look.adventure.is_none()) {
                kit.joint = j as u8;
                kit.rod(
                    v(side * 0.639, 1.44, -0.066),
                    v(side * 0.696, 1.44, -0.066),
                    0.052,
                    INK,
                );
            }
            let short_sleeve = look.adventure.is_none()
                && matches!(look.top, None | Some(TypeCouche::MaillotCourt));
            if let Some(j) = joint("upperarm").filter(|_| short_sleeve) {
                kit.joint = j as u8;
                kit.rod(
                    v(side * 0.363, 1.444, -0.064),
                    v(side * 0.402, 1.444, -0.064),
                    0.076,
                    INK,
                );
            }
            if let Some(j) = joint("thigh").filter(|_| mask & 4 != 0) {
                kit.joint = j as u8;
                kit.bevel_trim(v(side * 0.091, 0.714, 0.012), v(0.086, 0.057, 0.102), INK);
            }
            if look.pack && look.adventure.is_none() {
                kit.joint = BAG as u8;
                let z = |z| look.load.bag.vest_z(z);
                kit.rod(
                    v(side * 0.08, 1.408, z(-0.25)),
                    v(side * 0.057, 1.21, z(-0.251)),
                    0.015,
                    INK,
                );
                kit.pad(
                    v(side * 0.067, 1.316, z(-0.264)),
                    v(0.026, 0.022, 0.014),
                    YELLOW,
                );
            }
        }
        for (p, j) in mesh.positions.iter_mut().zip(&mesh.joints) {
            let (pivot, scale) = if j[0] == self.head || j[0] >= portrait::EYES {
                (portrait::ORIGIN, portrait::SCALE)
            } else if mask & 2 != 0
                && p[1] < 0.23
                && (self.feet.contains(&j[0])
                    || self
                        .names
                        .get(j[0] as usize)
                        .is_some_and(|s| s.starts_with("ball_")))
            {
                (v(p[0].signum() * 0.096, 0., 0.03), v(1.22, 1.13, 1.18))
            } else {
                continue;
            };
            *p = (pivot + (Vec3::from_array(*p) - pivot) * scale).to_array();
        }
    }
}

impl Kit<'_> {
    // Chamfer the top and bottom lips of a ten-sided garment edge.
    fn bevel_trim(&mut self, center: Vec3, size: Vec3, color: Color) {
        let start = self.mesh.positions.len() as u32;
        for (k, (y, r)) in [(0.5, 0.72), (0.32, 1.), (-0.32, 1.), (-0.5, 0.72)]
            .into_iter()
            .enumerate()
        {
            for i in 0..10 {
                let (x, z) = (std::f32::consts::TAU * i as f32 / 10.).sin_cos();
                let q = Vec3::new(x * r, y, z * r);
                self.vertex(center + q * size, q.normalize(), color);
            }
            if k > 0 {
                self.stitch(start + (k as u32 - 1) * 10, 10);
            }
        }
    }
}
