//! US-38 acceptance criteria testable natively: the shipped file and its
//! validation, the search and the filters, the counters, the copies and
//! their storage, the update proposals, the usages, the drawer's markup,
//! the performance bound.

use super::sac::*;
use super::search::{compteur, garder_marques, query_words, Chip, Filtre, Index};
use super::ui::*;
use super::*;
use crate::physio::materiel::{evaluate, Class, Equip, GearRun, Ground, Item, Missing, Winter};
use crate::physio::sac::{planned_g_per_h, CarbKind, Sac, SacRow};
use crate::physio::thermique::TypeCouche;

/// The shipped catalogue (read under `cfg(test)` only: the wasm fetches
/// it at runtime).
pub(crate) const SHIPPED: &str =
    include_str!("../../../pyren3d-viewer/donnees/catalogue-equipements.v1.json");
pub(crate) const IDS: &str =
    include_str!("../../../pyren3d-viewer/donnees/catalogue-equipements.ids.txt");

pub(crate) fn shipped() -> Catalogue {
    Catalogue::parse(SHIPPED).expect("catalogue-equipements.v1.json")
}

/// A copy of `cat` at `revision` with `f` applied to every entry.
pub(crate) fn with_revision(cat: &Catalogue, revision: &str, f: impl Fn(&mut Entree)) -> Catalogue {
    let mut c = cat.clone();
    c.revision = revision.into();
    for e in &mut c.articles {
        f(e);
    }
    c
}

fn value() -> serde_json::Value {
    serde_json::from_str(SHIPPED).unwrap()
}

fn errors_of(v: &serde_json::Value) -> Vec<String> {
    validate(&v.to_string(), IDS)
}

/// Synthetic entries for the search criteria (« Näak », « Générique »).
fn synthetic() -> Catalogue {
    let text = r#"{
      "version_schema": 1, "revision": "2026-12-11", "avertissement": "Mention.",
      "x_libre": true,
      "articles": [
        {"id": "naak-ultra-energy-gel", "categorie": "alimentation", "marque": "Näak", "produit": "Ultra Energy Gel", "masse_g": 40,
         "verification": {"statut": "a_verifier"}, "x_note": 1,
         "alimentation": {"forme": "gel", "glucides_g": 25, "type_glucides": "non_precise"}},
        {"id": "generique-compote", "categorie": "alimentation", "marque": "Générique", "produit": "Compote en gourde", "masse_g": 90,
         "verification": {"statut": "verifie", "le": "2026-12-11"}, "source": {"type": "emballage", "url": "x", "consulte_le": "2026-12-11"},
         "alias": ["gel"],
         "alimentation": {"forme": "puree", "glucides_g": 12, "type_glucides": "non_precise"}},
        {"id": "aaa-gel", "categorie": "alimentation", "marque": "Aaa", "produit": "Gel", "masse_g": 30,
         "verification": {"statut": "verifie", "le": "2026-12-11"}, "source": {"type": "emballage", "url": "x", "consulte_le": "2026-12-11"},
         "alimentation": {"forme": "gel", "glucides_g": 20, "type_glucides": "glucose_seul"}},
        {"id": "old-gel", "categorie": "alimentation", "marque": "Old", "produit": "Gel", "masse_g": 30, "retire": true,
         "verification": {"statut": "verifie", "le": "2026-12-11"}, "source": {"type": "emballage", "url": "x", "consulte_le": "2026-12-11"},
         "alimentation": {"forme": "gel", "glucides_g": 20, "type_glucides": "glucose_seul"}},
        {"id": "futur", "categorie": "alimentation", "marque": "F", "produit": "Futur", "masse_g": 30,
         "verification": {"statut": "verifie", "le": "2026-12-11"},
         "alimentation": {"forme": "nouvelle_forme", "glucides_g": 20, "type_glucides": "autre_valeur"}}
      ]}"#;
    Catalogue::parse(text).unwrap()
}

fn ids(cat: &Catalogue, r: &[usize]) -> Vec<String> {
    r.iter().map(|&i| cat.articles[i].id.clone()).collect()
}

fn find(cat: &Catalogue, idx: &Index, q: &str, chip: Chip) -> Vec<String> {
    ids(
        cat,
        &idx.resultats(&Filtre {
            query: q,
            chip,
            marques: &[],
            recents: &[],
        }),
    )
}

// --- the shipped file ----------------------------------------------------

#[test]
fn the_shipped_catalogue_is_valid() {
    assert_eq!(validate(SHIPPED, IDS), Vec::<String>::new());
    let c = shipped();
    assert_eq!(c.ignored, 0);
    assert_eq!(c.articles.len(), 26);
    assert!(is_date(&c.revision));
    assert!(!c.avertissement.is_empty());
    // Every id of the registry is there, every entry is registered.
    for e in &c.articles {
        assert!(
            IDS.lines().any(|l| l.trim() == e.id),
            "{} not registered",
            e.id
        );
        assert!(e.copiable(), "{} copiable", e.id);
    }
    // 38.2 A: all verified today, so production offers every entry.
    assert_eq!(c.offered(false).count(), 26);
}

