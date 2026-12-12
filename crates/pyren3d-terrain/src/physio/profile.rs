//! The runner's profile (US-25): fields, plausible ranges with French
//! messages, the « Estimer » formulas, the form draft (text as typed), the
//! local copy (`localStorage`, [`LOCAL_KEY`]) and the `public.profil_physio`
//! row (`supabase/migrations/20261205110000_profil_physio.sql`, sweat
//! columns of US-29 in `20261211200000_hydratation.sql`).
//!
//! US-29 adds three OPTIONAL fields: the sweat rate (L/h) and its
//! measurement conditions (apparent temperature, °C, and the HR zone of the
//! effort). Empty, the model uses 1,0 L/h « à mesurer » (PO 6.10) at the
//! reference conditions of `modele-physio.v1.json`; profiles saved before
//! US-29 load unchanged (the fields default to `None`).

use serde::{Deserialize, Serialize};

use super::model::{vo2r_for_flat_speed, Athlete};
use super::params::Params;

/// Visitors, and accounts without consent: the only copy, never sent.
pub const LOCAL_KEY: &str = "pyren3d.profil.v1";
/// Accounts that answered « Plus tard » to the migration offer (uids).
pub const MIGRATION_LATER_KEY: &str = "pyren3d.profil.migration-plus-tard.v1";

/// Plausible ranges (inclusive).
pub const MASS_KG: (f64, f64) = (30.0, 200.0);
pub const VO2MAX: (f64, f64) = (20.0, 90.0);
pub const HR_MAX: (f64, f64) = (120.0, 230.0);
pub const HR_REST: (f64, f64) = (30.0, 110.0);
/// FC max − FC repos at least this, bpm.
pub const HR_RESERVE_MIN: f64 = 30.0;
pub const AGE: (f64, f64) = (10.0, 100.0);
/// Threshold pace, s/km (2:30 to 15:00).
pub const PACE_S_PER_KM: (f64, f64) = (150.0, 900.0);
pub const STOCK_G: (f64, f64) = (100.0, 1_000.0);
/// US-29: sweat rate, L/h, and its measurement temperature, °C.
pub const SWEAT_L_H: (f64, f64) = (0.3, 3.0);
pub const SWEAT_TEMP_C: (f64, f64) = (-10.0, 40.0);

/// « Disponibilité en glucides au départ ».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Carbs {
    Low,
    #[default]
    Normal,
    High,
}

impl Carbs {
    pub const ALL: [Carbs; 3] = [Carbs::Low, Carbs::Normal, Carbs::High];

    pub fn key(self) -> &'static str {
        match self {
            Carbs::Low => "low",
            Carbs::Normal => "normal",
            Carbs::High => "high",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Carbs::ALL.into_iter().find(|c| c.key() == text)
    }

    pub fn label(self) -> &'static str {
        match self {
            Carbs::Low => "Bas",
            Carbs::Normal => "Normal",
            Carbs::High => "Élevé",
        }
    }

    /// Preset G₀ (Areta and Hopkins 2018), g.
    pub fn preset_g(self, p: &Params) -> f64 {
        let g = &p.glycogen.presets_g;
        match self {
            Carbs::Low => g.low,
            Carbs::Normal => g.normal,
            Carbs::High => g.high,
        }
    }
}

/// A complete, valid profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub mass_kg: f64,
    /// Measured on the plain (0 m).
    pub vo2max: f64,
    pub hr_max: f64,
    pub hr_rest: f64,
    #[serde(default)]
    pub age: Option<f64>,
    #[serde(default)]
    pub threshold_hr: Option<f64>,
    #[serde(default)]
    pub threshold_pace_s_per_km: Option<f64>,
    #[serde(default)]
    pub carbs: Carbs,
    #[serde(default)]
    pub carb_stock_g: Option<f64>,
    #[serde(default)]
    pub vo2max_estimated: bool,
    #[serde(default)]
    pub hr_max_estimated: bool,
    /// US-29: measured sweat rate, L/h (`None`: 1,0 L/h « à mesurer »).
    #[serde(default)]
    pub sweat_rate_l_h: Option<f64>,
    /// US-29: apparent temperature of the measurement, °C.
    #[serde(default)]
    pub sweat_ref_temp_c: Option<f64>,
    /// US-29: HR zone of the measurement effort (1 … 5).
    #[serde(default)]
    pub sweat_ref_zone: Option<u8>,
}

/// FC max = 208 − 0,7 × âge (Tanaka, Monahan and Seals 2001), rounded.
pub fn estimate_hr_max(age: f64) -> f64 {
    (208.0 - 0.7 * age).round()
}

/// VO2max = 15,3 × FCmax / FCrepos (Uth et al. 2004), to 0,1.
pub fn estimate_vo2max(hr_max: f64, hr_rest: f64) -> f64 {
    (15.3 * hr_max / hr_rest * 10.0).round() / 10.0
}

impl Profile {
    /// Starting glycogen: the advanced stock, else the preset.
    pub fn glycogen0_g(&self, p: &Params) -> f64 {
        self.carb_stock_g.unwrap_or_else(|| self.carbs.preset_g(p))
    }

