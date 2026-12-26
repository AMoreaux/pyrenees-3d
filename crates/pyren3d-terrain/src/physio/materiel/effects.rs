//! Product properties resolved once per change of gear. All response
//! coefficients are simulation assumptions, not manufacturer measurements.
use super::{GearRun, ItemSac, MaterielSac};
use crate::{catalogue::BlocAlpinisme, physio::model::Surface};

#[derive(Clone, Copy, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Properties {
    // Aventure has measured slots and accessories outside the five Sac rows.
    // Other simulations keep the mass-based volume estimate.
    pub(super) accessories_g: u32,
    packing: Option<(f64, f64)>,
    volume_l: Option<f64>,
    lugs_mm: Option<f64>,
    forefoot_mm: Option<f64>,
    protected: bool,
    length_cm: Option<f64>,
}
fn specs(row: &ItemSac) -> Option<&'static BlocAlpinisme> {
    let id = row
        .copie
        .reference
        .as_ref()
        .filter(|_| row.emporte && !row.copie.modifie)?;
    let c = crate::catalogue::bundled();
    let a = c.get(&id.id)?;
    if (id.revision != c.revision
        && !(id.revision == "2026-12-15"
            && c.revision == "2026-12-17"
            && a.alpinisme.as_ref()?.type_materiel == "batons"))
        || (a.masse_g - row.masse_kg * 1000.).abs() > 0.01
    {
        return None;
    }
    a.alpinisme.as_ref()
}
impl Properties {
    pub fn from_bag(s: &MaterielSac) -> Self {
        let shoes = specs(&s.chaussures);
        Self {
            accessories_g: 0,
            packing: None,
            volume_l: specs(&s.sac).and_then(|b| b.volume_l),
            lugs_mm: shoes.and_then(|b| b.relief_mm),
            forefoot_mm: shoes.and_then(|b| b.avant_pied_mm),
            protected: shoes.and_then(|b| b.protection.as_deref()) == Some("elevee"),
            length_cm: specs(&s.batons).and_then(|b| b.longueur_cm),
        }
    }
}
impl GearRun {
    /// Catalogue capacity of a verified trail pack, when known.
    pub fn pack_volume_l(&self) -> Option<f64> {
        self.properties.volume_l
    }

    pub(crate) fn set_game_sole(&mut self, sole: &crate::catalogue::game::Sole) {
        self.properties.lugs_mm = Some(sole.relief_mm);
        self.properties.forefoot_mm = Some(sole.avant_pied_mm);
        self.properties.protected = sole.protegee;
    }

    pub(crate) fn set_packing(&mut self, accessories_g: u32, fill: f64, sway: f64) {
        self.properties.accessories_g = accessories_g;
        self.properties.packing = Some((fill, sway));
    }

    // When stature is unknown, assume a fitted pole. Never infer it from mass.
    pub fn pole_fit(&self, slope: f64) -> f64 {
        let (Some(cm), Some(height)) = (self.properties.length_cm, self.sac.batons.taille_cm)
        else {
            return 1.;
        };
        let target = 0.68 * height - 5. * (slope / 0.3).clamp(-1., 1.);
        1. - 0.25 * ((cm - target).abs() / 20.).min(1.)
    }
    // Lug depth is a proxy only on loose or wet ground. It never allows an
    // ice crossing. The winter matrix still imposes all hard limits.
    pub fn ground_cost(&self, surface: Surface, wet: bool, theta: f64, winter: bool) -> f64 {
        if self.equip.crampons {
            let pair = self.sac.crampons.masse_kg;
            return (0.036 * pair + if winter { 0. } else { 0.02 })
                * (1. + 0.4 * (theta / 45.).clamp(0., 1.));
        }
        let Some(lugs) = self.properties.lugs_mm else {
            return 0.;
        };
        let purchase = ((lugs - 3.) / 2.).clamp(0., 1.);
        match surface {
            Surface::Scree | Surface::Gravel => 0.02 * (0.5 - purchase),
            Surface::Rock => {
                if self.properties.protected {
                    -0.01
                } else {
                    0.
                }
            }
            Surface::Normal if wet && !winter => 0.03 * (0.5 - purchase),
            _ => 0.,
        }
    }
    pub fn sway(&self, carried_kg: f64, down: f64, technical: f64) -> f64 {
        let cost =
            |fill: f64| 0.018 * ((fill - 0.8) / 0.6).clamp(0., 1.) * (0.5 + 0.5 * down + technical);
        if let Some((fill, sway)) = self.properties.packing {
            return cost(fill) * sway;
        }
        // A proxy for packed bulk, not a hard inventory limit. Overfilling
        // amplifies load motion during technical descents.
        self.properties.volume_l.map_or(0., |capacity| {
            let contents = (carried_kg
                - self.sac.sac.masse_kg
                - if self.sac.chaussures.emporte {
                    self.sac.chaussures.masse_kg
                } else {
                    0.
                })
            .max(0.);
            let fill = contents * 1.6 / capacity;
            cost(fill)
        })
    }
    pub fn cushioning(&self, down: f64) -> f64 {
        self.properties
            .forefoot_mm
            .map_or(0., |mm| 0.04 * down * ((mm - 20.) / 10.).clamp(0., 1.))
    }
}
