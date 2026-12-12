//! « Matériel d'alpinisme » (US-34): crampons, piolet and bâtons in the
//! Sac, the winter classes of the terrain and the impact matrix terrain ×
//! gear, the step refusal, the gestures. Pure, native, tested; the viewer
//! only samples the DEM, paints and stores.
//!
//! * **Sac** ([`MaterielSac`]): three fixed rows, each « Emporté » or not
//!   with a mass typed by the user (0,90 / 0,50 / 0,40 kg proposed, designer
//!   hypotheses). Every carried item joins `carried_kg` (US-31) to the gram,
//!   wherever it is (feet, hand or pack). Stored next to the Sac: its own
//!   local key and the nullable `materiel` column of `public.sac`
//!   (`20261212100000_materiel.sql`).
//! * **Classes** ([`Winter`], [`Ground`]): fixed before the start, per
//!   metre of the route profile (US-32 D32-16) or per 2 m cell around the
//!   runner ([`GroundCache`]): glacier (OSM `natural=glacier`), snow (the
//!   US-25 `snow` surface) or névé of the model (the US-21 Relief rule,
//!   independent of the drawn habillage), and θ, the steepest terrain
//!   slope (DEM gradient over 25 m).
//! * **Weather** ([`Wx`]): evaluated at each 1 s step — fresh snow above
//!   the 0 °C isotherm (US-30) counts as snow; frozen = local T ≤ 0 °C
//!   (6,5 °C / 1 000 m) and (snow or wet ground).
//! * **Matrix** ([`evaluate`]): need (none / slowed / crampons / crampons
//!   and piolet) from θ and the row of the class; the « sans matériel »
//!   malus and the 0,6 m/s cap; crampons: walking gait, 1,2 m/s, +0,15 off
//!   snow and ice; the step refusal and the précarious progression on a
//!   freeze ([`step_allowed`]).
//! * **Gestures** ([`GearRun`]): chausser 2 min, déchausser 1 min, piolet
//!   and bâtons 15 s, all standing still (total time yes, moving time no).
//!
//! The bâtons have no effect on the cost (PO 34.1 A): only their mass
//! counts; `materiel.batons.facteur_cout` stays 1,0 and unused. Nothing
//! here is ever broadcast by the multiplayer (US-24).

use serde::{Deserialize, Serialize};

use super::params::{Materiel as MParams, MaterielRow, Params};
use crate::catalogue::copie::Copie;
use crate::osm_areas::AreaFlags;
use crate::vegetation::photo::PhotoSample;
use crate::vegetation::place::{neve_probability, terrain_at, PhotoRule, PlacementEnv};
use crate::weather::atmo::temperature_at;
use crate::weather::conditions::grip_at;
use crate::weather::openmeteo::CellValues;
use crate::weather::MeteoParams;

/// `localStorage` key of the gear (the Sac keeps its own key).
pub const LOCAL_KEY: &str = "pyren3d.materiel.v1";
pub const LOCAL_VERSION: u32 = 1;
/// The column of `public.sac` (`20261212100000_materiel.sql`).
pub const COLUMN: &str = "materiel";
pub const MASS_MIN_KG: f64 = 0.01;
pub const ERR_MASS: &str = "Masse : de 0,01 à 3 kg.";
pub const ERR_NOT_CARRIED: &str = "Pas dans le Sac.";
pub const ERR_BUSY: &str = "Un geste est en cours.";
pub const ERR_PAUSED: &str = "En pause.";
pub const ERR_STATE: &str = "Déjà fait.";
pub const ERR_NEEDS_CRAMPONS: &str = "Chaussez d’abord les crampons.";

fn mp() -> &'static MParams {
    &Params::v1().materiel
}

// ---------------------------------------------------------------------------
// The Sac's rows

/// One of the three fixed rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Crampons,
    Piolet,
    Batons,
}

impl Item {
    pub const ALL: [Item; 3] = [Item::Crampons, Item::Piolet, Item::Batons];

    pub fn key(self) -> &'static str {
        match self {
            Item::Crampons => "crampons",
            Item::Piolet => "piolet",
            Item::Batons => "batons",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Item::ALL.into_iter().find(|i| i.key() == key)
    }

    /// « Crampons (paire) ».
    pub fn title(self) -> &'static str {
        match self {
            Item::Crampons => "Crampons (paire)",
            Item::Piolet => "Piolet",
            Item::Batons => "Bâtons (paire)",
        }
    }

    /// Lower-case name in sentences (« crampons, piolet, bâtons »).
    pub fn name(self) -> &'static str {
        match self {
            Item::Crampons => "crampons",
            Item::Piolet => "piolet",
            Item::Batons => "bâtons",
        }
    }

    pub fn default_kg(self) -> f64 {
        let m = &mp().masses_defaut_kg;
        match self {
            Item::Crampons => m.crampons,
            Item::Piolet => m.piolet,
            Item::Batons => m.batons,
        }
    }
}

/// « Emporté » and the mass typed by the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemSac {
    pub emporte: bool,
    pub masse_kg: f64,
    /// US-38: the product name of a catalogue copy (« Petzl Leopard »).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nom: Option<String>,
    /// US-38: the terrains the item is made for (D38-12); `None` (typed
    /// rows, Sacs saved before): every usage, the US-34 behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usages: Option<Usages>,
    /// US-38: the copy of a catalogue entry.
    #[serde(flatten)]
    pub copie: Copie,
}

impl ItemSac {
    /// The usages the matrix reads (every usage when none is given).
    pub fn usages_or_all(&self) -> Usages {
        self.usages.unwrap_or(Usages::ALL)
    }
}

