//! US-37 acceptance criteria testable natively: click vs drag, priority,
//! pin rules, A* and the off-trail approach, gear avoidance, estimate vs
//! simulation, guidance semantics, waypoints, effort slider, rail, bilan.

use std::collections::HashSet;

use super::actions::*;
use super::click::*;
use super::eta::{piece_speed, EtaRun};
use super::guide::*;
use super::router::*;
use crate::discover::graph::tests::build_network;
use crate::discover::graph::Graph;
use crate::physio::hydratation::{Contenant, SweatProfile};
use crate::physio::materiel::Need;
use crate::physio::model::tests::athlete;
use crate::physio::model::{Engine, Modifiers, Surface};
use crate::physio::params::Params;
use crate::physio::sac::{Article, CarbKind, Sac};
use crate::physio::session::Realiste;
use crate::physio::thermique::{Couche, TypeCouche};
use crate::sortie::route::{RouteInput, RouteProfile};
use crate::sortie::sim::{equip, Gestion, ManualInput, Motion, Phase, Setup, SimWeather, Sortie};
use crate::weather::{ScenarioId, Source};

fn p() -> &'static Params {
    Params::v1()
}

// --- fixture -------------------------------------------------------------

/// The US-27 test network over the plane 1 000 + 0,1 y, with a lake
/// (centre (300, 250), radius 60 m), a cliff east of x = 700 (63°), a
/// glacier on the G–D way (x within 30 m of 0, y 720 … 1 000) and one on
/// the C–E way (x 100 … 500, y 480 … 520).
struct World;

const LAKE: [f64; 2] = [300.0, 250.0];
const LAKE_R: f64 = 60.0;

impl Terrain for World {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        if !(-2_500.0..=2_500.0).contains(&x) || !(-2_500.0..=2_500.0).contains(&y) {
            return None;
        }
        let base = 1_000.0 + 0.1 * y;
        Some(if x > 700.0 {
            base + 2.0 * (x - 700.0)
        } else {
            base
        })
    }

    fn water(&self, x: f64, y: f64) -> bool {
        (x - LAKE[0]).hypot(y - LAKE[1]) < LAKE_R
    }

    fn surface(&self, x: f64, y: f64) -> Surface {
        if self.need(x, y) != Need::None {
            Surface::Glacier
        } else {
            Surface::Normal
        }
    }

    fn need(&self, x: f64, y: f64) -> Need {
        let gd = x.abs() <= 30.0 && (720.0..=1_000.0).contains(&y);
        let ce = (100.0..=500.0).contains(&x) && (480.0..=520.0).contains(&y);
        if gd || ce {
            Need::Crampons
        } else {
            Need::None
        }
    }
}

fn engine() -> Engine {
    Engine::new(athlete())
}

/// What each edge asks, sampled every 5 m.
fn needs(g: &Graph) -> Vec<Need> {
    g.edges
        .iter()
        .map(|e| {
            let mut n = Need::None;
            let len = e.length_m;
            let k = (len / 5.0).ceil() as usize;
            for i in 0..=k {
                let s = (i as f64 * 5.0).min(len);
                let mut acc = 0.0;
                for w in e.line.windows(2) {
                    let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                    if acc + l >= s {
                        let u = ((s - acc) / l.max(1e-9)).clamp(0.0, 1.0);
                        let q = [
                            w[0][0] + u * (w[1][0] - w[0][0]),
                            w[0][1] + u * (w[1][1] - w[0][1]),
                        ];
                        n = n.max(World.need(q[0], q[1]));
                        break;
                    }
                    acc += l;
                }
            }
            n
        })
        .collect()
}

struct Fix {
    g: Graph,
    costs: Costs,
    needs: Vec<Need>,
    engine: Engine,
}

fn fix() -> Fix {
    let g = build_network();
    let e = engine();
    let speed = piece_speed(&e, 2, &Modifiers::default());
    let costs = Costs::build(&g, 2, &speed);
    let needs = needs(&g);
    Fix {
        g,
        costs,
        needs,
        engine: e,
    }
}

fn route_with(
    f: &Fix,
    gear: Gear,
    travelled: &HashSet<usize>,
    from: [f64; 2],
    to: [f64; 2],
) -> Result<Outcome, Refusal> {
    let speed = piece_speed(&f.engine, 2, &Modifiers::default());
    let needs = &f.needs;
    let edge_need = |e: usize| needs[e];
    let ctx = Ctx {
        p: p(),
        graph: &f.g,
        costs: &f.costs,
        terrain: &World,
        speed: &speed,
        gear,
        edge_need: &edge_need,
        travelled,
        penalty: p().destination.penalite_deja_parcouru,
    };
    route(&ctx, from, to)
}

fn full() -> Gear {
    Gear {
        crampons: true,
        piolet: true,
    }
}

fn go(f: &Fix, from: [f64; 2], to: [f64; 2]) -> Result<Outcome, Refusal> {
    route_with(f, full(), &HashSet::new(), from, to)
}

/// The route profile of plans (D32-16) over the World.
fn profile(f: &Fix, plans: &[&Plan]) -> RouteProfile {
    let mut line: Vec<[f64; 2]> = Vec::new();
    let mut tech = crate::sortie::route::GraphTech::default();
    for plan in plans {
        for q in plan.line(&f.g) {
            if line
                .last()
                .is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) > 1e-6)
            {
                line.push(q);
            }
        }
        plan.push_tech(&f.g, &mut tech);
    }
    let ground = |x: f64, y: f64| World.height(x, y);
    let t = |_x: f64, _y: f64, d: f64| tech.at(d);
    let mut r = RouteProfile::build(
        &p().sortie,
        &RouteInput {
            name: Some("Vers le point".into()),
            parts: &[line],
            ground: &ground,
            tech: &t,
            water: &[],
            potable: &[],
            water_radius_m: 15.0,
            is_loop: false,
        },
    );
    r.off_trail_m_tech = Some(p().destination.m_tech_hors_sentier);
    r
}