#[test]
fn validation_mirrors_the_verifier() {
    // Duplicate id.
    let mut v = value();
    let first = v["articles"][0].clone();
    v["articles"].as_array_mut().unwrap().push(first);
    assert!(errors_of(&v).iter().any(|e| e.contains("déjà présent")));
    // Disappeared id.
    let mut v = value();
    v["articles"]
        .as_array_mut()
        .unwrap()
        .retain(|a| a["id"] != "petzl-ride-45");
    assert!(errors_of(&v)
        .iter()
        .any(|e| e.contains("petzl-ride-45") && e.contains("disparu")));
    // A verified entry without source, or without date.
    let mut v = value();
    v["articles"][0].as_object_mut().unwrap().remove("source");
    assert!(errors_of(&v).iter().any(|e| e.contains("source")));
    let mut v = value();
    v["articles"][0]["verification"]
        .as_object_mut()
        .unwrap()
        .remove("le");
    assert!(errors_of(&v).iter().any(|e| e.contains("verification.le")));
    // A numeric clo without its origin is refused (D38-10).
    let mut v = value();
    let i = v["articles"]
        .as_array()
        .unwrap()
        .iter()
        .position(|a| a["categorie"] == "vetement")
        .unwrap();
    v["articles"][i]["vetement"]["clo"] = serde_json::json!(0.5);
    assert!(errors_of(&v).iter().any(|e| e.contains("clo_origine")));
    v["articles"][i]["vetement"]["clo_origine"] = serde_json::json!("fiche fabricant");
    assert!(errors_of(&v).is_empty(), "{:?}", errors_of(&v));
    // Unknown field (free `x_…` fields are allowed), bad version, bad id.
    let mut v = value();
    v["articles"][0]["prix"] = serde_json::json!(3);
    assert!(errors_of(&v).iter().any(|e| e.contains("prix")));
    let mut v = value();
    v["articles"][0]["x_prix_interne"] = serde_json::json!(3);
    assert!(errors_of(&v).is_empty());
    let mut v = value();
    v["version_schema"] = serde_json::json!(2);
    assert!(!errors_of(&v).is_empty());
    assert!(Catalogue::parse(&v.to_string()).is_err());
    let mut v = value();
    v["articles"][0]["id"] = serde_json::json!("Maurten Gel");
    assert!(errors_of(&v).iter().any(|e| e.contains(".id")));
    assert!(!validate("pas du json", IDS).is_empty());
}

#[test]
fn lenient_read_ignores_x_fields_skips_unknown_values_and_retire_hides() {
    let c = synthetic();
    assert_eq!(c.ignored, 1, "a future enum value is skipped, not fatal");
    assert_eq!(c.articles.len(), 4);
    // 38.2 A: `a_verifier` only in a preview build; `retire` never.
    let prod: Vec<_> = c.offered(false).map(|e| e.id.as_str()).collect();
    assert_eq!(prod, vec!["generique-compote", "aaa-gel"]);
    let preview: Vec<_> = c.offered(true).map(|e| e.id.as_str()).collect();
    assert_eq!(
        preview,
        vec!["naak-ultra-energy-gel", "generique-compote", "aaa-gel"]
    );
    assert!(preview_build("?catalogue=apercu", "pyrenees.example"));
    assert!(preview_build("?a=1&catalogue=apercu", "x"));
    assert!(preview_build("", "localhost"));
    assert!(!preview_build("?catalogue=prod", "pyrenees.example"));
    assert!(!preview_build("", "pyrenees.example"));
}

// --- search and filters ---------------------------------------------------

#[test]
fn search_folds_case_accents_and_punctuation_with_and_of_word_starts() {
    let s = synthetic();
    let si = Index::new(&s, true);
    assert_eq!(
        find(&s, &si, "naak", Chip::Tout),
        vec!["naak-ultra-energy-gel"]
    );
    assert_eq!(
        find(&s, &si, "NÄAK", Chip::Tout),
        vec!["naak-ultra-energy-gel"]
    );
    let c = shipped();
    let idx = Index::new(&c, false);
    assert_eq!(
        find(&c, &idx, "arcteryx", Chip::Tout),
        vec!["arcteryx-atom-hoody-homme", "arcteryx-beta-sl-jacket-homme"]
    );
    assert_eq!(
        find(&c, &idx, "arc'teryx beta", Chip::Tout),
        vec!["arcteryx-beta-sl-jacket-homme"]
    );
    assert_eq!(
        find(&c, &idx, "overstims", Chip::Tout),
        vec!["overstims-gel-antioxydant"]
    );
    // « sal 500 »: AND of word starts.
    let r = find(&c, &idx, "sal 500", Chip::Tout);
    assert_eq!(r, vec!["salomon-soft-flask-500-42"]);
    assert_eq!(
        c.get(&r[0]).unwrap().nom_copie(),
        "Salomon Soft Flask 500 ml"
    );
    assert!(find(&c, &idx, "salomon", Chip::Tout).len() == 2);
    assert!(find(&c, &idx, "salomon gel", Chip::Tout).is_empty(), "AND");
    // Word start only: « lomon » is not a start.
    assert!(find(&c, &idx, "lomon", Chip::Tout).is_empty());
    // Aliases and form / type.
    assert!(find(&c, &idx, "filtre", Chip::Tout).contains(&"katadyn-befree-0-6l".to_string()));
    assert!(find(&c, &idx, "puree", Chip::Tout)
        .contains(&"baouw-puree-energetique-mangue-passion-gingembre".to_string()));
    assert!(find(&c, &idx, "crampons", Chip::Tout).len() >= 3);
    assert_eq!(
        query_words(" Arc’teryx  BÉTA "),
        vec!["arc", "teryx", "beta"]
    );
}

#[test]
fn order_is_relevance_then_alphabetical_generique_last_never_popularity() {
    let s = synthetic();
    let si = Index::new(&s, true);
    // « gel »: exact product word « Gel » (Aaa) before a word start, the
    // Générique (alias « gel ») last despite its relevance.
    let r = find(&s, &si, "gel", Chip::Tout);
    assert_eq!(r.last().unwrap(), "generique-compote");
    assert_eq!(r[0], "aaa-gel");
    // No query: alphabetical, Générique last.
    assert_eq!(
        find(&s, &si, "", Chip::Tout),
        vec!["aaa-gel", "naak-ultra-energy-gel", "generique-compote"]
    );
    // The shipped list without a query is alphabetical by « Marque Produit ».
    let c = shipped();
    let idx = Index::new(&c, false);
    let all = find(&c, &idx, "", Chip::Categorie(Categorie::Alimentation));
    let mut sorted = all.clone();
    sorted.sort_by_key(|id| crate::search::fold_name(&c.get(id).unwrap().ligne()));
    assert_eq!(all, sorted);
}