/// US-38: what an item of the catalogue is made for (`usages` ⊂ névé /
/// glacier / pente raide). An item counts as « bon matériel » on its usages
/// only: crampons without `pente_raide` do not lift the US-34 refusal on a
/// steep slope (θ beyond the piolet threshold of the row), crampons without
/// `glacier` do not on a glacier, without `neve` on snow, névé or frozen
/// ground. The thresholds, the refusal and the gestures stay the US-34 ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usages {
    pub neve: bool,
    pub glacier: bool,
    pub pente_raide: bool,
}

impl Default for Usages {
    fn default() -> Self {
        Usages::ALL
    }
}

impl Usages {
    pub const ALL: Usages = Usages {
        neve: true,
        glacier: true,
        pente_raide: true,
    };

    /// From the catalogue keys (`neve`, `glacier`, `pente_raide`).
    pub fn from_keys<S: AsRef<str>>(keys: &[S]) -> Self {
        let has = |k: &str| keys.iter().any(|x| x.as_ref() == k);
        Usages {
            neve: has("neve"),
            glacier: has("glacier"),
            pente_raide: has("pente_raide"),
        }
    }

    /// « névé, glacier, pente raide ».
    pub fn text(self) -> String {
        let mut v = Vec::new();
        if self.neve {
            v.push("névé");
        }
        if self.glacier {
            v.push("glacier");
        }
        if self.pente_raide {
            v.push("pente raide");
        }
        v.join(", ")
    }

    /// The item is good gear for this class at this need.
    pub fn covers(self, class: Class, need: Need) -> bool {
        let terrain = match class {
            Class::Dry => true,
            Class::Glacier => self.glacier,
            Class::Snow | Class::Frozen => self.neve,
        };
        terrain && (need < Need::Piolet || self.pente_raide)
    }
}

/// US-38: the usages of the crampons and the piolet carried (read by the
/// matrix with what is on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GearUsages {
    pub crampons: Usages,
    pub piolet: Usages,
}

/// The « Matériel technique » section of the Sac.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterielSac {
    pub crampons: ItemSac,
    pub piolet: ItemSac,
    pub batons: ItemSac,
}

impl Default for MaterielSac {
    fn default() -> Self {
        let row = |i: Item| ItemSac {
            emporte: false,
            masse_kg: i.default_kg(),
            nom: None,
            usages: None,
            copie: Copie::default(),
        };
        Self {
            crampons: row(Item::Crampons),
            piolet: row(Item::Piolet),
            batons: row(Item::Batons),
        }
    }
}

/// A mass in kg, to the gram.
pub fn grams(kg: f64) -> f64 {
    (kg * 1_000.0).round()
}

fn valid_mass(kg: f64) -> bool {
    kg.is_finite() && (MASS_MIN_KG..=mp().masse_max_kg).contains(&kg)
}

/// « 0,9 » or « 0.90 kg » → kg; `Err` outside 0,01 … 3 kg.
pub fn parse_mass_kg(text: &str) -> Result<f64, &'static str> {
    let t = text
        .trim()
        .trim_end_matches("kg")
        .trim()
        .replace(',', ".")
        .replace(['\u{202f}', '\u{a0}', ' '], "");
    match t.parse::<f64>() {
        Ok(kg) if valid_mass(kg) => Ok(kg),
        _ => Err(ERR_MASS),
    }
}

impl MaterielSac {
    pub fn get(&self, i: Item) -> &ItemSac {
        match i {
            Item::Crampons => &self.crampons,
            Item::Piolet => &self.piolet,
            Item::Batons => &self.batons,
        }
    }

    /// US-38: the usages the matrix reads for the crampons and the piolet.
    pub fn usages(&self) -> GearUsages {
        GearUsages {
            crampons: self.crampons.usages_or_all(),
            piolet: self.piolet.usages_or_all(),
        }
    }

    pub fn get_mut(&mut self, i: Item) -> &mut ItemSac {
        match i {
            Item::Crampons => &mut self.crampons,
            Item::Piolet => &mut self.piolet,
            Item::Batons => &mut self.batons,
        }
    }

    pub fn carried(&self, i: Item) -> bool {
        self.get(i).emporte
    }

    /// The carried items, in the fixed order.
    pub fn carried_items(&self) -> Vec<Item> {
        Item::ALL.into_iter().filter(|&i| self.carried(i)).collect()
    }

    /// Mass of the carried items, g (each to the gram).
    pub fn mass_g(&self) -> f64 {
        Item::ALL
            .into_iter()
            .filter(|&i| self.carried(i))
            .map(|i| grams(self.get(i).masse_kg))
            .sum()
    }

    pub fn is_default(&self) -> bool {
        *self == MaterielSac::default()
    }

