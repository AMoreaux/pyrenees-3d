//! Markup of the run (pure strings, tested natively): the control bar above
//! the Trail dock (D32-14), the guard dialog (D32-10), the pause on alert,
//! the end-of-run bilan screen (D32-12) and its « Dernière sortie » line.
//! Glass HUD style (`sortie.css`), French typography.

use super::bilan::{SlopeClass, StoredBilan};
use super::clock::multiplier_text;
use super::sim::{AlertKind, Gestion};
use super::text::{alert_action, alert_question, comma, duration, hms, km, pace};
use crate::fantome::tz::{date_fr, paris_civil};
use crate::physio::realiste_ui::{zone_color, Candidate};

pub const OPEN_METEO_CREDIT: &str = "Données météo : Open-Meteo.com (CC BY 4.0)";
pub const READY_PILL: &str = "Prêt · bougez, Espace ou Y (autoplay) pour partir";
pub const NO_ROUTE_PILL: &str =
    "Choisissez un itinéraire (Découvrir) ou une trace (T) pour l’autoplay";
pub const PAUSED_PILL: &str = "En pause · Espace pour reprendre";
pub const ARRIVAL_PILL: &str = "Arrivée · X pour terminer, Espace pour continuer à la main";
pub const UNAVAILABLE_PILL: &str = "Disponible en Trail Réaliste";
pub const INTERRUPTED_PILL: &str = "Dernière sortie interrompue";
pub const SUNSET_PILL: &str = "Lumière figée, la nuit n’est pas rendue";
pub const EXPORT_GONE: &str =
    "Export indisponible : la sortie complète n’est gardée que jusqu’au rechargement";
pub const NOTHING_CHOSEN: &str = "Choisissez un itinéraire (Découvrir) ou une trace (T)";

pub fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// « Itinéraire à 420 m · rejoignez-le ».
pub fn far_text(m: f64) -> String {
    format!("Itinéraire à {} · rejoignez-le", km(m))
}

/// « Heure simulée 11:02 ».
pub fn scene_time_text(unix_s: f64) -> String {
    let c = paris_civil(unix_s as i64);
    format!("Heure simulée {}:{:02}", c.h, c.mi)
}

/// « Sortie en cours — 1:32:40. Quitter termine la sortie. »
pub fn guard_text(total_s: u32) -> String {
    format!(
        "Sortie en cours — {}. Quitter termine la sortie.",
        hms(total_s)
    )
}

/// What the control bar shows.
#[derive(Clone, Debug, PartialEq)]
pub struct BarView<'a> {
    /// `prete`, `en-cours`, `pause`, `terminee`.
    pub phase: &'a str,
    pub auto: bool,
    pub multipliers: &'a [f64],
    pub mult_index: usize,
    pub total_s: u32,
    pub moving_s: u32,
    /// Share of the route done, with its water points `(share, potable)`.
    pub progress: Option<f64>,
    pub water: &'a [(f64, bool)],
    pub scene: String,
    pub gestion: Gestion,
    pub zone: u8,
    pub route_name: Option<&'a str>,
}

/// US-37: where the viewer puts the destination line (it replaces the key
/// reminder of line 2; the keys go to the tooltips and the help).
pub const DEST_SLOT: &str = "<!--dest-->";

/// The bar's badge: « AUTOPLAY ×20 », « MANUEL », « EN PAUSE », « PRÊTE ».
pub fn badge(v: &BarView<'_>) -> String {
    match v.phase {
        "prete" => "PRÊTE".into(),
        "pause" => "EN PAUSE".into(),
        "terminee" => "TERMINÉE".into(),
        _ if v.auto => format!(
            "AUTOPLAY {}",
            multiplier_text(v.multipliers.get(v.mult_index).copied().unwrap_or(1.0))
        ),
        _ => "MANUEL".into(),
    }
}

