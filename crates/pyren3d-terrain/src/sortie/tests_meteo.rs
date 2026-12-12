//! US-35 acceptance criteria on the run (the shared 1 s step): AC4 beyond
//! the horizon (single pill event, bilan, ghost), AC6 determinism ×1 / ×50
//! / ghost with H and the gear gestures, AC7 « Pluie puis regel » on rock,
//! the storm alert (live only, pause in the autoplay, pill by hand,
//! « continué » in the ghost), the bilan « Météo rencontrée » and the GPX.

use std::sync::Arc;

use super::bilan::{build, BilanContext};
use super::clock::{multiplier_index, Accumulator};
use super::meteo::MeteoEvent;
use super::route::tests::profile_of;
use super::route::RouteProfile;
use super::sim::*;
use crate::fantome::detect::ghost_marks;
use crate::fantome::generate::{points, summary, GhostRun, Status};
use crate::fantome::gpx_out::{
    description_with, write_gpx_with, GhostMeta, GhostMode, GhostWeather, ProfileOrigin,
};
use crate::fantome::tz::paris_to_utc;
use crate::physio::hydratation::SweatProfile;
use crate::physio::materiel::{Class, Ground, Item, MaterielSac, Winter};
use crate::physio::model::tests::athlete;
use crate::physio::model::{m_tech, Engine, Surface};
use crate::physio::params::Params;
use crate::physio::sac::Sac;
use crate::physio::session::Realiste;
use crate::trails::Difficulty;
use crate::weather::openmeteo::HourRow;
use crate::weather::series::{SeriesOrigin, WeatherSeries};
use crate::weather::{MeteoParams, ScenarioId};

fn p() -> &'static Params {
    Params::v1()
}

fn gear(items: &[Item]) -> MaterielSac {
    let mut s = MaterielSac::default();
    for &i in items {
        s.get_mut(i).emporte = true;
    }
    s
}

fn rt(m: &MaterielSac) -> Realiste {
    let engine = Engine::new(athlete());
    let mut rt = Realiste::new(engine);
    let sweat = SweatProfile::of(p(), None, &engine.zones);
    equip(&mut rt, sweat, athlete().mass_kg, &Sac::default());
    equip_gear(&mut rt, m);
    rt
}

/// 11 déc. 2026 at `h` h, Paris.
fn at(h: u32) -> f64 {
    paris_to_utc(2026, 12, 11, h, 0) as f64
}

fn scenario(id: ScenarioId) -> SimWeather {
    SimWeather::Series(Arc::new(WeatherSeries::scenario(
        id,
        paris_to_utc(2026, 12, 11, 0, 0),
    )))
}

fn setup(weather: SimWeather, start_h: u32) -> Setup {
    Setup {
        start_unix_s: at(start_h),
        sunset_unix_s: None,
        weather,
        plan_g_h: None,
        gestion: Gestion::Auto,
        zone: 2,
        ghost: false,
    }
}

/// A long rocky trail (T3, rock, 4°) at altitude `z`.
fn rock(z: f64, len: f64) -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [len, 0.0]]];
    let mut r = profile_of(&parts, &|_, _| Some(z), false);
    for q in &mut r.pts {
        q.difficulty = Some(Difficulty::T3);
        q.surface = Surface::Rock;
        q.ground = Ground {
            winter: Winter::None,
            theta_deg: 4.0,
        };
    }
    r
}

/// The autoplay at `mult` through the accumulator; every alert answered
/// by Space (continue without the proposed action, the ghost's default).
fn autoplay(s: &mut Sortie, mult: f64, max_s: u32) -> Vec<Alert> {
    let sp = &p().sortie;
    let mut acc = Accumulator::default();
    let i = multiplier_index(sp, mult);
    s.mult_index = i;
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    let mut paused = Vec::new();
    while s.clock_s < max_s && !s.arrived {
        let f = acc.frame(sp, 1.0 / 60.0, sp.multiplicateurs[i], false);
        if s.phase == Phase::Paused && !s.arrived {
            if let Some(a) = s.pending {
                paused.push(a);
            }
            s.resume(false);
        }
        for _ in 0..f.steps {
            let out = s.step(Motion::Route);
            if out.arrived || s.phase != Phase::Running || s.clock_s >= max_s {
                break;
            }
        }
        if !s.auto {
            break;
        }
    }
    paused
}