    /// The threshold as a share of the HR reserve (the Z3 / Z4 boundary):
    /// from the HR, or from the pace (flat, sea level, running, %VO2R ≈
    /// %FCR).
    pub fn threshold_fcr(&self, p: &Params) -> Option<f64> {
        if let Some(hr) = self.threshold_hr {
            return Some((hr - self.hr_rest) / (self.hr_max - self.hr_rest));
        }
        self.threshold_pace_s_per_km
            .map(|s| vo2r_for_flat_speed(p, self.vo2max, 1_000.0 / s))
    }

    pub fn athlete(&self, p: &Params) -> Athlete {
        Athlete {
            mass_kg: self.mass_kg,
            vo2max: self.vo2max,
            hr_max: self.hr_max,
            hr_rest: self.hr_rest,
            threshold_fcr: self.threshold_fcr(p),
            glycogen0_g: self.glycogen0_g(p),
        }
    }

    /// The local copy, `{"v":1,…}`.
    pub fn to_local_json(&self) -> String {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        value["v"] = 1.into();
        value.to_string()
    }

    /// A stored copy, re-validated: anything odd is no profile.
    pub fn from_local_json(text: &str) -> Option<Self> {
        let profile: Profile = serde_json::from_str(text).ok()?;
        Draft::from_profile(&profile).validate(true).ok()
    }
}

/// Fields of the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Mass,
    Vo2max,
    HrMax,
    HrRest,
    Age,
    Threshold,
    Stock,
    /// US-29.
    SweatRate,
    SweatTemp,
}

impl Field {
    pub const ALL: [Field; 9] = [
        Field::Mass,
        Field::Vo2max,
        Field::HrMax,
        Field::HrRest,
        Field::Age,
        Field::Threshold,
        Field::Stock,
        Field::SweatRate,
        Field::SweatTemp,
    ];

    /// `id` of the input (`pf-…`).
    pub fn id(self) -> &'static str {
        match self {
            Field::Mass => "pf-mass",
            Field::Vo2max => "pf-vo2max",
            Field::HrMax => "pf-hrmax",
            Field::HrRest => "pf-hrrest",
            Field::Age => "pf-age",
            Field::Threshold => "pf-threshold",
            Field::Stock => "pf-stock",
            Field::SweatRate => "pf-sweat",
            Field::SweatTemp => "pf-sweat-temp",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Field::ALL.into_iter().find(|f| f.id() == id)
    }
}

/// The threshold is typed as a HR or as a pace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThresholdKind {
    #[default]
    Hr,
    Pace,
}

/// The form as typed. Starts empty (PO choice 6.1 C), carbohydrates on
/// « Normal ».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub mass: String,
    pub vo2max: String,
    pub hr_max: String,
    pub hr_rest: String,
    pub age: String,
    pub threshold_kind: ThresholdKind,
    pub threshold: String,
    pub carbs: Carbs,
    pub stock: String,
    /// « Avancé › » open (stock in grams).
    pub advanced: bool,
    pub vo2max_estimated: bool,
    pub hr_max_estimated: bool,
    /// US-29: « Taux de sueur (L/h) », « mesuré à … °C », zone (1 … 5).
    pub sweat_rate: String,
    pub sweat_temp: String,
    pub sweat_zone: Option<u8>,
    /// US-33 (P1-3): the inline feedback of the last « Estimer ».
    pub estimate_note: Option<EstimateNote>,
}

/// US-33 (P1-3): what « Estimer » says next to its field: the value and the
/// method (`ok`), or which fields are missing — never silence.
#[derive(Clone, Debug, PartialEq)]
pub struct EstimateNote {
    /// The field estimated (VO2max or FC max).
    pub field: Field,
    pub ok: bool,
    /// « ≈ 52,4 ml·kg⁻¹·min⁻¹ » (ok) or the missing fields.
    pub text: String,
    /// « Uth 2004 : 15,3 × FC max / FC de repos = 15,3 × 190 / 56 » (ok).
    pub method: String,
}

/// « 68 », « 56,9 » (decimal comma).
pub fn format_number(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{:.0}", x)
    } else {
        format!("{:.1}", x).replace('.', ",")
    }
}

