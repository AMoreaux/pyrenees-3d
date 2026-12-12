//! French texts of the weather: the Réaliste pill (MockJauges: « 2 °C ·
//! ressenti −4 °C · vent 25 km/h O » over « Open-Meteo.com (CC BY 4.0) »),
//! its grip and heat notes, and the lines of the « Météo » block in
//! Habillage. Thin no-break spaces before units, « − » for minus.

use super::cache::{Choice, Source};
use super::conditions::Conditions;
use super::scenario::ScenarioId;
use crate::format_metres;

/// Mandatory attribution (CC BY 4.0), wherever a weather value shows.
pub const CREDIT_TEXT: &str = "Données météo : Open-Meteo.com (CC BY 4.0)";
/// The short form under the pill (mock-up).
pub const CREDIT_SHORT: &str = "Open-Meteo.com (CC BY 4.0)";
pub const CREDIT_URL: &str = "https://open-meteo.com/";
pub const NOTE_WET: &str = "Sol mouillé : adhérence réduite";
pub const NOTE_SNOW: &str = "Neige fraîche : adhérence réduite";
pub const FALLBACK_MESSAGE: &str = "Météo indisponible : scénario Beau froid";

/// « −4 °C », « 0 °C », « 21 °C » (whole degrees).
pub fn format_temp(t: f64) -> String {
    let r = t.round();
    if r < 0.0 {
        format!("−{:.0}\u{202f}°C", -r)
    } else {
        format!("{:.0}\u{202f}°C", r.abs())
    }
}

/// « vent 25 km/h O », « vent calme » under 1 km/h.
pub fn format_wind(kmh: f64, from_deg: f64) -> String {
    if kmh < 1.0 {
        return "vent calme".into();
    }
    format!(
        "vent {:.0}\u{202f}km/h {}",
        kmh.round(),
        super::atmo::compass_fr(from_deg)
    )
}

/// The pill's first line.
pub fn pill_line(c: &Conditions) -> String {
    let mut parts = vec![format_temp(c.t_c)];
    if let Some(w) = c.wind_chill_c {
        parts.push(format!("ressenti {}", format_temp(w)));
    }
    parts.push(format_wind(c.wind_kmh(), c.wind_dir_deg));
    parts.join(" · ")
}

/// « × 1,6 »
fn format_factor(x: f64) -> String {
    format!("×\u{202f}{:.1}", x).replace('.', ",")
}

/// Discreet notes under the pill: degraded grip, heat drift.
pub fn notes(c: &Conditions) -> Vec<String> {
    let mut out = Vec::new();
    if c.fresh_snow {
        out.push(NOTE_SNOW.to_string());
    } else if c.wet {
        out.push(NOTE_WET.to_string());
    }
    if c.drift_scale > 1.0 {
        out.push(format!(
            "Chaleur : dérive cardiaque accrue ({})",
            format_factor(c.drift_scale)
        ));
    }
    out
}

/// « à l'instant », « il y a 12 min », « il y a 1 h 05 », « il y a 2 j ».
pub fn format_age(age_s: f64) -> String {
    let m = (age_s / 60.0).floor() as i64;
    match m {
        i64::MIN..=0 => "à l’instant".into(),
        1..=59 => format!("il y a {m}\u{202f}min"),
        60..=1_439 if m % 60 == 0 => format!("il y a {}\u{202f}h", m / 60),
        60..=1_439 => format!("il y a {}\u{202f}h\u{202f}{:02}", m / 60, m % 60),
        _ => format!("il y a {}\u{202f}j", m / 1_440),
    }
}

/// Where the values come from, for the Habillage block (and the pill's
/// tooltip): fresh, old cache (marked with its age), scenario, fallback.
pub fn source_line(source: Source) -> String {
    match source {
        Source::Live { age_s, .. } => format!("Du jour · mis à jour {}", format_age(age_s)),
        Source::Cached {
            age_s, other_cell, ..
        } => {
            let place = if other_cell {
                " d’une cellule voisine"
            } else {
                ""
            };
            format!("Dernières données{place}, {}", format_age(age_s))
        }
        Source::Scenario(id) => {
            let s = id.scenario();
            format!("Scénario : journée réelle du {} (archives)", s.when)
        }
        Source::Fallback => FALLBACK_MESSAGE.into(),
    }
}