fn bare_rt() -> Realiste {
    Realiste::new(engine())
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

fn full_sac() -> Sac {
    Sac {
        articles: vec![Article {
            nom: "Gel".into(),
            glucides_g_par_portion: 25.0,
            kind: CarbKind::GlucoseFructose,
            masse_g_par_portion: 32.0,
            quantite: 6,
            copie: Default::default(),
        }],
        contenants: vec![flasks(2)],
        vetements: vec![
            Couche {
                nom: "Maillot".into(),
                type_couche: TypeCouche::MaillotCourt,
                masse_g: 150.0,
                impermeable: false,
                clo: None,
                portee_au_depart: true,
                coupe_vent: false,
                copie: Default::default(),
            },
            Couche {
                nom: "Veste".into(),
                type_couche: TypeCouche::Veste,
                masse_g: 200.0,
                impermeable: true,
                clo: None,
                portee_au_depart: false,
                coupe_vent: false,
                copie: Default::default(),
            },
        ],
        ..Sac::default()
    }
}

fn rt_sac(sac: &Sac) -> Realiste {
    let e = engine();
    let mut rt = Realiste::new(e);
    let sweat = SweatProfile::of(p(), None, &e.zones);
    equip(&mut rt, sweat, athlete().mass_kg, sac);
    rt
}

fn setup() -> Setup {
    Setup {
        start_unix_s: 1_796_983_200.0,
        sunset_unix_s: None,
        weather: SimWeather::Fixed {
            values: ScenarioId::BeauFroid.scenario().values,
            source: Source::Scenario(ScenarioId::BeauFroid),
        },
        plan_g_h: Some(40.0),
        gestion: Gestion::Auto,
        zone: 2,
        ghost: false,
    }
}

fn manual(pos: [f64; 3], moved: f64) -> Motion {
    Motion::Manual(ManualInput {
        pos,
        moved_m: moved,
        slope: 0.0,
        difficulty: None,
        surface: Surface::Normal,
        boost: false,
    })
}

const A: [f64; 2] = [0.0, 0.0];

// --- 1.1 click, drag, priority (AC 1 – 4) ---------------------------------

#[test]
fn five_px_is_a_click_six_px_a_drag() {
    let d = &p().destination;
    assert_eq!(d.seuil_clic_px, 5.0);
    let r = |m: f64| Release {
        moved_px: m,
        ..Release::default()
    };
    assert_eq!(classify(d, &r(0.0)), Gesture::Click);
    assert_eq!(classify(d, &r(5.0)), Gesture::Click);
    assert_eq!(classify(d, &r(6.0)), Gesture::Drag);
    // Maj + click is a click.
    let shift = Release {
        moved_px: 2.0,
        ..Release::default()
    };
    assert_eq!(classify(d, &shift), Gesture::Click);
}

#[test]
fn right_button_modifiers_inertia_and_hidden_hud_pose_nothing() {
    let d = &p().destination;
    let base = Release::default();
    for r in [
        Release { button: 2, ..base },
        Release { ctrl: true, ..base },
        Release { alt: true, ..base },
        Release { meta: true, ..base },
        Release {
            other_buttons: true,
            ..base
        },
        Release {
            stopped_inertia: true,
            ..base
        },
        Release {
            hud_hidden: true,
            ..base
        },
    ] {
        assert_eq!(classify(d, &r), Gesture::Nothing, "{r:?}");
    }
}

#[test]
fn an_open_card_is_closed_by_the_first_click_the_next_pins() {
    let mut u = Under {
        panel_open: true,
        terrain: true,
        ..Under::default()
    };
    assert_eq!(resolve(&u), Effect::ClosePanel);
    assert!(!resolve(&u).pins());
    u.panel_open = false;
    assert_eq!(resolve(&u), Effect::PinTerrain);
    assert!(resolve(&u).pins());
}

#[test]
fn priority_order_and_cursors() {
    let t = Under {
        terrain: true,
        ..Under::default()
    };
    assert_eq!(resolve(&Under { hud: true, ..t }), Effect::Hud);
    assert_eq!(
        resolve(&Under {
            player: true,
            summit: true,
            ..t
        }),
        Effect::SelectPlayer
    );
    assert_eq!(
        resolve(&Under {
            summit: true,
            refuge: true,
            ..t
        }),
        Effect::SummitCard
    );
    assert_eq!(
        resolve(&Under {
            refuge: true,
            photo: true,
            ..t
        }),
        Effect::RefugeCard
    );
    assert_eq!(
        resolve(&Under {
            photo: true,
            water: true,
            ..t
        }),
        Effect::PhotoCard
    );
    assert_eq!(
        resolve(&Under {
            water: true,
            pin: true,
            ..t
        }),
        Effect::PinWater
    );
    assert_eq!(
        resolve(&Under {
            pin: true,
            track: true,
            ..t
        }),
        Effect::PinMenu
    );
    assert_eq!(
        resolve(&Under {
            track: true,
            trail: true,
            ..t
        }),
        Effect::PinTrack
    );
    assert_eq!(resolve(&Under { trail: true, ..t }), Effect::PinTrail);
    assert_eq!(resolve(&t), Effect::PinTerrain);
    assert_eq!(resolve(&Under::default()), Effect::OutOfDem);
    // A player is never a destination.
    assert!(!Effect::SelectPlayer.pins());
    assert_eq!(cursor(&t, false), "crosshair");
    assert_eq!(cursor(&Under { trail: true, ..t }, false), "pointer");
    assert_eq!(cursor(&Under { player: true, ..t }, false), "pointer");
    assert_eq!(cursor(&t, true), "grabbing");
    assert_eq!(cursor(&Under::default(), false), "not-allowed");
}

// --- 1.4 itinerary (AC 7 – 9) ----------------------------------------------

#[test]
fn a_point_on_a_trail_gives_a_route_entirely_on_the_graph() {
    let f = fix();
    // D (0, 1 000) and a point on C–E.
    for to in [[0.0, 1_000.0], [250.0, 503.0]] {
        let o = go(&f, A, to).expect("route");
        assert_eq!(o.plan.off_m, 0.0, "{to:?}");
        assert!(o
            .plan
            .pieces
            .iter()
            .all(|p| matches!(p, Piece::Edge { .. })));
        assert!(o.plan.graph_m > 0.0);
        let line = o.plan.line(&f.g);
        assert_eq!(line[0], A);
        let end = *line.last().unwrap();
        assert!((end[0] - to[0]).hypot(end[1] - to[1]) < 13.0, "{end:?}");
    }
    let o = go(&f, A, [0.0, 1_000.0]).unwrap();
    assert!((o.plan.graph_m - 1_000.0).abs() < 1e-6);
    assert!((o.plan.ascent_m - 100.0).abs() < 1e-6);
    assert!(o.notes.is_empty() && o.blocked.is_none());
}

#[test]
fn a_point_300_m_off_trail_gets_a_draped_straight_approach() {
    let f = fix();
    // 300 m west of C–G (x = 0, y 500 … 700).
    let to = [-300.0, 600.0];
    let o = go(&f, [0.0, 1_000.0], to).expect("route");
    let approaches: Vec<&Approach> = o
        .plan
        .pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Approach(a) => Some(a),
            _ => None,
        })
        .collect();
    assert_eq!(approaches.len(), 1);
    let a = approaches[0];
    // To the fastest candidate (G (0, 700), 316 m).
    assert!(a.length_m >= 300.0 && a.length_m < 330.0, "{}", a.length_m);
    assert!((o.plan.off_m - a.length_m).abs() < 1e-9);
    assert_eq!(a.to, to);
    assert!(a.max_slope_deg <= 50.0);
    assert!(o.plan.max_off_slope_deg <= 50.0);
    // The off-trail part is dashed, at the end.
    let spans = o.plan.off_spans(&f.g);
    assert_eq!(spans.len(), 1);
    assert!((spans[0].1 - o.plan.length_m()).abs() < 1e-6);
    // The approach costs m_tech 1,25.
    assert_eq!(p().destination.m_tech_hors_sentier, 1.25);
    // South of the lake: the approach never crosses it.
    let o = go(&f, A, [300.0, 140.0]).expect("route");
    for piece in &o.plan.pieces {
        if let Piece::Approach(a) = piece {
            for i in 0..=100 {
                let u = i as f64 / 100.0;
                let q = [
                    a.from[0] + u * (a.to[0] - a.from[0]),
                    a.from[1] + u * (a.to[1] - a.from[1]),
                ];
                assert!(!World.water(q[0], q[1]), "{q:?}");
            }
        }
    }
}