/// « 4:30 » from s/km.
pub fn format_pace_input(s: f64) -> String {
    let s = s.round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Text that is not a number (or not a pace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotANumber;

/// A number typed in French or English: `68`, `68,5`, `68.5`, spaces
/// allowed. `None` when empty, `Err` when not a number.
pub fn parse_number(text: &str) -> Result<Option<f64>, NotANumber> {
    let t: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{202f}' && *c != '\u{a0}')
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map(Some)
        .ok_or(NotANumber)
}

/// A pace typed `4:30`, `4′30″`, `4'30`, or minutes `4,5`; s/km.
pub fn parse_pace(text: &str) -> Result<Option<f64>, NotANumber> {
    let t = text
        .trim()
        .trim_end_matches("/km")
        .trim()
        .replace(['″', '"'], "");
    if t.is_empty() {
        return Ok(None);
    }
    if let Some((m, s)) = t.split_once([':', '′', '\'']) {
        let m: u32 = m.trim().parse().map_err(|_| NotANumber)?;
        let s = s.trim();
        let s: u32 = if s.is_empty() {
            0
        } else {
            s.parse().map_err(|_| NotANumber)?
        };
        if s >= 60 {
            return Err(NotANumber);
        }
        return Ok(Some(f64::from(m * 60 + s)));
    }
    parse_number(&t).map(|m| m.map(|m| m * 60.0))
}

fn in_range(x: f64, (lo, hi): (f64, f64)) -> bool {
    (lo..=hi).contains(&x)
}

impl Draft {
    pub fn from_profile(p: &Profile) -> Self {
        let (kind, threshold) = match (p.threshold_hr, p.threshold_pace_s_per_km) {
            (Some(hr), _) => (ThresholdKind::Hr, format_number(hr)),
            (None, Some(s)) => (ThresholdKind::Pace, format_pace_input(s)),
            _ => (ThresholdKind::Hr, String::new()),
        };
        Self {
            mass: format_number(p.mass_kg),
            vo2max: format_number(p.vo2max),
            hr_max: format_number(p.hr_max),
            hr_rest: format_number(p.hr_rest),
            age: p.age.map(format_number).unwrap_or_default(),
            threshold_kind: kind,
            threshold,
            carbs: p.carbs,
            stock: p.carb_stock_g.map(format_number).unwrap_or_default(),
            advanced: p.carb_stock_g.is_some(),
            vo2max_estimated: p.vo2max_estimated,
            hr_max_estimated: p.hr_max_estimated,
            sweat_rate: p.sweat_rate_l_h.map(format_number).unwrap_or_default(),
            sweat_temp: p.sweat_ref_temp_c.map(format_number).unwrap_or_default(),
            sweat_zone: p.sweat_ref_zone,
            estimate_note: None,
        }
    }

    /// The text of a field.
    pub fn get(&self, field: Field) -> &str {
        match field {
            Field::Mass => &self.mass,
            Field::Vo2max => &self.vo2max,
            Field::HrMax => &self.hr_max,
            Field::HrRest => &self.hr_rest,
            Field::Age => &self.age,
            Field::Threshold => &self.threshold,
            Field::Stock => &self.stock,
            Field::SweatRate => &self.sweat_rate,
            Field::SweatTemp => &self.sweat_temp,
        }
    }

    /// The user typed in `field`: its « Estimée » badge goes.
    pub fn set(&mut self, field: Field, text: &str) {
        if self.get(field) == text {
            return;
        }
        let slot = match field {
            Field::Mass => &mut self.mass,
            Field::Vo2max => {
                self.vo2max_estimated = false;
                &mut self.vo2max
            }
            Field::HrMax => {
                self.hr_max_estimated = false;
                &mut self.hr_max
            }
            Field::HrRest => &mut self.hr_rest,
            Field::Age => &mut self.age,
            Field::Threshold => &mut self.threshold,
            Field::Stock => &mut self.stock,
            Field::SweatRate => &mut self.sweat_rate,
            Field::SweatTemp => &mut self.sweat_temp,
        };
        *slot = text.to_string();
    }

    fn number(&self, field: Field) -> Option<f64> {
        parse_number(self.get(field)).ok().flatten()
    }

    /// « Estimer » the FC max from the age.
    pub fn estimate_hr_max(&mut self) -> Result<f64, &'static str> {
        match self.number(Field::Age) {
            Some(age) if in_range(age, AGE) => {
                let hr = estimate_hr_max(age);
                self.hr_max = format_number(hr);
                self.hr_max_estimated = true;
                Ok(hr)
            }
            Some(_) => Err("Âge entre 10 et 100 ans pour estimer la FC max."),
            None => Err("Saisissez votre âge pour estimer la FC max."),
        }
    }

    /// « Estimer » the VO2max from the two HRs.
    pub fn estimate_vo2max(&mut self) -> Result<f64, &'static str> {
        let max = self.number(Field::HrMax).filter(|&x| in_range(x, HR_MAX));
        let rest = self.number(Field::HrRest).filter(|&x| in_range(x, HR_REST));
        match (max, rest) {
            (Some(max), Some(rest)) if max - rest >= HR_RESERVE_MIN => {
                let v = estimate_vo2max(max, rest).clamp(VO2MAX.0, VO2MAX.1);
                self.vo2max = format_number(v);
                self.vo2max_estimated = true;
                Ok(v)
            }
            _ => Err("Saisissez la FC max et la FC de repos pour estimer le VO2max."),
        }
    }

    /// US-33 (P1-3): « Estimer » with its inline feedback (also stored in
    /// `estimate_note`). `vo2`: the VO2max (Uth 2004), else the FC max
    /// (Tanaka 2001).
    pub fn estimate_with_note(&mut self, vo2: bool) -> EstimateNote {
        let note = if vo2 {
            self.vo2max_note()
        } else {
            self.hr_max_note()
        };
        self.estimate_note = Some(note.clone());
        note
    }

    fn hr_max_note(&mut self) -> EstimateNote {
        let field = Field::HrMax;
        match self.estimate_hr_max() {
            Ok(hr) => {
                let age = self.number(Field::Age).unwrap_or_default();
                EstimateNote {
                    field,
                    ok: true,
                    text: format!("≈\u{a0}{}\u{202f}bpm", format_number(hr)),
                    method: format!(
                        "Tanaka 2001 : 208 − 0,7 × âge = 208 − 0,7 × {}",
                        format_number(age)
                    ),
                }
            }
            Err(_) => {
                let text = match parse_number(&self.age) {
                    Ok(Some(_)) => {
                        "Âge hors plage (10 à 100 ans) : corrigez l’âge pour estimer la FC max."
                    }
                    Err(_) => {
                        "Âge illisible : saisissez un nombre d’années pour estimer la FC max."
                    }
                    Ok(None) => "Il manque l’âge : saisissez-le pour estimer la FC max.",
                };
                EstimateNote {
                    field,
                    ok: false,
                    text: text.into(),
                    method: String::new(),
                }
            }
        }
    }

    fn vo2max_note(&mut self) -> EstimateNote {
        let field = Field::Vo2max;
        let max = self.number(Field::HrMax);
        let rest = self.number(Field::HrRest);
        match self.estimate_vo2max() {
            Ok(v) => EstimateNote {
                field,
                ok: true,
                text: format!("≈\u{a0}{}\u{202f}ml·kg⁻¹·min⁻¹", format_number(v)),
                method: format!(
                    "Uth 2004 : 15,3 × FC max / FC de repos = 15,3 × {} / {}",
                    format_number(max.unwrap_or_default()),
                    format_number(rest.unwrap_or_default())
                ),
            },
            Err(_) => {
                let max_ok = max.filter(|&x| in_range(x, HR_MAX));
                let rest_ok = rest.filter(|&x| in_range(x, HR_REST));
                let mut missing = Vec::new();
                let mut wrong = Vec::new();
                match (max, max_ok) {
                    (None, _) => missing.push("la FC max"),
                    (Some(_), None) => wrong.push("FC max entre 120 et 230\u{202f}bpm"),
                    _ => {}
                }
                match (rest, rest_ok) {
                    (None, _) => missing.push("la FC de repos"),
                    (Some(_), None) => wrong.push("FC de repos entre 30 et 110\u{202f}bpm"),
                    _ => {}
                }
                let text = if !missing.is_empty() {
                    let mut t =
                        format!("Il manque {} pour estimer le VO2max.", missing.join(" et "));
                    if max.is_none() && self.number(Field::Age).is_some_and(|a| in_range(a, AGE)) {
                        t.push_str(
                            " La FC max peut s’estimer depuis l’âge (« Estimer » ci-dessous).",
                        );
                    } else if max.is_none() {
                        t.push_str(
                            " Sans FC max mesurée, saisissez l’âge puis « Estimer » la FC max.",
                        );
                    }
                    t
                } else if !wrong.is_empty() {
                    format!("Valeurs hors plage : {}.", wrong.join(" ; "))
                } else {
                    format!(
                        "FC max − FC de repos inférieure à {}\u{202f}bpm : vérifiez les deux valeurs.",
                        format_number(HR_RESERVE_MIN)
                    )
                };
                EstimateNote {
                    field,
                    ok: false,
                    text,
                    method: String::new(),
                }
            }
        }
    }

    /// The profile, or the errors by field. `strict`: missing required
    /// fields are errors too (on « Enregistrer »); otherwise only what is
    /// typed and wrong is (while typing).
    pub fn validate(&self, strict: bool) -> Result<Profile, Vec<(Field, &'static str)>> {
        let mut errors = Vec::new();
        let req = |field: Field,
                   range: (f64, f64),
                   missing: &'static str,
                   wrong: &'static str,
                   errors: &mut Vec<(Field, &'static str)>| {
            match parse_number(self.get(field)) {
                Ok(Some(x)) if in_range(x, range) => Some(x),
                Ok(None) => {
                    if strict {
                        errors.push((field, missing));
                    }
                    None
                }
                _ => {
                    errors.push((field, wrong));
                    None
                }
            }
        };
        let mass = req(
            Field::Mass,
            MASS_KG,
            "Saisissez votre masse.",
            "Masse entre 30 et 200 kg.",
            &mut errors,
        );
        let vo2max = req(
            Field::Vo2max,
            VO2MAX,
            "Saisissez votre VO2max ou estimez-le.",
            "VO2max entre 20 et 90 ml·kg⁻¹·min⁻¹.",
            &mut errors,
        );
        let hr_max = req(
            Field::HrMax,
            HR_MAX,
            "Saisissez votre FC max ou estimez-la.",
            "FC max entre 120 et 230 bpm.",
            &mut errors,
        );
        let hr_rest = req(
            Field::HrRest,
            HR_REST,
            "Saisissez votre FC de repos.",
            "FC de repos entre 30 et 110 bpm.",
            &mut errors,
        );
        if let (Some(max), Some(rest)) = (hr_max, hr_rest) {
            if max - rest < HR_RESERVE_MIN {
                errors.push((
                    Field::HrRest,
                    "La FC de repos doit être inférieure d’au moins 30 bpm à la FC max.",
                ));
            }
        }
        let age = match parse_number(&self.age) {
            Ok(Some(a)) if in_range(a, AGE) => Some(a),
            Ok(None) => None,
            _ => {
                errors.push((Field::Age, "Âge entre 10 et 100 ans."));
                None
            }
        };
        let (mut threshold_hr, mut threshold_pace) = (None, None);
        match self.threshold_kind {
            ThresholdKind::Hr => match parse_number(&self.threshold) {
                Ok(None) => {}
                Ok(Some(t)) => match (hr_rest, hr_max) {
                    (Some(rest), Some(max)) if t > rest && t < max => threshold_hr = Some(t),
                    (Some(_), Some(_)) => errors.push((
                        Field::Threshold,
                        "Le seuil doit être entre la FC de repos et la FC max.",
                    )),
                    _ if in_range(t, (60.0, 230.0)) => threshold_hr = Some(t),
                    _ => errors.push((Field::Threshold, "Seuil entre 60 et 230 bpm.")),
                },
                Err(_) => errors.push((Field::Threshold, "Seuil entre 60 et 230 bpm.")),
            },
            ThresholdKind::Pace => match parse_pace(&self.threshold) {
                Ok(None) => {}
                Ok(Some(s)) if in_range(s, PACE_S_PER_KM) => threshold_pace = Some(s),
                _ => errors.push((
                    Field::Threshold,
                    "Allure seuil entre 2:30 et 15:00 min/km (ex. 4:30).",
                )),
            },
        }
        let stock = if self.advanced {
            match parse_number(&self.stock) {
                Ok(None) => None,
                Ok(Some(g)) if in_range(g, STOCK_G) => Some(g),
                _ => {
                    errors.push((Field::Stock, "Stock entre 100 et 1 000 g."));
                    None
                }
            }
        } else {
            None
        };
        // US-29, optional: the conditions only count with a rate.
        let sweat = match parse_number(&self.sweat_rate) {
            Ok(None) => None,
            Ok(Some(r)) if in_range(r, SWEAT_L_H) => Some(r),
            _ => {
                errors.push((Field::SweatRate, ERR_SWEAT));
                None
            }
        };
        let sweat_temp = match parse_number(&self.sweat_temp) {
            Ok(None) => None,
            Ok(Some(t)) if in_range(t, SWEAT_TEMP_C) => Some(t),
            _ => {
                errors.push((Field::SweatTemp, ERR_SWEAT_TEMP));
                None
            }
        };
        let (sweat_temp, sweat_zone) = if sweat.is_some() {
            (sweat_temp, self.sweat_zone.filter(|z| (1..=5).contains(z)))
        } else {
            (None, None)
        };
        if !errors.is_empty() {
            return Err(errors);
        }
        match (mass, vo2max, hr_max, hr_rest) {
            (Some(mass_kg), Some(vo2max), Some(hr_max), Some(hr_rest)) => Ok(Profile {
                mass_kg,
                vo2max,
                hr_max,
                hr_rest,
                age,
                threshold_hr,
                threshold_pace_s_per_km: threshold_pace,
                carbs: self.carbs,
                carb_stock_g: stock,
                vo2max_estimated: self.vo2max_estimated,
                hr_max_estimated: self.hr_max_estimated,
                sweat_rate_l_h: sweat,
                sweat_ref_temp_c: sweat_temp,
                sweat_ref_zone: sweat_zone,
            }),
            _ => Err(Vec::new()),
        }
    }
}

