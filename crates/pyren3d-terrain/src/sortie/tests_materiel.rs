//! US-34 acceptance criteria on the run (the shared 1 s step): gestures
//! standing still, the autoplay « Automatique » on an Aneto-like profile,
//! the pause on alert without crampons, the ghost « Partiel », determinism
//! ×1 / ×50 / ghost, the freeze during the run, the 150 / 300 m
//! hysteresis, the bilan grandeur and the GPX, arcade and Rejeu unchanged.

use super::bilan::{build, totals, BilanContext};
use super::clock::{multiplier_index, Accumulator};
use super::route::tests::profile_of;
use super::route::RouteProfile;
use super::sim::*;
use crate::fantome::detect::ghost_marks;
use crate::fantome::generate::{gear_to_add, ghost_gear, points, summary, GhostRun};
use crate::fantome::gpx_out::{
    ghost_name, write_gpx_with, GhostMeta, GhostMode, GhostWeather, ProfileOrigin,
};
use crate::physio::hydratation::SweatProfile;
use crate::physio::materiel::{Class, Gesture, Ground, Item, MaterielSac, Missing, Winter};
use crate::physio::model::tests::athlete;
use crate::physio::model::{Engine, Surface};
use crate::physio::params::Params;
use crate::physio::sac::Sac;
use crate::physio::session::Realiste;
use crate::trails::Difficulty;
use crate::weather::openmeteo::{CellValues, HourForecast};
use crate::weather::{ScenarioId, Source};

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

fn setup(weather: SimWeather) -> Setup {
    Setup {
        start_unix_s: 1_796_983_200.0,
        sunset_unix_s: None,
        weather,
        plan_g_h: None,
        gestion: Gestion::Auto,
        zone: 2,
        ghost: false,
    }
}

/// « Aneto by the Portillón », synthetic: 1 000 m of trail, glacier at 14°
/// to 2 200 m, a steep glacier at 33° to 2 400 m (« under the col de
/// Coronas »), then rock to the top at 3 000 m. T3, rising 12 %.
fn aneto() -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [3_000.0, 0.0]]];
    let mut r = profile_of(&parts, &|x: f64, _| Some(2_200.0 + 0.12 * x), false);
    for q in &mut r.pts {
        q.difficulty = Some(Difficulty::T3);
        q.ground = match q.d {
            d if (1_000.0..2_200.0).contains(&d) => Ground {
                winter: Winter::Glacier,
                theta_deg: 14.0,
            },
            d if (2_200.0..2_400.0).contains(&d) => Ground {
                winter: Winter::Glacier,
                theta_deg: 33.0,
            },
            _ => Ground {
                winter: Winter::None,
                theta_deg: 8.0,
            },
        };
        if q.ground.winter == Winter::Glacier {
            q.surface = Surface::Glacier;
        }
    }
    r
}

/// Plays the autoplay at `mult` through the accumulator; an alert waits
/// for `resolve` (or ends the loop when `resolve` is `None`).
fn autoplay(s: &mut Sortie, mult: f64, max_s: u32, resolve: Option<bool>) -> u32 {
    let sp = &p().sortie;
    let mut acc = Accumulator::default();
    let i = multiplier_index(sp, mult);
    s.mult_index = i;
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    let mut pauses = 0;
    while s.clock_s < max_s && !s.arrived {
        let f = acc.frame(sp, 1.0 / 60.0, sp.multiplicateurs[i], false);
        if s.phase == Phase::Paused && !s.arrived {
            let gear_alert = s.pending.is_some_and(|a| {
                matches!(
                    a.kind,
                    AlertKind::GearMissing { .. } | AlertKind::GroundFreezes { .. }
                )
            });
            match resolve {
                Some(apply) => s.resume(apply),
                // Other alerts (the 45 min reminder…): Space.
                None if !gear_alert => s.resume(false),
                None => break,
            }
        }
        for _ in 0..f.steps {
            let out = s.step(Motion::Route);
            if out.alert.is_some() {
                pauses += 1;
            }
            if out.arrived || s.phase != Phase::Running {
                break;
            }
        }
        if !s.auto {
            break;
        }
    }
    pauses
}

fn gestures(s: &Sortie) -> Vec<(u32, Gesture, bool)> {
    s.events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Gesture { gesture, auto, .. } => Some((e.t_s, gesture, auto)),
            _ => None,
        })
        .collect()
}

