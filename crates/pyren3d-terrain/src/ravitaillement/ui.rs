//! French markup of US-36: the proposal card (glass, top centre under the
//! pill), the information pills (closed, non-guarded with the source
//! pointer), the stop's progress bar, the Sac's « Au refuge » sub-section
//! and Eau counters, the bilan lines, the ghost's line and the Découvrir
//! badge. Thin no-break spaces before units, decimal comma, « − ».

use crate::physio::points_eau::RouteWater;
use crate::physio::sac::{Article, ArticleField, CarbKind};
use crate::sortie::text::{comma, hm};

use super::arret::{duration_text, RefugeStop};
use super::au_refuge::{AuRefuge, AuRefugeDraft, AuRefugeSac, Mode, PREMIER};
use super::proximite::{RefugeSite, RouteRefuges};
use super::saisons::Etat;
use crate::catalogue::Entree;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n > 1 { many } else { one })
}

/// « 18 m ».
fn metres(d: f64) -> String {
    format!("{:.0}\u{202f}m", d.max(0.0))
}

/// « 1,0 L ».
fn litres(l: f64) -> String {
    format!("{}\u{202f}L", comma(l.max(0.0), 1))
}

/// « Sandwich · 60 g de glucides saisis · consommé sur place », « Boisson
/// sucrée ×2 · 70 g · emporté (+0,70 kg) ».
pub fn article_line(a: &AuRefuge) -> String {
    let name = if a.quantite > 1 {
        format!("{} ×{}", a.nom, a.quantite)
    } else {
        a.nom.clone()
    };
    match a.mode {
        Mode::SurPlace => format!(
            "{name} · {}\u{202f}g de glucides saisis · consommé sur place",
            comma(a.carbs_g(), 0)
        ),
        Mode::Emporte => format!(
            "{name} · {}\u{202f}g · emporté (+{}\u{202f}kg)",
            comma(a.carbs_g(), 0),
            comma(a.mass_g() / 1_000.0, 2)
        ),
    }
}

/// What the card shows (by hand, in the radius of a refuge).
#[derive(Clone, Debug, PartialEq)]
pub struct CardView<'a> {
    pub site: &'a RefugeSite,
    pub etat: &'a Etat,
    pub dist_m: f64,
    /// « saison : refuges-saisons.v1.json · source : … ».
    pub source_line: String,
    pub water_left_l: f64,
    pub capacity_l: f64,
    pub units: usize,
    /// The articles planned here (not taken).
    pub articles: Vec<&'a AuRefuge>,
    /// Energy (glycogen share) and fluid balance (positive deficit).
    pub energy: Option<f64>,
    pub deficit: Option<f64>,
    /// Non-guarded: the nearest US-29 point within 100 m `(title,
    /// distance, potable)`.
    pub source: Option<(String, f64, bool)>,
    /// « Remplir l'eau » and « Eau et ravitaillement » standing times, s.
    pub water_s: f64,
    pub supply_s: f64,
    /// Paused: the buttons wait for Space.
    pub paused: bool,
}

/// The kind of card: `proposition`, `non-verifie`, `ferme`, `non-garde`.
pub fn card_kind(site: &RefugeSite, etat: &Etat) -> &'static str {
    if !site.guarded() {
        return "non-garde";
    }
    match etat {
        Etat::Ouvert { .. } => "proposition",
        Etat::NonVerifie => "non-verifie",
        Etat::NonGarde => "non-garde",
        _ => "ferme",
    }
}

fn head(site: &RefugeSite, pill: &str, pill_class: &str, close: bool) -> String {
    format!(
        r#"<div class="rv-head"><span class="rv-ico" aria-hidden="true">{icon}</span><p class="rv-name" id="rv-name">{name}</p><span class="rv-state {pill_class}" id="rv-state">{pill}</span>{close}</div>"#,
        icon = site.kind.icon_svg(),
        name = esc(&site.name),
        pill = esc(pill),
        close = if close {
            r#"<button type="button" class="rv-x" data-rv="ignore" aria-label="Ignorer (Échap)" title="Ignorer (Échap)">×</button>"#
        } else {
            ""
        },
    )
}