/// The value line of the Habillage block: « −5 °C à 2 300 m · Ciel clair ·
/// vent 8 km/h S ».
pub fn summary_line(c: &Conditions) -> String {
    format!(
        "{} à {} · {} · {}",
        format_temp(c.t_c),
        format_metres(c.altitude_m.round()),
        c.label(),
        format_wind(c.wind_kmh(), c.wind_dir_deg)
    )
}

/// Label of a choice in the selector's value slot.
pub fn choice_label(choice: Choice) -> &'static str {
    match choice {
        Choice::Live => "Du jour",
        Choice::Scenario(id) => id.scenario().label,
    }
}

/// The selector's options, in order: (`data-meteo` key, label, title).
pub fn selector_options() -> Vec<(&'static str, &'static str, String)> {
    let mut out = vec![(
        "live",
        "Du jour",
        "Météo du jour à l’emplacement de la vue (Open-Meteo)".to_string(),
    )];
    for id in ScenarioId::ALL {
        let s = id.scenario();
        out.push((
            id.key(),
            s.label,
            format!("Scénario tiré d’une journée réelle : {}", s.when),
        ));
    }
    out
}

/// US-35: every scenario with its source day, for the Habillage selector
/// (US-30's five, then the four dynamic ones) and the ghost's menu:
/// (`data-meteo` key, label, title).
pub fn selector_options_all() -> Vec<(&'static str, String, String)> {
    let mut out = vec![(
        "live",
        "Du jour".to_string(),
        "Météo du jour à l’emplacement de la vue (Open-Meteo), évolution horaire en sortie"
            .to_string(),
    )];
    for id in ScenarioId::EVERY {
        let s = id.scenario();
        if id.dynamic() {
            out.push((
                id.key(),
                format!("{} · {}", s.label, id.day_fr()),
                format!(
                    "Scénario dynamique tiré d’une journée réelle : {} (série horaire de 48 h)",
                    id.day_fr()
                ),
            ));
        } else {
            out.push((
                id.key(),
                s.label.to_string(),
                format!("Scénario tiré d’une journée réelle : {}", s.when),
            ));
        }
    }
    out
}

/// « Pluie puis regel · 23 oct. 2025 »: a scenario and its source day (the
/// ghost's menu, the Sac's chips).
pub fn scenario_with_day(id: ScenarioId) -> String {
    format!("{} · {}", id.scenario().label, id.day_fr())
}

/// US-35: the pill's line with the 60 min trend: « 2 °C ↘ · ressenti
/// −3 °C · vent 25 km/h O ↗ · neige dans 40 min ». Arrows only when the
/// trend thresholds are met.
pub fn trend_line(c: &Conditions, tr: &super::series::Trend) -> String {
    use super::series::PrecipChange;
    let mut t = format_temp(c.t_c);
    if let Some(a) = tr.temp {
        t.push(' ');
        t.push_str(a.glyph());
    }
    let mut parts = vec![t];
    if let Some(w) = c.wind_chill_c {
        parts.push(format!("ressenti {}", format_temp(w)));
    }
    let mut wind = format_wind(c.wind_kmh(), c.wind_dir_deg);
    if tr.wind_up {
        wind.push_str(" ↗");
    }
    parts.push(wind);
    match tr.precip {
        Some(PrecipChange::Rain { in_min }) => {
            parts.push(format!("pluie dans {in_min}\u{202f}min"))
        }
        Some(PrecipChange::Snow { in_min }) => {
            parts.push(format!("neige dans {in_min}\u{202f}min"))
        }
        Some(PrecipChange::Stops { in_min }) => {
            parts.push(format!("fin des précipitations dans {in_min}\u{202f}min"))
        }
        None => {}
    }
    parts.join(" · ")
}

/// US-35: the pill during a run with an hourly series: the trend line, the
/// notes, « Orage annoncé dans 30 min », the single « Au-delà de la
/// prévision · conditions de 21 h maintenues », the credit.
pub fn pill_markup_run(
    c: &Conditions,
    tr: &super::series::Trend,
    storm: Option<&str>,
    beyond: Option<&str>,
) -> String {
    let mut html = format!("<span class=\"mp-line\">{}</span>", trend_line(c, tr));
    for n in notes(c) {
        html.push_str(&format!("<span class=\"mp-note\">{n}</span>"));
    }
    if let Some(s) = storm {
        html.push_str(&format!("<span class=\"mp-note mp-storm\">{s}</span>"));
    }
    if let Some(b) = beyond {
        html.push_str(&format!("<span class=\"mp-note mp-beyond\">{b}</span>"));
    }
    html.push_str(&format!(
        "<a class=\"mp-credit\" href=\"{CREDIT_URL}\" target=\"_blank\" rel=\"noopener\">{CREDIT_SHORT}</a>"
    ));
    html
}