/// Distance reached at the simulated second `t`.
fn d_at(s: &Sortie, t: u32) -> f64 {
    s.samples[(t as usize).saturating_sub(1).min(s.samples.len() - 1)].d
}

#[test]
fn chausser_120_s_and_dechausser_60_s_standing_by_hand() {
    let mut s = Sortie::new(rt(&gear(&[Item::Crampons])), None, setup(SimWeather::None));
    s.start(false, [0.0, 0.0, 2_000.0]);
    let mut x = 0.0;
    for _ in 0..60 {
        x += 1.5;
        s.step(Motion::Manual(ManualInput {
            pos: [x, 0.0, 2_000.0],
            moved_m: 1.5,
            slope: 0.0,
            difficulty: Some(Difficulty::T2),
            surface: Surface::Normal,
            boost: false,
        }));
    }
    let manual = |s: &mut Sortie, x: f64| {
        // The player keeps the direction key held: nothing moves.
        let moved = if s.rt.standing_still() { 0.0 } else { 1.5 };
        s.step(Motion::Manual(ManualInput {
            pos: [x, 0.0, 2_000.0],
            moved_m: moved,
            slope: 0.0,
            difficulty: Some(Difficulty::T2),
            surface: Surface::Normal,
            boost: false,
        }))
    };
    let before = totals(&s.samples, 0.0, 0.0);
    assert_eq!(s.gear_gesture(&[Gesture::Chausser], false), Ok(120.0));
    let mut k = 0;
    while s.rt.gesturing() {
        manual(&mut s, x);
        k += 1;
    }
    let after = totals(&s.samples, 0.0, 0.0);
    assert_eq!(k, 120);
    assert_eq!(after.total_s - before.total_s, 120, "in the total time");
    assert_eq!(after.moving_s, before.moving_s, "not in the moving time");
    assert!(s.equip().crampons);
    assert_eq!(s.gear_gesture(&[Gesture::Dechausser], false), Ok(60.0));
    let mut k = 0;
    while s.rt.gesturing() {
        manual(&mut s, x);
        k += 1;
    }
    assert_eq!(k, 60);
    assert!(!s.equip().crampons);
    let end = totals(&s.samples, 0.0, 0.0);
    assert_eq!(end.total_s - after.total_s, 60);
    assert_eq!(end.moving_s, after.moving_s);
    // A pause freezes the gesture.
    s.gear_gesture(&[Gesture::Chausser], false).unwrap();
    s.toggle_pause();
    assert!(s
        .step(Motion::Manual(ManualInput {
            pos: [x, 0.0, 2_000.0],
            moved_m: 0.0,
            slope: 0.0,
            difficulty: None,
            surface: Surface::Normal,
            boost: false,
        }))
        .frame
        .is_none());
    assert_eq!(s.rt.gear.as_ref().unwrap().left_s(), 120.0);
    // The bilan's grandeur « Matériel ».
    s.toggle_pause();
    let b = build(&s, &BilanContext::default()).unwrap();
    let m = b.materiel.unwrap();
    assert_eq!(m.items, vec!["crampons".to_string()]);
    assert_eq!(m.mass_g, 900.0);
    // On from the end of the chaussage to the end of the déchaussage.
    assert_eq!(m.crampons_s, 60.0);
    assert_eq!(m.gestures.len(), 3);
    assert_eq!((m.gestures[0].0, m.gestures[0].2), (60, 120.0));
    assert!(m.blocks.is_empty());
}

