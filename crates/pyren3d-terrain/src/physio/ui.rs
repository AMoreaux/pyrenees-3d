//! Markup and wording of the profile form (MockProfil) and of the Réaliste
//! readout, in French typography. The viewer paints these strings and
//! routes clicks by `data-pf`.

use super::model::{vo2max_at, Engine, GaitKind, Readout, Surface};
use super::params::Params;
use super::profile::{Carbs, Draft, EstimateNote, Field, ThresholdKind};
use super::storage::Role;
use crate::peaks::format_metres;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// « 5:07 min/km »; « — » when standing.
pub fn format_pace_min_km(v: f64) -> String {
    if v.is_nan() || v <= 0.05 {
        return "—".to_string();
    }
    let s = (1_000.0 / v).round() as u64;
    if s >= 100 * 60 {
        return "—".to_string();
    }
    format!("{}:{:02}\u{202f}min/km", s / 60, s % 60)
}

/// « 4 h 10 », « 45 min ».
pub fn format_duration_hm(seconds: f64) -> String {
    let m = (seconds.max(0.0) / 60.0).round() as u64;
    if m < 60 {
        format!("{m}\u{a0}min")
    } else {
        format!("{}\u{a0}h\u{a0}{:02}", m / 60, m % 60)
    }
}

/// « 48,7 ».
pub fn format_one(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

/// « 5 déc. 2026 ».
pub fn format_date_fr(ms: f64) -> String {
    const MONTHS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    let (y, m, d) = crate::sun::civil_from_days((ms / 86_400_000.0).floor() as i64);
    format!("{d}\u{a0}{} {y}", MONTHS[(m as usize).clamp(1, 12) - 1])
}

/// Signed percent « +14 % », « −3 % ».
pub fn format_grade_pct(slope: f64) -> String {
    let p = (slope * 100.0).round() as i64;
    match p {
        0 => "0\u{202f}%".to_string(),
        p if p > 0 => format!("+{p}\u{202f}%"),
        p => format!("−{}\u{202f}%", -p),
    }
}

/// US-33 (S-2): the « Profil » pill of the HUD: « Profil » without a
/// profile, « Profil · VO2 52 » once one is saved (rounded VO2max).
pub fn hud_pill_text(profile: Option<&super::profile::Profile>) -> String {
    match profile {
        Some(p) if p.vo2max.is_finite() && p.vo2max > 0.0 => {
            format!("Profil · VO2\u{a0}{:.0}", p.vo2max)
        }
        _ => "Profil".to_string(),
    }
}

/// What the form shows besides the draft.
#[derive(Clone, Debug, PartialEq)]
pub struct FormView<'a> {
    pub draft: &'a Draft,
    pub errors: &'a [(Field, &'static str)],
    pub role: Role,
    pub consent_checked: bool,
    pub confirm_revoke: bool,
    /// Opened at sign-in to offer storing the local profile in the account.
    pub migration: bool,
    /// Footer message (failure of a save…).
    pub message: Option<&'a str>,
    pub saving: bool,
    /// Ground altitude here (runner or camera), for the right column.
    pub altitude_m: Option<f64>,
}