/// The Réaliste pill: values, notes, credit (escaped: only fixed texts and
/// numbers go in).
pub fn pill_markup(c: &Conditions, source: Source) -> String {
    let mut html = format!("<span class=\"mp-line\">{}</span>", pill_line(c));
    for n in notes(c) {
        html.push_str(&format!("<span class=\"mp-note\">{n}</span>"));
    }
    if matches!(source, Source::Cached { .. } | Source::Fallback) {
        html.push_str(&format!(
            "<span class=\"mp-note mp-stale\">{}</span>",
            source_line(source)
        ));
    }
    html.push_str(&format!(
        "<a class=\"mp-credit\" href=\"{CREDIT_URL}\" target=\"_blank\" rel=\"noopener\">{CREDIT_SHORT}</a>"
    ));
    html
}

#[cfg(test)]
mod tests {
    use super::super::conditions::conditions_at;
    use super::super::conditions::tests::{at, mp};
    use super::*;

    #[test]
    fn french_temperatures_and_wind() {
        assert_eq!(format_temp(2.0), "2\u{202f}°C");
        assert_eq!(format_temp(-3.6), "−4\u{202f}°C");
        assert_eq!(format_temp(-0.4), "0\u{202f}°C");
        assert_eq!(format_temp(21.5), "22\u{202f}°C");
        assert_eq!(format_wind(25.0, 270.0), "vent 25\u{202f}km/h O");
        assert_eq!(format_wind(0.4, 90.0), "vent calme");
        assert_eq!(format_age(20.0), "à l’instant");
        assert_eq!(format_age(12.0 * 60.0 + 5.0), "il y a 12\u{202f}min");
        assert_eq!(format_age(65.0 * 60.0), "il y a 1\u{202f}h\u{202f}05");
        assert_eq!(format_age(120.0 * 60.0), "il y a 2\u{202f}h");
        assert_eq!(format_age(50.0 * 3_600.0), "il y a 2\u{202f}j");
    }

    /// Mock-up: « 2 °C · ressenti −4 °C · vent 25 km/h O ».
    #[test]
    fn pill_line_like_the_mock_up() {
        let mut v = ScenarioId::VentFort.scenario().values;
        v.t_c = 2.0;
        v.elevation_m = 3_000.0;
        v.wind_kmh = 25.0;
        v.wind_dir_deg = 270.0;
        let c = conditions_at(mp(), &v, Source::Fallback, 3_000.0);
        assert_eq!(
            pill_line(&c),
            "2\u{202f}°C · ressenti −3\u{202f}°C · vent 25\u{202f}km/h O"
        );
        // No ressenti in the heat.
        let hot = at(ScenarioId::Chaud, 2_000.0);
        assert_eq!(pill_line(&hot), "26\u{202f}°C · vent 5\u{202f}km/h NE");
    }

    #[test]
    fn notes_for_grip_and_heat() {
        assert_eq!(notes(&at(ScenarioId::Pluie, 2_000.0)), vec![NOTE_WET]);
        assert_eq!(notes(&at(ScenarioId::Neige, 2_500.0)), vec![NOTE_SNOW]);
        assert!(notes(&at(ScenarioId::BeauFroid, 2_000.0)).is_empty());
        let hot = notes(&at(ScenarioId::Chaud, 2_000.0));
        assert_eq!(
            hot,
            vec!["Chaleur : dérive cardiaque accrue (×\u{202f}1,6)"]
        );
    }

    #[test]
    fn credit_everywhere_a_value_shows() {
        let c = at(ScenarioId::Pluie, 2_000.0);
        for source in [
            Source::Live {
                fetched_at_ms: 0.0,
                age_s: 10.0,
            },
            Source::Scenario(ScenarioId::Pluie),
            Source::Fallback,
        ] {
            let html = pill_markup(&c, source);
            assert!(html.contains(CREDIT_SHORT) && html.contains(CREDIT_URL));
            assert!(html.contains(NOTE_WET));
        }
        assert!(pill_markup(&c, Source::Fallback).contains(FALLBACK_MESSAGE));
        assert_eq!(CREDIT_TEXT, "Données météo : Open-Meteo.com (CC BY 4.0)");
    }

