//! US-36: seasons, proximity, passages, stops, the Sac's « Au refuge »
//! articles, the counters and the markup (natively testable criteria).

use super::arret::{duration_text, supply_s, water_s};
use super::au_refuge::{AuRefuge, AuRefugeDraft, AuRefugeSac, Mode, COLUMN, PREMIER};
use super::proximite::*;
use super::saisons::*;
use super::ui::*;
use crate::fantome::tz::paris_to_utc;
use crate::physio::params::Params;
use crate::physio::points_eau::RouteWater;
use crate::physio::sac::{Article, ArticleField, CarbKind};
use crate::refuges::{parse_refuges, RefugeKind};

pub const RENCLUSA: &str = "way/220270171";
pub const LLAUSET: &str = "way/390374444";
pub const PORTILLON: &str = "way/326817179";
pub const VENASQUE: &str = "way/1190012180";
pub const ARTIGA: &str = "way/188469292";

fn rp() -> &'static crate::physio::params::Refuges {
    &Params::v1().refuges
}

fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> f64 {
    paris_to_utc(y, mo, d, h, mi) as f64
}

fn etat(id: &str, kind: RefugeKind, t: f64) -> Etat {
    etat_v1(id, kind, t)
}

pub fn site(id: &str, name: &str, kind: RefugeKind, xy: [f64; 2]) -> RefugeSite {
    RefugeSite {
        id: id.into(),
        name: name.into(),
        kind,
        xy,
    }
}

// --- the seasons file ------------------------------------------------------

#[test]
fn seasons_file_parses_and_its_ids_exist_in_the_refuges_extract() {
    let s = Saisons::v1();
    assert_eq!(s.version, 1);
    assert_eq!(s.consulte_le, "2026-12-12");
    assert_eq!(s.refuges.len(), 4);
    assert_eq!(s.non_verifies.len(), 1);
    let extract = parse_refuges(include_str!(
        "../../../pyren3d-viewer/assets/refuges.geojson"
    ))
    .unwrap();
    for id in s
        .refuges
        .iter()
        .map(|l| l.osm_id.as_str())
        .chain(s.non_verifies.iter().map(|l| l.osm_id.as_str()))
    {
        let r = extract.iter().find(|r| r.id == id);
        assert!(r.is_some(), "{id} missing from refuges.geojson");
        assert!(
            matches!(r.unwrap().kind, RefugeKind::Garde | RefugeKind::Gite),
            "{id} is a guarded refuge or a gîte"
        );
    }
    // Every guarded refuge and gîte of the extract has a line or is listed
    // as not verified.
    for r in extract
        .iter()
        .filter(|r| matches!(r.kind, RefugeKind::Garde | RefugeKind::Gite))
    {
        assert!(
            s.line(&r.id).is_some() || s.non_verifies.iter().any(|n| n.osm_id == r.id),
            "{}",
            r.id
        );
    }
    // Sourced and dated, verbatim values.
    let renclusa = s.line(RENCLUSA).unwrap();
    assert_eq!(renclusa.regle, "toute_annee");
    assert_eq!(renclusa.sources[0].url, "https://renclusa.com/el-refugio/");
    assert_eq!(
        renclusa.sources[0].citation,
        "Está abierto y guardado durante todo el año"
    );
    let portillon = s.line(PORTILLON).unwrap();
    assert_eq!(portillon.periodes[0].debut, "2026-05-14");
    assert_eq!(portillon.periodes[0].fin, "2026-10-18");
    assert_eq!(portillon.annees_couvertes, vec![2026]);
    let venasque = s.line(VENASQUE).unwrap();
    assert_eq!(venasque.regle, "enveloppe_approx");
    assert_eq!(venasque.enveloppe.as_ref().unwrap().debut_mm_jj, "06-01");
    assert_eq!(venasque.enveloppe.as_ref().unwrap().fin_mm_jj, "10-15");
    assert!(s.line(ARTIGA).is_none());
    // The service hours of the file are the parameters' hypothesis.
    assert_eq!(s.hours(), Some((rp().service_debut_h, rp().service_fin_h)));
    assert_eq!((rp().service_debut_h, rp().service_fin_h), (7, 21));
}