#[test]
fn approaches_crossing_a_lake_or_steeper_than_50_deg_are_rejected() {
    let f = fix();
    let speed = piece_speed(&f.engine, 2, &Modifiers::default());
    let edge_need = |_: usize| Need::None;
    let none = HashSet::new();
    let ctx = Ctx {
        p: p(),
        graph: &f.g,
        costs: &f.costs,
        terrain: &World,
        speed: &speed,
        gear: full(),
        edge_need: &edge_need,
        travelled: &none,
        penalty: 1.0,
    };
    assert_eq!(
        approach(&ctx, [300.0, 500.0], [300.0, 100.0], true),
        Err(Bad::Lake)
    );
    match approach(&ctx, [600.0, 300.0], [800.0, 300.0], true) {
        Err(Bad::Steep(d)) => assert!(d > 50.0),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        approach(&ctx, [0.0, 0.0], [3_000.0, 0.0], true),
        Err(Bad::OffDem)
    );
}

#[test]
fn lake_pins_slide_to_the_shore_within_50_m_else_refused() {
    let f = fix();
    // 10 m inside the north shore.
    let o = go(&f, A, [300.0, 300.0]).expect("route");
    let note = o.pin_note.clone().expect("mention");
    assert!(note.starts_with("Épingle ramenée au rivage ("), "{note}");
    assert!(!World.water(o.pin[0], o.pin[1]));
    let moved = (o.pin[0] - 300.0).hypot(o.pin[1] - 300.0);
    assert!((9.0..=50.0).contains(&moved), "{moved}");
    // The centre: the shore is 60 m away.
    let r = go(&f, A, LAKE).unwrap_err();
    assert_eq!(r, Refusal::Lake);
    assert_eq!(r.text(), "Lac : passage impossible");
    // A cliff beyond 50° with no valid point within 50 m.
    let r = go(&f, A, [850.0, 250.0]).unwrap_err();
    match r {
        Refusal::Steep(d) => assert!(d > 50),
        other => panic!("{other:?}"),
    }
    assert!(r.text().starts_with("Pente trop raide ("));
    // Out of the DEM.
    assert_eq!(go(&f, A, [3_000.0, 0.0]).unwrap_err(), Refusal::OutOfDem);
}

