//! The Catalogue drawer in the Sac (D38-3) and the per-line pills, as HTML
//! strings (the viewer paints them).
//!
//! * The drawer takes the right half of the Sac, the left half becomes the
//!   compact « Dans le Sac » list ([`with_drawer`]); header « Catalogue ·
//!   rév. … · n articles · marques sans logo », the search field with its
//!   result counter and ×, the category chips, the brand chips (7 then
//!   « + n ▾ »), the result rows (« + » or « − n + »; « à vérifier » in a
//!   preview build only), « + Personnalisé (saisie manuelle) » under the
//!   list and in the empty state, the catalogue's mention at the foot.
//! * Every value and the source are in the row's tooltip as plain text:
//!   the source URL is never a link (D38-9).
//! * Lines of the Sac: cyan « Personnalisé », « modifié », « retiré du
//!   catalogue », and in the state « Prête » only « Valeurs mises à jour
//!   dans le catalogue · Appliquer · Garder » ([`etat_markup`]), filled in
//!   the columns' placeholders `<!--cat:a:3-->` ([`fill`]).
//! * During a run every « + Ajouter » is hidden ([`hide_add`], D38-13).

use super::sac::{count, etat, lignes, Etat, Ligne};
use super::search::{compteur, Chip, MARQUES_VISIBLES};
use super::{Catalogue, Categorie, Entree, TypeGlucides};
use crate::physio::materiel::{Item, MaterielSac};
use crate::physio::params::Params;
use crate::physio::sac::Sac;
use crate::physio::sac_ui::{format_grams, format_mass};
use crate::sortie::text::comma;
use crate::sortie::ui::esc;

/// Id of the search field.
pub const SEARCH_ID: &str = "cat-q";
pub const OFFLINE: &str = "Catalogue indisponible hors ligne";
pub const LOADING: &str = "Chargement du catalogue…";
pub const KEYS_HINT: &str = "↑ ↓ choisir · Entrée\u{a0}: + 1 · Échap\u{a0}: fermer";
pub const PERSO: &str = "+ Personnalisé (saisie manuelle)";

fn num(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{:.0}", x.round())
    } else {
        let s = comma(x, 2);
        s.trim_end_matches('0').trim_end_matches(',').to_string()
    }
}

fn litres(ml: f64) -> String {
    format!(
        "{}\u{202f}L",
        comma(ml / 1_000.0, if ml % 100.0 == 0.0 { 1 } else { 2 })
    )
}

fn forme_label(f: &str) -> &str {
    match f {
        "puree" => "purée",
        other => other,
    }
}

fn type_label(t: &str) -> String {
    t.replace('_', " ")
}

fn date_fr(d: &str) -> String {
    let p: Vec<&str> = d.split('-').collect();
    match p.as_slice() {
        [y, m, j] => format!("{j}/{m}/{y}"),
        _ => d.to_string(),
    }
}

/// The type of carbohydrates with its ratio when known: « glucose +
/// fructose (1 : 0,8) », « type non précisé → glucose seul ».
pub fn glucides_text(b: &super::BlocAlimentation) -> String {
    match (b.type_glucides, b.ratio_glucose_fructose) {
        (TypeGlucides::GlucoseFructose, Some(r)) => format!(
            "glucose + fructose ({}\u{a0}: {})",
            num(r.glucose),
            num(r.fructose)
        ),
        (t, _) => t.label().to_string(),
    }
}

fn clo_type_text(t: &str) -> String {
    let v = &Params::v1().vetements;
    crate::physio::thermique::TypeCouche::parse(t)
        .map(|tc| {
            let clo = tc
                .default_clo(v)
                .map(|c| format!(" (clo du type {})", comma(c, 2)))
                .unwrap_or_default();
            format!("{}{clo}", tc.label())
        })
        .unwrap_or_else(|| type_label(t))
}

