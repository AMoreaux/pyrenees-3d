//! US-34 acceptance criteria testable on the pure model: Sac mass and
//! `carried_kg` to the gram, persistence and migration, the matrix (T3
//! glacier 8°), the refusal thresholds per class, the précarious
//! progression and the demi-tour, the gestures, the classes, the
//! Découvrir badge and filter, the per-step budget.

use super::*;
use crate::physio::model::tests::athlete;
use crate::physio::model::{m_tech, Conditions, Engine, GaitKind, Modifiers, Surface};
use crate::physio::session::Realiste;
use crate::trails::Difficulty;
use crate::weather::ScenarioId;

pub(crate) fn p() -> &'static MParams {
    &Params::v1().materiel
}

pub(crate) fn sac_with(items: &[Item]) -> MaterielSac {
    let mut s = MaterielSac::default();
    for &i in items {
        s.get_mut(i).emporte = true;
    }
    s
}

fn g(winter: Winter, theta_deg: f64) -> Ground {
    Ground { winter, theta_deg }
}

fn on(crampons: bool, piolet: bool) -> Equip {
    Equip {
        crampons,
        piolet,
        batons: false,
        ..Equip::default()
    }
}

/// Weather at a point: `t` °C, wet ground or not, fresh snow or not.
fn wx(t_c: f64, wet: bool, fresh: bool) -> Option<Wx> {
    Some(Wx {
        t_c,
        wet_ground: wet || fresh,
        fresh_snow: fresh,
    })
}

// --- Sac ---------------------------------------------------------------

#[test]
fn sac_mass_and_carried_kg_to_the_gram() {
    let mut sac = MaterielSac::default();
    assert_eq!(sac.mass_g(), 0.0, "nothing carried by default");
    assert_eq!(
        (
            sac.crampons.masse_kg,
            sac.piolet.masse_kg,
            sac.batons.masse_kg
        ),
        (0.9, 0.5, 0.4),
        "proposed masses (designer hypotheses)"
    );
    sac.crampons.emporte = true;
    assert_eq!(sac.mass_g(), 900.0);
    sac.crampons.masse_kg = parse_mass_kg("0,873").unwrap();
    sac.piolet.emporte = true;
    sac.batons.emporte = true;
    assert_eq!(sac.mass_g(), 873.0 + 500.0 + 400.0);
    // `carried_kg` of the Réaliste rises by exactly the gear's mass.
    let mut rt = Realiste::new(Engine::new(athlete()));
    let before = rt.mods_now().carried_kg;
    rt.gear = Some(GearRun::new(sac));
    let after = rt.mods_now().carried_kg;
    assert!((after - before - 1.773).abs() < 1e-12, "{after}");
    // Worn or in hand, still carried.
    rt.gear.as_mut().unwrap().equip = on(true, true);
    assert!((rt.mods_now().carried_kg - after).abs() < 1e-12);
    // Masses validated: 0,01 … 3 kg, decimal comma.
    assert_eq!(parse_mass_kg("0,6 kg"), Ok(0.6));
    assert_eq!(parse_mass_kg("0"), Err(ERR_MASS));
    assert_eq!(parse_mass_kg("3,5"), Err(ERR_MASS));
    assert_eq!(parse_mass_kg("abc"), Err(ERR_MASS));
}