#[test]
fn beyond_1_km_of_any_trail_is_refused_with_the_distance() {
    let f = fix();
    let r = go(&f, A, [-1_400.0, 500.0]).unwrap_err();
    match r {
        Refusal::TooFar(d) => assert!((d - 1_400.0).abs() < 1.0, "{d}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        r.text(),
        "Trop loin d’un sentier (1,4\u{202f}km) · choisissez un point plus proche"
    );
}

#[test]
fn without_crampons_the_glacier_is_avoided_when_another_route_exists() {
    let f = fix();
    let none = Gear::default();
    // On C–E, just east of its glacier (x 100 … 500).
    let to = [550.0, 503.0];
    // With crampons: by C, across the glacier of C–E.
    let free = go(&f, A, to).unwrap();
    assert!(free.notes.is_empty());
    // Without: by F and E, then a 50 m approach west of E.
    let o = route_with(&f, none, &HashSet::new(), A, to).expect("route");
    assert!(o.blocked.is_none());
    for e in &o.plan.edges {
        assert_eq!(f.needs[*e], Need::None, "edge {e}");
    }
    assert!(o.plan.time_s > free.plan.time_s);
    assert!(
        o.notes
            .iter()
            .any(|n| n.starts_with("Évite le glacier (pas de crampons) · +")),
        "{:?}",
        o.notes
    );
}

#[test]
fn without_any_route_go_is_disabled_and_nearest_stops_before_the_glacier() {
    let f = fix();
    let o = route_with(&f, Gear::default(), &HashSet::new(), A, [0.0, 950.0]).expect("shown");
    let b = o.blocked.clone().expect("blocked");
    assert!(
        b.reason.starts_with("Crampons requis sur ") && b.reason.ends_with(" · absents du Sac"),
        "{}",
        b.reason
    );
    let nearest = b.nearest.expect("au plus près");
    let end = *nearest.line(&f.g).last().unwrap();
    // The last reachable point: G (0, 700), before the glacier.
    assert!(
        (end[0]).abs() < 1e-6 && (end[1] - 700.0).abs() < 1e-6,
        "{end:?}"
    );
    assert!((b.from_m - nearest.length_m()).abs() < 1e-6);
    for e in &nearest.edges {
        assert_eq!(f.needs[*e], Need::None);
    }
}

#[test]
fn autre_chemin_penalises_the_edges_already_travelled() {
    let f = fix();
    let e = [600.0, 500.0];
    let first = go(&f, A, e).unwrap();
    let travelled: HashSet<usize> = first.plan.edges.iter().copied().collect();
    let back_same = route_with(&f, full(), &HashSet::new(), e, A).unwrap();
    let back_other = route_with(&f, full(), &travelled, e, A).unwrap();
    // The same way back reuses the edges; the other avoids them.
    assert!(back_same.plan.edges.iter().all(|x| travelled.contains(x)));
    assert!(back_other.plan.edges.iter().all(|x| !travelled.contains(x)));
    assert_eq!(p().destination.penalite_deja_parcouru, 2.0);
}

// --- 1.5 ETA (AC 10 – 12) ----------------------------------------------------

#[test]
fn z2_on_trail_estimate_within_5_pct_of_the_moving_time() {
    let f = fix();
    let o = go(&f, A, [0.0, 1_000.0]).unwrap();
    let mut run = Sortie::new(
        bare_rt(),
        Some(profile(&f, &[&o.plan])),
        Setup {
            weather: SimWeather::None,
            plan_g_h: None,
            ..setup()
        },
    );
    run.start(true, [0.0, 0.0, 1_000.0]);
    while !run.arrived && run.clock_s < 20_000 {
        run.step(Motion::Route);
        if run.phase == Phase::Paused && !run.arrived {
            run.resume(false);
        }
    }
    assert!(run.arrived);
    let moving = run.samples.iter().filter(|q| q.moving).count() as f64;
    let gap = (moving - o.plan.time_s).abs() / o.plan.time_s;
    assert!(
        gap < 0.05,
        "estimate {} moving {moving} ({gap})",
        o.plan.time_s
    );
}

/// The autoplay ×1 of a destination, each alert resumed by Space.
fn autoplay_to_arrival(s: &mut Sortie) -> u32 {
    let from = s.clock_s;
    s.auto = true;
    while !s.arrived && s.clock_s < from + 30_000 {
        if s.phase == Phase::Paused && !s.arrived {
            s.resume(false);
        }
        s.step(Motion::Route);
    }
    s.clock_s - from
}

#[test]
fn simulated_arrival_equals_the_autoplay_x1_end_within_1_s() {
    let f = fix();
    // From the same state: 5 min by hand first.
    let mut run = Sortie::new(rt_sac(&full_sac()), None, setup());
    run.start(false, [0.0, 0.0, 1_000.0]);
    for _ in 0..300 {
        run.step(manual([0.0, 0.0, 1_000.0], 0.0));
    }
    let o = go(&f, A, [-300.0, 900.0]).unwrap();
    let prof = profile(&f, &[&o.plan]);
    let mut eta = EtaRun::new(
        &run,
        Some(prof.clone()),
        [0.0, 0.0, 1_000.0],
        0.0,
        None,
        None,
    );
    eta.run_all();
    let simulated = eta.total_s().expect("arrived");
    // The estimate « ≈ » is moving time only: below the simulated total.
    assert!(o.plan.time_s < f64::from(simulated));
    let mut real = run.clone();
    real.follow_route(Some(prof));
    let played = autoplay_to_arrival(&mut real);
    assert!(real.arrived);
    assert!(
        played.abs_diff(simulated) <= 1,
        "autoplay {played} simulated {simulated}"
    );
    // Deterministic: twice the same.
    let mut again = EtaRun::new(
        &run,
        Some(eta_profile(&f, &o.plan)),
        [0.0, 0.0, 1_000.0],
        0.0,
        None,
        None,
    );
    again.run_all();
    assert_eq!(again.total_s(), Some(simulated));
    // The simulation consumed nothing of the run.
    assert_eq!(run.clock_s, 300);
}

fn eta_profile(f: &Fix, plan: &Plan) -> RouteProfile {
    profile(f, &[plan])
}

// --- 1.6 – 1.8 guidance (AC 13 – 18) -----------------------------------------

#[test]
fn go_from_manual_is_x1_replace_keeps_x20_y_keeps_the_remembered() {
    // « Aller ici » from the manual or Prête: ×1.
    assert_eq!(go_multiplier(false, 4), 0);
    // « Remplacer la destination » during an autoplay ×20 (index 4).
    assert_eq!(go_multiplier(true, 4), 4);
    // Y from Prête follows the destination first (at the multiplier the
    // US-32 remembers: the index is not touched by `follow`).
    assert_eq!(follow(true, true, true), Follow::Destination);
}

#[test]
fn destination_before_itinerary_before_track_and_cancel_falls_back() {
    assert_eq!(follow(true, true, false), Follow::Destination);
    assert_eq!(follow(false, true, true), Follow::Itinerary);
    assert_eq!(follow(false, false, true), Follow::Track);
    assert_eq!(follow(false, false, false), Follow::Nothing);
    let mut g = Guide::default();
    g.go(
        vec![Stop {
            pos: [1.0, 2.0],
            name: "Lac de Cregüeña".into(),
        }],
        10,
        3_600.0,
        true,
    );
    // With a US-27 itinerary: back to it.
    assert_eq!(g.clone().cancel(20, true, true), Cancel::Fallback);
    // The only destination during the autoplay: pause with the message.
    let mut only = g.clone();
    assert_eq!(only.cancel(20, false, true), Cancel::Pause);
    assert!(!only.active());
    assert_eq!(
        CANCELLED_PILL,
        "Destination annulée · cliquez sur le terrain ou Espace pour continuer à la main"
    );
    // By hand: nothing else.
    assert_eq!(g.clone().cancel(20, false, false), Cancel::Nothing);
    // Échap never reaches `cancel`: the guide has no key handling, the
    // destination stays (tested in the viewer's key routing).
    assert!(g.active());
}

#[test]
fn a_direction_key_keeps_the_destination_and_the_new_route_starts_at_the_runner() {
    let f = fix();
    let mut g = Guide::default();
    let target = [0.0, 1_000.0];
    g.go(
        vec![Stop {
            pos: target,
            name: "D".into(),
        }],
        0,
        900.0,
        false,
    );
    g.take_back();
    assert!(g.kept && g.active());
    // The runner walked off by hand to (-40, 300): the route is recomputed
    // from there, its first point is the runner (no teleport).
    let here = [-40.0, 300.0];
    let o = go(&f, here, g.destination().unwrap().pos).unwrap();
    assert_eq!(o.plan.line(&f.g)[0], here);
    // The run follows it from its current state (clock and samples kept).
    let mut run = Sortie::new(bare_rt(), None, Setup::default());
    run.start(false, [here[0], here[1], 1_030.0]);
    for _ in 0..30 {
        run.step(manual([here[0], here[1], 1_030.0], 0.0));
    }
    run.follow_route(Some(profile(&f, &[&o.plan])));
    assert_eq!(run.clock_s, 30);
    assert_eq!(run.cursor_d, 0.0);
    let q = run.route.as_ref().unwrap().pts[0];
    assert!((q.x - here[0]).abs() < 1e-9 && (q.y - here[1]).abs() < 1e-9);
}

#[test]
fn three_waypoints_no_pause_before_the_last_and_back_to_start() {
    let f = fix();
    let stops = [[0.0, 500.0], [600.0, 500.0], [600.0, 0.0]];
    let mut plans = Vec::new();
    let mut from = A;
    let mut ends = Vec::new();
    let mut d = 0.0;
    for s in stops {
        let o = go(&f, from, s).unwrap();
        d += o.plan.length_m();
        ends.push(d);
        from = s;
        plans.push(o.plan);
    }
    let refs: Vec<&Plan> = plans.iter().collect();
    let prof = profile(&f, &refs);
    let mut g = Guide {
        start: Some(A),
        ..Guide::default()
    };
    g.go(
        stops
            .iter()
            .enumerate()
            .map(|(i, s)| Stop {
                pos: *s,
                name: format!("Étape {}", i + 1),
            })
            .collect(),
        0,
        1_000.0,
        false,
    );
    g.set_ends(ends);
    let mut run = Sortie::new(
        bare_rt(),
        Some(prof),
        Setup {
            weather: SimWeather::None,
            plan_g_h: None,
            ..setup()
        },
    );
    run.start(true, [0.0, 0.0, 1_000.0]);
    let mut pills = Vec::new();
    while !run.arrived && run.clock_s < 20_000 {
        let out = run.step(Motion::Route);
        pills.extend(g.progress(run.cursor_d, run.clock_s));
        if !out.arrived {
            // No pause at the waypoints.
            assert_eq!(run.phase, Phase::Running, "at {}", run.clock_s);
        }
    }
    assert_eq!(
        pills,
        vec!["Étape 1 atteinte · Étape 1", "Étape 2 atteinte · Étape 2"]
    );
    assert!(run.arrived && run.phase == Phase::Paused && !run.auto);
    assert_eq!(g.arrive(run.clock_s).as_deref(), Some("Étape 3"));
    // « Revenir au départ »: the start as the last stop; the route ends
    // there.
    g.stops.push(Stop {
        pos: [600.0, 0.0],
        name: "Ici".into(),
    });
    g.back_to_start(p().destination.etapes_max).unwrap();
    assert_eq!(g.stops.last().unwrap().pos, A);
    let back = go(&f, [600.0, 0.0], A).unwrap();
    assert_eq!(*back.plan.line(&f.g).last().unwrap(), A);
    // At most 10 stops.
    let mut many = Guide::default();
    for i in 0..10 {
        many.add_step(
            Stop {
                pos: [i as f64, 0.0],
                name: i.to_string(),
            },
            10,
        )
        .unwrap();
    }
    assert_eq!(
        many.add_step(
            Stop {
                pos: [0.0, 0.0],
                name: "x".into()
            },
            10
        ),
        Err(MAX_STEPS)
    );
}

#[test]
fn arrival_on_a_potable_source_refills_before_the_arrival_pause() {
    let f = fix();
    let o = go(&f, A, [0.0, 400.0]).unwrap();
    let mut prof = profile(&f, &[&o.plan]);
    // The source at the pin.
    let water = [[0.0, 400.0]];
    let line = prof.line();
    prof = RouteProfile::build(
        &p().sortie,
        &RouteInput {
            name: prof.name.clone(),
            parts: &[line],
            ground: &|x, y| World.height(x, y),
            tech: &|_, _, _| (Some(crate::trails::Difficulty::T2), Surface::Normal),
            water: &water,
            potable: &[true],
            water_radius_m: p().hydratation.remplir_m,
            is_loop: false,
        },
    );
    let mut run = Sortie::new(rt_sac(&full_sac()), Some(prof), setup());
    run.start(true, [0.0, 0.0, 1_000.0]);
    run.step(Motion::Route);
    run.drink_by_hand(0.1).unwrap();
    while !run.arrived && run.clock_s < 5_000 {
        run.step(Motion::Route);
        if run.phase == Phase::Paused && !run.arrived {
            run.resume(false);
        }
    }
    let keys: Vec<&str> = run
        .events
        .iter()
        .filter_map(|e| match e.kind {
            crate::sortie::sim::EventKind::Refill { auto: true, .. } => Some("remplir"),
            crate::sortie::sim::EventKind::Arrival => Some("arrivee"),
            _ => None,
        })
        .collect();
    assert_eq!(keys, vec!["remplir", "arrivee"]);
    assert_eq!(run.phase, Phase::Paused);
}

// --- 2.2 effort slider (AC 20, 21) ------------------------------------------

#[test]
fn slider_and_jk_drive_the_same_zone_by_hand_the_time_in_the_autoplay() {
    let mut rt = bare_rt();
    let mut e = Effort {
        target: rt.control.target,
        relance: false,
        souffle: 1.0,
        souffle_empty: false,
    };
    press(p(), &mut e, Notch::Zone(3)).unwrap();
    rt.control.set(e.target);
    rt.control.up(); // K
    e.target = rt.control.target;
    assert_eq!(e.target, 4);
    step(p(), &mut e, false).unwrap(); // −
    assert_eq!(e.target, 3);
    assert_eq!(jk_drives(false), JkDrives::Effort);
    assert_eq!(jk_drives(true), JkDrives::Time);
    // Z5 + → Relance, − → back to Z5.
    e.target = 5;
    step(p(), &mut e, true).unwrap();
    assert!(e.relance);
    step(p(), &mut e, false).unwrap();
    assert!(!e.relance && e.target == 5);
    assert_eq!(Notch::parse("relance"), Some(Notch::Relance));
    assert_eq!(Notch::parse("3"), Some(Notch::Zone(3)));
    assert_eq!(Notch::parse("6"), None);
}

#[test]
fn relance_stays_until_the_souffle_empties_then_greys_while_recharging() {
    let mut run = Sortie::new(bare_rt(), None, Setup::default());
    run.rt.control.set(4);
    run.start(false, [0.0, 0.0, 1_000.0]);
    run.relance = true;
    let mut ended_at = None;
    for t in 0..2_000u32 {
        let out = run.step(Motion::Manual(ManualInput {
            pos: [0.0, 0.0, 1_000.0],
            moved_m: 4.0,
            slope: 0.05,
            difficulty: None,
            surface: Surface::Normal,
            boost: false,
        }));
        if out.relance_ended {
            ended_at = Some(t);
            break;
        }
        assert!(run.relance);
    }
    assert!(ended_at.is_some(), "the Souffle emptied");
    assert!(!run.relance);
    assert_eq!(run.rt.control.target, 4, "back to the previous zone");
    assert_eq!(relance_ended_text(4), "Souffle vide · retour en Z4");
    let e = Effort {
        target: 4,
        relance: false,
        souffle: run.rt.state.souffle,
        souffle_empty: run.rt.state.souffle_empty,
    };
    let reason = relance_reason(p(), &e).expect("grey");
    assert!(reason.starts_with("Souffle en recharge ("), "{reason}");
    let mut locked = e;
    assert_eq!(press(p(), &mut locked, Notch::Relance), Err(reason));
    // Recharged above 30 %: allowed again.
    let ok = Effort { souffle: 0.31, ..e };
    assert!(relance_reason(p(), &ok).is_none());
}

// --- 2.3 – 2.4 rail (AC 22 – 25) ----------------------------------------------

fn rail_base() -> RailInput {
    RailInput {
        phase: Some(Phase::Running),
        water_l: Some(0.7),
        drink_l: 0.15,
        food: Some(("Gel".into(), 3)),
        food_capped: false,
        layers: Some(Some(("Veste".into(), true))),
        layer_choices: 2,
        stop: None,
        crampons: GearItem::default(),
        piolet: GearItem::default(),
        batons: GearItem {
            carried: true,
            on: false,
            gesture_s: p().materiel.gestes_s.batons,
        },
        supply: Supply {
            refuge: None,
            water: Some(("Source".into(), 140.0, true)),
            units_to_fill: 1,
            refill_s: 20.0,
        },
        reach_m: p().hydratation.remplir_m,
    }
}

fn button(b: &[Button], k: Key) -> &Button {
    b.iter().find(|x| x.key == k).unwrap()
}

#[test]
fn every_rail_button_writes_its_state_and_absent_gear_says_pas_dans_le_sac() {
    let b = rail(&rail_base());
    assert_eq!(b.len(), 7);
    for x in &b {
        assert!(!x.label.is_empty() && !x.state.is_empty(), "{x:?}");
    }
    assert!(button(&b, Key::Boire).enabled);
    assert!(button(&b, Key::Boire).state.starts_with("sans arrêt"));
    assert_eq!(button(&b, Key::Crampons).state, NOT_IN_SAC);
    assert_eq!(button(&b, Key::Piolet).state, NOT_IN_SAC);
    assert!(!button(&b, Key::Crampons).enabled);
    let bat = button(&b, Key::Batons);
    assert!(bat.enabled && bat.label == "Bâtons · sortir");
    assert_eq!(bat.state, "arrêt 15\u{a0}s");
    let no_batons = RailInput {
        batons: GearItem::default(),
        ..rail_base()
    };
    assert_eq!(button(&rail(&no_batons), Key::Batons).state, NOT_IN_SAC);
    // Empty flasks, empty Sac.
    let empty = RailInput {
        water_l: Some(0.0),
        food: None,
        ..rail_base()
    };
    let e = rail(&empty);
    assert_eq!(button(&e, Key::Boire).state, "Flasques vides");
    assert_eq!(button(&e, Key::Manger).state, "Sac vide");
    // Prête and pause.
    let ready = RailInput {
        phase: Some(Phase::Ready),
        ..rail_base()
    };
    assert!(rail(&ready).iter().all(|x| !x.enabled));
    assert_eq!(button(&rail(&ready), Key::Boire).state, NOT_STARTED);
    let paused = RailInput {
        phase: Some(Phase::Paused),
        ..rail_base()
    };
    assert_eq!(button(&rail(&paused), Key::Manger).state, PAUSED);
}

#[test]
fn a_layer_from_the_rail_adds_30_s_total_none_moving_greys_the_other_stops() {
    let mut run = Sortie::new(rt_sac(&full_sac()), None, setup());
    run.start(false, [0.0, 0.0, 1_000.0]);
    let pos = [0.0, 0.0, 1_000.0];
    for _ in 0..60 {
        run.step(manual(pos, 3.0));
    }
    let (t0, m0) = (run.rt.session.total_s, run.rt.session.moving_s);
    let stand = run.layer_by_hand(1).unwrap();
    assert_eq!(stand, p().vetements.changement_s);
    // The rail during the stop.
    let mut input = rail_base();
    input.stop = Some(StopNow {
        key: Key::Vetement,
        total_s: stand,
        left_s: 18.0,
    });
    let b = rail(&input);
    let v = button(&b, Key::Vetement);
    assert!(v.progress.is_some_and(|f| (f - 0.4).abs() < 1e-9));
    assert_eq!(v.state, "arrêt 30\u{a0}s · reste 0:18");
    assert_eq!(button(&b, Key::Batons).state, BUSY);
    assert_eq!(button(&b, Key::Ravitailler).state, BUSY);
    assert!(button(&b, Key::Boire).enabled, "Boire stays possible");
    assert!(button(&b, Key::Manger).enabled);
    // The runner tries to move: 30 s standing.
    for _ in 0..30 {
        run.step(manual(pos, 3.0));
    }
    assert!((run.rt.session.total_s - t0 - 30.0).abs() < 1e-9);
    assert!((run.rt.session.moving_s - m0).abs() < 1e-9);
    // The event is the existing one, by hand.
    assert!(run.events.iter().any(|e| matches!(
        e.kind,
        crate::sortie::sim::EventKind::Layer { auto: false, .. }
    )));
}

#[test]
fn cancelling_a_stop_keeps_the_state_and_the_time_spent() {
    let mut run = Sortie::new(rt_sac(&full_sac()), None, setup());
    run.start(false, [0.0, 0.0, 1_000.0]);
    let worn = |r: &Sortie| r.rt.thermal.as_ref().unwrap().layers[1].worn;
    assert!(!worn(&run));
    run.layer_by_hand(1).unwrap();
    assert!(worn(&run));
    for _ in 0..10 {
        run.step(manual([0.0, 0.0, 1_000.0], 0.0));
    }
    assert_eq!(run.cancel_stop(), Some("couche"));
    assert!(!worn(&run), "the layer as it was");
    assert!(!run.rt.standing_still());
    assert_eq!(run.clock_s, 10);
    assert_eq!(run.cancel_stop(), None);
}

#[test]
fn ravitailler_reads_remplir_at_15_m_the_refuge_in_its_radius_grey_at_140_m() {
    let mut input = rail_base();
    let b = rail(&input);
    let r = button(&b, Key::Ravitailler);
    assert!(!r.enabled && r.pins_water);
    assert_eq!(r.state, "Source à 140\u{202f}m");
    input.supply.water = Some(("Source de l’Aigualluts".into(), 12.0, true));
    let r = rail(&input)
        .into_iter()
        .find(|x| x.key == Key::Ravitailler)
        .unwrap();
    assert!(r.enabled);
    assert_eq!(r.label, "Remplir · Source de l’Aigualluts");
    input.supply.water = Some(("Source".into(), 12.0, false));
    let r = rail(&input)
        .into_iter()
        .find(|x| x.key == Key::Ravitailler)
        .unwrap();
    assert!(r.enabled && r.amber && r.state == "potabilité non garantie");
    input.supply.refuge = Some((
        "Refuge de la Renclusa".into(),
        true,
        String::new(),
        false,
        140.0,
    ));
    let r = rail(&input)
        .into_iter()
        .find(|x| x.key == Key::Ravitailler)
        .unwrap();
    assert_eq!(r.label, "Ravitailler · Refuge de la Renclusa");
    assert!(r.enabled);
    input.supply = Supply::default();
    let r = rail(&input)
        .into_iter()
        .find(|x| x.key == Key::Ravitailler)
        .unwrap();
    assert_eq!(r.state, "Aucun point d’eau à moins de 500\u{202f}m");
}

#[test]
fn lists_pause_the_autoplay_only_beyond_x1() {
    assert!(list_pauses(true, 4));
    assert!(!list_pauses(true, 0));
    assert!(!list_pauses(false, 4));
}

#[test]
fn boire_drinks_the_loss_since_the_last_drink_at_least_100_ml() {
    let mut run = Sortie::new(rt_sac(&full_sac()), None, setup());
    run.start(false, [0.0, 0.0, 1_000.0]);
    let min = p().actions.boire_min_ml / 1_000.0;
    assert_eq!(min, 0.1);
    let l = run.drink_by_hand(min).unwrap();
    assert!(l >= min - 1e-9);
    for _ in 0..1_800 {
        run.step(manual([0.0, 0.0, 1_000.0], 3.0));
    }
    let loss = run.loss_since_drink_l();
    assert!(loss > min);
    let l = run.drink_by_hand(min).unwrap();
    let gorgee = p().hydratation.gorgee_ml / 1_000.0;
    assert!(l >= loss - 1e-9 && l < loss + gorgee + 1e-9, "{l} {loss}");
    assert!(run.loss_since_drink_l() < 1e-9);
    // In pause: refused.
    run.pause();
    assert!(run.drink_by_hand(min).is_err());
}

// --- 1.9 multiplayer, bilan (AC 27, 28) ---------------------------------------

#[test]
fn the_us24_packet_carries_no_destination() {
    use crate::multiplayer::packet::{decode, encode, Body, Packet, Pose};
    use crate::multiplayer::PlayMode;
    let pk = Packet {
        id: "abc".into(),
        body: Body::Position(Pose {
            seq: 3,
            t_ms: 1_000.0,
            x: 10.0,
            y: 20.0,
            heading_deg: 90.0,
            mode: PlayMode::TrailFree,
            replay_step: 0,
        }),
    };
    let text = encode(&pk);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 3, "{text}");
    assert_eq!(v["p"].as_array().unwrap().len(), 7);
    assert_eq!(decode(&text).unwrap(), pk);
}