/// The key values of a result row: « 40 g · 25 g de glucides · glucose +
/// fructose (1 : 0,8) », « 33 g · 0,5 L · flasque », « 59 g · 0,6 L ·
/// flasque filtrante · filtre », « 105 g · externe · coupe-vent »,
/// « 445 g · crampons · névé, glacier ».
pub fn valeurs(e: &Entree) -> String {
    let mut v = vec![format_grams(e.masse_g)];
    if let Some(b) = &e.alimentation {
        v.push(format!("{} de glucides", format_grams(b.glucides_g)));
        v.push(glucides_text(b));
        if let Some(d) = b.dilution_ml {
            v.push(format!("dans {}\u{202f}ml d’eau", num(d)));
        }
    }
    if let Some(b) = &e.hydratation {
        v.push(litres(b.volume_ml));
        v.push(type_label(&b.type_contenant));
        if b.filtre() {
            v.push("filtre".into());
        }
    }
    if let Some(b) = &e.vetement {
        v.push(b.couche.replace("intermediaire", "intermédiaire"));
        if b.impermeable {
            v.push("imperméable".into());
        }
        if b.coupe_vent {
            v.push("coupe-vent".into());
        }
    }
    if let Some(b) = &e.alpinisme {
        v.push(type_label(&b.type_materiel).replace("batons", "bâtons"));
        if let Some(u) = e.usages() {
            v.push(u.text());
        }
    }
    v.join(" · ")
}

/// Every value, the source and its date, as plain text (the row's
/// tooltip; the URL is text, never a link).
pub fn infobulle(e: &Entree) -> String {
    let mut l = vec![format!("{} · {}", e.marque, e.produit)];
    if let Some(v) = &e.variante {
        l.push(format!("Variante : {v}"));
    }
    l.push(format!("Masse : {}", format_grams(e.masse_g)));
    if let Some(b) = &e.alimentation {
        l.push(format!("Forme : {}", forme_label(&b.forme)));
        l.push(format!(
            "Glucides par portion : {}",
            format_grams(b.glucides_g)
        ));
        l.push(format!("Type : {}", glucides_text(b)));
        if let Some(d) = b.dilution_ml {
            l.push(format!(
                "Dilution : {}\u{202f}ml (eau prise dans les contenants)",
                num(d)
            ));
        }
        if let Some(s) = b.sodium_mg {
            l.push(format!("Sodium : {}\u{202f}mg (affiché seulement)", num(s)));
        }
        if let Some(c) = b.cafeine_mg {
            l.push(format!(
                "Caféine : {}\u{202f}mg (affichée seulement)",
                num(c)
            ));
        }
    }
    if let Some(b) = &e.hydratation {
        l.push(format!("Type : {}", type_label(&b.type_contenant)));
        l.push(format!("Volume : {}", litres(b.volume_ml)));
        l.push("Masse à vide : la masse ci-dessus".into());
        if let Some(f) = &b.filtration {
            if !f.retient.is_empty() {
                l.push(format!("Retient : {}", f.retient.join(", ")));
            }
            if !f.ne_traite_pas.is_empty() {
                l.push(format!("Ne traite pas : {}", f.ne_traite_pas.join(", ")));
            }
            l.push("Potabilité jamais garantie".into());
        }
    }
    if let Some(b) = &e.vetement {
        l.push(format!("Couche : {} · zone : {}", b.couche, b.zone));
        l.push(format!(
            "Type ISO 9920 : {}",
            clo_type_text(&b.type_iso9920)
        ));
        match (b.clo, &b.clo_origine) {
            (Some(c), Some(o)) => l.push(format!("Clo : {} ({o})", comma(c, 2))),
            _ => l.push("Clo : celui du type ISO 9920".into()),
        }
        l.push(format!(
            "Imperméable : {} · coupe-vent : {}",
            if b.impermeable { "oui" } else { "non" },
            if b.coupe_vent { "oui" } else { "non" }
        ));
    }
    if let Some(b) = &e.alpinisme {
        l.push(format!(
            "Type : {}",
            type_label(&b.type_materiel).replace("batons", "bâtons")
        ));
        if let Some(u) = e.usages() {
            l.push(format!("Usages : {}", u.text()));
        }
        if let Some(m) = &b.materiau {
            l.push(format!("Matériau : {m}"));
        }
        if let Some(x) = b.longueur_cm {
            l.push(format!("Longueur : {}\u{202f}cm", num(x)));
        }
        if let Some(f) = &b.fixation {
            l.push(format!("Fixation : {f}"));
        }
    }
    if let Some(n) = &e.notes {
        l.push(format!("Note : {n}"));
    }
    match &e.source {
        Some(s) => {
            let mut t = format!("Source : {}", s.type_label());
            if let Some(u) = &s.url {
                t.push_str(&format!(" · {u}"));
            }
            if let Some(d) = &s.consulte_le {
                t.push_str(&format!(" · consultée le {}", date_fr(d)));
            }
            l.push(t);
        }
        None => l.push("Source : non renseignée".into()),
    }
    l.push(match (&e.verification.le, e.verifie()) {
        (Some(d), true) => format!("Vérifié le {}", date_fr(d)),
        _ => "À vérifier".into(),
    });
    l.join("\n")
}

