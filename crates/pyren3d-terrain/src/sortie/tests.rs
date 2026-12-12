//! Acceptance criteria of US-32 that are testable natively (lifecycle,
//! determinism ×1 / ×50, accumulator, policies, bilan, ghost).

use super::bilan::{build, slope_classes, totals, worth_keeping, BilanContext, StoredBilan};
use super::clock::{multiplier_index, step_index, Accumulator};
use super::route::tests::profile_of;
use super::route::{RouteInput, RouteProfile};
use super::sim::*;
use crate::fantome::generate::{points, summary, GhostRun};
use crate::fantome::gpx_out::{write_gpx, GhostMeta, GhostMode, GhostWeather, ProfileOrigin};
use crate::physio::hydratation::{Contenant, SweatProfile};
use crate::physio::model::tests::athlete;
use crate::physio::model::{Engine, Surface};
use crate::physio::params::Params;
use crate::physio::sac::{Article, CarbKind, Sac};
use crate::physio::session::Realiste;
use crate::physio::thermique::{Couche, TypeCouche};
use crate::trails::Difficulty;
use crate::weather::{ScenarioId, Source};

fn p() -> &'static Params {
    Params::v1()
}

fn gels(n: u32) -> Article {
    Article {
        nom: "Gel".into(),
        glucides_g_par_portion: 25.0,
        kind: CarbKind::GlucoseFructose,
        masse_g_par_portion: 32.0,
        quantite: n,
        copie: Default::default(),
    }
}

fn flasks(n: u32) -> Contenant {
    Contenant {
        nom: "Flasque".into(),
        contenance_l: 0.5,
        quantite: n,
        masse_vide_g: Some(30.0),
        plein_au_depart: true,
        filtre: false,
        copie: Default::default(),
    }
}

fn couche(nom: &str, t: TypeCouche, worn: bool, imper: bool) -> Couche {
    Couche {
        nom: nom.into(),
        type_couche: t,
        masse_g: 200.0,
        impermeable: imper,
        clo: None,
        portee_au_depart: worn,
        coupe_vent: false,
        copie: Default::default(),
    }
}

fn sac(articles: Vec<Article>, contenants: Vec<Contenant>, vetements: Vec<Couche>) -> Sac {
    Sac {
        articles,
        contenants,
        vetements,
        ..Sac::default()
    }
}

fn rt(sac: &Sac) -> Realiste {
    let engine = Engine::new(athlete());
    let mut rt = Realiste::new(engine);
    let sweat = SweatProfile::of(p(), None, &engine.zones);
    equip(&mut rt, sweat, athlete().mass_kg, sac);
    rt
}

fn scenario(id: ScenarioId) -> SimWeather {
    SimWeather::Fixed {
        values: id.scenario().values,
        source: Source::Scenario(id),
    }
}

/// A straight route of `len` m, rising `grade` per metre, over a gentle
/// wave.
fn line(len: f64, grade: f64) -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [len, 0.0]]];
    profile_of(
        &parts,
        &move |x: f64, _| Some(1_500.0 + grade * x + 6.0 * (x / 300.0).sin()),
        false,
    )
}

fn setup(gestion: Gestion, plan: Option<f64>) -> Setup {
    Setup {
        start_unix_s: 1_796_983_200.0, // 11 déc. 2026, 10 h 00 UTC (11 h à Paris)
        sunset_unix_s: None,
        weather: scenario(ScenarioId::BeauFroid),
        plan_g_h: plan,
        gestion,
        zone: 2,
        ghost: false,
    }
}

