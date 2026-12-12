//! The ghost's mini-summary popover (568 × 492, dark glass, anchored to its
//! button, a dialog with a focus trap, focus on « Télécharger le GPX »):
//! header and « Simulation » badge, four figures, pace by slope class,
//! alerts and the four vigilance lines, Préparation (weather, start, zone),
//! the heart-rate switch (off at each opening) and the footer. From the
//! bilan (« Exporter le fantôme (GPX) ») the same window without the Allure,
//! Alertes and Préparation blocks.

use super::generate::Summary;
use crate::sortie::text::{comma, hms, km, pace};
use crate::sortie::ui::{esc, slope_rows, OPEN_METEO_CREDIT};

/// Alerts shown before « Voir les N alertes ».
pub const ALERTS_SHOWN: usize = 4;
pub const COMPUTING: &str = "Calcul du fantôme…";
pub const PREPARING: &str = "Préparation du parcours…";
pub const OUT_OF_WINDOW: &str = "Hors de la fenêtre de prévision";

/// Where the popover is in its life.
#[derive(Clone, Debug, PartialEq)]
pub enum PopState {
    /// Waiting for the network (DEM tiles, the US-30 forecast).
    Preparing,
    /// Computing for more than 300 ms.
    Computing,
    Ready,
    Error(String),
}

/// What the popover shows.
#[derive(Clone, Debug, PartialEq)]
pub struct PopoverView<'a> {
    pub route_name: &'a str,
    pub summary: Option<&'a Summary>,
    pub state: PopState,
    /// From the bilan: the played run.
    pub from_bilan: bool,
    /// `live` or a scenario key, and the menu `(key, label)`.
    pub weather: &'a str,
    pub weather_menu: &'a [(&'a str, &'a str)],
    /// « −3 °C · vent 25 km/h · nuageux » at the start (credit shown).
    pub weather_values: Option<String>,
    /// `datetime-local` value (Europe/Paris) and its bounds.
    pub start_local: String,
    pub bounds: Option<(String, String)>,
    pub out_of_window: bool,
    pub zone: u8,
    pub include_hr: bool,
    /// Trkpts and bytes of the file to download.
    pub points: usize,
    pub bytes: usize,
    pub all_alerts: bool,
}

/// « 14 401 points · 3,4 Mo ».
pub fn size_text(points: usize, bytes: usize) -> String {
    let p = points.to_string();
    let mut grouped = String::new();
    for (i, c) in p.chars().enumerate() {
        if i > 0 && (p.len() - i).is_multiple_of(3) {
            grouped.push('\u{202f}');
        }
        grouped.push(c);
    }
    format!(
        "{grouped} points · {}\u{a0}Mo",
        comma(bytes as f64 / (1024.0 * 1024.0), 1)
    )
}

fn fig(k: &str, v: String, sub: String) -> String {
    format!(
        r#"<div class="so-fig"><span class="so-k">{k}</span><span class="so-big">{v}</span><span class="so-sub">{sub}</span></div>"#
    )
}

