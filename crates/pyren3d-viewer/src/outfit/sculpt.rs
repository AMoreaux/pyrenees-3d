//! Diorama proportions in bind space. Dress first so attachments share the
//! transform of the body part beneath them, including lamps and crampons.
use super::*;

impl Wardrobe {
    pub(super) fn sculpt(&self, mesh: &mut GlbMesh, look: Outfit) {
        let v = Vec3::new;
        let mask = look.detail_mask();
        let skin = (0..self.original.positions.len())
            .find(|&i| self.original.joints[i][0] == self.head && self.original.colors[i][0] > 0.05)
            .map_or([0.58, 0.32, 0.20, 0.], |i| mesh.colors[i]);
        let mut kit = Kit {
            mesh,
            joint: self.head,
        };
        kit.pad(v(0., 1.64, 0.108), v(0.018, 0.026, 0.023), skin);
        // Short upturned smile and cheek planes catch light under the brim.
        for side in [-1., 1.] {
            kit.rod(
                v(0., 1.596, 0.107),
                v(side * 0.026, 1.603, 0.101),
                0.0045,
                [0.094, 0.026, 0.02, 0.],
            );
            kit.pad(v(side * 0.045, 1.633, 0.084), v(0.026, 0.017, 0.015), skin);
            kit.pad(v(side * 0.079, 1.651, 0.002), v(0.018, 0.032, 0.018), skin);
            kit.pad(v(side * 0.032, 1.666, 0.108), v(0.012, 0.016, 0.011), INK);
            kit.rod(
                v(side * 0.017, 1.686, 0.107),
                v(side * 0.049, 1.69, 0.094),
                0.005,
                INK,
            );
            if look.adventure.is_none() {
                let hair = [0.058, 0.027, 0.022, 0.];
                kit.pad(v(side * 0.045, 1.69, -0.079), v(0.047, 0.058, 0.042), hair);
                kit.pad(v(side * 0.075, 1.695, -0.026), v(0.023, 0.046, 0.047), hair);
            }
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
            let (pivot, scale) = if j[0] == self.head {
                (v(0., 1.56, 0.), v(1.39, 1.25, 1.3))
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