/// Plays an autoplay through the accumulator at `mult` and `fps`
/// (`slow`: frames at 14 fps for the first 3 s, then `fps`), each alert
/// resolved by Space, until the arrival or `max_s` simulated seconds.
fn autoplay(sortie: &mut Sortie, mult: f64, fps: f64, slow: bool, max_s: u32) -> (u32, u32) {
    let sp = &p().sortie;
    let mut acc = Accumulator::default();
    let mut i = multiplier_index(sp, mult);
    sortie.mult_index = i;
    let q = sortie.route.as_ref().unwrap().pts[0];
    sortie.start(true, [q.x, q.y, q.h]);
    let mut pauses = 0;
    let mut fallbacks = 0;
    let mut real = 0.0;
    while sortie.clock_s < max_s && !sortie.arrived {
        let dt = if slow && real < 3.0 {
            1.0 / 14.0
        } else {
            1.0 / fps
        };
        real += dt;
        let f = acc.frame(sp, dt, sp.multiplicateurs[i], false);
        if f.fallback && i > 0 {
            let from = sp.multiplicateurs[i];
            i = step_index(sp, i, false);
            sortie.mult_index = i;
            sortie.note(EventKind::Fallback {
                from,
                to: sp.multiplicateurs[i],
            });
            fallbacks += 1;
        }
        if sortie.phase == Phase::Paused && !sortie.arrived {
            // Space at the pause on alert: continue without the action.
            sortie.resume(false);
        }
        for _ in 0..f.steps {
            let out = sortie.step(Motion::Route);
            if out.alert.is_some() {
                pauses += 1;
            }
            if out.arrived || sortie.phase != Phase::Running {
                break;
            }
        }
    }
    (pauses, fallbacks)
}

fn sim_events(s: &Sortie) -> Vec<Event> {
    s.events
        .iter()
        .filter(|e| e.kind.is_simulation())
        .cloned()
        .collect()
}

fn manual(pos: [f64; 3], moved: f64) -> Motion {
    Motion::Manual(ManualInput {
        pos,
        moved_m: moved,
        slope: 0.0,
        difficulty: Some(Difficulty::T1),
        surface: Surface::Normal,
        boost: false,
    })
}

// --- lifecycle ---------------------------------------------------------

#[test]
fn ready_without_moving_gives_no_bilan() {
    let s = Sortie::new(rt(&Sac::default()), None, setup(Gestion::Auto, None));
    assert_eq!(s.phase, Phase::Ready);
    assert!(build(&s, &BilanContext::default()).is_none());
    // A step in Prête does nothing either.
    let mut s = s;
    assert!(s.step(manual([0.0, 0.0, 0.0], 0.0)).frame.is_none());
    assert_eq!(s.clock_s, 0);
    assert!(s.samples.is_empty());
}

#[test]
fn timers_start_at_zero_and_a_60_s_pause_changes_nothing() {
    let mut s = Sortie::new(
        rt(&sac(vec![gels(4)], vec![flasks(2)], vec![])),
        None,
        setup(Gestion::Auto, None),
    );
    s.start(false, [0.0, 0.0, 1_500.0]);
    assert_eq!((s.clock_s, s.samples.len()), (0, 0));
    for k in 0..300 {
        s.step(manual([3.0 * f64::from(k), 0.0, 1_500.0], 3.0));
    }
    let state = s.rt.state;
    let (clock, n) = (s.clock_s, s.samples.len());
    let water = s.rt.hydration.clone();
    let thermal = s.rt.thermal.clone();
    s.toggle_pause();
    for _ in 0..60 {
        assert!(s.step(manual([999.0, 0.0, 1_500.0], 3.0)).frame.is_none());
    }
    assert_eq!(s.rt.state, state, "HR, glycogen, Souffle");
    assert_eq!((s.clock_s, s.samples.len()), (clock, n));
    assert_eq!(s.rt.hydration, water);
    assert_eq!(s.rt.thermal, thermal);
    s.toggle_pause();
    assert_eq!(s.phase, Phase::Running);
}