fn sim_events(s: &Sortie) -> Vec<Event> {
    s.events
        .iter()
        .filter(|e| e.kind.is_simulation())
        .cloned()
        .collect()
}

fn meteo_events(s: &Sortie) -> Vec<(u32, MeteoEvent)> {
    s.events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Meteo(m) => Some((e.t_s, m)),
            _ => None,
        })
        .collect()
}

/// AC6: same preparation, same scenario: ×1, ×50 and the ghost give the
/// same samples, aggregates and events, soil humidity and gear gestures
/// included.
#[test]
fn ac6_determinism_x1_x50_and_ghost_with_the_evolving_weather() {
    let kit = gear(&[Item::Crampons, Item::Batons]);
    let route = || rock(2_600.0, 30_000.0);
    let max = 3 * 3_600;
    let mut a = Sortie::new(
        rt(&kit),
        Some(route()),
        setup(scenario(ScenarioId::PluieRegel), 10),
    );
    autoplay(&mut a, 1.0, max);
    let mut b = Sortie::new(
        rt(&kit),
        Some(route()),
        setup(scenario(ScenarioId::PluieRegel), 10),
    );
    autoplay(&mut b, 50.0, max);
    let mut g = GhostRun::new(
        rt(&kit),
        route(),
        setup(scenario(ScenarioId::PluieRegel), 10),
    );
    while g.sortie.clock_s < max && !g.done {
        g.run(1);
    }
    assert_eq!(a.clock_s, max);
    assert_eq!(a.samples, b.samples);
    assert_eq!(a.samples, g.sortie.samples);
    assert_eq!(sim_events(&a), sim_events(&b));
    assert_eq!(sim_events(&a), sim_events(&g.sortie));
    assert_eq!(a.meteo.agg, b.meteo.agg);
    assert_eq!(a.meteo.agg, g.sortie.meteo.agg);
    assert_eq!(a.meteo.ground, b.meteo.ground);
    assert_eq!(a.meteo.ground, g.sortie.meteo.ground);
    // Something happened: bâtons out, the freeze, rain then snow.
    assert!(a
        .events
        .iter()
        .any(|e| matches!(e.kind, EventKind::Gesture { .. })));
    assert!(meteo_events(&a)
        .iter()
        .any(|(_, e)| *e == MeteoEvent::Frozen));
    assert!(a.meteo.agg.rain_mm + a.meteo.agg.snow_mm > 1.0 && a.meteo.agg.wet_s > 0);
    let lonlat = |x: f64, y: f64| (0.6 + x * 1e-5, 42.6 + y * 1e-5);
    assert_eq!(points(&a, &lonlat), points(&g.sortie, &lonlat));
}

/// AC7: « Pluie puis regel » on a rocky route, start 10 h: H ≥ 0,5 before
/// noon with the +0,05 × H malus; at the first second where T ≤ 0 °C at
/// the runner with H ≥ 0,5 the frozen state appears (US-34), and with it
/// the précarious progression.
#[test]
fn ac7_pluie_puis_regel_wet_then_frozen_rock() {
    let mp = MeteoParams::v1();
    let ev = &mp.evolution;
    let mut s = Sortie::new(
        rt(&gear(&[])),
        Some(rock(2_600.0, 30_000.0)),
        setup(scenario(ScenarioId::PluieRegel), 10),
    );
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(false, [q.x, q.y, q.h]);
    // The night's rain: the ground is soaked at the start.
    assert!(s.meteo.ground.h >= 0.9, "{}", s.meteo.ground.h);
    let rock_tech = m_tech(p(), Some(Difficulty::T3), Surface::Rock);
    let mut frozen_at = None;
    let mut wet_before_noon = false;
    for _ in 0..(3 * 3_600) {
        let before = s.meteo.frozen;
        let out = s.step(Motion::Route);
        let c = s.meteo.conditions.expect("conditions");
        let h = s.meteo.ground.h;
        let fresh = s.meteo.ground.fresh_snow(ev);
        let noon = s.scene_unix_s() <= at(12);
        if noon && h >= 0.5 {
            wet_before_noon = true;
        }
        let frame = out.frame.expect("frame");
        let imp = s.gear_impact.expect("impact");
        if imp.class != Class::Frozen && !fresh {
            // The progressive malus, nothing else on dry rock (T3).
            assert!(
                (frame.readout.m_tech - (rock_tech + 0.05 * h)).abs() < 1e-9,
                "{} {}",
                frame.readout.m_tech,
                rock_tech + 0.05 * h
            );
        }
        let cold_wet = c.t_c <= 0.0 && h >= 0.5;
        if cold_wet && frozen_at.is_none() {
            // The very second: frozen (verglas), précarious.
            assert!(!before, "frozen before T ≤ 0 °C");
            assert!(s.meteo.frozen);
            assert_eq!(imp.class, Class::Frozen);
            assert!(imp.precarious);
            frozen_at = Some(s.clock_s);
        }
        if !cold_wet && !fresh {
            assert!(!s.meteo.frozen, "frozen at {} °C, H {h}", c.t_c);
        }
    }
    assert!(wet_before_noon);
    let t = frozen_at.expect("the freeze");
    // Around 11 h at 2 600 m (cell 1,6 °C at 11 h, −1,7 °C to the runner).
    assert!(t > 1_800 && t < 2 * 3_600, "{t}");
    assert!(s.freezes.first().is_some_and(|f| f.0 == t));
    assert!(meteo_events(&s).contains(&(t, MeteoEvent::Frozen)));
    assert!(s.meteo.agg.frozen_s > 0);
}