    /// The GPX extension value: `crampons,piolet,batons` (empty if none).
    pub fn ext_list(&self) -> String {
        self.carried_items()
            .iter()
            .map(|i| i.key())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Sanitised: a bad mass falls back to the proposed one.
    fn sanitised(mut self) -> Self {
        for i in Item::ALL {
            let row = self.get_mut(i);
            if !valid_mass(row.masse_kg) {
                row.masse_kg = i.default_kg();
            }
        }
        self
    }

    /// From untrusted JSON (`{"crampons": {"emporte", "masse_kg"}, …}`);
    /// missing or broken rows are the defaults, never an error.
    pub fn from_value(v: &serde_json::Value) -> Self {
        let mut out = MaterielSac::default();
        if let Some(o) = v.as_object() {
            for i in Item::ALL {
                if let Some(row) = o.get(i.key()) {
                    let r = out.get_mut(i);
                    if let Some(e) = row.get("emporte").and_then(|x| x.as_bool()) {
                        r.emporte = e;
                    }
                    if let Some(m) = row.get("masse_kg").and_then(|x| x.as_f64()) {
                        r.masse_kg = m;
                    }
                    // US-38: the copy of a catalogue entry (optional).
                    r.nom = row
                        .get("nom")
                        .and_then(|x| x.as_str())
                        .map(|n| n.trim().chars().take(40).collect::<String>())
                        .filter(|n| !n.is_empty());
                    r.usages = row
                        .get("usages")
                        .and_then(|x| serde_json::from_value::<Usages>(x.clone()).ok());
                    r.copie = serde_json::from_value::<Copie>(row.clone()).unwrap_or_default();
                }
            }
        }
        out.sanitised()
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    pub fn to_local_json(&self) -> String {
        serde_json::json!({ "version": LOCAL_VERSION, "materiel": self.to_value() }).to_string()
    }

    /// `None` for a broken text or another version.
    pub fn from_local_json(text: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        if v.get("version").and_then(|x| x.as_u64()) != Some(u64::from(LOCAL_VERSION)) {
            return None;
        }
        Some(Self::from_value(v.get("materiel")?))
    }

    /// The gear of a `public.sac` row read back: `None` when the column is
    /// missing (migration not applied) or null.
    pub fn from_row(row: &serde_json::Value) -> Option<Self> {
        let v = row.get(COLUMN)?;
        (!v.is_null()).then(|| Self::from_value(v))
    }
}

/// Adds the gear to a `public.sac` row being saved (`SacRow::to_json_with`).
pub fn add_to_row(row: &mut serde_json::Value, m: &MaterielSac) {
    if let Some(o) = row.as_object_mut() {
        o.insert(COLUMN.to_string(), m.to_value());
    }
}

// ---------------------------------------------------------------------------
// Classes and θ

/// The winter class fixed before the start (no weather).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Winter {
    #[default]
    None,
    /// The US-25 `snow` surface (OSM).
    Snow,
    /// A névé of the model (US-21 Relief rule).
    Neve,
    /// Inside an OSM `natural=glacier`.
    Glacier,
}

/// What the profile carries per metre (and the cache per cell).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    pub winter: Winter,
    /// Steepest terrain slope, degrees (gradient smoothed over 25 m).
    pub theta_deg: f64,
}

/// θ at `(x, y)`: the DEM gradient by central differences over ± half the
/// smoothing length (12,5 m), degrees. Missing heights give 0.
pub fn theta_at(x: f64, y: f64, height: &dyn Fn(f64, f64) -> Option<f64>) -> f64 {
    let half = mp().theta_lissage_m / 2.0;
    let (Some(e), Some(w), Some(n), Some(s)) = (
        height(x + half, y),
        height(x - half, y),
        height(x, y + half),
        height(x, y - half),
    ) else {
        return 0.0;
    };
    let gx = (e - w) / (2.0 * half);
    let gy = (n - s) / (2.0 * half);
    gx.hypot(gy).atan().to_degrees()
}

/// The US-21 placement environment reduced to the ground and the flags
/// (no photo: the Relief rule; no exclusion corridor).
struct ReliefEnv<'a> {
    height: &'a dyn Fn(f64, f64) -> Option<f64>,
    flags: AreaFlags,
}

impl PlacementEnv for ReliefEnv<'_> {
    fn ground(&self, x: f64, y: f64) -> Option<f32> {
        (self.height)(x, y).map(|h| h as f32)
    }
    fn photo(&self, _x: f64, _y: f64) -> Option<PhotoSample> {
        None
    }
    fn areas(&self, _x: f64, _y: f64) -> AreaFlags {
        self.flags
    }
    fn exclusion(&self, _x: f64, _y: f64) -> f32 {
        1.0
    }
}

/// The névé of the model: the US-21 Relief rule (effective altitude, slope,
/// aspect, concavity) at least `neve_seuil_probabilite` (0,5). Never on a
/// glacier or a lake.
pub fn neve_at(x: f64, y: f64, height: &dyn Fn(f64, f64) -> Option<f64>, flags: AreaFlags) -> bool {
    let env = ReliefEnv { height, flags };
    let Some(t) = terrain_at(&env, x, y) else {
        return false;
    };
    let probe = crate::vegetation::spec::NEVE_CONCAVITY_PROBE_M;
    let around: Vec<f32> = [(probe, 0.0), (-probe, 0.0), (0.0, probe), (0.0, -probe)]
        .iter()
        .filter_map(|(dx, dy)| env.ground(x + dx, y + dy))
        .collect();
    let concavity = if around.is_empty() {
        0.0
    } else {
        t.h - around.iter().sum::<f32>() / around.len() as f32
    };
    f64::from(neve_probability(
        PhotoRule::Relief,
        None,
        flags,
        &t,
        concavity,
    )) >= mp().neve_seuil_probabilite
}

/// The class and θ at a point: glacier first, then the OSM snow surface,
/// then the model's névé.
pub fn ground_at(
    x: f64,
    y: f64,
    height: &dyn Fn(f64, f64) -> Option<f64>,
    flags: AreaFlags,
    snow_surface: bool,
) -> Ground {
    let theta_deg = theta_at(x, y, height);
    let winter = if flags.glacier {
        Winter::Glacier
    } else if flags.water {
        Winter::None
    } else if snow_surface {
        Winter::Snow
    } else if neve_at(x, y, height, flags) {
        Winter::Neve
    } else {
        Winter::None
    };
    Ground { winter, theta_deg }
}

/// The ground around the runner by 2 m cells, computed once per cell (the
/// manual Réaliste reads it every frame).
#[derive(Clone, Debug, Default)]
pub struct GroundCache {
    cells: std::collections::HashMap<(i64, i64), Ground>,
}

pub const CACHE_CELL_M: f64 = 2.0;
const CACHE_MAX: usize = 8_192;