#[test]
fn local_copy_and_row_round_trip() {
    let mut sac = sac_with(&[Item::Crampons, Item::Batons]);
    sac.batons.masse_kg = 0.35;
    assert_eq!(
        MaterielSac::from_local_json(&sac.to_local_json()),
        Some(sac.clone())
    );
    assert_eq!(MaterielSac::from_local_json("{\"version\":9}"), None);
    assert_eq!(MaterielSac::from_local_json("pas du json"), None);
    // A broken mass falls back to the proposed one; unknown fields ignored.
    let dirty = serde_json::json!({"crampons": {"emporte": true, "masse_kg": -3}, "autre": 1});
    let back = MaterielSac::from_value(&dirty);
    assert!(back.crampons.emporte);
    assert_eq!(back.crampons.masse_kg, 0.9);
    // The row: added to the request, read back; missing column → None.
    let mut row = serde_json::json!({"user_id": "u1", "articles": []});
    add_to_row(&mut row, &sac);
    assert_eq!(MaterielSac::from_row(&row), Some(sac.clone()));
    assert_eq!(
        MaterielSac::from_row(&serde_json::json!({"user_id": "u1"})),
        None
    );
    assert_eq!(
        MaterielSac::from_row(&serde_json::json!({"materiel": null})),
        None
    );
    assert_eq!(sac.ext_list(), "crampons,batons");
    assert_eq!(MaterielSac::default().ext_list(), "");
}

#[test]
fn migration_column_matches_the_row() {
    let sql = include_str!("../../../../../supabase/migrations/20261212100000_materiel.sql");
    assert_eq!(COLUMN, "materiel");
    assert!(sql.contains(&format!("  {COLUMN} jsonb")));
    assert!(sql.contains("add column if not exists"));
    assert!(sql.contains("drop constraint if exists sac_materiel_check"));
    assert!(sql.contains("materiel is null or"));
    assert!(sql.contains("comment on column public.sac.materiel"));
    assert!(!sql.contains("to anon"));
    assert!(!sql.to_lowercase().contains("grant "));
    // The keys the app writes are the ones the constraint names.
    let v = MaterielSac::default().to_value();
    for k in ["crampons", "piolet", "batons"] {
        assert!(v.get(k).is_some() && sql.contains(&format!("'{k}'")), "{k}");
    }
    for k in ["emporte", "masse_kg"] {
        assert!(v["crampons"].get(k).is_some() && sql.contains(k), "{k}");
    }
    // A missing column is reported like the US-29 / US-31 ones.
    assert!(crate::physio::sac::missing_column(
        Some("PGRST204"),
        "Could not find the 'materiel' column of 'sac' in the schema cache",
        COLUMN
    ));
}

// --- classes ---------------------------------------------------------------

#[test]
fn classes_glacier_snow_frozen_and_verglas() {
    let m = p();
    assert_eq!(classify(m, g(Winter::Glacier, 5.0), None).0, Class::Glacier);
    // A glacier stays a glacier, frozen or not.
    assert_eq!(
        classify(m, g(Winter::Glacier, 5.0), wx(-5.0, true, true)).0,
        Class::Glacier
    );
    assert_eq!(
        classify(m, g(Winter::Neve, 5.0), wx(4.0, false, false)),
        (Class::Snow, Label::Neve)
    );
    // Frozen: T ≤ 0 °C and (snow or wet ground).
    assert_eq!(
        classify(m, g(Winter::Neve, 5.0), wx(0.0, false, false)),
        (Class::Frozen, Label::Neve)
    );
    assert_eq!(
        classify(m, g(Winter::None, 5.0), wx(-2.0, true, false)),
        (Class::Frozen, Label::Verglas)
    );
    assert_eq!(
        classify(m, g(Winter::None, 5.0), wx(-2.0, false, false)).0,
        Class::Dry,
        "dry ground does not freeze"
    );
    // Fresh snow above the isotherm counts as snow.
    assert_eq!(
        classify(m, g(Winter::None, 5.0), wx(1.0, true, true)),
        (Class::Snow, Label::NeigeFraiche)
    );
    assert_eq!(classify(m, g(Winter::None, 5.0), None).0, Class::Dry);
    // The weather at an altitude: 6,5 °C / 1 000 m, recent precipitation.
    let mut v = ScenarioId::BeauFroid.scenario().values;
    v.t_c = 3.0;
    v.elevation_m = 2_000.0;
    v.recent_precip_mm = 2.0;
    v.recent_snow_cm = 0.0;
    let low = wx_at(&v, 2_000.0);
    assert!(low.wet_ground && !low.fresh_snow && (low.t_c - 3.0).abs() < 1e-9);
    let high = wx_at(&v, 3_000.0);
    assert!((high.t_c - (3.0 - 6.5)).abs() < 1e-9);
    assert!(high.wet_ground, "the ground is wet (it snowed up there)");
    assert_eq!(
        classify(p(), g(Winter::None, 5.0), Some(high)).0,
        Class::Frozen
    );
}