pub fn popover_markup(v: &PopoverView<'_>) -> String {
    let head = format!(
        r#"<header class="fg-head"><div><p class="fg-title" id="fg-title">Fantôme · {name}</p><p class="so-sub">{sub}</p></div><span class="fg-badge">{badge}</span><button type="button" class="so-close" data-fg="close" aria-label="Fermer">×</button></header>"#,
        name = esc(v.route_name),
        badge = if v.from_bilan {
            "Sortie jouée"
        } else {
            "Simulation"
        },
        sub = match v.summary {
            Some(s) if v.from_bilan => format!("{} pas de 1&#8239;s · sortie jouée", s.steps),
            Some(s) => format!(
                "{} pas de 1&#8239;s · Sac : {} · gestion automatique",
                s.steps,
                esc(&s.sac)
            ),
            None => "Gestion : automatique (fantôme)".into(),
        }
    );
    let status = match &v.state {
        PopState::Preparing => format!(r#"<p class="fg-status" role="status">{PREPARING}</p>"#),
        PopState::Computing => format!(r#"<p class="fg-status" role="status">{COMPUTING}</p>"#),
        PopState::Error(e) => format!(
            r#"<p class="fg-status is-error" role="status">{}</p>"#,
            esc(e)
        ),
        PopState::Ready => String::new(),
    };
    let body = match v.summary {
        Some(s) => {
            let t = &s.totals;
            let figures = [
                fig(
                    "Temps total prévu",
                    hms(t.total_s),
                    format!("en mouvement {}", hms(t.moving_s)),
                ),
                fig(
                    "Allure moyenne",
                    pace(t.pace_s_per_km),
                    t.speed_kmh()
                        .map(|k| format!("{}&#8239;km/h", comma(k, 1)))
                        .unwrap_or_default(),
                ),
                fig(
                    "FC moyenne",
                    t.hr_avg.map_or("—".into(), |h| format!("{h:.0}&#8239;bpm")),
                    format!(
                        "max {} · zone cible Z{}",
                        t.hr_max.map_or("—".into(), |h| format!("{h:.0}")),
                        s.target_zone
                    ),
                ),
                fig(
                    "Distance",
                    km(t.distance_m),
                    format!(
                        "D+ {:.0}&#8239;m · D− {:.0}&#8239;m",
                        t.ascent_m, t.descent_m
                    ),
                ),
            ]
            .concat();
            let partial = s
                .partial
                .as_ref()
                .map(|p| format!(r#"<p class="fg-partial">{}</p>"#, esc(p)))
                .unwrap_or_default();
            if v.from_bilan {
                format!(r#"<div class="fg-figs">{figures}</div>{partial}"#)
            } else {
                let shown = if v.all_alerts {
                    s.alerts.len()
                } else {
                    ALERTS_SHOWN
                };
                let mut alerts: String = s
                    .alerts
                    .iter()
                    .take(shown)
                    .map(|(k, l)| format!(r#"<li class="fg-alert" data-k="{}"><span class="fg-tri" aria-hidden="true">▲</span>{}</li>"#, k.key(), esc(l)))
                    .collect();
                if s.alerts.len() > shown {
                    alerts.push_str(&format!(
                        r#"<li><button type="button" class="fg-more" data-fg="all-alerts">Voir les {} alertes</button></li>"#,
                        s.alerts.len()
                    ));
                }
                let vigil: String = s
                    .vigilance
                    .iter()
                    .chain(s.meteo.iter())
                    .map(|(st, text)| {
                        format!(
                            r#"<li class="fg-v" data-s="{}"><span class="fg-dot"></span>{}</li>"#,
                            st.key(),
                            esc(text)
                        )
                    })
                    .collect();
                // US-38: the products eaten, by name (never in the GPX).
                let apports = crate::fantome::generate::apports_line(&s.apports);
                let apports = if apports.is_empty() {
                    String::new()
                } else {
                    format!(r#"<p class="fg-apports">{}</p>"#, esc(&apports))
                };
                format!(
                    r#"<div class="fg-figs">{figures}</div>{partial}{apports}<section class="fg-sec"><h3>Allure selon la pente</h3><div class="fg-slopes">{}</div></section><section class="fg-sec"><h3>Alertes et vigilance</h3><ul class="fg-alerts">{alerts}{vigil}</ul></section>"#,
                    slope_rows(&s.classes)
                )
            }
        }
        None => String::new(),
    };
    let menu: String = v
        .weather_menu
        .iter()
        .map(|(k, l)| {
            format!(
                r#"<option value="{k}"{}>{}</option>"#,
                if *k == v.weather { " selected" } else { "" },
                esc(l)
            )
        })
        .collect();
    let zones: String = (1..=5u8)
        .map(|z| {
            format!(
                r#"<option value="{z}"{}>Z{z}</option>"#,
                if z == v.zone { " selected" } else { "" }
            )
        })
        .collect();
    let (min, max) = v
        .bounds
        .as_ref()
        .map(|(a, b)| (format!(r#" min="{a}""#), format!(r#" max="{b}""#)))
        .unwrap_or_default();
    let window = if v.out_of_window {
        format!(r#"<span class="fg-warn">{OUT_OF_WINDOW}</span>"#)
    } else {
        String::new()
    };
    let start = format!(
        r#"<label class="fg-field">Départ (Europe/Paris) <input type="datetime-local" data-fg="start" value="{}"{min}{max} step="60"></label>{window}"#,
        esc(&v.start_local)
    );
    let credit = if v.weather_values.is_some() {
        format!(r#"<p class="so-credit">{OPEN_METEO_CREDIT}</p>"#)
    } else {
        String::new()
    };
    let prep = if v.from_bilan {
        format!(r#"<section class="fg-sec fg-prep">{start}</section>"#)
    } else {
        format!(
            r#"<section class="fg-sec fg-prep"><h3>Préparation</h3><label class="fg-field">Météo <select data-fg="weather">{menu}</select></label><span class="so-sub">{vals}</span>{start}<label class="fg-field">Zone cible <select data-fg="zone">{zones}</select></label>{credit}</section>"#,
            vals = v.weather_values.as_deref().map(esc).unwrap_or_default(),
        )
    };
    let switch = format!(
        r#"<label class="fg-switch"><button type="button" role="switch" data-fg="hr" aria-checked="{on}" class="td-switch"><span class="td-knob"></span></button>Inclure la FC cible (extension GPX)</label>"#,
        on = v.include_hr
    );
    let ready = v.state == PopState::Ready && v.summary.is_some();
    let foot = format!(
        r#"<footer class="fg-foot"><p class="so-sub">Fichier marqué « [Fantôme Pyrénées 3D] » · type virtual_trail · {size}</p><p class="so-sub">Téléchargé sur cet ordinateur · rien n’est enregistré dans votre compte</p><div class="fg-btns"><button type="button" class="so-btn" data-fg="close">Annuler</button><button type="button" class="so-btn so-primary" data-fg="download"{dis}>Télécharger le GPX</button></div></footer>"#,
        size = if ready {
            size_text(v.points, v.bytes)
        } else {
            "—".into()
        },
        dis = if ready {
            ""
        } else {
            r#" aria-disabled="true""#
        },
    );
    format!(
        r#"<div class="fg-pop" role="dialog" aria-modal="true" aria-labelledby="fg-title">{head}{status}<div class="fg-body">{body}{prep}{switch}</div>{foot}</div>"#
    )
}

/// « Générer un fantôme (GPX) »: the third action of each Découvrir card,
/// after « Partir en Réaliste » (the US-27 markup, post-processed).
pub fn add_discover_ghosts(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 2_048);
    let needle = r#"<button type="button" class="dc-btn" data-action="realiste" data-route=""#;
    let mut rest = html;
    while let Some(at) = rest.find(needle) {
        let start = at + needle.len();
        let Some(q) = rest[start..].find('"') else {
            break;
        };
        let rank = &rest[start..start + q];
        let Some(close) = rest[start..].find("</button>") else {
            break;
        };
        let end = start + close + "</button>".len();
        out.push_str(&rest[..end]);
        out.push_str(&format!(
            r#"<button type="button" class="dc-btn dc-ghost" data-fantome="discover:{rank}" title="Simulation sans rendu, fichier GPX téléchargé">Générer un fantôme (GPX)</button>"#
        ));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The Sac's secondary button, left of « Partir en Réaliste »; disabled
/// with its tooltip when nothing is chosen. No key: reached by Tab.
pub fn add_sac_ghost(html: &str, enabled: bool) -> String {
    let go = r#"<button type="button" class="sac-btn sac-primary sac-go" data-sac="go">"#;
    let button = if enabled {
        r#"<button type="button" class="sac-btn sac-ghost" data-fantome="sac">Générer un fantôme (GPX)</button>"#.to_string()
    } else {
        format!(
            r#"<button type="button" class="sac-btn sac-ghost" data-fantome="sac" aria-disabled="true" disabled title="{0}">Générer un fantôme (GPX)</button>"#,
            crate::sortie::ui::NOTHING_CHOSEN
        )
    };
    html.replacen(go, &format!("{button}{go}"), 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fantome::generate::Status;
    use crate::sortie::bilan::{SlopeClass, Totals};
    use crate::sortie::sim::AlertKind;

    fn summary(alerts: usize) -> Summary {
        Summary {
            steps: 14_400,
            totals: Totals {
                total_s: 14_400,
                moving_s: 13_800,
                distance_m: 21_000.0,
                ascent_m: 1_200.0,
                descent_m: 1_200.0,
                hr_avg: Some(140.0),
                hr_max: Some(150.0),
                zone_s: [0; 6],
                pace_s_per_km: Some(657.0),
            },
            classes: [
                SlopeClass {
                    moving_s: 6_000,
                    distance_m: 6_000.0,
                },
                SlopeClass {
                    moving_s: 4_000,
                    distance_m: 9_000.0,
                },
                SlopeClass::default(),
            ],
            target_zone: 2,
            alerts: (0..alerts)
                .map(|k| (AlertKind::FlasksEmpty, format!("{k}:00 · Flasques vides")))
                .collect(),
            vigilance: [
                (Status::Ok, "a".into()),
                (Status::Alert, "b".into()),
                (Status::Acted, "c".into()),
                (Status::Ok, "d".into()),
            ],
            partial: None,
            unresolved: vec![],
            sac: "4 portions · 1,0 L · 2 couches".into(),
            meteo: None,
            apports: vec![],
        }
    }

    fn view<'a>(s: &'a Summary, menu: &'a [(&'a str, &'a str)]) -> PopoverView<'a> {
        PopoverView {
            route_name: "Boucle du Forau d'Aiguallut",
            summary: Some(s),
            state: PopState::Ready,
            from_bilan: false,
            weather: "live",
            weather_menu: menu,
            weather_values: Some("−3 °C".into()),
            start_local: "2026-12-11T09:30".into(),
            bounds: Some(("2026-12-11T00:00".into(), "2026-12-18T00:00".into())),
            out_of_window: false,
            zone: 2,
            include_hr: false,
            points: 14_401,
            bytes: 3_530_154,
            all_alerts: false,
        }
    }

    #[test]
    fn popover_blocks_switch_and_footer() {
        let s = summary(6);
        let menu = [("live", "Du jour"), ("beau-froid", "Beau froid")];
        let html = popover_markup(&view(&s, &menu));
        for x in [
            "Fantôme · Boucle du Forau d&#39;Aiguallut",
            "Simulation",
            "Temps total prévu",
            "Allure moyenne",
            "FC moyenne",
            "zone cible Z2",
            "Allure selon la pente",
            "Montée",
            "Voir les 6 alertes",
            "Préparation",
            OPEN_METEO_CREDIT,
            "Inclure la FC cible (extension GPX)",
            r#"aria-checked="false""#,
            "Fichier marqué « [Fantôme Pyrénées 3D] » · type virtual_trail",
            "14\u{202f}401 points · 3,4\u{a0}Mo",
            "rien n’est enregistré dans votre compte",
            "Télécharger le GPX",
            "Annuler",
        ] {
            assert!(html.contains(x), "{x}");
        }
        assert_eq!(html.matches("fg-alert\"").count(), ALERTS_SHOWN);
        // Descent with no distance: « — ».
        assert!(html.contains("—"));
        // From the bilan: no Allure / Alertes / Préparation blocks.
        let b = PopoverView {
            from_bilan: true,
            ..view(&s, &menu)
        };
        let html = popover_markup(&b);
        assert!(
            !html.contains("Allure selon la pente")
                && !html.contains("Préparation")
                && !html.contains("Alertes et vigilance")
        );
        assert!(html.contains("Départ (Europe/Paris)") && html.contains("Sortie jouée"));
        // Computing / waiting.
        let c = PopoverView {
            state: PopState::Computing,
            summary: None,
            ..view(&s, &menu)
        };
        assert!(popover_markup(&c).contains(COMPUTING));
        let p = PopoverView {
            state: PopState::Preparing,
            summary: None,
            out_of_window: true,
            ..view(&s, &menu)
        };
        let html = popover_markup(&p);
        assert!(
            html.contains(PREPARING)
                && html.contains(OUT_OF_WINDOW)
                && html.contains("aria-disabled")
        );
    }

    #[test]
    fn entry_points_on_the_card_and_in_the_sac() {
        let card = r#"<span class="dc-actions"><button type="button" class="dc-btn is-ghost" data-action="voir" data-route="3">Voir</button><button type="button" class="dc-btn" data-action="realiste" data-route="3">Partir en Réaliste</button></span>"#;
        let two = format!("{card}{}", card.replace("\"3\"", "\"4\""));
        let html = add_discover_ghosts(&two);
        assert_eq!(html.matches("Générer un fantôme (GPX)").count(), 2);
        assert!(
            html.contains(r#"data-fantome="discover:3""#)
                && html.contains(r#"data-fantome="discover:4""#)
        );
        let real = html.find("Partir en Réaliste").unwrap();
        let ghost = html.find("Générer un fantôme").unwrap();
        assert!(real < ghost, "third action, after « Partir en Réaliste »");
        let sac = r#"<div class="sac-go-box"><p class="sac-hint">x</p><button type="button" class="sac-btn sac-primary sac-go" data-sac="go">Partir en Réaliste</button></div>"#;
        let on = add_sac_ghost(sac, true);
        assert!(on.find("data-fantome=\"sac\"").unwrap() < on.find("Partir en Réaliste").unwrap());
        assert!(!on.contains("disabled"));
        let off = add_sac_ghost(sac, false);
        assert!(
            off.contains("disabled")
                && off.contains("Choisissez un itinéraire (Découvrir) ou une trace (T)")
        );
        // Running: no « Partir en Réaliste », no ghost button.
        assert_eq!(add_sac_ghost("<p>x</p>", true), "<p>x</p>");
    }
}
