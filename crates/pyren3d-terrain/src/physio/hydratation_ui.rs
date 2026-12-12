//! Wording and markup of the hydration (US-29): the Eau column of the Sac
//! (MockSac: « Flasque × 2 · 0,5 L chacune · pleines » with a fill bar,
//! « Points d'eau sur l'itinéraire : 2 · dont 1 source « potabilité non
//! garantie » »), « Boire » / « Remplir » in the Réaliste, the HUD (MockJauges:
//! « Eau 0,6 L », « Hydratation −0,8 % »), the pills, the bilan rows, the
//! help texts and the Découvrir row. French typography: narrow no-break
//! spaces before units, decimal comma, « − ». The viewer paints these
//! strings and routes clicks by `data-sac`.

use super::hydratation::{
    Contenant, ContenantDraft, ContenantField, HydrationBilan, StockContenant, SweatProfile,
    MAX_CONTENANTS,
};
use super::params::Hydratation as HParams;
use super::points_eau::RouteWater;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Volumes and rates shown are never negative: tiny negative drift, −0.0
/// (which `max(0.0)` may keep, printing « -0,0 ») and NaN read 0.
fn non_negative(x: f64) -> f64 {
    if x > 0.0 {
        x
    } else {
        0.0
    }
}

/// « 0,5 L », « 0,35 L », « 1,0 L ».
pub fn format_litres(l: f64) -> String {
    let l = non_negative(l);
    let two = format!("{l:.2}");
    let text = if two.ends_with('0') {
        format!("{l:.1}")
    } else {
        two
    };
    format!("{}\u{202f}L", text.replace('.', ","))
}

/// « 1,2 L/h ».
pub fn format_rate_l_h(r: f64) -> String {
    format!(
        "{}\u{202f}L/h",
        format!("{:.1}", non_negative(r)).replace('.', ",")
    )
}

/// « −0,8 % » (body mass), « 0,0 % ».
pub fn format_deficit(d: f64) -> String {
    let pct = (d.max(0.0) * 1_000.0).round() / 10.0;
    if pct == 0.0 {
        "0,0\u{202f}%".to_string()
    } else {
        format!("−{}\u{202f}%", format!("{pct:.1}").replace('.', ","))
    }
}

fn format_temp_c(t: f64) -> String {
    let t = t.round();
    if t < 0.0 {
        format!("−{:.0}\u{202f}°C", -t)
    } else {
        format!("{:.0}\u{202f}°C", t.abs())
    }
}

/// The profile's rate: « 1,0 L/h · à mesurer » or « 1,4 L/h · mesuré à
/// 28 °C, Z3 ».
pub fn sweat_rate_text(s: &SweatProfile) -> String {
    if s.measured {
        format!(
            "{} · mesuré à {}, Z{}",
            format_rate_l_h(s.rate_l_h),
            format_temp_c(s.ref_temp_c),
            s.ref_zone
        )
    } else {
        format!("{} · à mesurer", format_rate_l_h(s.rate_l_h))
    }
}

/// The Sac's sweat line: « Sueur estimée : 1,0 L/h · à mesurer (profil) »,
/// and the rate at the forecast / current apparent temperature in the
/// reference zone when known.
pub fn sweat_line(h: &HParams, s: &SweatProfile, apparent_c: Option<f64>) -> String {
    let mut line = format!("Sueur estimée\u{a0}: {} (profil)", sweat_rate_text(s));
    if let Some(t) = apparent_c {
        let f = super::hydratation::sweat_factors(h, s, Some(t), s.ref_vo2r);
        line.push_str(&format!(
            " · à {} ressentis, Z{}\u{a0}: ≈\u{a0}{}",
            format_temp_c(t),
            s.ref_zone,
            format_rate_l_h(f.rate_l_h)
        ));
    }
    line
}

/// Help of the profile field (published weighing method, no number added).
pub const AIDE_PESEE: &str = "Aide de pesée : pesez-vous avant et après 1 h d’effort ; taux (L/h) = masse avant − masse après + boisson bue (1 kg ≈ 1 L), sur 1 h. Notez la température et la zone de l’effort.";
/// Help: what the model leaves out.
pub const AIDE_ELECTROLYTES: &str =
    "Électrolytes et hyponatrémie hors périmètre : seul le volume d’eau est suivi.";