#[test]
fn theta_is_the_steepest_slope_and_the_neve_follows_the_relief_rule() {
    // A plane rising 20 % to the north-east: θ = atan(|∇h|) whatever the
    // direction of the movement.
    let h = |x: f64, y: f64| Some(2_000.0 + 0.12 * x + 0.16 * y);
    let t = theta_at(0.0, 0.0, &h);
    assert!((t - 0.2f64.atan().to_degrees()).abs() < 1e-9, "{t}");
    // Off the DEM: 0.
    assert_eq!(theta_at(0.0, 0.0, &|_, _| None), 0.0);
    let none = AreaFlags::default();
    // A north-facing hollow at 3 000 m: a névé of the model.
    let bowl = |x: f64, y: f64| Some(3_000.0 + 0.25 * y + 0.01 * (x * x + y * y));
    assert!(neve_at(0.0, 0.0, &bowl, none));
    assert_eq!(ground_at(0.0, 0.0, &bowl, none, false).winter, Winter::Neve);
    // The same hollow at 1 500 m: no névé.
    let low = |x: f64, y: f64| Some(1_500.0 + 0.25 * y + 0.01 * (x * x + y * y));
    assert_eq!(ground_at(0.0, 0.0, &low, none, false).winter, Winter::None);
    // Glacier first, then the OSM snow surface; never on a lake.
    let glacier = AreaFlags {
        glacier: true,
        ..none
    };
    assert_eq!(
        ground_at(0.0, 0.0, &low, glacier, true).winter,
        Winter::Glacier
    );
    assert_eq!(ground_at(0.0, 0.0, &low, none, true).winter, Winter::Snow);
    let lake = AreaFlags {
        water: true,
        ..none
    };
    assert_eq!(ground_at(0.0, 0.0, &bowl, lake, true).winter, Winter::None);
    // The cache samples a 2 m cell once.
    let mut cache = GroundCache::default();
    let calls = std::cell::Cell::new(0);
    let sample = |x: f64, y: f64| {
        calls.set(calls.get() + 1);
        g(Winter::Glacier, x + y)
    };
    let a = cache.get(0.3, 0.4, &sample);
    let b = cache.get(1.9, 1.1, &sample);
    assert_eq!((a, calls.get()), (b, 1));
    cache.get(2.1, 0.0, &sample);
    assert_eq!(calls.get(), 2);
}

// --- the matrix ----------------------------------------------------------

/// The engine's speed with the matrix applied (as the run's step does).
fn speed(imp: &Impact, base_tech: f64, slope: f64) -> (f64, GaitKind, f64) {
    let e = Engine::new(athlete());
    let mods = Modifiers {
        v_max_mps: imp.v_max,
        walk_only: imp.walk_only,
        ..Modifiers::default()
    };
    let tech = base_tech + imp.extra_m_tech;
    let at = Conditions {
        slope,
        altitude_m: 2_800.0,
        m_tech: tech,
        moving: true,
    };
    let r = e.instant(&e.start(), e.reference_effort(), at, &mods);
    (r.speed_mps, r.gait, tech)
}

