//! Wording and markup of the Réaliste (US-26): the gauges of the dock
//! (MockJauges), the pause overlay, the bilan card and the comparison view,
//! in French typography (thin spaces, decimal comma). The viewer paints
//! these strings and routes clicks by `data-ra`.

use super::compare::Comparison;
use super::model::{GaitKind, Readout, Surface};
use super::session::Bilan;
use super::ui::readout_line;
use crate::trail_mode::hud::{format_alt, format_chrono, format_km};

/// Zone colours of the mock-up, Z1 … Z5.
pub const ZONE_COLORS: [&str; 5] = ["#5B8FD9", "#5FC28A", "#F0B44C", "#E9824C", "#D9534F"];
/// Zone names (training convention).
pub const ZONE_NAMES: [&str; 5] = ["Récupération", "Endurance", "Tempo", "Seuil", "VO2max"];
/// Accent of the run in the comparison.
pub const RUN_COLOR: &str = "#FF7A3D";
/// The bilan card stays this long, then lives in the dock.
pub const BILAN_CARD_S: f64 = 8.0;

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn zone_color(zone: u8) -> &'static str {
    match zone {
        1..=5 => ZONE_COLORS[usize::from(zone) - 1],
        _ => "#8592A3",
    }
}

/// « Z3 · Tempo », « sous Z1 ».
pub fn zone_label(zone: u8) -> String {
    match zone {
        1..=5 => format!("Z{zone} · {}", ZONE_NAMES[usize::from(zone) - 1]),
        _ => "sous Z1".to_string(),
    }
}

/// « 7:45 » (min/km), « — » standing.
pub fn pace_value(v: f64) -> String {
    if v.is_nan() || v <= 0.05 {
        return "—".to_string();
    }
    let s = (1_000.0 / v).round() as u64;
    if s >= 100 * 60 {
        return "—".to_string();
    }
    format!("{}:{:02}", s / 60, s % 60)
}

/// « 7:45 min/km » from s/km.
pub fn format_pace_s_per_km(p: Option<f64>) -> String {
    match p {
        Some(p) if p.is_finite() && p > 0.0 && p < 100.0 * 60.0 => {
            let s = p.round() as u64;
            format!("{}:{:02}\u{202f}min/km", s / 60, s % 60)
        }
        _ => "—".to_string(),
    }
}

/// Signed « +0:01:20 », « −0:00:40 ».
pub fn format_gap(seconds: f64) -> String {
    let sign = if seconds.round() > 0.0 {
        "+"
    } else if seconds.round() < 0.0 {
        "−"
    } else {
        ""
    };
    format!("{sign}{}", format_chrono(seconds.abs()))
}

/// What the gauges show this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Gauges {
    /// « 152 ».
    pub hr: String,
    pub hr_color: &'static str,
    /// « Zone · cible Z2 (J / K) ».
    pub zone_head: String,
    /// « Z3 · Tempo · dérive +3 % · relance ».
    pub zone_sub: String,
    pub target: u8,
    /// Zone asked after the relance.
    pub asked: u8,
    /// Zone of the displayed HR.
    pub actual: u8,
    pub boost: bool,
    /// Glycogen, 0 … 1.
    pub energy: f64,
    /// « 82 % ».
    pub energy_text: String,
    /// « Réserves basses » or empty.
    pub energy_note: String,
    /// « Allure · course ».
    pub pace_head: String,
    /// « 7:45 ».
    pub pace: String,
    /// Souffle 0 … 1, `None` when full (hidden).
    pub souffle: Option<f64>,
}

/// The gauges of a frame. `target` the zone chosen with J / K, `asked`
/// after the relance.
pub fn gauges(r: &Readout, target: u8, asked: u8, boost: bool, paused: bool) -> Gauges {
    let mut sub = vec![zone_label(r.zone)];
    if r.drift > 0.005 {
        sub.push(format!("dérive +{:.0}\u{202f}%", (r.drift * 100.0).round()));
    }
    if boost {
        sub.push(format!("relance Z{asked}"));
    }
    match r.limit {
        Some(super::model::Limit::Souffle) => sub.push("souffle vide : seuil".to_string()),
        Some(super::model::Limit::LowReserve) => sub.push("réserves basses".to_string()),
        Some(super::model::Limit::Dehydration) => sub.push("déshydratation".to_string()),
        None => {}
    }
    let gait = if paused {
        "pause"
    } else if r.speed_mps <= 0.05 {
        "arrêt"
    } else {
        match r.gait {
            GaitKind::Walk => "marche",
            GaitKind::Run => "course",
        }
    };
    Gauges {
        hr: format!("{:.0}", r.hr),
        hr_color: zone_color(r.zone),
        zone_head: format!("Zone · cible Z{target} (J\u{a0}/\u{a0}K)"),
        zone_sub: sub.join(" · "),
        target,
        asked,
        actual: r.zone,
        boost,
        energy: r.glycogen_frac.clamp(0.0, 1.0),
        energy_text: format!("{:.0}\u{202f}%", (r.glycogen_frac * 100.0).round()),
        energy_note: if r.refuel_needed {
            "Réserves basses".to_string()
        } else {
            String::new()
        },
        pace_head: format!("Allure · {gait}"),
        pace: pace_value(r.speed_mps),
        souffle: (r.souffle < 0.999).then_some(r.souffle.clamp(0.0, 1.0)),
    }
}