pub const ERR_SWEAT: &str = "Taux de sueur entre 0,3 et 3,0 L/h (ou vide : 1,0 L/h à mesurer).";
pub const ERR_SWEAT_TEMP: &str = "Température de mesure entre −10 et 40 °C.";

/// The US-29 columns of the row (`20261211200000_hydratation.sql`): left
/// out of the request when the account's table does not have them yet.
pub const SWEAT_COLUMNS: [&str; 3] = ["sweat_rate_l_h", "sweat_ref_temp_c", "sweat_ref_zone"];

/// One row of `public.profil_physio`. Column names match the migration (a
/// unit test checks them). `user_id` is the account; a row exists only with
/// consent (`consent_at`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfilPhysioRow {
    pub user_id: String,
    pub mass_kg: f64,
    pub vo2max: f64,
    pub hr_max: f64,
    pub hr_rest: f64,
    pub age: Option<f64>,
    pub threshold_hr: Option<f64>,
    pub threshold_pace_s_per_km: Option<f64>,
    pub carb_availability: Carbs,
    pub carb_stock_g: Option<f64>,
    pub vo2max_estimated: bool,
    pub hr_max_estimated: bool,
    pub source: String,
    /// ISO 8601 (UTC).
    pub consent_at: String,
    pub params_version: u32,
    /// US-29 (nullable columns; absent in rows written before).
    #[serde(default)]
    pub sweat_rate_l_h: Option<f64>,
    #[serde(default)]
    pub sweat_ref_temp_c: Option<f64>,
    #[serde(default)]
    pub sweat_ref_zone: Option<u8>,
}

