//! « Hydratation » (US-29): the water the runner carries (containers typed
//! by the user in the Eau column of the Sac), the sweat loss, the fluid
//! balance of the Réaliste, its effect on the drift and, beyond a published
//! threshold, on the intensity cap. Pure, native, tested.
//!
//! **Sweat (no invented universal formula).**
//! `sueur (L/h) = taux_profil × g_T × g_I × g_V`, each factor equal to 1 in
//! the conditions the rate was measured in (page US-29):
//! * `taux_profil`: the profile's rate (0,3–3,0 L/h), else 1,0 L/h marked
//!   « à mesurer » (PO 6.10, middle of the published 0,5–2,0 L/h range,
//!   ACSM, Sawka et al. 2007);
//! * `g_T = forme_T(T) / forme_T(T_mesure)`, piecewise linear in the
//!   apparent temperature at the runner (US-30 `Conditions::apparent_c`,
//!   Steadman: it carries the humidity), floored and capped;
//! * `g_I = forme_I(f) / forme_I(f_mesure)`, piecewise linear in the
//!   intensity `f` (share of VO2R), with a low resting floor (standing, the
//!   intensity falls to 0 in 60 s);
//! * `g_V`: the clothing (US-31, [`super::thermique`]): 1 in the thermal
//!   states Confort and Froid and without clothing; above 1 in « Chaud »
//!   ([`Hydration::g_v_clothing`], times the parameter `g_v` = 1).
//!
//! The shapes are named designer hypotheses in `modele-physio.v1.json`
//! (`hydratation.g_t`, `hydratation.g_i`), recalibrable without code.
//! Planned evolution: the required sweat rate of the PHS model (ISO 7933)
//! within its domain.
//!
//! **Balance.** 1 L = 1 kg. `déficit = max(0, perdu − bu) / masse`: drinking
//! more than the loss creates no surplus (hyponatraemia and electrolytes are
//! out of scope, said in the help). A gorgée counts at once (no gastric
//! emptying delay, hypothesis). Paused time is never counted (the Réaliste
//! does not tick while paused).
//!
//! **Drift (Hamilton et al. 1991).** `d_ref` is interpolated linearly
//! between +5 % / 100 min (full replacement, `bu ≥ perdu`) and +10 % (nothing
//! drunk) by the replaced share `bu / perdu` (clamped 0–1; nothing lost yet
//! counts as full replacement). The factor `d_ref / 5 % ∈ [1, 2]`
//! multiplies the US-25 drift and the US-30 heat factor
//! ([`combined_drift_scale`]). The HR-per-%-of-mass coefficient of Montain
//! and Coyle 1992 is not used until extracted from the article.
//!
//! **Cap.** [`super::model::dehydration_cap`]: none up to −2 % of body
//! mass, then 3 % of VO2R per extra point (hypothesis; threshold after
//! Sawka 2007 and Cheuvront and Kenefick 2014).
//!
//! US-31 « Vêtements » (done): `g_V` from the clothing
//! ([`sweat_factors_with`], fed by `Realiste::step` from
//! [`super::thermique::Thermal::g_v`]); the stronger drift in « Chaud »
//! flows through this balance only (more sweat → lower replaced share →
//! higher fluid drift factor). The clothing mass joins `Sac::mass_g` and the
//! live carried mass.
//!
//! Extension points (not implemented here):
//! * US-32 « Sortie, autoplay » (implemented in `crate::sortie::sim`): the « Boire » (every 15 min, at most the
//!   loss since the last gorgée) and « Remplir » (potable, 15 m) automatic
//!   policies call [`Hydration::drink`] and [`Hydration::refill`]; the
//!   bilan's « temps au-delà de −2 % » is [`Hydration::beyond_s`].
//!
//! Nothing here is ever broadcast by the multiplayer (US-24).

use serde::{Deserialize, Serialize};

use super::model::{dehydration_cap, Zones};
use super::params::{Hydratation as HParams, Params};
use super::profile::{parse_number, Profile};
use crate::catalogue::copie::Copie;

/// Limits of a container (the form, the load and the migration agree).
pub const NAME_MAX_CHARS: usize = 40;
pub const CAPACITY_L: (f64, f64) = (0.1, 3.0);
pub const QTY: (u32, u32) = (1, 9);
pub const EMPTY_MASS_G: (f64, f64) = (0.0, 1_000.0);
pub const MAX_CONTENANTS: usize = 10;

pub const ERR_NAME: &str = "Nom requis, 40 caractères au plus.";
pub const ERR_CAPACITY: &str = "Contenance : de 0,1 à 3,0 L.";
pub const ERR_QTY: &str = "Quantité : un nombre entier de 1 à 9.";
pub const ERR_EMPTY_MASS: &str = "Masse à vide : de 0 à 1 000 g (ou vide).";
pub const ERR_FULL: &str = "Le sac contient déjà 10 contenants.";

pub const ERR_NO_CONTAINER: &str = "Aucun contenant d’eau dans le sac.";
pub const ERR_EMPTY: &str = "Contenants vides : remplissez à un point d’eau.";
pub const ERR_ALREADY_FULL: &str = "Contenants déjà pleins.";
pub const ERR_PAUSED: &str = "En pause : reprenez (Espace).";
pub const ERR_TOO_FAR: &str = "Aucun point d’eau à 15 m.";
pub const ERR_NO_FILTER: &str = "Aucun filtre dans le sac.";