fn error_of(errors: &[(Field, &'static str)], f: Field) -> &'static str {
    errors.iter().find(|(g, _)| *g == f).map_or("", |(_, e)| *e)
}

#[allow(clippy::too_many_arguments)]
fn field_markup(
    f: Field,
    label: &str,
    unit: &str,
    value: &str,
    errors: &[(Field, &'static str)],
    badge: Option<bool>,
    estimate: Option<&str>,
    placeholder: &str,
    note: Option<&EstimateNote>,
) -> String {
    let err = error_of(errors, f);
    // US-33 (P1-3): the feedback of « Estimer », under the field.
    let note = note.filter(|n| n.field == f).map_or(String::new(), |n| {
        if n.ok {
            format!(
                r#"<p class="pf-estnote" id="{id}-est" role="status" data-ok="true"><strong>{t}</strong> <span class="pf-badge is-hyp">Estimation</span><br/><span class="pf-estm">{m}</span></p>"#,
                id = f.id(),
                t = esc(&n.text),
                m = esc(&n.method)
            )
        } else {
            format!(
                r#"<p class="pf-estnote" id="{id}-est" role="status" data-ok="false">{t}</p>"#,
                id = f.id(),
                t = esc(&n.text)
            )
        }
    });
    let badge = badge.map_or(String::new(), |shown| {
        format!(
            r#"<span class="pf-badge is-est" id="{id}-badge"{h}>Estimée</span>"#,
            id = f.id(),
            h = if shown { "" } else { " hidden" }
        )
    });
    let estimate = estimate.map_or(String::new(), |action| {
        format!(r#"<button type="button" class="pf-est" data-pf="{action}">Estimer</button>"#)
    });
    format!(
        r#"<div class="pf-field"><label class="pf-label" for="{id}">{label}</label><div class="pf-row"><input id="{id}" class="pf-input" type="text" inputmode="decimal" autocomplete="off" spellcheck="false" value="{v}" placeholder="{placeholder}" aria-describedby="{id}-err"{inv}/><span class="pf-unit">{unit}</span>{estimate}{badge}</div><p class="pf-err" id="{id}-err" role="alert">{err}</p>{note}</div>"#,
        id = f.id(),
        v = esc(value),
        inv = if err.is_empty() {
            ""
        } else {
            r#" aria-invalid="true""#
        },
    )
}

/// The right column « Ce que le modèle en déduit », from whatever part of
/// the draft is valid.
pub fn derived_markup(draft: &Draft, altitude_m: Option<f64>) -> String {
    let p = Params::v1();
    let n = |s: &str| super::profile::parse_number(s).ok().flatten();
    let vo2 = n(&draft.vo2max).filter(|v| (20.0..=90.0).contains(v));
    let hr_max = n(&draft.hr_max).filter(|v| (120.0..=230.0).contains(v));
    let hr_rest = n(&draft.hr_rest).filter(|v| (30.0..=110.0).contains(v));
    let mut rows = String::new();
    let row = |k: &str, v: &str, note: &str| {
        format!(
            r#"<div class="pf-d"><span class="pf-dk">{k}</span><span class="pf-dv">{v}</span>{}</div>"#,
            if note.is_empty() {
                String::new()
            } else {
                format!(r#"<span class="pf-dn">{note}</span>"#)
            }
        )
    };
    let dash = "—";
    for h in [1_000.0, 2_000.0, 3_000.0] {
        let v = vo2.map_or(dash.to_string(), |v| format_one(vo2max_at(p, v, h).0));
        rows.push_str(&row(&format!("VO2max à {}", format_metres(h)), &v, ""));
    }
    rows.push_str(r#"<p class="pf-dnote">au-delà de 2 800 m : extrapolation</p>"#);
    if let Some(h) = altitude_m {
        let v = vo2.map_or(dash.to_string(), |v| format_one(vo2max_at(p, v, h).0));
        let note = if h > p.altitude.validated_max_m {
            "extrapolation"
        } else {
            ""
        };
        rows.push_str(&row(
            &format!("VO2max ici ({})", format_metres(h.round())),
            &v,
            note,
        ));
    }
    // Zones need the two HRs; the threshold may move Z3 / Z4.
    let complete = draft.validate(true).ok();
    if let (Some(max), Some(rest)) = (hr_max, hr_rest) {
        if max - rest >= super::profile::HR_RESERVE_MIN {
            let threshold = complete.as_ref().and_then(|c| c.threshold_fcr(p));
            let zones = super::model::Zones::new(p, threshold);
            let mut z = String::from(r#"<div class="pf-zones">"#);
            for k in 1..=5 {
                let lo = rest + zones.bounds[k - 1] * (max - rest);
                let hi = rest + zones.bounds[k] * (max - rest);
                z.push_str(&format!(
                    r#"<span class="pf-z pf-z{k}">Z{k} · {:.0}–{:.0}</span>"#,
                    lo, hi
                ));
            }
            z.push_str("</div>");
            rows.push_str(&z);
        }
    }
    let at = altitude_m.unwrap_or(0.0);
    let place = if altitude_m.is_some() { "ici" } else { "0 m" };
    match (vo2, complete.as_ref()) {
        (Some(vo2), _) => {
            let athlete = complete.as_ref().map_or(
                super::model::Athlete {
                    mass_kg: 70.0,
                    vo2max: vo2,
                    hr_max: 190.0,
                    hr_rest: 50.0,
                    threshold_fcr: None,
                    glycogen0_g: draft.carbs.preset_g(p),
                },
                |c| c.athlete(p),
            );
            let e = Engine::new(athlete);
            let f = e.reference_effort().vo2r;
            let flat = e.speed_at(f, 0.0, at, 1.0);
            let up = e.speed_at(f, 0.20, at, 1.0);
            rows.push_str(&row(
                &format!("Zone 2 · à plat ({place})"),
                &format_pace_min_km(flat.v),
                flat.gait.label(),
            ));
            rows.push_str(&row(
                &format!("Zone 2 · pente +20\u{202f}% ({place})"),
                &format_pace_min_km(up.v),
                up.gait.label(),
            ));
            let reserve = complete
                .as_ref()
                .map_or(dash.to_string(), |_| format_duration_hm(e.reserve_s(f, at)));
            rows.push_str(&row("Réserve en zone 2", &reserve, "calculée"));
        }
        (None, _) => {
            rows.push_str(&row("Zone 2 · à plat", dash, ""));
            rows.push_str(&row("Zone 2 · pente +20\u{202f}%", dash, ""));
            rows.push_str(&row("Réserve en zone 2", dash, ""));
        }
    }
    rows.push_str(r#"<p class="pf-src">Minetti 2002 · Wehrlin et Hallén 2006<br/>Swain et Leutholtz 1997 · Tanaka 2001 · Uth 2004<br/><span class="pf-badge is-hyp">Hypothèse</span> Paramètres : hypothèses designer (modele-physio v1)</p>"#);
    rows
}

/// The whole dialog.
pub fn form_markup(v: &FormView<'_>) -> String {
    let p = Params::v1();
    let d = v.draft;
    let e = v.errors;
    let mut left = String::new();
    left.push_str(&field_markup(
        Field::Mass,
        "Masse corporelle",
        "kg",
        &d.mass,
        e,
        None,
        None,
        "",
        None,
    ));
    left.push_str(&field_markup(
        Field::Vo2max,
        "VO2max (mesuré en plaine)",
        "ml·kg⁻¹·min⁻¹",
        &d.vo2max,
        e,
        Some(d.vo2max_estimated),
        Some("est-vo2"),
        "",
        d.estimate_note.as_ref(),
    ));
    left.push_str(&field_markup(
        Field::HrMax,
        "FC maximale",
        "bpm",
        &d.hr_max,
        e,
        Some(d.hr_max_estimated),
        Some("est-hrmax"),
        "",
        d.estimate_note.as_ref(),
    ));
    left.push_str(&field_markup(
        Field::HrRest,
        "FC de repos (au réveil)",
        "bpm",
        &d.hr_rest,
        e,
        None,
        None,
        "",
        None,
    ));
    left.push_str(&field_markup(
        Field::Age,
        "Âge (facultatif, pour estimer la FC max)",
        "ans",
        &d.age,
        e,
        None,
        None,
        "",
        None,
    ));
    let pace = d.threshold_kind == ThresholdKind::Pace;
    let seg = |on: bool, val: &str, label: &str, key: &str| {
        format!(
            r#"<button type="button" class="pf-opt" role="radio" data-pf="{key}" data-v="{val}" aria-checked="{on}">{label}</button>"#
        )
    };
    left.push_str(&format!(
        r#"<div class="pf-tkind pf-seg is-small" role="radiogroup" aria-label="Seuil en FC ou en allure">{}{}</div>"#,
        seg(!pace, "hr", "FC", "tkind"),
        seg(pace, "pace", "Allure", "tkind")
    ));
    left.push_str(&field_markup(
        Field::Threshold,
        "Seuil (facultatif, cale la frontière Z3 / Z4)",
        if pace { "min/km" } else { "bpm" },
        &d.threshold,
        e,
        None,
        None,
        if pace { "4:30" } else { "" },
        None,
    ));
    let carbs: String = Carbs::ALL
        .iter()
        .map(|c| seg(*c == d.carbs, c.key(), c.label(), "carbs"))
        .collect();
    let stock = super::profile::parse_number(&d.stock)
        .ok()
        .flatten()
        .filter(|_| d.advanced)
        .unwrap_or_else(|| d.carbs.preset_g(p));
    left.push_str(&format!(
        r#"<div class="pf-field"><span class="pf-label" id="pf-carbs-title">Disponibilité en glucides au départ</span><div class="pf-seg" role="radiogroup" aria-labelledby="pf-carbs-title">{carbs}</div><p class="pf-stock">Stock de départ : <span id="pf-stock-value">{stock:.0} g</span> · <button type="button" class="pf-link" data-pf="advanced" aria-expanded="{adv}">Avancé ›</button> <span class="pf-badge is-hyp">Hypothèse</span></p></div>"#,
        adv = d.advanced,
    ));
    if d.advanced {
        left.push_str(&field_markup(
            Field::Stock,
            "Stock de glycogène au départ",
            "g",
            &d.stock,
            e,
            None,
            None,
            "540",
            None,
        ));
    }
    left.push_str(&sweat_markup(d, e));
    let foot = foot_markup(v);
    format!(
        r#"<div class="pf-card" role="dialog" aria-modal="true" aria-labelledby="pf-title"><header class="pf-head"><div><h2 id="pf-title" class="pf-title">Profil physiologique</h2><p class="pf-sub">Saisie manuelle</p></div><button type="button" class="pf-close" data-pf="close" aria-label="Fermer le profil">×</button></header>{mig}<form class="pf-body" id="pf-form" novalidate><div class="pf-left">{left}</div><aside class="pf-right" aria-live="polite"><h3 class="pf-rt">Ce que le modèle en déduit</h3><div id="pf-derived">{derived}</div></aside></form>{foot}</div>"#,
        mig = if v.migration {
            r#"<p class="pf-mig">Un profil coureur est enregistré sur cet appareil. Voulez-vous le garder aussi dans votre compte ?</p>"#
        } else {
            ""
        },
        derived = derived_markup(d, v.altitude_m),
    )
}

/// US-29, optional: « Taux de sueur (L/h) », its measurement conditions
/// and the weighing help. Empty: « 1,0 L/h · à mesurer » (PO 6.10).
pub fn sweat_markup(d: &Draft, e: &[(Field, &'static str)]) -> String {
    let mut html = String::new();
    html.push_str(&field_markup(
        Field::SweatRate,
        "Taux de sueur (facultatif)",
        "L/h",
        &d.sweat_rate,
        e,
        None,
        None,
        "1,0 · à mesurer",
        None,
    ));
    let rate_set = super::profile::parse_number(&d.sweat_rate)
        .ok()
        .flatten()
        .is_some();
    let status = if rate_set {
        "Mesuré : sueur = taux × facteurs (température, intensité), égaux à 1 dans ces conditions."
    } else {
        "Vide : 1,0\u{202f}L/h · à mesurer (milieu de la plage publiée 0,5–2,0\u{202f}L/h)."
    };
    html.push_str(&field_markup(
        Field::SweatTemp,
        "Mesuré à (température ressentie)",
        "°C",
        &d.sweat_temp,
        e,
        None,
        None,
        "20",
        None,
    ));
    let zones: String = (1..=5u8)
        .map(|z| {
            format!(
                r#"<button type="button" class="pf-opt" role="radio" data-pf="szone" data-v="{z}" aria-checked="{}">Z{z}</button>"#,
                d.sweat_zone == Some(z)
            )
        })
        .collect();
    html.push_str(&format!(
        r#"<div class="pf-field"><span class="pf-label" id="pf-szone-title">Intensité de la mesure (zone de FC, Z2 par défaut)</span><div class="pf-seg is-small" role="radiogroup" aria-labelledby="pf-szone-title">{zones}</div><p class="pf-stock" id="pf-sweat-status">{status} <span class="pf-badge is-hyp">Hypothèse</span></p><p class="pf-dnote">{aide}</p></div>"#,
        aide = esc(super::hydratation_ui::AIDE_PESEE),
    ));
    html
}

fn foot_markup(v: &FormView<'_>) -> String {
    let msg = v.message.map_or(String::new(), |m| {
        format!(r#"<p class="pf-msg" role="alert">{}</p>"#, esc(m))
    });
    let save = format!(
        r#"<button type="button" class="pf-primary" data-pf="save"{}>{}</button>"#,
        if v.saving { " disabled" } else { "" },
        if v.saving {
            "Enregistrement…"
        } else {
            "Enregistrer"
        }
    );
    let cancel = format!(
        r#"<button type="button" class="pf-secondary" data-pf="close">{}</button>"#,
        if v.migration { "Plus tard" } else { "Annuler" }
    );
    match v.role {
        Role::Visitor => format!(
            r#"<footer class="pf-foot"><p class="pf-note">Profil gardé dans ce navigateur, jamais envoyé.</p>{msg}<div class="pf-actions">{cancel}{save}</div></footer>"#
        ),
        Role::Account {
            consent_at_ms: None,
        } => format!(
            r#"<footer class="pf-foot"><div class="pf-consent"><p class="pf-ctext">La FC et le VO2max sont des données de santé. Avec votre accord, ce profil est enregistré dans votre compte, visible par vous seul ; vous pouvez retirer cet accord à tout moment, il est alors supprimé du compte. Sans accord, il reste seulement sur cet appareil.</p><label class="pf-check"><input type="checkbox" id="pf-consent"{c}/> J’accepte d’enregistrer ces données de santé dans mon compte</label></div>{msg}<div class="pf-actions">{cancel}{save}</div></footer>"#,
            c = if v.consent_checked { " checked" } else { "" },
        ),
        Role::Account {
            consent_at_ms: Some(at),
        } if v.confirm_revoke => format!(
            r#"<footer class="pf-foot"><p class="pf-note">Retirer votre accord supprime ce profil de votre compte (enregistré depuis le {}). Une copie reste sur cet appareil.</p>{msg}<div class="pf-actions"><button type="button" class="pf-secondary" data-pf="revoke-cancel">Annuler</button><button type="button" class="pf-danger" data-pf="revoke-confirm">Retirer et supprimer</button></div></footer>"#,
            format_date_fr(at)
        ),
        Role::Account {
            consent_at_ms: Some(at),
        } => format!(
            r#"<footer class="pf-foot"><p class="pf-note">Enregistré dans votre compte depuis le {} · visible par vous seul. <button type="button" class="pf-link" data-pf="revoke">Retirer mon accord</button></p>{msg}<div class="pf-actions">{cancel}{save}</div></footer>"#,
            format_date_fr(at)
        ),
    }
}

/// « Pente hors domaine du modèle ».
pub const OUT_OF_DOMAIN_MESSAGE: &str = "Pente hors domaine du modèle";
/// Above 2 800 m.
pub const EXTRAPOLATION_MESSAGE: &str = "Altitude au-delà de 2 800 m : déclin extrapolé";

/// The four cells of the Réaliste readout: allure (with the gait), FC,
/// zone, glycogen.
pub fn readout_cells(r: &Readout) -> [String; 4] {
    let gait = if r.speed_mps > 0.0 {
        match r.gait {
            GaitKind::Walk => " · marche",
            GaitKind::Run => " · course",
        }
    } else {
        ""
    };
    let zone = if r.zone == 0 {
        "sous Z1".to_string()
    } else {
        format!("Z{}", r.zone)
    };
    [
        format!("{}{gait}", format_pace_min_km(r.speed_mps)),
        format!("{:.0}\u{202f}bpm", r.hr),
        zone,
        format!("{:.0}\u{202f}%", (r.glycogen_frac * 100.0).round()),
    ]
}

/// « 2 450 m · pente +14 % · VO2 dispo −15 % (altitude) · T3 · éboulis »,
/// then the notes.
pub fn readout_line(
    r: &Readout,
    altitude_m: f64,
    slope: f64,
    grade: Option<&str>,
    surface: Surface,
) -> String {
    let mut parts = vec![
        format_metres(altitude_m.round()),
        format!("pente {}", format_grade_pct(slope)),
        format!(
            "VO2 dispo −{:.0}\u{202f}% (altitude)",
            ((1.0 - r.vo2max_ratio) * 100.0).max(0.0)
        ),
    ];
    parts.push(match grade {
        Some(g) => format!("{g} · × {}", format_m_tech(r.m_tech)),
        None => format!("hors sentier · × {}", format_m_tech(r.m_tech)),
    });
    if let Some(s) = surface.label() {
        parts.push(s.to_string());
    }
    if r.slope_out_of_domain {
        parts.push(OUT_OF_DOMAIN_MESSAGE.to_string());
    }
    if r.altitude_extrapolated {
        parts.push(EXTRAPOLATION_MESSAGE.to_string());
    }
    if r.refuel_needed {
        parts.push("Réserves basses".to_string());
    }
    parts.join(" · ")
}

fn format_m_tech(m: f64) -> String {
    format!("{m:.2}").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::super::profile::tests::draft;
    use super::*;

    fn view<'a>(d: &'a Draft, role: Role) -> FormView<'a> {
        FormView {
            draft: d,
            errors: &[],
            role,
            consent_checked: false,
            confirm_revoke: false,
            migration: false,
            message: None,
            saving: false,
            altitude_m: Some(2_450.0),
        }
    }

    #[test]
    fn formats() {
        assert_eq!(format_pace_min_km(1_000.0 / 465.0), "7:45\u{202f}min/km");
        assert_eq!(format_pace_min_km(0.0), "—");
        assert_eq!(format_duration_hm(15_000.0), "4\u{a0}h\u{a0}10");
        assert_eq!(format_duration_hm(2_700.0), "45\u{a0}min");
        assert_eq!(format_grade_pct(0.14), "+14\u{202f}%");
        assert_eq!(format_grade_pct(-0.03), "−3\u{202f}%");
        assert_eq!(format_date_fr(1_796_479_380_000.0), "5\u{a0}déc. 2026");
    }

    #[test]
    fn empty_form_shows_dashes_and_estimer_buttons() {
        let d = Draft::default();
        let html = form_markup(&view(&d, Role::Visitor));
        assert!(html.contains("Profil physiologique"));
        assert!(html.contains("Saisie manuelle"));
        assert!(!html.contains("Coros"));
        assert_eq!(html.matches(">Estimer<").count(), 2);
        assert!(html.contains(r#"data-v="normal" aria-checked="true""#));
        assert!(html.contains("Stock de départ : <span id=\"pf-stock-value\">540\u{202f}g</span>"));
        assert!(html.contains("Hypothèse"));
        assert!(html.contains("jamais envoyé"));
        assert!(!html.contains("pf-consent"));
        assert!(html.contains(r#"value="""#));
    }

    /// MockProfil values: VO2max 52 → 48,7 / 45,4 / 42,2.
    #[test]
    fn derived_column_follows_the_mock_up() {
        let d = draft();
        let html = derived_markup(&d, None);
        for v in ["48,7", "45,4", "42,2", "au-delà de 2 800 m : extrapolation"] {
            assert!(html.contains(v), "{v}");
        }
        assert!(html.contains("Z2 · 132–145"), "{html}");
        assert!(html.contains("course") && html.contains("marche"));
        assert!(html.contains("calculée"));
        assert!(html.contains("Swain et Leutholtz 1997"));
        let here = derived_markup(&d, Some(3_100.0));
        assert!(
            here.contains("VO2max ici (3\u{202f}100\u{202f}m)") && here.contains("extrapolation")
        );
    }

    /// US-33 (S-2): the HUD pill reads the saved profile only.
    #[test]
    fn hud_pill_text_summarises_the_profile() {
        assert_eq!(hud_pill_text(None), "Profil");
        let p = draft().validate(true).expect("complete draft");
        assert_eq!(hud_pill_text(Some(&p)), "Profil · VO2\u{a0}52");
        let mut q = p.clone();
        q.vo2max = 51.6;
        assert_eq!(hud_pill_text(Some(&q)), "Profil · VO2\u{a0}52");
    }

    /// US-33 (P1-3): the « Estimer » feedback sits under its field.
    #[test]
    fn estimate_note_under_its_field() {
        let mut d = Draft {
            hr_max: "190".into(),
            hr_rest: "56".into(),
            ..Draft::default()
        };
        d.estimate_with_note(true);
        let html = form_markup(&view(&d, Role::Visitor));
        assert!(html.contains(r#"id="pf-vo2max-est" role="status" data-ok="true""#));
        assert!(html.contains("Uth 2004 : 15,3 × FC max / FC de repos = 15,3 × 190 / 56"));
        assert!(html.contains(r#"<span class="pf-badge is-hyp">Estimation</span>"#));
        assert!(!html.contains("pf-hrmax-est"));
        let mut e = Draft::default();
        e.estimate_with_note(false);
        let html = form_markup(&view(&e, Role::Visitor));
        assert!(html.contains(r#"id="pf-hrmax-est" role="status" data-ok="false">Il manque l’âge"#));
    }

    #[test]
    fn estimated_badges_visible() {
        let mut d = draft();
        d.hr_max_estimated = true;
        let html = form_markup(&view(&d, Role::Visitor));
        assert!(html.contains(r#"id="pf-hrmax-badge">Estimée"#));
        assert!(html.contains(r#"id="pf-vo2max-badge" hidden>Estimée"#));
    }

    #[test]
    fn consent_footer_by_role() {
        let d = draft();
        let no = Role::Account {
            consent_at_ms: None,
        };
        let html = form_markup(&view(&d, no));
        assert!(html.contains("J’accepte d’enregistrer ces données de santé dans mon compte"));
        assert!(
            html.contains(r#"id="pf-consent"/>"#),
            "unchecked by default"
        );
        assert!(html.contains("données de santé") && html.contains("visible par vous seul"));
        let yes = Role::Account {
            consent_at_ms: Some(1_796_479_380_000.0),
        };
        let html = form_markup(&view(&d, yes));
        assert!(html.contains("depuis le 5\u{a0}déc. 2026") && html.contains("data-pf=\"revoke\""));
        let mut v = view(&d, yes);
        v.confirm_revoke = true;
        assert!(form_markup(&v).contains("revoke-confirm"));
        let mut v = view(&d, no);
        v.migration = true;
        let html = form_markup(&v);
        assert!(html.contains("Plus tard") && html.contains("garder aussi dans votre compte"));
    }

    /// US-29: the optional sweat fields, empty by default.
    #[test]
    fn sweat_fields_in_the_form() {
        let d = draft();
        let html = form_markup(&view(&d, Role::Visitor));
        assert!(html.contains("Taux de sueur (facultatif)"));
        assert!(html.contains(r#"id="pf-sweat""#) && html.contains(r#"id="pf-sweat-temp""#));
        assert!(html.contains(r#"placeholder="1,0 · à mesurer""#));
        assert!(html.contains("1,0\u{202f}L/h · à mesurer"));
        assert_eq!(html.matches(r#"data-pf="szone""#).count(), 5);
        assert!(!html.contains(r#"data-pf="szone" data-v="2" aria-checked="true""#));
        assert!(html.contains("masse avant − masse après + boisson bue"));
        let mut d = draft();
        d.set(Field::SweatRate, "1,4");
        d.sweat_zone = Some(3);
        let html = form_markup(&view(&d, Role::Visitor));
        assert!(html.contains(r#"data-v="3" aria-checked="true""#));
        assert!(html.contains("Mesuré : sueur = taux × facteurs"));
    }

    #[test]
    fn errors_are_shown_in_their_field() {
        let d = draft();
        let errors = [(Field::Mass, "Masse entre 30 et 200 kg.")];
        let mut v = view(&d, Role::Visitor);
        v.errors = &errors;
        let html = form_markup(&v);
        assert!(html.contains(r#"id="pf-mass-err" role="alert">Masse entre 30 et 200 kg."#));
        assert!(html.contains(r#"aria-invalid="true""#));
    }

    #[test]
    fn readout_texts() {
        let e = Engine::new(super::super::model::tests::athlete());
        let mut s = e.start();
        let at = super::super::model::Conditions {
            slope: 0.6,
            altitude_m: 3_100.0,
            m_tech: 1.2,
            moving: true,
        };
        let r = e.step(&mut s, e.reference_effort(), at, &Default::default(), 0.016);
        let cells = readout_cells(&r);
        assert!(cells[0].ends_with("marche"), "{}", cells[0]);
        assert_eq!(cells[2], "Z2");
        assert_eq!(cells[3], "100\u{202f}%");
        let line = readout_line(&r, 3_100.0, 0.6, Some("T3"), Surface::Scree);
        assert!(line.starts_with("3\u{202f}100\u{202f}m · pente +60\u{202f}% · VO2 dispo −20\u{202f}% (altitude) · T3 · × 1,20 · éboulis"), "{line}");
        assert!(line.contains(OUT_OF_DOMAIN_MESSAGE) && line.contains("extrapolé"));
    }
}