#[test]
fn t3_glacier_at_8_degrees_without_and_with_crampons() {
    let params = Params::v1();
    let t3 = m_tech(params, Some(Difficulty::T3), Surface::Normal);
    assert!((t3 - 1.10).abs() < 1e-12);
    let base = m_tech(params, Some(Difficulty::T3), Surface::Glacier);
    assert!((base - (t3 + 0.20)).abs() < 1e-12);
    let ground = g(Winter::Glacier, 8.0);
    // Without crampons: + 0,40, at most 0,6 m/s, no refusal below 10°.
    let without = evaluate(p(), ground, None, Equip::default());
    assert_eq!(without.need, Need::Slowed);
    assert!(!without.blocked());
    let (v, _, tech) = speed(&without, base, 0.0);
    assert!((tech - (t3 + 0.20 + 0.40)).abs() < 1e-12, "{tech}");
    assert!((tech - 1.70).abs() < 1e-12);
    assert!(v <= 0.6 + 1e-12 && v > 0.0, "{v}");
    // With crampons: the US-25 surface malus only, walking, ≤ 1,2 m/s.
    let with = evaluate(p(), ground, None, on(true, false));
    let (v, gait, tech) = speed(&with, base, 0.0);
    assert!((tech - (t3 + 0.20)).abs() < 1e-12, "{tech}");
    assert_eq!(gait, GaitKind::Walk);
    assert!(v <= 1.2 + 1e-12 && v > 0.6, "{v}");
    // Downhill too: the descent cap 5 m/s / m_tech no longer applies.
    let (v, gait, _) = speed(&with, base, -0.15);
    assert!(v <= 1.2 + 1e-12 && gait == GaitKind::Walk, "{v}");
    // The ratio of the costs is 1,70 / 1,30 before the caps.
    let raw = |tech: f64| {
        let e = Engine::new(athlete());
        e.speed_at(0.3, 0.0, 2_800.0, tech).v
    };
    assert!((raw(1.30) / raw(1.70) - 1.70 / 1.30).abs() < 0.02);
    // Crampons off snow and ice: + 0,15, same cap.
    let rock = evaluate(p(), g(Winter::None, 5.0), None, on(true, false));
    assert!((rock.extra_m_tech - 0.15).abs() < 1e-12);
    assert_eq!((rock.v_max, rock.walk_only), (Some(1.2), true));
    // Dry ground without gear: nothing (US-25 / US-30 unchanged).
    let dry = evaluate(p(), g(Winter::None, 35.0), None, Equip::default());
    assert_eq!(
        dry,
        Impact {
            theta_deg: 35.0,
            ..Impact::default()
        }
    );
}

#[test]
fn refusal_thresholds_per_class() {
    let blocked = |w: Winter, t: f64, x: Option<Wx>, e: Equip| evaluate(p(), g(w, t), x, e).missing;
    let none = Equip::default();
    // Without crampons: glacier > 10°, frozen > 15°, snow > 30°.
    assert_eq!(blocked(Winter::Glacier, 10.0, None, none), None);
    assert_eq!(
        blocked(Winter::Glacier, 10.5, None, none),
        Some(Missing::Crampons)
    );
    let cold = wx(-3.0, false, false);
    assert_eq!(blocked(Winter::Neve, 15.0, cold, none), None);
    assert_eq!(
        blocked(Winter::Neve, 15.5, cold, none),
        Some(Missing::Crampons)
    );
    let warm = wx(5.0, false, false);
    assert_eq!(blocked(Winter::Neve, 30.0, warm, none), None);
    assert_eq!(
        blocked(Winter::Neve, 30.5, warm, none),
        Some(Missing::Crampons)
    );
    // Snow is slowed only beyond 20°.
    assert_eq!(
        evaluate(p(), g(Winter::Neve, 19.0), warm, none).need,
        Need::None
    );
    assert_eq!(
        evaluate(p(), g(Winter::Neve, 21.0), warm, none).need,
        Need::Slowed
    );
    let s = evaluate(p(), g(Winter::Neve, 21.0), warm, none);
    assert!((s.extra_m_tech - 0.30).abs() < 1e-12 && s.v_max == Some(0.6));
    // Beyond the piolet threshold without anything: both.
    assert_eq!(
        blocked(Winter::Glacier, 31.0, None, none),
        Some(Missing::Both)
    );
    // Crampons on, no piolet: > 30° (glacier, frozen), > 40° (snow).
    let c = on(true, false);
    assert_eq!(blocked(Winter::Glacier, 30.0, None, c), None);
    assert_eq!(
        blocked(Winter::Glacier, 30.5, None, c),
        Some(Missing::Piolet)
    );
    assert_eq!(blocked(Winter::Neve, 30.5, cold, c), Some(Missing::Piolet));
    assert_eq!(blocked(Winter::Neve, 40.0, warm, c), None);
    assert_eq!(blocked(Winter::Neve, 40.5, warm, c), Some(Missing::Piolet));
    // Piolet in hand without crampons: the crampons are still missing.
    assert_eq!(
        blocked(Winter::Glacier, 35.0, None, on(false, true)),
        Some(Missing::Crampons)
    );
    // Both: no US-34 refusal up to 50° (and beyond: the US-22 rule).
    let both = on(true, true);
    for t in [10.5, 15.5, 30.5, 40.5, 49.9, 55.0] {
        for (w, x) in [
            (Winter::Glacier, None),
            (Winter::Neve, cold),
            (Winter::Neve, warm),
        ] {
            assert_eq!(blocked(w, t, x, both), None, "{w:?} {t}");
        }
    }
    // The 50° rule of US-22 stays prioritary: no gear lifts it.
    use crate::trail_mode::speed::tests::Plane;
    use crate::trail_mode::speed::{check_step, Blocked};
    let steep = Plane { deg: 55.0 };
    assert!(matches!(
        check_step(&steep, 0.0, 0.0, 0.0, 1.0, 0.0),
        Err(Blocked::Slope(_))
    ));
}

