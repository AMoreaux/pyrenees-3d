//! Local Aventure appearance. Use the same rig and skinning as the running
//! model. Only visible references participate in the mesh cache key.
use super::*;
use pyren3d_terrain::aventure::pack::Pack;

mod equipment;
mod grip;
pub(super) mod load;
pub(crate) mod storage;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) struct Article {
    id: &'static str,
    kind: &'static str,
    capacity: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) struct Appearance {
    style: [u8; 7],
    shirt: &'static str,
    shorts: &'static str,
    shoes: &'static str,
    lamp: &'static str,
    light: u8,
    zoom: u8,
    harness: bool,
    bag: Article,
    pockets: [Article; 2],
    hands: [Article; 2],
    spikes: &'static str,
    poles: &'static str,
    axe: &'static str,
    strapped_spikes: &'static str,
    strapped_poles: &'static str,
    strapped_axe: &'static str,
}

impl Article {
    fn height(self) -> f32 {
        0.181 + self.capacity as f32 / 1000. * 0.0028
    }

    fn top(self) -> f32 {
        self.height()
            + if self.capacity >= 20_000 {
                1.26 + 0.082
            } else {
                1.292
            }
    }
}

impl Appearance {
    pub(super) fn hair_tone(&self) -> Color {
        swatch(
            [0x291d1a, 0x5d3925, 0xa5572d, 0xcda86d, 0xddc39e, 0xa2a3a6],
            self.style[2],
        )
    }

    pub(super) fn skin_tone(&self) -> Color {
        swatch(
            [0xffe0bc, 0xe8b183, 0xc9885a, 0xa46240, 0x74432f, 0x44291e],
            self.style[1],
        )
    }

    fn underwear(&self) -> Color {
        swatch(
            [0x1b2b40, 0xe05c32, 0x168278, 0x7146a1, 0x9f3356, 0x3564ac],
            self.style[5],
        )
    }

    fn leg_cut(&self) -> f32 {
        match self.shorts {
            "" => 0.81,
            "short-thermique" => 0.61,
            "short-double" => 0.66,
            _ => 0.71,
        }
    }

    pub(super) fn garment_palette(&self, look: &Outfit) -> [Color; 3] {
        let mut skin = self.skin_tone();
        skin[3] = if trim(self.shirt) == ICE { 1. } else { 0. };
        let top = if look.top.is_some() {
            cloth(self.shirt)
        } else if look.female {
            self.underwear()
        } else {
            skin
        };
        let mut shorts = if self.shorts.is_empty() {
            self.underwear()
        } else {
            cloth(self.shorts)
        };
        shorts[3] = self.leg_cut();
        [skin, top, shorts]
    }

    pub(super) fn has_cap(self) -> bool {
        self.style[6] != 0
    }
    pub(super) fn shoe_palette(self) -> [Color; 3] {
        [cloth(self.shoes), trim(self.shoes), ICE]
    }

    pub(super) fn holding(&self) -> bool {
        self.hands.iter().any(|a| !a.id.is_empty())
    }
    pub(super) fn pole_drop(&self) -> f32 {
        length(self.poles, 1.20) - 0.08
    }
}

fn length(id: &str, fallback: f32) -> f32 {
    pyren3d_terrain::catalogue::bundled()
        .get(id)
        .and_then(|e| e.alpinisme.as_ref()?.longueur_cm)
        .map_or(fallback, |cm| cm as f32 * 0.01)
}

impl Outfit {
    /// Material flags for the original body only, before attached gear.
    /// Keep exposed skin and bare feet free of garment markings.
    pub fn detail_mask(&self) -> u8 {
        let standard = self.adventure.is_none();
        let shirt = standard || self.top.is_some();
        let shoes = self.adventure.is_none_or(|a| !a.shoes.is_empty());
        let shorts = standard && matches!(self.bottom, None | Some(TypeCouche::Short));
        u8::from(shirt)
            | (u8::from(shoes) << 1)
            | (u8::from(shorts) << 2)
            | (u8::from(standard) << 3)
    }

    pub fn pole_length(&self) -> Option<f32> {
        self.adventure
            .filter(|a| !a.poles.is_empty())
            .map(|a| a.pole_drop())
    }

    pub fn headlamp(&self) -> u8 {
        self.adventure
            .filter(|a| !a.lamp.is_empty())
            .map_or(0, |a| a.light)
    }

    pub fn snow_gear(&self) -> crate::adventure_powder::Gear {
        let a = self.adventure.unwrap_or_default();
        let gear = self.gesture_gear();
        crate::adventure_powder::Gear {
            shirt: if self.top.is_some() { a.shirt } else { "" },
            hood: gear.jacket,
            bag: if gear.straps { a.bag.id } else { "" },
            bag_top: a.bag.top(),
        }
    }