#[test]
fn the_bilan_lists_destinations_steps_cancellations_and_manual_actions() {
    let mut g = Guide::default();
    let stop = |n: &str| Stop {
        pos: [0.0, 0.0],
        name: n.into(),
    };
    g.go(vec![stop("Lac de Cregüeña")], 100, 3_600.0, false);
    g.refine(4_000.0);
    g.note_manual(200, "Boire · 0,15\u{202f}L".into());
    g.go(
        vec![stop("Étang"), stop("Refuge de la Renclusa")],
        300,
        2_000.0,
        true,
    );
    g.set_ends(vec![500.0, 1_000.0]);
    assert_eq!(g.progress(600.0, 900), vec!["Étape 1 atteinte · Étang"]);
    assert_eq!(g.arrive(2_500).as_deref(), Some("Refuge de la Renclusa"));
    let b = g.bilan().unwrap();
    assert_eq!(b.rows.len(), 2);
    assert_eq!(b.rows[0].status, "remplacée");
    assert_eq!(b.rows[0].estimated_s, 4_000.0);
    let r = &b.rows[1];
    assert_eq!(r.realised_s, Some(2_200.0));
    assert!((r.gap_pct().unwrap() - 10.0).abs() < 1e-9);
    assert_eq!(b.header().as_deref(), Some("Vers Refuge de la Renclusa"));
    assert_eq!(b.cancels.len(), 1);
    assert_eq!(b.manual[0].1, "Boire · 0,15\u{202f}L (manuel)");
    let ev = b.events();
    assert!(ev
        .iter()
        .any(|e| e.2.starts_with("Destination fixée · Lac de Cregüeña")));
    assert!(ev
        .iter()
        .any(|e| e.2
            == "Arrivée · Refuge de la Renclusa · réalisé 37\u{202f}min · écart +10\u{202f}%"));
    // In the stored bilan and its screen.
    let mut run = Sortie::new(bare_rt(), None, Setup::default());
    run.start(false, [0.0, 0.0, 1_000.0]);
    for _ in 0..120 {
        run.step(manual([0.0, 0.0, 1_000.0], 2.0));
    }
    let stored = crate::sortie::bilan::build(&run, &crate::sortie::bilan::BilanContext::default())
        .unwrap()
        .with_destination(Some(b));
    assert_eq!(stored.name.as_deref(), Some("Vers Refuge de la Renclusa"));
    assert!(stored.events.iter().any(|e| e.key == "etape"));
    let back = crate::sortie::bilan::StoredBilan::from_json(&stored.to_json()).unwrap();
    assert!(back.destination.is_some());
    let html = crate::sortie::ui::bilan_markup(
        &stored,
        &[],
        crate::sortie::ui::Export::Ready,
        crate::sortie::ui::Axis::Distance,
    );
    for s in [
        "Destinations",
        "estimé",
        "réalisé",
        "écart",
        "(manuel)",
        "Étapes atteintes",
    ] {
        assert!(html.contains(s), "{s}");
    }
}