/// The structure of the bar (stable between frames; the timers, badge and
/// progress are fields filled every frame).
pub fn bar_markup(v: &BarView<'_>) -> String {
    let notches: String = v
        .multipliers
        .iter()
        .enumerate()
        .map(|(i, m)| {
            format!(
                r#"<button type="button" class="so-notch{on}" data-so="mult" data-i="{i}" aria-pressed="{p}" title="{title}">{t}</button>"#,
                title = if v.auto {
                    format!("Multiplicateur {}", multiplier_text(*m))
                } else {
                    "Autoplay seulement (6.5)".to_string()
                },
                on = if v.auto && i == v.mult_index { " is-on" } else { "" },
                p = v.auto && i == v.mult_index,
                t = multiplier_text(*m),
            )
        })
        .collect();
    let ticks: String = v
        .water
        .iter()
        .map(|(f, potable)| {
            format!(
                r#"<span class="so-water{}" style="left:{:.2}%" title="{}"></span>"#,
                if *potable { "" } else { " is-unsure" },
                f.clamp(0.0, 1.0) * 100.0,
                if *potable {
                    "Point d’eau potable"
                } else {
                    "Potabilité non garantie"
                }
            )
        })
        .collect();
    let progress = match v.progress {
        Some(_) => format!(
            r#"<div class="so-progress" aria-label="Progression"><span class="so-done" id="so-done"></span>{ticks}</div>"#
        ),
        None => String::new(),
    };
    let route = v
        .route_name
        .map(|n| {
            format!(
                r#"<span class="so-route" title="Itinéraire suivi">{}</span>"#,
                esc(n)
            )
        })
        .unwrap_or_default();
    // US-37: J / K drawn next to « Temps » in the autoplay only.
    let jk = if v.auto {
        r#"<span class="ef-keys" id="so-jk" aria-hidden="true"><kbd>J</kbd><kbd>K</kbd></span>"#
    } else {
        ""
    };
    let jk_title = if v.auto {
        "J / K : multiplicateur · Y : reprendre la main"
    } else {
        "Autoplay seulement (6.5) · Y : autoplay"
    };
    let time_k = if v.auto {
        "TEMPS"
    } else {
        "TEMPS · autoplay seulement"
    };
    let toggle = crate::destination::ui::toggle_markup(
        v.auto && v.phase != "prete",
        &multiplier_text(v.multipliers.get(v.mult_index).copied().unwrap_or(1.0)),
    );
    format!(
        r#"<div class="so-bar" role="group" aria-label="Sortie" data-phase="{phase}" data-auto="{auto}"><div class="so-row">{toggle}<span class="so-badge so-sr" id="so-badge">{badge}</span><span class="so-timer"><span class="so-k">Total</span><span class="so-v" id="so-total">{total}</span></span><span class="so-timer"><span class="so-k">En mouvement</span><span class="so-v" id="so-moving">{moving}</span></span><button type="button" class="so-btn" data-so="pause" id="so-pause" title="Pause · Espace">{pause}</button><span class="so-time" id="so-time"><span class="so-k">{time_k}</span>{jk}<span class="so-notches{dim}" role="group" aria-label="Multiplicateur" title="{jk_title}">{notches}</span></span><button type="button" class="so-btn so-end" data-so="end" title="Terminer · X">Terminer</button></div><div class="so-row so-row2">{route}{progress}<span class="so-scene" id="so-scene">{scene}</span><label class="so-gestion">Gestion en autoplay <select data-so="gestion" aria-label="Gestion en autoplay"><option value="auto"{ga}>Automatique, pause sur alerte</option><option value="demander"{gd}>Me demander</option></select></label></div>{DEST_SLOT}</div>"#,
        dim = if v.auto { "" } else { " is-dim" },
        phase = v.phase,
        auto = v.auto,
        badge = badge(v),
        total = hms(v.total_s),
        moving = hms(v.moving_s),
        pause = if v.phase == "pause" {
            "Reprendre"
        } else {
            "Pause"
        },
        scene = esc(&v.scene),
        ga = if v.gestion == Gestion::Auto {
            " selected"
        } else {
            ""
        },
        gd = if v.gestion == Gestion::Ask {
            " selected"
        } else {
            ""
        },
    )
}

/// The guard dialog: focus on « Continuer la sortie » (Entrée, Échap).
pub fn guard_markup(total_s: u32) -> String {
    format!(
        r#"<div class="so-guard" role="alertdialog" aria-modal="true" aria-labelledby="so-guard-t"><p class="so-guard-t" id="so-guard-t">{}</p><div class="so-guard-b"><button type="button" class="so-btn so-primary" data-so="guard-continue" autofocus>Continuer la sortie</button><button type="button" class="so-btn" data-so="guard-end">Terminer et voir le bilan <kbd>X</kbd></button></div></div>"#,
        esc(&guard_text(total_s))
    )
}