impl GroundCache {
    pub fn clear(&mut self) {
        self.cells.clear();
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// The ground of the cell of `(x, y)` (sampled at its centre).
    pub fn get(&mut self, x: f64, y: f64, sample: &dyn Fn(f64, f64) -> Ground) -> Ground {
        let key = (
            (x / CACHE_CELL_M).floor() as i64,
            (y / CACHE_CELL_M).floor() as i64,
        );
        if let Some(g) = self.cells.get(&key) {
            return *g;
        }
        if self.cells.len() >= CACHE_MAX {
            self.cells.clear();
        }
        let cx = (key.0 as f64 + 0.5) * CACHE_CELL_M;
        let cy = (key.1 as f64 + 0.5) * CACHE_CELL_M;
        let g = sample(cx, cy);
        self.cells.insert(key, g);
        g
    }
}

// ---------------------------------------------------------------------------
// Weather at a point and the matrix

/// What the matrix reads from the weather at one altitude.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wx {
    pub t_c: f64,
    /// Recent precipitation (rain or snow): the ground is wet.
    pub wet_ground: bool,
    /// Fresh snow at this altitude (above the 0 °C isotherm).
    pub fresh_snow: bool,
}

/// The weather of the cell brought to `z` (US-30 rules).
pub fn wx_at(v: &CellValues, z: f64) -> Wx {
    let meteo = MeteoParams::v1();
    let grip = grip_at(meteo, v, z);
    Wx {
        t_c: temperature_at(meteo, v.t_c, v.elevation_m, z),
        wet_ground: grip.wet || grip.fresh_snow,
        fresh_snow: grip.fresh_snow,
    }
}

/// The row of the matrix that applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Class {
    /// Trail, rock, scree not frozen: US-25 / US-30 unchanged.
    #[default]
    Dry,
    /// Snow not frozen (névé, fresh snow, OSM snow).
    Snow,
    /// Hard snow or verglas.
    Frozen,
    Glacier,
}

impl Class {
    pub fn key(self) -> &'static str {
        match self {
            Class::Dry => "aucune",
            Class::Snow => "neige",
            Class::Frozen => "gele",
            Class::Glacier => "glacier",
        }
    }

    fn row(self, p: &MParams) -> Option<MaterielRow> {
        match self {
            Class::Dry => None,
            Class::Snow => Some(p.seuils.neige),
            Class::Frozen => Some(p.seuils.gele),
            Class::Glacier => Some(p.seuils.glacier),
        }
    }
}

/// How the class is named in the HUD and the pills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Label {
    #[default]
    None,
    Glacier,
    /// OSM snow.
    Neige,
    NeigeFraiche,
    /// The model's névé (« névé (modèle) »).
    Neve,
    NeigeDure,
    Verglas,
}

impl Label {
    pub fn text(self) -> &'static str {
        match self {
            Label::None => "",
            Label::Glacier => "glacier",
            Label::Neige => "neige",
            Label::NeigeFraiche => "neige fraîche",
            Label::Neve => "névé (modèle)",
            Label::NeigeDure => "neige dure",
            Label::Verglas => "verglas",
        }
    }

    /// In the pill titles and alerts (« glacier 14° », « neige 34° »).
    pub fn short(self) -> &'static str {
        match self {
            Label::Neve | Label::NeigeFraiche => "neige",
            l => l.text(),
        }
    }
}

/// The effective class: glacier always (ice); snow (static, or fresh at
/// this altitude) frozen or not; verglas on wet ground at T ≤ 0 °C.
pub fn classify(p: &MParams, g: Ground, wx: Option<Wx>) -> (Class, Label) {
    if g.winter == Winter::Glacier {
        return (Class::Glacier, Label::Glacier);
    }
    let cold = wx.is_some_and(|w| w.t_c <= p.gel_t_max_c);
    let fresh = wx.is_some_and(|w| w.fresh_snow);
    let wet = wx.is_some_and(|w| w.wet_ground);
    let snow = g.winter != Winter::None || fresh;
    if snow {
        let label = match g.winter {
            Winter::Snow => Label::Neige,
            Winter::Neve => Label::Neve,
            _ => Label::NeigeFraiche,
        };
        return (if cold { Class::Frozen } else { Class::Snow }, label);
    }
    if cold && wet {
        return (Class::Frozen, Label::Verglas);
    }
    (Class::Dry, Label::None)
}

/// What a point asks of a runner without gear.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    #[default]
    None,
    /// Between « ralenti » and « crampons requis ».
    Slowed,
    Crampons,
    /// Crampons and piolet.
    Piolet,
}

impl Need {
    pub fn key(self) -> &'static str {
        match self {
            Need::None => "aucun",
            Need::Slowed => "ralenti",
            Need::Crampons => "crampons",
            Need::Piolet => "crampons-piolet",
        }
    }

    /// Requires gear (beyond the first threshold).
    pub fn requires(self) -> bool {
        self >= Need::Crampons
    }
}

/// The need of θ on a row: `> piolet` → Piolet, `> crampons` → Crampons,
/// `> ralenti` (or a « dès 0° » row) → Slowed.
pub fn need_of(row: Option<MaterielRow>, theta_deg: f64) -> Need {
    let Some(r) = row else {
        return Need::None;
    };
    if theta_deg > r.piolet_deg {
        Need::Piolet
    } else if theta_deg > r.crampons_deg {
        Need::Crampons
    } else if theta_deg > r.ralenti_deg || r.ralenti_deg <= 0.0 {
        Need::Slowed
    } else {
        Need::None
    }
}

/// US-37: what a point asks of a runner without gear, without weather
/// (the router's exclusion: glacier, snow and névés at their θ).
pub fn need_at(p: &MParams, g: Ground) -> Need {
    let (c, _) = classify(p, g, None);
    need_of(c.row(p), g.theta_deg)
}

