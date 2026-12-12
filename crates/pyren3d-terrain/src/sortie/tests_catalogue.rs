//! US-38 in the run: the filter (decision 38.1 A) by hand, in autoplay and
//! in the ghost; product names in the ghost summary, never in the GPX; a
//! ghost before and after a catalogue revision (Sac unchanged) gives the
//! same `<trkseg>` byte for byte.

use super::clock::{multiplier_index, Accumulator};
use super::route::{RouteInput, RouteProfile};
use super::sim::*;
use crate::catalogue::sac::{add_one, etat, Etat, Ligne};
use crate::catalogue::tests::{shipped, with_revision};
use crate::fantome::generate::{apports_line, points, summary, GhostRun};
use crate::fantome::gpx_out::{write_gpx, GhostMeta, GhostMode, GhostWeather, ProfileOrigin};
use crate::physio::hydratation::{SweatProfile, ERR_NO_FILTER};
use crate::physio::materiel::MaterielSac;
use crate::physio::model::tests::athlete;
use crate::physio::model::{Engine, Surface};
use crate::physio::params::Params;
use crate::physio::sac::Sac;
use crate::physio::session::Realiste;
use crate::trails::Difficulty;
use crate::weather::{ScenarioId, Source};

fn p() -> &'static Params {
    Params::v1()
}

/// A Sac from catalogue copies: 4 Maurten Gel 100, 2 Salomon Soft Flask
/// 500 ml (and a Katadyn BeFree 0,6 L when `filter`).
fn sac(filter: bool) -> Sac {
    let cat = shipped();
    let mut s = Sac::default();
    let mut m = MaterielSac::default();
    for (id, n) in [
        ("maurten-gel-100", 4),
        ("salomon-soft-flask-500-42", 2),
        ("katadyn-befree-0-6l", u32::from(filter)),
    ] {
        let e = cat.get(id).unwrap();
        for _ in 0..n {
            add_one(&mut s, &mut m, e, &cat.revision).unwrap();
        }
    }
    s
}

fn rt(sac: &Sac) -> Realiste {
    let engine = Engine::new(athlete());
    let mut rt = Realiste::new(engine);
    let sweat = SweatProfile::of(p(), None, &engine.zones);
    equip(&mut rt, sweat, athlete().mass_kg, sac);
    rt
}

fn setup(gestion: Gestion) -> Setup {
    Setup {
        start_unix_s: 1_796_983_200.0,
        sunset_unix_s: None,
        weather: SimWeather::Fixed {
            values: ScenarioId::BeauFroid.scenario().values,
            source: Source::Scenario(ScenarioId::BeauFroid),
        },
        plan_g_h: Some(40.0),
        gestion,
        zone: 2,
        ghost: false,
    }
}

/// 9 km; a source without a potability tag at 5 km, a potable point at
/// 8 km.
fn route() -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [9_000.0, 0.0]]];
    RouteProfile::build(
        &p().sortie,
        &RouteInput {
            name: Some("Boucle d'essai".into()),
            parts: &parts,
            ground: &|x: f64, _| Some(1_800.0 + 0.04 * x + 8.0 * (x / 250.0).sin()),
            tech: &|_, _, _| (Some(Difficulty::T2), Surface::Normal),
            water: &[[5_000.0, 5.0], [8_000.0, -8.0]],
            potable: &[false, true],
            water_radius_m: 15.0,
            is_loop: false,
        },
    )
}

/// The autoplay at ×`mult` (60 fps), each alert resolved by Space.
fn autoplay(s: &mut Sortie, mult: f64) -> u32 {
    let sp = &p().sortie;
    let mut acc = Accumulator::default();
    let i = multiplier_index(sp, mult);
    s.mult_index = i;
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    let mut pauses = 0;
    while s.clock_s < 24 * 3_600 && !s.arrived {
        let f = acc.frame(sp, 1.0 / 60.0, sp.multiplicateurs[i], false);
        if s.phase == Phase::Paused && !s.arrived {
            s.resume(false);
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
    }
    pauses
}

fn refills(s: &Sortie) -> Vec<(Option<usize>, bool, bool)> {
    s.events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Refill {
                water,
                auto,
                filtered,
                ..
            } => Some((water, auto, filtered)),
            _ => None,
        })
        .collect()
}