fn yes() -> bool {
    true
}

/// One line of the Eau column, as typed by the user (« Flasque × 2 ·
/// 0,5 L chacune · pleines »). No default mass is invented.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contenant {
    pub nom: String,
    /// Each one, L.
    pub contenance_l: f64,
    pub quantite: u32,
    /// Each one, empty, g (optional: unknown counts 0).
    #[serde(default)]
    pub masse_vide_g: Option<f64>,
    #[serde(default = "yes")]
    pub plein_au_depart: bool,
    /// US-38: a filter (flasque filtrante, filtre): « Remplir et filtrer »
    /// at a source without a potability tag (decision 38.1 A).
    #[serde(default, skip_serializing_if = "is_false")]
    pub filtre: bool,
    /// US-38: the copy of a catalogue entry.
    #[serde(flatten)]
    pub copie: Copie,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Fields of the container form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContenantField {
    Nom,
    Contenance,
    Quantite,
    MasseVide,
}

impl ContenantField {
    pub const ALL: [ContenantField; 4] = [
        ContenantField::Nom,
        ContenantField::Contenance,
        ContenantField::Quantite,
        ContenantField::MasseVide,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ContenantField::Nom => "sac-w-nom",
            ContenantField::Contenance => "sac-w-cap",
            ContenantField::Quantite => "sac-w-qte",
            ContenantField::MasseVide => "sac-w-vide",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }
}

fn in_range(x: f64, (lo, hi): (f64, f64)) -> bool {
    x.is_finite() && (lo..=hi).contains(&x)
}

impl Contenant {
    pub fn errors(&self) -> Vec<(ContenantField, &'static str)> {
        let mut out = Vec::new();
        let name = self.nom.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
            out.push((ContenantField::Nom, ERR_NAME));
        }
        if !in_range(self.contenance_l, CAPACITY_L) {
            out.push((ContenantField::Contenance, ERR_CAPACITY));
        }
        if !(QTY.0..=QTY.1).contains(&self.quantite) {
            out.push((ContenantField::Quantite, ERR_QTY));
        }
        if self
            .masse_vide_g
            .is_some_and(|m| !in_range(m, EMPTY_MASS_G))
        {
            out.push((ContenantField::MasseVide, ERR_EMPTY_MASS));
        }
        out
    }

    pub fn is_valid(&self) -> bool {
        self.errors().is_empty()
    }

    /// Water at the start, L.
    pub fn water_start_l(&self) -> f64 {
        if self.plein_au_depart {
            self.capacity_l()
        } else {
            0.0
        }
    }

    /// All its units, L.
    pub fn capacity_l(&self) -> f64 {
        self.contenance_l * f64::from(self.quantite)
    }

    /// Empty containers, g (0 when not typed).
    pub fn empty_mass_g(&self) -> f64 {
        self.masse_vide_g.unwrap_or(0.0) * f64::from(self.quantite)
    }

    /// At the start: water (1 kg/L) and the empty containers, g.
    pub fn mass_start_g(&self) -> f64 {
        self.water_start_l() * 1_000.0 + self.empty_mass_g()
    }
}

/// The container form, as typed (decimal comma accepted).
#[derive(Clone, Debug, PartialEq)]
pub struct ContenantDraft {
    pub nom: String,
    pub contenance: String,
    pub quantite: String,
    pub masse_vide: String,
    pub plein: bool,
    /// US-38: « Filtre » (flasque filtrante, filtre).
    pub filtre: bool,
}

impl Default for ContenantDraft {
    fn default() -> Self {
        Self {
            nom: String::new(),
            contenance: String::new(),
            quantite: String::new(),
            masse_vide: String::new(),
            plein: true,
            filtre: false,
        }
    }
}

fn num_text(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{x:.0}")
    } else {
        format!("{x}").replace('.', ",")
    }
}

impl ContenantDraft {
    pub fn from_contenant(c: &Contenant) -> Self {
        Self {
            nom: c.nom.clone(),
            contenance: num_text(c.contenance_l),
            quantite: c.quantite.to_string(),
            masse_vide: c.masse_vide_g.map(num_text).unwrap_or_default(),
            plein: c.plein_au_depart,
            filtre: c.filtre,
        }
    }

    pub fn set(&mut self, field: ContenantField, value: &str) {
        let slot = match field {
            ContenantField::Nom => &mut self.nom,
            ContenantField::Contenance => &mut self.contenance,
            ContenantField::Quantite => &mut self.quantite,
            ContenantField::MasseVide => &mut self.masse_vide,
        };
        *slot = value.to_string();
    }

    pub fn get(&self, field: ContenantField) -> &str {
        match field {
            ContenantField::Nom => &self.nom,
            ContenantField::Contenance => &self.contenance,
            ContenantField::Quantite => &self.quantite,
            ContenantField::MasseVide => &self.masse_vide,
        }
    }

