//! The weather at a point: the cell's values brought to an altitude, and
//! what the physiological model reads from them. This is the read-only API
//! US-29 (hydration) and US-31 (clothing) will plug into.
//!
//! * temperature by the 6,5 °C/km gradient; humidity and wind unchanged;
//! * « ressenti » (JAG/TI wind chill), an indicator only;
//! * grip (page US-30): wet ground → +0,05 on rock and scree; fresh snow
//!   above the 0 °C isotherm → the surface counts as snow;
//! * thermoregulation: Steadman's apparent temperature → the multiplier of
//!   the US-25 drift (displayed HR only; Ḗ never changes).
//!
//! * US-29 (done, `crate::physio::hydratation`) — sweat `taux_profil × g_T
//!   × g_I × g_V`: `g_T` reads [`Conditions::apparent_c`] (Steadman, so the
//!   humidity counts) at the runner; the fluid drift factor (`d_ref`
//!   between +5 % and +10 %, Hamilton et al. 1991) multiplies the
//!   `drift_scale` this module puts in the modifiers
//!   (`hydratation::combined_drift_scale`, applied by
//!   `physio::session::Realiste::mods_now` on top of [`physio_modifiers`]);
//!   the « point d'eau » filter of US-27 does not depend on the weather.
//!
//! * US-31 (done, `crate::physio::thermique`) — IREQ (ISO 11079) inputs:
//!   [`Conditions::t_c`], `rh_pct`, [`Conditions::wind_mps`] (10 m, × 2/3
//!   at body height) and [`Conditions::precip_mm_h`] for the wetting of a
//!   non-waterproof layer (`ThermalWeather::of`); the cold effect (Souffle
//!   recharging 30 % slower) is `Modifiers::souffle_refill_scale`, set by
//!   `Realiste::mods_now` — nothing is cold here.
//!
//! Extension points (not implemented here):
//! * US-28 — the Sac's forecast banner (« Prévision 9 h – 15 h · 3 000 m
//!   : … ») reads the hours of [`super::cache::Meteo::forecast`] and brings
//!   each to the altitude with [`super::atmo::temperature_at`]; it shows
//!   [`super::ui::CREDIT_TEXT`] under it.

use super::atmo::{apparent_temperature, heat_drift_scale, kmh_to_mps, temperature_at, wind_chill};
use super::cache::Source;
use super::openmeteo::CellValues;
use super::params::MeteoParams;
use super::wmo::{describe, Sky};
use crate::physio::model::{m_tech, Modifiers, Surface};
use crate::physio::params::Params;
use crate::trails::Difficulty;

/// Ground state at a point (page US-30, « Adhérence (hypothèse) »).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grip {
    /// Rain in the recent window, above the 0 °C isotherm or not snowing.
    pub wet: bool,
    /// Snow in the recent window at this altitude.
    pub fresh_snow: bool,
}

impl Grip {
    pub fn neutral(self) -> bool {
        !self.wet && !self.fresh_snow
    }
}

/// The weather at one altitude. `Copy`: computed every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conditions {
    pub altitude_m: f64,
    /// Air temperature at the altitude, °C.
    pub t_c: f64,
    pub rh_pct: f64,
    /// Wind at 10 m (no altitude correction, hypothesis), m/s.
    pub wind_mps: f64,
    /// Where the wind comes from, degrees.
    pub wind_dir_deg: f64,
    pub gust_mps: f64,
    /// Hour in progress, mm/h of water.
    pub precip_mm_h: f64,
    pub snowfall_cm_h: f64,
    /// Cloud cover, 0 … 1.
    pub cloud: f64,
    /// It precipitates now, and as snow at this altitude.
    pub precipitating: bool,
    pub snowing: bool,
    pub wet: bool,
    pub fresh_snow: bool,
    /// « Ressenti » (wind chill) when in its domain.
    pub wind_chill_c: Option<f64>,
    /// Steadman's apparent temperature, °C.
    pub apparent_c: f64,
    /// Multiplier of the US-25 drift (1 in the comfortable band).
    pub drift_scale: f64,
    pub code: u16,
    pub sky: Sky,
    pub source: Source,
    /// US-35: soil humidity H (0 … 1). US-30's instant rule: 1 when wet.
    pub ground_h: f64,
    /// US-35: share of the precipitation falling as snow at this altitude
    /// (phase 0 / 2 °C; US-30's instant rule: 0 or 1).
    pub snow_share: f64,
    /// US-35: visibility, m (the source's, else the named fallback).
    pub visibility_m: f64,
}