#[test]
fn ten_minutes_with_two_stopped_give_10_and_8_and_a_layer_adds_30_s() {
    let mut s = Sortie::new(
        rt(&sac(
            vec![],
            vec![],
            vec![couche("Veste", TypeCouche::Veste, false, true)],
        )),
        None,
        setup(Gestion::Auto, None),
    );
    s.start(false, [0.0, 0.0, 1_500.0]);
    let mut x = 0.0;
    for k in 0..600 {
        let moved = if (240..360).contains(&k) { 0.0 } else { 2.5 };
        x += moved;
        s.step(manual([x, 0.0, 1_500.0], moved));
    }
    let t = totals(&s.samples, 0.0, 0.0);
    assert_eq!(t.total_s, 600);
    assert!((i64::from(t.moving_s) - 480).abs() <= 1, "{}", t.moving_s);
    // A layer change: 30 s standing, the player still holding forward.
    s.rt.toggle_layer(0).unwrap();
    let before = totals(&s.samples, 0.0, 0.0);
    let mut k = 0;
    while s.rt.changing_layer() {
        s.step(manual([x, 0.0, 1_500.0], 2.5));
        k += 1;
    }
    let after = totals(&s.samples, 0.0, 0.0);
    assert_eq!(k, 30);
    assert_eq!(after.total_s - before.total_s, 30);
    assert_eq!(after.moving_s, before.moving_s, "nothing moving");
    let sum: u32 = after.zone_s.iter().sum();
    assert_eq!(sum, after.total_s, "zones sum to the total");
}

// --- recording and determinism -------------------------------------------

fn full_sac() -> Sac {
    sac(
        vec![gels(8)],
        vec![flasks(2)],
        vec![
            couche("Maillot", TypeCouche::MaillotCourt, true, false),
            couche("Polaire", TypeCouche::Polaire, false, false),
            couche("Veste", TypeCouche::Veste, false, true),
        ],
    )
}

fn water_route() -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [9_000.0, 0.0]]];
    RouteProfile::build(
        &p().sortie,
        &RouteInput {
            name: Some("Boucle d'essai".into()),
            parts: &parts,
            ground: &|x: f64, _| Some(1_800.0 + 0.04 * x + 8.0 * (x / 250.0).sin()),
            tech: &|_, _, _| (Some(Difficulty::T2), Surface::Normal),
            water: &[[3_000.0, 5.0], [6_000.0, -8.0]],
            potable: &[false, true],
            water_radius_m: 15.0,
            is_loop: false,
        },
    )
}

#[test]
fn one_sample_per_second_and_x1_equals_x50_even_with_a_fallback() {
    let mut a = Sortie::new(
        rt(&full_sac()),
        Some(water_route()),
        setup(Gestion::Auto, Some(40.0)),
    );
    let (pa, fa) = autoplay(&mut a, 1.0, 60.0, false, 4 * 3_600);
    let mut b = Sortie::new(
        rt(&full_sac()),
        Some(water_route()),
        setup(Gestion::Auto, Some(40.0)),
    );
    let (pb, fb) = autoplay(&mut b, 50.0, 60.0, true, 4 * 3_600);
    assert_eq!(fa, 0);
    assert!(fb >= 1, "the slow start falls a notch");
    assert!(b
        .events
        .iter()
        .any(|e| matches!(e.kind, EventKind::Fallback { from, to } if from == 50.0 && to == 20.0)));
    assert!(a.arrived && b.arrived);
    // One sample per simulated second, at ×1 as at ×50.
    assert_eq!(a.samples.len() as u32, a.clock_s);
    assert_eq!(b.samples.len() as u32, b.clock_s);
    // Identical samples, aggregates, events and pauses on alert.
    assert_eq!(a.samples, b.samples);
    assert_eq!(sim_events(&a), sim_events(&b));
    assert_eq!(a.alerts, b.alerts);
    assert_eq!(pa, pb);
    let ta = totals(&a.samples, a.rt.session.ascent_m, a.rt.session.descent_m);
    let tb = totals(&b.samples, b.rt.session.ascent_m, b.rt.session.descent_m);
    assert_eq!(ta, tb);
    // The non-potable source alerted, the potable one was used.
    assert!(a
        .alerts
        .iter()
        .any(|x| x.kind == AlertKind::NonPotable { water: 0 }));
    assert!(a.events.iter().any(|e| matches!(
        e.kind,
        EventKind::Refill {
            water: Some(1),
            auto: true,
            ..
        }
    )));
    assert_eq!(a.unused_water(), vec![0]);
    // Zones sum to the total.
    assert_eq!(ta.zone_s.iter().sum::<u32>(), ta.total_s);
}

// --- policies ------------------------------------------------------------