#[test]
fn demi_tour_and_precarious_progression() {
    let none = Equip::default();
    let cold = wx(-3.0, false, false);
    let ok_ground = evaluate(p(), g(Winter::None, 5.0), None, none);
    let steep_glacier = evaluate(p(), g(Winter::Glacier, 14.0), None, none);
    // From an open point, a step into a refused one is refused…
    assert!(!step_allowed(&ok_ground, &steep_glacier));
    // …and turning back is always possible.
    assert!(step_allowed(&steep_glacier, &ok_ground));
    // A freeze under the feet: not frozen in place; the runner may go
    // toward a gentler or equal slope, not a steeper one.
    let here = evaluate(p(), g(Winter::Neve, 20.0), cold, none);
    assert!(here.blocked() && here.precarious);
    assert!((here.extra_m_tech - 0.40).abs() < 1e-12 && here.v_max == Some(0.6));
    let gentler = evaluate(p(), g(Winter::Neve, 18.0), cold, none);
    let steeper = evaluate(p(), g(Winter::Neve, 22.0), cold, none);
    assert!(step_allowed(&here, &gentler));
    assert!(step_allowed(&here, &here));
    assert!(!step_allowed(&here, &steeper));
    // Frozen ground below the threshold: précarious, slowed, not refused.
    let low = evaluate(p(), g(Winter::None, 3.0), wx(-1.0, true, false), none);
    assert!(low.precarious && !low.blocked() && low.v_max == Some(0.6));
    // In crampons: no précarious progression.
    assert!(
        !evaluate(
            p(),
            g(Winter::None, 3.0),
            wx(-1.0, true, false),
            on(true, false)
        )
        .precarious
    );
}

// --- gestures ----------------------------------------------------------------