impl Conditions {
    pub fn grip(&self) -> Grip {
        Grip {
            wet: self.wet,
            fresh_snow: self.fresh_snow,
        }
    }

    pub fn label(&self) -> &'static str {
        describe(self.code).0
    }

    pub fn wind_kmh(&self) -> f64 {
        self.wind_mps * 3.6
    }
}

/// Snow rather than rain at `z`: at or below 0 °C there, or the cell
/// reports snowfall and `z` is at least as high as the cell.
fn snow_phase(v: &CellValues, t_z: f64, z: f64, snow_cm: f64) -> bool {
    t_z <= 0.0 || (snow_cm > 0.0 && z >= v.elevation_m)
}

/// The cell's values at altitude `z` (m).
pub fn conditions_at(p: &MeteoParams, v: &CellValues, source: Source, z: f64) -> Conditions {
    let t_c = temperature_at(p, v.t_c, v.elevation_m, z);
    let wind_mps = kmh_to_mps(v.wind_kmh);
    let recent = v.recent_precip_mm >= p.grip.wet_min_mm;
    let recent_snow = snow_phase(v, t_c, z, v.recent_snow_cm);
    let precipitating = v.precip_mm_h > 0.0;
    let apparent_c = apparent_temperature(t_c, v.rh_pct, wind_mps);
    let snowing = precipitating && snow_phase(v, t_c, z, v.snowfall_cm_h);
    let wet = recent && !recent_snow;
    Conditions {
        altitude_m: z,
        t_c,
        rh_pct: v.rh_pct,
        wind_mps,
        wind_dir_deg: v.wind_dir_deg,
        gust_mps: kmh_to_mps(v.gust_kmh),
        precip_mm_h: v.precip_mm_h,
        snowfall_cm_h: v.snowfall_cm_h,
        cloud: (v.cloud_pct / 100.0).clamp(0.0, 1.0),
        precipitating,
        snowing,
        wet,
        fresh_snow: recent && recent_snow,
        wind_chill_c: wind_chill(p, t_c, v.wind_kmh),
        apparent_c,
        drift_scale: heat_drift_scale(p, apparent_c),
        code: v.code,
        sky: describe(v.code).1,
        source,
        ground_h: if wet { 1.0 } else { 0.0 },
        snow_share: if snowing { 1.0 } else { 0.0 },
        visibility_m: super::series::fallback_visibility(
            &p.evolution,
            v.rh_pct,
            v.cloud_pct,
            v.precip_mm_h,
            snowing,
        ),
    }
}

/// US-35: the weather at altitude `z` from an interpolated sample and the
/// runner's ground state: the phase at this altitude (0 / 2 °C), « en
/// cours » from 0,1 mm/h, wet ground for H ≥ 0,5, fresh snow by the 6 h
/// rule (a fresh snow is not « wet »: it counts as snow), the interpolated
/// visibility. Every other quantity is [`conditions_at`]'s.
pub fn conditions_evolving(
    p: &MeteoParams,
    sample: &super::series::WxSample,
    source: Source,
    z: f64,
    ground: &super::series::GroundState,
) -> Conditions {
    let ev = &p.evolution;
    let mut c = conditions_at(p, &sample.values(), source, z);
    let share = super::series::snow_fraction(ev, c.t_c);
    let fresh = ground.fresh_snow(ev);
    c.precipitating = sample.precip_mm_h >= ev.precipitation_min_mm_h;
    c.snow_share = share;
    c.snowing = c.precipitating && share >= 0.5;
    c.fresh_snow = fresh;
    c.wet = ground.wet(ev) && !fresh;
    c.ground_h = ground.h;
    c.visibility_m = sample.visibility_m;
    c
}

/// US-35: `m_tech` with the progressive grip: fresh snow counts as snow
/// (as [`m_tech_with_grip`]); otherwise `+ wet_extra × H` on rock and scree
/// (+0,05 on a saturated ground, nothing on a dry one).
pub fn m_tech_with_wetness(
    params: &Params,
    meteo: &MeteoParams,
    trail: Option<Difficulty>,
    surface: Surface,
    h: f64,
    fresh_snow: bool,
) -> f64 {
    if fresh_snow {
        return m_tech_with_grip(
            params,
            meteo,
            trail,
            surface,
            Grip {
                wet: false,
                fresh_snow: true,
            },
        );
    }
    let base = m_tech(params, trail, surface);
    let listed = surface
        .key()
        .is_some_and(|k| meteo.grip.wet_surfaces.iter().any(|w| w == k));
    if listed {
        base + meteo.grip.wet_extra * h.clamp(0.0, 1.0)
    } else {
        base
    }
}

