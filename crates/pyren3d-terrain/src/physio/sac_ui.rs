//! Wording and markup of the Sac (US-28, MockSac): the panel (forecast
//! banner and credit, three columns Vêtements / Alimentation / Eau, the
//! footer « Masse du sac », « Apport prévu » and the published landmark),
//! the Réaliste messages (reminder, low reserves, hatched absorption) and
//! the « Glucides pris » row. French typography: thin no-break spaces before
//! units, decimal comma, « − ». The viewer paints these strings and routes
//! clicks by `data-sac`.
//!
//! The forecast banner reads the hours of
//! [`crate::weather::cache::Meteo::forecast`] and brings each to the altitude
//! with [`crate::weather::atmo::temperature_at`] (the US-30 extension point);
//! it shows [`crate::weather::ui::CREDIT_TEXT`] whenever Open-Meteo values
//! (live, cached, or the archive rows of the scenarios) are displayed.

use super::params::Alimentation;
use super::sac::{planned_g_per_h, Article, ArticleDraft, ArticleField, CarbKind, Sac, StockItem};
use crate::sun::utc_to_madrid;
use crate::weather::atmo::{temperature_at, wind_chill};
use crate::weather::cache::Source;
use crate::weather::openmeteo::{CellValues, Reading};
use crate::weather::params::MeteoParams;
use crate::weather::ui::{format_temp, format_wind, CREDIT_TEXT, CREDIT_URL, FALLBACK_MESSAGE};
use crate::weather::wmo::describe;
use crate::weather::{conditions_at, ui::pill_line};

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn comma(x: f64, decimals: usize) -> String {
    format!("{x:.decimals$}").replace('.', ",")
}

/// Quantities shown in the Sac are never negative: tiny negative drift
/// (« -0 g » after a run with nothing eaten), −0.0 and NaN read 0.
fn non_negative(x: f64) -> f64 {
    if x > 0.0 {
        x
    } else {
        0.0
    }
}

/// « 25 g », « 22,5 g ».
pub fn format_grams(g: f64) -> String {
    let g = non_negative(g);
    if (g - g.round()).abs() < 0.05 {
        format!("{:.0}\u{202f}g", g.round())
    } else {
        format!("{}\u{202f}g", comma(g, 1))
    }
}

/// « 320 g », « 2,1 kg ».
pub fn format_mass(g: f64) -> String {
    let g = non_negative(g);
    if g < 1_000.0 {
        format!("{:.0}\u{202f}g", g.round())
    } else {
        format!("{}\u{202f}kg", comma(g / 1_000.0, 1))
    }
}

/// « 4 h », « 2 h 30 », « 45 min ».
pub fn format_hours(h: f64) -> String {
    let m = (h * 60.0).round().max(0.0) as u64;
    match (m / 60, m % 60) {
        (0, min) => format!("{min}\u{202f}min"),
        (hh, 0) => format!("{hh}\u{202f}h"),
        (hh, min) => format!("{hh}\u{202f}h\u{202f}{min:02}"),
    }
}

/// « 45 g/h ».
pub fn format_rate(g_h: f64) -> String {
    format!("{:.0}\u{202f}g/h", non_negative(g_h).round())
}

/// « Gel · × 4 ».
pub fn article_title(a: &Article) -> String {
    format!("{} · ×\u{a0}{}", a.nom, a.quantite)
}

/// « Glucides saisis : 25 g · glucose + fructose · 32 g ».
pub fn article_meta(glucides_g: f64, kind: CarbKind, masse_g: f64) -> String {
    format!(
        "Glucides saisis\u{a0}: {} · {} · {}",
        format_grams(glucides_g),
        kind.label(),
        format_grams(masse_g)
    )
}

/// US-38: « Valeurs du catalogue : 25 g · glucose + fructose · 40 g »
/// (a copy; typed values say « Glucides saisis »).
pub fn article_meta_catalogue(glucides_g: f64, kind: CarbKind, masse_g: f64) -> String {
    format!(
        "Valeurs du catalogue\u{a0}: {} · {} · {}",
        format_grams(glucides_g),
        kind.label(),
        format_grams(masse_g)
    )
}

/// The « Apport prévu » block.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// « ≈ 45 g/h sur 4 h » or « 180 g emportés ».
    pub value: String,
    /// « repère publié : 30–60 g/h » (+ 90 g/h when relevant).
    pub landmark: String,
    /// A gentle note above the landmark, or how to get the rate.
    pub note: Option<String>,
}

pub fn planned(a: &Alimentation, sac: &Sac, duration_h: Option<f64>) -> Planned {
    let [lo, hi] = a.repere_g_h;
    let carbs = sac.carbs_g();
    let long = duration_h.is_some_and(|h| h >= a.seuil_multi_h);
    let multi = long && sac.has_multi();
    let mut landmark = format!("repère publié\u{a0}: {lo:.0}–{hi:.0}\u{202f}g/h");
    if multi {
        landmark.push_str(&format!(
            " · jusqu’à {:.0}\u{202f}g/h avec glucose + fructose au-delà de {}",
            a.plafond_multi_g_h,
            format_hours(a.seuil_multi_h)
        ));
    }
    if carbs <= 0.0 {
        return Planned {
            value: "Aucun glucide emporté".into(),
            landmark,
            note: None,
        };
    }
    match (planned_g_per_h(carbs, duration_h), duration_h) {
        (Some(rate), Some(h)) => {
            let cap = if multi {
                a.plafond_multi_g_h
            } else {
                a.plafond_glucose_g_h
            };
            let note = (rate.round() > cap).then(|| {
                format!(
                    "Au-delà du repère : le surplus n’est pas absorbé plus vite (au plus {}).",
                    format_rate(cap)
                )
            });
            Planned {
                value: format!("≈\u{a0}{} sur {}", format_rate(rate), format_hours(h)),
                landmark,
                note,
            }
        }
        _ => Planned {
            value: format!("{} emportés", format_grams(carbs)),
            landmark,
            note: Some("Indiquez une durée prévue pour voir l’apport par heure.".into()),
        },
    }
}