    /// The container, or every error. Nothing is filled in for the user.
    pub fn validate(&self) -> Result<Contenant, Vec<(ContenantField, &'static str)>> {
        let num = |t: &str| parse_number(t).ok().flatten();
        let qty = num(&self.quantite)
            .filter(|q| q.fract() == 0.0 && *q >= 0.0 && *q <= 1e6)
            .map_or(0, |q| q as u32);
        let masse = match parse_number(&self.masse_vide) {
            Ok(None) => None,
            Ok(Some(m)) => Some(m),
            Err(_) => Some(f64::NAN),
        };
        let c = Contenant {
            nom: self.nom.trim().to_string(),
            contenance_l: num(&self.contenance).unwrap_or(f64::NAN),
            quantite: qty,
            masse_vide_g: masse,
            plein_au_depart: self.plein,
            filtre: self.filtre,
            copie: Default::default(),
        };
        let errors = c.errors();
        if errors.is_empty() {
            Ok(c)
        } else {
            Err(errors)
        }
    }
}

/// Containers from untrusted JSON: invalid ones dropped, at most
/// [`MAX_CONTENANTS`].
pub fn sanitise_contenants(value: Option<&serde_json::Value>) -> Vec<Contenant> {
    value
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| serde_json::from_value::<Contenant>(item.clone()).ok())
                .map(|mut c| {
                    c.nom = c.nom.trim().to_string();
                    c
                })
                .filter(Contenant::is_valid)
                .take(MAX_CONTENANTS)
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Sweat

/// The profile's sweat rate and its measurement conditions, as the model
/// uses them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweatProfile {
    pub rate_l_h: f64,
    /// Typed in the profile (false: 1,0 L/h « à mesurer »).
    pub measured: bool,
    /// Apparent temperature of the measurement, °C.
    pub ref_temp_c: f64,
    /// Zone of the measurement (1 … 5).
    pub ref_zone: u8,
    /// Its middle, share of VO2R.
    pub ref_vo2r: f64,
}

impl SweatProfile {
    /// From the profile (or none): the typed rate and conditions, else the
    /// defaults of the parameters (6.10 and the reference conditions).
    pub fn of(p: &Params, profile: Option<&Profile>, zones: &Zones) -> Self {
        let h = &p.hydratation;
        let measured = profile.and_then(|x| x.sweat_rate_l_h);
        let (temp, zone) = match (profile, measured) {
            (Some(x), Some(_)) => (
                x.sweat_ref_temp_c
                    .unwrap_or(h.temperature_reference_defaut_c),
                x.sweat_ref_zone.unwrap_or(h.zone_reference_defaut),
            ),
            _ => (h.temperature_reference_defaut_c, h.zone_reference_defaut),
        };
        let zone = zone.clamp(1, 5);
        Self {
            rate_l_h: measured.unwrap_or(h.taux_defaut_l_h),
            measured: measured.is_some(),
            ref_temp_c: temp,
            ref_zone: zone,
            ref_vo2r: zones.middle(usize::from(zone)),
        }
    }
}

/// Linear interpolation over increasing `xs`, constant beyond the ends.
pub fn piecewise(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return 1.0;
    }
    if x <= xs[0] {
        return ys[0];
    }
    for k in 1..n {
        if x <= xs[k] {
            let t = (x - xs[k - 1]) / (xs[k] - xs[k - 1]);
            return ys[k - 1] + t * (ys[k] - ys[k - 1]);
        }
    }
    ys[n - 1]
}

/// `g_T`: 1 at the measurement temperature, floored and capped.
pub fn g_t(h: &HParams, apparent_c: f64, ref_c: f64) -> f64 {
    let s = &h.g_t;
    let at = piecewise(&s.temperatures_c, &s.forme, apparent_c);
    let r = piecewise(&s.temperatures_c, &s.forme, ref_c).max(1e-9);
    (at / r).clamp(s.plancher, s.plafond)
}

/// `g_I`: 1 at the measurement intensity, the resting floor below.
pub fn g_i(h: &HParams, vo2r: f64, ref_vo2r: f64) -> f64 {
    let s = &h.g_i;
    let at = piecewise(&s.vo2r, &s.forme, vo2r);
    let r = piecewise(&s.vo2r, &s.forme, ref_vo2r).max(1e-9);
    (at / r).clamp(s.plancher_repos, s.plafond)
}

/// The sweat rate of an instant and its factors.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SweatFactors {
    pub g_t: f64,
    pub g_i: f64,
    pub g_v: f64,
    /// `taux × g_T × g_I × g_V`, L/h.
    pub rate_l_h: f64,
}

/// `taux × g_T × g_I × g_V`. Without the weather (`None`), the apparent
/// temperature is the measurement one (`g_T = 1`).
pub fn sweat_factors(
    h: &HParams,
    s: &SweatProfile,
    apparent_c: Option<f64>,
    vo2r: f64,
) -> SweatFactors {
    sweat_factors_with(h, s, apparent_c, vo2r, 1.0)
}

