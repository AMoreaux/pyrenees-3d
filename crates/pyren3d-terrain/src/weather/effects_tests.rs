//! The weather in the physiological model, end to end (US-25 engine,
//! US-26 Réaliste zone control): Pluie slows a rocky route through the
//! grip, Chaud through the drift, Ḗ never changes, and neutral weather is
//! bit for bit the model without weather.

use super::conditions::tests::{at, mp};
use super::{m_tech_with_grip, physio_modifiers, ScenarioId};
use crate::physio::model::{m_tech, Athlete, Conditions, Engine, Modifiers, Surface};
use crate::physio::params::Params;
use crate::physio::session::{Realiste, StepInput};
use crate::trails::Difficulty;

fn athlete() -> Athlete {
    Athlete {
        mass_kg: 70.0,
        vo2max: 50.0,
        hr_max: 190.0,
        hr_rest: 50.0,
        threshold_fcr: None,
        glycogen0_g: 540.0,
    }
}

/// Seconds for the Réaliste at constant Z2 to cover `km` at `grade` from
/// `alt0`, on `surface` of a T3 trail, under `weather` (None: no weather),
/// and the readouts' `power_w` at the same effort with and without weather.
fn run(km: f64, grade: f64, alt0: f64, surface: Surface, weather: Option<ScenarioId>) -> f64 {
    let mut rt = Realiste::new(Engine::new(athlete()));
    let dt = 0.5;
    let (mut d, mut t) = (0.0, 0.0);
    while d < km * 1_000.0 {
        let alt = alt0 + grade * d;
        let c = weather.map(|id| at(id, alt));
        rt.mods = physio_modifiers(Modifiers::default(), c.as_ref());
        let tech = m_tech_with_grip(
            Params::v1(),
            mp(),
            Some(Difficulty::T3),
            surface,
            c.map(|c| c.grip()).unwrap_or_default(),
        );
        let at = Conditions {
            slope: grade,
            altitude_m: alt,
            m_tech: tech,
            moving: true,
        };
        let (effort, _, _) = rt.effort(false);
        let v = rt.speed(effort, at);
        rt.step(StepInput {
            at,
            boost: false,
            pos: [0.0; 3],
            moved_m: v * dt,
            dt,
        });
        d += v * dt;
        t += dt;
    }
    t
}

#[test]
fn pluie_slows_a_rocky_route_through_the_grip() {
    // 3 km at +15 % from 2 000 m (walking either way), rock: m_tech 1,15
    // dry → 1,20 wet. (Near the US-25 gait switch, 2,0 m/s of walking
    // speed, a higher m_tech can turn a run into a cheaper walk: on +8 %
    // the wet run would be faster — a property of the gait rule.)
    let dry = run(3.0, 0.15, 2_000.0, Surface::Rock, None);
    let wet = run(3.0, 0.15, 2_000.0, Surface::Rock, Some(ScenarioId::Pluie));
    println!(
        "rock: dry {:.1} min, Pluie {:.1} min",
        dry / 60.0,
        wet / 60.0
    );
    assert!(wet > dry * 1.03 && wet < dry * 1.06, "{dry} → {wet}");
    // On a meadow path the rain changes nothing (no drift at 2 000 m+).
    let a = run(3.0, 0.15, 2_000.0, Surface::Normal, None);
    let b = run(3.0, 0.15, 2_000.0, Surface::Normal, Some(ScenarioId::Pluie));
    assert_eq!(a, b);
    // Fresh snow (Neige, above ≈ 1 900 m) counts as snow: slower still.
    let snow = run(3.0, 0.15, 2_000.0, Surface::Rock, Some(ScenarioId::Neige));
    assert!(snow > wet, "{wet} vs {snow}");
}

#[test]
fn chaud_slows_through_the_heat_drift_only_after_15_min() {
    // Flat at 2 000 m, Chaud: ≈ 25,8 °C, drift × 1,56.
    let short_n = run(2.0, 0.0, 2_000.0, Surface::Normal, None);
    let short_h = run(2.0, 0.0, 2_000.0, Surface::Normal, Some(ScenarioId::Chaud));
    assert_eq!(short_n, short_h, "no drift before 15 min");
    let long_n = run(14.0, 0.0, 2_000.0, Surface::Normal, None);
    let long_h = run(14.0, 0.0, 2_000.0, Surface::Normal, Some(ScenarioId::Chaud));
    println!(
        "14 km flat: neutral {:.1} min, Chaud {:.1} min",
        long_n / 60.0,
        long_h / 60.0
    );
    assert!(long_h > long_n * 1.01, "{long_n} → {long_h}");
    // Beau froid and Vent fort: cold leaves the drift alone (US-31 hook).
    for id in [ScenarioId::BeauFroid, ScenarioId::VentFort] {
        assert_eq!(run(14.0, 0.0, 2_000.0, Surface::Normal, Some(id)), long_n);
    }
}

/// Ḗ (power), the speed and the model HR are the same at the same effort
/// whatever the weather; only the displayed HR (drift) moves.
#[test]
fn metabolic_power_is_unchanged_by_the_weather() {
    let e = Engine::new(athlete());
    let mut s = e.start();
    s.moving_s = 3_600.0;
    let effort = e.reference_effort();
    let at = Conditions {
        slope: 0.05,
        altitude_m: 2_000.0,
        m_tech: 1.1,
        moving: true,
    };
    let base = e.instant(&s, effort, at, &Modifiers::default());
    for id in ScenarioId::ALL {
        let c = at_scenario(id);
        let r = e.instant(
            &s,
            effort,
            at,
            &physio_modifiers(Modifiers::default(), Some(&c)),
        );
        assert_eq!(r.power_w, base.power_w, "{id:?}");
        assert_eq!(r.speed_mps, base.speed_mps, "{id:?}");
        assert_eq!(r.hr_model, base.hr_model, "{id:?}");
        assert_eq!(r.glycogen_g, base.glycogen_g, "{id:?}");
        if id == ScenarioId::Chaud {
            assert!(r.hr > base.hr);
        } else {
            assert_eq!(r, base, "{id:?}");
        }
    }
}

fn at_scenario(id: ScenarioId) -> super::Conditions {
    at(id, 2_000.0)
}

/// Neutral conditions: the modifiers, the technicity and therefore every
/// readout are those of US-25 / US-26 without weather, bit for bit.
#[test]
fn neutral_weather_is_the_model_without_weather() {
    let c = at(ScenarioId::BeauFroid, 2_000.0);
    let m = physio_modifiers(Modifiers::default(), Some(&c));
    assert_eq!(m.drift_scale, None);
    for s in [
        Surface::Normal,
        Surface::Rock,
        Surface::Scree,
        Surface::Glacier,
    ] {
        assert_eq!(
            m_tech_with_grip(Params::v1(), mp(), Some(Difficulty::T4), s, c.grip()),
            m_tech(Params::v1(), Some(Difficulty::T4), s)
        );
    }
    let a = run(3.0, 0.1, 1_800.0, Surface::Scree, None);
    let b = run(
        3.0,
        0.1,
        1_800.0,
        Surface::Scree,
        Some(ScenarioId::BeauFroid),
    );
    assert_eq!(a, b);
    // And over an hour, with the drift running.
    let a = run(12.0, 0.0, 2_400.0, Surface::Rock, None);
    let b = run(
        12.0,
        0.0,
        2_400.0,
        Surface::Rock,
        Some(ScenarioId::VentFort),
    );
    assert_eq!(a, b);
}