#[test]
fn toute_annee_open_7_to_21_hors_horaires_outside() {
    let g = RefugeKind::Garde;
    // December 2026 (today): open 7 h – 21 h.
    assert_eq!(
        etat(RENCLUSA, g, at(2026, 12, 12, 10, 0)),
        Etat::Ouvert { jusqu_a_h: 21 }
    );
    assert_eq!(
        etat(RENCLUSA, g, at(2026, 12, 12, 22, 0)),
        Etat::HorsHoraires { ouvre_a_h: 7 }
    );
    assert_eq!(
        etat(LLAUSET, g, at(2026, 8, 1, 12, 0)),
        Etat::Ouvert { jusqu_a_h: 21 }
    );
    // 20:59:59 open, 21:00:00 sharp closed, 6:59 closed, 7:00 open.
    let nine = at(2026, 12, 12, 21, 0);
    assert!(matches!(etat(RENCLUSA, g, nine - 1.0), Etat::Ouvert { .. }));
    assert!(matches!(etat(RENCLUSA, g, nine), Etat::HorsHoraires { .. }));
    assert!(matches!(
        etat(RENCLUSA, g, at(2026, 12, 12, 6, 59)),
        Etat::HorsHoraires { .. }
    ));
    assert!(matches!(
        etat(RENCLUSA, g, at(2026, 12, 12, 7, 0)),
        Etat::Ouvert { .. }
    ));
    assert_eq!(
        Etat::Ouvert { jusqu_a_h: 21 }.pill(g),
        "Gardé · ouvert jusqu’à 21\u{202f}h"
    );
    assert_eq!(
        Etat::HorsHoraires { ouvre_a_h: 7 }.pill(g),
        "Hors horaires · ouvre à 7\u{202f}h"
    );
}

#[test]
fn periodes_open_inside_closed_outside_unverified_in_another_year() {
    let g = RefugeKind::Garde;
    assert!(matches!(
        etat(PORTILLON, g, at(2026, 7, 1, 12, 0)),
        Etat::Ouvert { .. }
    ));
    // Inclusive bounds.
    assert!(matches!(
        etat(PORTILLON, g, at(2026, 5, 14, 8, 0)),
        Etat::Ouvert { .. }
    ));
    assert!(matches!(
        etat(PORTILLON, g, at(2026, 10, 18, 20, 0)),
        Etat::Ouvert { .. }
    ));
    let closed = etat(PORTILLON, g, at(2026, 12, 12, 12, 0));
    assert_eq!(
        closed,
        Etat::Ferme {
            libelle: "du 14 mai au 18 octobre 2026".into()
        }
    );
    assert_eq!(closed.pill(g), "Fermé · gardé du 14 mai au 18 octobre 2026");
    assert!(matches!(
        etat(PORTILLON, g, at(2026, 10, 19, 12, 0)),
        Etat::Ferme { .. }
    ));
    assert_eq!(etat(PORTILLON, g, at(2027, 7, 1, 12, 0)), Etat::NonVerifie);
}

#[test]
fn enveloppe_approx_is_never_open() {
    let g = RefugeKind::Garde;
    assert_eq!(etat(VENASQUE, g, at(2026, 7, 15, 12, 0)), Etat::NonVerifie);
    assert_eq!(
        etat(VENASQUE, g, at(2031, 7, 15, 12, 0)),
        Etat::NonVerifie,
        "any year"
    );
    let closed = etat(VENASQUE, g, at(2026, 12, 12, 12, 0));
    assert_eq!(
        closed.pill(g),
        "Fermé · gardé de début juin à fin septembre/début octobre (selon conditions)"
    );
    assert!(matches!(
        etat(VENASQUE, g, at(2026, 10, 16, 12, 0)),
        Etat::Ferme { .. }
    ));
}

