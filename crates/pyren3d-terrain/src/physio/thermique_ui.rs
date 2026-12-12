//! Wording and markup of the clothing and the thermal balance (US-31): the
//! Vêtements column of the Sac (MockSac: « Veste imperméable · Imperméable ·
//! 320 g » with the worn switch, « + Ajouter une couche », the header « clo
//! indicatif · à confirmer (ISO 9920) »), « Mettre / Retirer » in the
//! Réaliste, the bar « Isolation portée vs requise (ISO 11079) · à l'effort
//! prévu » with its « plage requise » band and « porté » marker, the HUD
//! line « Thermique », the pill « Vous avez froid », the bilan row and the
//! help texts. French typography: narrow no-break spaces before units,
//! decimal comma, « − ». The viewer paints these strings and routes clicks
//! by `data-sac`.

use super::model::{Conditions as At, Engine, Modifiers};
use super::params::{Params, Vetements as VParams};
use super::profile::Profile;
use super::thermique::{
    du_bois_m2, most_demanding, Couche, CoucheDraft, CoucheField, Required, RunLayer, ThermalBilan,
    ThermalState, ThermalWeather, TypeCouche, WornLayer, MAX_COUCHES, TYPE_SELECT_ID,
};
use crate::sun::utc_to_madrid;
use crate::weather::atmo::temperature_at;
use crate::weather::cache::Source;
use crate::weather::openmeteo::{CellValues, Reading};
use crate::weather::params::MeteoParams;
use crate::weather::ui::format_temp;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// « 0,36 clo ».
pub fn format_clo(c: f64) -> String {
    let c = if c > 0.0 { c } else { 0.0 };
    format!("{}\u{a0}clo", format!("{c:.2}").replace('.', ","))
}

/// « 320 g ».
fn format_g(g: f64) -> String {
    format!("{:.0}\u{202f}g", g.max(0.0))
}

/// The column header (the mock's « clo (ISO 9920) », honest version).
pub const CLO_HEADER: &str = "clo indicatif · à confirmer (ISO 9920)";
/// The footnote of the bar (the mock's « Valeurs de clo et plage IREQ
/// illustratives »).
pub const BAR_NOTE: &str = "Valeurs de clo et plage IREQ indicatives : clo par défaut repris de l’ASHRAE, à vérifier contre l’ISO 9920 ; IREQ de l’ISO 11079, modèle simplifié.";
pub const BAR_TITLE: &str = "Isolation portée vs requise (ISO 11079) · à l’effort prévu";
pub const OUT_OF_DOMAIN: &str = "hors domaine IREQ (> 10\u{a0}°C)";
pub const COLD_TEXT: &str = "Vous avez froid · Sac\u{a0}: O";
/// Help line (index.html says the same).
pub const AIDE_VETEMENTS: &str = "Couches portées : isolation comparée à l’IREQ (ISO 11079) au métabolisme du moment. Froid : le Souffle se recharge 30 % moins vite (FC et plafond inchangés). Trop couvert : plus de sueur. Pluie : une couche non imperméable perd la moitié de son isolation sans veste imperméable portée. Mettre ou retirer une couche : 30 s d’arrêt. Les vêtements ne changent pas la couleur de tenue vue par les autres.";

/// « Imperméable · 320 g · 0,36 clo (défaut du type) ».
pub fn couche_meta(v: &VParams, c: &Couche) -> String {
    format!(
        "{} · {} · {}{}",
        if c.impermeable {
            "Imperméable"
        } else {
            "Non imperméable"
        },
        format_g(c.masse_g),
        format_clo(c.clo_used(v)),
        if c.clo_is_default() {
            " (défaut du type)"
        } else {
            " (saisi)"
        }
    ) + if c.coupe_vent { " · coupe-vent" } else { "" }
}

/// The one-line form of [`couche_meta`] in the Sac's rows:
/// « Imperméable · 320 g · 0,36 clo* », « * » marking the type's default clo
/// (the long form is the row's tooltip).
pub fn couche_meta_short(v: &VParams, c: &Couche) -> String {
    format!(
        "{} · {} · {}{}",
        if c.impermeable {
            "Imperméable"
        } else {
            "Non imperméable"
        },
        format_g(c.masse_g),
        format_clo(c.clo_used(v)),
        if c.clo_is_default() { "*" } else { "" }
    ) + if c.coupe_vent { " · coupe-vent" } else { "" }
}

