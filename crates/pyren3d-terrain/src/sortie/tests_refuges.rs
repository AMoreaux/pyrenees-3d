//! US-36 acceptance criteria in the run's step: the manual card and its
//! stops, the autoplay and the ghost policies, the 21:00:00 closing at ×1,
//! ×50 and in the ghost, the counters, the bilan and the GPX.

use super::bilan::{build, BilanContext};
use super::clock::{multiplier_index, Accumulator};
use super::route::tests::profile_of;
use super::route::RouteProfile;
use super::sim::*;
use crate::fantome::generate::{points, summary, GhostRun};
use crate::fantome::gpx_out::{
    description, write_gpx, GhostMeta, GhostMode, GhostWeather, ProfileOrigin,
};
use crate::fantome::tz::paris_to_utc;
use crate::physio::hydratation::{Contenant, SweatProfile};
use crate::physio::model::tests::athlete;
use crate::physio::model::{Engine, Surface};
use crate::physio::params::Params;
use crate::physio::sac::{CarbKind, Sac};
use crate::physio::session::Realiste;
use crate::ravitaillement::au_refuge::{AuRefuge, Mode, PREMIER};
use crate::ravitaillement::proximite::RefugeSite;
use crate::ravitaillement::saisons::Etat;
use crate::ravitaillement::ui::{card_kind, card_markup, CardView};
use crate::refuges::RefugeKind;
use crate::trails::Difficulty;
use crate::weather::{ScenarioId, Source};

const RENCLUSA: &str = "way/220270171";
const VENASQUE: &str = "way/1190012180";
const ARTIGA: &str = "way/188469292";

fn p() -> &'static Params {
    Params::v1()
}

fn flasks(full: bool) -> Contenant {
    Contenant {
        nom: "Flasque".into(),
        contenance_l: 0.5,
        quantite: 2,
        masse_vide_g: Some(30.0),
        plein_au_depart: full,
        filtre: false,
        copie: Default::default(),
    }
}

fn rt(full: bool) -> Realiste {
    let sac = Sac {
        contenants: vec![flasks(full)],
        ..Sac::default()
    };
    let engine = Engine::new(athlete());
    let mut rt = Realiste::new(engine);
    let sweat = SweatProfile::of(p(), None, &engine.zones);
    equip(&mut rt, sweat, athlete().mass_kg, &sac);
    rt
}