// --- markup --------------------------------------------------------------

#[test]
fn preview_card_toggle_line_slider_and_rail_markup() {
    use super::ui::*;
    let v = Preview {
        kicker: "APERÇU DE DESTINATION".into(),
        title: "Lac de Cregüeña · rive est".into(),
        duration: "1\u{202f}h\u{202f}12".into(),
        arrival: "arrivée ≈ 12:14 (heure simulée)".into(),
        has_trail: true,
        has_off: true,
        can_step: true,
        ..Preview::default()
    };
    let html = preview_markup(&v);
    for s in [
        "Aller ici",
        "Ajouter une étape",
        "hors sentier (ligne drapée)",
        "arrivée ≈ 12:14",
    ] {
        assert!(html.contains(s), "{s}");
    }
    let active = preview_markup(&Preview {
        active: true,
        go_disabled: Some("Crampons requis sur 1,2 km · absents du Sac".into()),
        nearest: true,
        ..v.clone()
    });
    assert!(active.contains("Remplacer la destination") && active.contains("disabled"));
    assert!(active.contains("Aller au plus près"));
    let refused = preview_markup(&Preview {
        refusal: Some("Lac : passage impossible".into()),
        ..v
    });
    assert!(refused.contains("Lac : passage impossible") && !refused.contains("Aller ici"));
    let t = toggle_markup(true, "×20");
    assert!(t.contains("AUTOPLAY ×20") && t.contains("Manuel"));
    assert!(toggle_markup(false, "×20").contains(">Autoplay<"));
    assert_eq!(
        line_text(None, "", "", false),
        "Destination : aucune · cliquez sur le terrain"
    );
    assert!(line_text(Some("Lac"), "", "", true).contains(KEPT_LINE));
    let s = slider_markup(&SliderView {
        target: 2,
        relance: false,
        actual: 2,
        bpm: Default::default(),
        relance_reason: Some("Souffle en recharge (18 %)"),
        jk_here: true,
        minus_hint: false,
    });
    assert_eq!(s.matches("data-ta=\"effort\"").count(), 6);
    assert!(s.contains("<kbd>J</kbd>") && s.contains("Souffle en recharge (18 %)"));
    assert_eq!(slider_head(2, false), "Effort · cible Z2");
    let r = rail_markup(&rail(&rail_base()), None);
    assert_eq!(r.matches("class=\"ar-btn").count(), 7);
    assert!(r.contains("Pas dans le Sac") && r.contains("aria-label=\"Boire · sans arrêt"));
}