#[test]
fn no_line_is_unverified_and_cabanes_are_non_guarded() {
    assert_eq!(
        etat(ARTIGA, RefugeKind::Gite, at(2026, 12, 12, 12, 0)),
        Etat::NonVerifie
    );
    assert_eq!(
        etat(ARTIGA, RefugeKind::Gite, at(2026, 7, 12, 3, 0)),
        Etat::NonVerifie
    );
    assert_eq!(
        etat("way/1", RefugeKind::Garde, at(2026, 7, 12, 12, 0)),
        Etat::NonVerifie
    );
    assert_eq!(
        etat("way/850069362", RefugeKind::Cabane, at(2026, 7, 12, 12, 0)),
        Etat::NonGarde
    );
    assert_eq!(
        etat(RENCLUSA, RefugeKind::NonGarde, at(2026, 7, 12, 12, 0)),
        Etat::NonGarde
    );
    assert!(Etat::NonVerifie.usable() && !Etat::NonGarde.usable());
    assert_eq!(
        Etat::NonVerifie.pill(RefugeKind::Gite),
        "Ouverture non vérifiée"
    );
    assert_eq!(
        Etat::Ouvert { jusqu_a_h: 21 }.pill(RefugeKind::Gite),
        "Gîte · ouvert jusqu’à 21\u{202f}h"
    );
}

#[test]
fn source_line_names_the_file_and_the_consultation() {
    let s = Saisons::v1();
    assert_eq!(
        s.source_text(RENCLUSA),
        "saison : refuges-saisons.v1.json · source : Refugio de la Renclusa (site officiel), consulté le 12 déc. 2026"
    );
    assert!(s
        .source_text(ARTIGA)
        .starts_with("saison : refuges-saisons.v1.json · aucune période"));
}

// --- parameters and stops --------------------------------------------------

#[test]
fn parameters_are_named_hypotheses() {
    let p = Params::v1();
    let r = p.refuges;
    assert_eq!(
        (r.rayon_m, r.hysteresis_m, r.visible_m),
        (30.0, 40.0, 500.0)
    );
    assert_eq!((r.acces_eau_s, r.ravitaillement_s), (120.0, 480.0));
    assert_eq!((r.seuil_eau_autoplay, r.source_proche_m), (0.75, 100.0));
    for k in [
        "refuges_rayon",
        "refuges_arrets",
        "refuges_autoplay",
        "refuges_source",
        "refuges_horaires",
    ] {
        assert!(p.notes[k].contains("Hypothèse designer"), "{k}");
    }
    // The 20 s per container is the US-32 value, not a copy.
    assert_eq!(p.hydratation.remplissage_s_par_contenant, 20.0);
    assert!(!super::super::physio::params::PARAMS_JSON.contains("\"par_flasque_s\""));
}

#[test]
fn stop_durations_and_their_texts() {
    let p = Params::v1();
    assert_eq!(water_s(p, 2), 160.0);
    assert_eq!(supply_s(p, 2), 640.0);
    assert_eq!(supply_s(p, 0), 600.0);
    assert_eq!(duration_text(160.0), "2\u{202f}min\u{202f}40");
    assert_eq!(duration_text(640.0), "10\u{202f}min\u{202f}40");
    assert_eq!(duration_text(480.0), "8\u{202f}min");
    assert_eq!(duration_text(20.0), "20\u{202f}s");
}

// --- proximity and passages ------------------------------------------------