/// The loading state of the catalogue.
#[derive(Clone, Copy, Debug)]
pub enum Chargement<'a> {
    Loading,
    /// Fetch failed (offline without cache).
    Failed,
    Ready(&'a Catalogue),
}

/// Everything the drawer shows.
#[derive(Clone, Copy, Debug)]
pub struct DrawerView<'a> {
    pub chargement: Chargement<'a>,
    /// Offered entries (decision 38.2).
    pub offered: usize,
    pub query: &'a str,
    pub chip: Chip,
    /// Brands of the chip's category, in order.
    pub marques: &'a [String],
    pub marques_on: &'a [String],
    pub marques_open: bool,
    /// Results, indices in `Catalogue::articles`, best first.
    pub results: &'a [usize],
    /// The row chosen with ↑ / ↓.
    pub selected: Option<usize>,
    pub preview: bool,
    pub sac: &'a Sac,
    pub materiel: &'a MaterielSac,
    /// « « X » retiré du Sac · Annuler » (5 s).
    pub undo: Option<&'a str>,
    pub error: Option<&'a str>,
}

fn row(v: &DrawerView<'_>, e: &Entree, k: usize) -> String {
    let n = count(v.sac, v.materiel, e);
    let cap = super::sac::cap(e);
    let pill = if !e.verifie() && v.preview {
        r#"<span class="cat-pill is-check">à vérifier</span>"#
    } else {
        ""
    };
    let ligne = esc(&e.ligne());
    let ctl = if n == 0 {
        format!(
            r#"<button type="button" class="cat-plus" data-sac="cat-plus" data-v="{id}" aria-label="Ajouter {ligne}"{dis}>+</button>"#,
            id = esc(&e.id),
            dis = if e.copiable() {
                ""
            } else {
                r#" disabled title="Valeurs incomplètes : Personnalisé""#
            }
        )
    } else {
        format!(
            r#"<span class="cat-ctr"><button type="button" data-sac="cat-minus" data-v="{id}" aria-label="Retirer une unité de {ligne}">−</button><span class="cat-n">{n}</span><button type="button" data-sac="cat-plus" data-v="{id}" aria-label="Ajouter une unité de {ligne}"{dis}>+</button></span>"#,
            id = esc(&e.id),
            dis = if n >= cap {
                format!(r#" disabled title="Plafond : {cap}""#)
            } else {
                String::new()
            }
        )
    };
    let sel = v.selected == Some(k);
    format!(
        r#"<li class="cat-row{c}" id="cat-r-{k}" role="option" aria-selected="{sel}" data-id="{id}" title="{tip}"><div class="cat-rt"><p class="cat-name">{ligne}</p><p class="cat-meta">{meta}</p></div>{pill}{ctl}</li>"#,
        c = if sel { " is-sel" } else { "" },
        id = esc(&e.id),
        tip = esc(&infobulle(e)),
        meta = esc(&valeurs(e)),
    )
}

fn perso_line(with_keys: bool) -> String {
    format!(
        r#"<div class="cat-perso-line"><button type="button" class="cat-perso" data-sac="cat-perso">{PERSO}</button>{}</div>"#,
        if with_keys {
            format!(r#"<span class="cat-keys">{KEYS_HINT}</span>"#)
        } else {
            String::new()
        }
    )
}

/// The drawer (right half of the Sac).
pub fn drawer_markup(v: &DrawerView<'_>) -> String {
    let close = r#"<button type="button" class="sac-x cat-close" data-sac="cat-close" aria-label="Fermer le catalogue" title="Fermer (Échap)">×</button>"#;
    let cat = match v.chargement {
        Chargement::Ready(c) => c,
        Chargement::Loading | Chargement::Failed => {
            let text = if matches!(v.chargement, Chargement::Failed) {
                OFFLINE
            } else {
                LOADING
            };
            return format!(
                r#"<section class="cat-drawer" aria-label="Catalogue"><div class="cat-head"><p class="cat-title">Catalogue</p>{close}</div><p class="cat-empty" role="status">{text}</p>{perso}</section>"#,
                perso = perso_line(false)
            );
        }
    };
    let chips: String = Chip::ALL
        .iter()
        .map(|c| {
            format!(
                r#"<button type="button" class="cat-chip" role="radio" data-sac="cat-chip" data-v="{}" aria-checked="{}">{}</button>"#,
                c.key(),
                *c == v.chip,
                c.label()
            )
        })
        .collect();
    let shown = if v.marques_open {
        v.marques.len()
    } else {
        // The chips on stay visible even beyond the seventh.
        MARQUES_VISIBLES
    };
    let mut brands = String::new();
    for (i, m) in v.marques.iter().enumerate() {
        let on = v.marques_on.contains(m);
        if i >= shown && !on {
            continue;
        }
        brands.push_str(&format!(
            r#"<button type="button" class="cat-brand" data-sac="cat-brand" data-v="{m}" aria-pressed="{on}">{m}</button>"#,
            m = esc(m),
        ));
    }
    if v.marques.len() > MARQUES_VISIBLES {
        brands.push_str(&if v.marques_open {
            r#"<button type="button" class="cat-brand cat-more" data-sac="cat-brands-more" aria-expanded="true">moins ▴</button>"#.to_string()
        } else {
            format!(
                r#"<button type="button" class="cat-brand cat-more" data-sac="cat-brands-more" aria-expanded="false">+ {} ▾</button>"#,
                v.marques.len() - MARQUES_VISIBLES
            )
        });
    }
    let brands = if v.marques.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="cat-brands"><span class="cat-k">Marque</span>{brands}</div>"#)
    };
    let rows: String = v
        .results
        .iter()
        .enumerate()
        .filter_map(|(k, &i)| cat.articles.get(i).map(|e| row(v, e, k)))
        .collect();
    let list = if v.results.is_empty() {
        let text = if v.chip == Chip::Recents && v.query.trim().is_empty() {
            "Aucun article récent sur cet ordinateur."
        } else {
            "Aucun article ne correspond."
        };
        format!(r#"<p class="cat-empty">{text}</p>{}"#, perso_line(false))
    } else {
        format!(
            r#"<ul class="cat-list" id="cat-list" role="listbox" aria-label="Résultats">{rows}</ul>{}"#,
            perso_line(true)
        )
    };
    let undo = v
        .undo
        .map(|n| {
            format!(
                r#"<p class="cat-undo" role="status">« {} » retiré du Sac · <button type="button" class="cat-link" data-sac="cat-undo">Annuler</button></p>"#,
                esc(n)
            )
        })
        .unwrap_or_default();
    let error = v
        .error
        .map(|e| format!(r#"<p class="sac-err" role="alert">{}</p>"#, esc(e)))
        .unwrap_or_default();
    let active = v
        .selected
        .map(|k| format!(r#" aria-activedescendant="cat-r-{k}""#))
        .unwrap_or_default();
    format!(
        r#"<section class="cat-drawer" aria-label="Catalogue"><div class="cat-head"><p class="cat-title">Catalogue</p><p class="cat-sub">rév. {rev} · {n} articles · marques sans logo</p>{close}</div><div class="cat-search"><span class="cat-loupe" aria-hidden="true"></span><input id="{SEARCH_ID}" type="text" autocomplete="off" spellcheck="false" placeholder="Marque, produit, forme…" value="{q}" role="combobox" aria-expanded="true" aria-controls="cat-list" aria-label="Rechercher dans le catalogue"{active}/><span class="cat-count" id="cat-count" aria-live="polite">{count}</span><button type="button" class="cat-clear" data-sac="cat-clear" aria-label="Effacer la recherche" title="Effacer">×</button></div><div class="cat-chips" role="radiogroup" aria-label="Catégorie">{chips}</div>{brands}{list}{undo}{error}<p class="cat-foot">{warn}</p></section>"#,
        rev = esc(&cat.revision),
        n = v.offered,
        q = esc(v.query),
        count = compteur(v.results.len()),
        warn = esc(&cat.avertissement),
    )
}

/// A line's pill or proposal (the update only in the state « Prête »).
pub fn etat_markup(e: Etat, key: &str, ready: bool) -> String {
    match e {
        Etat::Personnalise => r#"<span class="cat-pill is-perso">Personnalisé</span>"#.into(),
        Etat::Copie => String::new(),
        Etat::Modifie => r#"<span class="cat-pill is-mod">modifié</span>"#.into(),
        Etat::Retire => r#"<span class="cat-pill is-ret">retiré du catalogue</span>"#.into(),
        Etat::MiseAJour if ready => format!(
            r#"<span class="cat-maj">Valeurs mises à jour dans le catalogue · <button type="button" class="cat-link" data-sac="cat-appliquer" data-v="{k}">Appliquer</button> · <button type="button" class="cat-link" data-sac="cat-garder" data-v="{k}">Garder</button></span>"#,
            k = esc(key)
        ),
        Etat::MiseAJour => String::new(),
    }
}

/// The placeholder a column leaves after a line's name.
pub fn placeholder(l: Ligne) -> String {
    format!("<!--cat:{}-->", l.key())
}

/// Replaces every `<!--cat:KEY-->` with `f(KEY)` (unknown keys: nothing).
pub fn fill(html: &str, f: impl Fn(Ligne) -> String) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--cat:") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 8..];
        match after.find("-->") {
            Some(end) => {
                if let Some(l) = Ligne::parse(&after[..end]) {
                    let s = f(l);
                    if !s.is_empty() {
                        out.push_str(&format!(r#"<span class="cat-pills">{s}</span>"#));
                    }
                }
                rest = &after[end + 3..];
            }
            None => {
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The pills of every line of the Sac against `cat` (`None`: not loaded).
pub fn fill_sac(
    html: &str,
    sac: &Sac,
    mat: &MaterielSac,
    cat: Option<&Catalogue>,
    ready: bool,
) -> String {
    fill(html, |l| {
        // A US-34 row not carried (or a stale index) is not a line.
        if super::sac::copie_of(sac, mat, l).is_none() {
            return String::new();
        }
        etat_markup(etat(sac, mat, l, cat), &l.key(), ready)
    })
}

/// While running (not « Prête »): every « + Ajouter » of the Sac is hidden.
pub fn hide_add(html: &str) -> String {
    let marker = r#"<button type="button" class="sac-add"#;
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(marker) {
        out.push_str(&rest[..start]);
        match rest[start..].find("</button>") {
            Some(end) => rest = &rest[start + end + "</button>".len()..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// « + Ajouter » in the US-34 section's head (opens the drawer on
/// Alpinisme).
pub fn add_mat_button(html: &str) -> String {
    let head = r#"<h3 class="sac-h">Matériel technique</h3>"#;
    html.replacen(
        head,
        &format!(
            r#"{head}<button type="button" class="sac-add cat-add" data-sac="cat-open" data-v="alpinisme">+ Ajouter</button>"#
        ),
        1,
    )
}

/// The category each « + Ajouter » of the Sac opens the drawer on.
pub fn add_category(action: &str) -> Option<Categorie> {
    match action {
        "add" => Some(Categorie::Alimentation),
        "wadd" => Some(Categorie::Hydratation),
        "vadd" => Some(Categorie::Vetement),
        "cat-open" => None,
        _ => None,
    }
}

fn section(title: &str, c: Categorie, lines: String) -> String {
    format!(
        r#"<div class="cat-sec"><div class="cat-sec-h"><p class="cat-k">{title}</p><button type="button" class="sac-add cat-add" data-sac="cat-open" data-v="{k}">+ Ajouter</button></div>{lines}</div>"#,
        k = c.key()
    )
}

fn compact_line(name: &str, qty: Option<u32>, meta: &str, l: Ligne) -> String {
    let q = qty
        .map(|q| format!(r#"<span class="sac-dim"> ×&#8239;{q}</span>"#))
        .unwrap_or_default();
    format!(
        r#"<div class="cat-in"><p class="cat-in-n">{n}{q}</p>{ph}<p class="cat-in-m">{m}</p></div>"#,
        n = esc(name),
        ph = placeholder(l),
        m = esc(meta),
    )
}

/// The compact « Dans le Sac » list (left half while the drawer is open):
/// every line with its quantity, pill and key value.
pub fn compact_markup(
    sac: &Sac,
    mat: &MaterielSac,
    cat: Option<&Catalogue>,
    ready: bool,
) -> String {
    let mut alim = String::new();
    let mut eau = String::new();
    let mut vet = String::new();
    let mut gear = String::new();
    for l in lignes(sac, mat) {
        match l {
            Ligne::Article(i) => {
                let a = &sac.articles[i];
                alim.push_str(&compact_line(
                    &a.nom,
                    Some(a.quantite),
                    &format!(
                        "{} · {}",
                        format_grams(a.glucides_g_par_portion),
                        a.kind.label()
                    ),
                    l,
                ));
            }
            Ligne::Contenant(i) => {
                let c = &sac.contenants[i];
                let mut m = format!(
                    "{}\u{202f}L",
                    comma(c.contenance_l * f64::from(c.quantite), 1)
                );
                if c.filtre {
                    m.push_str(" · filtre");
                }
                m.push_str(if c.plein_au_depart {
                    " · pleines"
                } else {
                    " · vides"
                });
                eau.push_str(&compact_line(&c.nom, Some(c.quantite), &m, l));
            }
            Ligne::Couche(i) => {
                let c = &sac.vetements[i];
                let mut m = c.type_couche.label().to_string();
                if c.impermeable {
                    m = "imperméable".into();
                } else if c.coupe_vent {
                    m = "coupe-vent".into();
                }
                vet.push_str(&compact_line(
                    &c.nom,
                    None,
                    &format!("{m} · {}", format_mass(c.masse_g)),
                    l,
                ));
            }
            Ligne::Materiel(it) => {
                let r = mat.get(it);
                let name = r.nom.clone().unwrap_or_else(|| it.title().to_string());
                let mut m = it.name().to_string();
                if let Some(u) = r.usages {
                    m.push_str(&format!(" · {}", u.text()));
                }
                gear.push_str(&compact_line(&name, None, &m, l));
            }
        }
    }
    let empty = r#"<p class="sac-ph">—</p>"#;
    let or = |s: String| if s.is_empty() { empty.to_string() } else { s };
    let html = format!(
        r#"<section class="cat-left" aria-label="Dans le Sac"><div class="cat-left-h"><p class="cat-left-t">Dans le Sac</p><p class="sac-dim">valeurs copiées à l’ajout</p></div>{}{}{}{}</section>"#,
        section("Alimentation", Categorie::Alimentation, or(alim)),
        section("Eau", Categorie::Hydratation, or(eau)),
        section("Vêtements", Categorie::Vetement, or(vet)),
        section("Matériel technique", Categorie::Alpinisme, or(gear)),
    );
    fill_sac(&html, sac, mat, cat, ready)
}

/// The panel with the drawer open: the columns (and the isolation bar)
/// give way to « Dans le Sac » on the left and the drawer on the right.
pub fn with_drawer(panel: &str, left: &str, drawer: &str) -> String {
    let (Some(a), Some(b)) = (
        panel.find(r#"<div class="sac-cols">"#),
        panel.find(r#"<div class="sac-foot">"#),
    ) else {
        return panel.to_string();
    };
    if b < a {
        return panel.to_string();
    }
    format!(
        r#"{}<div class="cat-split">{left}{drawer}</div>{}"#,
        &panel[..a],
        &panel[b..]
    )
}

/// The US-34 row's name with the product of a catalogue copy.
pub fn item_title(item: Item, mat: &MaterielSac) -> String {
    let r = mat.get(item);
    match (&r.nom, r.emporte) {
        (Some(n), true) => format!("{} · {n}", item.title()),
        _ => item.title().to_string(),
    }
}