#[test]
fn autoplay_with_crampons_and_piolet_reaches_the_top() {
    let all = gear(&[Item::Crampons, Item::Piolet, Item::Batons]);
    let mut s = Sortie::new(rt(&all), Some(aneto()), setup(SimWeather::None));
    let pauses = autoplay(&mut s, 50.0, 6 * 3_600, None);
    assert_eq!(pauses, 0, "{:?}", s.alerts);
    assert!(s.arrived, "arrival reached");
    assert!(s.blocks.is_empty());
    let gs = gestures(&s);
    let kinds: Vec<Gesture> = gs.iter().map(|g| g.1).collect();
    assert_eq!(kinds[0], Gesture::SortirBatons, "bâtons out at the start");
    assert_eq!(gs[0].0, 1);
    // Chaussage before the glacier, piolet before the 33° slope.
    let (t_c, _, auto) = gs
        .iter()
        .find(|g| g.1 == Gesture::Chausser)
        .copied()
        .unwrap();
    assert!(auto);
    let d_c = d_at(&s, t_c);
    assert!(d_c < 1_000.0 && d_c > 990.0, "{d_c}");
    let (t_p, ..) = gs
        .iter()
        .find(|g| g.1 == Gesture::SortirPiolet)
        .copied()
        .unwrap();
    let d_p = d_at(&s, t_p);
    assert!(d_p < 2_200.0 && d_p > 2_190.0, "{d_p}");
    // Stowed and taken off after the slope (150 m without need, nothing
    // required in the next 300 m).
    let (t_r, ..) = gs
        .iter()
        .find(|g| matches!(g.1, Gesture::RangerPiolet { batons: true }))
        .copied()
        .unwrap();
    assert!(d_at(&s, t_r) >= 2_400.0 + 150.0 - 2.0);
    let (t_d, ..) = gs
        .iter()
        .find(|g| g.1 == Gesture::Dechausser)
        .copied()
        .unwrap();
    assert!(d_at(&s, t_d) >= 2_400.0 + 150.0 - 2.0);
    // Standing during the 120 s of the chaussage.
    for t in t_c + 1..=t_c + 120 {
        assert!(!s.samples[t as usize - 1].moving, "{t}");
    }
    // In crampons the speed is at most 1,2 m/s, walking.
    for q in &s.samples[t_c as usize + 121..t_p as usize] {
        assert!(q.speed_mps <= 1.2 + 1e-9, "{}", q.speed_mps);
    }
    let b = build(&s, &BilanContext::default())
        .unwrap()
        .materiel
        .unwrap();
    assert!(b.crampons_s > 0.0);
    assert_eq!(b.items.len(), 3);
}

#[test]
fn autoplay_without_crampons_pauses_at_the_glacier_and_space_gives_the_hand() {
    let mut s = Sortie::new(
        rt(&gear(&[Item::Batons])),
        Some(aneto()),
        setup(SimWeather::None),
    );
    let pauses = autoplay(&mut s, 50.0, 6 * 3_600, None);
    assert_eq!(pauses, 1);
    assert_eq!(s.phase, Phase::Paused);
    let a = s.pending.unwrap();
    match a.kind {
        AlertKind::GearMissing {
            missing,
            class,
            deg,
            in_sac,
            ..
        } => {
            assert_eq!(
                (missing, class, deg, in_sac),
                (Missing::Crampons, Class::Glacier, 14, false)
            );
        }
        k => panic!("{k:?}"),
    }
    // At the entry of the glacier, the last practicable metre.
    let d = s.samples.last().unwrap().d;
    assert!(d < 1_000.0 && d > 990.0, "{d}");
    let b = s.gear_block.unwrap();
    assert_eq!(b.cause(), "crampons requis (glacier 14°)");
    // Space: the hand back at ×1, on the spot, running.
    s.toggle_pause();
    assert_eq!(s.phase, Phase::Running);
    assert!(!s.auto);
    assert!(s.events.iter().any(|e| e.kind == EventKind::TakeBack));
    assert!((s.samples.last().unwrap().d - d).abs() < 1e-9);
    // With the crampons in the Sac but « Me demander »: the alert proposes
    // the gesture; applying it puts them on.
    let mut setup2 = setup(SimWeather::None);
    setup2.gestion = Gestion::Ask;
    let mut s = Sortie::new(
        rt(&gear(&[Item::Crampons, Item::Piolet])),
        Some(aneto()),
        setup2,
    );
    autoplay(&mut s, 1.0, 6 * 3_600, None);
    let a = s.pending.unwrap();
    assert!(matches!(
        a.kind,
        AlertKind::GearMissing { in_sac: true, .. }
    ));
    assert_eq!(super::text::alert_action(a.kind), Some("Chausser (2 min)"));
    s.resume(true);
    assert!(s.rt.gesturing() && s.auto);
}