/// What the runner has on: crampons on the feet, piolet or bâtons in hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Equip {
    pub crampons: bool,
    pub piolet: bool,
    pub batons: bool,
    /// US-38: the usages of the items carried (every usage by default).
    pub usages: GearUsages,
}

/// What a blocked step lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Crampons,
    Piolet,
    Both,
}

impl Missing {
    pub fn items(self) -> &'static [Item] {
        match self {
            Missing::Crampons => &[Item::Crampons],
            Missing::Piolet => &[Item::Piolet],
            Missing::Both => &[Item::Crampons, Item::Piolet],
        }
    }

    /// « Crampons requis », « Piolet requis », « Crampons et piolet requis ».
    pub fn title(self) -> &'static str {
        match self {
            Missing::Crampons => "Crampons requis",
            Missing::Piolet => "Piolet requis",
            Missing::Both => "Crampons et piolet requis",
        }
    }

    /// Lower case, in the alerts and the GPX description.
    pub fn lower(self) -> &'static str {
        match self {
            Missing::Crampons => "crampons requis",
            Missing::Piolet => "piolet requis",
            Missing::Both => "crampons et piolet requis",
        }
    }
}

/// The matrix at one point for one equipment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Impact {
    pub class: Class,
    pub label: Label,
    pub theta_deg: f64,
    /// What the point asks without gear.
    pub need: Need,
    /// Added to `m_tech` (« sans matériel », or +0,15 in crampons off snow).
    pub extra_m_tech: f64,
    /// Replaces the descent cap, m/s.
    pub v_max: Option<f64>,
    pub walk_only: bool,
    /// The step into this point is refused (what is missing).
    pub missing: Option<Missing>,
    /// Frozen ground without crampons (« progression précaire »).
    pub precarious: bool,
}

impl Impact {
    pub fn blocked(&self) -> bool {
        self.missing.is_some()
    }
}

/// The impact matrix (module doc). Pure, no allocation.
pub fn evaluate(p: &MParams, g: Ground, wx: Option<Wx>, e: Equip) -> Impact {
    let (class, label) = classify(p, g, wx);
    let theta = g.theta_deg;
    let need = need_of(class.row(p), theta);
    // US-38: an item counts on its usages only (crampons without
    // `pente_raide` on a steep slope are as if absent for the refusal).
    let e = Equip {
        crampons: e.crampons && e.usages.crampons.covers(class, need),
        piolet: e.piolet && e.usages.piolet.covers(class, need),
        ..e
    };
    let mut out = Impact {
        class,
        label,
        theta_deg: theta,
        need,
        ..Impact::default()
    };
    if e.crampons {
        // Walking in crampons, 1,2 m/s up and down; off snow and ice +0,15.
        out.walk_only = true;
        out.v_max = Some(p.crampons.v_max_mps);
        if class == Class::Dry {
            out.extra_m_tech = p.crampons.hors_neige;
        }
        if need == Need::Piolet && !e.piolet {
            out.missing = Some(Missing::Piolet);
        }
        return out;
    }
    if need >= Need::Slowed {
        out.extra_m_tech = class.row(p).map_or(0.0, |r| r.malus);
        out.v_max = Some(p.sans.v_max_mps);
    }
    out.precarious = class == Class::Frozen;
    if out.precarious {
        out.extra_m_tech = out.extra_m_tech.max(p.precaire.malus);
        out.v_max = Some(p.precaire.v_max_mps.min(out.v_max.unwrap_or(f64::INFINITY)));
    }
    out.missing = match need {
        Need::Crampons => Some(Missing::Crampons),
        Need::Piolet if e.piolet => Some(Missing::Crampons),
        Need::Piolet => Some(Missing::Both),
        _ => None,
    };
    out
}

/// The step refusal (D34-7): a step into a point whose gear is missing is
/// refused — unless the runner already stands on such a point (a freeze
/// under the feet, D34-8) and does not go toward a steeper one: then it is
/// the précarious progression. The US-22 50° rule is checked before, by the
/// caller, and stays prioritary.
pub fn step_allowed(here: &Impact, target: &Impact) -> bool {
    match target.missing {
        None => true,
        Some(_) => here.missing.is_some() && target.theta_deg <= here.theta_deg + 1e-9,
    }
}

// ---------------------------------------------------------------------------
// Gestures

/// One gesture (all standing still).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Chausser,
    Dechausser,
    /// Piolet in hand: the bâtons go to the pack in the same gesture.
    SortirPiolet,
    /// Piolet to the pack; `batons`: the bâtons come out in the same
    /// gesture (the autoplay's rule).
    RangerPiolet {
        batons: bool,
    },
    SortirBatons,
    RangerBatons,
}