/// Rows of a synthetic live forecast from 6 h: 15 °C, a storm hour
/// (code `code`) ending at 13 h.
fn live_storm(code: u16) -> SimWeather {
    let rows = (6..=23)
        .map(|h| HourRow {
            time_s: at(h) as i64,
            t_c: 15.0,
            rh_pct: 60.0,
            precip_mm: if h == 13 { 6.0 } else { 0.0 },
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            cloud_pct: 40.0,
            wind_kmh: 10.0,
            wind_dir_deg: 200.0,
            gust_kmh: 25.0,
            code: if h == 13 { code } else { 1 },
            visibility_m: Some(24_000.0),
        })
        .collect();
    SimWeather::Series(Arc::new(WeatherSeries::from_rows(
        SeriesOrigin::Live {
            issued_ms: at(8) * 1_000.0,
        },
        2_000.0,
        rows,
    )))
}

/// The storm alert: live codes 95 / 96 / 99 within 30 simulated minutes,
/// one alert per episode; a pause in the autoplay; the pill by hand; the
/// ghost continues (« 1:30 · Orage annoncé · continué »); never with a
/// scenario.
#[test]
fn storm_alert_live_only_pause_pill_and_ghost_continued() {
    let kit = gear(&[]);
    // Autoplay from 10 h: the storm hour 12 h – 13 h is announced at 11 h 30.
    let mut a = Sortie::new(
        rt(&kit),
        Some(rock(2_000.0, 40_000.0)),
        setup(live_storm(95), 10),
    );
    let paused = autoplay(&mut a, 20.0, 3 * 3_600);
    let storms: Vec<&Alert> = paused
        .iter()
        .filter(|x| matches!(x.kind, AlertKind::Storm { .. }))
        .collect();
    assert_eq!(storms.len(), 1);
    // Stamped at the end of the step that read 11 h 30 (like every event).
    assert_eq!(storms[0].t_s, 5_401);
    assert_eq!(storms[0].kind, AlertKind::Storm { in_min: 30 });
    assert_eq!(a.meteo.agg.storm_alerts, 1);
    // By hand: no pause, the pill (`out.storm`).
    let mut m = Sortie::new(
        rt(&kit),
        Some(rock(2_000.0, 40_000.0)),
        setup(live_storm(99), 10),
    );
    m.start(false, [0.0, 0.0, 2_000.0]);
    let mut pill = None;
    for _ in 0..(2 * 3_600) {
        let out = m.step(Motion::Route);
        if let Some(min) = out.storm {
            pill = Some((m.clock_s, min));
        }
        assert_eq!(m.phase, Phase::Running);
    }
    assert_eq!(pill, Some((5_401, 30)));
    // The ghost lists it and continues.
    let mut g = GhostRun::new(rt(&kit), rock(2_000.0, 40_000.0), setup(live_storm(96), 10));
    while g.sortie.clock_s < 3 * 3_600 && !g.done {
        g.run(600);
    }
    let sum = summary(&g);
    assert!(sum.alerts.iter().any(
        |(k, l)| matches!(k, AlertKind::Storm { .. }) && l == "1:30 · Orage annoncé · continué"
    ));
    // Other codes, and scenarios: never.
    for w in [
        live_storm(63),
        live_storm(82),
        scenario(ScenarioId::AverseOrageuse),
    ] {
        let mut s = Sortie::new(rt(&kit), Some(rock(2_000.0, 40_000.0)), setup(w, 10));
        let paused = autoplay(&mut s, 50.0, 4 * 3_600);
        assert!(!paused
            .iter()
            .any(|x| matches!(x.kind, AlertKind::Storm { .. })));
        assert_eq!(s.meteo.agg.storm_alerts, 0);
    }
}