    pub fn gesture_gear(&self) -> crate::adventure_gestures::Gear {
        use TypeCouche::{Veste, VesteIsolante};
        crate::adventure_gestures::Gear {
            // The two-litre belt has no shoulder straps.
            straps: self
                .adventure
                .is_some_and(|a| !a.bag.id.is_empty() && a.bag.capacity != 2000),
            jacket: matches!(self.top, Some(Veste | VesteIsolante)),
            occupied: self.poles == Place::On
                || self.axe == Place::On
                || self.adventure.is_some_and(|a| a.holding()),
        }
    }

    /// Keep the inventory intact while both hands are folding the fly.
    pub fn free_hands(&mut self) {
        if let Some(a) = &mut self.adventure {
            a.hands = Default::default();
            a.poles = "";
            a.axe = "";
        }
    }

    // Export only what is drawn. Neither a Pocket reserve nor another
    // garment under an outer layer belongs in a presence packet.
    pub fn public_look(&self) -> serde_json::Value {
        let Some(a) = self.adventure else {
            return serde_json::Value::Null;
        };
        serde_json::json!({
            "style":a.style, "top":self.top, "shorts":a.shorts, "light":a.light, "zoom":a.zoom, "harness":a.harness,
            "models":[a.shirt,a.shoes,a.lamp,a.bag.id,a.pockets[0].id,a.pockets[1].id,
                a.hands[0].id,a.hands[1].id,a.spikes,a.poles,a.axe,a.strapped_spikes,
                a.strapped_poles,a.strapped_axe]
        })
    }

    pub fn remote_look(value: &serde_json::Value) -> Option<Self> {
        let style: [u8; 7] = serde_json::from_value(value["style"].clone()).ok()?;
        if style
            .iter()
            .zip([1, 5, 5, 3, 1, 5, 1])
            .any(|(&n, max)| n > max)
        {
            return None;
        }
        let models = value["models"].as_array()?;
        if models.len() != 14 {
            return None;
        }
        let model = |i: usize| {
            models[i]
                .as_str()
                .and_then(Pack::public_model)
                .map(|(id, kind, capacity)| Article { id, kind, capacity })
                .unwrap_or_default()
        };
        let lamp = model(2);
        let a = Appearance {
            style,
            shorts: value["shorts"]
                .as_str()
                .and_then(Pack::public_model)
                .filter(|(_, kind, _)| *kind == "shorts")
                .map_or("", |(id, _, _)| id),
            shirt: model(0).id,
            shoes: model(1).id,
            lamp: if lamp.kind == "lamp" { lamp.id } else { "" },
            bag: model(3),
            pockets: [model(4), model(5)],
            hands: [model(6), model(7)],
            spikes: model(8).id,
            poles: model(9).id,
            axe: model(10).id,
            strapped_spikes: model(11).id,
            strapped_poles: model(12).id,
            strapped_axe: model(13).id,
            light: value["light"].as_u64()?.min(3) as u8,
            zoom: value["zoom"].as_u64()?.min(20) as u8,
            harness: value["harness"].as_bool()?,
        };
        Some(Self {
            female: style[0] != 0,
            bottom: (!a.shorts.is_empty()).then_some(TypeCouche::Short),
            top: serde_json::from_value(value["top"].clone()).ok()?,
            adventure: Some(a),
            pack: !a.bag.id.is_empty(),
            flasks: a.pockets.iter().filter(|item| !item.id.is_empty()).count(),
            poles: Place::of(!a.poles.is_empty(), true),
            spikes: Place::of(!a.spikes.is_empty(), true),
            axe: Place::of(!a.axe.is_empty(), true),
            ..Self::default()
        })
    }

    pub fn adventure(rt: &Realiste, swimming: bool, style: [u8; 7], pack: &Pack) -> Self {
        let mut look = Self {
            female: style[0] != 0,
            ..Default::default()
        };
        let mut a = Appearance {
            style,
            light: pack.light(),
            zoom: pack.zoom(),
            ..Default::default()
        };
        if let Some(t) = &rt.thermal {
            for l in t.layers.iter().filter(|l| l.worn) {
                look.layer(l.type_couche, true, l.impermeable);
            }
        }
        let mut layer = 0;
        let hands = pack.hands();
        for (id, kind, slot, capacity) in pack.appearance() {
            let item = Article { id, kind, capacity };
            match (slot, kind) {
                ("worn", "bag") => {
                    a.bag = item;
                    look.pack = true;
                }
                ("worn", "shorts") => a.shorts = id,
                ("worn", "shoes") => a.shoes = id,
                ("worn", "lamp") => a.lamp = id,
                ("worn", "harness") => a.harness = true,
                ("worn", "top" | "middle" | "jacket") => {
                    let rank = match kind {
                        "jacket" => 3,
                        "middle" => 2,
                        _ => 1,
                    };
                    if rank > layer {
                        a.shirt = id;
                        layer = rank;
                    }
                }
                ("worn", "crampons") => {
                    look.spikes = Place::On;
                    a.spikes = id;
                }
                ("strap", "crampons") => a.strapped_spikes = id,
                ("strap", "axe") => a.strapped_axe = id,
                ("strap", "poles") => a.strapped_poles = id,
                ("pocket" | "flaskright", "bottle") => {
                    a.pockets[usize::from(slot == "flaskright")] = item;
                    look.flasks += 1;
                }
                ("hand", "poles") if !swimming => {
                    look.poles = Place::On;
                    a.poles = id;
                }
                ("hand", _) if !swimming => {
                    if kind == "axe" {
                        look.axe = Place::On;
                        a.axe = id;
                    }
                    for (index, held) in hands.iter().enumerate() {
                        if *held == Some(id) {
                            a.hands[index] = item;
                        }
                    }
                }
                _ => {}
            }
        }
        look.adventure = Some(a);
        look
    }
}