/// The card (guarded, open or unverified), or the information pill
/// (closed, out of hours, non-guarded). Buttons `data-rv`: `water`,
/// `supply`, `ignore`. No key but Échap (ignore); Tab and Entrée work.
pub fn card_markup(v: &CardView<'_>) -> String {
    let kind = card_kind(v.site, v.etat);
    let state = v.etat.pill(v.site.kind);
    match kind {
        "non-garde" => {
            let src = match &v.source {
                Some((title, d, potable)) => format!(
                    r#"<p class="rv-l" id="rv-source">{} à {}{}</p>"#,
                    esc(if title.is_empty() { "Source" } else { title }),
                    metres(*d),
                    if *potable {
                        " · eau potable".to_string()
                    } else {
                        format!(" · {}", crate::physio::hydratation_ui::NON_GARANTIE)
                    }
                ),
                None => r#"<p class="rv-l" id="rv-source">Aucun point d’eau cartographié à 100&#8239;m</p>"#.to_string(),
            };
            format!(
                r#"<div class="rv-card rv-pill" data-kind="non-garde" role="status">{}<p class="rv-l">{} · ni eau ni nourriture garanties</p>{src}</div>"#,
                head(v.site, &state, "is-off", false),
                metres(v.dist_m),
            )
        }
        "ferme" => format!(
            r#"<div class="rv-card rv-pill" data-kind="ferme" role="status">{}<p class="rv-l">{} · pas d’eau ni de ravitaillement · {}</p></div>"#,
            head(v.site, &state, "is-closed", false),
            metres(v.dist_m),
            esc(&v.source_line),
        ),
        _ => {
            let unverified = kind == "non-verifie";
            let share = if v.capacity_l > 0.0 {
                (v.water_left_l / v.capacity_l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let water = format!(
                r#"<div class="rv-row"><span class="rv-k">Eau</span><span class="rv-bar"><span style="width:{:.0}%"></span></span><span class="rv-v" id="rv-water">{} sur {} · {}</span></div>"#,
                share * 100.0,
                litres(v.water_left_l),
                litres(v.capacity_l),
                if v.units == 0 {
                    "contenants pleins".to_string()
                } else {
                    format!("{} à remplir", plural(v.units, "contenant", "contenants"))
                },
            );
            let articles = if v.articles.is_empty() {
                r#"<div class="rv-row"><span class="rv-k">Au refuge</span><span class="rv-v rv-dim">Aucun article « au refuge » prévu dans le Sac (O)</span></div>"#.to_string()
            } else {
                let lines: String = v
                    .articles
                    .iter()
                    .map(|a| format!(r#"<span class="rv-a">{}</span>"#, esc(&article_line(a))))
                    .collect();
                format!(
                    r#"<div class="rv-row"><span class="rv-k">Au refuge</span><span class="rv-v rv-arts">{lines}<span class="rv-dim">articles du Sac, choix 36.1</span></span></div>"#
                )
            };
            let body = match (v.energy, v.deficit) {
                (Some(e), Some(d)) => format!(
                    "Énergie {:.0}\u{202f}% · hydratation −{}\u{202f}% · ",
                    e * 100.0,
                    comma(d * 100.0, 1)
                ),
                (Some(e), None) => format!("Énergie {:.0}\u{202f}% · ", e * 100.0),
                _ => String::new(),
            };
            let mention = if unverified {
                r#"<p class="rv-warn" id="rv-warn">Ouverture non vérifiée · vous pouvez vous ravitailler quand même, comme à une source « potabilité non garantie »</p>"#
            } else {
                ""
            };
            let dis = |off: bool, why: &str| {
                if off {
                    format!(r#" disabled title="{}""#, esc(why))
                } else {
                    String::new()
                }
            };
            let paused = "En pause : reprenez (Espace)";
            let water_off = v.paused || v.units == 0;
            let supply_off = v.paused || v.articles.is_empty();
            format!(
                r#"<div class="rv-card" data-kind="{kind}" role="dialog" aria-labelledby="rv-name">{head}<p class="rv-sub">{dist} · service jusqu’à {fin}&#8239;h (hypothèse) · {src}</p>{mention}<div class="rv-sep"></div>{water}{articles}<p class="rv-foot">{body}ne met pas en pause · partir referme</p><div class="rv-btns"><button type="button" class="rv-btn" data-rv="water"{wd}>Remplir l’eau · {wt}</button><button type="button" class="rv-btn rv-primary" data-rv="supply"{sd}>Eau et ravitaillement · {st}</button><button type="button" class="rv-btn rv-ghost" data-rv="ignore" title="Échap">Ignorer</button></div></div>"#,
                head = head(
                    v.site,
                    &state,
                    if unverified { "is-unsure" } else { "is-open" },
                    true
                ),
                dist = metres(v.dist_m),
                fin = crate::physio::params::Params::v1().refuges.service_fin_h,
                src = esc(&v.source_line),
                wd = dis(
                    water_off,
                    if v.paused {
                        paused
                    } else {
                        "Contenants déjà pleins"
                    }
                ),
                sd = dis(
                    supply_off,
                    if v.paused { paused } else { super::ERR_NOTHING }
                ),
                wt = duration_text(v.water_s),
                st = duration_text(v.supply_s),
            )
        }
    }
}

/// The stop's progress bar (replaces the card): « Refuge de la Renclusa ·
/// eau et ravitaillement · reste 7:20 ».
pub fn progress_markup(stop: &RefugeStop, paused: bool) -> String {
    let what = if stop.supplying() {
        "eau et ravitaillement"
    } else {
        "remplissage"
    };
    let left = stop.left_s().ceil() as u32;
    format!(
        r#"<div class="rv-card rv-progress" data-kind="arret" role="status"><p class="rv-l"><strong>{}</strong> · {what} · reste <span id="rv-left">{}:{:02}</span>{}</p><span class="rv-bar rv-big"><span id="rv-done" style="width:{:.1}%"></span></span><p class="rv-sub">Espace : pause · une touche de direction interrompt (eau versée gardée, achats non faits)</p></div>"#,
        esc(&stop.name),
        left / 60,
        left % 60,
        if paused { " · en pause" } else { "" },
        stop.progress() * 100.0,
    )
}

// ---------------------------------------------------------------------------
// The Sac

/// The « Au refuge » form being typed.
#[derive(Clone, Debug, PartialEq)]
pub struct AuRefugeFormView<'a> {
    pub editing: Option<usize>,
    pub draft: &'a AuRefugeDraft,
    pub errors: &'a [(ArticleField, &'static str)],
}

/// What the sub-section shows.
#[derive(Clone, Debug, PartialEq)]
pub struct AuRefugeView<'a> {
    pub sac: &'a AuRefugeSac,
    /// The Sac's US-28 articles (presets: their typed values are copied).
    pub presets: &'a [Article],
    /// The US-38 catalogue's offered Alimentation entries (empty — not
    /// loaded — the group is hidden).
    pub catalogue: Vec<&'a Entree>,
    /// Guarded refuges and gîtes `(osm id, name)`.
    pub targets: &'a [(String, String)],
    pub form: Option<AuRefugeFormView<'a>>,
}

/// Field ids of the form (distinct from the US-28 form's).
pub fn field_id(f: ArticleField) -> &'static str {
    match f {
        ArticleField::Nom => "sac-r-nom",
        ArticleField::Glucides => "sac-r-glu",
        ArticleField::Masse => "sac-r-masse",
        ArticleField::Quantite => "sac-r-qte",
    }
}