/// `2026-12-05T14:03:00.000Z` from Unix ms.
pub fn iso_utc(ms: f64) -> String {
    let total_ms = ms.max(0.0).round() as i64;
    let days = total_ms.div_euclid(86_400_000);
    let rem = total_ms.rem_euclid(86_400_000);
    let (y, m, d) = crate::sun::civil_from_days(days);
    let (h, mi, s, ms) = (
        rem / 3_600_000,
        (rem / 60_000) % 60,
        (rem / 1_000) % 60,
        rem % 1_000,
    );
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{ms:03}Z")
}

impl ProfilPhysioRow {
    pub fn new(user_id: &str, p: &Profile, consent_at_ms: f64) -> Self {
        Self {
            user_id: user_id.to_string(),
            mass_kg: p.mass_kg,
            vo2max: p.vo2max,
            hr_max: p.hr_max,
            hr_rest: p.hr_rest,
            age: p.age,
            threshold_hr: p.threshold_hr,
            threshold_pace_s_per_km: p.threshold_pace_s_per_km,
            carb_availability: p.carbs,
            carb_stock_g: p.carb_stock_g,
            vo2max_estimated: p.vo2max_estimated,
            hr_max_estimated: p.hr_max_estimated,
            source: "manuel".into(),
            consent_at: iso_utc(consent_at_ms),
            params_version: Params::v1().version,
            sweat_rate_l_h: p.sweat_rate_l_h,
            sweat_ref_temp_c: p.sweat_ref_temp_c,
            sweat_ref_zone: p.sweat_ref_zone,
        }
    }