#[test]
fn plan_of_30_g_h_eats_30_g_h_within_a_portion_over_2_h() {
    let route = line(40_000.0, 0.0);
    let mut s = Sortie::new(
        rt(&sac(vec![gels(20)], vec![], vec![])),
        Some(route),
        setup(Gestion::Auto, Some(30.0)),
    );
    autoplay(&mut s, 20.0, 60.0, false, 7_200);
    assert_eq!(s.clock_s, 7_200);
    let rate = s.rt.fuel.eaten_g / 2.0;
    assert!((rate - 30.0).abs() <= 25.0 / 2.0 + 1e-9, "{rate} g/h");
    // Articles in the Sac's order, never an invented intake.
    assert!(s
        .events
        .iter()
        .all(|e| !matches!(e.kind, EventKind::Eat { item, .. } if item != 0)));
    assert!(!s.alerts.iter().any(|a| a.kind == AlertKind::NoPlan));
}

#[test]
fn without_a_plan_nothing_is_eaten_and_the_45_min_reminder_pauses() {
    let route = line(40_000.0, 0.0);
    let mut s = Sortie::new(
        rt(&sac(vec![gels(6)], vec![], vec![])),
        Some(route),
        setup(Gestion::Auto, None),
    );
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    let mut paused_at = None;
    for _ in 0..3_000 {
        let out = s.step(Motion::Route);
        if let Some(a) = out.alert {
            paused_at = Some((a.t_s, a.kind));
            break;
        }
    }
    assert_eq!(paused_at, Some((2_700, AlertKind::NoPlan)));
    assert_eq!(s.phase, Phase::Paused);
    assert_eq!(s.rt.fuel.eaten_g, 0.0);
    // Paused: the next step does nothing.
    assert!(s.step(Motion::Route).frame.is_none());
}

#[test]
fn drinks_never_more_than_the_estimated_loss() {
    let route = line(40_000.0, 0.02);
    let mut s = Sortie::new(
        rt(&sac(vec![], vec![flasks(4)], vec![])),
        Some(route),
        setup(Gestion::Auto, None),
    );
    s.setup.weather = scenario(ScenarioId::Chaud);
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    let mut drinks = 0;
    for _ in 0..(3 * 3_600) {
        if s.phase == Phase::Paused {
            s.resume(false);
        }
        s.step(Motion::Route);
        let h = s.rt.hydration.as_ref().unwrap();
        assert!(h.drunk_l <= h.lost_l + 1e-9, "{} > {}", h.drunk_l, h.lost_l);
        if s.events
            .last()
            .is_some_and(|e| matches!(e.kind, EventKind::Drink { .. }) && e.t_s == s.clock_s)
        {
            drinks += 1;
            assert_eq!(s.clock_s % 900, 0, "every 15 min");
        }
    }
    assert!(drinks >= 4, "{drinks}");
}

#[test]
fn layers_after_5_min_in_the_same_state() {
    // Snow scenario at altitude, a light top worn: Froid, then the most
    // insulating packed layer after 5 min, with a 30 s stop.
    let route = line(40_000.0, 0.0);
    let mut s = Sortie::new(
        rt(&sac(
            vec![],
            vec![],
            vec![
                couche("Maillot", TypeCouche::MaillotCourt, true, false),
                couche("Doudoune", TypeCouche::VesteIsolante, false, false),
            ],
        )),
        Some(route),
        setup(Gestion::Auto, None),
    );
    s.setup.weather = scenario(ScenarioId::Neige);
    s.setup.zone = 1;
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    for _ in 0..1_800 {
        if s.phase == Phase::Paused {
            s.resume(false);
        }
        s.step(Motion::Route);
    }
    let layer = s
        .events
        .iter()
        .find(|e| matches!(e.kind, EventKind::Layer { auto: true, .. }))
        .expect("a layer change");
    assert!(layer.t_s >= 300, "{}", layer.t_s);
    assert!(matches!(
        layer.kind,
        EventKind::Layer {
            index: 1,
            worn: true,
            ..
        }
    ));
    // 30 s standing still right after.
    let k = layer.t_s as usize;
    assert!(s.samples[k..k + 30].iter().all(|q| !q.moving));
}

