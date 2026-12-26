//! Clothes and technical equipment for the local runner. All coordinates are
//! in runner.glb bind space (metres, +Z forward). The undressed shared mesh
//! stays untouched for other players and replay.
use glam::{Mat4, Quat, Vec3};
use pyren3d_terrain::{
    physio::{
        materiel::{Equip, MaterielSac},
        sac::Sac,
        session::Realiste,
        thermique::TypeCouche,
    },
    trail_mode::{glb::GlbMesh, skeleton::Rig},
};
mod adventure;
use adventure::load::{Compression, Load};
pub(crate) use adventure::storage::{Motion as Handling, RemoteHandling, StorageClock};
mod paraglider;
pub(crate) use paraglider::WingView;
mod real;
mod sculpt;
mod trail;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    #[default]
    Absent,
    Packed,
    On,
}

impl Place {
    fn of(carried: bool, on: bool) -> Self {
        if !carried {
            Self::Absent
        } else if on {
            Self::On
        } else {
            Self::Packed
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Outfit {
    pub female: bool,
    rappel: bool,
    pub(crate) paraglider: WingView,
    pub diorama: bool,
    pub realistic: bool,
    pub cinema: bool,
    adventure: Option<adventure::Appearance>,
    handling: Option<adventure::storage::Details>,
    load: Load,
    top: Option<TypeCouche>,
    bottom: Option<TypeCouche>,
    waterproof: bool,
    pack: bool,
    flasks: usize,
    poles: Place,
    axe: Place,
    spikes: Place,
}

impl Outfit {
    pub fn attach_rappel(&mut self, active: bool) {
        self.rappel = active
            && self.poles != Place::On
            && self.axe != Place::On
            && self.adventure.is_some_and(|a| !a.holding());
    }

    pub fn ascent(index: usize) -> Self {
        Self {
            top: Some(
                [
                    TypeCouche::Veste,
                    TypeCouche::VesteIsolante,
                    TypeCouche::MaillotLong,
                ][index],
            ),
            bottom: Some(TypeCouche::Collant),
            waterproof: index == 0,
            pack: true,
            flasks: 2,
            ..Self::default()
        }
    }

    /// Cosmetic kit for unscored free exploration, outside the live inventory.
    pub fn trail_vest() -> Self {
        Self {
            pack: true,
            flasks: 2,
            ..Self::default()
        }
    }

    pub fn race(worn: bool, poles: bool, flasks: usize) -> Self {
        Self {
            top: Some(if worn {
                TypeCouche::Veste
            } else {
                TypeCouche::MaillotLong
            }),
            bottom: Some(TypeCouche::Short),
            waterproof: worn,
            pack: true,
            flasks,
            poles: Place::of(poles, poles),
            ..Self::default()
        }
    }
    fn kit(sac: &MaterielSac, e: Equip, swimming: bool) -> Self {
        Self {
            poles: Place::of(sac.batons.emporte, e.batons && !e.piolet && !swimming),
            axe: Place::of(sac.piolet.emporte, e.piolet && !swimming),
            spikes: Place::of(sac.crampons.emporte, e.crampons),
            pack: sac.batons.emporte || sac.piolet.emporte || sac.crampons.emporte,
            ..Self::default()
        }
    }

    fn layer(&mut self, kind: TypeCouche, worn: bool, waterproof: bool) {
        use TypeCouche::*;
        if !worn {
            self.pack = true;
        } else if matches!(kind, Short | Collant | Pantalon) {
            if Self::outer_rank(kind) > self.bottom.map_or(0, Self::outer_rank) {
                self.bottom = Some(kind);
            }
        } else if (waterproof, Self::outer_rank(kind))
            >= (self.waterproof, self.top.map_or(0, Self::outer_rank))
        {
            self.top = Some(kind);
            self.waterproof = waterproof;
        }
    }

    // The order of items in the bag does not dictate the layering order.
    fn outer_rank(kind: TypeCouche) -> u8 {
        use TypeCouche::*;
        match kind {
            Veste => 5,
            VesteIsolante => 4,
            Polaire | Pantalon => 3,
            MaillotLong | Collant => 2,
            _ => 1,
        }
    }

    // Two front pockets. Larger reservoirs stay inside the pack.
    fn water(&mut self, containers: impl Iterator<Item = (f64, usize)>) {
        for (litres, count) in containers {
            self.pack |= count > 0;
            if litres <= 0.8 {
                self.flasks = (self.flasks + count).min(2);
            }
        }
    }

    pub fn prepared(sac: &Sac, gear: &MaterielSac) -> Self {
        let mut look = Self::kit(gear, Equip::default(), false);
        look.water(
            sac.contenants
                .iter()
                .map(|c| (c.contenance_l, c.quantite as usize)),
        );
        look.pack |= !sac.articles.is_empty();
        for l in &sac.vetements {
            look.layer(l.type_couche, l.portee_au_depart, l.impermeable);
        }
        look
    }

    pub fn current(rt: &Realiste, swimming: bool) -> Self {
        let mut look = rt
            .gear
            .as_ref()
            .map_or_else(Self::default, |g| Self::kit(&g.sac, g.equip, swimming));
        if let Some(h) = &rt.hydration {
            look.water(h.stock.iter().map(|c| (c.contenance_l, c.units.len())));
        }
        look.pack |= !rt.fuel.stock.is_empty();
        if let Some(t) = &rt.thermal {
            for l in &t.layers {
                look.layer(l.type_couche, l.worn, l.impermeable);
            }
        }
        look
    }
}

// Two virtual joints after the asset's skeleton let the poles swing with
// each palm while keeping their tips towards the ground, not the wrist axis.
pub const JOINTS: usize = 32;
// runner.glb uses 25 joints. The local pack shot uses the three spare
// matrices only while its dynamic equipment is present.
const ITEM: usize = JOINTS - 7;
const FLAP: usize = JOINTS - 6;
const STRAPS: usize = JOINTS - 5;
pub(crate) const COLLAR: usize = JOINTS - 4;
pub(crate) const BAG: usize = JOINTS - 3;
const LEFT: usize = JOINTS - 2;
const RIGHT: usize = JOINTS - 1;
pub struct Wardrobe {
    original: GlbMesh,
    back: u8,
    pub(crate) head: u8,
    feet: [u8; 2],
    hands: [usize; 2],
    names: Vec<String>,
    last: Outfit,
}

impl Wardrobe {
    pub fn body_vertices(&self) -> usize {
        self.original.positions.len()
    }

    pub fn for_slot(
        &mut self,
        slot: &mut Outfit,
        look: Outfit,
        joints: &mut [[f32; 16]; JOINTS],
    ) -> Option<GlbMesh> {
        // All players share one original skeleton, but each GPU slot has
        // its own last look. Do not invalidate the local player's mesh.
        std::mem::swap(&mut self.last, slot);
        let update = self.update(look, joints, |_, _| 0.);
        std::mem::swap(&mut self.last, slot);
        update
    }

    pub fn new(rig: &Rig, original: &GlbMesh) -> Option<Self> {
        if rig.joint_count() > ITEM {
            return None;
        }
        let joint = |n: &str| rig.names.iter().position(|name| name == n);
        Some(Self {
            original: original.clone(),
            back: joint("spine_03")? as u8,
            head: joint("Head")? as u8,
            feet: [joint("foot_l")? as u8, joint("foot_r")? as u8],
            hands: [joint("hand_l")?, joint("hand_r")?],
            names: rig.names.clone(),
            last: Outfit::default(),
        })
    }

    /// Stretch the unit rope from the final torso pose to the upper relay.
    pub fn aim_rope(&self, joints: &mut [[f32; 16]; JOINTS], anchor: Vec3) {
        if !self.last.rappel {
            return;
        }
        let waist = Mat4::from_cols_array(&joints[self.back as usize])
            .transform_point3(Vec3::new(0., 1., 0.17));
        let span = anchor - waist;
        let turn = Quat::from_rotation_arc(Vec3::Y, span.normalize_or(Vec3::Y));
        joints[LEFT] = Mat4::from_scale_rotation_translation(
            Vec3::new(1., span.length().max(0.01), 1.),
            turn,
            waist,
        )
        .to_cols_array();
    }

    /// Align the shaft from the final palm to the planted tip. Compensate
    /// along its axis only for wrist offsets and the limits of arm reach.
    pub fn aim_poles(joints: &mut [[f32; 16]; JOINTS], tips: [Vec3; 2], length: f32) {
        for (i, tip) in tips.into_iter().enumerate() {
            let joint = &mut joints[LEFT + i];
            let palm = Mat4::from_cols_array(joint).w_axis.truncate();
            let shaft = tip - palm;
            let turn = Quat::from_rotation_arc(Vec3::NEG_Y, shaft.normalize_or(Vec3::NEG_Y));
            *joint = Mat4::from_scale_rotation_translation(
                Vec3::new(1., shaft.length() / length, 1.),
                turn,
                palm,
            )
            .to_cols_array();
        }
    }

    /// Shorten the poles in the hands, then secure each one to the back.
    /// Only virtual joints move. No inventory or mesh change is required.
    pub fn fold_poles(joints: &mut [[f32; 16]; JOINTS], progress: f32) {
        use pyren3d_terrain::vegetation::smoothstep;
        let attach = smoothstep(0.45, 1., progress);
        let back = Mat4::from_cols_array(&joints[BAG]);
        for (i, side) in [1., -1.].into_iter().enumerate() {
            let joint = &mut joints[LEFT + i];
            let held = Mat4::from_cols_array(joint);
            let fixed = back.transform_point3(Vec3::new(side * 0.143, 1.49, -0.293));
            let rotation = Quat::from_mat4(&held)
                .normalize()
                .slerp(Quat::from_mat4(&back).normalize(), attach);
            *joint = Mat4::from_scale_rotation_translation(
                Vec3::new(1., 1. - 0.64 * smoothstep(0., 0.55, progress), 1.),
                rotation,
                held.w_axis.truncate().lerp(fixed, attach),
            )
            .to_cols_array();
        }
    }

    /// The mesh is rebuilt only on a visible equipment change. The two
    /// grips use the final pose, after blending and inverse kinematics.
    pub fn update(
        &mut self,
        look: Outfit,
        joints: &mut [[f32; 16]; JOINTS],
        ground: impl Fn(f32, f32) -> f32,
    ) -> Option<GlbMesh> {
        if look.poles == Place::On
            || look.axe == Place::On
            || look.adventure.as_ref().is_some_and(|a| a.holding())
        {
            for (i, hand) in self.hands.iter().enumerate() {
                let side = if i == 0 { 1. } else { -1. };
                let center = if look.adventure.is_some() && look.poles == Place::On {
                    Vec3::new(side * 0.835, 1.399, -0.062)
                } else {
                    Vec3::new(side * 0.815, 1.416, -0.062)
                };
                let palm = Mat4::from_cols_array(&joints[*hand]).transform_point3(center);
                let roll = if look.poles == Place::On {
                    let length = look.adventure.as_ref().map_or(1.12, |a| a.pole_drop());
                    let drop =
                        (palm.y - ground(palm.x + side * 0.14, palm.z - 0.42)).clamp(0.5, length);
                    (drop / length).acos().max(0.16)
                } else {
                    0.35 + palm.z.clamp(-0.2, 0.3)
                };
                let rot = Quat::from_rotation_z(side * 0.13) * Quat::from_rotation_x(roll);
                joints[LEFT + i] = Mat4::from_rotation_translation(rot, palm).to_cols_array();
            }
        }
        // The adventure bag follows the spine unless a camp shot lifts it.
        joints[BAG] = joints[self.back as usize];
        joints[COLLAR] = joints[self.back as usize];
        if look == self.last {
            return None;
        }
        self.last = look;
        let mut mesh = self.original.clone();
        if look.female {
            // Shape the bind pose once, under the clothing. The smooth falloff
            // leaves palms, feet, the face and the original skin weights intact.
            for [x, y, _] in &mut mesh.positions {
                let falloff = |center: f32, radius: f32| {
                    let t = (1. - (*y - center).abs() / radius).max(0.);
                    t * t * (3. - 2. * t)
                };
                let torso = (1. - (x.abs() - 0.18).max(0.) / 0.17).max(0.);
                *x *= 1.
                    + torso
                        * (0.055 * falloff(0.94, 0.18)
                            - 0.09 * falloff(1.18, 0.21)
                            - 0.08 * falloff(1.43, 0.17));
            }
        }
        self.grip(&mut mesh, look);
        if let Some(appearance) = &look.adventure {
            self.dress_adventure(&mut mesh, &look, appearance);
            self.runner_details(&mut mesh, look);
            // Reuse a free pole joint. Only its transform moves during the rappel.
            if look.rappel {
                Kit {
                    mesh: &mut mesh,
                    joint: LEFT as u8,
                }
                .rod(Vec3::ZERO, Vec3::Y, 0.015, LIME);
            }
            if look.realistic {
                self.finish_real(&mut mesh, look);
            } else if look.diorama {
                self.sculpt(&mut mesh, look);
            }
            if look.paraglider != WingView::Folded {
                self.paraglider(&mut mesh, look.paraglider);
            }
            return Some(mesh);
        }
        if look.female {
            // A tied bun behind the cap, rigidly attached to the head joint.
            let mut hair = Kit {
                mesh: &mut mesh,
                joint: self.head,
            };
            hair.pad(
                Vec3::new(0., 1.708, -0.104),
                Vec3::new(0.065, 0.047, 0.042),
                INK,
            );
            hair.pad(
                Vec3::new(0., 1.729, -0.154),
                Vec3::new(0.057, 0.059, 0.052),
                [0.049, 0.022, 0.012, 0.],
            );
        }
        self.clothes(&mut mesh, look);
        if look.pack || look.realistic || look.diorama || look.top.is_some() {
            self.runner_details(&mut mesh, look);
        }
        let mut kit = Kit {
            mesh: &mut mesh,
            joint: if look.diorama || look.realistic {
                BAG as u8
            } else {
                self.back
            },
        };
        if look.pack {
            kit.vest(look);
        }
        if let Some(details) = look.handling {
            kit.action_props(details, look.load.props);
        }
        if look.axe == Place::On {
            kit.joint = RIGHT as u8;
            kit.axe(Vec3::ZERO, false, 0.6, RED);
        }
        for (i, foot) in self.feet.iter().enumerate() {
            let side = if i == 0 { 1. } else { -1. };
            if look.spikes == Place::On {
                kit.joint = *foot;
                kit.crampon(side * 0.096, YELLOW);
            }
            if look.poles == Place::On {
                kit.joint = (LEFT + i) as u8;
                kit.pole(1.12, LIME);
            }
        }
        if look.realistic {
            self.finish_real(&mut mesh, look);
        } else if look.diorama {
            self.sculpt(&mut mesh, look);
        }
        Some(mesh)
    }

    // Preserve skin weights and the original walk/run deformation. Only
    // displace clothing along the surface normal, leaving hands and face bare.
    fn clothes(&self, m: &mut GlbMesh, look: Outfit) {
        use TypeCouche::*;
        let (fabric, loft) = match look.top {
            Some(_) if look.waterproof => (YELLOW, 0.012),
            Some(MaillotCourt) => (MINT, 0.002),
            Some(MaillotLong) => (BLUE, 0.004),
            Some(Polaire) => (TEAL, 0.012),
            Some(Veste) => (LIME, 0.008),
            Some(VesteIsolante) => (RED, 0.023),
            _ => (VIOLET, 0.006),
        };
        for i in 0..m.positions.len() {
            let bone = &self.names[m.joints[i][0] as usize];
            let [x, y, z] = m.positions[i];
            let upper = m.colors[i][3] > 0.5
                || bone.starts_with("upperarm")
                || (bone.starts_with("lowerarm") && look.top != Some(MaillotCourt));
            let (color, puff) = if upper && look.top.is_some() {
                let cuff = x.abs() > 0.68 || y < 1.10;
                let tape = x.abs() < 0.012 && z > 0.0;
                let quilt = if look.top == Some(VesteIsolante) {
                    0.004 * ((if x.abs() > 0.18 { x } else { y }) * 96.).cos()
                } else {
                    0.
                };
                (
                    if cuff {
                        INK
                    } else if tape {
                        ICE
                    } else {
                        fabric
                    },
                    loft + quilt,
                )
            } else if let Some(bottom) = look.bottom {
                let upper_leg = bone.starts_with("thigh") && (bottom != Short || y > 0.69);
                let lower_leg = bone.starts_with("calf") && bottom != Short;
                if !upper_leg && !lower_leg && bone != "pelvis" {
                    continue;
                }
                let color = if y < 0.20 {
                    TEAL
                } else if bottom == Pantalon {
                    SLATE
                } else if bottom == Short {
                    TEAL
                } else {
                    INK
                };
                (color, if bottom == Pantalon { 0.016 } else { 0.003 })
            } else {
                continue;
            };
            m.colors[i] = color;
            m.positions[i] =
                (Vec3::from(m.positions[i]) + Vec3::from(m.normals[i]) * puff).to_array();
        }
        if matches!(look.top, Some(Veste | VesteIsolante)) {
            let mut collar = Kit {
                mesh: m,
                joint: self.back,
            };
            collar.pad(
                Vec3::new(0., 1.488, -0.089),
                Vec3::new(0.125, 0.07, 0.095),
                fabric,
            );
        }
    }
}

// Linear sRGB with zero tee mask.
type Color = [f32; 4];
const INK: Color = [0.009, 0.018, 0.038, 0.];
const SLATE: Color = [0.05, 0.093, 0.16, 0.];
const BLUE: Color = [0.035, 0.23, 0.85, 0.];
const TEAL: Color = [0.012, 0.34, 0.39, 0.];
const MINT: Color = [0.015, 0.8, 0.53, 0.];
const LIME: Color = [0.62, 0.91, 0.03, 0.];
const RED: Color = [0.88, 0.039, 0.068, 0.];
const YELLOW: Color = [1., 0.52, 0.013, 0.];
const VIOLET: Color = [0.38, 0.1, 0.75, 0.];
const ICE: Color = [0.76, 0.90, 0.98, 0.];
const STEEL: Color = [0.32, 0.43, 0.50, 0.];

struct Kit<'a> {
    mesh: &'a mut GlbMesh,
    joint: u8,
}

impl Kit<'_> {
    fn vertex(&mut self, p: Vec3, n: Vec3, color: Color) {
        self.mesh.positions.push(p.to_array());
        self.mesh.normals.push(n.to_array());
        self.mesh.joints.push([self.joint, 0, 0, 0]);
        self.mesh.weights.push([1., 0., 0., 0.]);
        self.mesh.colors.push(color);
    }

    // Stitch two adjacent cross sections.
    fn stitch(&mut self, start: u32, count: u32) {
        for i in 0..count {
            let a = start + i;
            let b = start + (i + 1) % count;
            self.mesh
                .indices
                .extend([a, a + count, b, b, a + count, b + count]);
        }
    }

    fn rod(&mut self, a: Vec3, b: Vec3, r: f32, c: Color) {
        let start = self.mesh.positions.len() as u32;
        let axis = (b - a).normalize();
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        for p in [a, b] {
            for i in 0..8 {
                let (s, t) = (std::f32::consts::TAU * i as f32 / 8.).sin_cos();
                let normal = s * u + t * v;
                self.vertex(p + normal * r, normal, c);
            }
        }
        self.stitch(start, 8);
        for i in 1..7 {
            let a = start + i;
            self.mesh
                .indices
                .extend([start, a, a + 1, start + 8, a + 9, a + 8]);
        }
    }

    fn pad(&mut self, center: Vec3, size: Vec3, c: Color) {
        let start = self.mesh.positions.len() as u32;
        for j in 0..=6 {
            let (s, t) = (std::f32::consts::PI * j as f32 / 6.).sin_cos();
            for i in 0..12 {
                let (x, z) = (std::f32::consts::TAU * i as f32 / 12.).sin_cos();
                let q = Vec3::new(x * s, t, z * s);
                self.vertex(center + q * size, (q / size).normalize(), c);
            }
            if j > 0 {
                self.stitch(start + (j - 1) * 12, 12);
            }
        }
    }

    fn vest(&mut self, look: Outfit) {
        let v = Vec3::new;
        // Keep the side against the spine fixed and pull the outer shell in.
        // The attachment points follow the fabric without shrinking the tools.
        let z = |z| look.load.bag.vest_z(z);
        self.shaped_part(crate::blender::PACK, [INK; 3], |p| v(p.x, p.y, z(p.z)));
        for (pocket, side) in [-1., 1.].into_iter().enumerate() {
            let x = 0.107 * side;
            self.rod(v(x, 1.38, z(-0.18)), v(x, 1.522, -0.046), 0.032, INK);
            self.rod(v(x, 1.522, -0.046), v(x, 1.412, 0.111), 0.032, INK);
            self.rod(
                v(x, 1.412, 0.111),
                v(0.152 * side, 1.193, 0.013),
                0.035,
                INK,
            );
            self.rod(
                v(0.152 * side, 1.193, 0.013),
                v(x, 1.187, z(-0.16)),
                0.031,
                INK,
            );
            if pocket < look.flasks && look.handling.is_none_or(|d| !d.takes_flask(side)) {
                self.trail_flask(v(x, 1.341, 0.13), look.load.pockets[1 - pocket]);
            }
        }
        self.rod(v(-0.098, 1.39, 0.136), v(0.098, 1.39, 0.136), 0.009, INK);
        if look.spikes == Place::Packed {
            let rear = z(-0.259);
            self.pad(v(0., 1.177, rear), v(0.088, 0.062, 0.033), YELLOW);
            self.rod(
                v(0., 1.123, rear - 0.018),
                v(0., 1.232, rear - 0.037),
                0.012,
                INK,
            );
        }
        if look.poles == Place::Packed {
            for x in [0.093, 0.126] {
                self.rod(v(x, 1.054, z(-0.222)), v(x, 1.494, z(-0.222)), 0.011, STEEL);
                self.rod(v(x, 1.43, z(-0.222)), v(x, 1.562, z(-0.222)), 0.016, INK);
                self.rod(v(x, 1.403, z(-0.222)), v(x, 1.445, z(-0.222)), 0.015, LIME);
            }
            for y in [1.22, 1.38] {
                self.rod(v(0.061, y, z(-0.254)), v(0.15, y, z(-0.232)), 0.01, TEAL);
            }
        }
        if look.axe == Place::Packed {
            self.axe(v(-0.105, 1.055, z(-0.236)), true, 0.6, RED);
            for y in [1.20, 1.40] {
                self.rod(v(-0.147, y, z(-0.22)), v(-0.061, y, z(-0.26)), 0.010, TEAL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascent_kits_distinguish_the_three_runners() {
        let team = [0, 1, 2].map(Outfit::ascent);
        assert!(team.iter().all(|look| look.pack && look.flasks == 2));
        assert!(team[0].waterproof);
        assert_ne!(team[0].top, team[1].top);
        assert_ne!(team[1].top, team[2].top);
        assert_ne!(team[0].top, team[2].top);
    }

    #[test]
    fn race_kit_matches_the_current_decisions() {
        let start = Outfit::race(false, true, 2);
        assert!(start.pack && !start.waterproof);
        assert_eq!(start.flasks, 2);
        assert_eq!(start.poles, Place::On);
        let rain = Outfit::race(true, false, 1);
        assert_eq!(rain.top, Some(TypeCouche::Veste));
        assert!(rain.waterproof);
        assert_eq!(rain.poles, Place::Absent);
    }
    use pyren3d_terrain::{
        physio::{materiel::Gesture, params::Params, profile::Profile},
        sortie::sim::realiste_for_with,
        trail_mode::glb::parse_glb,
    };

    #[test]
    fn clothes_and_gear_follow_the_live_run() {
        let sac = Sac::from_local_json(
            r#"{"version":1,"articles":[],"contenants":[{"nom":"Flasque","contenance_l":0.5,"quantite":1},{"nom":"Poche","contenance_l":2.0,"quantite":1}],"rappel_actif":true,"duree_prevue_h":null,"vetements":[
            {"nom":"Veste","type":"veste","masse_g":210,"impermeable":true,"portee_au_depart":true},
            {"nom":"Collant","type":"collant","masse_g":210,"portee_au_depart":true},
            {"nom":"Polaire","type":"polaire","masse_g":225,"portee_au_depart":true}
        ]}"#,
        )
        .unwrap();
        let profile=Profile::from_local_json(r#"{"mass_kg":68.0,"vo2max":52.0,"hr_max":186.0,"hr_rest":50.0,"age":null,"threshold_hr":null,"threshold_pace_s_per_km":null,"carbs":"normal","carb_stock_g":null,"vo2max_estimated":false,"hr_max_estimated":false,"v":1}"#).unwrap();
        let mut m = MaterielSac::default();
        m.batons.emporte = true;
        m.crampons.emporte = true;
        m.piolet.emporte = true;
        let mut rt = realiste_for_with(&profile, &sac, &m);
        let start = Outfit::prepared(&sac, &m);
        assert_eq!(start.top, Some(TypeCouche::Veste));
        assert_eq!(start.poles, Place::Packed);
        assert_eq!(start.flasks, 1);
        assert_eq!(start, Outfit::current(&rt, false));

        let g = rt.gear.as_mut().unwrap();
        let delay = g.start(&[Gesture::SortirBatons], false).unwrap();
        g.tick(delay - 1.0);
        assert_eq!(start, Outfit::current(&rt, false));
        rt.gear.as_mut().unwrap().tick(1.0);
        assert_eq!(Outfit::current(&rt, false).poles, Place::On);
        assert_eq!(Outfit::current(&rt, true).poles, Place::Packed);
        let g = rt.gear.as_mut().unwrap();
        let delay = g
            .start(&[Gesture::Chausser, Gesture::SortirPiolet], false)
            .unwrap();
        for _ in 0..delay.ceil() as usize {
            g.tick(1.0);
        }
        let snow = Outfit::current(&rt, false);
        assert_eq!(
            (snow.poles, snow.axe, snow.spikes),
            (Place::Packed, Place::On, Place::On)
        );
        rt.thermal
            .as_mut()
            .unwrap()
            .toggle(&Params::v1().vetements, 0)
            .unwrap();
        let lighter = Outfit::current(&rt, false);
        assert_eq!(lighter.top, Some(TypeCouche::Polaire));
        assert!(!lighter.waterproof);
        assert_eq!(lighter.bottom, Some(TypeCouche::Collant));
    }

    #[test]
    fn local_appearance_uses_the_same_rig_and_rebuilds_only_on_change() {
        let glb = parse_glb(include_bytes!("../assets/runner.glb")).unwrap();
        let rig = Rig::from_glb(&glb).unwrap();
        let base = &glb.meshes[0];
        let mut wardrobe = Wardrobe::new(&rig, base).unwrap();
        let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
        let look = Outfit {
            female: true,
            ..Default::default()
        };
        let mesh = wardrobe.update(look, &mut joints, |_, _| 0.).unwrap();
        let n = base.positions.len();
        assert_ne!(base.positions, mesh.positions[..n]);
        assert_eq!(base.weights, mesh.weights[..n]);
        assert_eq!(base.joints, mesh.joints[..n]);
        assert!(mesh.positions.len() > n);
        assert!(mesh.joints[n..].iter().all(|j| j[0] == wardrobe.head));
        assert!(mesh
            .indices
            .iter()
            .all(|&index| (index as usize) < mesh.positions.len()));
        assert!(wardrobe.update(look, &mut joints, |_, _| 0.).is_none());
        let reset = wardrobe
            .update(Outfit::default(), &mut joints, |_, _| 0.)
            .unwrap();
        assert_eq!(reset.positions, base.positions);
    }

    #[test]
    fn attachments_fit_the_runner_and_reuse_the_mesh() {
        let glb = parse_glb(include_bytes!("../assets/runner.glb")).unwrap();
        let rig = Rig::from_glb(&glb).unwrap();
        let base = &glb.meshes[0];
        let mut wardrobe = Wardrobe::new(&rig, base).unwrap();
        let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
        let look = Outfit {
            pack: true,
            flasks: 2,
            top: Some(TypeCouche::VesteIsolante),
            poles: Place::On,
            axe: Place::Packed,
            spikes: Place::On,
            ..Default::default()
        };
        let dressed = wardrobe.update(look, &mut joints, |_, _| 0.).unwrap();
        let n = dressed.positions.len();
        assert_eq!(Outfit::trail_vest().flasks, 2);
        let real = Outfit {
            realistic: true,
            ..look
        };
        let close = wardrobe.update(real, &mut joints, |_, _| 0.).unwrap();
        assert!(close.positions.len() > n);
        assert!(close
            .indices
            .iter()
            .all(|i| (*i as usize) < close.positions.len()));
        assert!(wardrobe.update(real, &mut joints, |_, _| 0.).is_none());
        let restored = wardrobe.update(look, &mut joints, |_, _| 0.).unwrap();
        assert_eq!(restored.positions, dressed.positions);
        assert!(n > base.positions.len());
        assert_eq!(
            [
                dressed.normals.len(),
                dressed.colors.len(),
                dressed.weights.len(),
                dressed.joints.len()
            ],
            [n; 4]
        );
        assert!(dressed.indices.iter().all(|i| (*i as usize) < n));
        assert!(dressed
            .positions
            .iter()
            .chain(&dressed.normals)
            .flatten()
            .all(|x| x.is_finite()));
        for slot in [LEFT, RIGHT] {
            assert!(dressed.joints.iter().any(|j| j[0] as usize == slot));
        }
        let prev = joints[LEFT];
        assert!(wardrobe.update(look, &mut joints, |_, _| 0.48).is_none());
        assert_ne!(joints[LEFT], prev);
        let styled = Outfit {
            diorama: true,
            ..look
        };
        let sculpted = wardrobe.update(styled, &mut joints, |_, _| 0.48).unwrap();
        assert!(sculpted.positions.len() > n);
        assert!(sculpted.positions.iter().flatten().all(|v| v.is_finite()));
        assert!(sculpted.joints.iter().any(|j| j[0] as usize == BAG));
        for (i, j) in dressed.joints.iter().enumerate() {
            if [LEFT, RIGHT].contains(&(j[0] as usize)) {
                assert_eq!(dressed.positions[i], sculpted.positions[i]);
            }
        }
        assert!(wardrobe.update(styled, &mut joints, |_, _| 0.).is_none());
        let reset = wardrobe
            .update(Outfit::default(), &mut joints, |_, _| 0.)
            .unwrap();
        assert_eq!(reset.positions, base.positions);
        assert_eq!(reset.colors, base.colors);
    }
}