#[test]
fn gestures_stand_still_for_their_durations() {
    assert_eq!(Gesture::Chausser.duration_s(), 120.0);
    assert_eq!(Gesture::Dechausser.duration_s(), 60.0);
    assert_eq!(Gesture::SortirPiolet.duration_s(), 15.0);
    assert_eq!(Gesture::SortirBatons.duration_s(), 15.0);
    let mut gear = GearRun::new(sac_with(&[Item::Crampons, Item::Piolet, Item::Batons]));
    assert_eq!(
        gear.start(&[Gesture::Chausser, Gesture::SortirPiolet], false),
        Ok(135.0)
    );
    assert_eq!(gear.start(&[Gesture::SortirBatons], false), Err(ERR_BUSY));
    let mut k = 0;
    while gear.busy() {
        assert!(!gear.equip.piolet);
        gear.tick(1.0);
        k += 1;
        if k == 120 {
            assert!(gear.equip.crampons, "crampons on after 2 min");
        }
    }
    assert_eq!(k, 135);
    assert_eq!(gear.equip, on(true, true));
    assert_eq!(gear.log.len(), 2);
    assert_eq!((gear.log[1].at_s, gear.log[1].duration_s), (120.0, 15.0));
    // The piolet in hand stows the bâtons in the same gesture…
    let mut gear = GearRun::new(sac_with(&[Item::Piolet, Item::Batons]));
    gear.start(&[Gesture::SortirBatons], true).unwrap();
    gear.tick(15.0);
    assert!(gear.equip.batons);
    gear.start(&[Gesture::SortirPiolet], true).unwrap();
    gear.tick(15.0);
    assert!(gear.equip.piolet && !gear.equip.batons);
    // …the bâtons cannot come out with the piolet in hand…
    assert_eq!(gear.check(Gesture::SortirBatons), Err(ERR_STATE));
    // …and the autoplay takes them out again when it stows the piolet.
    gear.start(&[Gesture::RangerPiolet { batons: true }], true)
        .unwrap();
    gear.tick(15.0);
    assert!(!gear.equip.piolet && gear.equip.batons);
    // Not carried: no gesture.
    assert_eq!(gear.check(Gesture::Chausser), Err(ERR_NOT_CARRIED));
    // The labels of the buttons.
    assert_eq!(
        gestures_label(&[Gesture::Chausser]),
        "Chausser (2\u{a0}min)"
    );
    assert_eq!(
        gestures_label(&[Gesture::Dechausser]),
        "Déchausser (1\u{a0}min)"
    );
    assert_eq!(
        gestures_label(&[Gesture::Chausser, Gesture::SortirPiolet]),
        "Chausser et sortir le piolet · 2\u{a0}min\u{a0}15"
    );
    assert_eq!(left_text(72.0), "1:12");
    // Time in crampons.
    let mut gear = GearRun::new(sac_with(&[Item::Crampons]));
    gear.start(&[Gesture::Chausser], false).unwrap();
    for _ in 0..300 {
        gear.tick(1.0);
    }
    assert_eq!(gear.crampons_s, 180.0);
}

#[test]
fn texts_of_the_hud_and_the_pills() {
    let mut gear = GearRun::new(sac_with(&[Item::Crampons, Item::Piolet]));
    gear.equip.crampons = true;
    let imp = evaluate(p(), g(Winter::Glacier, 31.2), None, gear.equip);
    assert_eq!(
        status_line(&imp, &gear),
        "glacier · 31° · crampons aux pieds · piolet au sac"
    );
    let cold = evaluate(
        p(),
        g(Winter::Neve, 28.0),
        wx(-2.0, false, false),
        Equip::default(),
    );
    assert_eq!(
        status_line(&cold, &GearRun::default()),
        "névé (modèle) · 28° · gelé"
    );
    assert_eq!(
        block_title(Missing::Crampons, Class::Glacier, Label::Glacier, 14.2),
        "Crampons requis · glacier 14°"
    );
    assert_eq!(
        block_title(Missing::Piolet, Class::Snow, Label::Neve, 34.0),
        "Piolet requis · neige 34°"
    );
    assert_eq!(
        block_title(Missing::Crampons, Class::Frozen, Label::Neve, 18.0),
        "Crampons requis · neige dure 18°"
    );
    assert_eq!(
        approach_text(p(), Class::Glacier, Label::Glacier, Need::Crampons, 148.0),
        "Glacier dans 150\u{202f}m · crampons requis au-delà de 10°"
    );
    assert_eq!(
        absent_text(&[Item::Crampons]),
        "Pas de crampons dans le Sac · faites demi-tour"
    );
    let mut busy = GearRun::new(sac_with(&[Item::Crampons]));
    busy.start(&[Gesture::Chausser], false).unwrap();
    busy.tick(48.0);
    assert_eq!(
        status_line(&Impact::default(), &busy),
        "Chaussage · 1:12 restante · crampons au sac"
    );
}