    /// The row as JSON for the request; `with_sweat: false` leaves the US-29
    /// columns out (a table without the migration yet: the rest is saved).
    pub fn to_json(&self, with_sweat: bool) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if !with_sweat {
            if let Some(o) = v.as_object_mut() {
                for c in SWEAT_COLUMNS {
                    o.remove(c);
                }
            }
        }
        v
    }

    /// The profile (re-validated) and the consent instant, from a row
    /// read back (extra columns such as `created_at` are ignored).
    pub fn from_json(value: &serde_json::Value) -> Option<(Profile, f64)> {
        let row: ProfilPhysioRow = serde_json::from_value(value.clone()).ok()?;
        let consent = crate::account::parse_timestamp_ms(&row.consent_at)?;
        let profile = Profile {
            mass_kg: row.mass_kg,
            vo2max: row.vo2max,
            hr_max: row.hr_max,
            hr_rest: row.hr_rest,
            age: row.age,
            threshold_hr: row.threshold_hr,
            threshold_pace_s_per_km: row.threshold_pace_s_per_km,
            carbs: row.carb_availability,
            carb_stock_g: row.carb_stock_g,
            vo2max_estimated: row.vo2max_estimated,
            hr_max_estimated: row.hr_max_estimated,
            sweat_rate_l_h: row.sweat_rate_l_h,
            sweat_ref_temp_c: row.sweat_ref_temp_c,
            sweat_ref_zone: row.sweat_ref_zone,
        };
        let profile = Draft::from_profile(&profile).validate(true).ok()?;
        Some((profile, consent))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn draft() -> Draft {
        Draft {
            mass: "68".into(),
            vo2max: "52".into(),
            hr_max: "186".into(),
            hr_rest: "50".into(),
            ..Draft::default()
        }
    }

    /// US-33 (P1-3): « Estimer » always answers inline — value, method and
    /// tag, or the missing fields.
    #[test]
    fn estimate_notes_say_value_and_method_or_what_is_missing() {
        let mut d = Draft {
            hr_max: "190".into(),
            hr_rest: "56".into(),
            ..Draft::default()
        };
        let n = d.estimate_with_note(true);
        assert!(n.ok);
        assert_eq!(n.field, Field::Vo2max);
        assert_eq!(n.text, "≈\u{a0}51,9\u{202f}ml·kg⁻¹·min⁻¹");
        assert_eq!(
            n.method,
            "Uth 2004 : 15,3 × FC max / FC de repos = 15,3 × 190 / 56"
        );
        assert_eq!(d.vo2max, "51,9");
        assert!(d.vo2max_estimated);
        assert_eq!(d.estimate_note.as_ref(), Some(&n));

        // Nothing typed: both HRs named, and the way to the FC max.
        let mut e = Draft::default();
        let n = e.estimate_with_note(true);
        assert!(!n.ok);
        assert!(
            n.text.starts_with("Il manque la FC max et la FC de repos"),
            "{}",
            n.text
        );
        assert!(n.text.contains("l’âge"), "{}", n.text);
        assert!(e.vo2max.is_empty());
        // Only the resting HR missing, the age there.
        let mut e = Draft {
            hr_max: "185".into(),
            age: "40".into(),
            ..Draft::default()
        };
        let n = e.estimate_with_note(true);
        assert_eq!(n.text, "Il manque la FC de repos pour estimer le VO2max.");
        // Out of range, then a reserve too small.
        let mut e = Draft {
            hr_max: "300".into(),
            hr_rest: "50".into(),
            ..Draft::default()
        };
        assert!(e
            .estimate_with_note(true)
            .text
            .contains("FC max entre 120 et 230"));
        let mut e = Draft {
            hr_max: "130".into(),
            hr_rest: "110".into(),
            ..Draft::default()
        };
        assert!(e.estimate_with_note(true).text.contains("inférieure à 30"));

        // FC max from the age (Tanaka 2001), or the age asked for.
        let mut h = Draft {
            age: "40".into(),
            ..Draft::default()
        };
        let n = h.estimate_with_note(false);
        assert!(n.ok);
        assert_eq!(n.field, Field::HrMax);
        assert_eq!(n.text, "≈\u{a0}180\u{202f}bpm");
        assert_eq!(n.method, "Tanaka 2001 : 208 − 0,7 × âge = 208 − 0,7 × 40");
        let mut h = Draft::default();
        let n = h.estimate_with_note(false);
        assert!(!n.ok);
        assert_eq!(
            n.text,
            "Il manque l’âge : saisissez-le pour estimer la FC max."
        );
        let mut h = Draft {
            age: "7".into(),
            ..Draft::default()
        };
        assert!(h
            .estimate_with_note(false)
            .text
            .starts_with("Âge hors plage"));
    }

    #[test]
    fn form_starts_empty_with_normal_carbs() {
        let d = Draft::default();
        for f in Field::ALL {
            assert!(d.get(f).is_empty(), "{f:?}");
        }
        assert_eq!(d.carbs, Carbs::Normal);
        assert!(!d.vo2max_estimated && !d.hr_max_estimated);
        // Nothing typed: no error while typing, four required on save.
        assert_eq!(d.validate(false).unwrap_err().len(), 0);
        assert_eq!(d.validate(true).unwrap_err().len(), 4);
    }

    /// Tanaka: 208 − 0,7 × 40 = 180; Uth: 15,3 × 186 / 50 = 56,9.
    #[test]
    fn estimer_formulas_and_badges() {
        assert_eq!(estimate_hr_max(40.0), 180.0);
        assert_eq!(estimate_hr_max(31.0), 186.0);
        assert_eq!(estimate_vo2max(186.0, 50.0), 56.9);
        let mut d = Draft::default();
        assert!(d.estimate_hr_max().is_err());
        d.set(Field::Age, "40");
        assert_eq!(d.estimate_hr_max(), Ok(180.0));
        assert_eq!(d.hr_max, "180");
        assert!(d.hr_max_estimated);
        assert!(d.estimate_vo2max().is_err());
        d.set(Field::HrRest, "50");
        assert_eq!(d.estimate_vo2max(), Ok(55.1));
        assert_eq!(d.vo2max, "55,1");
        assert!(d.vo2max_estimated);
        // Editing the value removes its badge; the same text keeps it.
        d.set(Field::Vo2max, "55,1");
        assert!(d.vo2max_estimated);
        d.set(Field::Vo2max, "54");
        assert!(!d.vo2max_estimated);
        d.set(Field::HrMax, "182");
        assert!(!d.hr_max_estimated);
    }

    #[test]
    fn validation_ranges_in_french() {
        let ok = draft().validate(true).unwrap();
        assert_eq!(ok.mass_kg, 68.0);
        assert_eq!(ok.carbs, Carbs::Normal);
        let mut d = draft();
        d.set(Field::Mass, "68,5");
        assert_eq!(d.validate(true).unwrap().mass_kg, 68.5);
        let err = |d: &Draft| d.validate(false).unwrap_err();
        d.set(Field::Mass, "12");
        assert_eq!(err(&d), vec![(Field::Mass, "Masse entre 30 et 200 kg.")]);
        d.set(Field::Mass, "abc");
        assert_eq!(err(&d)[0].0, Field::Mass);
        let mut d = draft();
        d.set(Field::HrRest, "170");
        assert!(err(&d)[0].1.contains("FC de repos"));
        let mut d = draft();
        d.set(Field::Vo2max, "120");
        assert!(err(&d)[0].1.starts_with("VO2max entre 20 et 90"));
        let mut d = draft();
        d.set(Field::HrMax, "250");
        assert_eq!(err(&d)[0].0, Field::HrMax);
        let mut d = draft();
        d.set(Field::Age, "7");
        assert_eq!(err(&d)[0].1, "Âge entre 10 et 100 ans.");
        let mut d = draft();
        d.set(Field::Threshold, "200");
        assert!(err(&d)[0].1.contains("entre la FC de repos et la FC max"));
        d.set(Field::Threshold, "165");
        assert_eq!(d.validate(true).unwrap().threshold_hr, Some(165.0));
        d.threshold_kind = ThresholdKind::Pace;
        d.set(Field::Threshold, "4:30");
        assert_eq!(
            d.validate(true).unwrap().threshold_pace_s_per_km,
            Some(270.0)
        );
        d.set(Field::Threshold, "1:00");
        assert!(err(&d)[0].1.contains("Allure seuil"));
        let mut d = draft();
        d.advanced = true;
        d.set(Field::Stock, "50");
        assert_eq!(err(&d), vec![(Field::Stock, "Stock entre 100 et 1 000 g.")]);
        d.set(Field::Stock, "600");
        let p = d.validate(true).unwrap();
        assert_eq!(p.glycogen0_g(Params::v1()), 600.0);
        // Stock ignored when « Avancé » is closed.
        d.advanced = false;
        let p = d.validate(true).unwrap();
        assert_eq!(p.glycogen0_g(Params::v1()), 540.0);
    }

    #[test]
    fn numbers_and_paces() {
        assert_eq!(parse_number(" 68,5 "), Ok(Some(68.5)));
        assert_eq!(parse_number("1\u{202f}000"), Ok(Some(1_000.0)));
        assert_eq!(parse_number(""), Ok(None));
        assert!(parse_number("x").is_err());
        assert_eq!(parse_pace("4:30"), Ok(Some(270.0)));
        assert_eq!(parse_pace("4′30″"), Ok(Some(270.0)));
        assert_eq!(parse_pace("4,5"), Ok(Some(270.0)));
        assert!(parse_pace("4:75").is_err());
        assert_eq!(format_number(56.9), "56,9");
        assert_eq!(format_pace_input(270.0), "4:30");
    }

    #[test]
    fn presets_threshold_and_athlete() {
        let p = Params::v1();
        assert_eq!(Carbs::Low.preset_g(p), 293.0);
        assert_eq!(Carbs::High.preset_g(p), 639.0);
        let mut prof = draft().validate(true).unwrap();
        prof.threshold_hr = Some(162.0);
        assert!((prof.threshold_fcr(p).unwrap() - 112.0 / 136.0).abs() < 1e-12);
        let a = prof.athlete(p);
        assert_eq!((a.mass_kg, a.glycogen0_g), (68.0, 540.0));
    }

    #[test]
    fn local_copy_round_trip_and_rejects_odd_values() {
        let prof = draft().validate(true).unwrap();
        let json = prof.to_local_json();
        assert!(json.contains("\"v\":1"));
        assert_eq!(Profile::from_local_json(&json), Some(prof.clone()));
        assert_eq!(Profile::from_local_json("{}"), None);
        let mut bad = prof;
        bad.mass_kg = 5.0;
        assert_eq!(Profile::from_local_json(&bad.to_local_json()), None);
    }

    /// US-29: optional sweat fields; empty → none (1,0 L/h « à mesurer »
    /// in the model); ranges in French; conditions only with a rate.
    #[test]
    fn sweat_fields_are_optional_and_checked() {
        let p = draft().validate(true).unwrap();
        assert_eq!(
            (p.sweat_rate_l_h, p.sweat_ref_temp_c, p.sweat_ref_zone),
            (None, None, None)
        );
        let mut d = draft();
        d.set(Field::SweatRate, "1,4");
        d.set(Field::SweatTemp, "28");
        d.sweat_zone = Some(3);
        let p = d.validate(true).unwrap();
        assert_eq!(
            (p.sweat_rate_l_h, p.sweat_ref_temp_c, p.sweat_ref_zone),
            (Some(1.4), Some(28.0), Some(3))
        );
        assert_eq!(Draft::from_profile(&p).sweat_rate, "1,4");
        assert_eq!(Draft::from_profile(&p).sweat_zone, Some(3));
        d.set(Field::SweatRate, "0,2");
        assert_eq!(
            d.validate(false).unwrap_err(),
            vec![(Field::SweatRate, ERR_SWEAT)]
        );
        d.set(Field::SweatRate, "3,5");
        assert!(d.validate(true).is_err());
        d.set(Field::SweatRate, "x");
        assert!(d.validate(true).is_err());
        d.set(Field::SweatRate, "1");
        d.set(Field::SweatTemp, "45");
        assert_eq!(
            d.validate(false).unwrap_err(),
            vec![(Field::SweatTemp, ERR_SWEAT_TEMP)]
        );
        d.set(Field::SweatTemp, "−5".replace('−', "-").as_str());
        assert_eq!(d.validate(true).unwrap().sweat_ref_temp_c, Some(-5.0));
        // No rate: the conditions are not kept.
        d.set(Field::SweatRate, "");
        let p = d.validate(true).unwrap();
        assert_eq!((p.sweat_ref_temp_c, p.sweat_ref_zone), (None, None));
    }

    /// A profile saved before US-29 (no sweat keys) loads unchanged.
    #[test]
    fn profiles_saved_before_us29_load() {
        let old = r#"{"mass_kg":68.0,"vo2max":52.0,"hr_max":186.0,"hr_rest":50.0,"age":null,"threshold_hr":null,"threshold_pace_s_per_km":null,"carbs":"normal","carb_stock_g":null,"vo2max_estimated":false,"hr_max_estimated":false,"v":1}"#;
        let p = Profile::from_local_json(old).unwrap();
        assert_eq!(p, draft().validate(true).unwrap());
        assert_eq!(p.sweat_rate_l_h, None);
        let mut with = p.clone();
        with.sweat_rate_l_h = Some(1.2);
        assert_eq!(Profile::from_local_json(&with.to_local_json()), Some(with));
        // A row read back from a table without the US-29 columns.
        let row = ProfilPhysioRow::new("u1", &p, 1_796_479_380_000.0);
        let v = row.to_json(false);
        for c in SWEAT_COLUMNS {
            assert!(v.get(c).is_none(), "{c}");
        }
        assert_eq!(ProfilPhysioRow::from_json(&v).unwrap().0, p);
        assert!(row.to_json(true).get("sweat_rate_l_h").is_some());
    }

    #[test]
    fn iso_timestamp() {
        assert_eq!(iso_utc(0.0), "1970-01-01T00:00:00.000Z");
        let ms = 1_796_479_380_000.0;
        let text = iso_utc(ms);
        assert_eq!(crate::account::parse_timestamp_ms(&text), Some(ms));
    }

    #[test]
    fn row_matches_the_migration_columns() {
        let prof = draft().validate(true).unwrap();
        let row = ProfilPhysioRow::new("u1", &prof, 1_796_479_380_000.0);
        let value = serde_json::to_value(&row).unwrap();
        // US-29: the sweat columns live in the later migration.
        let migration = concat!(
            include_str!("../../../../supabase/migrations/20261205110000_profil_physio.sql"),
            include_str!("../../../../supabase/migrations/20261211200000_hydratation.sql")
        );
        for key in value.as_object().unwrap().keys() {
            assert!(
                migration.contains(&format!("  {key} ")),
                "column {key} is missing from the migration"
            );
        }
        for extra in ["created_at", "updated_at"] {
            assert!(migration.contains(&format!("  {extra} ")));
        }
        assert_eq!(value["source"], "manuel");
        assert_eq!(value["carb_availability"], "normal");
        assert_eq!(value["params_version"], 1);
        let mut back = value.clone();
        back["created_at"] = "2026-12-05T10:00:00+00:00".into();
        let (p2, consent) = ProfilPhysioRow::from_json(&back).unwrap();
        assert_eq!(p2, prof);
        assert_eq!(consent, 1_796_479_380_000.0);
    }
}