// --- 1.4 / 1.5: a névé frozen at the departure (US-34 × US-35) -----------------

/// The C–E region of the World as a névé at 16°: soft in the warmth (the
/// « neige » row asks nothing below 20°), crampons once frozen (the
/// « gelé » row asks them above 15°).
const NEVE: crate::physio::materiel::Ground = crate::physio::materiel::Ground {
    winter: crate::physio::materiel::Winter::Neve,
    theta_deg: 16.0,
};

fn on_neve(x: f64, y: f64) -> bool {
    (100.0..=500.0).contains(&x) && (480.0..=520.0).contains(&y)
}

/// The World with the névé, read with the weather `wx` (`None`: the
/// router before the fix, blind to the weather).
struct NeveWorld {
    wx: Option<crate::sortie::meteo::WxAt>,
}

impl Terrain for NeveWorld {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        World.height(x, y)
    }

    fn water(&self, x: f64, y: f64) -> bool {
        World.water(x, y)
    }

    fn surface(&self, x: f64, y: f64) -> Surface {
        if on_neve(x, y) {
            Surface::Snow
        } else {
            Surface::Normal
        }
    }

    fn need(&self, x: f64, y: f64) -> Need {
        match (on_neve(x, y), self.height(x, y)) {
            (true, Some(h)) => need_now(NEVE, h, self.wx.as_ref()),
            _ => Need::None,
        }
    }
}

/// −6 °C at 1 000 m, dry: every névé of the World is frozen at the start.
fn cold() -> crate::weather::openmeteo::CellValues {
    let mut v = ScenarioId::BeauFroid.scenario().values;
    v.time_s = 1_796_983_200;
    v.t_c = -6.0;
    v.elevation_m = 1_000.0;
    v.recent_precip_mm = 0.0;
    v.recent_snow_cm = 0.0;
    v.precip_mm_h = 0.0;
    v.rain_mm_h = 0.0;
    v.snowfall_cm_h = 0.0;
    v
}

/// The route to just east of the névé and its instant simulation in the
/// cold, without crampons in the Sac, the router reading `wx`.
fn neve_case(wx: Option<crate::sortie::meteo::WxAt>) -> (Outcome, EtaRun) {
    let f = fix();
    let world = NeveWorld { wx };
    let needs: Vec<Need> = {
        let g = &f.g;
        g.edges
            .iter()
            .map(|e| {
                let n = (e.length_m / 5.0).ceil() as usize;
                (0..=n)
                    .filter_map(|i| {
                        let s = (i as f64 * 5.0).min(e.length_m);
                        let mut acc = 0.0;
                        e.line.windows(2).find_map(|w| {
                            let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                            let hit = acc + l >= s;
                            let u = ((s - acc) / l.max(1e-9)).clamp(0.0, 1.0);
                            acc += l;
                            hit.then(|| {
                                world.need(
                                    w[0][0] + u * (w[1][0] - w[0][0]),
                                    w[0][1] + u * (w[1][1] - w[0][1]),
                                )
                            })
                        })
                    })
                    .max()
                    .unwrap_or(Need::None)
            })
            .collect()
    };
    let speed = piece_speed(&f.engine, 2, &Modifiers::default());
    let edge_need = |e: usize| needs[e];
    let travelled = HashSet::new();
    let ctx = Ctx {
        p: p(),
        graph: &f.g,
        costs: &f.costs,
        terrain: &world,
        speed: &speed,
        gear: Gear::default(),
        edge_need: &edge_need,
        travelled: &travelled,
        penalty: p().destination.penalite_deja_parcouru,
    };
    let o = route(&ctx, A, [550.0, 503.0]).expect("route");
    let mut prof = profile(&f, &[&o.plan]);
    prof.enrich_ground(&|x, y, _| {
        if on_neve(x, y) {
            NEVE
        } else {
            crate::physio::materiel::Ground::default()
        }
    });
    let weather = SimWeather::Fixed {
        values: cold(),
        source: Source::Scenario(ScenarioId::BeauFroid),
    };
    let mut rt = rt_sac(&full_sac());
    crate::sortie::sim::equip_gear(&mut rt, &crate::physio::materiel::MaterielSac::default());
    let run = Sortie::new(
        rt,
        None,
        Setup {
            weather: weather.clone(),
            ..setup()
        },
    );
    let mut eta = EtaRun::new(
        &run,
        Some(prof),
        [0.0, 0.0, 1_000.0],
        1_796_983_200.0,
        Some(weather),
        None,
    );
    eta.run_all();
    (o, eta)
}