/// [`sweat_factors`] with the clothing's `g_V` (US-31): `g_V = g_v ×
/// clothing` (1 × 1 without clothing, bit for bit the US-29 value).
pub fn sweat_factors_with(
    h: &HParams,
    s: &SweatProfile,
    apparent_c: Option<f64>,
    vo2r: f64,
    clothing: f64,
) -> SweatFactors {
    let gt = g_t(h, apparent_c.unwrap_or(s.ref_temp_c), s.ref_temp_c);
    let gi = g_i(h, vo2r, s.ref_vo2r);
    let gv = h.g_v * clothing;
    SweatFactors {
        g_t: gt,
        g_i: gi,
        g_v: gv,
        rate_l_h: s.rate_l_h * gt * gi * gv,
    }
}

// ---------------------------------------------------------------------------
// Balance and drift

/// Share of the loss replaced, 0 … 1; nothing lost yet: 1.
pub fn replacement_fraction(lost_l: f64, drunk_l: f64) -> f64 {
    if lost_l <= 0.0 {
        1.0
    } else {
        (drunk_l / lost_l).clamp(0.0, 1.0)
    }
}

/// `d_ref / 5 %`: 1 at full replacement, 2 with nothing drunk (Hamilton et
/// al. 1991, linear between the two).
pub fn fluid_drift_factor(h: &HParams, fraction: f64) -> f64 {
    let f = fraction.clamp(0.0, 1.0);
    let d = h.d_ref_sans_boisson + (h.d_ref_remplacement - h.d_ref_sans_boisson) * f;
    d / h.d_ref_remplacement.max(1e-9)
}

/// Deficit, share of body mass, never below 0 (no surplus).
pub fn deficit_share(lost_l: f64, drunk_l: f64, mass_kg: f64) -> f64 {
    (lost_l - drunk_l).max(0.0) / mass_kg.max(1.0)
}

/// The US-30 weather `drift_scale` times the fluid factor. A factor of 1
/// leaves the weather's value exactly as it was (`None` stays `None`).
pub fn combined_drift_scale(weather: Option<f64>, fluid: f64) -> Option<f64> {
    if fluid == 1.0 {
        weather
    } else {
        Some(weather.unwrap_or(1.0) * fluid)
    }
}

// ---------------------------------------------------------------------------
// The run's water

/// One container line of the run (the run's stock, not the preparation).
#[derive(Clone, Debug, PartialEq)]
pub struct StockContenant {
    pub nom: String,
    pub contenance_l: f64,
    pub masse_vide_g: f64,
    pub plein_au_depart: bool,
    /// US-38: a filter (flasque filtrante, filtre).
    pub filtre: bool,
    /// Litres left in each unit.
    pub units: Vec<f64>,
}

impl StockContenant {
    fn of(c: &Contenant) -> Self {
        Self {
            nom: c.nom.clone(),
            contenance_l: c.contenance_l,
            masse_vide_g: c.masse_vide_g.unwrap_or(0.0),
            plein_au_depart: c.plein_au_depart,
            filtre: c.filtre,
            units: vec![c.water_start_l() / f64::from(c.quantite.max(1)); c.quantite as usize],
        }
    }

    pub fn left_l(&self) -> f64 {
        self.units.iter().sum()
    }

    pub fn capacity_l(&self) -> f64 {
        self.contenance_l * self.units.len() as f64
    }
}

/// End-of-session hydration figures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HydrationBilan {
    pub drunk_l: f64,
    pub lost_l: f64,
    /// Deficit at the end and at its worst, share of body mass.
    pub end_deficit: f64,
    pub max_deficit: f64,
    pub refills: u32,
    /// Time beyond −2 % (US-32 will show it), s.
    pub beyond_s: f64,
}

/// The run's fluid balance, its water and its clock. Ticks with the
/// session (pauses excluded).
#[derive(Clone, Debug, PartialEq)]
pub struct Hydration {
    pub sweat: SweatProfile,
    pub mass_kg: f64,
    /// Apparent temperature at the runner (US-30), set by the viewer each
    /// frame; `None` without weather.
    pub apparent_c: Option<f64>,
    pub stock: Vec<StockContenant>,
    pub lost_l: f64,
    pub drunk_l: f64,
    pub max_deficit: f64,
    pub beyond_s: f64,
    pub refills: u32,
    pub gorgees: u32,
    /// « Remplir » under way: seconds still standing.
    pub refill_left_s: f64,
    /// Factors of the last tick.
    pub factors: SweatFactors,
    /// US-31: `g_V` of the clothing (1 without clothing or out of
    /// « Chaud »), set by `Realiste::step` before each tick.
    pub g_v_clothing: f64,
    /// US-38: the last refill was « Remplir et filtrer » at a source
    /// without a potability tag (the water is « filtrée »; the source keeps
    /// « potabilité non garantie »).
    pub filtree: bool,
    /// US-38: refills « filtrées » this session.
    pub filtered_refills: u32,
}

impl Hydration {
    pub fn new(sweat: SweatProfile, mass_kg: f64) -> Self {
        Self {
            sweat,
            mass_kg,
            apparent_c: None,
            stock: Vec::new(),
            lost_l: 0.0,
            drunk_l: 0.0,
            max_deficit: 0.0,
            beyond_s: 0.0,
            refills: 0,
            gorgees: 0,
            refill_left_s: 0.0,
            factors: SweatFactors::default(),
            g_v_clothing: 1.0,
            filtree: false,
            filtered_refills: 0,
        }
    }