impl Gesture {
    pub fn key(self) -> &'static str {
        match self {
            Gesture::Chausser => "chausser",
            Gesture::Dechausser => "dechausser",
            Gesture::SortirPiolet => "sortir-piolet",
            Gesture::RangerPiolet { .. } => "ranger-piolet",
            Gesture::SortirBatons => "sortir-batons",
            Gesture::RangerBatons => "ranger-batons",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "chausser" => Gesture::Chausser,
            "dechausser" => Gesture::Dechausser,
            "sortir-piolet" => Gesture::SortirPiolet,
            "ranger-piolet" => Gesture::RangerPiolet { batons: false },
            "sortir-batons" => Gesture::SortirBatons,
            "ranger-batons" => Gesture::RangerBatons,
            _ => return None,
        })
    }

    pub fn item(self) -> Item {
        match self {
            Gesture::Chausser | Gesture::Dechausser => Item::Crampons,
            Gesture::SortirPiolet | Gesture::RangerPiolet { .. } => Item::Piolet,
            Gesture::SortirBatons | Gesture::RangerBatons => Item::Batons,
        }
    }

    /// Duration, s (`materiel.gestes_s`).
    pub fn duration_s(self) -> f64 {
        let g = &mp().gestes_s;
        match self {
            Gesture::Chausser => g.chausser,
            Gesture::Dechausser => g.dechausser,
            Gesture::SortirPiolet | Gesture::RangerPiolet { .. } => g.piolet,
            Gesture::SortirBatons | Gesture::RangerBatons => g.batons,
        }
    }

    /// The verb (« Chausser », « Sortir le piolet »…).
    pub fn verb(self) -> &'static str {
        match self {
            Gesture::Chausser => "Chausser",
            Gesture::Dechausser => "Déchausser",
            Gesture::SortirPiolet => "Sortir le piolet",
            Gesture::RangerPiolet { .. } => "Ranger le piolet",
            Gesture::SortirBatons => "Sortir les bâtons",
            Gesture::RangerBatons => "Ranger les bâtons",
        }
    }

    /// The gesture in progress (« Chaussage · 1:12 restante »).
    pub fn progress_noun(self) -> &'static str {
        match self {
            Gesture::Chausser => "Chaussage",
            Gesture::Dechausser => "Déchaussage",
            Gesture::SortirPiolet => "Piolet en main",
            Gesture::RangerPiolet { .. } => "Piolet rangé",
            Gesture::SortirBatons => "Bâtons en main",
            Gesture::RangerBatons => "Bâtons rangés",
        }
    }

    /// The state after the gesture.
    pub fn apply(self, e: &mut Equip) {
        match self {
            Gesture::Chausser => e.crampons = true,
            Gesture::Dechausser => e.crampons = false,
            Gesture::SortirPiolet => {
                e.piolet = true;
                e.batons = false;
            }
            Gesture::RangerPiolet { batons } => {
                e.piolet = false;
                if batons {
                    e.batons = true;
                }
            }
            Gesture::SortirBatons => {
                e.batons = true;
            }
            Gesture::RangerBatons => e.batons = false,
        }
    }

    /// Whether the gesture changes something for `e`.
    pub fn useful(self, e: Equip) -> bool {
        match self {
            Gesture::Chausser => !e.crampons,
            Gesture::Dechausser => e.crampons,
            Gesture::SortirPiolet => !e.piolet,
            Gesture::RangerPiolet { .. } => e.piolet,
            Gesture::SortirBatons => !e.batons && !e.piolet,
            Gesture::RangerBatons => e.batons,
        }
    }
}

/// « 2 min », « 1 min », « 15 s », « 2 min 15 ».
pub fn duration_text(s: f64) -> String {
    let s = s.round().max(0.0) as u64;
    match (s / 60, s % 60) {
        (0, r) => format!("{r}\u{a0}s"),
        (m, 0) => format!("{m}\u{a0}min"),
        (m, r) => format!("{m}\u{a0}min\u{a0}{r:02}"),
    }
}

/// « 1:12 » left.
pub fn left_text(s: f64) -> String {
    let s = s.ceil().max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The gestures that put on what `missing` lacks, for `e`.
pub fn gestures_for(missing: Missing, e: Equip) -> Vec<Gesture> {
    let mut out = Vec::new();
    if matches!(missing, Missing::Crampons | Missing::Both) && !e.crampons {
        out.push(Gesture::Chausser);
    }
    if matches!(missing, Missing::Piolet | Missing::Both) && !e.piolet {
        out.push(Gesture::SortirPiolet);
    }
    out
}

/// « Chausser (2 min) », « Sortir le piolet (15 s) », « Chausser et sortir
/// le piolet · 2 min 15 ».
pub fn gestures_label(gs: &[Gesture]) -> String {
    let total: f64 = gs.iter().map(|g| g.duration_s()).sum();
    match gs {
        [] => String::new(),
        [g] => format!("{} ({})", g.verb(), duration_text(total)),
        [Gesture::Chausser, Gesture::SortirPiolet] => {
            format!("Chausser et sortir le piolet · {}", duration_text(total))
        }
        _ => format!(
            "{} · {}",
            gs.iter()
                .map(|g| g.verb())
                .collect::<Vec<_>>()
                .join(" puis "),
            duration_text(total)
        ),
    }
}

/// A gesture done, for the bilan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GestureLog {
    /// Clock of the run at its start, s.
    pub at_s: f64,
    pub gesture: Gesture,
    pub duration_s: f64,
    pub auto: bool,
}

/// The run's gear (a snapshot of the Sac's section): what is on, the
/// gesture in progress and the ones queued, the counters of the bilan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearRun {
    pub sac: MaterielSac,
    pub equip: Equip,
    /// The gesture in progress and the seconds left.
    pub current: Option<(Gesture, f64)>,
    pub queue: Vec<Gesture>,
    /// Seconds of the run (unpaused ticks).
    pub clock_s: f64,
    pub crampons_s: f64,
    pub precarious_s: f64,
    pub log: Vec<GestureLog>,
}

impl GearRun {
    pub fn new(sac: MaterielSac) -> Self {
        let equip = Equip {
            usages: sac.usages(),
            ..Equip::default()
        };
        Self {
            sac,
            equip,
            ..Self::default()
        }
    }

    /// Something is carried (the model is visible).
    pub fn any(&self) -> bool {
        !self.sac.carried_items().is_empty()
    }

    /// Every carried item, worn or packed, g.
    pub fn carried_g(&self) -> f64 {
        self.sac.mass_g()
    }

    pub fn busy(&self) -> bool {
        self.current.is_some()
    }