/// Help: springs without a potability tag.
pub const AIDE_POTABILITE: &str = "Une source sans tag de potabilité : « potabilité non garantie » ; à traiter ou filtrer dans la réalité.";
/// « potabilité non garantie ».
pub const NON_GARANTIE: &str = "potabilité non garantie";

/// « Flasque × 2 ».
pub fn contenant_title(c: &Contenant) -> String {
    format!("{} · ×\u{a0}{}", c.nom, c.quantite)
}

/// « 0,5 L chacun · pleins au départ · 30 g à vide ».
pub fn contenant_meta(c: &Contenant) -> String {
    let many = c.quantite > 1;
    let mut parts = vec![if many {
        format!("{} chacun", format_litres(c.contenance_l))
    } else {
        format_litres(c.contenance_l)
    }];
    parts.push(
        match (c.plein_au_depart, many) {
            (true, true) => "pleins au départ",
            (true, false) => "plein au départ",
            (false, true) => "vides au départ",
            (false, false) => "vide au départ",
        }
        .to_string(),
    );
    if let Some(m) = c.masse_vide_g {
        parts.push(format!("{m:.0}\u{202f}g à vide"));
    }
    if c.filtre {
        parts.push("filtre".to_string());
    }
    parts.join(" · ")
}

/// A fill bar (0 … 1).
fn fill_bar(frac: f64) -> String {
    format!(
        r#"<span class="sac-fill" aria-hidden="true"><span style="width:{:.0}%"></span></span>"#,
        frac.clamp(0.0, 1.0) * 100.0
    )
}

/// « Points d'eau sur l'itinéraire : 2 · dont 1 source « potabilité non
/// garantie » ».
pub fn route_water_text(w: RouteWater) -> String {
    let mut t = format!("Points d’eau sur l’itinéraire\u{a0}: {}", w.points);
    if w.non_guaranteed > 0 {
        t.push_str(&format!(
            " · dont {} source{} « {NON_GARANTIE} »",
            w.non_guaranteed,
            if w.non_guaranteed > 1 { "s" } else { "" }
        ));
    }
    t
}

/// Découvrir row: « 2 points d'eau · dont 1 potabilité non garantie »,
/// empty without any.
pub fn route_row_water(w: RouteWater) -> String {
    match w.points {
        0 => String::new(),
        n => {
            let mut t = format!("{n} point{} d’eau", if n > 1 { "s" } else { "" });
            if w.non_guaranteed > 0 {
                t.push_str(&format!(" · dont {} {NON_GARANTIE}", w.non_guaranteed));
            }
            t
        }
    }
}

// ---------------------------------------------------------------------------
// HUD and pills

/// « 0,6 L » (water left), only with containers.
pub fn hud_water(left_l: f64) -> String {
    format_litres(left_l)
}

/// « Hydratation −0,8 % ».
pub fn hud_hydration(deficit: f64) -> String {
    format!("Hydratation {}", format_deficit(deficit))
}

/// « Déshydratation −2,4 % · plafond −1 % VO2R · Sac : O ».
pub fn dehydration_text(deficit: f64, cap: f64) -> String {
    format!(
        "Déshydratation {} · plafond −{:.0}\u{202f}% VO2R · Sac\u{a0}: O",
        format_deficit(deficit),
        ((1.0 - cap) * 100.0).round().max(0.0)
    )
}

/// « Point d'eau · Remplir : O » (and the potability when not guaranteed).
pub fn near_text(potable: bool) -> String {
    if potable {
        "Point d’eau · Remplir\u{a0}: O".to_string()
    } else {
        format!("Point d’eau ({NON_GARANTIE}) · Remplir\u{a0}: O")
    }
}

/// US-38: a source without a potability tag, a filter in the Sac:
/// « Point d'eau (potabilité non garantie) · Remplir et filtrer : O ».
pub fn near_text_with(potable: bool, filter: bool) -> String {
    if !potable && filter {
        format!("Point d’eau ({NON_GARANTIE}) · Remplir et filtrer\u{a0}: O")
    } else {
        near_text(potable)
    }
}

pub const EMPTY_TEXT: &str = "Flasques vides · Sac\u{a0}: O";