// ---------------------------------------------------------------------------
// Forecast banner

/// The banner under the header.
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub line: String,
    pub note: Option<String>,
    /// Open-Meteo values are displayed: [`CREDIT_TEXT`] shows.
    pub credit: bool,
}

/// « 2 400 m »: the altitude rounded to 100 m.
pub fn banner_altitude(z: f64) -> f64 {
    (z / 100.0).round() * 100.0
}

fn local_hour(unix_s: i64) -> u32 {
    utc_to_madrid(unix_s as f64 * 1_000.0).hour
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// « −1 à 4 °C », « 2 °C ».
fn temp_range(lo: f64, hi: f64) -> String {
    let (l, h) = (lo.round(), hi.round());
    if l == h {
        return format_temp(l);
    }
    let n = |x: f64| {
        if x < 0.0 {
            format!("−{:.0}", -x)
        } else {
            format!("{:.0}", x.abs())
        }
    };
    format!("{} à {}\u{202f}°C", n(l), n(h))
}

/// The forecast at altitude `z` from a parsed Open-Meteo answer: the hours
/// still to come (up to the 12 fetched), local time (Europe/Madrid), every
/// temperature brought to `z` by the 6,5 °C/km gradient. `None` without a
/// future hour.
pub fn forecast_line(p: &MeteoParams, r: &Reading, z: f64, now_s: i64) -> Option<String> {
    let hours: Vec<_> = r
        .forecast
        .iter()
        .filter(|h| h.time_s > now_s - 3_600)
        .collect();
    let (first, last) = (hours.first()?, hours.last()?);
    let z = banner_altitude(z);
    let ze = r.now.elevation_m;
    let temps: Vec<f64> = hours
        .iter()
        .map(|h| temperature_at(p, h.t_c, ze, z))
        .collect();
    let lo = temps.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = temps.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut parts = vec![temp_range(lo, hi)];
    let windiest = hours
        .iter()
        .max_by(|a, b| a.wind_kmh.total_cmp(&b.wind_kmh))?;
    if windiest.wind_kmh < 1.0 {
        parts.push("vent calme".into());
    } else {
        parts.push(
            format_wind(windiest.wind_kmh, windiest.wind_dir_deg).replacen(
                "vent ",
                "vent jusqu’à ",
                1,
            ),
        );
    }
    let chill = hours
        .iter()
        .zip(&temps)
        .filter_map(|(h, t)| wind_chill(p, *t, h.wind_kmh))
        .fold(None, |acc: Option<f64>, w| {
            Some(acc.map_or(w, |a| a.min(w)))
        });
    if let Some(w) = chill {
        parts.push(format!("ressenti {}", format_temp(w)));
    }
    let wettest = hours
        .iter()
        .filter(|h| describe(h.code).1.precipitating())
        .max_by(|a, b| a.precip_mm.total_cmp(&b.precip_mm));
    match wettest {
        Some(h) => parts.push(format!(
            "{} vers {}\u{202f}h",
            lower_first(describe(h.code).0),
            local_hour(h.time_s - 1_800)
        )),
        None => parts.push("sans précipitations prévues".into()),
    }
    Some(format!(
        "Prévision {}\u{202f}h – {}\u{202f}h · {}\u{a0}: {}",
        local_hour(first.time_s),
        local_hour(last.time_s),
        crate::format_metres(z),
        parts.join(" · ")
    ))
}

/// The banner: the live forecast when there is one; else the values in use
/// (scenario, fallback, cache) at the altitude with a short note; else a
/// waiting line without credit.
pub fn forecast_banner(
    p: &MeteoParams,
    forecast: Option<&Reading>,
    current: Option<(CellValues, Source)>,
    z: f64,
    now_ms: f64,
) -> Banner {
    if let Some(line) = forecast.and_then(|r| forecast_line(p, r, z, (now_ms / 1_000.0) as i64)) {
        return Banner {
            line,
            note: None,
            credit: true,
        };
    }
    let zr = banner_altitude(z);
    match current {
        Some((values, source)) => {
            let c = conditions_at(p, &values, source, zr);
            let note = match source {
                Source::Scenario(id) => {
                    format!("Scénario {}\u{a0}: pas de prévision", id.scenario().label)
                }
                Source::Fallback => format!("{FALLBACK_MESSAGE} · pas de prévision"),
                _ => "Prévision indisponible : conditions actuelles".to_string(),
            };
            Banner {
                line: format!(
                    "Maintenant · {}\u{a0}: {} · {}",
                    crate::format_metres(zr),
                    pill_line(&c),
                    lower_first(c.label())
                ),
                note: Some(note),
                credit: true,
            }
        }
        None => Banner {
            line: "Prévision en cours de chargement…".into(),
            note: None,
            credit: false,
        },
    }
}

// ---------------------------------------------------------------------------
// Réaliste messages

/// « 45 min sans glucides · Sac : O », « 1 h 30 sans glucides · Sac : O ».
pub fn reminder_text(since_s: f64) -> String {
    format!(
        "{} sans glucides · Sac\u{a0}: O",
        format_hours(since_s / 3_600.0)
    )
}

/// « Réserves basses (25 %) · Sac : O ».
pub fn low_reserve_text(frac: f64) -> String {
    format!(
        "Réserves basses ({:.0}\u{202f}%) · Sac\u{a0}: O",
        (frac.clamp(0.0, 1.0) * 100.0).round()
    )
}

/// What the Réaliste's food pill does this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum FuelPill {
    /// Leave the pill as it is.
    Keep,
    /// The 45 min reminder (shown once, for a few seconds).
    Reminder(String),
    /// « Réserves basses » (refreshed every frame while low).
    Low(String),
    /// Our « Réserves basses » pill is no longer due: hide it.
    HideLow,
}