/// Unix s of a Paris wall-clock time.
fn paris(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> f64 {
    paris_to_utc(y, mo, d, h, mi) as f64
}

fn setup(start: f64, gestion: Gestion) -> Setup {
    Setup {
        start_unix_s: start,
        sunset_unix_s: None,
        weather: SimWeather::Fixed {
            values: ScenarioId::BeauFroid.scenario().values,
            source: Source::Scenario(ScenarioId::BeauFroid),
        },
        plan_g_h: None,
        gestion,
        zone: 2,
        ghost: false,
    }
}

fn site(id: &str, name: &str, kind: RefugeKind, xy: [f64; 2]) -> RefugeSite {
    RefugeSite {
        id: id.into(),
        name: name.into(),
        kind,
        xy,
    }
}

fn sandwich(cible: &str) -> AuRefuge {
    AuRefuge {
        nom: "Sandwich".into(),
        glucides_g_par_portion: 60.0,
        kind: CarbKind::Glucose,
        masse_g_par_portion: 180.0,
        quantite: 1,
        mode: Mode::SurPlace,
        cible: cible.into(),
    }
}

fn boisson() -> AuRefuge {
    AuRefuge {
        nom: "Boisson sucrée".into(),
        glucides_g_par_portion: 35.0,
        kind: CarbKind::Glucose,
        masse_g_par_portion: 350.0,
        quantite: 1,
        mode: Mode::Emporte,
        cible: PREMIER.into(),
    }
}

fn manual(x: f64, moved: f64) -> Motion {
    Motion::Manual(ManualInput {
        pos: [x, 0.0, 2_000.0],
        moved_m: moved,
        slope: 0.0,
        difficulty: Some(Difficulty::T1),
        surface: Surface::Normal,
        boost: false,
    })
}

/// A run by hand, started at x = 0, one refuge at x = 100.
fn by_hand(id: &str, kind: RefugeKind, full: bool, start: f64) -> Sortie {
    let mut s = Sortie::new(rt(full), None, setup(start, Gestion::Auto));
    s.set_refuges(
        vec![site(id, "Refugio de la Renclusa", kind, [100.0, 0.0])],
        vec![sandwich(RENCLUSA), boisson()],
    );
    s.start(false, [0.0, 0.0, 2_000.0]);
    s
}

fn card(s: &Sortie) -> Option<String> {
    let v = s.refuge_view()?;
    if v.handled {
        return None;
    }
    let site = &s.refuges.sites[v.site];
    let h = s.rt.hydration.as_ref().unwrap();
    let planned = s.refuges.planned_for(site);
    Some(card_markup(&CardView {
        site,
        etat: &v.etat,
        dist_m: v.dist_m,
        source_line: String::new(),
        water_left_l: h.water_left_l(),
        capacity_l: h.capacity_l(),
        units: h.units_to_fill(),
        articles: planned.iter().map(|i| &s.refuges.articles[*i]).collect(),
        energy: None,
        deficit: None,
        source: None,
        water_s: crate::ravitaillement::arret::water_s(p(), h.units_to_fill() as u32),
        supply_s: crate::ravitaillement::arret::supply_s(p(), h.units_to_fill() as u32),
        paused: false,
    }))
}

// --- by hand ------------------------------------------------------------------

#[test]
fn ac1_open_refuge_offers_both_actions_within_30_m_gone_at_41_m() {
    let mut s = by_hand(
        RENCLUSA,
        RefugeKind::Garde,
        false,
        paris(2026, 12, 12, 10, 0),
    );
    s.step(manual(60.0, 60.0));
    assert!(s.refuge_view().is_none(), "40 m away: not yet");
    s.step(manual(72.0, 12.0));
    let v = s.refuge_view().unwrap();
    assert_eq!(v.etat, Etat::Ouvert { jusqu_a_h: 21 });
    let html = card(&s).unwrap();
    assert_eq!(card_kind(&s.refuges.sites[0], &v.etat), "proposition");
    assert!(html.contains("Remplir l’eau · 2\u{202f}min\u{202f}40"));
    assert!(html.contains("Eau et ravitaillement · 10\u{202f}min\u{202f}40"));
    assert!(html.contains("Gardé · ouvert jusqu’à 21\u{202f}h"));
    assert!(html.contains("0,0\u{202f}L sur 1,0\u{202f}L · 2 contenants à remplir"));
    assert!(html.contains("Sandwich · 60\u{202f}g de glucides saisis · consommé sur place"));
    assert!(html.contains("Boisson sucrée · 35\u{202f}g · emporté (+0,35\u{202f}kg)"));
    assert!(html.contains(r#"data-rv="ignore""#));
    // 35 m after entering: still shown (hysteresis); 41 m: gone.
    s.step(manual(65.0, 7.0));
    assert!(card(&s).is_some());
    s.step(manual(59.0, 6.0));
    assert!(s.refuge_view().is_none() && card(&s).is_none());
    // Ignorer: nothing until the runner leaves.
    s.step(manual(80.0, 21.0));
    assert!(card(&s).is_some());
    s.refuge_ignore();
    assert!(card(&s).is_none());
    s.step(manual(85.0, 5.0));
    assert!(card(&s).is_none(), "once per passage");
}

#[test]
fn ac3_unverified_by_hand_shows_the_mention_and_stays_actionable() {
    let mut s = by_hand(ARTIGA, RefugeKind::Gite, false, paris(2026, 12, 12, 10, 0));
    s.step(manual(80.0, 80.0));
    let v = s.refuge_view().unwrap();
    assert_eq!(v.etat, Etat::NonVerifie);
    let html = card(&s).unwrap();
    assert!(html.contains("Ouverture non vérifiée"));
    assert!(html.contains(r#"data-rv="water""#));
    assert!(s
        .events
        .iter()
        .any(|e| matches!(&e.kind, EventKind::RefugeUnverified { .. })));
    assert!(s.refuge_water().is_ok());
}

#[test]
fn closed_or_out_of_hours_is_an_information_pill_only() {
    let mut s = by_hand(
        RENCLUSA,
        RefugeKind::Garde,
        false,
        paris(2026, 12, 12, 21, 30),
    );
    s.step(manual(80.0, 80.0));
    let v = s.refuge_view().unwrap();
    assert_eq!(v.etat, Etat::HorsHoraires { ouvre_a_h: 7 });
    let html = card(&s).unwrap();
    assert!(html.contains("Hors horaires · ouvre à 7\u{202f}h"));
    assert!(!html.contains(r#"data-rv="water""#));
    assert_eq!(s.refuge_water(), Err(crate::ravitaillement::ERR_CLOSED));
    assert!(s
        .events
        .iter()
        .any(|e| matches!(&e.kind, EventKind::RefugeClosed { .. })));
}

#[test]
fn ac2_cabane_offers_no_water_nor_food() {
    let mut s = by_hand(
        "way/850069362",
        RefugeKind::Cabane,
        false,
        paris(2026, 7, 1, 12, 0),
    );
    s.step(manual(80.0, 80.0));
    let v = s.refuge_view().unwrap();
    assert_eq!(v.etat, Etat::NonGarde);
    assert_eq!(s.refuge_water(), Err(crate::ravitaillement::ERR_CLOSED));
    assert_eq!(s.refuge_supply(), Err(crate::ravitaillement::ERR_CLOSED));
}

#[test]
fn ac4_remplir_l_eau_two_empty_flasks_160_s_immobile_water_max() {
    let mut s = by_hand(
        RENCLUSA,
        RefugeKind::Garde,
        false,
        paris(2026, 12, 12, 10, 0),
    );
    s.step(manual(80.0, 80.0));
    let moving0 = s.rt.session.moving_s;
    let total0 = s.rt.session.total_s;
    let t0 = s.clock_s;
    assert_eq!(s.refuge_water(), Ok(160.0));
    assert!(s.rt.standing_still() && card(&s).is_none());
    for _ in 0..159 {
        s.step(manual(80.0, 0.0));
        assert!(s.rt.refuge.is_some());
    }
    s.step(manual(80.0, 0.0));
    assert!(s.rt.refuge.is_none(), "160 s");
    let h = s.rt.hydration.as_ref().unwrap();
    assert!(
        (h.water_left_l() - 1.0).abs() < 1e-9,
        "water at the maximum"
    );
    assert_eq!(h.refills, 1);
    assert_eq!(s.rt.session.moving_s, moving0, "no second moving");
    assert!((s.rt.session.total_s - total0 - 160.0).abs() < 1e-9);
    let e = s
        .events
        .iter()
        .find(|e| matches!(e.kind, EventKind::RefugeWater { .. }))
        .unwrap();
    assert_eq!(e.t_s, t0);
    assert!(matches!(
        e.kind,
        EventKind::RefugeWater { units: 2, stand_s, auto: false, .. } if stand_s == 160.0
    ));
    // Once per passage.
    assert!(s.refuge_water().is_err());
}

#[test]
fn ac5_eau_et_ravitaillement_480_s_more_intake_and_carried_mass() {
    let mut s = by_hand(
        RENCLUSA,
        RefugeKind::Garde,
        false,
        paris(2026, 12, 12, 10, 0),
    );
    s.step(manual(80.0, 80.0));
    let kg0 = s.rt.mods_now().carried_kg;
    assert_eq!(s.refuge_supply(), Ok(640.0));
    for _ in 0..639 {
        s.step(manual(80.0, 0.0));
    }
    assert_eq!(s.rt.fuel.eaten_g, 0.0, "purchases at the end");
    s.step(manual(80.0, 0.0));
    assert!(s.rt.refuge.is_none());
    // « consommé sur place »: 60 g in the US-28 gut pool.
    assert_eq!(s.rt.fuel.eaten_g, 60.0);
    assert!((s.rt.fuel.pending_g() - 60.0).abs() < 1e-9 || s.rt.fuel.absorbed_g > 0.0);
    // « emporté »: in the run's stock, its mass carried.
    let item =
        s.rt.fuel
            .stock
            .iter()
            .find(|i| i.nom == "Boisson sucrée")
            .unwrap();
    assert_eq!((item.left, item.packed), (1, 1));
    let kg1 = s.rt.mods_now().carried_kg;
    assert!(((kg1 - kg0) - (1.0 + 0.35)).abs() < 1e-6, "{kg0} → {kg1}");
    // The US-28 absorption takes it after its 15 min delay.
    for _ in 0..1_200 {
        s.step(manual(80.0, 0.0));
    }
    assert!(s.rt.fuel.absorbed_g > 0.0);
    assert!(s
        .events
        .iter()
        .any(|e| matches!(e.kind, EventKind::RefugeSupply { g, stand_s, .. } if g == 95.0 && stand_s == 480.0)));
    // The Sac's articles are taken once.
    assert!(s.refuges.taken.iter().all(|t| *t));
}

#[test]
fn a_direction_key_interrupts_water_kept_purchases_not_made() {
    let mut s = by_hand(
        RENCLUSA,
        RefugeKind::Garde,
        false,
        paris(2026, 12, 12, 10, 0),
    );
    s.step(manual(80.0, 80.0));
    s.refuge_supply().unwrap();
    for _ in 0..145 {
        s.step(manual(80.0, 0.0));
    }
    // Space pauses: nothing advances.
    s.pause();
    s.step(manual(80.0, 0.0));
    assert_eq!(s.rt.refuge.as_ref().unwrap().filled, 1);
    s.resume(false);
    assert!(s.refuge_interrupt());
    assert!(s.rt.refuge.is_none() && !s.rt.standing_still());
    let h = s.rt.hydration.as_ref().unwrap();
    assert!((h.water_left_l() - 0.5).abs() < 1e-9, "one flask poured");
    assert_eq!(s.rt.fuel.eaten_g, 0.0);
    assert!(!s
        .events
        .iter()
        .any(|e| matches!(e.kind, EventKind::RefugeSupply { .. })));
    assert!(s.refuges.taken.iter().all(|t| !*t), "not taken");
}

#[test]
fn departure_from_a_refuge_no_proposal_then_it_reappears() {
    let mut s = Sortie::new(
        rt(false),
        None,
        setup(paris(2026, 12, 12, 10, 0), Gestion::Auto),
    );
    s.set_refuges(
        vec![site(
            RENCLUSA,
            "Refugio de la Renclusa",
            RefugeKind::Garde,
            [0.0, 0.0],
        )],
        vec![],
    );
    s.start(false, [5.0, 0.0, 2_000.0]);
    let v = s.refuge_view().unwrap();
    assert!(v.departure && v.handled);
    s.step(manual(20.0, 15.0));
    assert!(card(&s).is_none());
    s.step(manual(60.0, 40.0));
    assert!(s.refuge_view().is_none());
    s.step(manual(25.0, 35.0));
    assert!(card(&s).is_some(), "back from the loop");
}

// --- autoplay and ghost -------------------------------------------------------

fn route(len: f64) -> RouteProfile {
    let parts = vec![vec![[0.0, 0.0], [len, 0.0]]];
    profile_of(&parts, &|x: f64, _| Some(2_000.0 + 0.02 * x), false)
}

fn sites() -> Vec<RefugeSite> {
    vec![
        site(
            RENCLUSA,
            "Refugio de la Renclusa",
            RefugeKind::Garde,
            [1_500.0, 20.0],
        ),
        site(
            VENASQUE,
            "Refuge de Vénasque",
            RefugeKind::Garde,
            [3_000.0, -10.0],
        ),
        site(
            ARTIGA,
            "Refugi dera Artiga de Lin",
            RefugeKind::Gite,
            [4_500.0, 5.0],
        ),
        site("way/9", "Cabane", RefugeKind::Cabane, [2_000.0, 0.0]),
    ]
}

fn auto_run(start: f64, gestion: Gestion, full: bool, articles: Vec<AuRefuge>) -> Sortie {
    let mut r = route(6_000.0);
    r.enrich_refuges(&p().refuges, &sites());
    let mut s = Sortie::new(rt(full), Some(r), setup(start, gestion));
    s.set_refuges(sites(), articles);
    s
}

/// The autoplay through the accumulator at `mult`, each alert resolved
/// by Space; returns the alerts that paused.
fn play(s: &mut Sortie, mult: f64, max_s: u32) -> Vec<AlertKind> {
    let sp = &p().sortie;
    let mut acc = Accumulator::default();
    s.mult_index = multiplier_index(sp, mult);
    let q = s.route.as_ref().unwrap().pts[0];
    s.start(true, [q.x, q.y, q.h]);
    let mut paused = Vec::new();
    while s.clock_s < max_s && !s.arrived {
        if s.phase == Phase::Paused {
            s.resume(false);
        }
        let f = acc.frame(sp, 1.0 / 60.0, mult, false);
        for _ in 0..f.steps {
            let out = s.step(Motion::Route);
            if let Some(a) = out.alert {
                paused.push(a.kind);
            }
            if out.arrived || s.phase != Phase::Running {
                break;
            }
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

fn ghost(start: f64, full: bool, articles: Vec<AuRefuge>) -> GhostRun {
    let mut r = route(6_000.0);
    r.enrich_refuges(&p().refuges, &sites());
    let mut g = GhostRun::with_refuges(rt(full), r, setup(start, Gestion::Auto), sites(), articles);
    g.run_all();
    g
}

#[test]
fn route_profile_lists_the_refuges_within_30_m_with_their_type() {
    let mut r = route(6_000.0);
    r.enrich_refuges(&p().refuges, &sites());
    let names: Vec<(&str, RefugeKind)> = r
        .refuges
        .iter()
        .map(|x| (x.name.as_str(), x.kind))
        .collect();
    assert_eq!(
        names,
        vec![
            ("Refugio de la Renclusa", RefugeKind::Garde),
            ("Cabane", RefugeKind::Cabane),
            ("Refuge de Vénasque", RefugeKind::Garde),
            ("Refugi dera Artiga de Lin", RefugeKind::Gite),
        ]
    );
    assert!((r.refuges[0].d - 1_500.0).abs() < 1e-9);
}

#[test]
fn ac6_autoplay_stops_only_under_75_pct_once_per_passage_no_detour() {
    // Full flasks: above 75 % at the refuge, no stop, listed unused.
    let mut full = auto_run(paris(2026, 12, 12, 10, 0), Gestion::Auto, true, vec![]);
    play(&mut full, 1.0, 6 * 3_600);
    assert!(!full
        .events
        .iter()
        .any(|e| matches!(e.kind, EventKind::RefugeWater { .. })));
    assert!(full
        .unused_refuges()
        .contains(&"Refugio de la Renclusa".to_string()));
    // Empty flasks: one stop of 160 s at the nearest metre, on the route.
    let mut empty = auto_run(paris(2026, 12, 12, 10, 0), Gestion::Auto, false, vec![]);
    play(&mut empty, 1.0, 6 * 3_600);
    let stops: Vec<&Event> = empty
        .events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::RefugeWater { .. }))
        .collect();
    assert_eq!(stops.len(), 1, "one per passage");
    let t = stops[0].t_s as usize;
    assert!(
        matches!(stops[0].kind, EventKind::RefugeWater { units: 2, auto: true, stand_s, .. } if stand_s == 160.0)
    );
    let still = &empty.samples[t..t + 160];
    assert!(
        still.iter().all(|q| q.x == still[0].x && !q.moving),
        "immobile"
    );
    assert!(
        (still[0].x - 1_500.0).abs() <= 2.0 && still[0].y == 0.0,
        "no detour"
    );
    assert!(empty.samples[t + 161].moving);
    assert!(empty.arrived);
}

#[test]
fn resupply_planned_takes_8_min_and_closed_with_purchases_alerts() {
    // Articles for Renclusa and for Vénasque (closed in December).
    let arts = vec![sandwich(RENCLUSA), sandwich(VENASQUE)];
    let mut s = auto_run(
        paris(2026, 12, 12, 10, 0),
        Gestion::Auto,
        true,
        arts.clone(),
    );
    let paused = play(&mut s, 1.0, 6 * 3_600);
    let supply = s
        .events
        .iter()
        .find(|e| matches!(e.kind, EventKind::RefugeSupply { .. }))
        .unwrap();
    assert!(
        matches!(supply.kind, EventKind::RefugeSupply { g, stand_s, auto: true, .. } if g == 60.0 && stand_s == 480.0)
    );
    assert_eq!(s.rt.fuel.eaten_g, 60.0);
    assert!(paused
        .iter()
        .any(|k| matches!(k, AlertKind::RefugeClosed { .. })));
    assert_eq!(
        alert_question_of(&paused, |k| matches!(k, AlertKind::RefugeClosed { .. })),
        "Refuge fermé · achats prévus impossibles"
    );
    // The ghost lists it with the exact US-32 label.
    let g = ghost(paris(2026, 12, 12, 10, 0), true, arts);
    let sum = summary(&g);
    let closed = sum
        .alerts
        .iter()
        .find(|(k, _)| matches!(k, AlertKind::RefugeClosed { .. }))
        .unwrap();
    assert!(
        closed
            .1
            .ends_with(" · Refuge de Vénasque fermé · achats prévus non faits"),
        "{}",
        closed.1
    );
}

fn alert_question_of(kinds: &[AlertKind], f: impl Fn(&AlertKind) -> bool) -> &'static str {
    super::text::alert_question(*kinds.iter().find(|k| f(k)).unwrap())
}

#[test]
fn ac3_unverified_pauses_the_autoplay_and_the_ghost_lists_it_unused() {
    // Passed with nothing to do: the event only.
    let mut s = auto_run(paris(2026, 12, 12, 10, 0), Gestion::Auto, true, vec![]);
    play(&mut s, 1.0, 6 * 3_600);
    assert!(s
        .events
        .iter()
        .any(|e| matches!(&e.kind, EventKind::RefugeUnverified { refuge } if refuge == "Refugi dera Artiga de Lin")));
    // With purchases planned at Artiga, the autoplay pauses on the alert.
    let arts = vec![AuRefuge {
        cible: ARTIGA.into(),
        ..sandwich(ARTIGA)
    }];
    let mut s = auto_run(
        paris(2026, 12, 12, 10, 0),
        Gestion::Auto,
        true,
        arts.clone(),
    );
    let paused = play(&mut s, 1.0, 6 * 3_600);
    assert!(paused
        .iter()
        .any(|k| matches!(k, AlertKind::RefugeUnverified { .. })));
    assert_eq!(
        alert_question_of(&paused, |k| matches!(k, AlertKind::RefugeUnverified { .. })),
        "Refuge : ouverture non vérifiée · se ravitailler ?"
    );
    // Space: nothing taken.
    assert_eq!(s.rt.fuel.eaten_g, 0.0);
    // The ghost: default resolution, listed with its time.
    let g = ghost(paris(2026, 12, 12, 10, 0), true, arts);
    assert_eq!(g.sortie.rt.fuel.eaten_g, 0.0);
    let sum = summary(&g);
    let line = sum
        .alerts
        .iter()
        .find(|(k, _)| matches!(k, AlertKind::RefugeUnverified { .. }))
        .unwrap();
    assert!(
        line.1
            .ends_with(" · Refugi dera Artiga de Lin · ouverture non vérifiée · non utilisé"),
        "{}",
        line.1
    );
}

#[test]
fn me_demander_turns_each_opportunity_into_an_alert() {
    let mut s = auto_run(paris(2026, 12, 12, 10, 0), Gestion::Ask, false, vec![]);
    let paused = play(&mut s, 1.0, 6 * 3_600);
    assert!(paused
        .iter()
        .any(|k| matches!(k, AlertKind::AskRefuge { .. })));
    assert!(!s
        .events
        .iter()
        .any(|e| matches!(e.kind, EventKind::RefugeWater { auto: true, .. })));
}

/// The simulated second the autoplay starts its Renclusa stop.
fn renclusa_t(s: &Sortie) -> Option<u32> {
    s.events.iter().find_map(|e| match &e.kind {
        EventKind::RefugeWater { refuge, .. } if refuge == "Refugio de la Renclusa" => Some(e.t_s),
        _ => None,
    })
}

#[test]
fn ac7_closing_at_21h_sharp_identical_at_x1_x50_and_in_the_ghost() {
    // When the runner reaches Renclusa from a morning start.
    let mut probe = auto_run(paris(2026, 12, 12, 10, 0), Gestion::Auto, false, vec![]);
    play(&mut probe, 1.0, 6 * 3_600);
    let t = renclusa_t(&probe).unwrap();
    let nine = paris(2026, 12, 12, 21, 0);
    // Reached at 21:00:00 sharp: closed, no stop, at ×1, ×50 and in the
    // ghost alike.
    let start = nine - f64::from(t);
    let mut x1 = auto_run(start, Gestion::Auto, false, vec![]);
    play(&mut x1, 1.0, 6 * 3_600);
    let mut x50 = auto_run(start, Gestion::Auto, false, vec![]);
    play(&mut x50, 50.0, 6 * 3_600);
    let g = ghost(start, false, vec![]);
    for s in [&x1, &x50, &g.sortie] {
        assert_eq!(renclusa_t(s), None);
        assert!(s.events.iter().any(|e| e.t_s == t
            && matches!(&e.kind, EventKind::RefugeClosed { refuge, pill } if refuge == "Refugio de la Renclusa" && pill == "Hors horaires · ouvre à 7\u{202f}h")));
    }
    assert_eq!(sim_events(&x1), sim_events(&x50));
    assert_eq!(x1.samples, x50.samples);
    assert_eq!(sim_events(&x1), sim_events(&g.sortie));
    assert_eq!(x1.samples, g.sortie.samples);
    // One second earlier (20:59:59): still open, the stop happens.
    let mut before = auto_run(start - 1.0, Gestion::Auto, false, vec![]);
    play(&mut before, 50.0, 6 * 3_600);
    assert_eq!(renclusa_t(&before), Some(t));
}

#[test]
fn ac8_counters_bilan_and_mini_summary_split_sources_and_refuges() {
    // Renclusa at 1 500 m, a potable source at 3 500 m.
    let parts = vec![vec![[0.0, 0.0], [6_000.0, 0.0]]];
    let mut r = RouteProfile::build(
        &p().sortie,
        &super::route::RouteInput {
            name: Some("Essai".into()),
            parts: &parts,
            ground: &|x: f64, _| Some(2_000.0 + 0.02 * x),
            tech: &|_, _, _| (Some(Difficulty::T1), Surface::Normal),
            water: &[[3_500.0, 4.0]],
            potable: &[true],
            water_radius_m: 15.0,
            is_loop: false,
        },
    );
    r.enrich_refuges(&p().refuges, &sites());
    let mut s = Sortie::new(
        rt(false),
        Some(r.clone()),
        setup(paris(2026, 12, 12, 10, 0), Gestion::Auto),
    );
    s.set_refuges(sites(), vec![sandwich(PREMIER)]);
    play(&mut s, 20.0, 6 * 3_600);
    let b = build(&s, &BilanContext::default()).unwrap();
    let rb = b.refuges.as_ref().unwrap();
    let w = b.water.unwrap();
    // Totals equal the sum of the events.
    let refill_events = s
        .events
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Refill { .. } | EventKind::RefugeWater { .. }
            )
        })
        .count();
    assert_eq!(w.refills as usize, refill_events);
    assert_eq!(rb.refills.len(), refill_events);
    assert_eq!(rb.refills.len(), 2);
    assert_eq!(rb.refills[0].1.as_deref(), Some("Refugio de la Renclusa"));
    assert_eq!(rb.refills[1].1, None, "then the source");
    assert_eq!(rb.supplies.len(), 1);
    assert_eq!(rb.supplies[0].2, 60.0);
    assert!(rb.closed.iter().any(|c| c.1 == "Refuge de Vénasque"));
    assert!(rb
        .unverified
        .iter()
        .any(|c| c.1 == "Refugi dera Artiga de Lin"));
    let text = crate::ravitaillement::ui::refills_text(&rb.refills);
    assert!(
        text.starts_with("2 remplissages · Refugio de la Renclusa à 0:"),
        "{text}"
    );
    assert!(
        text.contains("(2\u{202f}min\u{202f}40) · source à "),
        "{text}"
    );
    let sup = crate::ravitaillement::ui::supplies_text(&rb.supplies);
    assert!(
        sup.starts_with("1 · 60\u{202f}g · Refugio de la Renclusa à 0:"),
        "{sup}"
    );
    assert!(sup.ends_with("(8\u{202f}min)"), "{sup}");
    // Events with their labels; « à proximité, non utilisés ».
    let keys: Vec<&str> = b.events.iter().map(|e| e.key.as_str()).collect();
    for k in [
        "refuge-eau",
        "refuge-ravitaillement",
        "refuge-ferme",
        "refuge-non-verifie",
    ] {
        assert!(keys.contains(&k), "{k}");
    }
    let html =
        super::ui::bilan_markup(&b, &[], super::ui::Export::Ready, super::ui::Axis::Distance);
    assert!(html.contains("Ravitaillement au refuge"));
    assert!(html.contains("id=\"so-refills\""));
    // The ghost's Déshydratation line mentions the refuge refill.
    let mut g = GhostRun::with_refuges(
        rt(false),
        r,
        setup(paris(2026, 12, 12, 10, 0), Gestion::Auto),
        sites(),
        vec![],
    );
    g.run_all();
    let sum = summary(&g);
    assert!(
        sum.vigilance[1]
            .1
            .contains("remplissage au refuge\u{a0}: Refugio de la Renclusa à 0:"),
        "{}",
        sum.vigilance[1].1
    );
    // Bilan stored and read back.
    let back = super::bilan::StoredBilan::from_json(&b.to_json()).unwrap();
    assert_eq!(back.refuges, b.refuges);
}

#[test]
fn ac9_gpx_has_the_stop_as_immobile_timestamped_points_and_no_profile_data() {
    let g = ghost(paris(2026, 12, 12, 10, 0), false, vec![]);
    let t = renclusa_t(&g.sortie).unwrap() as usize;
    let pts = points(&g.sortie, &|x, y| {
        (0.6441 + x / 82_000.0, 42.6485 + y / 111_000.0)
    });
    // origin + one per second: the 160 s of the stop at the same place.
    let stop = &pts[t + 1..t + 161];
    assert!(stop
        .iter()
        .all(|q| q.lat == stop[0].lat && q.lon == stop[0].lon));
    let meta = GhostMeta {
        route_name: Some("Essai".into()),
        partial: false,
        mode: GhostMode::Instantane,
        start_unix_s: paris(2026, 12, 12, 10, 0) as i64,
        played_start_unix_s: None,
        profile: ProfileOrigin::Local {
            modified_unix_s: None,
        },
        weather: GhostWeather::Scenario("Beau froid".into()),
        zone: 2,
        alerts: vec![],
        model_rev: Params::revision().to_string(),
        include_hr: false,
        generated_unix_s: 1_797_000_000,
    };
    let gpx = write_gpx(&meta, &pts);
    assert_eq!(gpx.matches("<trkpt").count(), pts.len());
    let times: Vec<&str> = gpx
        .match_indices("<time>")
        .map(|(i, _)| &gpx[i + 6..i + 26])
        .collect();
    // Consecutive seconds through the stop (metadata time first).
    assert!(times.len() >= pts.len());
    let desc = description(&meta);
    assert!(!desc.contains("Refug") && !desc.contains("refuge"));
}