#[test]
fn proximity_enters_at_30_m_and_leaves_beyond_40_m() {
    let sites = vec![site(
        RENCLUSA,
        "Refugio de la Renclusa",
        RefugeKind::Garde,
        [0.0, 0.0],
    )];
    let mut near = Proximity::default();
    assert_eq!(near.update(rp(), &sites, [31.0, 0.0]), None);
    assert_eq!(
        near.update(rp(), &sites, [30.0, 0.0]),
        Some(Change::Entered(0))
    );
    assert_eq!(near.open(), Some(0));
    assert_eq!(near.update(rp(), &sites, [35.0, 0.0]), None, "hysteresis");
    assert_eq!(near.open(), Some(0));
    assert_eq!(near.update(rp(), &sites, [40.0, 0.0]), None);
    assert_eq!(
        near.update(rp(), &sites, [41.0, 0.0]),
        Some(Change::Left(0))
    );
    assert_eq!(near.open(), None);
    // Departure inside the radius: handled until the runner leaves.
    near.start_at(rp(), &sites, [5.0, 0.0]);
    assert!(near.departure && near.handled && near.open().is_none());
    near.update(rp(), &sites, [50.0, 0.0]);
    near.update(rp(), &sites, [10.0, 0.0]);
    assert_eq!(near.open(), Some(0), "the return of a loop");
    assert_eq!(near.entries, 2);
}

#[test]
fn route_passages_one_per_entry_at_the_nearest_metre() {
    let sites = vec![
        site(
            RENCLUSA,
            "Refugio de la Renclusa",
            RefugeKind::Garde,
            [500.0, 20.0],
        ),
        site("way/9", "Cabane", RefugeKind::Cabane, [800.0, 300.0]),
    ];
    // Out and back along y = 0.
    let mut pts = Vec::new();
    for k in 0..=1_000 {
        pts.push([k as f64, 0.0, k as f64]);
    }
    for k in 1..=1_000 {
        pts.push([1_000.0 - k as f64, 0.0, 1_000.0 + k as f64]);
    }
    let ps = route_passages(rp(), &pts, &sites);
    assert_eq!(ps.len(), 2, "aller and retour");
    assert!((ps[0].d - 500.0).abs() < 1e-9 && (ps[0].off_m - 20.0).abs() < 1e-9);
    assert!((ps[1].d - 1_500.0).abs() < 1e-9);
    assert!(!ps[0].departure);
    // Starting at the refuge: the first passage is the departure.
    let start: Vec<[f64; 3]> = pts
        .iter()
        .skip(500)
        .map(|q| [q[0], q[1], q[2] - 500.0])
        .collect();
    let ps = route_passages(rp(), &start, &sites);
    assert!(ps[0].departure && !ps.last().unwrap().departure);
}

#[test]
fn source_pointer_within_100_m() {
    let water = [[60.0, 0.0], [10.0, 200.0]];
    assert_eq!(
        source_near(rp(), [0.0, 0.0], &water, &[false, true]),
        Some((0, 60.0, false))
    );
    assert_eq!(
        source_near(rp(), [0.0, 0.0], &[[101.0, 0.0]], &[true]),
        None
    );
}

// --- AC2: the non-guarded card ---------------------------------------------

#[test]
fn cabane_card_has_no_action_and_points_to_the_source() {
    let s = site(
        "way/850069362",
        "Abrigo de la Besurta",
        RefugeKind::Cabane,
        [0.0, 0.0],
    );
    let e = s.etat(at(2026, 7, 1, 12, 0));
    let html = card_markup(&CardView {
        site: &s,
        etat: &e,
        dist_m: 12.0,
        source_line: String::new(),
        water_left_l: 0.2,
        capacity_l: 1.0,
        units: 2,
        articles: vec![],
        energy: None,
        deficit: None,
        source: Some(("Source".into(), 60.0, false)),
        water_s: 160.0,
        supply_s: 640.0,
        paused: false,
    });
    assert_eq!(card_kind(&s, &e), "non-garde");
    assert!(html.contains("Source à 60\u{202f}m · potabilité non garantie"));
    assert!(!html.contains("data-rv=\"water\"") && !html.contains("data-rv=\"supply\""));
}

// --- the Sac's « Au refuge » ------------------------------------------------

fn sandwich() -> AuRefuge {
    AuRefuge {
        nom: "Sandwich".into(),
        glucides_g_par_portion: 60.0,
        kind: CarbKind::Glucose,
        masse_g_par_portion: 180.0,
        quantite: 1,
        mode: Mode::SurPlace,
        cible: RENCLUSA.into(),
    }
}