/// HUD: « confort », « froid », « chaud », « couche 25 s ».
pub fn hud_thermal(state: ThermalState, change_left_s: f64) -> String {
    let mut t = state.key().to_string();
    if change_left_s > 0.0 {
        t.push_str(&format!(" · couche {:.0}\u{a0}s", change_left_s.ceil()));
    }
    t
}

/// « Changement de couche · 25 s ».
pub fn changing_text(left_s: f64) -> String {
    format!(
        "Changement de couche · {:.0}\u{a0}s",
        left_s.max(0.0).ceil()
    )
}

/// A pill of ours.
pub fn is_thermal_pill(text: &str) -> bool {
    text == COLD_TEXT || text.starts_with("Changement de couche · ")
}

/// What the thermal pill does this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum ThermalPill {
    Keep,
    /// Text, seconds, alert.
    Show(String, f64, bool),
    Hide,
}

/// The state behind the pill.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PillState {
    /// A layer change under way: seconds left.
    pub change_left_s: Option<f64>,
    /// « Vous avez froid » is due (entering Froid, then every 10 min).
    pub cold_due: bool,
}

/// Priorities: low reserves and the 45 min reminder (US-28), « Remplissage »
/// and « Déshydratation » (US-29) are never replaced; ours replace ours,
/// nothing, or the low-priority water pills (« Point d'eau », « Flasques
/// vides »). The change pill is refreshed every frame (1 s); « Vous avez
/// froid » is shown once for 6 s (discreet, not spammy). Returns whether
/// the cold message was consumed with the decision.
pub fn thermal_pill(s: &PillState, shown: Option<&str>) -> (ThermalPill, bool) {
    let ours = shown.is_some_and(is_thermal_pill);
    let free = shown.is_none()
        || ours
        || shown.is_some_and(|t| t.starts_with("Point d’eau") || t.starts_with("Flasques vides"));
    if let Some(left) = s.change_left_s {
        return if free {
            (ThermalPill::Show(changing_text(left), 1.0, false), false)
        } else {
            (ThermalPill::Keep, false)
        };
    }
    if s.cold_due && free {
        return (ThermalPill::Show(COLD_TEXT.to_string(), 6.0, false), true);
    }
    if shown.is_some_and(|t| t.starts_with("Changement de couche · ")) {
        return (ThermalPill::Hide, false);
    }
    (ThermalPill::Keep, false)
}

fn chrono_min(s: f64) -> String {
    let m = (s.max(0.0) / 60.0).round() as u64;
    if m >= 60 {
        format!("{}\u{a0}h\u{a0}{:02}", m / 60, m % 60)
    } else {
        format!("{m}\u{a0}min")
    }
}

/// The bilan row « Thermique ».
pub fn bilan_rows(b: &ThermalBilan) -> Vec<(&'static str, String)> {
    vec![(
        "Thermique",
        format!(
            "froid {} · confort {} · chaud {} · changements de couche\u{a0}: {}",
            chrono_min(b.froid_s),
            chrono_min(b.confort_s),
            chrono_min(b.chaud_s),
            b.changes
        ),
    )]
}

// ---------------------------------------------------------------------------
// The isolation bar