fn meta(partial: bool) -> GhostMeta {
    GhostMeta {
        route_name: Some("Pic d'Aneto par le Portillón".into()),
        partial,
        mode: GhostMode::Instantane,
        start_unix_s: 1_796_983_200,
        played_start_unix_s: None,
        profile: ProfileOrigin::Local {
            modified_unix_s: None,
        },
        weather: GhostWeather::Aucune,
        zone: 2,
        alerts: vec![],
        model_rev: Params::revision().to_string(),
        include_hr: false,
        generated_unix_s: 1_797_000_000,
    }
}

fn lonlat(x: f64, y: f64) -> (f64, f64) {
    (0.6441 + x / 82_000.0, 42.6485 + y / 111_000.0)
}

#[test]
fn ghost_without_crampons_is_partial_at_the_last_practicable_point() {
    let mut g = GhostRun::new(
        rt(&MaterielSac::default()),
        aneto(),
        setup(SimWeather::None),
    );
    g.run_all();
    let s = &g.sortie;
    assert!(s.partial && !s.arrived);
    let stop = s.gear_stop.unwrap();
    assert!(stop.d_m < 1_000.0 && stop.d_m > 990.0);
    let sum = summary(&g);
    let at = super::text::km(stop.d_m);
    assert_eq!(
        sum.partial,
        Some(format!(
            "Bloqué · crampons requis (glacier 14°) · s’arrête à {at}"
        ))
    );
    // The alert, listed with its time.
    let (_, label) = sum
        .alerts
        .iter()
        .find(|a| matches!(a.0, AlertKind::GearMissing { .. }))
        .unwrap();
    let t = stop.t_s;
    assert_eq!(
        label,
        &format!(
            "{}:{:02} · Bloqué · crampons requis (glacier 14°) · s’arrête à {at}",
            t / 3_600,
            t / 60 % 60
        )
    );
    // « Ajouter au Sac : crampons ».
    assert_eq!(gear_to_add(s), vec![Item::Crampons]);
    let gg = ghost_gear(s).unwrap();
    let m = meta(s.partial);
    assert!(ghost_name(&m).ends_with(" (partiel)"));
    let text = write_gpx_with(&m, Some(&gg), &points(s, &lonlat));
    let at_nbsp = at.replace('\u{202f}', "\u{a0}");
    assert!(text.contains(&format!("Zone d'effort cible\u{a0}: Z2 (FC). Matériel\u{a0}: aucun. Bloqué\u{a0}: crampons requis (glacier 14°) à {at_nbsp}. Gestion")));
    assert!(text.contains("<p3d:materiel></p3d:materiel>"));
    assert!(ghost_marks(&text).iter().all(|m| m.any()));
    // The ghost with crampons, without a piolet: blocked under the col.
    let mut g = GhostRun::new(
        rt(&gear(&[Item::Crampons])),
        aneto(),
        setup(SimWeather::None),
    );
    g.run_all();
    let stop = g.sortie.gear_stop.unwrap();
    assert_eq!(stop.missing, Missing::Piolet);
    assert!(stop.d_m > 2_190.0 && stop.d_m < 2_200.0);
    assert_eq!(gear_to_add(&g.sortie), vec![Item::Piolet]);
}

#[test]
fn gpx_carries_the_gear_and_no_profile_value() {
    let all = gear(&[Item::Crampons, Item::Piolet, Item::Batons]);
    let mut g = GhostRun::new(rt(&all), aneto(), setup(SimWeather::None));
    g.run_all();
    let s = &g.sortie;
    assert!(s.arrived && !s.partial);
    let gg = ghost_gear(s).unwrap();
    let text = write_gpx_with(&meta(false), Some(&gg), &points(s, &lonlat));
    assert!(text.contains(
        "Zone d'effort cible\u{a0}: Z2 (FC). Matériel\u{a0}: crampons, piolet, bâtons (1,8\u{a0}kg). Gestion"
    ));
    assert!(text.contains("<p3d:materiel>crampons,piolet,batons</p3d:materiel>"));
    // No profile value: neither the mass, nor VO2max, nor the HR bounds.
    let a = athlete();
    for v in [a.mass_kg, a.vo2max, a.hr_max, a.hr_rest] {
        assert!(!text.contains(&format!(">{v}<")), "{v}");
        assert!(!text.contains(&format!(" {v} ")), "{v}");
    }
    assert!(text.contains("valeurs non incluses"));
    // 120 and 60 immobile trkpts for chausser and déchausser.
    let pts = points(s, &lonlat);
    let gs = gestures(s);
    for (gesture, n) in [(Gesture::Chausser, 120usize), (Gesture::Dechausser, 60)] {
        let t = gs.iter().find(|g| g.1 == gesture).unwrap().0 as usize;
        // trkpt k is the end of second k (0 = the start point).
        let still = &pts[t..=t + n];
        assert!(
            still
                .windows(2)
                .all(|w| w[0].lat == w[1].lat && w[0].lon == w[1].lon),
            "{gesture:?}"
        );
        assert!(pts[t + n + 1].lat != pts[t + n].lat || pts[t + n + 1].lon != pts[t + n].lon);
    }
    // The ghost does not change the Sac.
    assert_eq!(s.rt.gear.as_ref().unwrap().sac, all);
}