    /// Seconds left in the gesture in progress and the queued ones.
    pub fn left_s(&self) -> f64 {
        self.current.map_or(0.0, |c| c.1) + self.queue.iter().map(|g| g.duration_s()).sum::<f64>()
    }

    /// Whether `g` can start now (carried, useful, consistent).
    pub fn check(&self, g: Gesture) -> Result<(), &'static str> {
        if !self.sac.carried(g.item()) {
            return Err(ERR_NOT_CARRIED);
        }
        if self.busy() {
            return Err(ERR_BUSY);
        }
        if !g.useful(self.equip) {
            return Err(ERR_STATE);
        }
        Ok(())
    }

    /// The Sac's section changed (the switch « Emporté », a mass): the run
    /// carries the new items; an item left at home is no longer on.
    pub fn follow(&mut self, sac: MaterielSac) {
        if !sac.crampons.emporte {
            self.equip.crampons = false;
        }
        if !sac.piolet.emporte {
            self.equip.piolet = false;
        }
        if !sac.batons.emporte {
            self.equip.batons = false;
        }
        self.equip.usages = sac.usages();
        self.sac = sac;
    }

    /// Starts the gestures in order (one standing stop, their durations
    /// summed). Returns the total, s.
    pub fn start(&mut self, gs: &[Gesture], auto: bool) -> Result<f64, &'static str> {
        let Some((&first, rest)) = gs.split_first() else {
            return Err(ERR_STATE);
        };
        if self.busy() {
            return Err(ERR_BUSY);
        }
        // Check the whole sequence on the state it would reach.
        let mut e = self.equip;
        for &g in gs {
            if !self.sac.carried(g.item()) {
                return Err(ERR_NOT_CARRIED);
            }
            if !g.useful(e) {
                return Err(ERR_STATE);
            }
            g.apply(&mut e);
        }
        let mut at = self.clock_s;
        for &g in gs {
            self.log.push(GestureLog {
                at_s: at,
                gesture: g,
                duration_s: g.duration_s(),
                auto,
            });
            at += g.duration_s();
        }
        self.current = Some((first, first.duration_s()));
        self.queue = rest.to_vec();
        Ok(gs.iter().map(|g| g.duration_s()).sum())
    }

    /// One unpaused tick: the gesture advances; done, it applies and the
    /// next one starts. The time in crampons counts.
    pub fn tick(&mut self, dt: f64) {
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        self.clock_s += dt;
        if self.equip.crampons {
            self.crampons_s += dt;
        }
        let mut left = dt;
        while let Some((g, t)) = self.current {
            if t > left + 1e-9 {
                self.current = Some((g, t - left));
                break;
            }
            left -= t;
            g.apply(&mut self.equip);
            self.current = if self.queue.is_empty() {
                None
            } else {
                let n = self.queue.remove(0);
                Some((n, n.duration_s()))
            };
        }
    }

    /// HUD and Sac state of an item: « au sac », « aux pieds », « en main ».
    pub fn place(&self, i: Item) -> &'static str {
        match i {
            Item::Crampons if self.equip.crampons => "aux pieds",
            Item::Piolet if self.equip.piolet => "en main",
            Item::Batons if self.equip.batons => "en main",
            _ => "au sac",
        }
    }

    /// The carried items absent from `missing` (what a blocked step lacks
    /// and the Sac does not hold).
    pub fn absent(&self, missing: Missing) -> Vec<Item> {
        missing
            .items()
            .iter()
            .copied()
            .filter(|i| !self.sac.carried(*i))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Texts

/// The HUD status line: « glacier · 31° · gelé · crampons aux pieds ·
/// piolet au sac · bâtons en main »; during a gesture « Chaussage · 1:12
/// restante ». Empty when nothing is carried on dry ground.
pub fn status_line(imp: &Impact, gear: &GearRun) -> String {
    let (a, t, b) = status_parts(imp, gear);
    format!("{a}{t}{b}")
}

/// [`status_line`] in three parts: the class (« glacier · »), θ (« 31° »,
/// in accent when refused) and the rest.
pub fn status_parts(imp: &Impact, gear: &GearRun) -> (String, String, String) {
    let mut rest: Vec<String> = Vec::new();
    let (head, theta) = if imp.class != Class::Dry {
        if imp.class == Class::Frozen && imp.label != Label::Verglas {
            rest.push("gelé".into());
        }
        (
            format!("{} · ", imp.label.text()),
            format!("{:.0}°", imp.theta_deg),
        )
    } else {
        (String::new(), String::new())
    };
    if let Some((g, t)) = gear.current {
        let left = t + gear.queue.iter().map(|q| q.duration_s()).sum::<f64>();
        rest.push(format!(
            "{} · {} restante",
            g.progress_noun(),
            left_text(left)
        ));
    }
    for i in gear.sac.carried_items() {
        rest.push(format!("{} {}", i.name(), gear.place(i)));
    }
    let mut tail = rest.join(" · ");
    if !theta.is_empty() && !tail.is_empty() {
        tail.insert_str(0, " · ");
    }
    (head, theta, tail)
}

/// The class in a title or an alert: « glacier », « neige », « neige
/// dure » (frozen snow), « verglas ».
pub fn class_name(class: Class, label: Label) -> &'static str {
    if class == Class::Frozen && label != Label::Verglas {
        Label::NeigeDure.text()
    } else {
        label.short()
    }
}

/// The blocking pill's title: « Crampons requis · glacier 14° ».
pub fn block_title(missing: Missing, class: Class, label: Label, theta_deg: f64) -> String {
    format!(
        "{} · {} {:.0}°",
        missing.title(),
        class_name(class, label),
        theta_deg
    )
}