/// Only the grip at `z`, for the per-segment estimate (US-27): the same
/// rule as [`conditions_at`], fewer operations.
pub fn grip_at(p: &MeteoParams, v: &CellValues, z: f64) -> Grip {
    if v.recent_precip_mm < p.grip.wet_min_mm {
        return Grip::default();
    }
    let t = temperature_at(p, v.t_c, v.elevation_m, z);
    let snow = snow_phase(v, t, z, v.recent_snow_cm);
    Grip {
        wet: !snow,
        fresh_snow: snow,
    }
}

/// A key of what the grip depends on: 0 when nothing fell in the recent
/// window (dry at every altitude), else the values that place the 0 °C
/// isotherm and the phase. The discovery re-estimates its routes only when
/// it changes.
pub fn grip_signature(p: &MeteoParams, v: Option<&CellValues>) -> u64 {
    match v {
        Some(v) if v.recent_precip_mm >= p.grip.wet_min_mm => {
            (v.t_c.to_bits() ^ v.elevation_m.to_bits().rotate_left(17))
                ^ u64::from(v.recent_snow_cm > 0.0) << 1
                | 1
        }
        _ => 0,
    }
}

/// `m_tech` with the grip (page US-30): fresh snow counts the surface as
/// snow (a glacier stays a glacier, its malus is the larger); wet ground
/// adds +0,05 on rock and scree only. Neutral grip: exactly
/// [`m_tech`].
pub fn m_tech_with_grip(
    params: &Params,
    meteo: &MeteoParams,
    trail: Option<Difficulty>,
    surface: Surface,
    grip: Grip,
) -> f64 {
    if grip.fresh_snow {
        let s = if surface == Surface::Glacier {
            Surface::Glacier
        } else {
            Surface::Snow
        };
        return m_tech(params, trail, s);
    }
    let base = m_tech(params, trail, surface);
    let wet_listed = surface
        .key()
        .is_some_and(|k| meteo.grip.wet_surfaces.iter().any(|w| w == k));
    if grip.wet && wet_listed {
        base + meteo.grip.wet_extra
    } else {
        base
    }
}