#[test]
fn category_single_brands_or_and_with_the_rest_and_exact_counter() {
    let c = shipped();
    let idx = Index::new(&c, false);
    let count = |q: &str, chip: Chip, m: &[String]| {
        idx.resultats(&Filtre {
            query: q,
            chip,
            marques: m,
            recents: &[],
        })
        .len()
    };
    let cat_n = |k: Categorie| c.articles.iter().filter(|e| e.categorie == k).count();
    assert_eq!(count("", Chip::Tout, &[]), 26);
    for k in Categorie::ALL {
        assert_eq!(count("", Chip::Categorie(k), &[]), cat_n(k));
    }
    // Brands: OR between them, AND with the category and the query.
    let pm: Vec<String> = vec!["Patagonia".into(), "Arc'teryx".into()];
    assert_eq!(count("", Chip::Categorie(Categorie::Vetement), &pm), 5);
    assert_eq!(count("", Chip::Categorie(Categorie::Alpinisme), &pm), 0);
    assert_eq!(count("atom", Chip::Categorie(Categorie::Vetement), &pm), 1);
    // Brand chips: present in the category, alphabetical.
    assert_eq!(
        idx.marques(Chip::Categorie(Categorie::Hydratation), &[]),
        vec!["HydraPak", "Katadyn", "Salomon"]
    );
    assert_eq!(
        idx.marques(Chip::Categorie(Categorie::Alpinisme), &[]),
        vec!["Black Diamond", "Petzl"]
    );
    let s = synthetic();
    assert_eq!(
        Index::new(&s, true).marques(Chip::Tout, &[]),
        vec!["Aaa", "Näak", "Générique"]
    );
    // A change of category drops the brands not present.
    let present = idx.marques(Chip::Categorie(Categorie::Hydratation), &[]);
    assert_eq!(
        garder_marques(&["Salomon".into(), "Patagonia".into()], &present),
        vec!["Salomon".to_string()]
    );
    assert_eq!(compteur(0), "Aucun résultat");
    assert_eq!(compteur(1), "1 résultat");
    assert_eq!(compteur(5), "5 résultats");
}