#[test]
fn au_refuge_validation_invents_nothing() {
    // « Personnalisé »: blank, nothing filled in for the user.
    let d = AuRefugeDraft::personnalise();
    let errs = d.validate().unwrap_err();
    assert!(errs.iter().any(|(f, _)| *f == ArticleField::Nom));
    assert!(errs.iter().any(|(f, _)| *f == ArticleField::Glucides));
    assert!(errs.iter().any(|(f, _)| *f == ArticleField::Masse));
    assert_eq!(d.cible, PREMIER);
    // Copied from an article of the Sac: its typed values.
    let gel = Article {
        nom: "Gel".into(),
        glucides_g_par_portion: 25.0,
        kind: CarbKind::GlucoseFructose,
        masse_g_par_portion: 32.0,
        quantite: 6,
        copie: Default::default(),
    };
    let mut d = AuRefugeDraft::from_sac_article(&gel);
    d.mode = Mode::Emporte;
    d.cible = VENASQUE.into();
    let a = d.validate().unwrap();
    assert_eq!(
        (
            a.glucides_g_par_portion,
            a.masse_g_par_portion,
            a.kind,
            a.quantite
        ),
        (25.0, 32.0, CarbKind::GlucoseFructose, 1)
    );
    assert_eq!((a.mode, a.cible.as_str()), (Mode::Emporte, VENASQUE));
    // Typed with a decimal comma.
    let mut d = AuRefugeDraft::personnalise();
    d.article.nom = " Boisson sucrée ".into();
    d.article.glucides = "35,5".into();
    d.article.masse = "350".into();
    let a = d.validate().unwrap();
    assert_eq!(
        (a.nom.as_str(), a.glucides_g_par_portion),
        ("Boisson sucrée", 35.5)
    );
    // A bad target is refused.
    d.cible = "Renclusa".into();
    assert!(d.validate().is_err());
}

#[test]
fn au_refuge_storage_local_and_row_column() {
    let mut sac = AuRefugeSac::default();
    assert!(sac.row_value().is_null());
    sac.add(sandwich()).unwrap();
    let back = AuRefugeSac::from_local_json(&sac.to_local_json()).unwrap();
    assert_eq!(back, sac);
    assert!(AuRefugeSac::from_local_json("{\"version\":2,\"articles\":[]}").is_none());
    // Invalid entries are dropped.
    let v = serde_json::json!([
        {"nom":"","glucides_g_par_portion":60.0,"kind":"glucose","masse_g_par_portion":100.0,"quantite":1,"mode":"sur_place","cible":"premier"},
        {"nom":"Soupe","glucides_g_par_portion":20.0,"kind":"glucose","masse_g_par_portion":300.0,"quantite":1,"mode":"sur_place","cible":"premier"}
    ]);
    assert_eq!(AuRefugeSac::sanitise(Some(&v)).articles.len(), 1);
    // The row column.
    let mut row = serde_json::json!({"user_id": "u"});
    sac.add_to_row(&mut row);
    assert_eq!(COLUMN, "au_refuge");
    assert!(row[COLUMN].is_array());
    assert_eq!(AuRefugeSac::from_row(&row), Some(sac.clone()));
    assert_eq!(
        AuRefugeSac::from_row(&serde_json::json!({"user_id": "u"})),
        None
    );
    // The migration adds exactly this column, additively.
    let sql = include_str!("../../../../supabase/migrations/20261212120000_au_refuge.sql");
    assert!(sql.contains(&format!("add column if not exists\n  {COLUMN} jsonb")));
    assert!(sql.contains("drop constraint if exists sac_au_refuge_check"));
    assert!(!sql
        .lines()
        .any(|l| l.trim_start().to_lowercase().starts_with("grant")));
}