/// AC4: a run past the last row keeps its values, says so once (event,
/// pill), and the bilan and the ghost mention it.
#[test]
fn ac4_beyond_the_horizon_once_in_the_bilan_and_the_ghost() {
    let kit = gear(&[]);
    // Live rows up to 23 h; start at 22 h, two hours.
    let mut s = Sortie::new(
        rt(&kit),
        Some(rock(2_000.0, 40_000.0)),
        setup(live_storm(1), 22),
    );
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(false, [q.x, q.y, q.h]);
    let mut pills = Vec::new();
    for _ in 0..(2 * 3_600) {
        let out = s.step(Motion::Route);
        if let Some(h) = out.beyond {
            pills.push((s.clock_s, h));
        }
    }
    assert_eq!(pills.len(), 1);
    assert_eq!(pills[0], (3_602, at(23) as i64));
    let c = s.meteo.conditions.unwrap();
    assert_eq!(c.t_c, 15.0);
    assert_eq!(s.meteo.agg.beyond_from_s, Some(at(23) as i64));
    let b = build(&s, &BilanContext::default()).expect("bilan");
    let m = b.meteo.expect("météo rencontrée");
    let html = super::meteo::bilan_markup(&m);
    assert!(
        html.contains("au-delà de la prévision depuis 23:00"),
        "{html}"
    );
    assert!(m.source.contains("émise le 11 déc. 2026 à 8\u{202f}h"));
    // The ghost: same rule, in its « Météo » line.
    let mut g = GhostRun::new(rt(&kit), rock(2_000.0, 40_000.0), setup(live_storm(1), 22));
    while g.sortie.clock_s < 2 * 3_600 && !g.done {
        g.run(600);
    }
    let (st, line) = summary(&g).meteo.expect("ligne Météo");
    assert_eq!(st, Status::Alert);
    assert!(
        line.ends_with("au-delà de la prévision : dès 23\u{202f}h"),
        "{line}"
    );
    // Within the horizon: « non ».
    let mut g = GhostRun::new(rt(&kit), rock(2_000.0, 40_000.0), setup(live_storm(1), 10));
    while g.sortie.clock_s < 3_600 && !g.done {
        g.run(600);
    }
    assert!(summary(&g)
        .meteo
        .unwrap()
        .1
        .ends_with("au-delà de la prévision : non"));
}

/// The averse in the autoplay ×50: dry at 12 h 30, rain at the runner by
/// 13 h, the bilan block and the ghost line say so; the wetting and the
/// sweat follow (US-31, US-29 laws unchanged).
#[test]
fn averse_orageuse_rain_onset_bilan_and_ghost_line() {
    let kit = gear(&[]);
    let start = paris_to_utc(2026, 12, 11, 12, 30) as f64;
    let mut st = setup(scenario(ScenarioId::AverseOrageuse), 12);
    st.start_unix_s = start;
    let mut s = Sortie::new(rt(&kit), Some(rock(2_342.0, 40_000.0)), st.clone());
    autoplay(&mut s, 50.0, 3 * 3_600);
    let ev = meteo_events(&s);
    let rain = ev
        .iter()
        .find(|(_, e)| *e == MeteoEvent::RainStart)
        .expect("début de pluie");
    assert!(rain.0 < 1_800, "{}", rain.0);
    assert!(s.meteo.agg.rain_mm > 6.0, "{}", s.meteo.agg.rain_mm);
    assert!(s.meteo.agg.t_max_c >= 15.0 && s.meteo.agg.t_min_c <= 13.0);
    assert!((s.meteo.agg.gust_max_kmh - 31.7).abs() < 1.0);
    let b = build(&s, &BilanContext::default()).unwrap();
    let html = super::ui::bilan_markup(&b, &[], super::ui::Export::Ready, super::ui::Axis::Time);
    assert!(html.contains("Météo rencontrée"));
    assert!(html.contains("Scénario Averse orageuse d’après-midi (journée du 3 juil. 2025)"));
    assert!(b.marks.iter().any(|(_, k)| k == "debut-pluie"));
    let mut g = GhostRun::new(rt(&kit), rock(2_342.0, 40_000.0), st);
    while g.sortie.clock_s < 3 * 3_600 && !g.done {
        g.run(600);
    }
    let line = summary(&g).meteo.unwrap().1;
    assert!(line.starts_with("Météo : pluie 12\u{202f}h – "), "{line}");
}