    #[test]
    fn source_and_summary_lines() {
        assert_eq!(
            source_line(Source::Live {
                fetched_at_ms: 0.0,
                age_s: 600.0
            }),
            "Du jour · mis à jour il y a 10\u{202f}min"
        );
        assert_eq!(
            source_line(Source::Cached {
                fetched_at_ms: 0.0,
                age_s: 7_200.0,
                other_cell: false
            }),
            "Dernières données, il y a 2\u{202f}h"
        );
        assert!(source_line(Source::Scenario(ScenarioId::Pluie)).contains("25 août 2022, 15 h"));
        assert_eq!(source_line(Source::Fallback), FALLBACK_MESSAGE);
        let c = at(ScenarioId::BeauFroid, 2_300.0);
        assert_eq!(
            summary_line(&c),
            "−3\u{202f}°C à 2\u{202f}300\u{202f}m · Ciel clair · vent 8\u{202f}km/h S"
        );
        let opts = selector_options();
        // The selector of `index.html` (static markup) matches the table.
        let html = include_str!("../../../pyren3d-viewer/index.html");
        for (key, label, title) in &opts {
            let button = format!("data-meteo=\"{key}\"");
            let at = html.find(&button).unwrap_or_else(|| panic!("{key}"));
            let tail = &html[at..at + 400];
            assert!(tail.contains(&format!(">{label}</button>")), "{key}");
            assert!(tail.contains(title.as_str()), "{key}: {title}");
        }
        assert!(html.contains(CREDIT_TEXT));
        assert_eq!(opts.len(), 6);
        assert_eq!(opts[0].0, "live");
        assert_eq!(opts[4].1, "Pluie");
        assert_eq!(choice_label(Choice::Scenario(ScenarioId::Neige)), "Neige");
        assert_eq!(choice_label(Choice::Live), "Du jour");
    }

    /// US-35: the four dynamic scenarios are in the Habillage selector with
    /// their source day; the static markup matches.
    #[test]
    fn every_scenario_in_the_selector_with_its_source_day() {
        let opts = selector_options_all();
        assert_eq!(opts.len(), 10);
        let html = include_str!("../../../pyren3d-viewer/index.html");
        for (key, label, title) in &opts {
            let button = format!("data-meteo=\"{key}\"");
            let at = html.find(&button).unwrap_or_else(|| panic!("{key}"));
            let end = at + html[at..].find("</button>").expect("button") + "</button>".len();
            let tail = &html[at..end];
            assert!(
                tail.contains(&format!(">{label}</button>")),
                "{key}: {label}"
            );
            assert!(tail.contains(title.as_str()), "{key}: {title}");
        }
        assert_eq!(opts[6].1, "Averse orageuse d’après-midi · 3 juil. 2025");
        assert_eq!(opts[9].1, "Pluie puis regel · 23 oct. 2025");
        assert_eq!(
            scenario_with_day(ScenarioId::CreteVentNeige),
            "Crête : vent et neige · 29 janv. 2025"
        );
    }

    /// « 2 °C ↘ · vent 25 km/h ↗ · neige dans 40 min » (page example).
    #[test]
    fn pill_with_the_60_min_trend() {
        use super::super::series::{Arrow, PrecipChange, Trend};
        let mut v = ScenarioId::VentFort.scenario().values;
        v.t_c = 2.0;
        v.elevation_m = 3_000.0;
        v.wind_kmh = 25.0;
        v.wind_dir_deg = 270.0;
        let c = conditions_at(mp(), &v, Source::Fallback, 3_000.0);
        let tr = Trend {
            temp: Some(Arrow::Down),
            wind_up: true,
            precip: Some(PrecipChange::Snow { in_min: 40 }),
        };
        assert_eq!(
            trend_line(&c, &tr),
            "2\u{202f}°C ↘ · ressenti −3\u{202f}°C · vent 25\u{202f}km/h O ↗ · neige dans 40\u{202f}min"
        );
        // No trend: the US-30 line.
        assert_eq!(trend_line(&c, &Trend::default()), pill_line(&c));
        let html = pill_markup_run(
            &c,
            &tr,
            Some("Orage annoncé dans 30\u{202f}min"),
            Some("Au-delà de la prévision · conditions de 21\u{202f}h maintenues"),
        );
        assert!(html.contains("mp-storm") && html.contains("mp-beyond"));
        assert_eq!(html.matches("Au-delà de la prévision").count(), 1);
        assert!(html.contains(CREDIT_SHORT));
    }
}