/// What the bar shows.
#[derive(Clone, Debug, PartialEq)]
pub enum BarView {
    /// No complete profile: no planned effort.
    NoProfile,
    /// No weather yet.
    Loading,
    Ready(Box<BarReady>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct BarReady {
    pub ireq_min_clo: f64,
    pub ireq_neutral_clo: f64,
    pub in_domain: bool,
    /// Worn, corrected (wind, speed, wetting), clo.
    pub effective_clo: f64,
    /// Worn, basic, dry, clo.
    pub worn_clo: f64,
    pub wetted: bool,
    /// « zone 2 · 2 400 m · 14 h : −3 °C, vent 20 km/h ».
    pub context: String,
    /// Open-Meteo values are displayed.
    pub credit: bool,
}

/// The planned effort of the bar: the middle of zone 2 on the flat at
/// altitude `z` (the US-25 / US-27 reference effort). `(M W/m², speed m/s)`.
pub fn planned_effort(p: &Params, profile: &Profile, z: f64) -> (f64, f64) {
    let engine = Engine::new(profile.athlete(p));
    let at = At {
        slope: 0.0,
        altitude_m: z,
        m_tech: 1.0,
        moving: true,
    };
    let r = engine.instant(
        &engine.start(),
        engine.reference_effort(),
        at,
        &Modifiers::default(),
    );
    let area = du_bois_m2(profile.mass_kg, p.vetements.taille_hypothese_m);
    (r.power_w / area, r.speed_mps)
}

fn worn_of(v: &VParams, couches: &[Couche]) -> Vec<WornLayer> {
    couches
        .iter()
        .filter(|c| c.portee_au_depart)
        .map(|c| WornLayer {
            clo: c.clo_used(v),
            impermeable: c.impermeable,
        })
        .collect()
}

/// The bar of the Sac: the forecast's most demanding hour still to come at
/// altitude `z` (highest IREQ_min; humidity of the current values, the
/// hours have none), else the values in use now (scenario, fallback); the
/// layers worn at the start; the planned effort of the profile.
#[allow(clippy::too_many_arguments)]
pub fn sac_bar(
    p: &Params,
    mp: &MeteoParams,
    profile: Option<&Profile>,
    couches: &[Couche],
    forecast: Option<&Reading>,
    current: Option<(CellValues, Source)>,
    z: f64,
    now_ms: f64,
) -> BarView {
    let Some(profile) = profile else {
        return BarView::NoProfile;
    };
    let v = &p.vetements;
    let z = (z / 100.0).round() * 100.0;
    let now_s = (now_ms / 1_000.0) as i64;
    let mut hours: Vec<(Option<i64>, ThermalWeather)> = Vec::new();
    if let Some(r) = forecast {
        for h in r.forecast.iter().filter(|h| h.time_s > now_s - 3_600) {
            hours.push((
                Some(h.time_s),
                ThermalWeather {
                    t_c: temperature_at(mp, h.t_c, r.now.elevation_m, z),
                    rh_pct: r.now.rh_pct,
                    wind_mps: h.wind_kmh / 3.6,
                    precip_mm_h: h.precip_mm,
                },
            ));
        }
    }
    if hours.is_empty() {
        if let Some((values, source)) = current {
            let c = crate::weather::conditions_at(mp, &values, source, z);
            hours.push((None, ThermalWeather::of(&c)));
        }
    }
    if hours.is_empty() {
        return BarView::Loading;
    }
    let (m, speed) = planned_effort(p, profile, z);
    let worn = worn_of(v, couches);
    let Some(r) = most_demanding(v, &worn, &hours, m, speed) else {
        return BarView::Loading;
    };
    BarView::Ready(Box::new(ready(&r, z)))
}

fn ready(r: &Required, z: f64) -> BarReady {
    let when = match r.hour_s {
        Some(t) => format!(
            "{}\u{a0}h",
            utc_to_madrid((t - 1_800) as f64 * 1_000.0).hour
        ),
        None => "maintenant".to_string(),
    };
    let mut context = format!(
        "zone 2 · {} · {}\u{a0}: {}, vent {:.0}\u{a0}km/h",
        crate::format_metres(z),
        when,
        format_temp(r.t_c),
        r.wind_mps * 3.6
    );
    if r.balance.wetted {
        context.push_str(" · pluie : couches mouillées");
    }
    let b = &r.balance;
    BarReady {
        ireq_min_clo: b.ireq_min_clo,
        ireq_neutral_clo: b.ireq_neutral_clo,
        in_domain: b.in_domain,
        effective_clo: b.effective_clo,
        worn_clo: b.worn_clo,
        wetted: b.wetted,
        context,
        credit: true,
    }
}

/// The bar's markup (below the three columns).
pub fn bar_markup(bar: &BarView) -> String {
    let body = match bar {
        BarView::NoProfile => {
            r#"<p class="sac-note">Profil requis pour l’effort prévu (Mon profil).</p>"#.to_string()
        }
        BarView::Loading => r#"<p class="sac-note">Météo en cours de chargement…</p>"#.to_string(),
        BarView::Ready(b) => {
            let max = 1.5_f64
                .max(b.ireq_neutral_clo * 1.25)
                .max(b.effective_clo * 1.25);
            let pct = |c: f64| (c / max * 100.0).clamp(0.0, 100.0);
            let band = if b.in_domain {
                format!(
                    r#"<span class="sac-ibar-band" style="left:{:.1}%;width:{:.1}%" title="plage requise"></span>"#,
                    pct(b.ireq_min_clo),
                    (pct(b.ireq_neutral_clo) - pct(b.ireq_min_clo)).max(0.5)
                )
            } else {
                String::new()
            };
            let marker = format!(
                r#"<span class="sac-ibar-worn" style="left:{:.1}%" title="porté"></span>"#,
                pct(b.effective_clo)
            );
            let required = if b.in_domain {
                format!(
                    "plage requise {} – {}",
                    format_clo(b.ireq_min_clo).replace("\u{a0}clo", ""),
                    format_clo(b.ireq_neutral_clo)
                )
            } else {
                OUT_OF_DOMAIN.to_string()
            };
            format!(
                r#"<div class="sac-ibar" role="img" aria-label="{aria}">{band}{marker}</div><p class="sac-ilegend"><span class="sac-iband-k">{required}</span> · <span class="sac-iworn-k">porté {worn}</span> <span class="sac-dim">(base {base}, corrigé vent et allure)</span></p><p class="sac-note">{ctx}</p>"#,
                aria = esc(&format!(
                    "{required}, porté {}",
                    format_clo(b.effective_clo)
                )),
                worn = format_clo(b.effective_clo),
                base = format_clo(b.worn_clo),
                ctx = esc(&b.context),
            )
        }
    };
    format!(
        r#"<div class="sac-iso" id="sac-iso"><p class="sac-k">{BAR_TITLE}</p>{body}<p class="sac-note">* {}</p></div>"#,
        esc(BAR_NOTE)
    )
}

// ---------------------------------------------------------------------------
// The Vêtements column

/// The inline layer form.
#[derive(Clone, Copy, Debug)]
pub struct CoucheFormView<'a> {
    pub editing: Option<usize>,
    pub draft: &'a CoucheDraft,
    pub errors: &'a [(CoucheField, &'static str)],
}