#[test]
fn seven_brand_chips_then_more() {
    let mut text = String::from(
        r#"{"version_schema":1,"revision":"2026-12-11","avertissement":"M","articles":["#,
    );
    for (k, m) in ["B", "A", "C", "D", "E", "F", "G", "H", "I", "J"]
        .iter()
        .enumerate()
    {
        if k > 0 {
            text.push(',');
        }
        text.push_str(&format!(
            r#"{{"id":"m{k}","categorie":"alimentation","marque":"{m}","produit":"P","masse_g":10,"verification":{{"statut":"verifie","le":"2026-12-11"}},"source":{{"type":"emballage","url":"x","consulte_le":"2026-12-11"}},"alimentation":{{"forme":"gel","glucides_g":5,"type_glucides":"glucose_seul"}}}}"#
        ));
    }
    text.push_str("]}");
    let c = Catalogue::parse(&text).unwrap();
    let idx = Index::new(&c, false);
    let marques = idx.marques(Chip::Tout, &[]);
    let results = idx.resultats(&Filtre {
        query: "",
        chip: Chip::Tout,
        marques: &[],
        recents: &[],
    });
    let sac = Sac::default();
    let mat = crate::physio::materiel::MaterielSac::default();
    let html = drawer_markup(&DrawerView {
        chargement: Chargement::Ready(&c),
        offered: 10,
        query: "",
        chip: Chip::Tout,
        marques: &marques,
        marques_on: &[],
        marques_open: false,
        results: &results,
        selected: None,
        preview: false,
        sac: &sac,
        materiel: &mat,
        undo: None,
        error: None,
    });
    assert_eq!(html.matches(r#"data-sac="cat-brand""#).count(), 7);
    assert!(html.contains("+ 3 ▾"));
    assert!(html.contains(r#"data-v="A""#) && !html.contains(r#"data-v="J""#));
}

#[test]
fn recents_are_local_twelve_most_recent_first() {
    let mut r: Vec<String> = Vec::new();
    for k in 0..15 {
        push_recent(&mut r, &format!("id-{k}"));
    }
    assert_eq!(r.len(), RECENTS_MAX);
    assert_eq!(r[0], "id-14");
    push_recent(&mut r, "id-5");
    assert_eq!(r[0], "id-5");
    assert_eq!(r.iter().filter(|x| *x == "id-5").count(), 1);
    assert_eq!(recents_from_json(&recents_to_json(&r)), r);
    assert_eq!(
        recents_from_json(r#"["a-b", 3, "Pas Un Id", "a-b", "c"]"#),
        vec!["a-b", "c"]
    );
    assert!(recents_from_json("pas du json").is_empty());
    // The chip lists them, most recent first.
    let c = shipped();
    let idx = Index::new(&c, false);
    let rec: Vec<String> = vec!["petzl-ride-45".into(), "maurten-gel-100".into()];
    let res = idx.resultats(&Filtre {
        query: "",
        chip: Chip::Recents,
        marques: &[],
        recents: &rec,
    });
    assert_eq!(ids(&c, &res), rec);
    assert_eq!(RECENTS_KEY, "pyren3d.catalogue.recents.v1");
}

// --- copies, counters, masses ----------------------------------------------

#[test]
fn copies_map_to_the_sac_lines() {
    let c = shipped();
    let rev = c.revision.clone();
    let gel = c.get("maurten-gel-160").unwrap().to_article(&rev).unwrap();
    assert_eq!(gel.nom, "Maurten Gel 160");
    assert_eq!(
        (
            gel.glucides_g_par_portion,
            gel.masse_g_par_portion,
            gel.kind
        ),
        (40.0, 65.0, CarbKind::GlucoseFructose)
    );
    assert_eq!(gel.copie.origine, Origine::Catalogue);
    let r = gel.copie.reference.as_ref().unwrap();
    assert_eq!(
        (r.id.as_str(), r.revision.as_str(), r.statut),
        ("maurten-gel-160", rev.as_str(), Statut::Verifie)
    );
    // D38-11: `non_precise` is glucose only (the 60 g/h cap).
    let bar = c
        .get("clif-bar-chocolate-chip")
        .unwrap()
        .to_article(&rev)
        .unwrap();
    assert_eq!(bar.kind, CarbKind::Glucose);
    assert_eq!(bar.nom, "Clif Bar");
    let sis = c
        .get("sis-go-isotonic-energy-gel-60ml")
        .unwrap()
        .to_article(&rev)
        .unwrap();
    assert_eq!(sis.kind, CarbKind::Glucose);
    // Containers: volume / 1000, empty mass, the filter flag.
    let f = c
        .get("salomon-soft-flask-500-42")
        .unwrap()
        .to_contenant(&rev)
        .unwrap();
    assert_eq!(
        (f.contenance_l, f.masse_vide_g, f.filtre),
        (0.5, Some(33.0), false)
    );
    let k = c
        .get("katadyn-befree-0-6l")
        .unwrap()
        .to_contenant(&rev)
        .unwrap();
    assert_eq!(
        (k.contenance_l, k.filtre, k.nom.as_str()),
        (0.6, true, "Katadyn BeFree 0,6 L")
    );
    // Layers: ISO 9920 type, clo of the type (D38-10), windproof.
    let h = c
        .get("patagonia-houdini-homme")
        .unwrap()
        .to_couche(&rev)
        .unwrap();
    assert_eq!(h.type_couche, TypeCouche::Veste);
    assert_eq!(h.clo, None);
    assert!(h.clo_is_default());
    assert!(h.coupe_vent && !h.impermeable);
    let b = c
        .get("arcteryx-beta-sl-jacket-homme")
        .unwrap()
        .to_couche(&rev)
        .unwrap();
    assert!(b.impermeable);
    // Gear: the row of its type, mass and usages.
    let (it, row) = c
        .get("petzl-leopard-flexlock")
        .unwrap()
        .to_item_sac(&rev)
        .unwrap();
    assert_eq!(it, Item::Crampons);
    assert!(row.emporte && (row.masse_kg - 0.445).abs() < 1e-12);
    let u = row.usages.unwrap();
    assert!(u.neve && u.glacier && !u.pente_raide);
    assert_eq!(row.nom.as_deref(), Some("Petzl Leopard"));
    let (bi, _) = c
        .get("black-diamond-distance-carbon-z-120")
        .unwrap()
        .to_item_sac(&rev)
        .unwrap();
    assert_eq!(bi, Item::Batons);
}

#[test]
fn counters_caps_removal_and_undo() {
    let c = shipped();
    let rev = c.revision.clone();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    let gel = c.get("maurten-gel-100").unwrap();
    for k in 1..=CAP_ALIMENTATION {
        assert_eq!(add_one(&mut sac, &mut mat, gel, &rev), Ok(k));
    }
    assert_eq!(add_one(&mut sac, &mut mat, gel, &rev), Err(ERR_CAP), "99");
    assert_eq!(sac.articles.len(), 1, "one line × 99");
    assert_eq!(sac.articles[0].quantite, 99);
    let flask = c.get("salomon-soft-flask-500-42").unwrap();
    for _ in 0..CAP_AUTRES {
        add_one(&mut sac, &mut mat, flask, &rev).unwrap();
    }
    assert_eq!(add_one(&mut sac, &mut mat, flask, &rev), Err(ERR_CAP), "9");
    let jacket = c.get("patagonia-houdini-homme").unwrap();
    for _ in 0..CAP_AUTRES {
        add_one(&mut sac, &mut mat, jacket, &rev).unwrap();
    }
    assert_eq!(count(&sac, &mat, jacket), 9);
    assert_eq!(add_one(&mut sac, &mut mat, jacket, &rev), Err(ERR_CAP));
    let crampons = c.get("petzl-irvis-leverlock-fil").unwrap();
    assert_eq!(add_one(&mut sac, &mut mat, crampons, &rev), Ok(1));
    assert_eq!(
        add_one(&mut sac, &mut mat, crampons, &rev),
        Err(ERR_CAP),
        "one row"
    );
    // « − »: one less; at 0 the line leaves, undoable.
    assert!(remove_one(&mut sac, &mut mat, gel).is_none());
    assert_eq!(count(&sac, &mat, gel), 98);
    sac.articles[0].quantite = 1;
    let r = remove_one(&mut sac, &mut mat, gel).expect("removed at 0");
    assert_eq!(r.nom(), "Maurten Gel 100");
    assert_eq!(count(&sac, &mat, gel), 0);
    undo(&mut sac, &mut mat, r);
    assert_eq!(count(&sac, &mat, gel), 1);
    assert_eq!(sac.articles[0].nom, "Maurten Gel 100", "back at its place");
    let r = remove_one(&mut sac, &mut mat, crampons).unwrap();
    assert!(!mat.crampons.emporte && mat.crampons.copie.reference.is_none());
    undo(&mut sac, &mut mat, r);
    assert!(mat.crampons.emporte && mat.crampons.nom.as_deref() == Some("Petzl Irvis"));
    assert!(undo_open(10.0, 14.9) && !undo_open(10.0, 15.0) && !undo_open(10.0, 9.0));
}

#[test]
fn mass_and_plan_are_the_copies_times_quantities_plus_water() {
    let c = shipped();
    let rev = c.revision.clone();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    let add = |sac: &mut Sac, mat: &mut _, id: &str, n: u32| {
        for _ in 0..n {
            add_one(sac, mat, c.get(id).unwrap(), &rev).unwrap();
        }
    };
    add(&mut sac, &mut mat, "maurten-gel-100", 4);
    add(&mut sac, &mut mat, "sis-go-isotonic-energy-gel-60ml", 2);
    add(&mut sac, &mut mat, "salomon-soft-flask-500-42", 2);
    add(&mut sac, &mut mat, "katadyn-befree-0-6l", 1);
    add(&mut sac, &mut mat, "patagonia-houdini-homme", 1);
    add(&mut sac, &mut mat, "petzl-leopard-flexlock", 1);
    // 4 × 40 + 2 × 60 food; 2 × 33 + 59 empty; 1,0 + 0,6 L water full;
    // 105 g layer; to the gram.
    let expected = 4.0 * 40.0 + 2.0 * 60.0 + 2.0 * 33.0 + 59.0 + 1_600.0 + 105.0;
    assert!((sac.mass_g() - expected).abs() < 1e-6, "{}", sac.mass_g());
    assert_eq!(mat.mass_g(), 445.0);
    assert_eq!(sac.carbs_g(), 4.0 * 25.0 + 2.0 * 22.0);
    assert_eq!(planned_g_per_h(sac.carbs_g(), Some(2.0)), Some(72.0));
    assert!(sac.has_multi());
}

#[test]
fn copies_are_stored_and_identical_after_reload_old_sacs_still_load() {
    let c = shipped();
    let rev = c.revision.clone();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    for id in [
        "maurten-gel-100",
        "katadyn-befree-1-0l",
        "patagonia-nano-puff-jacket-homme",
        "petzl-summit-evo-52",
    ] {
        add_one(&mut sac, &mut mat, c.get(id).unwrap(), &rev).unwrap();
    }
    // Visitor: localStorage.
    let back = Sac::from_local_json(&sac.to_local_json()).unwrap();
    assert_eq!(back, sac);
    let local = sac.to_local_json();
    assert!(local.contains(r#""origine":"catalogue""#));
    assert!(local.contains(
        r#""reference":{"id":"maurten-gel-100","revision":"2026-12-12","statut":"verifie"}"#
    ));
    let mback =
        crate::physio::materiel::MaterielSac::from_local_json(&mat.to_local_json()).unwrap();
    assert_eq!(mback, mat);
    // Account: the row (same JSON, read back sanitised).
    let row = SacRow::new("u1", &sac).to_json_with(true, true);
    assert_eq!(SacRow::sac_from_json(&row).unwrap(), sac);
    let mut r = serde_json::json!({});
    crate::physio::materiel::add_to_row(&mut r, &mat);
    assert_eq!(
        crate::physio::materiel::MaterielSac::from_row(&r).unwrap(),
        mat
    );
    // The gear row stays within the column's 4 KiB bound (migration).
    assert!(
        mat.to_value().to_string().len() < 1_024,
        "{}",
        mat.to_value()
    );
    // A Sac saved before US-38: every line « Personnalisé », same JSON out.
    let old = r#"{"version":1,"articles":[{"nom":"Gel","glucides_g_par_portion":25,"kind":"glucose","masse_g_par_portion":32,"quantite":2}],"rappel_actif":true,"duree_prevue_h":null,"contenants":[{"nom":"Flasque","contenance_l":0.5,"quantite":2,"masse_vide_g":30,"plein_au_depart":true}],"vetements":[]}"#;
    let s = Sac::from_local_json(old).unwrap();
    assert_eq!(s.articles[0].copie, Copie::default());
    assert!(!s.contenants[0].filtre);
    assert_eq!(
        etat(&s, &mat, Ligne::Article(0), Some(&c)),
        Etat::Personnalise
    );
    assert!(
        !s.to_local_json().contains("origine"),
        "nothing added to old lines"
    );
    let m = crate::physio::materiel::MaterielSac::from_value(
        &serde_json::json!({"crampons": {"emporte": true, "masse_kg": 0.9}}),
    );
    assert_eq!(m.crampons.usages, None);
    assert_eq!(m.usages().crampons, crate::physio::materiel::Usages::ALL);
}

#[test]
fn update_proposal_apply_keep_retired_and_modified() {
    let c = shipped();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    for _ in 0..3 {
        add_one(
            &mut sac,
            &mut mat,
            c.get("maurten-gel-100").unwrap(),
            &c.revision,
        )
        .unwrap();
    }
    add_one(
        &mut sac,
        &mut mat,
        c.get("petzl-ride-45").unwrap(),
        &c.revision,
    )
    .unwrap();
    let l = Ligne::Article(0);
    assert_eq!(etat(&sac, &mat, l, Some(&c)), Etat::Copie);
    assert_eq!(etat(&sac, &mat, l, None), Etat::Copie);
    // A newer revision with the same values: nothing to propose.
    let same = with_revision(&c, "2027-01-15", |_| {});
    assert_eq!(etat(&sac, &mat, l, Some(&same)), Etat::Copie);
    // Changed values: a proposal (state « Prête » only), nothing automatic.
    let newer = with_revision(&c, "2027-01-15", |e| {
        if e.id == "maurten-gel-100" {
            e.alimentation.as_mut().unwrap().glucides_g = 26.0;
        }
        if e.id == "petzl-ride-45" {
            e.masse_g = 240.0;
        }
    });
    let before = sac.clone();
    assert_eq!(etat(&sac, &mat, l, Some(&newer)), Etat::MiseAJour);
    assert_eq!(sac, before, "the Sac is never changed by a revision");
    let html = etat_markup(Etat::MiseAJour, &l.key(), true);
    assert!(
        html.contains("Valeurs mises à jour dans le catalogue")
            && html.contains("Appliquer")
            && html.contains("Garder")
    );
    assert!(
        etat_markup(Etat::MiseAJour, &l.key(), false).is_empty(),
        "never in a run"
    );
    // Appliquer: the new values, the quantity kept, the new revision.
    assert!(appliquer(&mut sac, &mut mat, l, &newer));
    assert_eq!(sac.articles[0].glucides_g_par_portion, 26.0);
    assert_eq!(sac.articles[0].quantite, 3);
    assert_eq!(
        sac.articles[0].copie.reference.as_ref().unwrap().revision,
        "2027-01-15"
    );
    assert_eq!(etat(&sac, &mat, l, Some(&newer)), Etat::Copie);
    // Garder: the values stay, no more proposal.
    let g = Ligne::Materiel(Item::Piolet);
    assert_eq!(etat(&sac, &mat, g, Some(&newer)), Etat::MiseAJour);
    assert!(garder(&mut sac, &mut mat, g, &newer.revision));
    assert_eq!(mat.piolet.masse_kg, 0.235);
    assert_eq!(etat(&sac, &mat, g, Some(&newer)), Etat::Copie);
    // Retired: stays in the Sac with « retiré du catalogue ».
    let retired = with_revision(&c, "2027-02-01", |e| e.retire = e.id == "maurten-gel-100");
    assert_eq!(etat(&sac, &mat, l, Some(&retired)), Etat::Retire);
    assert!(etat_markup(Etat::Retire, "a:0", true).contains("retiré du catalogue"));
    assert!(!Index::new(&retired, false)
        .resultats(&Filtre {
            query: "gel 100",
            chip: Chip::Tout,
            marques: &[],
            recents: &[]
        })
        .iter()
        .any(|&i| retired.articles[i].id == "maurten-gel-100"));
    // Edited by the user: « modifié », no proposal, no longer counted.
    let old = sac.articles[0].clone();
    let mut new = old.clone();
    new.masse_g_par_portion = 45.0;
    new.copie = Copie::default();
    edited_article(&old, &mut new);
    assert!(new.copie.modifie && new.copie.is_catalogue());
    sac.articles[0] = new;
    assert_eq!(etat(&sac, &mat, l, Some(&newer)), Etat::Modifie);
    assert_eq!(count(&sac, &mat, c.get("maurten-gel-100").unwrap()), 0);
    // Changing the quantity only is not a modification.
    let old = sac.articles[0].clone();
    let mut q = old.clone();
    q.copie = Copie::default();
    q.quantite = 7;
    let mut fresh = c
        .get("maurten-gel-100")
        .unwrap()
        .to_article(&c.revision)
        .unwrap();
    edited_article(&fresh.clone(), &mut fresh);
    assert!(!fresh.copie.modifie);
}

#[test]
fn usages_decide_good_gear_on_the_us34_matrix() {
    let c = shipped();
    let p = &crate::physio::params::Params::v1().materiel;
    let leopard = c.get("petzl-leopard-flexlock").unwrap().usages().unwrap();
    let irvis = c
        .get("petzl-irvis-leverlock-fil")
        .unwrap()
        .usages()
        .unwrap();
    let on = |cr: crate::physio::materiel::Usages| Equip {
        crampons: true,
        piolet: true,
        batons: false,
        usages: crate::physio::materiel::GearUsages {
            crampons: cr,
            piolet: crate::physio::materiel::Usages::ALL,
        },
    };
    let steep = Ground {
        winter: Winter::Glacier,
        theta_deg: 35.0,
    };
    let gentle = Ground {
        winter: Winter::Glacier,
        theta_deg: 15.0,
    };
    // A crampon without `pente_raide` does not lift the refusal on steep
    // ground; one with it does; both are fine on a gentle glacier.
    let i = evaluate(p, steep, None, on(leopard));
    assert_eq!(i.class, Class::Glacier);
    assert_eq!(i.missing, Some(Missing::Crampons));
    assert_eq!(evaluate(p, steep, None, on(irvis)).missing, None);
    assert_eq!(evaluate(p, gentle, None, on(leopard)).missing, None);
    // Typed rows and old Sacs: every usage (US-34 unchanged).
    let typed = evaluate(p, steep, None, on(crate::physio::materiel::Usages::ALL));
    assert_eq!(typed.missing, None);
    // The run's gear takes the usages of the Sac's copies.
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    add_one(
        &mut sac,
        &mut mat,
        c.get("petzl-leopard-flexlock").unwrap(),
        &c.revision,
    )
    .unwrap();
    let gear = GearRun::new(mat.clone());
    assert_eq!(gear.equip.usages.crampons, leopard);
    let mut g2 = GearRun::default();
    g2.follow(mat);
    assert_eq!(g2.equip.usages.crampons, leopard);
}

// --- the drawer -------------------------------------------------------------

fn drawer(c: &Catalogue, preview: bool, sac: &Sac, q: &str) -> String {
    let idx = Index::new(c, preview);
    let chip = Chip::Categorie(Categorie::Alimentation);
    let marques = idx.marques(chip, &[]);
    let results = idx.resultats(&Filtre {
        query: q,
        chip,
        marques: &[],
        recents: &[],
    });
    let mat = crate::physio::materiel::MaterielSac::default();
    drawer_markup(&DrawerView {
        chargement: Chargement::Ready(c),
        offered: idx.len(),
        query: q,
        chip,
        marques: &marques,
        marques_on: &[],
        marques_open: false,
        results: &results,
        selected: Some(1),
        preview,
        sac,
        materiel: &mat,
        undo: Some("Clif Bar"),
        error: None,
    })
}

#[test]
fn drawer_is_neutral_and_complete() {
    let c = shipped();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    for _ in 0..4 {
        add_one(
            &mut sac,
            &mut mat,
            c.get("maurten-gel-100").unwrap(),
            &c.revision,
        )
        .unwrap();
    }
    let html = drawer(&c, false, &sac, "gel");
    assert!(html.contains(
        "Catalogue</p><p class=\"cat-sub\">rév. 2026-12-12 · 26 articles · marques sans logo"
    ));
    assert!(html.contains(r#"id="cat-q""#) && html.contains(r#"value="gel""#));
    assert!(
        html.contains("4 résultats"),
        "gels of the shipped catalogue"
    );
    for chip in [
        "Tout",
        "Alimentation",
        "Hydratation",
        "Vêtements",
        "Alpinisme",
        "Récents",
    ] {
        assert!(html.contains(&format!(">{chip}</button>")), "{chip}");
    }
    assert!(
        html.contains(r#"<span class="cat-n">4</span>"#),
        "« − 4 + »"
    );
    assert!(html.contains(PERSO));
    assert!(html.contains(KEYS_HINT));
    assert!(html.contains("is-sel") && html.contains(r#"aria-activedescendant="cat-r-1""#));
    assert!(html.contains("« Clif Bar » retiré du Sac") && html.contains("Annuler"));
    assert!(html.contains(&esc_txt(&c.avertissement)));
    // The tooltip: every value, the source URL as text, its date.
    assert!(html.contains("https://www.maurten.com/products/gel-100-box"));
    assert!(html.contains("consultée le 12/12/2026"));
    // Neutral: no link, image, price, rating, « recommandé ».
    for bad in ["<a ", "href", "<img", "€", "★", "recommandé", "populaire"] {
        assert!(!html.to_lowercase().contains(bad), "{bad}");
    }
    // 38.2: « à vérifier » only in a preview, and only for those entries.
    assert!(!html.contains("à vérifier"));
    let s = synthetic();
    assert!(drawer(&s, true, &Sac::default(), "").contains("à vérifier"));
    assert!(!drawer(&s, false, &Sac::default(), "").contains("à vérifier"));
    // Empty and offline states keep « Personnalisé ».
    let none = drawer(&c, false, &Sac::default(), "zzzz");
    assert!(none.contains("Aucun article ne correspond") && none.contains(PERSO));
    let off = drawer_markup(&DrawerView {
        chargement: Chargement::Failed,
        offered: 0,
        query: "",
        chip: Chip::Tout,
        marques: &[],
        marques_on: &[],
        marques_open: false,
        results: &[],
        selected: None,
        preview: false,
        sac: &sac,
        materiel: &mat,
        undo: None,
        error: None,
    });
    assert!(off.contains(OFFLINE) && off.contains(PERSO));
    // Key values of a row.
    let mg160 = valeurs(c.get("maurten-gel-160").unwrap());
    assert_eq!(
        mg160,
        "65\u{202f}g · 40\u{202f}g de glucides · glucose + fructose (1\u{a0}: 0,8)"
    );
    assert!(valeurs(c.get("clif-bar-chocolate-chip").unwrap())
        .contains("type non précisé → glucose seul"));
    assert_eq!(
        valeurs(c.get("katadyn-befree-0-6l").unwrap()),
        "59\u{202f}g · 0,6\u{202f}L · flasque filtrante · filtre"
    );
    assert_eq!(
        valeurs(c.get("petzl-leopard-flexlock").unwrap()),
        "445\u{202f}g · crampons · névé, glacier"
    );
}

fn esc_txt(t: &str) -> String {
    crate::sortie::ui::esc(t)
}

#[test]
fn panel_helpers_split_fill_and_hide() {
    let c = shipped();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    add_one(
        &mut sac,
        &mut mat,
        c.get("maurten-gel-100").unwrap(),
        &c.revision,
    )
    .unwrap();
    sac.add(crate::physio::sac::Article {
        nom: "Sandwich maison".into(),
        glucides_g_par_portion: 45.0,
        kind: CarbKind::Glucose,
        masse_g_par_portion: 150.0,
        quantite: 1,
        copie: Copie::default(),
    })
    .unwrap();
    add_one(
        &mut sac,
        &mut mat,
        c.get("petzl-leopard-flexlock").unwrap(),
        &c.revision,
    )
    .unwrap();
    let left = compact_markup(&sac, &mat, Some(&c), true);
    assert!(left.contains("Dans le Sac") && left.contains("valeurs copiées à l’ajout"));
    assert!(left.contains("Maurten Gel 100") && left.contains("Sandwich maison"));
    assert_eq!(
        left.matches("cat-pill is-perso").count(),
        1,
        "cyan pill for the typed one"
    );
    assert_eq!(left.matches(r#"data-sac="cat-open""#).count(), 4);
    assert!(left.contains("crampons · névé, glacier"));
    assert!(!left.contains("<!--cat:"));
    // The panel: the columns give way to the split.
    let panel = r#"<div class="sac-card"><div class="sac-cols">COLS</div><div class="iso">ISO</div><div class="sac-foot">FOOT</div></div>"#;
    let split = with_drawer(panel, "<L/>", "<D/>");
    assert_eq!(
        split,
        r#"<div class="sac-card"><div class="cat-split"><L/><D/></div><div class="sac-foot">FOOT</div></div>"#
    );
    // Placeholders filled, unknown ones dropped.
    let filled = fill_sac(
        "<p>a</p><!--cat:a:1--><!--cat:zz--><!--cat:m:piolet--><!--cat:a:9-->",
        &sac,
        &mat,
        Some(&c),
        true,
    );
    assert_eq!(
        filled,
        r#"<p>a</p><span class="cat-pills"><span class="cat-pill is-perso">Personnalisé</span></span>"#
    );
    // During a run every « + Ajouter » is hidden.
    let html = r#"<p>x</p><button type="button" class="sac-add" data-sac="add">+ Ajouter un article</button><button type="button" class="sac-add cat-add" data-sac="cat-open" data-v="alpinisme">+ Ajouter</button><button type="button" class="sac-btn">Boire</button>"#;
    assert_eq!(
        hide_add(html),
        r#"<p>x</p><button type="button" class="sac-btn">Boire</button>"#
    );
    assert!(
        add_mat_button(r#"<h3 class="sac-h">Matériel technique</h3>"#)
            .contains(r#"data-v="alpinisme""#)
    );
    assert_eq!(
        item_title(Item::Crampons, &mat),
        "Crampons (paire) · Petzl Leopard"
    );
    assert_eq!(add_category("wadd"), Some(Categorie::Hydratation));
    assert_eq!(
        Ligne::parse("m:piolet"),
        Some(Ligne::Materiel(Item::Piolet))
    );
    assert_eq!(
        Ligne::parse(&Ligne::Couche(3).key()),
        Some(Ligne::Couche(3))
    );
}

#[test]
fn the_sac_columns_carry_the_pills() {
    // The real columns leave a placeholder after each line's name.
    let c = shipped();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    add_one(
        &mut sac,
        &mut mat,
        c.get("maurten-gel-100").unwrap(),
        &c.revision,
    )
    .unwrap();
    let banner = crate::physio::sac_ui::Banner {
        line: String::new(),
        note: None,
        credit: false,
    };
    let view = crate::physio::sac_ui::PanelView {
        sac: &sac,
        run: None,
        banner: &banner,
        form: None,
        duration: crate::physio::sac_ui::DurationView::Field {
            text: "",
            error: None,
        },
        storage: "",
        message: None,
        start: crate::physio::sac_ui::StartFrom::View,
        blank_dynamic: true,
    };
    let html = crate::physio::sac_ui::panel_markup(
        &crate::physio::params::Params::v1().alimentation,
        &view,
    );
    assert!(html.contains("<!--cat:a:0-->"));
    assert!(html.contains("Valeurs du catalogue"));
}

// --- performance ------------------------------------------------------------

#[test]
fn filtering_1000_entries_per_keystroke_is_fast() {
    // 1 000 synthetic entries, 8 brands; a keystroke = one `resultats` call.
    let mut text = String::from(
        r#"{"version_schema":1,"revision":"2026-12-12","avertissement":"M","articles":["#,
    );
    let brands = [
        "Maurten",
        "Näak",
        "Arc'teryx",
        "Salomon",
        "Petzl",
        "Overstim.s",
        "HydraPak",
        "Générique",
    ];
    for k in 0..1_000 {
        if k > 0 {
            text.push(',');
        }
        text.push_str(&format!(
            r#"{{"id":"e{k}","categorie":"alimentation","marque":"{}","produit":"Produit énergétique {k}","variante":"sachet {} g","alias":["gel","barre"],"masse_g":40,"verification":{{"statut":"verifie","le":"2026-12-12"}},"source":{{"type":"emballage","url":"x","consulte_le":"2026-12-12"}},"alimentation":{{"forme":"gel","glucides_g":25,"type_glucides":"glucose_fructose"}}}}"#,
            brands[k % brands.len()],
            k % 90
        ));
    }
    text.push_str("]}");
    let c = Catalogue::parse(&text).unwrap();
    let idx = Index::new(&c, false);
    assert_eq!(idx.len(), 1_000);
    let marques = ["Näak".to_string(), "Salomon".to_string()];
    let keys = [
        "p",
        "pr",
        "pro",
        "prod",
        "produit",
        "produit 4",
        "produit 42",
        "sal 5",
        "naak",
        "arcteryx",
    ];
    let start = std::time::Instant::now();
    let mut found = 0;
    let rounds = 10;
    for _ in 0..rounds {
        for q in keys {
            for m in [&marques[..], &[]] {
                found += idx
                    .resultats(&Filtre {
                        query: q,
                        chip: Chip::Tout,
                        marques: m,
                        recents: &[],
                    })
                    .len();
            }
        }
    }
    let per = start.elapsed().as_secs_f64() * 1_000.0 / (rounds * keys.len() * 2) as f64;
    assert!(found > 0);
    eprintln!("catalogue: filtering 1 000 entries: {per:.3} ms per keystroke");
    // Generous bound (debug build, any CI machine): the 5 ms target is
    // measured in release (docs/catalogue.md).
    assert!(per < 100.0, "{per} ms");
}

#[test]
fn migration_widens_only_the_gear_bound() {
    let sql = include_str!("../../../../supabase/migrations/20261212150000_catalogue.sql");
    assert!(sql.contains("drop constraint if exists sac_materiel_check"));
    assert!(sql.contains("pg_column_size(materiel) <= 4096"));
    for k in ["'crampons'", "'piolet'", "'batons'", "materiel is null or"] {
        assert!(sql.contains(k), "{k}");
    }
    let lower = sql.to_lowercase();
    for bad in [
        "grant ",
        "to anon",
        "policy",
        "insert ",
        "update public",
        "delete ",
        "drop column",
        "drop table",
    ] {
        assert!(!lower.contains(bad), "{bad}");
    }
    // Three catalogue copies fit the new bound (text well under 4 KiB).
    let c = shipped();
    let mut sac = Sac::default();
    let mut mat = crate::physio::materiel::MaterielSac::default();
    for id in [
        "petzl-vasak-leverlock-fil",
        "petzl-summit-evo-52",
        "black-diamond-distance-carbon-z-120",
    ] {
        add_one(&mut sac, &mut mat, c.get(id).unwrap(), &c.revision).unwrap();
    }
    let text = mat.to_value().to_string();
    assert!(text.len() > 600 && text.len() < 2_048, "{}", text.len());
}