/// Line 2 without the gear in the Sac: « Pas de crampons dans le Sac ·
/// faites demi-tour ».
pub fn absent_text(absent: &[Item]) -> String {
    let what = match absent {
        [Item::Crampons] => "Pas de crampons",
        [Item::Piolet] => "Pas de piolet",
        _ => "Ni crampons ni piolet",
    };
    format!("{what} dans le Sac · faites demi-tour")
}

/// The approach pill: « Glacier dans 150 m · crampons requis au-delà de
/// 10° » (or « … crampons et piolet requis au-delà de 30° »).
pub fn approach_text(p: &MParams, class: Class, label: Label, need: Need, dist_m: f64) -> String {
    let row = class.row(p);
    let (what, deg) = match (need, row) {
        (Need::Piolet, Some(r)) => ("crampons et piolet requis", r.piolet_deg),
        (_, Some(r)) => ("crampons requis", r.crampons_deg),
        _ => ("crampons requis", 0.0),
    };
    let name = class_name(class, label);
    let mut cap = name.chars();
    let name = match cap.next() {
        Some(c) => c.to_uppercase().collect::<String>() + cap.as_str(),
        None => String::new(),
    };
    let d = ((dist_m / 10.0).round() * 10.0).max(10.0);
    format!("{name} dans {d:.0}\u{202f}m · {what} au-delà de {deg:.0}°")
}

/// Mass, « 1,8 kg ».
pub fn kg_text(g: f64) -> String {
    format!("{}\u{202f}kg", crate::sortie::text::comma(g / 1_000.0, 1))
}

/// « crampons, piolet, bâtons ».
pub fn items_text(items: &[Item]) -> String {
    items
        .iter()
        .map(|i| i.name())
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------------------
// Routes (Découvrir badge, itinerary hint)

/// The gear a route asks: always (glacier, névé), and with the weather.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteNeed {
    /// Without any freeze: glacier, névé, snow.
    pub always: Need,
    /// With the frozen state of the chosen weather at the start.
    pub weather: Need,
}

impl RouteNeed {
    pub fn max(self) -> Need {
        self.always.max(self.weather)
    }

    /// The badge: « Crampons », « Crampons + piolet », « Crampons selon
    /// météo »; `None` when nothing is required.
    pub fn badge(self) -> Option<&'static str> {
        match (self.always, self.weather) {
            (Need::Piolet, _) => Some("Crampons + piolet"),
            (Need::Crampons, Need::Piolet) => Some("Crampons + piolet"),
            (Need::Crampons, _) => Some("Crampons"),
            (_, w) if w.requires() => Some("Crampons selon météo"),
            _ => None,
        }
    }

    /// Items of the Sac missing for this route.
    pub fn missing_items(self, sac: &MaterielSac) -> Vec<Item> {
        let mut out = Vec::new();
        let n = self.max();
        if n.requires() && !sac.crampons.emporte {
            out.push(Item::Crampons);
        }
        if n == Need::Piolet && !sac.piolet.emporte {
            out.push(Item::Piolet);
        }
        out
    }
}

/// A sampled point of a route: its ground and its height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoutePoint {
    pub ground: Ground,
    pub h: f64,
}

/// The need of a route from its sampled points and the weather values at
/// the start (`None`: no weather, no freeze).
pub fn route_need(points: &[RoutePoint], weather: Option<&CellValues>) -> RouteNeed {
    let p = mp();
    let mut out = RouteNeed::default();
    for q in points {
        let (c, _) = classify(p, q.ground, None);
        out.always = out.always.max(need_of(c.row(p), q.ground.theta_deg));
        if let Some(v) = weather {
            let (c, _) = classify(p, q.ground, Some(wx_at(v, q.h)));
            out.weather = out.weather.max(need_of(c.row(p), q.ground.theta_deg));
        }
    }
    out
}

/// The filter « Matériel technique » of Découvrir (strict, decision 6.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GearFilter {
    #[default]
    All,
    /// « aucun »: no gear required.
    Aucun,
    /// At most crampons.
    Crampons,
    /// Crampons and piolet (any route).
    CramponsPiolet,
}

impl GearFilter {
    pub const ALL: [GearFilter; 4] = [
        GearFilter::All,
        GearFilter::Aucun,
        GearFilter::Crampons,
        GearFilter::CramponsPiolet,
    ];

    pub fn key(self) -> &'static str {
        match self {
            GearFilter::All => "tous",
            GearFilter::Aucun => "aucun",
            GearFilter::Crampons => "crampons",
            GearFilter::CramponsPiolet => "crampons-piolet",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        GearFilter::ALL.into_iter().find(|f| f.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            GearFilter::All => "Tous",
            GearFilter::Aucun => "Aucun",
            GearFilter::Crampons => "Crampons",
            GearFilter::CramponsPiolet => "Crampons et piolet",
        }
    }

    pub fn passes(self, need: Need) -> bool {
        match self {
            GearFilter::All | GearFilter::CramponsPiolet => true,
            GearFilter::Aucun => !need.requires(),
            GearFilter::Crampons => need <= Need::Crampons,
        }
    }
}

/// « Glacier d'Aneto : crampons au-delà de 10°, crampons et piolet au-delà
/// de 30° »: the hint lines of the Sac for a followed route.
pub fn route_hint_lines(p: &MParams, classes: &[Class]) -> Vec<String> {
    let mut out = Vec::new();
    for c in [Class::Glacier, Class::Snow, Class::Frozen] {
        if !classes.contains(&c) {
            continue;
        }
        let Some(r) = c.row(p) else { continue };
        let name = match c {
            Class::Glacier => "Glacier",
            Class::Snow => "Neige et névés",
            _ => "Sol gelé",
        };
        out.push(format!(
            "{name} : crampons au-delà de {:.0}°, crampons et piolet au-delà de {:.0}°",
            r.crampons_deg, r.piolet_deg
        ));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests;