/// GPX: the « Météo » sentence with the issue time or the source day, the
/// horizon sentence, `p3d:meteo` and `p3d:prevision`; no profile value;
/// the ghost detection ignores them.
#[test]
fn gpx_meteo_sentence_and_p3d_elements() {
    let meta = |weather: GhostWeather| GhostMeta {
        route_name: Some("Boucle d'essai".into()),
        partial: false,
        mode: GhostMode::Instantane,
        start_unix_s: paris_to_utc(2026, 12, 11, 9, 30),
        played_start_unix_s: None,
        profile: ProfileOrigin::Local {
            modified_unix_s: None,
        },
        weather,
        zone: 2,
        alerts: vec![],
        model_rev: "7f3c2a1".into(),
        include_hr: false,
        generated_unix_s: paris_to_utc(2026, 12, 11, 18, 0),
    };
    let issued = paris_to_utc(2026, 12, 11, 8, 12);
    let live = meta(GhostWeather::DuJourEvolutive {
        issued_unix_s: issued,
        beyond_from_s: Some(paris_to_utc(2026, 12, 12, 21, 0)),
    });
    let d = description_with(&live, None);
    assert!(
        d.contains("Météo\u{a0}: du jour, prévision Open-Meteo émise le 11 déc. 2026 à 8 h, évolution horaire (Données météo\u{a0}: Open-Meteo.com, CC BY 4.0)."),
        "{d}"
    );
    assert!(d.contains("Au-delà de la prévision dès 21 h\u{a0}: conditions maintenues."));
    let sc = meta(GhostWeather::ScenarioEvolutive {
        key: "pluie-regel".into(),
        label: "Pluie puis regel".into(),
        day_fr: "23 oct. 2025".into(),
        beyond_from_s: None,
    });
    let d = description_with(&sc, None);
    assert!(
        d.contains("Météo\u{a0}: scénario Pluie puis regel (journée du 23 oct. 2025), évolution horaire (Données météo\u{a0}: Open-Meteo.com, CC BY 4.0)."),
        "{d}"
    );
    assert!(!d.contains("Au-delà"));
    let pts = vec![
        crate::fantome::gpx_out::GhostPoint {
            lat: 42.6,
            lon: 0.6,
            ele: 2_000.0,
            hr: 120.0,
        };
        3
    ];
    let gpx = write_gpx_with(&live, None, &pts);
    assert!(gpx.contains("<p3d:meteo>du_jour</p3d:meteo>"));
    assert!(gpx.contains("<p3d:prevision>2026-12-11T07:12:00Z</p3d:prevision>"));
    let gpx_sc = write_gpx_with(&sc, None, &pts);
    assert!(gpx_sc.contains("<p3d:meteo>scenario:pluie-regel</p3d:meteo>"));
    assert!(!gpx_sc.contains("p3d:prevision"));
    // No profile value (mass, FC max, VO2max…).
    for g in [&gpx, &gpx_sc] {
        for banned in ["kg", "VO2", "FCmax", "bpm"] {
            assert!(!g.contains(banned), "{banned}");
        }
        assert!(!ghost_marks(g).is_empty());
    }
    // Imports as a ghost track, like any other.
    assert!(crate::gpx::parse_gpx(&gpx).is_ok());
}