/// The US-25 extension points filled from the weather. `ambient_c` and
/// `wind_mps` are informative (nothing in the model reads them in v1; US-29
/// and US-31 will); `drift_scale` is `None` in the comfortable band, so
/// neutral weather is exactly `Modifiers::default()` there. Ḗ never
/// depends on them.
///
/// US-29: the fluid-balance drift factor multiplies this `drift_scale` in
/// `Realiste::mods_now` (the viewer rewrites these modifiers every frame).
/// US-31: the cold effect (Souffle) is `Modifiers::souffle_refill_scale`,
/// set by `Realiste::mods_now` from the clothing balance, not here (it
/// stays `None` from this function).
pub fn physio_modifiers(base: Modifiers, c: Option<&Conditions>) -> Modifiers {
    let Some(c) = c else {
        return base;
    };
    Modifiers {
        ambient_c: Some(c.t_c),
        wind_mps: Some(c.wind_mps),
        drift_scale: (c.drift_scale != 1.0).then_some(c.drift_scale),
        ..base
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::scenario::ScenarioId;
    use super::*;

    pub fn mp() -> &'static MeteoParams {
        MeteoParams::v1()
    }

    pub fn at(id: ScenarioId, z: f64) -> Conditions {
        conditions_at(mp(), &id.scenario().values, Source::Scenario(id), z)
    }

    #[test]
    fn temperature_follows_the_gradient_and_wind_stays() {
        let c = at(ScenarioId::BeauFroid, 1_810.0);
        assert!((c.t_c - 0.6).abs() < 1e-9);
        let high = at(ScenarioId::BeauFroid, 3_404.0);
        assert!((high.t_c - (-5.9 - 6.5 * 0.594)).abs() < 1e-9);
        assert_eq!(c.wind_mps, high.wind_mps);
        assert!((c.wind_kmh() - 8.0).abs() < 1e-9);
        assert_eq!(c.label(), "Ciel clair");
        assert_eq!(c.cloud, 0.0);
        // Ressenti in its domain only.
        assert!(high.wind_chill_c.unwrap() < high.t_c);
        let hot = at(ScenarioId::Chaud, 2_000.0);
        assert!(hot.wind_chill_c.is_none());
    }

    #[test]
    fn grip_wet_rain_and_fresh_snow_above_the_isotherm() {
        // Pluie: 8,5 °C at 2 810 m, isotherm ≈ 4 118 m: wet everywhere here.
        for z in [1_200.0, 2_810.0, 3_404.0] {
            let g = at(ScenarioId::Pluie, z).grip();
            assert_eq!(
                g,
                Grip {
                    wet: true,
                    fresh_snow: false
                },
                "{z}"
            );
            assert_eq!(grip_at(mp(), &ScenarioId::Pluie.scenario().values, z), g);
        }
        // Neige: −5,9 °C at 2 810 m, isotherm ≈ 1 902 m: wet below, snow above.
        let v = ScenarioId::Neige.scenario().values;
        assert_eq!(
            grip_at(mp(), &v, 1_500.0),
            Grip {
                wet: true,
                fresh_snow: false
            }
        );
        assert_eq!(
            grip_at(mp(), &v, 1_950.0),
            Grip {
                wet: false,
                fresh_snow: true
            }
        );
        assert_eq!(
            grip_at(mp(), &v, 3_000.0),
            Grip {
                wet: false,
                fresh_snow: true
            }
        );
        assert!(at(ScenarioId::Neige, 3_000.0).snowing);
        assert!(!at(ScenarioId::Neige, 1_500.0).snowing);
        // Dry scenarios: nothing.
        for id in [
            ScenarioId::BeauFroid,
            ScenarioId::Chaud,
            ScenarioId::VentFort,
        ] {
            for z in [1_000.0, 3_000.0] {
                assert!(at(id, z).grip().neutral(), "{id:?} {z}");
                assert!(grip_at(mp(), &id.scenario().values, z).neutral());
            }
        }
        // Below the threshold of the window: dry.
        let mut drizzle = v;
        drizzle.recent_precip_mm = 0.1;
        assert!(grip_at(mp(), &drizzle, 3_000.0).neutral());
        // Snowfall reported by the cell at +1 °C: snow at and above the cell.
        let mut sleet = v;
        sleet.t_c = 1.0;
        assert!(grip_at(mp(), &sleet, 2_810.0).fresh_snow);
        assert!(grip_at(mp(), &sleet, 2_700.0).wet);
    }

    #[test]
    fn grip_adds_0_05_on_wet_rock_and_scree_only_and_snow_counts_as_snow() {
        let p = Params::v1();
        let wet = Grip {
            wet: true,
            fresh_snow: false,
        };
        let snow = Grip {
            wet: false,
            fresh_snow: true,
        };
        let t3 = Some(Difficulty::T3);
        for s in [
            Surface::Normal,
            Surface::Gravel,
            Surface::Rock,
            Surface::Scree,
            Surface::Snow,
            Surface::Glacier,
        ] {
            let dry = m_tech(p, t3, s);
            assert_eq!(
                m_tech_with_grip(p, mp(), t3, s, Grip::default()),
                dry,
                "{s:?}"
            );
            let w = m_tech_with_grip(p, mp(), t3, s, wet);
            let extra = if matches!(s, Surface::Rock | Surface::Scree) {
                0.05
            } else {
                0.0
            };
            assert!((w - dry - extra).abs() < 1e-12, "{s:?}");
            let sn = m_tech_with_grip(p, mp(), t3, s, snow);
            let expected = if s == Surface::Glacier {
                m_tech(p, t3, Surface::Glacier)
            } else {
                m_tech(p, t3, Surface::Snow)
            };
            assert_eq!(sn, expected, "{s:?}");
        }
        // T3 rock: 1,10 + 0,05 dry, + 0,05 wet; snow: 1,10 + 0,15.
        assert!((m_tech_with_grip(p, mp(), t3, Surface::Rock, wet) - 1.20).abs() < 1e-12);
        assert!((m_tech_with_grip(p, mp(), t3, Surface::Normal, snow) - 1.25).abs() < 1e-12);
        assert!((m_tech_with_grip(p, mp(), None, Surface::Scree, wet) - 1.15).abs() < 1e-12);
    }

    #[test]
    fn thermoregulation_neutral_except_heat() {
        for id in [
            ScenarioId::BeauFroid,
            ScenarioId::VentFort,
            ScenarioId::Neige,
        ] {
            for z in [1_000.0, 2_000.0, 3_400.0] {
                assert_eq!(at(id, z).drift_scale, 1.0, "{id:?} {z}");
            }
        }
        // Pluie (8,5 °C, 87 % at 2 810 m): neutral from 2 000 m up; warm and
        // humid low in the valleys (17 °C at 1 500 m: AT ≈ 16,7 °C).
        for z in [2_000.0, 2_810.0, 3_400.0] {
            assert_eq!(at(ScenarioId::Pluie, z).drift_scale, 1.0, "{z}");
        }
        assert!(at(ScenarioId::Pluie, 1_500.0).drift_scale > 1.0);
        // Chaud: 20,5 °C at 2 810 m → 25,8 °C at 2 000 m, 23 %, light wind.
        let hot = at(ScenarioId::Chaud, 2_000.0);
        assert!((hot.t_c - 25.765).abs() < 1e-9);
        assert!(
            hot.apparent_c > 22.0 && hot.apparent_c < 25.0,
            "{}",
            hot.apparent_c
        );
        assert!(
            hot.drift_scale > 1.4 && hot.drift_scale < 1.7,
            "{}",
            hot.drift_scale
        );
        // Hotter lower down.
        assert!(at(ScenarioId::Chaud, 1_500.0).drift_scale > hot.drift_scale);
        // More wind, less drift.
        let mut windy = ScenarioId::Chaud.scenario().values;
        windy.wind_kmh = 30.0;
        let w = conditions_at(mp(), &windy, Source::Fallback, 2_000.0);
        assert!(w.drift_scale < hot.drift_scale);
    }

    #[test]
    fn grip_signature_is_zero_when_dry() {
        assert_eq!(grip_signature(mp(), None), 0);
        for id in [
            ScenarioId::BeauFroid,
            ScenarioId::Chaud,
            ScenarioId::VentFort,
        ] {
            assert_eq!(grip_signature(mp(), Some(&id.scenario().values)), 0);
        }
        let rain = grip_signature(mp(), Some(&ScenarioId::Pluie.scenario().values));
        let snow = grip_signature(mp(), Some(&ScenarioId::Neige.scenario().values));
        assert!(rain != 0 && snow != 0 && rain != snow);
    }

    #[test]
    fn modifiers_neutral_without_weather_or_in_the_comfortable_band() {
        let base = Modifiers::default();
        assert_eq!(physio_modifiers(base, None), base);
        let cold = at(ScenarioId::BeauFroid, 2_000.0);
        let m = physio_modifiers(base, Some(&cold));
        assert_eq!(m.drift_scale, None);
        assert_eq!(m.ambient_c, Some(cold.t_c));
        assert_eq!(m.wind_mps, Some(cold.wind_mps));
        assert_eq!(
            (m.carb_intake_g_per_h, m.carried_kg, m.fluid_deficit),
            (0.0, 0.0, None)
        );
        let hot = at(ScenarioId::Chaud, 2_000.0);
        assert_eq!(
            physio_modifiers(base, Some(&hot)).drift_scale,
            Some(hot.drift_scale)
        );
        // Other fields of the base are kept (US-28 / US-31 hooks).
        let fed = Modifiers {
            carb_intake_g_per_h: 60.0,
            carried_kg: 3.0,
            ..base
        };
        let m = physio_modifiers(fed, Some(&hot));
        assert_eq!((m.carb_intake_g_per_h, m.carried_kg), (60.0, 3.0));
    }

    /// US-35: the malus grows with H (+0,05 × H on rock and scree only);
    /// fresh snow counts as snow.
    #[test]
    fn progressive_grip_with_soil_humidity() {
        let p = Params::v1();
        let t3 = Some(Difficulty::T3);
        for s in [Surface::Rock, Surface::Scree] {
            let dry = m_tech(p, t3, s);
            assert_eq!(m_tech_with_wetness(p, mp(), t3, s, 0.0, false), dry);
            let half = m_tech_with_wetness(p, mp(), t3, s, 0.5, false);
            assert!((half - dry - 0.025).abs() < 1e-12);
            let full = m_tech_with_wetness(p, mp(), t3, s, 1.0, false);
            let wet = Grip {
                wet: true,
                fresh_snow: false,
            };
            assert!((full - m_tech_with_grip(p, mp(), t3, s, wet)).abs() < 1e-12);
        }
        assert_eq!(
            m_tech_with_wetness(p, mp(), t3, Surface::Normal, 1.0, false),
            m_tech(p, t3, Surface::Normal)
        );
        assert_eq!(
            m_tech_with_wetness(p, mp(), t3, Surface::Rock, 0.7, true),
            m_tech(p, t3, Surface::Snow)
        );
    }
}