#[test]
fn a_neve_frozen_at_the_departure_stopped_the_simulation_when_the_router_ignored_the_weather() {
    // The router blind to the weather (before the fix): across the névé,
    // which the run finds frozen → the ghost stops at its first metre.
    let (o, eta) = neve_case(None);
    assert!(o.notes.is_empty(), "{:?}", o.notes);
    assert_eq!(eta.total_s(), None);
    let st = eta.stop.clone().expect("stop");
    let a = st.alert.expect("alert");
    assert!(
        matches!(
            a.kind,
            crate::sortie::sim::AlertKind::GearMissing {
                missing: crate::physio::materiel::Missing::Crampons,
                in_sac: false,
                ..
            }
        ),
        "{:?}",
        a.kind
    );
    assert!(st.cursor_m < st.total_m);
    // The card says why, in French, at the scene time of the stop.
    let text = st.text();
    assert!(
        text.starts_with(
            "La simulation s’arrête : Bloqué · crampons requis (neige dure 16°) · s’arrête à "
        ),
        "{text}"
    );
    let c = crate::fantome::tz::paris_civil(1_796_983_200 + i64::from(st.after_s));
    assert!(
        text.ends_with(&format!(", à {}:{:02}", c.h, c.mi)),
        "{text}"
    );
    assert!(st.after_s > 0 && st.after_s == a.t_s - eta.from_s);
}

#[test]
fn the_router_reads_the_weather_of_the_departure_and_avoids_a_frozen_neve() {
    let wx = crate::sortie::meteo::WxAt::Cell(cold());
    // The need of the névé: none dry, crampons frozen.
    assert_eq!(need_now(NEVE, 1_050.0, None), Need::None);
    assert_eq!(need_now(NEVE, 1_050.0, Some(&wx)), Need::Crampons);
    let (o, eta) = neve_case(Some(wx));
    assert!(
        o.notes
            .iter()
            .any(|n| n.starts_with("Évite le glacier (pas de crampons) · +")),
        "{:?}",
        o.notes
    );
    assert!(o.blocked.is_none());
    // The simulation now arrives.
    let total = eta.total_s().unwrap_or_else(|| panic!("{:?}", eta.stop));
    assert!(f64::from(total) > o.plan.time_s);
    assert!(eta.stop.is_none());
}

#[test]
fn vetement_is_enabled_only_when_a_layer_can_change_and_its_list_keeps_working() {
    use super::ui::rail_markup;
    // A suggestion: enabled, the gesture written.
    let b = rail(&rail_base());
    let v = button(&b, Key::Vetement);
    assert!(v.enabled && v.list);
    assert_eq!(v.state, "arrêt 30\u{202f}s · mettre Veste");
    // Layers in the Sac, no suggestion: the ▾ list still puts one on or
    // takes one off → enabled, with its caret live.
    let listed = RailInput {
        layers: Some(None),
        ..rail_base()
    };
    let b = rail(&listed);
    let v = button(&b, Key::Vetement);
    assert!(v.enabled && v.list, "{v:?}");
    assert_eq!(v.state, LAYER_CHOOSE);
    assert_ne!(v.state, NO_LAYER_TO_CHANGE);
    let m = rail_markup(&b, None);
    let caret = m
        .split("<button")
        .find(|x| x.contains(r#"data-act="list" data-v="vetement""#))
        .expect("caret");
    assert!(!caret.contains("disabled"), "{caret}");
    let items = [("Veste".to_string(), "Mettre".to_string(), true)];
    let open = rail_markup(&b, Some(("vetement", &items)));
    assert!(open.contains("ar-list") && open.contains("Veste"), "{open}");
    // Nothing can change: disabled with the reason, never enabled with it.
    let none = RailInput {
        layers: Some(None),
        layer_choices: 0,
        ..rail_base()
    };
    let b = rail(&none);
    let v = button(&b, Key::Vetement);
    assert!(!v.enabled);
    assert_eq!(v.state, NO_LAYER_TO_CHANGE);
    // No layer in the Sac.
    let empty = RailInput {
        layers: None,
        layer_choices: 0,
        ..rail_base()
    };
    let v = rail(&empty);
    let v = button(&v, Key::Vetement);
    assert!(!v.enabled && v.state == "Aucune couche dans le Sac");
    // Whatever the input, an enabled Vêtement never says nothing can change.
    for layers in [None, Some(None), Some(Some(("Veste".to_string(), false)))] {
        for layer_choices in [0, 1] {
            let i = RailInput {
                layers: layers.clone(),
                layer_choices,
                ..rail_base()
            };
            let b = rail(&i);
            let v = button(&b, Key::Vetement);
            assert!(!(v.enabled && v.state == NO_LAYER_TO_CHANGE), "{v:?}");
        }
    }
}

/// US-33 (S-3a): the night banner after the sunset (or before the
/// sunrise), nothing in daylight; Paris civil times, French format.
#[test]
fn night_arrival_banner_after_sunset_only() {
    use super::ui::{night_arrival_text, preview_markup, Preview};
    // 12 Dec 2026, Paris = UTC+1: sunrise 07:52 (06:52 UTC), sunset 17:24
    // (16:24 UTC).
    let day = 1_797_033_600.0; // 2026-12-12 00:00 UTC
    let rise = day + 6.0 * 3600.0 + 52.0 * 60.0;
    let set = day + 16.0 * 3600.0 + 24.0 * 60.0;
    let late = day + 18.0 * 3600.0 + 40.0 * 60.0; // 19:40 Paris
    let text = night_arrival_text(late, Some((rise, set)), true).expect("night");
    assert_eq!(
        text,
        format!(
            "Arrivée de nuit · ~{}, coucher du soleil {} — prévoyez une frontale",
            crate::sun::format_hour_minute(19, 40),
            crate::sun::format_hour_minute(17, 24)
        )
    );
    // Simulated time: no « ~ ».
    assert!(night_arrival_text(late, Some((rise, set)), false)
        .unwrap()
        .starts_with(&format!(
            "Arrivée de nuit · {}",
            crate::sun::format_hour_minute(19, 40)
        )));
    // Daylight: nothing; one minute before the sunset still nothing.
    assert_eq!(
        night_arrival_text(day + 12.0 * 3600.0, Some((rise, set)), true),
        None
    );
    assert_eq!(
        night_arrival_text(set - 60.0, Some((rise, set)), true),
        None
    );
    // Before the sunrise: the sunrise is given.
    let dawn = night_arrival_text(day + 5.0 * 3600.0, Some((rise, set)), true).unwrap();
    assert!(dawn.contains("lever du soleil"), "{dawn}");
    assert!(
        dawn.contains(&crate::sun::format_hour_minute(7, 52)),
        "{dawn}"
    );
    // No ephemeris (polar): nothing.
    assert_eq!(night_arrival_text(late, None, true), None);
    // In the card: an amber status line.
    let v = Preview {
        title: "Pic".into(),
        duration: "6 h".into(),
        night: Some(text.clone()),
        ..Preview::default()
    };
    let html = preview_markup(&v);
    assert!(html.contains(r#"<p class="dc-night" role="status" data-night="1">"#));
    assert!(html.contains("prévoyez une frontale"));
    let html = preview_markup(&Preview {
        title: "Pic".into(),
        ..Preview::default()
    });
    assert!(!html.contains("dc-night"));
}