    /// The run's water from the Sac's containers.
    pub fn load(&mut self, contenants: &[Contenant]) {
        self.stock = contenants.iter().map(StockContenant::of).collect();
    }

    /// Nothing drunk nor refilled this session.
    pub fn untouched(&self) -> bool {
        self.gorgees == 0 && self.refills == 0
    }

    /// The preparation changed: the run follows it while untouched.
    pub fn follow(&mut self, contenants: &[Contenant]) {
        if self.untouched() {
            self.load(contenants);
        }
    }

    /// A new session: containers back to their start level, counters at 0.
    pub fn reset(&mut self) {
        for s in &mut self.stock {
            let each = if s.plein_au_depart {
                s.contenance_l
            } else {
                0.0
            };
            s.units.fill(each);
        }
        let stock = std::mem::take(&mut self.stock);
        *self = Hydration {
            stock,
            apparent_c: self.apparent_c,
            ..Hydration::new(self.sweat, self.mass_kg)
        };
    }

    pub fn has_containers(&self) -> bool {
        !self.stock.is_empty()
    }

    /// US-38 (decision 38.1 A): a filter is in the Sac — a source without a
    /// potability tag can be filled « filtrée », by hand, in autoplay and in
    /// the ghost, without a pause.
    pub fn has_filter(&self) -> bool {
        self.stock.iter().any(|s| s.filtre)
    }

    pub fn water_left_l(&self) -> f64 {
        self.stock.iter().map(StockContenant::left_l).sum()
    }

    pub fn capacity_l(&self) -> f64 {
        self.stock.iter().map(StockContenant::capacity_l).sum()
    }

    /// Every container is empty (and there is one).
    pub fn all_empty(&self) -> bool {
        self.has_containers() && self.water_left_l() < 1e-9
    }

    /// Units not full.
    pub fn units_to_fill(&self) -> usize {
        self.stock
            .iter()
            .map(|s| {
                s.units
                    .iter()
                    .filter(|u| **u < s.contenance_l - 1e-9)
                    .count()
            })
            .sum()
    }

    /// Water left and the empty containers, g (the live carried mass).
    pub fn carried_g(&self) -> f64 {
        self.stock
            .iter()
            .map(|s| s.left_l() * 1_000.0 + s.masse_vide_g * s.units.len() as f64)
            .sum()
    }

    pub fn deficit(&self) -> f64 {
        deficit_share(self.lost_l, self.drunk_l, self.mass_kg)
    }

    pub fn replacement(&self) -> f64 {
        replacement_fraction(self.lost_l, self.drunk_l)
    }

    pub fn fluid_factor(&self, h: &HParams) -> f64 {
        fluid_drift_factor(h, self.replacement())
    }

    /// The intensity cap of the deficit (1 before −2 %).
    pub fn cap(&self, p: &Params) -> f64 {
        dehydration_cap(p, self.deficit())
    }

    pub fn refilling(&self) -> bool {
        self.refill_left_s > 0.0
    }

    /// One unpaused tick of `dt` s at intensity `vo2r`. No allocation.
    pub fn tick(&mut self, h: &HParams, vo2r: f64, dt: f64) {
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        self.factors = sweat_factors_with(h, &self.sweat, self.apparent_c, vo2r, self.g_v_clothing);
        self.lost_l += self.factors.rate_l_h * dt / 3_600.0;
        self.refill_left_s = (self.refill_left_s - dt).max(0.0);
        let d = self.deficit();
        self.max_deficit = self.max_deficit.max(d);
        if d > h.seuil_deshydratation {
            self.beyond_s += dt;
        }
    }