/// The pause on alert: the question, Space to continue without the action,
/// the action when there is one, « Reprendre la main ».
pub fn alert_markup(kind: AlertKind, at_s: u32) -> String {
    // US-34: gear missing from the Sac: the autoplay cannot go on —
    // « Reprendre la main » (focus) or « Terminer la sortie »; Space gives
    // the hand back at ×1 on the spot.
    if matches!(kind, AlertKind::GearMissing { in_sac: false, .. }) {
        return format!(
            r#"<div class="so-alert" role="alertdialog" aria-labelledby="so-alert-t" data-kind="{key}"><p class="so-alert-k">Pause sur alerte · {at}</p><p class="so-alert-t" id="so-alert-t">{q}</p><div class="so-guard-b"><button type="button" class="so-btn so-primary" data-so="alert-hand" autofocus>Reprendre la main <kbd>Espace</kbd></button><button type="button" class="so-btn" data-so="end">Terminer la sortie</button></div></div>"#,
            key = kind.key(),
            at = hms(at_s),
            q = esc(alert_question(kind)),
        );
    }
    let action = alert_action(kind)
        .map(|a| format!(r#"<button type="button" class="so-btn so-primary" data-so="alert-apply">{}</button>"#, esc(a)))
        .unwrap_or_default();
    format!(
        r#"<div class="so-alert" role="alertdialog" aria-labelledby="so-alert-t" data-kind="{key}"><p class="so-alert-k">Pause sur alerte · {at}</p><p class="so-alert-t" id="so-alert-t">{q}</p><div class="so-guard-b">{action}<button type="button" class="so-btn" data-so="alert-continue">Continuer <kbd>Espace</kbd></button><button type="button" class="so-btn" data-so="alert-hand">Reprendre la main</button></div></div>"#,
        key = kind.key(),
        at = hms(at_s),
        q = esc(alert_question(kind)),
    )
}

/// « Dernière sortie » in the dock: durée, distance, D+.
pub fn dock_last(b: &StoredBilan) -> String {
    format!(
        r#"<button type="button" class="rg-btn so-last" data-ta="bilan" title="Rouvrir le bilan">Dernière sortie{} · {} · {} · D+ {:.0}&#8239;m</button>"#,
        if b.interrupted { " (interrompue)" } else { "" },
        hms(b.totals.total_s),
        km(b.totals.distance_m),
        b.totals.ascent_m
    )
}

/// The export button's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Export {
    /// The full 1 s recording is in memory.
    Ready,
    /// Reloaded since: disabled with its tooltip.
    Gone,
}

/// The chart's x axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Distance,
    Time,
}