/// A pill of ours: the reminder or « Réserves basses ».
pub fn is_fuel_pill(text: &str) -> bool {
    text.starts_with("Réserves basses") || text.ends_with(" sans glucides · Sac\u{a0}: O")
}

/// The food pill of a frame (gauges shown): `reminder` is the reminder
/// taken this frame (seconds without carbs), `low` the glycogen share when
/// the reserves are low, `shown` the pill on screen, `low_shown` whether
/// our « Réserves basses » pill is up. Low reserves come first: they
/// replace a reminder (due or on screen), never another pill; a reminder
/// due while another pill is shown replaces it, as before.
pub fn fuel_pill(
    reminder: Option<f64>,
    low: Option<f64>,
    shown: Option<&str>,
    low_shown: bool,
) -> FuelPill {
    if let Some(frac) = low {
        return if shown.is_none_or(is_fuel_pill) {
            FuelPill::Low(low_reserve_text(frac))
        } else {
            FuelPill::Keep
        };
    }
    if let Some(since) = reminder {
        return FuelPill::Reminder(reminder_text(since));
    }
    if low_shown && shown.is_some_and(|t| t.starts_with("Réserves basses")) {
        FuelPill::HideLow
    } else {
        FuelPill::Keep
    }
}

/// « + 25 g en absorption », empty without food in the gut.
pub fn absorption_text(pending_g: f64) -> String {
    if pending_g < 0.5 {
        String::new()
    } else {
        format!("+\u{a0}{} en absorption", format_grams(pending_g))
    }
}

/// The hatched zone of the Énergie bar: `(left, width)` in % of the bar,
/// just after the level, as a share of G₀, capped at 100 %.
pub fn hatch(level: f64, pending_g: f64, g0: f64) -> (f64, f64) {
    let left = level.clamp(0.0, 1.0);
    let share = if g0 > 0.0 {
        (pending_g / g0).max(0.0)
    } else {
        0.0
    };
    (left * 100.0, share.min(1.0 - left) * 100.0)
}

/// « Glucides pris » of the bilan: « 75 g ».
pub fn bilan_carbs(g: f64) -> String {
    format_grams(g)
}

// ---------------------------------------------------------------------------
// The panel

/// The run (Réaliste) seen from the Sac.
#[derive(Clone, Copy, Debug)]
pub struct RunView<'a> {
    pub stock: &'a [StockItem],
    pub paused: bool,
    pub pending_g: f64,
    pub waiting_g: f64,
    pub rate_g_h: f64,
    pub cap_g_h: f64,
    pub eaten_g: f64,
}

/// « En absorption 25 g (dont 25 g dans les 15 min) · 40 g/h (plafond
/// 60 g/h) · pris 75 g ».
pub fn run_line(r: &RunView<'_>) -> String {
    let mut parts = vec![format!("Pris\u{a0}: {}", format_grams(r.eaten_g))];
    parts.push(format!(
        "en absorption\u{a0}: {}",
        format_grams(r.pending_g)
    ));
    if r.waiting_g >= 0.5 {
        parts.push(format!(
            "dont {} encore dans le délai de 15\u{202f}min",
            format_grams(r.waiting_g)
        ));
    }
    parts.push(format!(
        "{} absorbés (plafond {})",
        format_rate(r.rate_g_h),
        format_rate(r.cap_g_h)
    ));
    if r.paused {
        parts.push("pause".into());
    }
    parts.join(" · ")
}

/// Where « Partir en Réaliste » starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StartFrom<'a> {
    /// The route in focus in « Découvrir ».
    Route(&'a str),
    /// Already in the Trail: the runner where it stands.
    Trail,
    /// The ground at the centre of the view.
    View,
    /// A Réaliste session is running.
    Running,
}

pub fn start_hint(s: StartFrom<'_>) -> String {
    match s {
        StartFrom::Route(name) => format!("Départ de l’itinéraire « {name} »"),
        StartFrom::Trail => "Départ là où se trouve le coureur".into(),
        StartFrom::View => {
            "Départ au centre de la vue (ou choisissez un itinéraire dans Découvrir)".into()
        }
        StartFrom::Running => "Sortie en cours : « Manger » prend une portion".into(),
    }
}

/// Where the planned duration comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DurationView<'a> {
    /// The US-27 estimate of the route of « Partir en Réaliste ».
    Route { seconds: f64 },
    /// « Durée prévue (h) », as typed, and its error.
    Field {
        text: &'a str,
        error: Option<&'a str>,
    },
}