#[test]
fn ask_mode_has_no_automatic_action_and_pauses_at_the_same_instants() {
    let run = |mult: f64| {
        let mut s = Sortie::new(
            rt(&full_sac()),
            Some(water_route()),
            setup(Gestion::Ask, Some(40.0)),
        );
        let (pauses, _) = autoplay(&mut s, mult, 60.0, false, 3 * 3_600);
        (s, pauses)
    };
    let (a, pa) = run(1.0);
    let (b, pb) = run(50.0);
    assert!(pa > 3);
    assert_eq!(pa, pb);
    assert_eq!(
        a.alerts.iter().map(|x| x.t_s).collect::<Vec<_>>(),
        b.alerts.iter().map(|x| x.t_s).collect::<Vec<_>>()
    );
    assert!(!a.events.iter().any(|e| matches!(
        e.kind,
        EventKind::Eat { auto: true, .. }
            | EventKind::Drink { auto: true, .. }
            | EventKind::Refill { auto: true, .. }
            | EventKind::Layer { auto: true, .. }
    )));
    assert!(a
        .alerts
        .iter()
        .any(|x| matches!(x.kind, AlertKind::AskEat { .. })));
}

#[test]
fn a_loop_arrives_only_after_the_full_loop() {
    // A square loop back to its start.
    let parts = vec![vec![
        [0.0, 0.0],
        [500.0, 0.0],
        [500.0, 500.0],
        [0.0, 500.0],
        [0.0, 0.0],
    ]];
    let route = profile_of(&parts, &|_, _| Some(1_500.0), true);
    let mut s = Sortie::new(rt(&Sac::default()), Some(route), setup(Gestion::Auto, None));
    autoplay(&mut s, 10.0, 60.0, false, 3_600);
    assert!(s.arrived);
    let d = s.samples.last().unwrap().d;
    assert!((d - 2_000.0).abs() < 1e-6, "{d}");
    // Paused at the arrival, the autoplay stopped, no automatic end.
    assert_eq!(s.phase, Phase::Paused);
    assert!(!s.auto);
    assert_eq!(
        s.events
            .iter()
            .filter(|e| e.kind == EventKind::Arrival)
            .count(),
        1
    );
}

#[test]
fn distance_and_ascent_match_the_track_within_1_pct() {
    let g = |x: f64, y: f64| Some(1_600.0 + 40.0 * (x / 400.0).sin() + 0.03 * y + 0.02 * x);
    let parts = vec![vec![
        [0.0, 0.0],
        [2_000.0, 300.0],
        [3_000.0, 1_500.0],
        [4_200.0, 1_800.0],
    ]];
    let route = profile_of(&parts, &g, false);
    // The track's figures: length of the polyline, US-11 D+ of its heights
    // every metre.
    let length: f64 = parts[0]
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let heights: Vec<f64> = route.pts.iter().map(|q| q.h).collect();
    let (up, down) = crate::elevation_gain(&heights, crate::ELEVATION_THRESHOLD_M);
    let mut s = Sortie::new(rt(&Sac::default()), Some(route), setup(Gestion::Auto, None));
    autoplay(&mut s, 50.0, 60.0, false, 24 * 3_600);
    let t = totals(&s.samples, s.rt.session.ascent_m, s.rt.session.descent_m);
    assert!(
        (t.distance_m - length).abs() / length < 0.01,
        "{} vs {length}",
        t.distance_m
    );
    assert!(
        (t.ascent_m - up).abs() / up < 0.01,
        "{} vs {up}",
        t.ascent_m
    );
    assert!(
        (t.descent_m - down).abs() / down.max(1.0) < 0.01,
        "{} vs {down}",
        t.descent_m
    );
}

// --- bilan -----------------------------------------------------------------