fn chart(b: &StoredBilan, axis: Axis) -> String {
    const W: f64 = 560.0;
    const H: f64 = 120.0;
    let s = &b.series;
    if s.len() < 2 {
        return String::new();
    }
    let xi = if axis == Axis::Distance { 0 } else { 1 };
    let x_max = s.last().map_or(1.0, |r| r[xi]).max(1e-9);
    let x = |r: &[f64; 5]| r[xi] / x_max * W;
    let (h_lo, h_hi) = s.iter().fold((f64::MAX, f64::MIN), |(a, b2), r| {
        (a.min(r[2]), b2.max(r[2]))
    });
    let (r_lo, r_hi) = s.iter().fold((f64::MAX, f64::MIN), |(a, b2), r| {
        (a.min(r[3]), b2.max(r[3]))
    });
    let y = |v: f64, lo: f64, hi: f64| H - 6.0 - (v - lo) / (hi - lo).max(1e-9) * (H - 12.0);
    let mut alt = format!("M0,{H} ");
    let mut hr = String::new();
    let mut en = String::new();
    for (k, r) in s.iter().enumerate() {
        let px = x(r);
        alt.push_str(&format!("L{px:.1},{:.1} ", y(r[2], h_lo, h_hi)));
        let c = if k == 0 { 'M' } else { 'L' };
        hr.push_str(&format!("{c}{px:.1},{:.1} ", y(r[3], r_lo, r_hi)));
        en.push_str(&format!("{c}{px:.1},{:.1} ", y(r[4], 0.0, 1.0)));
    }
    alt.push_str(&format!("L{W},{H} Z"));
    // Event marks: by time, or at the distance reached at that time.
    let marks: String = b
        .marks
        .iter()
        .map(|(t, key)| {
            let t = f64::from(*t);
            let px = match axis {
                Axis::Time => t / x_max * W,
                Axis::Distance => {
                    let i = s.partition_point(|r| r[1] < t).min(s.len() - 1);
                    s[i][0] / x_max * W
                }
            };
            format!(
                r#"<line class="so-mark" data-k="{}" x1="{px:.1}" x2="{px:.1}" y1="0" y2="{H}"/>"#,
                esc(key)
            )
        })
        .collect();
    let end = match axis {
        Axis::Distance => km(x_max),
        Axis::Time => hms(x_max as u32),
    };
    format!(
        r#"<div class="so-chart"><div class="so-chart-h"><span class="so-k">Altitude, FC et énergie</span><span class="so-legend"><i class="l-alt"></i>Altitude {lo:.0}–{hi:.0}&#8239;m <i class="l-hr"></i>FC {rlo:.0}–{rhi:.0} <i class="l-en"></i>Énergie</span><span class="so-axis" role="group" aria-label="Axe"><button type="button" data-so="axis" data-v="distance" aria-pressed="{d}">Distance</button><button type="button" data-so="axis" data-v="temps" aria-pressed="{t}">Temps</button></span></div><svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" class="so-svg" role="img" aria-label="Altitude, FC et énergie selon la {ax}"><path class="so-alt" d="{alt}"/>{marks}<path class="so-hr" d="{hr}"/><path class="so-en" d="{en}"/></svg><div class="so-chart-f"><span>0</span><span>{end}</span></div></div>"#,
        lo = h_lo,
        hi = h_hi,
        rlo = r_lo,
        rhi = r_hi,
        d = axis == Axis::Distance,
        t = axis == Axis::Time,
        ax = if axis == Axis::Distance {
            "distance"
        } else {
            "durée"
        },
    )
}

fn fig(k: &str, v: String, sub: String) -> String {
    format!(
        r#"<div class="so-fig"><span class="so-k">{k}</span><span class="so-big">{v}</span><span class="so-sub">{sub}</span></div>"#
    )
}