// --- Découvrir --------------------------------------------------------------

#[test]
fn route_badges_filter_and_missing_gear() {
    let pts = |w: Winter, t: f64| {
        vec![
            RoutePoint {
                ground: g(Winter::None, 5.0),
                h: 2_200.0,
            },
            RoutePoint {
                ground: g(w, t),
                h: 3_100.0,
            },
        ]
    };
    let aneto = route_need(&pts(Winter::Glacier, 33.0), None);
    assert_eq!(aneto.badge(), Some("Crampons + piolet"));
    assert_eq!(
        route_need(&pts(Winter::Glacier, 14.0), None).badge(),
        Some("Crampons")
    );
    assert_eq!(route_need(&pts(Winter::Glacier, 6.0), None).badge(), None);
    // Only a freeze asks for crampons: « selon météo ».
    let mut v = ScenarioId::BeauFroid.scenario().values;
    v.t_c = 2.0;
    v.elevation_m = 2_000.0;
    v.recent_precip_mm = 3.0;
    let frozen = route_need(&pts(Winter::None, 18.0), Some(&v));
    assert_eq!(frozen.always, Need::None);
    assert_eq!(frozen.badge(), Some("Crampons selon météo"));
    assert_eq!(route_need(&pts(Winter::None, 18.0), None).badge(), None);
    // The strict filter.
    assert!(!GearFilter::Aucun.passes(aneto.max()));
    assert!(!GearFilter::Crampons.passes(aneto.max()));
    assert!(GearFilter::CramponsPiolet.passes(aneto.max()));
    assert!(GearFilter::Aucun.passes(Need::Slowed));
    // « Matériel manquant dans le Sac ».
    let html = super::super::materiel_ui::discover_badge_markup(aneto, &MaterielSac::default());
    assert!(html.contains("Crampons + piolet") && html.contains("Matériel manquant dans le Sac"));
    let full = sac_with(&[Item::Crampons, Item::Piolet]);
    let html = super::super::materiel_ui::discover_badge_markup(aneto, &full);
    assert!(!html.contains("Matériel manquant"));
    assert_eq!(
        aneto.missing_items(&sac_with(&[Item::Crampons])),
        vec![Item::Piolet]
    );
}

// --- budget ---------------------------------------------------------------------

/// Budget (US-32 step ≤ 0,03 ms): the matrix of one step — the weather at
/// the altitude and the evaluation at the runner plus five metres entered.
#[test]
fn matrix_evaluation_fits_the_step_budget() {
    let mut v = ScenarioId::BeauFroid.scenario().values;
    v.recent_precip_mm = 1.0;
    let grounds = [
        g(Winter::Glacier, 14.0),
        g(Winter::Neve, 22.0),
        g(Winter::None, 8.0),
        g(Winter::Snow, 35.0),
    ];
    let n = 20_000;
    let t0 = std::time::Instant::now();
    let mut acc = 0.0;
    for k in 0..n {
        for j in 0..6 {
            let gr = grounds[(k + j) % 4];
            let w = wx_at(&v, 2_500.0 + f64::from(j as u32) * 3.0);
            let imp = evaluate(p(), gr, Some(w), on(k % 2 == 0, false));
            acc += imp.extra_m_tech;
        }
    }
    let per_step_ms = t0.elapsed().as_secs_f64() * 1_000.0 / f64::from(n as u32);
    eprintln!("US-34 matrix per step: {per_step_ms:.5} ms ({acc:.1})");
    // Generous for a debug build on a shared machine; the release figure
    // is reported separately.
    assert!(per_step_ms < 0.03, "{per_step_ms} ms");
}