pub const TARGET_SELECT_ID: &str = "sac-r-cible";
pub const PRESET_SELECT_ID: &str = "sac-r-preset";

fn target_name(cible: &str, targets: &[(String, String)]) -> String {
    if cible == PREMIER {
        return "premier refuge gardé ouvert".to_string();
    }
    targets
        .iter()
        .find(|(id, _)| id == cible)
        .map_or_else(|| cible.to_string(), |(_, n)| n.clone())
}

fn rfield(
    f: ArticleField,
    label: &str,
    unit: &str,
    value: &str,
    error: &str,
    mode: &str,
) -> String {
    format!(
        r#"<div class="sac-fl"><label for="{id}">{label}</label><span class="sac-in"><input id="{id}" type="text" inputmode="{mode}" autocomplete="off" value="{v}"{inv}/>{unit}</span><span class="sac-err">{e}</span></div>"#,
        id = field_id(f),
        v = esc(value),
        inv = if error.is_empty() {
            ""
        } else {
            r#" aria-invalid="true""#
        },
        unit = if unit.is_empty() {
            String::new()
        } else {
            format!(r#"<span class="sac-unit">{unit}</span>"#)
        },
        e = esc(error),
    )
}

fn form_markup(f: &AuRefugeFormView<'_>, targets: &[(String, String)]) -> String {
    let err = |k: ArticleField| {
        f.errors
            .iter()
            .find(|(g, _)| *g == k)
            .map_or("", |(_, e)| *e)
    };
    let d = f.draft;
    let kind = |k: CarbKind| {
        format!(
            r#"<button type="button" class="sac-seg" role="radio" data-sac="r-kind" data-v="{}" aria-checked="{}">{}</button>"#,
            k.key(),
            d.article.kind == k,
            k.label()
        )
    };
    let mode = |m: Mode| {
        format!(
            r#"<button type="button" class="sac-seg" role="radio" data-sac="r-mode" data-v="{}" aria-checked="{}">{}</button>"#,
            m.key(),
            d.mode == m,
            m.label()
        )
    };
    let mut options = format!(
        r#"<option value="{PREMIER}"{}>Premier refuge gardé ouvert</option>"#,
        if d.cible == PREMIER { " selected" } else { "" }
    );
    for (id, name) in targets {
        options.push_str(&format!(
            r#"<option value="{}"{}>{}</option>"#,
            esc(id),
            if &d.cible == id { " selected" } else { "" },
            esc(name)
        ));
    }
    format!(
        r#"<form class="sac-form rv-form" id="sac-rform" novalidate>{nom}{glu}<div class="sac-fl"><span>Type</span><span class="sac-segs" role="radiogroup" aria-label="Type de glucides">{k1}{k2}</span></div>{masse}{qte}<div class="sac-fl"><span>Mode</span><span class="sac-segs" role="radiogroup" aria-label="Mode">{m1}{m2}</span></div><div class="sac-fl"><label for="{TARGET_SELECT_ID}">Refuge visé</label><select id="{TARGET_SELECT_ID}" class="sac-select">{options}</select><span class="sac-err">{te}</span></div><div class="sac-form-btns"><button type="submit" class="sac-btn sac-primary" data-sac="r-save">{save}</button><button type="button" class="sac-btn" data-sac="r-cancel">Annuler</button></div></form>"#,
        nom = rfield(
            ArticleField::Nom,
            "Nom",
            "",
            &d.article.nom,
            err(ArticleField::Nom),
            "text"
        ),
        glu = rfield(
            ArticleField::Glucides,
            "Glucides par portion",
            "g",
            &d.article.glucides,
            err(ArticleField::Glucides),
            "decimal"
        ),
        k1 = kind(CarbKind::Glucose),
        k2 = kind(CarbKind::GlucoseFructose),
        masse = rfield(
            ArticleField::Masse,
            "Masse par portion",
            "g",
            &d.article.masse,
            err(ArticleField::Masse),
            "decimal"
        ),
        qte = rfield(
            ArticleField::Quantite,
            "Quantité",
            "",
            &d.article.quantite,
            err(ArticleField::Quantite),
            "numeric"
        ),
        m1 = mode(Mode::SurPlace),
        m2 = mode(Mode::Emporte),
        te = "",
        save = if f.editing.is_some() {
            "Enregistrer"
        } else {
            "Ajouter"
        },
    )
}

/// The « Au refuge » sub-section of the Alimentation column (choice
/// 36.1 C): the articles, their mode and target; « + Ajouter » picks
/// « Personnalisé », an article of the Sac (its typed values copied) or an
/// Alimentation entry of the US-38 catalogue (hidden while not loaded).
pub fn au_refuge_section(v: &AuRefugeView<'_>) -> String {
    let mut html = String::from(
        r#"<div class="rv-sac" role="group" aria-labelledby="rv-sac-t"><p class="sac-k" id="rv-sac-t">Au refuge</p>"#,
    );
    for (i, a) in v.sac.articles.iter().enumerate() {
        if let Some(f) = v.form.as_ref().filter(|f| f.editing == Some(i)) {
            html.push_str(&form_markup(f, v.targets));
            continue;
        }
        html.push_str(&format!(
            r#"<div class="sac-item rv-item"><div class="sac-it"><p class="sac-name">{}</p><p class="sac-meta">{} · {}</p></div><button type="button" class="sac-btn sac-small" data-sac="r-edit" data-i="{i}" aria-label="Modifier {n}">Modifier</button><button type="button" class="sac-x" data-sac="r-del" data-i="{i}" aria-label="Supprimer {n}" title="Supprimer">×</button></div>"#,
            esc(&article_line(a)),
            esc(a.kind.label()),
            esc(&target_name(&a.cible, v.targets)),
            n = esc(&a.nom),
        ));
    }
    if v.sac.articles.is_empty() && v.form.is_none() {
        html.push_str(r#"<p class="sac-ph">Rien de prévu au refuge.</p>"#);
    }
    match v.form.as_ref().filter(|f| f.editing.is_none()) {
        Some(f) => html.push_str(&form_markup(f, v.targets)),
        None if v.sac.articles.len() < super::au_refuge::MAX_ARTICLES => {
            let mut opts = String::from(
                r#"<option value="" selected>+ Ajouter au refuge…</option><option value="perso">Personnalisé</option>"#,
            );
            if !v.presets.is_empty() {
                opts.push_str(r#"<optgroup label="Articles du Sac">"#);
                for (i, a) in v.presets.iter().enumerate() {
                    opts.push_str(&format!(
                        r#"<option value="sac:{i}">{}</option>"#,
                        esc(&a.nom)
                    ));
                }
                opts.push_str("</optgroup>");
            }
            if !v.catalogue.is_empty() {
                opts.push_str(r#"<optgroup label="Catalogue">"#);
                for e in &v.catalogue {
                    opts.push_str(&format!(
                        r#"<option value="cat:{}">{}</option>"#,
                        esc(&e.id),
                        esc(&e.nom_copie())
                    ));
                }
                opts.push_str("</optgroup>");
            }
            html.push_str(&format!(
                r#"<select id="{PRESET_SELECT_ID}" class="sac-select rv-pick" aria-label="Ajouter un article au refuge">{opts}</select>"#
            ));
        }
        None => {}
    }
    html.push_str(r#"<p class="sac-note">Pris dans un refuge gardé ouvert (choix 36.1) · valeurs saisies, aucune inventée</p></div>"#);
    html
}

/// Inserts `section` at the end of the Alimentation column.
pub fn add_to_food_column(panel: &str, section: &str) -> String {
    let marker = r#"<section class="sac-col sac-alim" aria-label="Alimentation">"#;
    let Some(start) = panel.find(marker) else {
        return panel.to_string();
    };
    match panel[start..].find("</section>") {
        Some(end) => {
            let at = start + end;
            format!("{}{}{}", &panel[..at], section, &panel[at..])
        }
        None => panel.to_string(),
    }
}

/// « 16 h 10 » (Europe/Paris).
pub fn clock_fr(unix_s: f64) -> String {
    let c = crate::fantome::tz::paris_civil(unix_s.floor() as i64);
    format!("{}\u{202f}h\u{202f}{:02}", c.h, c.mi)
}

/// The Eau column's counters with the refuges (D36-9): « Points d'eau sur
/// l'itinéraire : 3 · 2 sources, 1 refuge », then « dont 1 source
/// « potabilité non garantie » · 1 refuge à ouverture non vérifiée », the
/// refuges closed at the estimated passage apart (« Refuge de Vénasque :
/// fermé à 16 h 10 »).
pub fn route_water_lines(w: RouteWater, r: &RouteRefuges) -> Vec<String> {
    let refuges = r.counted() as usize;
    let sources = w.points as usize;
    let mut first = format!("Points d’eau sur l’itinéraire\u{a0}: {}", sources + refuges);
    if refuges > 0 {
        first.push_str(&format!(
            " · {}, {}",
            plural(sources, "source", "sources"),
            plural(refuges, "refuge", "refuges")
        ));
    }
    let mut out = vec![first];
    let mut dont = Vec::new();
    if w.non_guaranteed > 0 {
        dont.push(format!(
            "{} « potabilité non garantie »",
            plural(w.non_guaranteed as usize, "source", "sources")
        ));
    }
    if !r.unverified.is_empty() {
        dont.push(format!(
            "{} à ouverture non vérifiée",
            plural(r.unverified.len(), "refuge", "refuges")
        ));
    }
    if !dont.is_empty() {
        out.push(format!("dont {}", dont.join(" · ")));
    }
    for (name, at) in &r.closed {
        out.push(format!("{name}\u{a0}: fermé à {}", clock_fr(*at)));
    }
    out
}

/// Replaces the US-29 counter paragraph of the panel with the US-36 lines
/// (and the departure line « Départ : refuge gardé · eau disponible »).
pub fn replace_route_water(panel: &str, lines: &[String], depart: Option<&str>) -> String {
    let marker = r#"<p class="sac-wroute">"#;
    let mut html: String = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            format!(
                r#"<p class="sac-wroute{}" data-rv-line="{i}">{}</p>"#,
                if i == 0 { "" } else { " rv-dim" },
                esc(l)
            )
        })
        .collect();
    if let Some(d) = depart {
        html.push_str(&format!(
            r#"<p class="sac-wroute rv-depart" id="rv-depart">{}</p>"#,
            esc(d)
        ));
    }
    match panel.find(marker) {
        // Only the departure line: after the US-29 counter, kept.
        Some(start) if lines.is_empty() => match panel[start..].find("</p>") {
            Some(end) => {
                let at = start + end + 4;
                format!("{}{}{}", &panel[..at], html, &panel[at..])
            }
            None => panel.to_string(),
        },
        Some(start) => match panel[start..].find("</p>") {
            Some(end) => format!("{}{}{}", &panel[..start], html, &panel[start + end + 4..]),
            None => panel.to_string(),
        },
        None => {
            // No route counter yet: the departure line alone, at the top of
            // the Eau column.
            if html.is_empty() {
                return panel.to_string();
            }
            let col = r#"<h3 class="sac-h">Eau</h3>"#;
            match panel.find(col) {
                Some(k) => {
                    let at = k + col.len();
                    format!("{}{}{}", &panel[..at], html, &panel[at..])
                }
                None => panel.to_string(),
            }
        }
    }
}

/// « Départ : refuge gardé · eau disponible » (or « ouverture non
/// vérifiée », « fermé »).
pub fn depart_line(site: &RefugeSite, etat: &Etat) -> Option<String> {
    if !site.guarded() {
        return None;
    }
    let what = if site.kind == crate::refuges::RefugeKind::Gite {
        "gîte"
    } else {
        "refuge gardé"
    };
    Some(match etat {
        Etat::Ouvert { .. } => format!("Départ\u{a0}: {what} · eau disponible"),
        Etat::NonVerifie => format!("Départ\u{a0}: {what} · ouverture non vérifiée"),
        _ => format!("Départ\u{a0}: {what} · fermé"),
    })
}

// ---------------------------------------------------------------------------
// Bilan, ghost, Découvrir

/// « 2 remplissages · source à 1:12 · Refuge de la Renclusa à 2:05 (2 min
/// 40) » from the refills `(t s, refuge or None for a source, stand s)`.
pub fn refills_text(refills: &[(u32, Option<String>, f64)]) -> String {
    let mut t = plural(refills.len(), "remplissage", "remplissages");
    for (at, refuge, stand) in refills {
        match refuge {
            Some(name) => t.push_str(&format!(
                " · {name} à {} ({})",
                hm(*at),
                duration_text(*stand)
            )),
            None => t.push_str(&format!(" · source à {}", hm(*at))),
        }
    }
    t
}

/// « 1 · 60 g · Refuge de la Renclusa à 2:05 (8 min) » from the
/// resupplies `(t s, refuge, g, stand s)`; « aucun » without one.
pub fn supplies_text(supplies: &[(u32, String, f64, f64)]) -> String {
    if supplies.is_empty() {
        return "aucun".to_string();
    }
    let g: f64 = supplies.iter().map(|s| s.2).sum();
    let mut t = format!("{} · {}\u{202f}g", supplies.len(), comma(g, 0));
    for (at, name, _, stand) in supplies {
        t.push_str(&format!(
            " · {name} à {} ({})",
            hm(*at),
            duration_text(*stand)
        ));
    }
    t
}

/// The ghost's Déshydratation line suffix: « · remplissages au refuge :
/// Refuge de la Renclusa à 2:05 ».
pub fn ghost_water_suffix(refuge_refills: &[(u32, String)]) -> String {
    if refuge_refills.is_empty() {
        return String::new();
    }
    let list: Vec<String> = refuge_refills
        .iter()
        .map(|(t, n)| format!("{n} à {}", hm(*t)))
        .collect();
    format!(" · remplissage au refuge\u{a0}: {}", list.join(", "))
}

/// Découvrir (US-27): « Ravitaillement possible : Refuge de la Renclusa »
/// when a guarded refuge is open at the estimated passage.
pub fn discover_badge(r: &RouteRefuges) -> String {
    match r.open.first() {
        Some(name) => format!(
            r#"<span class="dc-rv" title="Refuge gardé ouvert à l’heure de passage estimée">Ravitaillement possible&#8239;: {}</span>"#,
            esc(name)
        ),
        None => String::new(),
    }
}
