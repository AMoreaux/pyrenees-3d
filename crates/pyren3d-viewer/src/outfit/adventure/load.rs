//! Discrete local mesh changes. No stock, fluid amount or shape is sent to
//! other players. Public looks, previews and replays keep the baked geometry.
use super::*;

/// Zero compression is the original Blender mesh.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(in crate::outfit) struct Compression(u8);

impl Compression {
    const STEPS: f32 = 8.;

    fn from_fill(used: f64, capacity: f64) -> Self {
        if capacity <= 0. {
            return Self::default();
        }
        let empty = (1. - used / capacity).clamp(0., 1.) as f32;
        Self((empty * Self::STEPS).round() as u8)
    }

    fn amount(self) -> f32 {
        f32::from(self.0) / Self::STEPS
    }

    pub(in crate::outfit) fn depth(self) -> f32 {
        1. - 0.32 * self.amount()
    }

    /// Only compress the back of the vest. The shoulder straps, the trim
    /// from both rendering styles and the Blender shell use this same map.
    pub(in crate::outfit) fn vest_z(self, z: f32) -> f32 {
        z + (-0.07 - z).max(0.) * (1. - self.depth())
    }

    /// Both meshes use +Y for the spout and +Z for the face with the
    /// graduations. Flatten the belly with an oblique fold below the palm.
    /// Leave the rigid neck, mouthpiece and full width of the grip intact.
    pub(in crate::outfit) fn flask(self, mut p: Vec3) -> Vec3 {
        if self.0 != 0 && p.y < 0.036 {
            let soft = ((0.036 - p.y) / 0.078).min(1.);
            let fold = (1. - (p.y + 0.043 + 0.22 * p.x).abs() / 0.04).max(0.);
            p.z *= 1. - self.amount() * soft * (0.62 + 0.19 * fold);
        }
        p
    }
}

impl Article {
    pub(super) fn depth(self, fold: Compression) -> f32 {
        (0.074 + self.capacity as f32 * 0.0000016) * fold.depth()
    }

    pub(super) fn rear(self, fold: Compression) -> f32 {
        -0.143 - self.depth(fold)
    }

    /// The large expedition lid has a deeper offset from the spine.
    pub(super) fn lid_z(self) -> f32 {
        if self.capacity >= 20_000 {
            -0.175
        } else {
            -0.147
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(in crate::outfit) struct Load {
    pub bag: Compression,
    pub pockets: [Compression; 2],
    pub hands: [Compression; 2],
    pub props: [Compression; 2],
}

impl Outfit {
    /// Resolve after preparing the gesture so that the item in the palm
    /// retains exactly the same shape as it had in its pocket.
    pub(crate) fn apply_load(&mut self, rt: &Realiste, pack: Option<&Pack>) {
        self.load = match (self.adventure, pack) {
            (Some(a), Some(pack)) => {
                let flask = |item: Article| {
                    if item.kind == "bottle" {
                        if let Some(ml) = pack.soft_flask_ml(item.id) {
                            return Compression::from_fill(ml.into(), item.capacity.into());
                        }
                    }
                    Compression::default()
                };
                Load {
                    bag: Compression::from_fill(
                        pack.packed_volume_ml().into(),
                        a.bag.capacity.into(),
                    ),
                    pockets: a.pockets.map(flask),
                    hands: a.hands.map(flask),
                    props: self
                        .handling
                        .map(|d| [d.item, d.second].map(flask))
                        .unwrap_or_default(),
                }
            }
            (None, None) if self.pack => Load::trail(rt, self.handling),
            _ => Load::default(),
        };
    }
}

impl Load {
    fn trail(rt: &Realiste, handling: Option<storage::Details>) -> Self {
        // Course has no slots. Match the simulator's 1.6 L/kg estimate
        // for dry supplies, counting only clothing stowed inside the vest.
        let food_g: f64 = rt
            .fuel
            .stock
            .iter()
            .map(|s| s.masse_g * f64::from(s.left))
            .sum();
        let clothes_g: f64 = rt
            .thermal
            .iter()
            .flat_map(|t| &t.layers)
            .filter(|l| !l.worn)
            .map(|l| l.masse_g)
            .sum();
        let mut litres = (food_g + clothes_g) * 0.0016;
        let mut pockets = [Compression::default(); 2];
        // The first small container sits on the right, matching TrailActions.
        let mut next = pockets.iter_mut().rev();
        for row in rt.hydration.iter().flat_map(|h| &h.stock) {
            for &water in &row.units {
                if row.contenance_l <= 0.8 {
                    if let Some(pocket) = next.next() {
                        *pocket = Compression::from_fill(water, row.contenance_l);
                        continue;
                    }
                }
                litres += water;
            }
        }
        let capacity = rt
            .gear
            .as_ref()
            .and_then(|g| g.pack_volume_l())
            .unwrap_or(5.);
        let mut load = Self {
            bag: Compression::from_fill(litres, capacity),
            pockets,
            ..Self::default()
        };
        if let Some(d) = handling {
            for (i, prop) in [d.item, d.second].into_iter().enumerate() {
                if prop.kind == "trail-flask" {
                    load.props[i] = pockets[d.hand ^ i];
                }
            }
        }
        load
    }
}
