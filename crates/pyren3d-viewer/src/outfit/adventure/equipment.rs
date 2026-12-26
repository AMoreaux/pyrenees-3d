//! Attach accessories to the same virtual grips as the poles. The pack's
//! external loops and pockets are independent of its invisible interior.
use super::*;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::wasm_bindgen;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(raw_module = "/gear-models.js")]
extern "C" {
    #[wasm_bindgen(js_name = gripMesh)]
    fn grip_mesh(id: &str, kind: &str, capacity_ml: u32) -> js_sys::Float32Array;
}

impl Appearance {
    pub(super) fn flask_anchor(self, side: f32) -> Vec3 {
        if self.bag.capacity == 2000 {
            Vec3::new(0.126, 1.083, 0.098)
        } else {
            Vec3::new(0.114 * side, 1.334, 0.14)
        }
    }
}

impl Kit<'_> {
    pub(super) fn equipment(
        &mut self,
        a: &Appearance,
        feet: [u8; 2],
        handling: Option<storage::Details>,
        load: Load,
    ) {
        if a.harness {
            for side in [-1., 1.] {
                self.part(
                    crate::blender::CLIP,
                    Vec3::new(0.171 * side, 0.948, 0.073),
                    Vec3::ONE,
                    [YELLOW, RED, ICE],
                );
            }
            self.band(0.99, 0.175, 0.136, 0.024, cloth("baudrier"));
            self.rod(
                Vec3::new(0., 0.912, 0.14),
                Vec3::new(0., 1.01, 0.14),
                0.015,
                STEEL,
            );
            for s in [-1., 1.] {
                self.rod(
                    Vec3::new(s * 0.17, 0.98, 0.),
                    Vec3::new(s * 0.156, 0.854, 0.048),
                    0.014,
                    INK,
                );
                self.rod(
                    Vec3::new(s * 0.156, 0.854, 0.048),
                    Vec3::new(s * 0.03, 0.927, 0.121),
                    0.018,
                    INK,
                );
            }
        }
        if !a.bag.id.is_empty() {
            let torso = self.joint;
            self.joint = BAG as u8;
            self.carrier(a, handling, load);
            self.joint = torso;
        }
        if let Some(details) = handling {
            self.action_props(details, load.props);
        }
        if a.zoom != 0 && !handling.is_some_and(|d| d.item.kind == "binoculars") {
            self.optics(a.zoom);
        }
        for (i, joint) in feet.into_iter().enumerate() {
            let x = if i == 0 { 0.096 } else { -0.096 };
            self.joint = joint;
            if !a.spikes.is_empty() {
                self.crampon(x, cloth(a.spikes));
                if a.spikes.contains("12") || a.spikes.contains("vasak") {
                    for side in [-1., 1.] {
                        let edge = x + side * 0.045;
                        self.rod(
                            Vec3::new(edge, 0.018, 0.19),
                            Vec3::new(edge, -0.01, 0.239),
                            0.009,
                            STEEL,
                        );
                    }
                }
            }
            self.joint = (LEFT + i) as u8;
            let hand = a.hands[i];
            if !a.poles.is_empty() {
                self.pole(a.pole_drop(), cloth(a.poles));
            } else if hand.kind == "axe"
                || (i == 1 && !a.axe.is_empty() && a.hands[0].kind != "axe")
            {
                self.ice_axe(a.axe, Vec3::ZERO, false);
            } else if !hand.id.is_empty() && handling.is_none_or(|d| !d.carries(hand.id)) {
                self.article(hand, Vec3::ZERO, load.hands[i]);
            }
        }
    }

    fn ice_axe(&mut self, id: &str, p: Vec3, packed: bool) {
        self.axe(p, packed, length(id, 0.6), cloth(id));
    }

    fn band(&mut self, y: f32, rx: f32, rz: f32, w: f32, color: Color) {
        let point = |i: u32| {
            let (x, z) = (std::f32::consts::TAU * i as f32 / 12.).sin_cos();
            Vec3::new(rx * x, y, rz * z)
        };
        for i in 0..12 {
            self.rod(point(i), point(i + 1), w, color);
        }
    }

    fn carrier(&mut self, a: &Appearance, handling: Option<storage::Details>, load: Load) {
        let v = Vec3::new;
        let c = cloth(a.bag.id);
        let trim = trim(a.bag.id);
        if a.bag.capacity == 2000 {
            self.band(1.075, 0.149, 0.117, 0.035, INK);
            let depth = load.bag.depth();
            self.pad(v(0., 1.075, -0.138), v(0.16, 0.07, 0.065 * depth), c);
            let rear = -0.138 - 0.042 * depth;
            self.rod(v(-0.109, 1.08, rear), v(0.109, 1.08, rear), 0.005, trim);
            self.flask(a, 0, handling, load.pockets[0]);
            return;
        }
        let litres = a.bag.capacity as f32 / 1000.;
        let height = a.bag.height();
        let width = 0.141 + litres * 0.0009;
        let depth = a.bag.depth(load.bag);
        let rear = a.bag.rear(load.bag);
        let opening = handling.map_or("", |d| d.opening);
        let straps = if opening.is_empty() { BAG } else { STRAPS } as u8;
        self.part(
            crate::blender::BAG,
            v(0., 1.292, -0.147),
            v(width / 0.149, height / 0.2, depth / 0.095),
            [c, trim, ICE],
        );
        if matches!(opening, "rear" | "strap") {
            self.joint = FLAP as u8;
        }
        self.pad(
            v(0., 1.25, rear + 0.013),
            v(width * 0.83, height * 0.66, 0.05),
            trim,
        );
        self.pad(
            v(0., 1.208, rear - 0.01),
            v(width * 0.82, height * 0.4, 0.04),
            c,
        );
        self.joint = BAG as u8;
        if matches!(opening, "sideleft" | "sideright") {
            let x = if opening == "sideleft" { width } else { -width };
            self.joint = FLAP as u8;
            self.pad(v(x, 1.24, -0.15), v(0.045, 0.117, 0.073), trim);
            self.joint = BAG as u8;
        }
        if opening == "bag" {
            self.pad(
                v(0., a.bag.top() - 0.065, -0.147),
                v(width * 0.81, 0.023, depth * 0.87),
                INK,
            );
            self.joint = FLAP as u8;
            if litres < 20. {
                self.pad(
                    v(0., 1.276 + height, a.bag.lid_z()),
                    v(width * 0.79, 0.039, depth),
                    trim,
                );
            }
        }
        if litres >= 20. {
            self.pad(
                v(0., 1.26 + height, a.bag.lid_z()),
                v(width, 0.082, depth),
                INK,
            );
            self.joint = straps;
            self.band(1.085, 0.147, 0.125, 0.025, INK);
        }
        for (i, s) in [1., -1.].into_iter().enumerate() {
            self.joint = straps;
            let x = 0.114 * s;
            let strap = 0.033;
            for (p, q) in [
                (v(x, 1.38, -0.165), v(x, 1.522, -0.046)),
                (v(x, 1.522, -0.046), v(x, 1.412, 0.122)),
                (v(x, 1.412, 0.122), v(0.152 * s, 1.193, 0.025)),
                (v(0.152 * s, 1.193, 0.025), v(x, 1.187, -0.16)),
            ] {
                self.rod(p, q, strap, INK);
            }
            self.pad(v(x, 1.303, 0.105), v(0.048, 0.108, 0.045), c);
            self.joint = BAG as u8;
            self.rod(
                v(x, 1.392, rear - 0.013),
                v(s * 0.041, 1.326, rear - 0.038),
                0.009,
                ICE,
            );
            self.rod(v(x, 1.3, rear - 0.04), v(-x, 1.22, rear - 0.05), 0.005, INK);
            self.joint = straps;
            self.flask(a, i, handling, load.pockets[i]);
        }
        self.rod(v(-0.114, 1.39, 0.15), v(0.114, 1.39, 0.15), 0.009, INK);
        self.joint = BAG as u8;
        let z = rear - 0.049;
        if !a.strapped_spikes.is_empty() {
            self.pad(
                v(0., 1.153, z),
                v(0.09, 0.062, 0.037),
                cloth(a.strapped_spikes),
            );
            self.rod(v(0., 1.1, z - 0.03), v(0., 1.216, z - 0.03), 0.01, INK);
        }
        if !a.strapped_axe.is_empty() {
            self.ice_axe(a.strapped_axe, v(-0.096, 1.01, z), true);
        }
        if !a.strapped_poles.is_empty() {
            let length = length(a.strapped_poles, 1.2) / 3.;
            for x in [0.09, 0.125] {
                self.rod(
                    v(x, 1.058, z),
                    v(x, 1.058 + length, z),
                    0.011,
                    cloth(a.strapped_poles),
                );
                self.rod(v(x, 1. + length, z), v(x, 1.151 + length, z), 0.016, INK);
            }
        }
        for (s, id) in [(1., a.strapped_poles), (-1., a.strapped_axe)] {
            if !id.is_empty() {
                for y in [1.209, 1.392] {
                    self.rod(
                        v(0.065 * s, y, z - 0.007),
                        v(0.154 * s, y, z - 0.014),
                        0.011,
                        c,
                    );
                }
            }
        }
    }

    fn flask(
        &mut self,
        a: &Appearance,
        i: usize,
        handling: Option<storage::Details>,
        fold: Compression,
    ) {
        let item = a.pockets[i];
        if !item.id.is_empty() && handling.is_none_or(|d| !d.carries(item.id)) {
            self.article(item, a.flask_anchor([1., -1.][i]), fold);
        }
    }

    pub(in crate::outfit) fn action_props(
        &mut self,
        details: storage::Details,
        props: [Compression; 2],
    ) {
        let prev = self.joint;
        self.joint = ITEM as u8;
        match details.item.kind {
            "hose" => {
                self.rod(Vec3::ZERO, Vec3::Y, 0.006, TEAL);
                self.rod(Vec3::Y * 0.89, Vec3::Y, 0.009, INK);
            }
            "banana" => {
                self.rod(Vec3::new(0.018, -0.084, 0.), Vec3::ZERO, 0.018, YELLOW);
                self.rod(Vec3::ZERO, Vec3::Y * 0.066, 0.016, [1., 0.88, 0.54, 0.]);
                for side in [-1., 1.] {
                    let fold = Vec3::new(side * 0.033, 0.017, 0.);
                    self.rod(Vec3::ZERO, fold, 0.011, YELLOW);
                    self.rod(fold, Vec3::new(side * 0.047, -0.034, 0.), 0.009, YELLOW);
                }
            }
            "tablet" => self.pad(Vec3::ZERO, Vec3::new(0.014, 0.006, 0.014), ICE),
            "cup" => self.part(
                crate::blender::CUP,
                -Vec3::Y * 0.055,
                Vec3::ONE,
                [ICE, RED, INK],
            ),
            "trail-flask" => self.trail_flask(Vec3::ZERO, props[0]),
            "" => {}
            _ => self.article(details.item, Vec3::ZERO, props[0]),
        }
        if !details.second.id.is_empty() {
            self.joint = (LEFT + 1 - details.hand) as u8;
            if details.second.kind == "trail-flask" {
                self.trail_flask(Vec3::ZERO, props[1]);
            } else {
                self.article(details.second, Vec3::ZERO, props[1]);
            }
        }
        self.joint = prev;
    }

    /// The JS turntable uses unindexed flat faces. Preserve each material
    /// boundary when attaching them to a rigid grip, skipping collapsed caps.
    fn article(&mut self, item: Article, anchor: Vec3, fold: Compression) {
        #[cfg(target_arch = "wasm32")]
        let faces = grip_mesh(item.id, item.kind, item.capacity).to_vec();
        #[cfg(not(target_arch = "wasm32"))]
        let faces = tests::grip_mesh(item);

        let mut last = None;
        for face in faces.chunks_exact(10) {
            let [a, b, c] = [0, 3, 6].map(|i| fold.flask(Vec3::from_slice(&face[i..])));
            let Some(normal) = (b - a).cross(c - a).try_normalize() else {
                continue;
            };
            let hex = face[9] as u32;
            let color = match last {
                Some((prev, color)) if prev == hex => color,
                _ => {
                    let color = rgb(hex);
                    last = Some((hex, color));
                    color
                }
            };
            let index = self.mesh.positions.len() as u32;
            for point in [a, b, c] {
                self.vertex(anchor + point, normal, color);
            }
            self.mesh.indices.extend([index, index + 1, index + 2]);
        }
    }

    fn optics(&mut self, zoom: u8) {
        let v = Vec3::new;
        let h = 0.078 + f32::from(zoom) * 0.004;
        self.part(
            crate::blender::BINOCULARS,
            v(0., 1.293, 0.184),
            v(1., h / 0.116, 1.),
            [SLATE, TEAL, ICE],
        );
        for side in [-1., 1.] {
            let x = 0.034 * side;
            self.rod(
                v(0.082 * side, 1.464, 0.109),
                v(x, 1.264, 0.184),
                0.005,
                INK,
            );
        }
    }
}