#[test]
fn bilan_single_slot_500_points_keep_threshold() {
    let mut s = Sortie::new(
        rt(&full_sac()),
        Some(water_route()),
        setup(Gestion::Auto, Some(40.0)),
    );
    autoplay(&mut s, 20.0, 60.0, false, 3 * 3_600);
    let ctx = BilanContext {
        name: Some("Boucle d'essai".into()),
        source: "itineraire",
        estimated_s: Some(5_000.0),
        weather: Some("scénario Beau froid".into()),
        interrupted: false,
    };
    let b = build(&s, &ctx).expect("bilan");
    assert!(b.series.len() <= 500 && b.series.len() >= 499);
    assert_eq!(b.series[0][1], 1.0);
    assert_eq!(b.series.last().unwrap()[1], f64::from(s.clock_s));
    assert!(worth_keeping(p(), &b.totals));
    let json = b.to_json();
    let back = StoredBilan::from_json(&json).expect("round trip");
    // serde_json floats may differ in the last bit: compare what is shown.
    assert_eq!(back.events, b.events);
    assert_eq!(back.series.len(), b.series.len());
    assert_eq!(back.totals.total_s, b.totals.total_s);
    assert_eq!(back.totals.zone_s, b.totals.zone_s);
    assert!(StoredBilan::from_json("{}").is_none());
    assert!(b.estimate.is_some());
    assert_eq!(b.totals.zone_s.iter().sum::<u32>(), b.totals.total_s);
    assert!(b.events.iter().any(|e| e.key == "source-non-garantie"));
    // No profile value in the stored bilan beyond the derived HR.
    assert!(!json.contains("vo2max") && !json.contains("mass"));
    // Under 1 min moving and 100 m: not kept.
    let mut short = Sortie::new(rt(&Sac::default()), None, setup(Gestion::Auto, None));
    short.start(false, [0.0, 0.0, 0.0]);
    for k in 0..40 {
        short.step(manual([f64::from(k), 0.0, 0.0], 1.0));
    }
    let b = build(&short, &BilanContext::default()).unwrap();
    assert!(!worth_keeping(p(), &b.totals));
}

// --- ghost ---------------------------------------------------------------

fn ghost(route: RouteProfile, sac: &Sac, plan: Option<f64>) -> GhostRun {
    let mut g = GhostRun::new(rt(sac), route, setup(Gestion::Ask, plan));
    g.run_all();
    g
}

fn meta(hr: bool) -> GhostMeta {
    GhostMeta {
        route_name: Some("Boucle d'essai".into()),
        partial: false,
        mode: GhostMode::Instantane,
        start_unix_s: 1_796_983_200,
        played_start_unix_s: None,
        profile: ProfileOrigin::Local {
            modified_unix_s: None,
        },
        weather: GhostWeather::Scenario("Beau froid".into()),
        zone: 2,
        alerts: vec![],
        model_rev: Params::revision().to_string(),
        include_hr: hr,
        generated_unix_s: 1_797_000_000,
    }
}

fn lonlat(x: f64, y: f64) -> (f64, f64) {
    (0.6441 + x / 82_000.0, 42.6485 + y / 111_000.0)
}

#[test]
fn ghost_equals_autoplay_x1_and_is_byte_identical_twice() {
    let g = ghost(water_route(), &full_sac(), Some(40.0));
    let mut a = Sortie::new(
        rt(&full_sac()),
        Some(water_route()),
        setup(Gestion::Auto, Some(40.0)),
    );
    let (pauses, _) = autoplay(&mut a, 1.0, 60.0, false, 24 * 3_600);
    // « Me demander » in the setup is ignored by the ghost.
    assert_eq!(g.sortie.setup.gestion, Gestion::Auto);
    assert_eq!(g.sortie.samples, a.samples);
    assert_eq!(g.sortie.origin, a.origin);
    assert_eq!(sim_events(&g.sortie), sim_events(&a));
    assert_eq!(g.sortie.alerts, a.alerts);
    // The alerts listed are the pauses on alert of the autoplay ×1.
    assert_eq!(g.sortie.alerts.len() as u32, pauses);
    assert!(pauses >= 1);
    let gpx_g = write_gpx(&meta(true), &points(&g.sortie, &lonlat));
    let gpx_a = write_gpx(&meta(true), &points(&a, &lonlat));
    assert_eq!(gpx_g, gpx_a);
    let again = ghost(water_route(), &full_sac(), Some(40.0));
    let gpx_2 = write_gpx(&meta(true), &points(&again.sortie, &lonlat));
    let seg = |t: &str| t[t.find("<trkseg>").unwrap()..t.find("</trkseg>").unwrap()].to_string();
    assert_eq!(seg(&gpx_g), seg(&gpx_2), "byte for byte");
    // count = total s + 1.
    assert_eq!(
        gpx_g.matches("<trkpt ").count() as u32,
        g.sortie.clock_s + 1
    );
    // Summary: slope classes add up.
    let sum = summary(&g);
    let d: f64 = sum.classes.iter().map(|c| c.distance_m).sum();
    let m: u32 = sum.classes.iter().map(|c| c.moving_s).sum();
    assert!((d - sum.totals.distance_m).abs() <= 10.0);
    assert!((i64::from(m) - i64::from(sum.totals.moving_s)).abs() <= 1);
    assert!(sum
        .alerts
        .iter()
        .any(|(_, l)| l.contains("Source sans tag de potabilité · non utilisée")));
}