#[test]
fn catalogue_group_is_fed_by_the_us38_alimentation_entries() {
    // 36.1 C × US-38: the « Catalogue » group lists the verified, not
    // retired Alimentation entries of the US-38 catalogue (hidden while it
    // is not loaded: `catalogue: vec![]` below).
    let c = crate::catalogue::tests::shipped();
    let offered: Vec<&crate::catalogue::Entree> = c
        .offered(false)
        .filter(|e| e.categorie == crate::catalogue::Categorie::Alimentation)
        .collect();
    assert!(!offered.is_empty());
    let gel = offered.iter().find(|e| e.id == "maurten-gel-100").unwrap();
    let d = AuRefugeDraft::from_catalogue(gel).unwrap();
    assert_eq!(d.article.nom, "Maurten Gel 100");
    assert_eq!(d.article.glucides, "25");
    assert_eq!(d.article.masse, "40");
    assert_eq!(d.article.quantite, "1");
    assert_eq!(d.article.kind, CarbKind::GlucoseFructose);
    // `non_precise` is read as glucose only (D38-11).
    let bar = offered
        .iter()
        .find(|e| e.id == "clif-bar-chocolate-chip")
        .unwrap();
    assert_eq!(
        AuRefugeDraft::from_catalogue(bar).unwrap().article.kind,
        CarbKind::Glucose
    );
    // Another category is not offered there.
    let flask = c.get("salomon-soft-flask-500-42").unwrap();
    assert!(AuRefugeDraft::from_catalogue(flask).is_none());
    let mut sac = AuRefugeSac::default();
    sac.add(sandwich()).unwrap();
    let presets = vec![Article {
        nom: "Gel".into(),
        glucides_g_par_portion: 25.0,
        kind: CarbKind::Glucose,
        masse_g_par_portion: 32.0,
        quantite: 4,
        copie: Default::default(),
    }];
    let targets = vec![(RENCLUSA.to_string(), "Refugio de la Renclusa".to_string())];
    let html = au_refuge_section(&AuRefugeView {
        sac: &sac,
        presets: &presets,
        catalogue: offered.clone(),
        targets: &targets,
        form: None,
    });
    assert!(html.contains("Au refuge"));
    assert!(html.contains("Personnalisé"));
    assert!(html.contains("Articles du Sac") && html.contains("value=\"sac:0\""));
    assert!(html.contains(r#"<optgroup label="Catalogue">"#));
    assert!(html.contains(r#"value="cat:maurten-gel-100">Maurten Gel 100<"#));
    let hidden = au_refuge_section(&AuRefugeView {
        sac: &sac,
        presets: &presets,
        catalogue: vec![],
        targets: &targets,
        form: None,
    });
    assert!(!hidden.contains("Catalogue"), "hidden while not loaded");
    assert!(html.contains("Sandwich · 60\u{202f}g de glucides saisis · consommé sur place"));
    assert!(html.contains("Refugio de la Renclusa"));
    let mut d = AuRefugeDraft::personnalise();
    d.cible = RENCLUSA.into();
    let form = au_refuge_section(&AuRefugeView {
        sac: &sac,
        presets: &presets,
        catalogue: vec![],
        targets: &targets,
        form: Some(AuRefugeFormView {
            editing: None,
            draft: &d,
            errors: &[],
        }),
    });
    for id in [
        "sac-r-nom",
        "sac-r-glu",
        "sac-r-masse",
        "sac-r-qte",
        "sac-r-cible",
        "sac-rform",
    ] {
        assert!(form.contains(id), "{id}");
    }
    assert!(form.contains("Premier refuge gardé ouvert"));
    let panel = r#"<section class="sac-col sac-alim" aria-label="Alimentation"><h3>Alimentation</h3></section><section class="sac-col sac-eau"></section>"#;
    let with = add_to_food_column(panel, "<p>X</p>");
    assert!(
        with.contains("<h3>Alimentation</h3><p>X</p></section><section class=\"sac-col sac-eau\">")
    );
}

// --- counters ----------------------------------------------------------------

#[test]
fn eau_column_counts_sources_and_refuges_apart() {
    let r = RouteRefuges {
        open: vec!["Refugio de la Renclusa".into()],
        unverified: vec![],
        closed: vec![("Refuge de Vénasque".into(), at(2026, 12, 12, 16, 10))],
        depart: None,
    };
    let lines = route_water_lines(
        RouteWater {
            points: 2,
            non_guaranteed: 1,
        },
        &r,
    );
    assert_eq!(
        lines,
        vec![
            "Points d’eau sur l’itinéraire\u{a0}: 3 · 2 sources, 1 refuge".to_string(),
            "dont 1 source « potabilité non garantie »".to_string(),
            "Refuge de Vénasque\u{a0}: fermé à 16\u{202f}h\u{202f}10".to_string(),
        ]
    );
    let r = RouteRefuges {
        open: vec!["A".into()],
        unverified: vec!["Refugi dera Artiga de Lin".into()],
        ..RouteRefuges::default()
    };
    let lines = route_water_lines(
        RouteWater {
            points: 1,
            non_guaranteed: 1,
        },
        &r,
    );
    assert_eq!(
        lines[0],
        "Points d’eau sur l’itinéraire\u{a0}: 3 · 1 source, 2 refuges"
    );
    assert_eq!(
        lines[1],
        "dont 1 source « potabilité non garantie » · 1 refuge à ouverture non vérifiée"
    );
    let panel = r#"<h3 class="sac-h">Eau</h3><p class="sac-wroute">old</p><p>next</p>"#;
    let out = replace_route_water(
        panel,
        &lines,
        Some("Départ\u{a0}: refuge gardé · eau disponible"),
    );
    assert!(!out.contains("old") && out.contains("<p>next</p>"));
    assert!(out.contains("Départ\u{a0}: refuge gardé · eau disponible"));
    let s = site(RENCLUSA, "R", RefugeKind::Garde, [0.0, 0.0]);
    assert_eq!(
        depart_line(&s, &Etat::Ouvert { jusqu_a_h: 21 }).unwrap(),
        "Départ\u{a0}: refuge gardé · eau disponible"
    );
}

#[test]
fn decouvrir_counts_refuges_open_at_the_estimated_passage_and_badges() {
    let sites = vec![
        site(
            RENCLUSA,
            "Refugio de la Renclusa",
            RefugeKind::Garde,
            [1_000.0, 10.0],
        ),
        site(
            VENASQUE,
            "Refuge de Vénasque",
            RefugeKind::Garde,
            [2_000.0, -10.0],
        ),
        site(
            ARTIGA,
            "Refugi dera Artiga de Lin",
            RefugeKind::Gite,
            [3_000.0, 0.0],
        ),
        site("way/9", "Cabane", RefugeKind::Cabane, [1_500.0, 0.0]),
    ];
    let line = [[0.0, 0.0], [4_000.0, 0.0]];
    // 10:00, 4 h estimated: Renclusa passed at 11:00 (open).
    let r = route_refuges_of_line(rp(), &line, &sites, at(2026, 12, 12, 10, 0), 4.0 * 3_600.0);
    assert_eq!(r.open, vec!["Refugio de la Renclusa".to_string()]);
    assert_eq!(r.unverified, vec!["Refugi dera Artiga de Lin".to_string()]);
    assert_eq!(r.closed.len(), 1);
    assert_eq!(r.counted(), 2, "the cabane is no water point");
    assert!((r.closed[0].1 - at(2026, 12, 12, 12, 0)).abs() < 60.0);
    assert_eq!(
        discover_badge(&r),
        r#"<span class="dc-rv" title="Refuge gardé ouvert à l’heure de passage estimée">Ravitaillement possible&#8239;: Refugio de la Renclusa</span>"#
    );
    // Leaving at 19:30: Renclusa reached at 20:30 is open, at 21:30 closed.
    let r = route_refuges_of_line(rp(), &line, &sites, at(2026, 12, 12, 19, 30), 4.0 * 3_600.0);
    assert_eq!(r.open.len(), 1);
    let r = route_refuges_of_line(rp(), &line, &sites, at(2026, 12, 12, 20, 30), 4.0 * 3_600.0);
    assert!(r.open.is_empty() && discover_badge(&r).is_empty());
    assert_eq!(r.closed.len(), 2);
}