/// The inline article form.
#[derive(Clone, Copy, Debug)]
pub struct FormView<'a> {
    /// `Some(i)`: editing article `i`; `None`: a new one.
    pub editing: Option<usize>,
    pub draft: &'a ArticleDraft,
    pub errors: &'a [(ArticleField, &'static str)],
}

/// Everything the panel shows.
#[derive(Clone, Copy, Debug)]
pub struct PanelView<'a> {
    pub sac: &'a Sac,
    pub run: Option<RunView<'a>>,
    pub banner: &'a Banner,
    pub form: Option<FormView<'a>>,
    pub duration: DurationView<'a>,
    /// Storage status (« Enregistré sur cet appareil »…).
    pub storage: &'a str,
    /// A discreet message (account unreachable…).
    pub message: Option<&'a str>,
    pub start: StartFrom<'a>,
    /// Leave the per-frame texts empty (the viewer's change detection).
    pub blank_dynamic: bool,
}

impl PanelView<'_> {
    pub fn duration_h(&self, sac: &Sac) -> Option<f64> {
        match self.duration {
            DurationView::Route { seconds } => Some(seconds / 3_600.0),
            DurationView::Field { .. } => sac.duree_prevue_h,
        }
    }
}

/// `(element id, text)` written every frame without rebuilding the panel.
pub fn dynamic_texts(a: &Alimentation, v: &PanelView<'_>) -> Vec<(&'static str, String)> {
    let p = planned(a, v.sac, v.duration_h(v.sac));
    let mut out = vec![
        ("sac-mass", format_mass(v.sac.mass_g())),
        ("sac-intake", p.value),
        ("sac-landmark", p.landmark),
        ("sac-intake-note", p.note.unwrap_or_default()),
    ];
    if let Some(r) = &v.run {
        out.push(("sac-run-line", run_line(r)));
    }
    out
}