#[test]
fn the_ghost_consumes_nothing() {
    let s = full_sac();
    let before = s.clone();
    let real = rt(&s);
    let fuel = real.fuel.clone();
    let mut g = GhostRun::new(
        real.clone(),
        water_route(),
        setup(Gestion::Auto, Some(40.0)),
    );
    g.run_all();
    assert_eq!(s, before);
    assert_eq!(real.fuel, fuel);
    assert!(g.sortie.rt.fuel.eaten_g > 0.0, "its copy ate");
}

#[test]
fn slope_classes_cover_up_flat_down() {
    let parts = vec![vec![[0.0, 0.0], [3_000.0, 0.0]]];
    let g = |x: f64, _: f64| {
        Some(if x < 1_000.0 {
            1_500.0 + 0.12 * x
        } else if x < 2_000.0 {
            1_620.0
        } else {
            1_620.0 - 0.1 * (x - 2_000.0)
        })
    };
    let route = profile_of(&parts, &g, false);
    let gh = ghost(route, &Sac::default(), None);
    let c = slope_classes(p(), &gh.sortie.samples);
    assert!(
        c.iter()
            .all(|k| k.distance_m > 900.0 && k.distance_m < 1_100.0),
        "{c:?}"
    );
    let up = c[0].pace_s_per_km().unwrap();
    let flat = c[1].pace_s_per_km().unwrap();
    assert!(up > flat, "{up} {flat}");
    let empty = super::bilan::SlopeClass::default();
    assert!(empty.pace_s_per_km().is_none(), "« — »");
}

#[test]
fn partial_ghosts_off_dem_gap_and_24_h() {
    let parts = vec![vec![[0.0, 0.0], [5_000.0, 0.0]]];
    let route = profile_of(&parts, &|x, _| (x < 3_200.0).then_some(1_500.0), false);
    let g = ghost(route, &Sac::default(), None);
    assert!(g.sortie.partial);
    let s = summary(&g);
    assert!(
        s.partial.as_deref().unwrap().contains("hors MNT"),
        "{:?}",
        s.partial
    );
    let parts = vec![
        vec![[0.0, 0.0], [1_000.0, 0.0]],
        vec![[1_000.0, 900.0], [2_000.0, 900.0]],
    ];
    let route = profile_of(&parts, &|_, _| Some(1_500.0), false);
    let g = ghost(route, &Sac::default(), None);
    assert!(g.sortie.partial);
    assert!(summary(&g).partial.unwrap().contains("écart"));
    // A route too long for 24 h.
    let route = line(400_000.0, 0.0);
    let g = ghost(route, &Sac::default(), None);
    assert!(g.sortie.partial);
    assert_eq!(g.sortie.clock_s, 86_400);
    assert!(summary(&g).partial.unwrap().contains("24"));
}

#[test]
fn ghost_step_cost() {
    // Measured, not a budget assertion (debug build): see docs/fantome.md.
    let route = line(30_000.0, 0.03);
    let mut g = GhostRun::new(rt(&full_sac()), route, setup(Gestion::Auto, Some(40.0)));
    let t0 = std::time::Instant::now();
    g.run(14_400);
    let ms = t0.elapsed().as_secs_f64() * 1_000.0;
    let per = ms / f64::from(g.sortie.clock_s.max(1));
    eprintln!(
        "ghost: {} steps in {ms:.1} ms, {per:.4} ms/step ({} build)",
        g.sortie.clock_s,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    assert!(per < 1.0);
}