#[test]
fn determinism_x1_x50_and_ghost() {
    let all = gear(&[Item::Crampons, Item::Piolet, Item::Batons]);
    let mut a = Sortie::new(rt(&all), Some(aneto()), setup(SimWeather::None));
    autoplay(&mut a, 1.0, 6 * 3_600, None);
    let mut b = Sortie::new(rt(&all), Some(aneto()), setup(SimWeather::None));
    autoplay(&mut b, 50.0, 6 * 3_600, None);
    let mut g = GhostRun::new(rt(&all), aneto(), setup(SimWeather::None));
    g.run_all();
    assert!(a.arrived && b.arrived && g.sortie.arrived);
    assert_eq!(gestures(&a), gestures(&b));
    assert_eq!(gestures(&a), gestures(&g.sortie));
    assert_eq!(a.samples, b.samples);
    assert_eq!(a.samples, g.sortie.samples);
    assert_eq!(points(&a, &lonlat), points(&g.sortie, &lonlat));
}

/// « Pluie puis regel »: +2 °C at 2 000 m with recent rain, then −4 °C
/// from the second hour.
fn regel() -> SimWeather {
    let mut now: CellValues = ScenarioId::BeauFroid.scenario().values;
    now.time_s = 1_796_983_200;
    now.t_c = 2.0;
    now.elevation_m = 2_200.0;
    now.recent_precip_mm = 3.0;
    now.recent_snow_cm = 0.0;
    now.precip_mm_h = 0.0;
    now.snowfall_cm_h = 0.0;
    let hours = (1..6)
        .map(|h| HourForecast {
            time_s: now.time_s + h * 3_600,
            t_c: if h >= 2 { -4.0 } else { 2.0 },
            precip_mm: 0.0,
            snowfall_cm: 0.0,
            code: 3,
            cloud_pct: 80.0,
            wind_kmh: 10.0,
            wind_dir_deg: 0.0,
        })
        .collect();
    SimWeather::Forecast {
        now,
        source: Source::Scenario(ScenarioId::BeauFroid),
        hours,
    }
}

/// A long gentle trail (no winter class) at 2 200 m: only the freeze.
fn trail() -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [20_000.0, 0.0]]];
    let mut r = profile_of(&parts, &|_, _| Some(2_200.0), false);
    for q in &mut r.pts {
        q.difficulty = Some(Difficulty::T2);
        q.surface = Surface::Rock;
        q.ground = Ground {
            winter: Winter::None,
            theta_deg: 4.0,
        };
    }
    r
}