/// Secondary line: « 2 450 m · pente +14 % · VO2 dispo −15 % (altitude) ·
/// T3 · × 1,10 · éboulis » and the US-25 notes, then « 0:12:30 · 1,2 km ·
/// D+ 120 m ». (US-28 / US-29: energy intake and water would join here.)
#[allow(clippy::too_many_arguments)]
pub fn secondary_line(
    r: &Readout,
    altitude_m: f64,
    slope: f64,
    grade: Option<&str>,
    surface: Surface,
    total_s: f64,
    distance_m: f64,
    ascent_m: f64,
) -> String {
    format!(
        "{} · {} · {} · D+\u{a0}{}",
        readout_line(r, altitude_m, slope, grade, surface),
        format_chrono(total_s),
        format_km(distance_m),
        format_alt(ascent_m)
    )
}

/// Pause overlay.
pub fn pause_markup() -> String {
    r#"<div class="rp-card" role="dialog" aria-label="Pause"><p class="rp-title">Pause</p><p class="rp-sub">Espace pour reprendre</p><p class="rp-note">Temps physiologique figé</p><button type="button" class="rp-btn" data-ra="end">Terminer la sortie</button></div>"#.to_string()
}

/// A track the run matches: `(id, name, colour)`.
pub struct Candidate<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub color: &'a str,
}