/// The bilan screen.
pub fn bilan_markup(
    b: &StoredBilan,
    candidates: &[Candidate<'_>],
    export: Export,
    axis: Axis,
) -> String {
    let t = &b.totals;
    let name = b.name.clone().unwrap_or_else(|| "Sortie libre".to_string());
    let start = b.start_unix_s as i64;
    let c = paris_civil(start);
    let modes: Vec<String> = b
        .modes
        .iter()
        .map(|(m, s)| format!("{} {}", esc(m), duration(f64::from(*s))))
        .collect();
    let state = if b.interrupted {
        "Interrompue"
    } else {
        "Terminée"
    };
    let partial = if b.partial { " · Partielle" } else { "" };
    let head = format!(
        r#"<header class="so-bh"><div><p class="so-bt" id="so-bt">{name}</p><p class="so-bsub">{date} · départ de la scène {h}:{mi:02} · <span class="so-state" data-state="{sk}">{state}</span>{partial} · {modes} · durée réelle jouée {real}</p></div><button type="button" class="so-close" data-so="close-bilan" aria-label="Fermer le bilan">×</button></header>"#,
        name = esc(&name),
        date = date_fr(start),
        h = c.h,
        mi = c.mi,
        sk = if b.interrupted {
            "interrompue"
        } else {
            "terminee"
        },
        modes = if modes.is_empty() {
            "—".to_string()
        } else {
            modes.join(", ")
        },
        real = duration(b.real_played_s),
    );
    let hr = match (t.hr_avg, t.hr_max) {
        (Some(a), Some(m)) => (format!("{a:.0}&#8239;bpm"), format!("max {m:.0}&#8239;bpm")),
        (None, Some(m)) => ("—".into(), format!("max {m:.0}&#8239;bpm")),
        _ => ("—".into(), String::new()),
    };
    let figures = [
        fig("Temps total", hms(t.total_s), "arrêts compris".into()),
        fig("En mouvement", hms(t.moving_s), "≥ 0,2&#8239;m/s".into()),
        fig("Distance", km(t.distance_m), String::new()),
        fig(
            "D+ / D−",
            format!("{:.0} / {:.0}&#8239;m", t.ascent_m, t.descent_m),
            String::new(),
        ),
        fig(
            "Allure moyenne",
            pace(t.pace_s_per_km),
            t.speed_kmh()
                .map(|v| format!("{}&#8239;km/h", comma(v, 1)))
                .unwrap_or_default(),
        ),
        fig("FC moyenne", hr.0, hr.1),
    ]
    .concat();
    let total = f64::from(t.total_s.max(1));
    let zones: String = (0..=5u8)
        .map(|z| {
            let s = t.zone_s[usize::from(z)];
            let label = if z == 0 { "sous Z1".to_string() } else { format!("Z{z}") };
            let color = if z == 0 { "#8A93A3" } else { zone_color(z) };
            format!(
                r#"<div class="so-zone"><span class="so-zk">{label}</span><span class="so-zbar"><span style="width:{w:.1}%;background:{color}"></span></span><span class="so-zv">{d} · {w:.0}&#8239;%</span></div>"#,
                w = f64::from(s) / total * 100.0,
                d = hms(s),
            )
        })
        .collect();
    let n = &b.nutrition;
    let articles: Vec<String> = n
        .per_article
        .iter()
        .map(|(a, k, g)| format!("{} ×{} ({:.0}&#8239;g)", esc(a), k, g))
        .collect();
    let g0 = n.glycogen_start_g.max(1e-9);
    let nutrition = format!(
        r#"<section class="so-sec"><h3>Alimentation</h3><dl><dt>Glycogène</dt><dd>{:.0} → {:.0}&#8239;g (au plus bas {:.0}&#8239;g, {:.0}&#8239;%)</dd><dt>Glucides ingérés</dt><dd>{:.0}&#8239;g · {:.0}&#8239;g/h</dd><dt>Par article</dt><dd>{}</dd><dt>Réserves basses</dt><dd>{}</dd></dl></section>"#,
        n.glycogen_start_g,
        n.glycogen_end_g,
        n.glycogen_min_g,
        n.glycogen_min_g / g0 * 100.0,
        n.eaten_g,
        n.rate_g_h,
        if articles.is_empty() {
            "—".to_string()
        } else {
            articles.join(", ")
        },
        if n.low_s > 0 {
            hms(n.low_s)
        } else {
            "non atteintes".into()
        },
    );
    // US-36: the refills by place (sources and refuges apart), the refuges
    // passed without a stop, the resupplies at the refuges.
    let refuges = b.refuges.as_ref();
    let water = match (&b.water, refuges) {
        (Some(w), Some(r)) => {
            let mut refills = crate::ravitaillement::ui::refills_text(&r.refills);
            let mut unused = Vec::new();
            if w.unused_points > 0 {
                unused.push(format!(
                    "{} point{} d’eau",
                    w.unused_points,
                    if w.unused_points > 1 { "s" } else { "" }
                ));
            }
            unused.extend(r.unused.iter().cloned());
            if !unused.is_empty() {
                refills.push_str(&format!(
                    " · à proximité, non utilisés\u{a0}: {}",
                    unused.join(", ")
                ));
            }
            format!(
                r#"<section class="so-sec"><h3>Hydratation</h3><dl><dt>Eau bue</dt><dd>{}&#8239;L</dd><dt>Perte sudorale estimée</dt><dd>{}&#8239;L</dd><dt>Bilan au plus bas · à la fin</dt><dd>−{}&#8239;% · −{}&#8239;%</dd><dt>Remplissages</dt><dd id="so-refills">{}</dd><dt>Au-delà de −2&#8239;%</dt><dd>{}</dd></dl></section>"#,
                comma(w.drunk_l, 2),
                comma(w.lost_l, 2),
                comma(w.max_deficit * 100.0, 1),
                comma(w.end_deficit * 100.0, 1),
                esc(&refills),
                if w.beyond_s > 0.0 {
                    hms(w.beyond_s as u32)
                } else {
                    "jamais".into()
                },
            )
        }
        (Some(w), None) => format!(
            r#"<section class="so-sec"><h3>Hydratation</h3><dl><dt>Eau bue</dt><dd>{}&#8239;L</dd><dt>Perte sudorale estimée</dt><dd>{}&#8239;L</dd><dt>Bilan au plus bas · à la fin</dt><dd>−{}&#8239;% · −{}&#8239;%</dd><dt>Remplissages</dt><dd>{}{}</dd><dt>Au-delà de −2&#8239;%</dt><dd>{}</dd></dl></section>"#,
            comma(w.drunk_l, 2),
            comma(w.lost_l, 2),
            comma(w.max_deficit * 100.0, 1),
            comma(w.end_deficit * 100.0, 1),
            w.refills,
            if w.unused_points > 0 {
                format!(
                    " · {} point{} à proximité, non utilisé{}",
                    w.unused_points,
                    if w.unused_points > 1 { "s" } else { "" },
                    if w.unused_points > 1 { "s" } else { "" }
                )
            } else {
                String::new()
            },
            if w.beyond_s > 0.0 {
                hms(w.beyond_s as u32)
            } else {
                "jamais".into()
            },
        ),
        (None, _) => String::new(),
    };
    let nutrition = match refuges {
        Some(r) => nutrition.replace(
            "<dt>Réserves basses</dt>",
            &format!(
                r#"<dt>Ravitaillement au refuge</dt><dd id="so-supplies">{}</dd><dt>Réserves basses</dt>"#,
                esc(&crate::ravitaillement::ui::supplies_text(&r.supplies))
            ),
        ),
        None => nutrition,
    };
    let thermal = match &b.thermal {
        Some(th) => {
            let sum: f64 = th.band_s.iter().sum::<f64>().max(1e-9);
            format!(
                r#"<section class="so-sec"><h3>Thermique</h3><dl><dt>Sous / dans / au-dessus de la plage (IREQ)</dt><dd>{:.0} / {:.0} / {:.0}&#8239;%</dd><dt>« Vous avez froid »</dt><dd>{}</dd><dt>Changements de couche</dt><dd>{}</dd></dl></section>"#,
                th.band_s[0] / sum * 100.0,
                th.band_s[1] / sum * 100.0,
                th.band_s[2] / sum * 100.0,
                duration(th.froid_s),
                th.changes
            )
        }
        None => String::new(),
    };
    let souffle = format!(
        r#"<section class="so-sec"><h3>Souffle et mode de jeu</h3><dl><dt>Vidanges du Souffle</dt><dd>{}</dd><dt>Zone cible</dt><dd>Z{}</dd></dl></section>"#,
        b.souffle_empties, b.target_zone
    );
    let events: String = if b.events.is_empty() {
        r#"<li class="so-none">Aucun événement</li>"#.to_string()
    } else {
        b.events
            .iter()
            .map(|e| {
                format!(
                    r#"<li data-k="{}"><span class="so-et">{}</span> {}</li>"#,
                    esc(&e.key),
                    hms(e.t_s),
                    esc(&e.label)
                )
            })
            .collect()
    };
    let estimate = match &b.estimate {
        Some(e) => {
            let causes: String = e
                .causes
                .iter()
                .map(|(k, v)| format!("<li>{} · {}</li>", esc(k), esc(v)))
                .collect();
            format!(
                r#"<div class="so-est"><p class="so-k">Comparaison à l’estimation Découvrir</p><p>Estimé {} · réalisé en mouvement {} · écart {}{}&#8239;%</p><ul class="so-causes">{}</ul></div>"#,
                hms(e.estimated_s.round() as u32),
                hms(e.moving_s.round() as u32),
                if e.gap_pct >= 0.0 { "+" } else { "−" },
                comma(e.gap_pct.abs(), 1),
                causes
            )
        }
        None => String::new(),
    };
    let compare = if candidates.is_empty() {
        r#"<p class="so-note">Aucune trace affichée ne suit ce parcours (même départ, même arrivée, 80 % du tracé ; fantômes exclus).</p>"#.to_string()
    } else {
        candidates
            .iter()
            .map(|c| {
                format!(
                    r#"<div class="rb-cand"><span class="rb-swatch" style="background:{}"></span><span class="rb-name">{}</span><button type="button" class="rb-btn" data-ra="compare" data-id="{}">Comparer à cette trace</button></div>"#,
                    esc(c.color),
                    esc(c.name),
                    esc(c.id)
                )
            })
            .collect()
    };
    // US-37: per destination, estimated at « Aller ici » vs realised.
    let destination = b
        .destination
        .as_ref()
        .map(destination_section)
        .unwrap_or_default();
    let credit = if b.weather.is_some() {
        format!(r#"<p class="so-credit">{OPEN_METEO_CREDIT}</p>"#)
    } else {
        String::new()
    };
    let export_btn = match export {
        Export::Ready => r#"<button type="button" class="so-btn" data-so="export">Exporter le fantôme (GPX)</button>"#.to_string(),
        Export::Gone => format!(r#"<button type="button" class="so-btn" data-so="export" disabled aria-disabled="true" title="{EXPORT_GONE}">Exporter le fantôme (GPX)</button>"#),
    };
    format!(
        r#"<div class="so-bilan" role="dialog" aria-modal="true" aria-labelledby="so-bt">{head}<div class="so-body"><div class="so-figs">{figures}</div>{chart}<div class="so-cols"><section class="so-sec"><h3>Temps par zone de FC</h3>{zones}</section>{nutrition}{water}{thermal}{materiel}{meteo}{souffle}</div><section class="so-sec so-events"><h3>Événements clés</h3><ol>{events}</ol></section><section class="so-sec">{estimate}{destination}<div class="rb-compare">{compare}</div></section>{credit}</div><footer class="so-foot">{export_btn}<button type="button" class="so-btn" data-so="delete-bilan">Supprimer ce bilan</button><button type="button" class="so-btn so-primary" data-so="close-bilan">Fermer</button></footer></div>"#,
        chart = chart(b, axis),
        materiel = b
            .materiel
            .as_ref()
            .map(crate::physio::materiel_ui::bilan_markup)
            .unwrap_or_default(),
        meteo = b
            .meteo
            .as_ref()
            .map(super::meteo::bilan_markup)
            .unwrap_or_default(),
    )
}

/// US-37: « Destinations »: each destination's estimate at « Aller ici »
/// against the total time realised, the gap; waypoints reached,
/// cancellations, gestures of the action panel (« manuel »).
fn destination_section(d: &crate::destination::guide::DestBilan) -> String {
    use crate::destination::guide::gap_text;
    let rows: String = d
        .rows
        .iter()
        .map(|r| {
            format!(
                r#"<li data-status="{st}">{n} · estimé {e}{sim} · {real}</li>"#,
                st = esc(&r.status),
                n = esc(&r.name),
                e = hms(r.estimated_s.round() as u32),
                sim = if r.simulated { "" } else { " (≈)" },
                real = match (r.realised_s, r.gap_pct()) {
                    (Some(t), Some(g)) => format!(
                        "réalisé {} · écart {}",
                        hms(t.round() as u32),
                        esc(&gap_text(g))
                    ),
                    _ => esc(&r.status),
                }
            )
        })
        .collect();
    let list = |items: &[(u32, String)]| -> String {
        if items.is_empty() {
            "—".to_string()
        } else {
            items
                .iter()
                .map(|(t, s)| format!("{} {}", hms(*t), esc(s)))
                .collect::<Vec<_>>()
                .join(" · ")
        }
    };
    format!(
        r#"<div class="so-est so-dest-b"><p class="so-k">Destinations</p><ul class="so-causes">{rows}</ul><dl><dt>Étapes atteintes</dt><dd>{}</dd><dt>Annulations et remplacements</dt><dd>{}</dd><dt>Actions manuelles</dt><dd>{}</dd></dl></div>"#,
        list(&d.steps),
        list(&d.cancels),
        list(&d.manual)
    )
}

/// « montée / replat / descente » of the ghost's summary.
pub fn slope_rows(classes: &[SlopeClass; 3]) -> String {
    ["Montée (≥ +5&#8239;%)", "Replat", "Descente (≤ −5&#8239;%)"]
        .iter()
        .zip(classes)
        .map(|(k, c)| {
            let (p, d) = if c.distance_m > 0.0 {
                (pace(c.pace_s_per_km()), km(c.distance_m))
            } else {
                ("—".to_string(), "—".to_string())
            };
            format!(r#"<div class="fg-slope"><span class="so-k">{k}</span><span>{p}</span><span class="so-sub">{d}</span></div>"#)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sortie::bilan::{KeyEvent, Nutrition, Totals, VsEstimate};

    fn bilan() -> StoredBilan {
        StoredBilan {
            version: 1,
            interrupted: false,
            name: Some("Boucle du Forau d'Aiguallut".into()),
            source: "itineraire".into(),
            start_unix_s: 1_796_983_200.0,
            real_played_s: 640.0,
            modes: vec![("Manuel".into(), 600), ("×20".into(), 9_000)],
            totals: Totals {
                total_s: 9_600,
                moving_s: 9_000,
                distance_m: 7_400.0,
                ascent_m: 390.0,
                descent_m: 390.0,
                hr_avg: Some(141.0),
                hr_max: Some(162.0),
                zone_s: [600, 0, 9_000, 0, 0, 0],
                pace_s_per_km: Some(1_216.0),
            },
            target_zone: 2,
            nutrition: Nutrition {
                glycogen_start_g: 540.0,
                glycogen_min_g: 300.0,
                glycogen_end_g: 310.0,
                eaten_g: 50.0,
                rate_g_h: 18.75,
                per_article: vec![("Gel".into(), 2, 50.0)],
                low_s: 0,
            },
            water: None,
            thermal: None,
            souffle_empties: 0,
            series: (0..10)
                .map(|k| {
                    [
                        k as f64 * 800.0,
                        k as f64 * 1_000.0,
                        2_000.0 + k as f64,
                        140.0,
                        0.9,
                    ]
                })
                .collect(),
            marks: vec![(3_000, "manger".into())],
            events: vec![KeyEvent {
                t_s: 3_000,
                key: "manger".into(),
                label: "Gel · 25 g".into(),
            }],
            estimate: Some(VsEstimate {
                estimated_s: 8_000.0,
                moving_s: 9_000.0,
                gap_pct: 12.5,
                causes: vec![],
            }),
            weather: Some("du jour".into()),
            partial: false,
            materiel: None,
            meteo: None,
            refuges: None,
            destination: None,
        }
    }

    #[test]
    fn bilan_screen_has_every_quantity_and_the_credit() {
        let html = bilan_markup(&bilan(), &[], Export::Ready, Axis::Distance);
        for s in [
            "Boucle du Forau d&#39;Aiguallut",
            "Terminée",
            "Temps total",
            "2:40:00",
            "En mouvement",
            "Distance",
            "7,4\u{202f}km",
            "D+ / D−",
            "Allure moyenne",
            "FC moyenne",
            "sous Z1",
            "Alimentation",
            "Événements clés",
            "Gel · 25 g",
            "Estimé 2:13:20",
            "+12,5",
            OPEN_METEO_CREDIT,
            "Exporter le fantôme (GPX)",
            "Supprimer ce bilan",
            "Fermer",
            "data-so=\"axis\"",
        ] {
            assert!(html.contains(s), "{s}");
        }
        assert!(!html.contains("disabled"));
        let gone = bilan_markup(&bilan(), &[], Export::Gone, Axis::Time);
        assert!(gone.contains(EXPORT_GONE) && gone.contains("disabled"));
        let mut b = bilan();
        b.weather = None;
        b.interrupted = true;
        let html = bilan_markup(&b, &[], Export::Ready, Axis::Distance);
        assert!(!html.contains("Open-Meteo") && html.contains("Interrompue"));
        assert!(dock_last(&b).contains("Dernière sortie (interrompue)"));
    }

    #[test]
    fn bar_badge_and_guard() {
        let m = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0];
        let v = BarView {
            phase: "en-cours",
            auto: true,
            multipliers: &m,
            mult_index: 4,
            total_s: 5_560,
            moving_s: 5_000,
            progress: Some(0.5),
            water: &[(0.3, true), (0.6, false)],
            scene: scene_time_text(1_796_983_200.0 + 9_720.0),
            gestion: Gestion::Auto,
            zone: 2,
            route_name: Some("Boucle"),
        };
        assert_eq!(badge(&v), "AUTOPLAY ×20");
        let html = bar_markup(&v);
        assert!(
            html.contains("AUTOPLAY ×20") && html.contains("1:32:40") && html.contains("is-unsure")
        );
        assert!(html.contains("Heure simulée 13:42"));
        assert!(html.contains("J / K : multiplicateur"));
        assert_eq!(
            badge(&BarView {
                auto: false,
                ..v.clone()
            }),
            "MANUEL"
        );
        assert_eq!(
            guard_text(5_560),
            "Sortie en cours — 1:32:40. Quitter termine la sortie."
        );
        assert!(
            guard_markup(5_560).contains("Continuer la sortie")
                && guard_markup(1).contains("Terminer et voir le bilan")
        );
        assert_eq!(far_text(420.0), "Itinéraire à 420\u{202f}m · rejoignez-le");
        let a = alert_markup(AlertKind::NonPotable { water: 3 }, 4_320);
        assert!(a.contains("Remplir") && a.contains("1:12:00"));
    }
}