/// The run seen from the Vêtements column.
#[derive(Clone, Copy, Debug)]
pub struct ClothingRunView<'a> {
    pub layers: &'a [RunLayer],
    pub paused: bool,
    pub change_left_s: f64,
    pub refilling: bool,
    pub state: ThermalState,
    pub active: bool,
}

/// Everything the Vêtements column and the bar show.
#[derive(Clone, Debug)]
pub struct ClothingPanel<'a> {
    pub couches: &'a [Couche],
    pub form: Option<CoucheFormView<'a>>,
    pub run: Option<ClothingRunView<'a>>,
    pub bar: &'a BarView,
    pub blank_dynamic: bool,
}

/// « Thermique : confort · changement de couche 12 s ».
pub fn run_clothing_line(r: &ClothingRunView<'_>) -> String {
    let mut t = if r.active {
        format!("Thermique\u{a0}: {}", r.state.key())
    } else {
        "Thermique\u{a0}: inactif (pas de météo)".to_string()
    };
    if r.change_left_s > 0.0 {
        t.push_str(&format!(
            " · changement de couche {:.0}\u{a0}s",
            r.change_left_s.ceil()
        ));
    }
    if r.paused {
        t.push_str(" · pause");
    }
    t
}

/// Texts written every frame by id.
pub fn clothing_dynamic_texts(c: &ClothingPanel<'_>) -> Vec<(&'static str, String)> {
    match &c.run {
        Some(r) => vec![("sac-vet-run", run_clothing_line(r))],
        None => Vec::new(),
    }
}