/// « Remplissage · 40 s ».
pub fn refilling_text(left_s: f64) -> String {
    format!("Remplissage · {:.0}\u{a0}s", left_s.max(0.0).ceil())
}

/// A pill of ours.
pub fn is_water_pill(text: &str) -> bool {
    text.starts_with("Déshydratation ")
        || text.starts_with("Point d’eau")
        || text.starts_with("Remplissage · ")
        || text == EMPTY_TEXT
}

/// What the Réaliste's water pill does this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum WaterPill {
    Keep,
    Show(String),
    Hide,
}

/// The state behind the water pill.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterState {
    /// « Remplir » under way: seconds left.
    pub refill_left_s: Option<f64>,
    /// Beyond −2 %: `(deficit, cap)`.
    pub dehydrated: Option<(f64, f64)>,
    /// Within 15 m of a water point: potable?
    pub near: Option<bool>,
    pub empty: bool,
    /// US-38: a filter is in the Sac (« Remplir et filtrer »).
    pub filter: bool,
}

/// Priorities: low reserves (US-28, never replaced) > refill under way >
/// dehydration > water point within 15 m > « Flasques vides ». Due, ours is
/// shown again each frame (a 1 s pill, like « Réserves basses »). Ours replace
/// ours (or nothing); dehydration also replaces the 45 min reminder;
/// another pill is left alone. Nothing due: ours goes.
pub fn water_pill(s: &WaterState, shown: Option<&str>) -> WaterPill {
    let text = if let Some(left) = s.refill_left_s {
        Some(refilling_text(left))
    } else if let Some((d, cap)) = s.dehydrated {
        Some(dehydration_text(d, cap))
    } else if let Some(p) = s.near {
        Some(near_text_with(p, s.filter))
    } else if s.empty {
        Some(EMPTY_TEXT.to_string())
    } else {
        None
    };
    let ours = shown.is_some_and(is_water_pill);
    match text {
        Some(t) => {
            let free = shown.is_none() || ours;
            let reminder = shown.is_some_and(|x| x.ends_with(" sans glucides · Sac\u{a0}: O"));
            // Shown again every frame while due (the pill lasts 1 s).
            if free || (reminder && s.dehydrated.is_some()) {
                WaterPill::Show(t)
            } else {
                WaterPill::Keep
            }
        }
        None if ours => WaterPill::Hide,
        None => WaterPill::Keep,
    }
}

// ---------------------------------------------------------------------------
// Bilan

/// The bilan's rows: « Eau bue » and « Hydratation ».
pub fn bilan_rows(b: &HydrationBilan) -> Vec<(&'static str, String)> {
    let mut detail = format!(
        "perte sudorale estimée {} · {} (au plus bas {})",
        format_litres(b.lost_l),
        format_deficit(b.end_deficit),
        format_deficit(b.max_deficit)
    );
    detail.push_str(&format!(" · remplissages\u{a0}: {}", b.refills));
    vec![
        ("Eau bue", format_litres(b.drunk_l)),
        ("Hydratation", detail),
    ]
}

// ---------------------------------------------------------------------------
// The Eau column

/// The inline container form.
#[derive(Clone, Copy, Debug)]
pub struct ContenantFormView<'a> {
    pub editing: Option<usize>,
    pub draft: &'a ContenantDraft,
    pub errors: &'a [(ContenantField, &'static str)],
}

/// The nearest water point within 500 m.
#[derive(Clone, Debug, PartialEq)]
pub struct NearPoint {
    pub title: String,
    pub distance_m: f64,
    pub potable: bool,
}

/// The run seen from the Eau column.
#[derive(Clone, Copy, Debug)]
pub struct WaterRunView<'a> {
    pub stock: &'a [StockContenant],
    pub paused: bool,
    pub refill_left_s: f64,
    pub units_to_fill: usize,
    pub drunk_l: f64,
    pub lost_l: f64,
    pub deficit: f64,
    pub rate_l_h: f64,
    pub near: Option<&'a NearPoint>,
    /// Within 15 m of `near`.
    pub can_refill: bool,
}

/// Everything the Eau column shows.
#[derive(Clone, Copy, Debug)]
pub struct WaterPanel<'a> {
    pub contenants: &'a [Contenant],
    pub form: Option<ContenantFormView<'a>>,
    pub sweat_line: &'a str,
    /// The US-27 route of the run (or of « Partir en Réaliste »).
    pub route: Option<RouteWater>,
    pub run: Option<WaterRunView<'a>>,
    pub blank_dynamic: bool,
}