#[test]
fn freeze_during_the_run_precarious_and_same_instant_at_x1_and_x50() {
    let crampons = gear(&[Item::Crampons]);
    let mut a = Sortie::new(rt(&crampons), Some(trail()), setup(regel()));
    autoplay(&mut a, 1.0, 4 * 3_600, None);
    let mut b = Sortie::new(rt(&crampons), Some(trail()), setup(regel()));
    autoplay(&mut b, 50.0, 4 * 3_600, None);
    let fa = a.pending.expect("pause on alert");
    let fb = b.pending.expect("pause on alert");
    assert_eq!(fa.kind, AlertKind::GroundFreezes { in_sac: true });
    assert_eq!(fa.t_s, fb.t_s, "same simulated instant");
    assert_eq!(a.samples, b.samples);
    assert!(fa.t_s > 3_600 && fa.t_s <= 2 * 3_600 + 1, "{}", fa.t_s);
    assert_eq!(
        super::text::alert_question(fa.kind),
        "Le sol gèle · chausser les crampons ?"
    );
    // Not frozen in place: « continuer » goes on in précarious progression.
    a.resume(false);
    let t0 = a.clock_s;
    for _ in 0..600 {
        a.step(Motion::Route);
    }
    assert!(a.auto && a.phase == Phase::Running);
    let after = &a.samples[t0 as usize..];
    assert!(after.iter().all(|q| q.speed_mps <= 0.6 + 1e-9));
    assert!(after.last().unwrap().d > after[0].d + 100.0, "it moves");
    assert!(a.gear_impact.unwrap().precarious);
    // The ghost lists it with its précarious time.
    let mut g = GhostRun::new(rt(&MaterielSac::default()), trail(), setup(regel()));
    g.run(4 * 3_600);
    let sum = summary(&g);
    let label = &sum
        .alerts
        .iter()
        .find(|a| matches!(a.0, AlertKind::GroundFreezes { .. }))
        .unwrap()
        .1;
    assert!(label.contains("· Sol gelé sans crampons · "), "{label}");
    assert!(label.ends_with("en progression précaire"), "{label}");
    assert!(g.sortie.rt.gear.as_ref().unwrap().precarious_s > 0.0);
}

#[test]
fn hysteresis_150_m_without_need_300_m_without_requirement() {
    // Glacier 14° 800–1 200 m, rock 1 200–1 300 m, glacier 1 300–1 600 m,
    // then rock to 4 000 m.
    let parts = vec![vec![[0.0, 0.0], [4_000.0, 0.0]]];
    let mut r = profile_of(&parts, &|x: f64, _| Some(2_500.0 + 0.05 * x), false);
    for q in &mut r.pts {
        let glacier = (800.0..1_200.0).contains(&q.d) || (1_300.0..1_600.0).contains(&q.d);
        q.ground = Ground {
            winter: if glacier {
                Winter::Glacier
            } else {
                Winter::None
            },
            theta_deg: 14.0,
        };
    }
    let mut s = Sortie::new(
        rt(&gear(&[Item::Crampons])),
        Some(r),
        setup(SimWeather::None),
    );
    autoplay(&mut s, 50.0, 6 * 3_600, None);
    assert!(s.arrived);
    let gs = gestures(&s);
    let kinds: Vec<Gesture> = gs.iter().map(|g| g.1).collect();
    assert_eq!(
        kinds,
        vec![Gesture::Chausser, Gesture::Dechausser],
        "kept on over the 100 m of rock"
    );
    let d = d_at(&s, gs[1].0);
    assert!(
        (1_600.0 + 150.0 - 2.0..1_600.0 + 150.0 + 2.0).contains(&d),
        "{d}"
    );
}

#[test]
fn arcade_and_rejeu_are_unchanged() {
    use crate::trail_mode::speed::tests::Plane;
    use crate::trail_mode::speed::{free_step, runner_speed, FreeRunner, RunKeys};
    // Glacier × 0,7 ± 0,02 in the Course libre arcade.
    for s in [-0.2, 0.0, 0.1, 0.25] {
        let k = runner_speed(s, false, true, false) / runner_speed(s, false, false, false);
        assert!((k - 0.7).abs() <= 0.02, "{k}");
    }
    // No US-34 refusal: the arcade runner walks onto a 25° glacier (the
    // test plane has its glacier south of y = −100).
    let plane = Plane { deg: 25.0 };
    let mut r = FreeRunner::new(0.0, -150.0, 0.0);
    let keys = RunKeys {
        forward: true,
        ..RunKeys::default()
    };
    let moved: f64 = (0..30)
        .map(|_| free_step(&mut r, keys, 0.0, None, 0.1, &plane))
        .sum();
    assert!(r.on_glacier && r.blocked.is_none() && moved > 1.0);
    // Rejeu: the replay speed of a track ignores the gear model.
    assert_eq!(
        crate::trail_mode::speed::estimated_track_speed(0.3),
        runner_speed(0.3, false, false, false)
    );
    // Without the gear model (US-32 runs), nothing changes in the step.
    let mut s = Sortie::new(
        {
            let mut r = rt(&MaterielSac::default());
            r.gear = None;
            r
        },
        Some(aneto()),
        setup(SimWeather::None),
    );
    autoplay(&mut s, 50.0, 6 * 3_600, Some(false));
    assert!(s.arrived && s.blocks.is_empty() && s.gear_impact.is_none());
}