/// Bilan card. `title` « Sortie terminée » or « Dernière sortie ».
pub fn bilan_markup(b: &Bilan, title: &str, candidates: &[Candidate<'_>]) -> String {
    let mut duration = format_chrono(b.moving_s);
    if b.total_s - b.moving_s >= 1.0 {
        duration.push_str(&format!(
            r#" <span class="rb-dim">en mouvement · {} au total</span>"#,
            format_chrono(b.total_s)
        ));
    }
    let row = |k: &str, v: String| format!(r#"<dt>{k}</dt><dd>{v}</dd>"#);
    let mut rows = String::new();
    rows.push_str(&row("Durée", duration));
    rows.push_str(&row("Distance", format_km(b.distance_m)));
    rows.push_str(&row(
        "D+ · D−",
        format!("{} · {}", format_alt(b.ascent_m), format_alt(b.descent_m)),
    ));
    rows.push_str(&row(
        "Allure moyenne",
        format_pace_s_per_km(b.avg_pace_s_per_km),
    ));
    rows.push_str(&row(
        "Glycogène",
        format!(
            "{:.0} → {:.0}\u{202f}g · −{:.0}\u{202f}g",
            b.glycogen_start_g, b.glycogen_end_g, b.glycogen_used_g
        ),
    ));
    // US-28: « Glucides pris » (when food was packed or eaten).
    if let Some(g) = b.carb_intake_g {
        rows.push_str(&row("Glucides pris", super::sac_ui::bilan_carbs(g)));
    }
    // US-29: « Eau bue » and the hydration (always with the hydration
    // model, i.e. in the app's Réaliste; none in a bilan without it).
    if let Some(h) = &b.hydration {
        for (k, v) in super::hydratation_ui::bilan_rows(h) {
            rows.push_str(&row(k, v));
        }
    }
    // US-31: time in Froid / Confort / Chaud and the layer changes (with
    // clothing and weather only).
    if let Some(t) = &b.thermal {
        for (k, v) in super::thermique_ui::bilan_rows(t) {
            rows.push_str(&row(k, v));
        }
    }
    let total = b.moving_s.max(1e-9);
    let mut zones = String::new();
    let first = if b.zone_s[0] > 0.5 { 0 } else { 1 };
    for z in first..=5u8 {
        let s = b.zone_s[usize::from(z)];
        let label = if z == 0 {
            "&lt;Z1".to_string()
        } else {
            format!("Z{z}")
        };
        zones.push_str(&format!(
            r#"<div class="rb-zone"><span class="rb-zk">{label}</span><span class="rb-bar"><span style="width:{:.1}%;background:{}"></span></span><span class="rb-zv">{}</span></div>"#,
            s / total * 100.0,
            zone_color(z),
            format_chrono(s)
        ));
    }
    let compare = if candidates.is_empty() {
        r#"<p class="rb-note">Aucune trace affichée ne suit ce parcours (départ, arrivée et 80 % du tracé).</p>"#.to_string()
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
    format!(
        r#"<div class="rb-card" role="dialog" aria-label="{t}"><div class="rb-head"><p class="rb-title">{t}</p><button type="button" class="rb-close" data-ra="close" aria-label="Fermer">×</button></div><dl class="rb-list">{rows}</dl><p class="rb-k">Temps par zone</p><div class="rb-zones">{zones}</div><div class="rb-compare">{compare}</div></div>"#,
        t = esc(title)
    )
}

/// Polyline points of `values` over `[0, 400] × [4, 70]`, `y` growing with
/// the value when `up`; gaps (`None`) split the line.
fn chart_paths(s: &[f64], values: &[Option<f64>], lo: f64, hi: f64, up: bool) -> String {
    let span_s = s.last().copied().unwrap_or(1.0).max(1e-9);
    let span = (hi - lo).max(1e-9);
    let mut path = String::new();
    let mut pen = false;
    for (x, v) in s.iter().zip(values) {
        match v {
            Some(v) => {
                let u = ((v - lo) / span).clamp(0.0, 1.0);
                let y = if up { 70.0 - u * 66.0 } else { 4.0 + u * 66.0 };
                path.push_str(&format!(
                    "{}{:.1},{:.1} ",
                    if pen { "L" } else { "M" },
                    x / span_s * 400.0,
                    y
                ));
                pen = true;
            }
            None => pen = false,
        }
    }
    path.trim_end().to_string()
}

fn range(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    values.fold(None, |acc, v| match acc {
        None => Some((v, v)),
        Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
    })
}

/// Comparison view: altitude and pace profiles superimposed, time gap, D+
/// and average pace of each. No score, no ranking.
pub fn compare_markup(c: &Comparison, name: &str, color: &str) -> String {
    let s: Vec<f64> = c.profile.iter().map(|p| p.s).collect();
    let run_h: Vec<Option<f64>> = c.profile.iter().map(|p| Some(p.run_h)).collect();
    let track_h: Vec<Option<f64>> = c.profile.iter().map(|p| Some(p.track_h)).collect();
    let (hlo, hhi) = range(run_h.iter().chain(&track_h).flatten().copied()).unwrap_or((0.0, 1.0));
    let pad = ((hhi - hlo) * 0.1).max(5.0);
    let (hlo, hhi) = (hlo - pad, hhi + pad);
    let altitude = format!(
        r#"<svg class="rc-chart" viewBox="0 0 400 74" preserveAspectRatio="none" aria-hidden="true"><path d="{}" fill="none" stroke="{}" stroke-width="3.5" stroke-opacity="0.75"/><path d="{}" fill="none" stroke="{}" stroke-width="1.6" stroke-dasharray="5 3"/></svg>"#,
        chart_paths(&s, &track_h, hlo, hhi, true),
        esc(color),
        chart_paths(&s, &run_h, hlo, hhi, true),
        RUN_COLOR
    );
    let pace_cap = 30.0 * 60.0;
    let cap = |v: Option<f64>| v.filter(|p| *p < pace_cap);
    let run_p: Vec<Option<f64>> = c.profile.iter().map(|p| cap(p.run_pace)).collect();
    let track_p: Vec<Option<f64>> = c.profile.iter().map(|p| cap(p.track_pace)).collect();
    let pace = match range(run_p.iter().chain(&track_p).flatten().copied()) {
        Some((lo, hi)) => {
            let pad = ((hi - lo) * 0.1).max(15.0);
            let (lo, hi) = (lo - pad, hi + pad);
            format!(
                r#"<p class="rc-k">Allure (min/km, plus rapide en haut) · {} → {}</p><svg class="rc-chart" viewBox="0 0 400 74" preserveAspectRatio="none" aria-hidden="true"><path d="{}" fill="none" stroke="{}" stroke-width="3.5" stroke-opacity="0.75"/><path d="{}" fill="none" stroke="{}" stroke-width="1.6" stroke-dasharray="5 3"/></svg>"#,
                format_pace_s_per_km(Some(lo.max(0.0))),
                format_pace_s_per_km(Some(hi)),
                chart_paths(&s, &track_p, lo, hi, false),
                esc(color),
                chart_paths(&s, &run_p, lo, hi, false),
                RUN_COLOR
            )
        }
        None => String::new(),
    };
    let gap = match c.gap_s {
        Some(g) if g.round() > 0.0 => format!("{} (sortie plus lente)", format_gap(g)),
        Some(g) if g.round() < 0.0 => format!("{} (sortie plus rapide)", format_gap(g)),
        Some(_) => "0:00:00".to_string(),
        None => "—".to_string(),
    };
    let track_time = c.track_time_s.map_or("—".to_string(), format_chrono);
    let mut notes = Vec::new();
    if !c.timed {
        notes.push("Trace sans horodatage : profil d’altitude seulement.".to_string());
    }
    if c.reversed {
        notes.push("Trace parcourue dans l’autre sens.".to_string());
    }
    notes.push(
        "Sortie : temps de mouvement · trace : temps écoulé (arrêts compris). Pas de score ni de classement."
            .to_string(),
    );
    let notes: String = notes
        .iter()
        .map(|n| format!(r#"<p class="rc-note">{n}</p>"#))
        .collect();
    format!(
        r#"<div class="rc-card" role="dialog" aria-label="Comparaison"><div class="rb-head"><p class="rb-title">Comparer à « {name} »</p><button type="button" class="rb-close" data-ra="close-compare" aria-label="Fermer">×</button></div><p class="rc-legend"><span class="rc-sw" style="background:{run}"></span>Sortie (modèle) <span class="rc-sw" style="background:{col}"></span>Trace réelle · section commune {common}</p><p class="rc-k">Altitude · {lo} → {hi}</p>{altitude}{pace}<table class="rc-stats"><thead><tr><th></th><th>Sortie</th><th>Trace</th></tr></thead><tbody><tr><th>Temps</th><td>{rt}</td><td>{tt}</td></tr><tr><th>Écart</th><td colspan="2">{gap}</td></tr><tr><th>D+</th><td>{rd}</td><td>{td}</td></tr><tr><th>Allure moyenne</th><td>{rp}</td><td>{tp}</td></tr></tbody></table>{notes}<button type="button" class="rb-btn" data-ra="back">Retour au bilan</button></div>"#,
        name = esc(name),
        run = RUN_COLOR,
        col = esc(color),
        common = format_km(c.run_m),
        lo = format_alt(hlo + pad),
        hi = format_alt(hhi - pad),
        rt = format_chrono(c.run_time_s),
        tt = track_time,
        rd = format_alt(c.run_ascent_m),
        td = format_alt(c.track_ascent_m),
        rp = format_pace_s_per_km(c.run_pace_s_per_km),
        tp = format_pace_s_per_km(c.track_pace_s_per_km),
    )
}

#[cfg(test)]
mod tests {
    use super::super::compare::{compare, RefTrack};
    use super::super::model::{tests::athlete, Conditions, Engine, Modifiers};
    use super::super::session::{Crumb, Realiste, StepInput};
    use super::*;

    fn readout() -> Readout {
        let e = Engine::new(athlete());
        let at = Conditions {
            slope: 0.0,
            altitude_m: 0.0,
            m_tech: 1.0,
            moving: true,
        };
        e.instant(&e.start(), e.reference_effort(), at, &Modifiers::default())
    }

    #[test]
    fn formats() {
        assert_eq!(pace_value(1_000.0 / 465.0), "7:45");
        assert_eq!(pace_value(0.0), "—");
        assert_eq!(format_pace_s_per_km(Some(465.0)), "7:45\u{202f}min/km");
        assert_eq!(format_pace_s_per_km(None), "—");
        assert_eq!(format_gap(-40.0), "−0:00:40");
        assert_eq!(format_gap(80.0), "+0:01:20");
        assert_eq!(format_gap(0.2), "0:00:00");
        assert_eq!(zone_label(3), "Z3 · Tempo");
        assert_eq!(zone_label(0), "sous Z1");
        assert_eq!(zone_color(3), "#F0B44C");
    }

    #[test]
    fn gauges_of_the_reference_effort() {
        let r = readout();
        let g = gauges(&r, 2, 2, false, false);
        assert_eq!(g.actual, 2);
        assert_eq!(g.hr, "141");
        assert_eq!(g.hr_color, "#5FC28A");
        assert_eq!(g.zone_head, "Zone · cible Z2 (J\u{a0}/\u{a0}K)");
        assert_eq!(g.zone_sub, "Z2 · Endurance");
        assert_eq!(g.energy_text, "100\u{202f}%");
        assert_eq!(g.pace_head, "Allure · course");
        assert!(g.souffle.is_none(), "full Souffle hidden");
        let mut low = r;
        low.souffle = 0.4;
        low.drift = 0.03;
        let g = gauges(&low, 3, 4, true, true);
        assert_eq!(g.souffle, Some(0.4));
        assert_eq!(
            g.zone_sub,
            "Z2 · Endurance · dérive +3\u{202f}% · relance Z4"
        );
        assert_eq!(g.pace_head, "Allure · pause");
    }

    /// US-29: the water rows with the hydration model, none without it;
    /// the dehydration limit in the zone line.
    #[test]
    fn bilan_water_rows_and_dehydration_limit() {
        let mut b = Realiste::new(Engine::new(athlete()));
        for _ in 0..30 {
            b.step(StepInput {
                at: Conditions {
                    slope: 0.0,
                    altitude_m: 0.0,
                    m_tech: 1.0,
                    moving: true,
                },
                boost: false,
                pos: [0.0, 0.0, 0.0],
                moved_m: 2.0,
                dt: 1.0,
            });
        }
        let mut bilan = b.finish().unwrap();
        assert!(!bilan_markup(&bilan, "x", &[]).contains("Eau bue"));
        bilan.water_l = Some(0.8);
        bilan.hydration = Some(super::super::hydratation::HydrationBilan {
            drunk_l: 0.8,
            lost_l: 1.4,
            end_deficit: 0.012,
            max_deficit: 0.015,
            refills: 1,
            beyond_s: 0.0,
        });
        let html = bilan_markup(&bilan, "x", &[]);
        assert!(html.contains("<dt>Eau bue</dt><dd>0,8\u{202f}L</dd>"));
        assert!(html.contains("perte sudorale estimée 1,4\u{202f}L · −1,2\u{202f}% (au plus bas −1,5\u{202f}%) · remplissages\u{a0}: 1"));
        let mut r = readout();
        r.limit = Some(super::super::model::Limit::Dehydration);
        assert!(gauges(&r, 2, 2, false, false)
            .zone_sub
            .ends_with("déshydratation"));
    }

    #[test]
    fn bilan_and_compare_markup() {
        let mut r = Realiste::new(Engine::new(athlete()));
        for k in 0..200 {
            r.step(StepInput {
                at: Conditions {
                    slope: 0.0,
                    altitude_m: 0.0,
                    m_tech: 1.0,
                    moving: true,
                },
                boost: false,
                pos: [k as f64 * 2.0, 0.0, 1_000.0 + k as f64 * 0.2],
                moved_m: 2.0,
                dt: 1.0,
            });
        }
        let b = r.finish().unwrap();
        let html = bilan_markup(
            &b,
            "Sortie terminée",
            &[Candidate {
                id: "t1",
                name: "Aneto <normale>",
                color: "#F0509B",
            }],
        );
        assert!(html.contains("Sortie terminée"));
        assert!(html.contains("Comparer à cette trace"));
        assert!(html.contains(r#"data-id="t1""#));
        assert!(html.contains("Aneto &lt;normale&gt;"));
        assert!(html.contains("Temps par zone"));
        assert!(html.contains("Z5"));
        assert!(html.contains("Glycogène"));
        assert!(!html.contains("Glucides pris"), "nothing packed");
        let mut fed = b.clone();
        fed.carb_intake_g = Some(75.0);
        assert!(bilan_markup(&fed, "Sortie terminée", &[])
            .contains("<dt>Glucides pris</dt><dd>75\u{202f}g</dd>"));
        let none = bilan_markup(&b, "Dernière sortie", &[]);
        assert!(none.contains("Aucune trace affichée"));
        let pts: Vec<[f64; 3]> = (0..=60)
            .map(|k| [k as f64 * 10.0, 0.0, 1_000.0 + k as f64])
            .collect();
        let crumbs: &[Crumb] = &b.crumbs;
        let untimed = RefTrack::from_points(&pts, None);
        let c = compare(crumbs, &untimed).expect("match");
        let html = compare_markup(&c, "Aneto", "#F0509B");
        assert!(html.contains("Trace sans horodatage"));
        assert!(html.contains("Pas de score"));
        let times: Vec<f64> = (0..=60).map(|k| k as f64 * 6.0).collect();
        let timed = RefTrack::from_points(&pts, Some(&times));
        let c = compare(crumbs, &timed).expect("match");
        let html = compare_markup(&c, "Aneto", "#F0509B");
        assert!(html.contains("Écart"));
        assert!(html.contains("sortie plus"));
        assert!(html.contains("Allure (min/km"));
        assert!(!html.contains("score :"));
    }
}