/// « Bu : 0,8 L · perte sudorale estimée : 1,4 L · hydratation −0,9 % ·
/// sueur 1,2 L/h ».
pub fn run_water_line(r: &WaterRunView<'_>) -> String {
    let mut t = format!(
        "Bu\u{a0}: {} · perte sudorale estimée\u{a0}: {} · hydratation {} · sueur {}",
        format_litres(r.drunk_l),
        format_litres(r.lost_l),
        format_deficit(r.deficit),
        format_rate_l_h(r.rate_l_h)
    );
    if r.paused {
        t.push_str(" · pause");
    }
    t
}

/// « Fuente de Coronas à 120 m · potabilité non garantie ».
pub fn near_line(near: Option<&NearPoint>) -> String {
    match near {
        Some(n) => {
            let mut t = format!(
                "Point d’eau le plus proche\u{a0}: {} à {:.0}\u{202f}m",
                n.title,
                n.distance_m.round()
            );
            if !n.potable {
                t.push_str(&format!(" · {NON_GARANTIE}"));
            }
            t
        }
        None => "Aucun point d’eau à moins de 500\u{202f}m".to_string(),
    }
}

/// Texts written every frame by id.
pub fn water_dynamic_texts(w: &WaterPanel<'_>) -> Vec<(&'static str, String)> {
    match &w.run {
        Some(r) => vec![
            ("sac-water-run", run_water_line(r)),
            ("sac-water-near", near_line(r.near)),
        ],
        None => Vec::new(),
    }
}