#[test]
fn by_hand_remplir_et_filtrer_needs_a_filter() {
    let mut without = rt(&sac(false));
    assert!(!without.has_filter());
    assert_eq!(without.refill_filtered(), Err(ERR_NO_FILTER));
    let mut with = rt(&sac(true));
    assert!(with.has_filter());
    // Drink a little so that a unit is not full.
    for _ in 0..3 {
        with.drink().unwrap();
    }
    let stand = with.refill_filtered().unwrap();
    // 20 s per container to fill (the US-32 game hypothesis).
    assert_eq!(stand, p().hydratation.remplissage_s_par_contenant);
    let h = with.hydration.as_ref().unwrap();
    assert!(h.filtree, "the water is « filtrée »");
    assert_eq!(h.filtered_refills, 1);
    // A plain refill afterwards: no longer « filtrée ».
    with.hydration.as_mut().unwrap().refill_left_s = 0.0;
    with.drink().unwrap();
    with.refill().unwrap();
    assert!(!with.hydration.as_ref().unwrap().filtree);
}

#[test]
fn autoplay_with_a_filter_fills_the_unsure_source_without_a_pause() {
    let mut a = Sortie::new(rt(&sac(true)), Some(route()), setup(Gestion::Auto));
    autoplay(&mut a, 1.0);
    assert!(a.arrived);
    assert!(
        !a.alerts
            .iter()
            .any(|x| matches!(x.kind, AlertKind::NonPotable { .. })),
        "no alert with a filter (38.1 A)"
    );
    assert!(
        refills(&a).contains(&(Some(0), true, true)),
        "{:?}",
        refills(&a)
    );
    // The potable point stays a plain refill.
    assert!(refills(&a).iter().all(|(w, _, f)| *w != Some(1) || !*f));
    // Without a filter nothing changes: the US-32 alert.
    let mut b = Sortie::new(rt(&sac(false)), Some(route()), setup(Gestion::Auto));
    autoplay(&mut b, 1.0);
    assert!(b
        .alerts
        .iter()
        .any(|x| x.kind == AlertKind::NonPotable { water: 0 }));
    assert!(!refills(&b).iter().any(|r| r.2));
}

fn meta() -> GhostMeta {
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
        include_hr: true,
        generated_unix_s: 1_797_000_000,
    }
}

fn lonlat(x: f64, y: f64) -> (f64, f64) {
    (0.6441 + x / 82_000.0, 42.6485 + y / 111_000.0)
}

fn ghost(s: &Sac) -> GhostRun {
    let mut g = GhostRun::new(rt(s), route(), setup(Gestion::Ask));
    g.run_all();
    g
}

fn seg(t: &str) -> String {
    t[t.find("<trkseg>").unwrap()..t.find("</trkseg>").unwrap()].to_string()
}

#[test]
fn ghost_follows_38_1_deterministically_and_equals_the_autoplay() {
    let g1 = ghost(&sac(true));
    let g2 = ghost(&sac(true));
    assert_eq!(refills(&g1.sortie), refills(&g2.sortie));
    assert!(refills(&g1.sortie).contains(&(Some(0), true, true)));
    assert!(!g1
        .sortie
        .alerts
        .iter()
        .any(|x| matches!(x.kind, AlertKind::NonPotable { .. })));
    let mut a = Sortie::new(rt(&sac(true)), Some(route()), setup(Gestion::Auto));
    autoplay(&mut a, 1.0);
    assert_eq!(g1.sortie.samples, a.samples);
    assert_eq!(refills(&g1.sortie), refills(&a));
    let t1 = write_gpx(&meta(), &points(&g1.sortie, &lonlat));
    let t2 = write_gpx(&meta(), &points(&g2.sortie, &lonlat));
    assert_eq!(seg(&t1), seg(&t2), "byte for byte");
}

#[test]
fn names_in_the_summary_never_in_the_gpx() {
    let g = ghost(&sac(true));
    let sum = summary(&g);
    let line = apports_line(&sum.apports);
    assert!(
        line.starts_with("Apports\u{a0}: Maurten Gel 100 ×"),
        "{line}"
    );
    let gpx = write_gpx(&meta(), &points(&g.sortie, &lonlat));
    for name in [
        "Maurten",
        "Gel 100",
        "Salomon",
        "Soft Flask",
        "Katadyn",
        "BeFree",
    ] {
        assert!(!gpx.contains(name), "{name} in the GPX");
    }
}

#[test]
fn a_new_catalogue_revision_changes_no_ghost() {
    let s = sac(true);
    let before = write_gpx(&meta(), &points(&ghost(&s).sortie, &lonlat));
    // A newer revision changes the gel's values: the Sac keeps its copy (a
    // proposal in « Prête », nothing automatic).
    let newer = with_revision(&shipped(), "2027-01-15", |e| {
        if e.id == "maurten-gel-100" {
            e.masse_g = 41.0;
        }
    });
    assert_eq!(
        etat(&s, &MaterielSac::default(), Ligne::Article(0), Some(&newer)),
        Etat::MiseAJour
    );
    let after = write_gpx(&meta(), &points(&ghost(&s).sortie, &lonlat));
    assert_eq!(seg(&before), seg(&after), "byte for byte");
}