fn field(
    f: ArticleField,
    label: &str,
    unit: &str,
    draft: &ArticleDraft,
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

fn form_markup(f: &FormView<'_>) -> String {
    let err = |k: ArticleField| {
        f.errors
            .iter()
            .find(|(g, _)| *g == k)
            .map_or("", |(_, e)| *e)
    };
    let kind = |k: CarbKind| {
        format!(
            r#"<button type="button" class="sac-seg" role="radio" data-sac="kind" data-v="{}" aria-checked="{}">{}</button>"#,
            k.key(),
            f.draft.kind == k,
            k.label()
        )
    };
    format!(
        r#"<form class="sac-form" id="sac-form" novalidate>{nom}{glu}<div class="sac-fl"><span>Type</span><span class="sac-segs" role="radiogroup" aria-label="Type de glucides">{k1}{k2}</span></div>{masse}{qte}<div class="sac-form-btns"><button type="submit" class="sac-btn sac-primary" data-sac="save">{save}</button><button type="button" class="sac-btn" data-sac="cancel">Annuler</button></div></form>"#,
        nom = field(
            ArticleField::Nom,
            "Nom",
            "",
            f.draft,
            err(ArticleField::Nom),
            "text"
        ),
        glu = field(
            ArticleField::Glucides,
            "Glucides par portion",
            "g",
            f.draft,
            err(ArticleField::Glucides),
            "decimal"
        ),
        k1 = kind(CarbKind::Glucose),
        k2 = kind(CarbKind::GlucoseFructose),
        masse = field(
            ArticleField::Masse,
            "Masse par portion",
            "g",
            f.draft,
            err(ArticleField::Masse),
            "decimal"
        ),
        qte = field(
            ArticleField::Quantite,
            "Quantité",
            "",
            f.draft,
            err(ArticleField::Quantite),
            "numeric"
        ),
        save = if f.editing.is_some() {
            "Enregistrer"
        } else {
            "Ajouter"
        },
    )
}

fn food_column(v: &PanelView<'_>) -> String {
    let mut html = String::new();
    if let Some(run) = &v.run {
        {
            if run.stock.is_empty() {
                html.push_str(
                    r#"<p class="sac-ph">Aucun article dans le sac de cette sortie.</p>"#,
                );
            }
            for (i, s) in run.stock.iter().enumerate() {
                let disabled = run.paused || s.left == 0;
                let title = if run.paused {
                    r#" title="En pause : reprenez (Espace) pour manger""#
                } else {
                    ""
                };
                html.push_str(&format!(
                    r#"<div class="sac-item"><div class="sac-it"><p class="sac-name">{} · reste {} / {}</p><p class="sac-meta">{}</p></div><button type="button" class="sac-btn sac-eat" data-sac="eat" data-i="{i}"{}{title}>Manger</button></div>"#,
                    esc(&s.nom),
                    s.left,
                    s.packed,
                    article_meta(s.glucides_g, s.kind, s.masse_g),
                    if disabled { " disabled" } else { "" },
                ));
            }
            html.push_str(&format!(
                r#"<p class="sac-run" id="sac-run-line">{}</p>"#,
                if v.blank_dynamic {
                    String::new()
                } else {
                    run_line(run)
                }
            ));
            html.push_str(r#"<p class="sac-note">La préparation ci-dessous vaut pour la sortie suivante (ou pour celle-ci tant que rien n’a été mangé).</p>"#);
        }
    }
    if v.run.is_some() {
        html.push_str(r#"<p class="sac-k">Préparation</p>"#);
    }
    for (i, a) in v.sac.articles.iter().enumerate() {
        if let Some(f) = v.form.as_ref().filter(|f| f.editing == Some(i)) {
            html.push_str(&form_markup(f));
            continue;
        }
        html.push_str(&format!(
            r#"<div class="sac-item"><div class="sac-it"><p class="sac-name">{}</p><!--cat:a:{i}--><p class="sac-meta">{}</p></div><button type="button" class="sac-btn sac-small" data-sac="edit" data-i="{i}" aria-label="Modifier {n}">Modifier</button><button type="button" class="sac-x" data-sac="del" data-i="{i}" aria-label="Supprimer {n}" title="Supprimer">×</button></div>"#,
            esc(&article_title(a)),
            if a.copie.is_catalogue() {
                article_meta_catalogue(a.glucides_g_par_portion, a.kind, a.masse_g_par_portion)
            } else {
                article_meta(a.glucides_g_par_portion, a.kind, a.masse_g_par_portion)
            },
            n = esc(&a.nom),
        ));
    }
    if v.sac.articles.is_empty() && v.run.is_none() {
        html.push_str(r#"<p class="sac-ph">Sac vide : ajoutez ce que vous emportez.</p>"#);
    }
    match v.form.as_ref().filter(|f| f.editing.is_none()) {
        Some(f) => html.push_str(&form_markup(f)),
        None if v.sac.articles.len() < super::sac::MAX_ARTICLES => html.push_str(
            r#"<button type="button" class="sac-add" data-sac="add">+ Ajouter un article</button>"#,
        ),
        None => {}
    }
    html.push_str(r#"<p class="sac-note">Valeurs copiées du catalogue (US-38) ou lues sur l’emballage par l’utilisateur</p>"#);
    html
}

/// The whole panel (MockSac) with the US-28 placeholder in the Eau column
/// (no hydration view). No isolation bar (US-31).
pub fn panel_markup(a: &Alimentation, v: &PanelView<'_>) -> String {
    panel_markup_with(a, v, None)
}

/// The whole panel; `water` (US-29) fills the Eau column
/// ([`super::hydratation_ui::eau_column`]). The Vêtements column stays the
/// US-28 placeholder (see [`panel_markup_full`] for US-31).
pub fn panel_markup_with(
    a: &Alimentation,
    v: &PanelView<'_>,
    water: Option<&super::hydratation_ui::WaterPanel<'_>>,
) -> String {
    panel_markup_full(a, v, water, None)
}

/// The whole panel; `clothing` (US-31) fills the Vêtements column
/// ([`super::thermique_ui::vetements_column`]) and adds the isolation bar
/// below the columns.
pub fn panel_markup_full(
    a: &Alimentation,
    v: &PanelView<'_>,
    water: Option<&super::hydratation_ui::WaterPanel<'_>>,
    clothing: Option<&super::thermique_ui::ClothingPanel<'_>>,
) -> String {
    let vet = match clothing {
        Some(c) => super::thermique_ui::vetements_column(&super::params::Params::v1().vetements, c),
        None => r#"<p class="sac-ph">Les couches de vêtements arriveront ici.</p>"#.to_string(),
    };
    let iso = clothing
        .map(|c| super::thermique_ui::bar_markup(c.bar))
        .unwrap_or_default();
    let eau = match water {
        Some(w) => super::hydratation_ui::eau_column(w),
        None => r#"<p class="sac-ph">Flasques et points d’eau arriveront ici.</p>"#.to_string(),
    };
    let dynamic: std::collections::HashMap<&str, String> = if v.blank_dynamic {
        Default::default()
    } else {
        dynamic_texts(a, v).into_iter().collect()
    };
    let d = |id: &str| dynamic.get(id).cloned().unwrap_or_default();
    let banner_note = v
        .banner
        .note
        .as_ref()
        .map(|n| format!(r#"<p class="sac-fc-note">{}</p>"#, esc(n)))
        .unwrap_or_default();
    let credit = if v.banner.credit {
        format!(
            r#"<a class="sac-credit" href="{CREDIT_URL}" target="_blank" rel="noopener">{CREDIT_TEXT}</a>"#
        )
    } else {
        String::new()
    };
    let duration = match v.duration {
        DurationView::Route { seconds } => format!(
            r#"<dt>Durée prévue</dt><dd>{} <span class="sac-dim">estimation de l’itinéraire</span></dd>"#,
            format_hours(seconds / 3_600.0)
        ),
        DurationView::Field { text, error } => format!(
            r#"<dt><label for="sac-duree">Durée prévue</label></dt><dd><span class="sac-in"><input id="sac-duree" type="text" inputmode="decimal" autocomplete="off" value="{}"{} aria-describedby="sac-duree-err"/><span class="sac-unit">h</span></span><span class="sac-err" id="sac-duree-err">{}</span></dd>"#,
            esc(text),
            if error.is_some() {
                r#" aria-invalid="true""#
            } else {
                ""
            },
            esc(error.unwrap_or(""))
        ),
    };
    let start = match v.start {
        StartFrom::Running => format!(r#"<p class="sac-hint">{}</p>"#, esc(&start_hint(v.start))),
        s => format!(
            r#"<p class="sac-hint">{}</p><button type="button" class="sac-btn sac-primary sac-go" data-sac="go">Partir en Réaliste</button>"#,
            esc(&start_hint(s))
        ),
    };
    let message = v
        .message
        .map(|m| format!(r#"<p class="sac-msg" role="status">{}</p>"#, esc(m)))
        .unwrap_or_default();
    let sub = if v.run.is_some() {
        "En course · touche O"
    } else {
        "Préparation · touche O"
    };
    format!(
        r#"<div class="sac-card" role="dialog" aria-labelledby="sac-title"><div class="sac-head"><p class="sac-title" id="sac-title">Sac</p><p class="sac-sub">{sub}</p><button type="button" class="sac-close" data-sac="close" aria-label="Fermer le sac (O)" title="Fermer (O, Échap)">×</button></div><div class="sac-banner"><p class="sac-fc" id="sac-fc">{line}</p>{banner_note}{credit}</div><div class="sac-cols"><section class="sac-col sac-vet" aria-label="Vêtements"><h3 class="sac-h">Vêtements</h3>{vet}</section><section class="sac-col sac-alim" aria-label="Alimentation"><h3 class="sac-h">Alimentation</h3>{food}</section><section class="sac-col sac-eau" aria-label="Eau"><h3 class="sac-h">Eau</h3>{eau}</section></div>{iso}<div class="sac-foot"><dl class="sac-dl"><dt>Masse du sac</dt><dd id="sac-mass">{mass}</dd><dt>Apport prévu</dt><dd><span id="sac-intake">{intake}</span> <span class="sac-dim" id="sac-landmark">{landmark}</span><span class="sac-note sac-block" id="sac-intake-note">{note}</span></dd>{duration}<dt>Rappel</dt><dd><button type="button" class="sac-switch" role="switch" data-sac="rappel" aria-checked="{rappel}" aria-label="Rappel toutes les 45 min sans glucides"><span class="sac-knob"></span></button> <span class="sac-dim">toutes les 45 min sans glucides</span></dd></dl><div class="sac-go-box">{start}</div></div>{message}<p class="sac-store">{storage}</p></div>"#,
        line = esc(&v.banner.line),
        food = food_column(v),
        mass = d("sac-mass"),
        intake = d("sac-intake"),
        landmark = d("sac-landmark"),
        note = d("sac-intake-note"),
        rappel = v.sac.rappel_actif,
        storage = esc(v.storage),
    )
}

#[cfg(test)]
mod tests {
    use super::super::params::Params;
    use super::super::sac::{Fuel, Sac};
    use super::*;
    use crate::weather::openmeteo::{parse, tests::SAMPLE};
    use crate::weather::ScenarioId;

    fn a() -> &'static Alimentation {
        &Params::v1().alimentation
    }

    fn gel() -> Article {
        Article {
            nom: "Gel".into(),
            glucides_g_par_portion: 25.0,
            kind: CarbKind::GlucoseFructose,
            masse_g_par_portion: 32.0,
            quantite: 4,
            copie: Default::default(),
        }
    }

    fn sac() -> Sac {
        Sac {
            articles: vec![
                gel(),
                Article {
                    nom: "Barre <maison>".into(),
                    glucides_g_par_portion: 40.0,
                    kind: CarbKind::Glucose,
                    masse_g_par_portion: 55.0,
                    quantite: 2,
                    copie: Default::default(),
                },
            ],
            ..Sac::default()
        }
    }

    #[test]
    fn french_formats() {
        assert_eq!(format_grams(25.0), "25\u{202f}g");
        assert_eq!(format_grams(22.5), "22,5\u{202f}g");
        assert_eq!(format_mass(320.0), "320\u{202f}g");
        assert_eq!(format_mass(2_100.0), "2,1\u{202f}kg");
        assert_eq!(format_hours(4.0), "4\u{202f}h");
        assert_eq!(format_hours(2.5), "2\u{202f}h\u{202f}30");
        assert_eq!(format_hours(0.75), "45\u{202f}min");
        assert_eq!(article_title(&gel()), "Gel · ×\u{a0}4");
        assert_eq!(
            article_meta(25.0, CarbKind::GlucoseFructose, 32.0),
            "Glucides saisis\u{a0}: 25\u{202f}g · glucose + fructose · 32\u{202f}g"
        );
    }

    #[test]
    fn planned_intake_text_and_landmark() {
        let s = sac();
        let p = planned(a(), &s, Some(4.0));
        assert_eq!(p.value, "≈\u{a0}45\u{202f}g/h sur 4\u{202f}h");
        assert!(p
            .landmark
            .starts_with("repère publié\u{a0}: 30–60\u{202f}g/h"));
        assert!(p.landmark.contains(
            "jusqu’à 90\u{202f}g/h avec glucose + fructose au-delà de 2\u{202f}h\u{202f}30"
        ));
        assert_eq!(p.note, None);
        // Short run: only 30–60, and a gentle note above it.
        let p = planned(a(), &s, Some(2.0));
        assert_eq!(p.landmark, "repère publié\u{a0}: 30–60\u{202f}g/h");
        assert_eq!(p.value, "≈\u{a0}90\u{202f}g/h sur 2\u{202f}h");
        assert!(p.note.unwrap().contains("au plus 60\u{202f}g/h"));
        // No duration: the total only.
        let p = planned(a(), &s, None);
        assert_eq!(p.value, "180\u{202f}g emportés");
        assert!(p.note.is_some());
        let p = planned(a(), &Sac::default(), Some(3.0));
        assert_eq!(p.value, "Aucun glucide emporté");
    }

    #[test]
    fn forecast_banner_from_a_parsed_reading() {
        let mp = MeteoParams::v1();
        let r = parse(SAMPLE, 3).unwrap();
        // now = the current observation; cell at 2 453 m, runner at 2 953 m
        // → 3 000 m: −3,25 °C lower than the cell.
        let now_ms = 1_796_998_500_000.0;
        let b = forecast_banner(mp, Some(&r), None, 2_953.0, now_ms);
        assert!(b.credit);
        assert_eq!(b.note, None);
        // Slots ending 1797001200 (15 h UTC → 16 h in Madrid) and 1797004800.
        assert!(
            b.line
                .starts_with("Prévision 16\u{202f}h – 17\u{202f}h · 3\u{202f}000\u{202f}m\u{a0}: "),
            "{}",
            b.line
        );
        // −2,5 and −2,7 at 2 453 m → −5,75 and −5,95 → « −6 °C ».
        assert!(b.line.contains(": −6\u{202f}°C · "), "{}", b.line);
        // Wind 27,3 km/h from 348° (NNW → N).
        assert!(
            b.line.contains("vent jusqu’à 27\u{202f}km/h N"),
            "{}",
            b.line
        );
        assert!(b.line.contains("ressenti −"), "{}", b.line);
        assert!(
            b.line.contains("neige faible vers 15\u{202f}h"),
            "{}",
            b.line
        );
        // Lower: warmer (the lapse rate is applied).
        let low = forecast_banner(mp, Some(&r), None, 1_000.0, now_ms);
        assert!(
            low.line.contains("1\u{202f}000\u{202f}m\u{a0}: 7 à 7")
                || low
                    .line
                    .contains("1\u{202f}000\u{202f}m\u{a0}: 7\u{202f}°C"),
            "{}",
            low.line
        );
        // All hours past: no forecast line, the current values instead.
        let later = forecast_banner(
            mp,
            Some(&r),
            Some((
                r.now,
                Source::Live {
                    fetched_at_ms: now_ms,
                    age_s: 0.0,
                },
            )),
            2_953.0,
            now_ms + 6.0 * 3_600_000.0,
        );
        assert!(later.line.starts_with("Maintenant · 3\u{202f}000\u{202f}m"));
        assert!(later.credit);
    }

    #[test]
    fn scenario_and_waiting_banners() {
        let mp = MeteoParams::v1();
        let id = ScenarioId::from_key("pluie").unwrap_or(ScenarioId::BeauFroid);
        let b = forecast_banner(
            mp,
            None,
            Some((id.scenario().values, Source::Scenario(id))),
            2_410.0,
            0.0,
        );
        assert_eq!(
            b.note.as_deref(),
            Some(format!("Scénario {}\u{a0}: pas de prévision", id.scenario().label).as_str())
        );
        assert!(b.line.contains("2\u{202f}400\u{202f}m"), "{}", b.line);
        assert!(b.credit, "archive values from Open-Meteo");
        let w = forecast_banner(mp, None, None, 2_410.0, 0.0);
        assert!(!w.credit);
    }

    #[test]
    fn hud_texts_and_hatch() {
        assert_eq!(
            reminder_text(2_700.0),
            "45\u{202f}min sans glucides · Sac\u{a0}: O"
        );
        assert_eq!(
            reminder_text(5_400.0),
            "1\u{202f}h\u{202f}30 sans glucides · Sac\u{a0}: O"
        );
        assert_eq!(
            low_reserve_text(0.25),
            "Réserves basses (25\u{202f}%) · Sac\u{a0}: O"
        );
        assert_eq!(absorption_text(25.0), "+\u{a0}25\u{202f}g en absorption");
        assert_eq!(absorption_text(0.0), "");
        assert_eq!(hatch(0.25, 54.0, 540.0), (25.0, 10.0));
        let (l, w) = hatch(0.95, 100.0, 540.0);
        assert!((l + w - 100.0).abs() < 1e-9, "capped at 100 %");
        assert_eq!(hatch(0.5, 0.0, 540.0).1, 0.0);
        assert_eq!(bilan_carbs(75.0), "75\u{202f}g");
    }

    #[test]
    fn low_reserves_come_before_the_reminder() {
        let low = low_reserve_text(0.05);
        let rem = reminder_text(14_000.0);
        assert!(is_fuel_pill(&low) && is_fuel_pill(&rem));
        assert!(!is_fuel_pill("Sentiers masqués (L)"));
        // Both due: « Réserves basses » only.
        assert_eq!(
            fuel_pill(Some(14_000.0), Some(0.05), None, false),
            FuelPill::Low(low.clone())
        );
        // A reminder on screen gives way to the low reserves.
        assert_eq!(
            fuel_pill(None, Some(0.05), Some(&rem), false),
            FuelPill::Low(low.clone())
        );
        // Another pill is left alone (and the reminder is not shown).
        assert_eq!(
            fuel_pill(
                Some(2_700.0),
                Some(0.05),
                Some("Sentiers masqués (L)"),
                false
            ),
            FuelPill::Keep
        );
        // The reminder alone.
        assert_eq!(
            fuel_pill(Some(2_700.0), None, None, false),
            FuelPill::Reminder(reminder_text(2_700.0))
        );
        // Reserves back up: our low pill goes, a reminder stays.
        assert_eq!(fuel_pill(None, None, Some(&low), true), FuelPill::HideLow);
        assert_eq!(fuel_pill(None, None, Some(&rem), true), FuelPill::Keep);
        assert_eq!(fuel_pill(None, None, Some(&low), false), FuelPill::Keep);
    }

    fn view<'a>(s: &'a Sac, banner: &'a Banner, run: Option<RunView<'a>>) -> PanelView<'a> {
        PanelView {
            sac: s,
            run,
            banner,
            form: None,
            duration: DurationView::Field {
                text: "4",
                error: None,
            },
            storage: "Enregistré sur cet appareil",
            message: None,
            start: if run.is_some() {
                StartFrom::Running
            } else {
                StartFrom::View
            },
            blank_dynamic: false,
        }
    }

    #[test]
    fn panel_preparation_markup() {
        let s = Sac {
            duree_prevue_h: Some(4.0),
            ..sac()
        };
        let banner = Banner {
            line: "Prévision 14 h – 2 h".into(),
            note: None,
            credit: true,
        };
        let html = panel_markup(a(), &view(&s, &banner, None));
        for needle in [
            "Préparation · touche O",
            "Vêtements",
            "Alimentation",
            "Eau",
            "Gel · ×\u{a0}4",
            "Barre &lt;maison&gt;",
            "+ Ajouter un article",
            "lues sur l’emballage par l’utilisateur",
            "Masse du sac",
            "238\u{202f}g",
            "≈\u{a0}45\u{202f}g/h sur 4\u{202f}h",
            "repère publié",
            "Partir en Réaliste",
            r#"data-sac="go""#,
            r#"data-sac="close""#,
            r#"data-sac="del" data-i="1""#,
            r#"aria-checked="true""#,
            "Données météo : Open-Meteo.com (CC BY 4.0)",
            r#"id="sac-duree""#,
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains("Isolation"), "no US-31 bar");
        assert!(!html.contains("Flasque ×"), "no fake water item");
        assert!(!html.contains("Manger"));
        let no_credit = Banner {
            credit: false,
            ..banner.clone()
        };
        assert!(!panel_markup(a(), &view(&s, &no_credit, None)).contains("CC BY"));
        // Empty Sac and the inline form.
        let empty = Sac::default();
        let draft = ArticleDraft::default();
        let errors = [(ArticleField::Nom, super::super::sac::ERR_NAME)];
        let mut v = view(&empty, &banner, None);
        v.form = Some(FormView {
            editing: None,
            draft: &draft,
            errors: &errors,
        });
        let html = panel_markup(a(), &v);
        assert!(html.contains("Sac vide"));
        assert!(html.contains(r#"id="sac-f-nom""#) && html.contains(r#"id="sac-f-qte""#));
        assert!(html.contains("glucose + fructose") && html.contains("glucose seul"));
        assert!(html.contains(super::super::sac::ERR_NAME));
        assert!(!html.contains("+ Ajouter un article"));
        // Blank dynamic texts for the change detection.
        v.blank_dynamic = true;
        assert!(!panel_markup(a(), &v).contains("Aucun glucide emporté"));
        assert!(dynamic_texts(a(), &v)
            .iter()
            .any(|(id, t)| *id == "sac-intake" && t == "Aucun glucide emporté"));
    }

    #[test]
    fn panel_in_the_realiste() {
        let s = sac();
        let mut fuel = Fuel::default();
        fuel.load(&s);
        fuel.eat(a(), 0).unwrap();
        let banner = Banner {
            line: "x".into(),
            note: Some("Scénario Pluie : pas de prévision".into()),
            credit: true,
        };
        let run = RunView {
            stock: &fuel.stock,
            paused: false,
            pending_g: fuel.pending_g(),
            waiting_g: fuel.waiting_g(),
            rate_g_h: 0.0,
            cap_g_h: 60.0,
            eaten_g: fuel.eaten_g,
        };
        let mut v = view(&s, &banner, Some(run));
        v.duration = DurationView::Route {
            seconds: 4.0 * 3_600.0,
        };
        let html = panel_markup(a(), &v);
        assert!(html.contains("En course · touche O"));
        assert!(html.contains("Gel · reste 3 / 4"));
        assert!(html.contains(r#"data-sac="eat" data-i="0""#));
        assert!(html.contains("estimation de l’itinéraire"));
        assert!(html.contains("en absorption\u{a0}: 25\u{202f}g"));
        assert!(!html.contains("Partir en Réaliste"));
        assert!(html.contains("Scénario Pluie"));
        assert!(!html.contains(" disabled"));
        let paused = RunView {
            paused: true,
            ..run
        };
        let html = panel_markup(a(), &view(&s, &banner, Some(paused)));
        assert_eq!(html.matches(r#"data-sac="eat""#).count(), 2);
        assert_eq!(html.matches(" disabled").count(), 2, "Manger off in pause");
    }

    #[test]
    fn start_hints() {
        assert!(start_hint(StartFrom::Route("Lacs")).contains("« Lacs »"));
        assert!(start_hint(StartFrom::View).contains("centre de la vue"));
    }

    /// US-29 fix-up: a run with nothing eaten never shows « -0 ».
    #[test]
    fn run_line_never_shows_negative_zero() {
        let r = RunView {
            stock: &[],
            paused: false,
            pending_g: -1e-9,
            waiting_g: -0.0,
            rate_g_h: -0.3,
            cap_g_h: 60.0,
            eaten_g: -0.0,
        };
        let line = run_line(&r);
        assert!(!line.contains('-') && !line.contains('−'), "{line}");
        assert!(line.starts_with(
            "Pris\u{a0}: 0\u{202f}g · en absorption\u{a0}: 0\u{202f}g · 0\u{202f}g/h absorbés"
        ));
        assert_eq!(format_grams(-0.02), "0\u{202f}g");
        assert_eq!(format_mass(-3.0), "0\u{202f}g");
        assert_eq!(format_rate(f64::NAN), "0\u{202f}g/h");
    }
}