fn wfield(
    f: ContenantField,
    label: &str,
    unit: &str,
    draft: &ContenantDraft,
    error: &str,
    mode: &str,
) -> String {
    format!(
        r#"<label class="sac-fl" for="{id}"><span>{label}</span><span class="sac-in"><input id="{id}" type="text" inputmode="{mode}" autocomplete="off" value="{v}"{inv} aria-describedby="{id}-err"/>{unit}</span><span class="sac-err" id="{id}-err">{e}</span></label>"#,
        id = f.id(),
        v = esc(draft.get(f)),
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

fn wform_markup(f: &ContenantFormView<'_>) -> String {
    let err = |k: ContenantField| {
        f.errors
            .iter()
            .find(|(g, _)| *g == k)
            .map_or("", |(_, e)| *e)
    };
    format!(
        r#"<form class="sac-form" id="sac-wform" novalidate>{nom}{cap}{qte}{vide}<div class="sac-fl"><span>Plein au départ</span><button type="button" class="sac-switch" role="switch" data-sac="wplein" aria-checked="{plein}" aria-label="Plein au départ"><span class="sac-knob"></span></button></div><div class="sac-fl"><span>Filtre (flasque filtrante, filtre)</span><button type="button" class="sac-switch" role="switch" data-sac="wfiltre" aria-checked="{filtre}" aria-label="Filtre"><span class="sac-knob"></span></button></div><div class="sac-form-btns"><button type="submit" class="sac-btn sac-primary" data-sac="wsave">{save}</button><button type="button" class="sac-btn" data-sac="wcancel">Annuler</button></div></form>"#,
        nom = wfield(
            ContenantField::Nom,
            "Nom (flasque, bidon, poche à eau…)",
            "",
            f.draft,
            err(ContenantField::Nom),
            "text"
        ),
        cap = wfield(
            ContenantField::Contenance,
            "Contenance",
            "L",
            f.draft,
            err(ContenantField::Contenance),
            "decimal"
        ),
        qte = wfield(
            ContenantField::Quantite,
            "Quantité",
            "",
            f.draft,
            err(ContenantField::Quantite),
            "numeric"
        ),
        vide = wfield(
            ContenantField::MasseVide,
            "Masse à vide (facultatif)",
            "g",
            f.draft,
            err(ContenantField::MasseVide),
            "decimal"
        ),
        plein = f.draft.plein,
        filtre = f.draft.filtre,
        save = if f.editing.is_some() {
            "Enregistrer"
        } else {
            "Ajouter"
        },
    )
}

/// The Eau column (replaces the US-28 placeholder).
pub fn eau_column(w: &WaterPanel<'_>) -> String {
    let mut html = String::new();
    if let Some(run) = &w.run {
        if run.stock.is_empty() {
            html.push_str(
                r#"<p class="sac-ph">Aucun contenant d’eau dans le sac de cette sortie.</p>"#,
            );
        }
        for s in run.stock {
            for (k, left) in s.units.iter().enumerate() {
                let n = if s.units.len() > 1 {
                    format!("{} {}", s.nom, k + 1)
                } else {
                    s.nom.clone()
                };
                html.push_str(&format!(
                    r#"<div class="sac-item sac-witem"><div class="sac-it"><p class="sac-name">{} · reste {}</p><p class="sac-meta">sur {}</p>{}</div></div>"#,
                    esc(&n),
                    format_litres(*left),
                    format_litres(s.contenance_l),
                    fill_bar(left / s.contenance_l.max(1e-9))
                ));
            }
        }
        if !run.stock.is_empty() {
            let water: f64 = run.stock.iter().map(StockContenant::left_l).sum();
            let refilling = run.refill_left_s > 0.0;
            let drink_off = run.paused || water < 1e-9;
            let drink_title = if run.paused {
                r#" title="En pause : reprenez (Espace) pour boire""#
            } else if water < 1e-9 {
                r#" title="Contenants vides""#
            } else {
                ""
            };
            let potable = run.near.is_none_or(|n| n.potable);
            // US-38 (38.1 A): a filter in the Sac fills a source without a
            // potability tag « filtrée »; the source keeps its label.
            let filter = run.stock.iter().any(|s| s.filtre);
            let refill_label = if run.can_refill && !potable && filter {
                "Remplir et filtrer"
            } else if run.can_refill && !potable {
                "Remplir ?"
            } else {
                "Remplir"
            };
            let refill_off = run.paused || !run.can_refill || run.units_to_fill == 0 || refilling;
            let refill_title = if run.paused {
                "En pause : reprenez (Espace)"
            } else if refilling {
                "Remplissage en cours"
            } else if !run.can_refill {
                "Approchez-vous à 15 m d’un point d’eau"
            } else if run.units_to_fill == 0 {
                "Contenants déjà pleins"
            } else if !potable && filter {
                "Source : potabilité non garantie · filtre dans le Sac (20 s par contenant)"
            } else if !potable {
                "Source : potabilité non garantie (à traiter ou filtrer dans la réalité)"
            } else {
                "Remplir tous les contenants (20 s par contenant)"
            };
            html.push_str(&format!(
                r#"<div class="sac-wbtns"><button type="button" class="sac-btn sac-eat" data-sac="drink"{d}{dt}>Boire</button><button type="button" class="sac-btn sac-eat" data-sac="refill"{r} title="{rt}">{rl}</button></div>"#,
                d = if drink_off { " disabled" } else { "" },
                dt = drink_title,
                r = if refill_off { " disabled" } else { "" },
                rt = refill_title,
                rl = refill_label,
            ));
            if run.can_refill && !potable {
                html.push_str(&format!(
                    r#"<p class="sac-note sac-warn">Source : {NON_GARANTIE}.{}</p>"#,
                    if filter {
                        " Eau « filtrée » : la filtration ne garantit pas la potabilité (virus, produits chimiques)."
                    } else {
                        ""
                    }
                ));
            }
        }
        html.push_str(&format!(
            r#"<p class="sac-run" id="sac-water-run">{}</p><p class="sac-run" id="sac-water-near">{}</p>"#,
            if w.blank_dynamic {
                String::new()
            } else {
                run_water_line(run)
            },
            if w.blank_dynamic {
                String::new()
            } else {
                near_line(run.near)
            },
        ));
        html.push_str(r#"<p class="sac-k">Préparation</p>"#);
    }
    for (i, c) in w.contenants.iter().enumerate() {
        if let Some(f) = w.form.as_ref().filter(|f| f.editing == Some(i)) {
            html.push_str(&wform_markup(f));
            continue;
        }
        let frac = if c.plein_au_depart { 1.0 } else { 0.0 };
        html.push_str(&format!(
            r#"<div class="sac-item"><div class="sac-it"><p class="sac-name">{}</p><!--cat:w:{i}--><p class="sac-meta">{}</p>{}</div><button type="button" class="sac-btn sac-small" data-sac="wedit" data-i="{i}" aria-label="Modifier {n}">Modifier</button><button type="button" class="sac-x" data-sac="wdel" data-i="{i}" aria-label="Supprimer {n}" title="Supprimer">×</button></div>"#,
            esc(&contenant_title(c)),
            esc(&contenant_meta(c)),
            fill_bar(frac),
            n = esc(&c.nom),
        ));
    }
    if w.contenants.is_empty() && w.run.is_none() {
        html.push_str(r#"<p class="sac-ph">Aucun contenant : ajoutez vos flasques, bidons ou poche à eau.</p>"#);
    }
    match w.form.as_ref().filter(|f| f.editing.is_none()) {
        Some(f) => html.push_str(&wform_markup(f)),
        None if w.contenants.len() < MAX_CONTENANTS => html.push_str(
            r#"<button type="button" class="sac-add" data-sac="wadd">+ Ajouter un contenant</button>"#,
        ),
        None => {}
    }
    html.push_str(&format!(
        r#"<p class="sac-wsweat">{}</p>"#,
        esc(w.sweat_line)
    ));
    if let Some(r) = w.route {
        html.push_str(&format!(
            r#"<p class="sac-wroute">{}</p>"#,
            esc(&route_water_text(r))
        ));
    }
    html.push_str(&format!(
        r#"<p class="sac-note">{} {}</p>"#,
        esc(AIDE_ELECTROLYTES),
        esc(AIDE_POTABILITE)
    ));
    html
}

#[cfg(test)]
mod tests {
    use super::super::hydratation::tests::flasques;
    use super::super::hydratation::Hydration;
    use super::super::model::Zones;
    use super::super::params::Params;
    use super::*;

    fn h() -> &'static HParams {
        &Params::v1().hydratation
    }

    fn sp() -> SweatProfile {
        SweatProfile::of(Params::v1(), None, &Zones::new(Params::v1(), None))
    }

    #[test]
    fn litres_and_rates_never_negative() {
        for x in [-0.0, -0.02, -1.0, f64::NAN] {
            assert_eq!(format_litres(x), "0,0\u{202f}L");
            assert_eq!(format_rate_l_h(x), "0,0\u{202f}L/h");
        }
    }

    #[test]
    fn french_formats() {
        assert_eq!(format_litres(0.5), "0,5\u{202f}L");
        assert_eq!(format_litres(0.35), "0,35\u{202f}L");
        assert_eq!(format_litres(1.0), "1,0\u{202f}L");
        assert_eq!(format_rate_l_h(1.0), "1,0\u{202f}L/h");
        assert_eq!(format_deficit(0.008), "−0,8\u{202f}%");
        assert_eq!(format_deficit(0.0), "0,0\u{202f}%");
        assert_eq!(format_deficit(0.0241), "−2,4\u{202f}%");
        assert_eq!(contenant_title(&flasques()), "Flasque · ×\u{a0}2");
        assert_eq!(
            contenant_meta(&flasques()),
            "0,5\u{202f}L chacun · pleins au départ · 30\u{202f}g à vide"
        );
    }

    #[test]
    fn sweat_texts_default_to_measure() {
        assert_eq!(sweat_rate_text(&sp()), "1,0\u{202f}L/h · à mesurer");
        let line = sweat_line(h(), &sp(), None);
        assert_eq!(
            line,
            "Sueur estimée\u{a0}: 1,0\u{202f}L/h · à mesurer (profil)"
        );
        let hot = sweat_line(h(), &sp(), Some(30.0));
        assert!(
            hot.contains("à 30\u{202f}°C ressentis, Z2\u{a0}: ≈\u{a0}1,4\u{202f}L/h"),
            "{hot}"
        );
        let m = SweatProfile {
            measured: true,
            rate_l_h: 1.4,
            ref_temp_c: -3.0,
            ref_zone: 3,
            ..sp()
        };
        assert_eq!(
            sweat_rate_text(&m),
            "1,4\u{202f}L/h · mesuré à −3\u{202f}°C, Z3"
        );
        assert!(AIDE_PESEE.contains("masse avant − masse après + boisson bue"));
    }

    #[test]
    fn hud_and_pill_texts() {
        assert_eq!(hud_water(0.6), "0,6\u{202f}L");
        assert_eq!(hud_hydration(0.008), "Hydratation −0,8\u{202f}%");
        assert_eq!(
            dehydration_text(0.024, 0.988),
            "Déshydratation −2,4\u{202f}% · plafond −1\u{202f}% VO2R · Sac\u{a0}: O"
        );
        assert_eq!(near_text(true), "Point d’eau · Remplir\u{a0}: O");
        assert!(near_text(false).contains("potabilité non garantie"));
        assert_eq!(refilling_text(39.2), "Remplissage · 40\u{a0}s");
        for t in [
            dehydration_text(0.03, 0.97),
            near_text(false),
            EMPTY_TEXT.to_string(),
            refilling_text(20.0),
        ] {
            assert!(is_water_pill(&t), "{t}");
        }
        assert!(!is_water_pill(
            "Réserves basses (25\u{202f}%) · Sac\u{a0}: O"
        ));
    }

    #[test]
    fn pill_priorities() {
        let low = "Réserves basses (20\u{202f}%) · Sac\u{a0}: O";
        let reminder = "45\u{202f}min sans glucides · Sac\u{a0}: O";
        let all = WaterState {
            refill_left_s: None,
            dehydrated: Some((0.03, 0.97)),
            near: Some(true),
            empty: true,
            filter: false,
        };
        assert_eq!(
            water_pill(&all, None),
            WaterPill::Show(dehydration_text(0.03, 0.97))
        );
        assert_eq!(
            water_pill(&all, Some(low)),
            WaterPill::Keep,
            "low reserves first"
        );
        assert_eq!(
            water_pill(&all, Some(reminder)),
            WaterPill::Show(dehydration_text(0.03, 0.97))
        );
        let near = WaterState {
            near: Some(false),
            empty: true,
            ..WaterState::default()
        };
        assert_eq!(water_pill(&near, Some(reminder)), WaterPill::Keep);
        assert_eq!(
            water_pill(&near, Some(EMPTY_TEXT)),
            WaterPill::Show(near_text(false))
        );
        let empty = WaterState {
            empty: true,
            ..WaterState::default()
        };
        assert_eq!(water_pill(&empty, None), WaterPill::Show(EMPTY_TEXT.into()));
        assert_eq!(
            water_pill(&empty, Some(EMPTY_TEXT)),
            WaterPill::Show(EMPTY_TEXT.into()),
            "refreshed"
        );
        assert_eq!(
            water_pill(&WaterState::default(), Some(EMPTY_TEXT)),
            WaterPill::Hide
        );
        assert_eq!(
            water_pill(&WaterState::default(), Some(low)),
            WaterPill::Keep
        );
        let refill = WaterState {
            refill_left_s: Some(12.0),
            ..all
        };
        assert_eq!(
            water_pill(&refill, None),
            WaterPill::Show(refilling_text(12.0))
        );
    }

    #[test]
    fn route_and_bilan_texts() {
        let w = RouteWater {
            points: 2,
            non_guaranteed: 1,
        };
        assert_eq!(
            route_water_text(w),
            "Points d’eau sur l’itinéraire\u{a0}: 2 · dont 1 source « potabilité non garantie »"
        );
        assert_eq!(
            route_row_water(w),
            "2 points d’eau · dont 1 potabilité non garantie"
        );
        assert_eq!(route_row_water(RouteWater::default()), "");
        let rows = bilan_rows(&HydrationBilan {
            drunk_l: 0.8,
            lost_l: 1.4,
            end_deficit: 0.012,
            max_deficit: 0.015,
            refills: 1,
            beyond_s: 0.0,
        });
        assert_eq!(rows[0], ("Eau bue", "0,8\u{202f}L".to_string()));
        assert_eq!(
            rows[1].1,
            "perte sudorale estimée 1,4\u{202f}L · −1,2\u{202f}% (au plus bas −1,5\u{202f}%) · remplissages\u{a0}: 1"
        );
    }

    fn panel<'a>(
        c: &'a [Contenant],
        line: &'a str,
        run: Option<WaterRunView<'a>>,
    ) -> WaterPanel<'a> {
        WaterPanel {
            contenants: c,
            form: None,
            sweat_line: line,
            route: Some(RouteWater {
                points: 2,
                non_guaranteed: 1,
            }),
            run,
            blank_dynamic: false,
        }
    }

    #[test]
    fn eau_column_preparation() {
        let c = [flasques()];
        let line = sweat_line(h(), &sp(), None);
        let html = eau_column(&panel(&c, &line, None));
        for needle in [
            "Flasque · ×\u{a0}2",
            "0,5\u{202f}L chacun · pleins au départ",
            "sac-fill",
            "width:100%",
            r#"data-sac="wedit" data-i="0""#,
            r#"data-sac="wdel" data-i="0""#,
            "+ Ajouter un contenant",
            "1,0\u{202f}L/h · à mesurer (profil)",
            "Points d’eau sur l’itinéraire\u{a0}: 2",
            "Électrolytes et hyponatrémie hors périmètre",
            "potabilité non garantie",
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains("Boire"));
        // Empty and the form.
        let draft = ContenantDraft::default();
        let errors = [(
            ContenantField::Contenance,
            super::super::hydratation::ERR_CAPACITY,
        )];
        let mut p = panel(&[], &line, None);
        p.form = Some(ContenantFormView {
            editing: None,
            draft: &draft,
            errors: &errors,
        });
        let html = eau_column(&p);
        assert!(html.contains("Aucun contenant"));
        assert!(html.contains(r#"id="sac-w-cap""#) && html.contains(r#"data-sac="wplein""#));
        assert!(html.contains(super::super::hydratation::ERR_CAPACITY));
        assert!(!html.contains("+ Ajouter un contenant"));
    }

    #[test]
    fn eau_column_in_the_realiste_boire_and_remplir() {
        let c = [flasques()];
        let mut hy = Hydration::new(sp(), 70.0);
        hy.load(&c);
        hy.drink(h()).unwrap();
        let near = NearPoint {
            title: "Fuente".into(),
            distance_m: 8.0,
            potable: false,
        };
        let run = WaterRunView {
            stock: &hy.stock,
            paused: false,
            refill_left_s: 0.0,
            units_to_fill: hy.units_to_fill(),
            drunk_l: hy.drunk_l,
            lost_l: 0.2,
            deficit: 0.0,
            rate_l_h: 1.0,
            near: Some(&near),
            can_refill: true,
        };
        let line = "x";
        let html = eau_column(&panel(&c, line, Some(run)));
        assert!(html.contains("Flasque 1 · reste 0,35\u{202f}L"));
        assert!(html.contains("Flasque 2 · reste 0,5\u{202f}L"));
        assert!(html.contains(r#"data-sac="drink">Boire<"#), "{html}");
        assert!(html.contains(">Remplir ?<"));
        assert!(html.contains("Source : potabilité non garantie."));
        assert!(html.contains("Bu\u{a0}: 0,15\u{202f}L"));
        assert!(html.contains("Fuente à 8\u{202f}m · potabilité non garantie"));
        assert!(!html.contains(" disabled"));
        // Far from the point, potable: « Remplir » off; paused: both off.
        let far = WaterRunView {
            can_refill: false,
            ..run
        };
        let html = eau_column(&panel(&c, line, Some(far)));
        assert!(html.contains(r#"data-sac="refill" disabled"#) && html.contains(">Remplir<"));
        let paused = WaterRunView {
            paused: true,
            ..run
        };
        let html = eau_column(&panel(&c, line, Some(paused)));
        assert_eq!(html.matches(" disabled").count(), 2);
        // Empty containers: « Boire » off.
        let mut dry = hy.clone();
        while dry.drink(h()).is_ok() {}
        let empty = WaterRunView {
            stock: &dry.stock,
            ..run
        };
        assert!(eau_column(&panel(&c, line, Some(empty))).contains(r#"data-sac="drink" disabled"#));
        // Dynamic texts by id; blank for the change detection.
        let mut p = panel(&c, line, Some(run));
        p.blank_dynamic = true;
        assert!(!eau_column(&p).contains("Bu\u{a0}:"));
        assert_eq!(water_dynamic_texts(&p).len(), 2);
        assert_eq!(near_line(None), "Aucun point d’eau à moins de 500\u{202f}m");
    }
}