fn vfield(
    f: CoucheField,
    label: &str,
    unit: &str,
    draft: &CoucheDraft,
    error: &str,
    mode: &str,
    placeholder: &str,
) -> String {
    format!(
        r#"<label class="sac-fl" for="{id}"><span>{label}</span><span class="sac-in"><input id="{id}" type="text" inputmode="{mode}" autocomplete="off" value="{v}" placeholder="{ph}"{inv} aria-describedby="{id}-err"/>{unit}</span><span class="sac-err" id="{id}-err">{e}</span></label>"#,
        id = f.id(),
        v = esc(draft.get(f)),
        ph = esc(placeholder),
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

fn vform_markup(v: &VParams, f: &CoucheFormView<'_>) -> String {
    let err = |k: CoucheField| {
        f.errors
            .iter()
            .find(|(g, _)| *g == k)
            .map_or("", |(_, e)| *e)
    };
    let options: String = TypeCouche::ALL
        .iter()
        .map(|t| {
            format!(
                r#"<option value="{}"{}>{}</option>"#,
                t.key(),
                if *t == f.draft.type_couche {
                    " selected"
                } else {
                    ""
                },
                esc(t.label())
            )
        })
        .collect();
    let placeholder = match f.draft.type_couche.default_clo(v) {
        Some(c) => format!(
            "{} (défaut du type)",
            format_clo(c).replace("\u{a0}clo", "")
        ),
        None => "requis".to_string(),
    };
    format!(
        r#"<form class="sac-form" id="sac-vform" novalidate>{nom}<label class="sac-fl" for="{TYPE_SELECT_ID}"><span>Type</span><select id="{TYPE_SELECT_ID}" class="sac-select">{options}</select></label>{masse}{clo}<div class="sac-fl"><span>Imperméable</span><button type="button" class="sac-switch" role="switch" data-sac="vimp" aria-checked="{imp}" aria-label="Imperméable"><span class="sac-knob"></span></button></div><div class="sac-fl"><span>Coupe-vent</span><button type="button" class="sac-switch" role="switch" data-sac="vvent" aria-checked="{vent}" aria-label="Coupe-vent"><span class="sac-knob"></span></button></div><div class="sac-fl"><span>Portée au départ</span><button type="button" class="sac-switch" role="switch" data-sac="vporte" aria-checked="{porte}" aria-label="Portée au départ"><span class="sac-knob"></span></button></div><div class="sac-form-btns"><button type="submit" class="sac-btn sac-primary" data-sac="vsave">{save}</button><button type="button" class="sac-btn" data-sac="vcancel">Annuler</button></div></form>"#,
        nom = vfield(
            CoucheField::Nom,
            "Nom",
            "",
            f.draft,
            err(CoucheField::Nom),
            "text",
            ""
        ),
        masse = vfield(
            CoucheField::Masse,
            "Masse",
            "g",
            f.draft,
            err(CoucheField::Masse),
            "decimal",
            ""
        ),
        clo = vfield(
            CoucheField::Clo,
            "clo (facultatif, indicatif)",
            "clo",
            f.draft,
            err(CoucheField::Clo),
            "decimal",
            &placeholder
        ),
        imp = f.draft.impermeable,
        porte = f.draft.portee,
        vent = f.draft.coupe_vent,
        save = if f.editing.is_some() {
            "Enregistrer"
        } else {
            "Ajouter"
        },
    )
}

/// The Vêtements column (replaces the US-28 placeholder).
pub fn vetements_column(v: &VParams, c: &ClothingPanel<'_>) -> String {
    let mut html = format!(r#"<p class="sac-note sac-clo-h">{CLO_HEADER}</p>"#);
    if let Some(run) = &c.run {
        if run.layers.is_empty() {
            html.push_str(r#"<p class="sac-ph">Aucune couche dans le sac de cette sortie.</p>"#);
        }
        let busy = run.change_left_s > 0.0;
        for (i, l) in run.layers.iter().enumerate() {
            let off = run.paused || busy || run.refilling;
            let title = if run.paused {
                "En pause : reprenez (Espace)"
            } else if busy {
                "Changement de couche en cours"
            } else if run.refilling {
                "Remplissage en cours"
            } else {
                "30 s d’arrêt"
            };
            html.push_str(&format!(
                r#"<div class="sac-item sac-vitem"><div class="sac-it"><p class="sac-name">{} · {}</p><p class="sac-meta">{} · {}</p></div><button type="button" class="sac-btn sac-eat" data-sac="vtoggle" data-i="{i}"{} title="{title}">{}</button></div>"#,
                esc(&l.nom),
                if l.worn { "portée" } else { "dans le sac" },
                if l.impermeable {
                    "Imperméable"
                } else {
                    "Non imperméable"
                },
                format_clo(l.clo),
                if off { " disabled" } else { "" },
                if l.worn { "Retirer" } else { "Mettre" },
            ));
        }
        html.push_str(&format!(
            r#"<p class="sac-run" id="sac-vet-run">{}</p>"#,
            if c.blank_dynamic {
                String::new()
            } else {
                run_clothing_line(run)
            }
        ));
        html.push_str(r#"<p class="sac-k">Préparation</p>"#);
    }
    for (i, couche) in c.couches.iter().enumerate() {
        if let Some(f) = c.form.as_ref().filter(|f| f.editing == Some(i)) {
            html.push_str(&vform_markup(v, f));
            continue;
        }
        html.push_str(&format!(
            r#"<div class="sac-item sac-vrow"><div class="sac-it"><p class="sac-name" title="{n}">{n}</p><!--cat:v:{i}--><p class="sac-meta" title="{long}">{}</p></div><button type="button" class="sac-switch sac-vworn" role="switch" data-sac="vworn" data-i="{i}" aria-checked="{}" aria-label="Portée au départ : {n}" title="Portée au départ"><span class="sac-knob"></span></button><button type="button" class="sac-x sac-vedit" data-sac="vedit" data-i="{i}" aria-label="Modifier {n}" title="Modifier">✎</button><button type="button" class="sac-x" data-sac="vdel" data-i="{i}" aria-label="Supprimer {n}" title="Supprimer">×</button></div>"#,
            esc(&couche_meta_short(v, couche)),
            couche.portee_au_depart,
            n = esc(&couche.nom),
            long = esc(&couche_meta(v, couche)),
        ));
    }
    if c.couches.is_empty() && c.run.is_none() {
        html.push_str(
            r#"<p class="sac-ph">Aucune couche : ajoutez ce que vous portez et emportez.</p>"#,
        );
    }
    match c.form.as_ref().filter(|f| f.editing.is_none()) {
        Some(f) => html.push_str(&vform_markup(v, f)),
        None if c.couches.len() < MAX_COUCHES => html.push_str(
            r#"<button type="button" class="sac-add" data-sac="vadd">+ Ajouter une couche</button>"#,
        ),
        None => {}
    }
    html
}

#[cfg(test)]
mod tests {
    use super::super::thermique::tests::{maillot, polaire, veste, vp};
    use super::super::thermique::{Thermal, ThermalWeather};
    use super::*;
    use crate::weather::ScenarioId;

    #[test]
    fn formats_and_meta() {
        assert_eq!(format_clo(0.36), "0,36\u{a0}clo");
        assert_eq!(format_clo(-1.0), "0,00\u{a0}clo");
        assert_eq!(
            couche_meta(vp(), &veste()),
            "Imperméable · 320\u{202f}g · 0,36\u{a0}clo (défaut du type)"
        );
        let typed = Couche {
            clo: Some(0.2),
            ..polaire()
        };
        assert!(couche_meta(vp(), &typed).starts_with("Non imperméable · 280"));
        assert!(couche_meta(vp(), &typed).ends_with("(saisi)"));
        assert_eq!(
            couche_meta_short(vp(), &veste()),
            "Imperméable · 320\u{202f}g · 0,36\u{a0}clo*"
        );
        assert!(couche_meta_short(vp(), &typed).ends_with("0,20\u{a0}clo"));
        assert_eq!(hud_thermal(ThermalState::Froid, 0.0), "froid");
        assert_eq!(
            hud_thermal(ThermalState::Confort, 24.2),
            "confort · couche 25\u{a0}s"
        );
    }

    #[test]
    fn pills_are_discreet_and_ranked() {
        let cold = PillState {
            change_left_s: None,
            cold_due: true,
        };
        assert_eq!(
            thermal_pill(&cold, None),
            (ThermalPill::Show(COLD_TEXT.into(), 6.0, false), true)
        );
        // Never over low reserves, the reminder, dehydration or refill.
        for other in [
            "Réserves basses (25 %) · Sac : O",
            "45 min sans glucides · Sac\u{a0}: O",
            "Déshydratation −2,4 %",
            "Remplissage · 20 s",
        ] {
            assert_eq!(thermal_pill(&cold, Some(other)), (ThermalPill::Keep, false));
        }
        // Over the low-priority water pills.
        assert!(thermal_pill(&cold, Some("Flasques vides · Sac\u{a0}: O")).1);
        let change = PillState {
            change_left_s: Some(12.0),
            cold_due: true,
        };
        assert_eq!(
            thermal_pill(&change, None).0,
            ThermalPill::Show("Changement de couche · 12\u{a0}s".into(), 1.0, false)
        );
        let idle = PillState::default();
        assert_eq!(
            thermal_pill(&idle, Some("Changement de couche · 1\u{a0}s")).0,
            ThermalPill::Hide
        );
        assert_eq!(thermal_pill(&idle, Some(COLD_TEXT)).0, ThermalPill::Keep);
        assert!(is_thermal_pill(COLD_TEXT));
        assert!(!is_thermal_pill("Point d’eau"));
    }

    #[test]
    fn bilan_row() {
        let rows = bilan_rows(&ThermalBilan {
            froid_s: 300.0,
            confort_s: 3_720.0,
            chaud_s: 0.0,
            band_s: [300.0, 3_720.0, 0.0],
            changes: 2,
        });
        assert_eq!(rows[0].0, "Thermique");
        assert_eq!(
            rows[0].1,
            "froid 5\u{a0}min · confort 1\u{a0}h\u{a0}02 · chaud 0\u{a0}min · changements de couche\u{a0}: 2"
        );
    }

    fn ready_bar(in_domain: bool) -> BarView {
        BarView::Ready(Box::new(BarReady {
            ireq_min_clo: 0.4,
            ireq_neutral_clo: 0.9,
            in_domain,
            effective_clo: 0.6,
            worn_clo: 0.81,
            wetted: false,
            context: "zone 2 · 2 400 m".into(),
            credit: true,
        }))
    }

    #[test]
    fn bar_markup_band_marker_and_domain() {
        let html = bar_markup(&ready_bar(true));
        for needle in [
            BAR_TITLE,
            "sac-ibar-band",
            "plage requise",
            "sac-ibar-worn",
            "porté 0,60\u{a0}clo",
            "indicatives",
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        let out = bar_markup(&ready_bar(false));
        assert!(out.contains(OUT_OF_DOMAIN));
        assert!(!out.contains("sac-ibar-band"));
        assert!(out.contains("sac-ibar-worn"));
        assert!(bar_markup(&BarView::NoProfile).contains("Profil requis"));
        assert!(bar_markup(&BarView::Loading).contains("chargement"));
    }

    #[test]
    fn sac_bar_from_the_weather() {
        let p = Params::v1();
        let mp = MeteoParams::v1();
        let profile = super::super::profile::tests::draft()
            .validate(true)
            .unwrap();
        let couches = [veste(), maillot()];
        let cold = ScenarioId::BeauFroid.scenario().values;
        let bar = sac_bar(
            p,
            mp,
            Some(&profile),
            &couches,
            None,
            Some((cold, Source::Scenario(ScenarioId::BeauFroid))),
            2_400.0,
            0.0,
        );
        let BarView::Ready(b) = bar else {
            panic!("ready");
        };
        assert!(b.in_domain);
        assert!(b.ireq_neutral_clo >= b.ireq_min_clo);
        assert!((b.worn_clo - 0.20).abs() < 1e-9, "only the worn shirt");
        assert!(b.context.starts_with("zone 2 · 2"));
        let hot = ScenarioId::Chaud.scenario().values;
        let BarView::Ready(h) = sac_bar(
            p,
            mp,
            Some(&profile),
            &couches,
            None,
            Some((hot, Source::Scenario(ScenarioId::Chaud))),
            500.0,
            0.0,
        ) else {
            panic!("ready");
        };
        assert!(!h.in_domain);
        assert!(bar_markup(&BarView::Ready(h)).contains(OUT_OF_DOMAIN));
        assert_eq!(
            sac_bar(p, mp, None, &couches, None, None, 0.0, 0.0),
            BarView::NoProfile
        );
        assert_eq!(
            sac_bar(p, mp, Some(&profile), &couches, None, None, 0.0, 0.0),
            BarView::Loading
        );
        // The planned effort: zone 2 on the flat, a running metabolism.
        let (m, v) = planned_effort(p, &profile, 0.0);
        assert!(m > 250.0 && v > 2.0, "{m} {v}");
    }

    #[test]
    fn vetements_column_preparation_and_run() {
        let v = vp();
        let bar = BarView::Loading;
        let couches = [veste(), polaire(), maillot()];
        let panel = ClothingPanel {
            couches: &couches,
            form: None,
            run: None,
            bar: &bar,
            blank_dynamic: false,
        };
        let html = vetements_column(v, &panel);
        for needle in [
            CLO_HEADER,
            "Veste imperméable",
            "Imperméable · 320\u{202f}g",
            "Non imperméable · 280\u{202f}g",
            r#"data-sac="vworn" data-i="0" aria-checked="false""#,
            r#"data-sac="vworn" data-i="2" aria-checked="true""#,
            "+ Ajouter une couche",
            r#"data-sac="vdel" data-i="1""#,
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains("Mettre"));
        // The form: type select, placeholder of the default, switches.
        let draft = CoucheDraft {
            type_couche: TypeCouche::Veste,
            ..CoucheDraft::default()
        };
        let errors = [(CoucheField::Masse, super::super::thermique::ERR_MASS)];
        let form = ClothingPanel {
            form: Some(CoucheFormView {
                editing: None,
                draft: &draft,
                errors: &errors,
            }),
            ..panel.clone()
        };
        let html = vetements_column(v, &form);
        assert!(html.contains(r#"<option value="veste" selected>"#));
        assert!(html.contains("0,36 (défaut du type)"));
        assert!(html.contains(r#"data-sac="vimp""#) && html.contains(r#"data-sac="vporte""#));
        assert!(html.contains(super::super::thermique::ERR_MASS));
        assert!(!html.contains("+ Ajouter une couche"));
        // In the run: Mettre / Retirer, disabled in pause or during a change.
        let mut t = Thermal::new(1.85);
        t.load(v, &couches);
        t.weather = Some(ThermalWeather {
            t_c: 0.0,
            rh_pct: 80.0,
            wind_mps: 2.0,
            precip_mm_h: 0.0,
        });
        let run = ClothingRunView {
            layers: &t.layers,
            paused: false,
            change_left_s: 0.0,
            refilling: false,
            state: ThermalState::Confort,
            active: true,
        };
        let running = ClothingPanel {
            run: Some(run),
            ..panel.clone()
        };
        let html = vetements_column(v, &running);
        assert!(html.contains(">Mettre<") && html.contains(">Retirer<"));
        assert!(html.contains("Thermique\u{a0}: confort"));
        assert!(!html.contains(r#"data-sac="vtoggle" data-i="0" disabled"#));
        let paused = ClothingPanel {
            run: Some(ClothingRunView {
                paused: true,
                ..run
            }),
            ..panel.clone()
        };
        assert!(vetements_column(v, &paused).contains(r#"data-i="0" disabled"#));
        let busy = ClothingRunView {
            change_left_s: 12.0,
            ..run
        };
        assert!(run_clothing_line(&busy).contains("changement de couche 12"));
        assert_eq!(
            clothing_dynamic_texts(&ClothingPanel {
                run: Some(busy),
                ..panel.clone()
            })[0]
                .0,
            "sac-vet-run"
        );
        assert!(clothing_dynamic_texts(&panel).is_empty());
    }
}