// Convert the same sRGB swatches as the avatar editor into linear vertex colors.
fn rgb(hex: u32) -> Color {
    let channel = |shift: u32| {
        let c = ((hex >> shift) & 255) as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [channel(16), channel(8), channel(0), 0.]
}

fn swatch(palette: [u32; 6], i: u8) -> Color {
    rgb(palette[usize::from(i).min(5)])
}

// Same reference palette and wrapping ASCII hash as the JS turntable.
fn seed(id: &str) -> u32 {
    id.bytes()
        .fold(3_u32, |n, c| n.wrapping_mul(31).wrapping_add(u32::from(c)))
}

fn cloth(id: &str) -> Color {
    let palette = [
        0x2aafc9, 0xf58036, 0x4779bb, 0xd2c344, 0xc25168, 0x52997e, 0xe74327, 0xe5eee7, 0x526389,
    ];
    rgb(palette[seed(id) as usize % 9])
}

fn trim(id: &str) -> Color {
    if seed(id) % 2 == 1 {
        INK
    } else {
        ICE
    }
}

impl Wardrobe {
    pub(super) fn dress_adventure(&self, m: &mut GlbMesh, look: &Outfit, a: &Appearance) {
        let [_, _, _, cut, beard, _, cap] = a.style;
        let skin = a.skin_tone();
        let hair = a.hair_tone();
        let shorts = a.underwear();
        // runner.glb appends a separately indexed cap to the head. Exclude
        // those faces unless unlocked, without touching any body triangles.
        let cap_vertex =
            |i: usize| self.original.joints[i][0] == self.head && self.original.colors[i][0] < 0.02;
        if cap == 0 {
            m.indices = m
                .indices
                .chunks_exact(3)
                .filter(|tri| !cap_vertex(tri[0] as usize))
                .flatten()
                .copied()
                .collect();
        }
        let hem_height = a.leg_cut();
        let fabric = cloth(a.shirt);
        let edging = trim(a.shirt);
        let shoes = cloth(a.shoes);
        use TypeCouche::*;
        let loft = match look.top {
            Some(VesteIsolante) => 0.022,
            Some(Veste | Polaire) => 0.012,
            _ => 0.004,
        };
        for i in 0..m.positions.len() {
            let bone = &self.names[m.joints[i][0] as usize];
            let [x, y, z] = m.positions[i];
            let x = x.abs();
            let tee = m.colors[i][3] > 0.5;
            let shoe = bone.starts_with("foot") || bone.starts_with("ball");
            let waist = (bone == "pelvis" || bone.starts_with("thigh")) && y > 0.81;
            let bra = look.female
                && tee
                && x < 0.195
                && ((1.24..1.37).contains(&y) || (y >= 1.37 && (0.075..0.132).contains(&x)));
            let sleeve = bone.starts_with("lowerarm") && look.top != Some(MaillotCourt);
            let (color, puff) = if cap_vertex(i) {
                (
                    if y < 1.734 && z > 0.0 {
                        INK
                    } else {
                        rgb(0xff9346)
                    },
                    0.,
                )
            } else if !a.shoes.is_empty() && shoe {
                let light = a.shoes == "salomon-s-lab-pulsar-4";
                let tread = if light { 0.018 } else { 0.031 };
                let color = match (light, y < tread, z > 0.157) {
                    (true, true, _) => RED,
                    (true, false, true) => SLATE,
                    (true, false, false) => shoes,
                    (false, true, _) => INK,
                    (false, false, true) => LIME,
                    _ => shoes,
                };
                (
                    color,
                    if y < 0.01 {
                        0.
                    } else if light {
                        0.004
                    } else {
                        0.009
                    },
                )
            } else if look.top.is_some() && (tee || sleeve || bone.starts_with("upperarm")) {
                let zip = x < 0.013 && z > 0. && look.top != Some(MaillotCourt);
                let hem = x > 0.68 || y < 1.10;
                let quilt = if look.top == Some(VesteIsolante) {
                    0.004 * ((if x > 0.18 { x } else { y }) * 96.).cos()
                } else {
                    0.
                };
                (if hem || zip { edging } else { fabric }, loft + quilt)
            } else if !a.shorts.is_empty()
                && (waist || (bone.starts_with("thigh") && y > hem_height))
            {
                let edge = y > 1.035 || y < hem_height + 0.025;
                (if edge { INK } else { cloth(a.shorts) }, 0.009)
            } else if waist || bra {
                (if waist && y > 1.035 { INK } else { shorts }, 0.003)
            } else if bone == "Head" && y > 1.61 && cut > 0 {
                // A negative mask reserves the hair swatch for the scalp
                // shader. The cap has separate vertices, even at the brim.
                let [r, g, b, _] = hair;
                let loft = if cap == 0 {
                    0.008 * pyren3d_terrain::vegetation::smoothstep(1.7, 1.79, y)
                } else {
                    0.
                };
                ([r, g, b, -1.], loft)
            } else {
                (skin, 0.)
            };
            m.colors[i] = color;
            m.positions[i] =
                (Vec3::from(m.positions[i]) + Vec3::from(m.normals[i]) * puff).to_array();
        }
        let mut kit = Kit {
            mesh: m,
            joint: self.head,
        };
        kit.hair(hair, cut, beard != 0, cap != 0);
        if !a.lamp.is_empty() {
            kit.front_light(a);
        }
        if look.gesture_gear().jacket {
            kit.joint = COLLAR as u8;
            kit.pad(
                Vec3::new(0., 1.488, -0.089),
                Vec3::new(0.125, 0.07, 0.095),
                fabric,
            );
            for side in [-1., 1.] {
                kit.rod(
                    Vec3::new(side * 0.095, 1.494, -0.065),
                    Vec3::new(side * 0.058, 1.47, 0.091),
                    0.042,
                    fabric,
                );
            }
        }
        kit.joint = self.back;
        kit.equipment(a, self.feet, look.handling, look.load);
    }
}

impl Kit<'_> {
    fn hair(&mut self, color: Color, cut: u8, beard: bool, cap: bool) {
        let v = Vec3::new;
        if cut > 0 && !cap {
            self.pad(v(0., 1.785, -0.009), v(0.092, 0.061, 0.114), color);
        }
        if cut >= 2 {
            let top = if cap { 1.735 } else { 1.803 };
            let mid = (top + 1.611) * 0.5;
            self.pad(v(0., mid, -0.083), v(0.079, top - mid, 0.049), color);
            if cut == 2 {
                self.pad(v(0., 1.7, -0.13), v(0.04, 0.035, 0.045), INK);
                let head = self.joint;
                self.joint = portrait::TAIL;
                self.rod(v(0., 1.7, -0.15), v(0., 1.575, -0.178), 0.032, color);
                self.pad(v(0., 1.62, -0.171), v(0.042, 0.09, 0.046), color);
                self.joint = head;
            } else {
                for sign in [-1., 1.] {
                    self.pad(
                        v(0.07 * sign, (top + 1.537) * 0.5, -0.038),
                        v(0.037, (top - 1.537) * 0.5, 0.08),
                        color,
                    );
                }
                self.pad(v(0., 1.617, -0.102), v(0.086, 0.083, 0.035), color);
            }
        }
        if beard {
            self.pad(v(0., 1.561, 0.068), v(0.052, 0.038, 0.04), color);
            for s in [-1., 1.] {
                self.rod(
                    v(0.04 * s, 1.56, 0.074),
                    v(0.068 * s, 1.624, 0.029),
                    0.017,
                    color,
                );
            }
        }
    }

    fn front_light(&mut self, a: &Appearance) {
        let v = Vec3::new;
        let endurance = a.lamp == "frontale-endurance";
        let trim = cloth(a.lamp);
        for i in 0..16 {
            let band = |i: i32| {
                let (x, z) = (std::f32::consts::TAU * i as f32 / 16.).sin_cos();
                v(0.099 * x, 1.717, 0.125 * z)
            };
            self.rod(band(i), band(i + 1), 0.011, trim);
        }
        if endurance {
            self.pad(v(0., 1.716, -0.13), v(0.042, 0.026, 0.02), INK);
        }
        let lens = match a.light {
            0 => STEEL,
            1 => ICE,
            2 => [1., 0.94, 0.82, 0.],
            _ => [1., 1., 1., 0.],
        };
        self.part(
            crate::blender::LAMP,
            v(0., 1.708, 0.125),
            Vec3::splat(if endurance { 1. } else { 0.79 }),
            [trim, trim, lens],
        );
    }
}