    /// « Boire »: one gorgée from the first non-empty container (what is
    /// left when less). Returns the litres drunk.
    pub fn drink(&mut self, h: &HParams) -> Result<f64, &'static str> {
        if !self.has_containers() {
            return Err(ERR_NO_CONTAINER);
        }
        let want = h.gorgee_ml / 1_000.0;
        let unit = self
            .stock
            .iter_mut()
            .flat_map(|s| s.units.iter_mut())
            .find(|u| **u > 1e-9)
            .ok_or(ERR_EMPTY)?;
        let taken = want.min(*unit);
        *unit -= taken;
        if *unit < 1e-9 {
            *unit = 0.0;
        }
        self.drunk_l += taken;
        self.gorgees += 1;
        Ok(taken)
    }

    /// « Remplir »: every unit to full; the runner stands 20 s per unit
    /// filled. Returns the standing time, s.
    pub fn refill(&mut self, h: &HParams) -> Result<f64, &'static str> {
        if !self.has_containers() {
            return Err(ERR_NO_CONTAINER);
        }
        let n = self.units_to_fill();
        if n == 0 {
            return Err(ERR_ALREADY_FULL);
        }
        for s in &mut self.stock {
            let cap = s.contenance_l;
            s.units.fill(cap);
        }
        let wait = h.remplissage_s_par_contenant * n as f64;
        self.refill_left_s += wait;
        self.refills += 1;
        self.filtree = false;
        Ok(wait)
    }

    /// US-38 « Remplir et filtrer » at a source without a potability tag:
    /// the same refill (20 s per container, the US-32 game hypothesis), the
    /// water marked « filtrée ». Needs a filter in the Sac.
    pub fn refill_filtered(&mut self, h: &HParams) -> Result<f64, &'static str> {
        if !self.has_filter() {
            return Err(ERR_NO_FILTER);
        }
        let wait = self.refill(h)?;
        self.filtree = true;
        self.filtered_refills += 1;
        Ok(wait)
    }

    pub fn bilan(&self) -> HydrationBilan {
        HydrationBilan {
            drunk_l: self.drunk_l,
            lost_l: self.lost_l,
            end_deficit: self.deficit(),
            max_deficit: self.max_deficit,
            refills: self.refills,
            beyond_s: self.beyond_s,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn p() -> &'static Params {
        Params::v1()
    }

    fn h() -> &'static HParams {
        &p().hydratation
    }

    pub fn flasques() -> Contenant {
        Contenant {
            nom: "Flasque".into(),
            contenance_l: 0.5,
            quantite: 2,
            masse_vide_g: Some(30.0),
            plein_au_depart: true,
            filtre: false,
            copie: Default::default(),
        }
    }

    fn reference() -> SweatProfile {
        SweatProfile::of(p(), None, &Zones::new(p(), None))
    }

    #[test]
    fn container_validation_with_french_messages() {
        assert!(flasques().is_valid());
        let bad = Contenant {
            nom: " ".into(),
            contenance_l: 3.5,
            quantite: 10,
            masse_vide_g: Some(1_200.0),
            plein_au_depart: true,
            filtre: false,
            copie: Default::default(),
        };
        assert_eq!(
            bad.errors(),
            vec![
                (ContenantField::Nom, ERR_NAME),
                (ContenantField::Contenance, ERR_CAPACITY),
                (ContenantField::Quantite, ERR_QTY),
                (ContenantField::MasseVide, ERR_EMPTY_MASS),
            ]
        );
        let mut c = flasques();
        c.masse_vide_g = None;
        assert!(c.is_valid(), "the empty mass is optional");
        c.nom = "é".repeat(40);
        assert!(c.is_valid());
        c.nom = "é".repeat(41);
        assert!(!c.is_valid());
        c = flasques();
        c.contenance_l = 0.05;
        assert!(!c.is_valid());
        c.contenance_l = 3.0;
        c.quantite = 0;
        assert!(!c.is_valid());
    }

    #[test]
    fn container_draft_parses_decimal_comma_and_invents_nothing() {
        let d = ContenantDraft {
            nom: " Poche à eau ".into(),
            contenance: "1,5".into(),
            quantite: "1".into(),
            masse_vide: "".into(),
            plein: false,
            filtre: false,
        };
        let c = d.validate().unwrap();
        assert_eq!(c.nom, "Poche à eau");
        assert_eq!(c.contenance_l, 1.5);
        assert_eq!(c.masse_vide_g, None);
        assert!(!c.plein_au_depart);
        assert_eq!(ContenantDraft::from_contenant(&c).contenance, "1,5");
        let e = ContenantDraft::default().validate().unwrap_err();
        assert_eq!(e.len(), 3, "name, capacity, quantity");
        let mut q = d.clone();
        q.quantite = "1,5".into();
        q.masse_vide = "abc".into();
        assert_eq!(
            q.validate().unwrap_err(),
            vec![
                (ContenantField::Quantite, ERR_QTY),
                (ContenantField::MasseVide, ERR_EMPTY_MASS)
            ]
        );
    }

    #[test]
    fn container_totals_and_serde() {
        let c = flasques();
        assert_eq!(c.capacity_l(), 1.0);
        assert_eq!(c.water_start_l(), 1.0);
        assert_eq!(c.empty_mass_g(), 60.0);
        assert_eq!(c.mass_start_g(), 1_060.0);
        let empty = Contenant {
            plein_au_depart: false,
            ..c.clone()
        };
        assert_eq!(empty.mass_start_g(), 60.0);
        let v = serde_json::to_value(&c).unwrap();
        for k in [
            "nom",
            "contenance_l",
            "quantite",
            "masse_vide_g",
            "plein_au_depart",
        ] {
            assert!(v.get(k).is_some(), "{k}");
        }
        // Missing optional fields: no mass, full at the start.
        let back: Contenant =
            serde_json::from_str(r#"{"nom":"Bidon","contenance_l":0.75,"quantite":1}"#).unwrap();
        assert_eq!(back.masse_vide_g, None);
        assert!(back.plein_au_depart);
    }

    #[test]
    fn sanitising_load_drops_invalid_and_caps_the_list() {
        let v = serde_json::json!([
            flasques(),
            {"nom":"","contenance_l":0.5,"quantite":1},
            {"nom":"Trop","contenance_l":9,"quantite":1},
            {"nom":"Qté","contenance_l":0.5,"quantite":-2},
            "texte", 3, null
        ]);
        assert_eq!(sanitise_contenants(Some(&v)), vec![flasques()]);
        let many = serde_json::json!(vec![flasques(); 15]);
        assert_eq!(sanitise_contenants(Some(&many)).len(), MAX_CONTENANTS);
        assert!(sanitise_contenants(None).is_empty());
        assert!(sanitise_contenants(Some(&serde_json::json!("x"))).is_empty());
    }

    #[test]
    fn default_rate_is_1_l_h_to_measure_at_20_c_zone_2() {
        let s = reference();
        assert_eq!(s.rate_l_h, 1.0);
        assert!(!s.measured);
        assert_eq!((s.ref_temp_c, s.ref_zone), (20.0, 2));
        assert!((s.ref_vo2r - 0.65).abs() < 1e-12);
        let mut prof = super::super::profile::tests::draft()
            .validate(true)
            .unwrap();
        prof.sweat_rate_l_h = Some(1.4);
        prof.sweat_ref_temp_c = Some(28.0);
        prof.sweat_ref_zone = Some(3);
        let s = SweatProfile::of(p(), Some(&prof), &Zones::new(p(), None));
        assert!(s.measured);
        assert_eq!((s.rate_l_h, s.ref_temp_c, s.ref_zone), (1.4, 28.0, 3));
        assert!((s.ref_vo2r - 0.75).abs() < 1e-12);
        // Conditions without a rate are not used (the default's apply).
        prof.sweat_rate_l_h = None;
        let s = SweatProfile::of(p(), Some(&prof), &Zones::new(p(), None));
        assert_eq!((s.rate_l_h, s.ref_temp_c, s.ref_zone), (1.0, 20.0, 2));
    }

    #[test]
    fn g_t_is_1_at_reference_monotone_floored_and_capped() {
        for r in [-5.0, 10.0, 20.0, 33.0] {
            assert!((g_t(h(), r, r) - 1.0).abs() < 1e-12, "{r}");
        }
        let mut last = 0.0;
        for t in -30..=60 {
            let g = g_t(h(), f64::from(t), 20.0);
            assert!(g >= last - 1e-12, "{t}");
            assert!((h().g_t.plancher..=h().g_t.plafond).contains(&g));
            last = g;
        }
        assert!(g_t(h(), 30.0, 20.0) > 1.0 && g_t(h(), 10.0, 20.0) < 1.0);
        // Piecewise linear between the anchors: 25 °C halfway 1,0 → 1,4.
        assert!((g_t(h(), 25.0, 20.0) - 1.2).abs() < 1e-12);
        // Capped: measured at −10, run at 40 → 1,8 / 0,4 = 4,5 → 2,5.
        assert_eq!(g_t(h(), 40.0, -10.0), h().g_t.plafond);
        assert_eq!(g_t(h(), -10.0, 40.0), h().g_t.plancher);
    }

    #[test]
    fn g_i_is_1_at_reference_monotone_with_a_resting_floor() {
        assert!((g_i(h(), 0.65, 0.65) - 1.0).abs() < 1e-12);
        assert!((g_i(h(), 0.75, 0.75) - 1.0).abs() < 1e-12);
        let mut last = 0.0;
        for k in 0..=100 {
            let g = g_i(h(), f64::from(k) / 100.0, 0.65);
            assert!(g >= last - 1e-12);
            assert!(g >= h().g_i.plancher_repos && g <= h().g_i.plafond);
            last = g;
        }
        // Standing (VO2R 0): low, at least the floor.
        let rest = g_i(h(), 0.0, 0.65);
        assert!(rest < 0.2 && rest >= h().g_i.plancher_repos, "{rest}");
        assert!(g_i(h(), 0.9, 0.65) > 1.0);
    }

    #[test]
    fn g_v_is_1_the_us31_hook() {
        let f = sweat_factors(h(), &reference(), Some(20.0), 0.65);
        assert_eq!(f.g_v, 1.0);
        assert!((f.rate_l_h - 1.0).abs() < 1e-12);
        // No weather: the measurement temperature.
        assert_eq!(sweat_factors(h(), &reference(), None, 0.65).g_t, 1.0);
    }

    #[test]
    fn one_hour_at_reference_loses_the_rate() {
        let mut hy = Hydration::new(reference(), 70.0);
        hy.apparent_c = Some(20.0);
        for _ in 0..3_600 {
            hy.tick(h(), 0.65, 1.0);
        }
        assert!((hy.lost_l - 1.0).abs() < 1e-9, "{}", hy.lost_l);
        assert!((hy.deficit() - 1.0 / 70.0).abs() < 1e-9);
        // Hotter and harder: more.
        let mut hot = Hydration::new(reference(), 70.0);
        hot.apparent_c = Some(30.0);
        for _ in 0..3_600 {
            hot.tick(h(), 0.8, 1.0);
        }
        assert!(hot.lost_l > 1.5, "{}", hot.lost_l);
        // dt ≤ 0 or NaN: nothing.
        let before = hy.lost_l;
        hy.tick(h(), 0.65, 0.0);
        hy.tick(h(), 0.65, f64::NAN);
        assert_eq!(hy.lost_l, before);
    }

    #[test]
    fn deficit_share_and_no_surplus() {
        assert!((deficit_share(1.4, 0.0, 70.0) - 0.02).abs() < 1e-12);
        assert!((deficit_share(1.4, 0.7, 70.0) - 0.01).abs() < 1e-12);
        assert_eq!(
            deficit_share(0.5, 2.0, 70.0),
            0.0,
            "over-drinking: no surplus"
        );
        assert_eq!(deficit_share(0.0, 0.0, 70.0), 0.0);
    }

    #[test]
    fn replacement_and_fluid_drift_factor() {
        assert_eq!(replacement_fraction(0.0, 0.0), 1.0, "nothing lost yet");
        assert_eq!(replacement_fraction(1.0, 0.0), 0.0);
        assert_eq!(replacement_fraction(1.0, 0.5), 0.5);
        assert_eq!(replacement_fraction(1.0, 3.0), 1.0);
        assert!((fluid_drift_factor(h(), 1.0) - 1.0).abs() < 1e-12);
        assert!((fluid_drift_factor(h(), 0.0) - 2.0).abs() < 1e-12);
        assert!((fluid_drift_factor(h(), 0.5) - 1.5).abs() < 1e-12);
        // Multiplies the US-30 weather factor; 1 leaves it untouched.
        assert_eq!(combined_drift_scale(None, 1.0), None);
        assert_eq!(combined_drift_scale(Some(1.3), 1.0), Some(1.3));
        assert_eq!(combined_drift_scale(None, 2.0), Some(2.0));
        assert!((combined_drift_scale(Some(1.3), 1.5).unwrap() - 1.95).abs() < 1e-12);
    }

    #[test]
    fn drink_a_gorgee_from_the_first_non_empty_container() {
        let mut hy = Hydration::new(reference(), 70.0);
        assert_eq!(hy.drink(h()), Err(ERR_NO_CONTAINER));
        hy.load(&[flasques()]);
        assert_eq!(hy.water_left_l(), 1.0);
        assert!((hy.carried_g() - 1_060.0).abs() < 1e-9);
        assert_eq!(hy.drink(h()), Ok(0.15));
        assert!((hy.stock[0].units[0] - 0.35).abs() < 1e-12);
        assert_eq!(hy.stock[0].units[1], 0.5);
        for _ in 0..3 {
            hy.drink(h()).unwrap();
        }
        // The fourth gorgée took the last 0,05 L of the first flask.
        assert_eq!(hy.stock[0].units[0], 0.0);
        assert!((hy.drunk_l - 0.5).abs() < 1e-12);
        for _ in 0..4 {
            hy.drink(h()).unwrap();
        }
        assert!(hy.all_empty());
        assert_eq!(hy.drink(h()), Err(ERR_EMPTY));
        assert!((hy.drunk_l - 1.0).abs() < 1e-9);
        assert!((hy.carried_g() - 60.0).abs() < 1e-6, "empty flasks only");
    }

    #[test]
    fn refill_fills_all_and_stands_20_s_per_container() {
        let mut hy = Hydration::new(reference(), 70.0);
        hy.load(&[
            flasques(),
            Contenant {
                nom: "Poche".into(),
                contenance_l: 1.5,
                quantite: 1,
                masse_vide_g: None,
                plein_au_depart: false,
                filtre: false,
                copie: Default::default(),
            },
        ]);
        assert_eq!(hy.units_to_fill(), 1);
        hy.drink(h()).unwrap();
        assert_eq!(hy.units_to_fill(), 2);
        assert_eq!(hy.refill(h()), Ok(40.0));
        assert!((hy.water_left_l() - 2.5).abs() < 1e-12);
        assert!(hy.refilling());
        assert_eq!(hy.refill(h()), Err(ERR_ALREADY_FULL));
        for _ in 0..40 {
            hy.tick(h(), 0.0, 1.0);
        }
        assert!(!hy.refilling());
        assert_eq!(hy.refills, 1);
        // A new session: back to the start levels.
        hy.reset();
        assert!((hy.water_left_l() - 1.0).abs() < 1e-12);
        assert_eq!((hy.refills, hy.gorgees, hy.lost_l), (0, 0, 0.0));
    }

    #[test]
    fn the_run_follows_the_preparation_until_touched() {
        let mut hy = Hydration::new(reference(), 70.0);
        hy.load(&[flasques()]);
        hy.follow(&[]);
        assert!(!hy.has_containers());
        hy.follow(&[flasques()]);
        hy.drink(h()).unwrap();
        hy.follow(&[]);
        assert!(hy.has_containers(), "touched: the run keeps its stock");
    }

    #[test]
    fn worst_deficit_and_time_beyond_2_percent() {
        let mut hy = Hydration::new(
            SweatProfile {
                rate_l_h: 2.0,
                ..reference()
            },
            50.0,
        );
        for _ in 0..3_600 {
            hy.tick(h(), 0.65, 1.0);
        }
        // 2 L on 50 kg = 4 %, beyond 2 % after 1 L (30 min).
        assert!((hy.deficit() - 0.04).abs() < 1e-9);
        assert!((hy.beyond_s - 1_800.0).abs() <= 1.0, "{}", hy.beyond_s);
        assert!((hy.cap(p()) - 0.94).abs() < 1e-9);
        hy.drunk_l = 1.0;
        let b = hy.bilan();
        assert!((b.end_deficit - 0.02).abs() < 1e-9);
        assert!((b.max_deficit - 0.04).abs() < 1e-9);
    }
}
