//! Accent-insensitive summit search over the catalogue.
//!
//! A query matches the Spanish name and the local name. Case and accents are
//! ignored, so `aneto`, `maladeta` and `tempestades` find the summits a
//! desktop user would expect. The list stays short.

use unicode_normalization::UnicodeNormalization;

use crate::peaks::Peak;

/// How many matches the desktop field shows.
pub const SEARCH_LIMIT: usize = 6;

/// Lowercase and strip combining marks. `Molières` and `MOLIERES` both fold
/// to `molieres`.
pub fn fold_name(text: &str) -> String {
    text.to_lowercase()
        .nfd()
        .filter(|ch| !('\u{0300}'..='\u{036f}').contains(ch))
        .collect()
}

/// Best matches first: a word that starts with the query, then catalogue
/// summits, then higher altitude. An empty query matches nothing.
pub fn search_peaks<'a>(peaks: &'a [Peak], query: &str) -> Vec<&'a Peak> {
    let query = fold_name(query.trim());
    if query.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Folded<'a>> = peaks
        .iter()
        .filter_map(|peak| {
            let spanish = fold_name(&peak.name_es);
            let local = peak
                .name_local
                .as_deref()
                .map(fold_name)
                .unwrap_or_default();
            let matched = spanish.contains(&query) || local.contains(&query);
            matched.then_some(Folded {
                peak,
                spanish,
                local,
            })
        })
        .collect();
    hits.sort_by_key(|hit| rank(hit, &query));
    hits.truncate(SEARCH_LIMIT);
    hits.into_iter().map(|hit| hit.peak).collect()
}

struct Folded<'a> {
    peak: &'a Peak,
    spanish: String,
    local: String,
}

fn rank(hit: &Folded<'_>, query: &str) -> (u8, u8, i64, u64) {
    let word = word_prefix(&hit.spanish, query) || word_prefix(&hit.local, query);
    let bucket = u8::from(!word);
    let catalog = u8::from(!hit.peak.catalog);
    let altitude = -hit
        .peak
        .display_altitude_m()
        .map(|metres| metres.round() as i64)
        .unwrap_or(0);
    (bucket, catalog, altitude, hit.peak.id)
}

pub(crate) fn word_prefix(folded: &str, query: &str) -> bool {
    folded
        .split(|ch: char| ch.is_whitespace() || matches!(ch, '\'' | '\u{2019}' | '-' | '/'))
        .filter(|word| !word.is_empty())
        .any(|word| word.starts_with(query))
}

/// Summits in the catalogue, as the design's empty-state sentence says.
pub const CATALOGUE_SUMMITS: usize = 15;

/// 8-point French compass bearing of a horizontal offset (X east, Z north):
/// `N, NE, E, SE, S, SO, O, NO`.
pub fn compass_fr(east_m: f64, north_m: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SO", "O", "NO"];
    let bearing = east_m.atan2(north_m).to_degrees().rem_euclid(360.0);
    POINTS[((bearing / 45.0).round() as usize) % 8]
}

/// `850 m` under a kilometre (rounded to 10 m), else `8,2 km`.
pub fn format_place_distance(metres: f64) -> String {
    let tens = (metres.max(0.0) / 10.0).round() * 10.0;
    if tens < 1_000.0 {
        format!("{tens:.0} m")
    } else {
        crate::labels::format_distance_km(metres as f32)
    }
}

/// `8,2 km S`: horizontal distance and direction from the camera eye to a
/// place, both in the local frame (X east, Z north). No direction when the
/// eye is right above it.
pub fn distance_direction(eye: (f64, f64), place: (f64, f64)) -> String {
    let (east, north) = (place.0 - eye.0, place.1 - eye.1);
    let distance = east.hypot(north);
    let text = format_place_distance(distance);
    if distance < 5.0 {
        text
    } else {
        format!("{text} {}", compass_fr(east, north))
    }
}

/// Second line of a summit row: the local name, then the distance and
/// direction, joined by ` · `. Either may be missing.
pub fn summit_hit_detail(local: Option<&str>, place: &str) -> String {
    match (local.filter(|l| !l.is_empty()), place.is_empty()) {
        (Some(local), false) => format!("{local} · {place}"),
        (Some(local), true) => local.to_string(),
        (None, _) => place.to_string(),
    }
}

/// The results panel when nothing matches a non-empty query.
pub fn no_results_markup(query: &str) -> String {
    format!(
        concat!(
            r#"<li class="hit-empty" role="option" aria-disabled="true">"#,
            "Aucun sommet ne correspond à «\u{a0}{query}\u{a0}». ",
            "Le catalogue compte {count} sommets. ",
            "Essayez\u{a0}: Aneto, Maladeta, Mulleres.</li>"
        ),
        query = escape_html(query.trim()),
        count = CATALOGUE_SUMMITS,
    )
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peaks::{peaks_from_geojson, Peak, Tier};

    #[test]
    fn compass_points_follow_the_bearing() {
        let cases = [
            ((0.0, 1.0), "N"),
            ((1.0, 1.0), "NE"),
            ((1.0, 0.0), "E"),
            ((1.0, -1.0), "SE"),
            ((0.0, -1.0), "S"),
            ((-1.0, -1.0), "SO"),
            ((-1.0, 0.0), "O"),
            ((-1.0, 1.0), "NO"),
            // Sector edges: 22° is still N, 23° is NE, 350° is N.
            ((22f64.to_radians().sin(), 22f64.to_radians().cos()), "N"),
            ((23f64.to_radians().sin(), 23f64.to_radians().cos()), "NE"),
            ((350f64.to_radians().sin(), 350f64.to_radians().cos()), "N"),
        ];
        for ((east, north), expected) in cases {
            assert_eq!(compass_fr(east, north), expected, "{east} {north}");
        }
    }

    #[test]
    fn distances_use_a_french_comma_or_metres() {
        assert_eq!(format_place_distance(8_240.0), "8,2 km");
        assert_eq!(format_place_distance(12_960.0), "13,0 km");
        assert_eq!(format_place_distance(1_000.0), "1,0 km");
        assert_eq!(format_place_distance(996.0), "1,0 km");
        assert_eq!(format_place_distance(994.0), "990 m");
        assert_eq!(format_place_distance(847.0), "850 m");
        assert_eq!(format_place_distance(3.0), "0 m");
        // Camera at the origin, summit 8,2 km south.
        assert_eq!(distance_direction((0.0, 0.0), (0.0, -8_200.0)), "8,2 km S");
        assert_eq!(
            distance_direction((100.0, 100.0), (700.0, 100.0)),
            "600 m E"
        );
        assert_eq!(distance_direction((5.0, 5.0), (6.0, 5.0)), "0 m");
        assert_eq!(
            summit_hit_detail(Some("Tuca d'el Mich"), "8,2 km S"),
            "Tuca d'el Mich · 8,2 km S"
        );
        assert_eq!(summit_hit_detail(None, "8,2 km S"), "8,2 km S");
        assert_eq!(summit_hit_detail(Some("Tuca"), ""), "Tuca");
    }

    #[test]
    fn empty_state_quotes_the_escaped_query() {
        let html = no_results_markup("  xyz  ");
        assert!(html.contains("Aucun sommet ne correspond à «\u{a0}xyz\u{a0}»."));
        assert!(html.contains("Le catalogue compte 15 sommets."));
        assert!(html.contains("Essayez\u{a0}: Aneto, Maladeta, Mulleres."));
        let html = no_results_markup(r#"<b>"&'"#);
        assert!(
            html.contains("«\u{a0}&lt;b&gt;&quot;&amp;&#39;\u{a0}»"),
            "{html}"
        );
        assert!(!html.contains("<b>"));
    }

    fn peak(name_es: &str, local: Option<&str>, uiaa: f64) -> Peak {
        Peak {
            id: uiaa as u64,
            lon: 0.65,
            lat: 42.63,
            name_es: name_es.into(),
            name_local: local.map(str::to_string),
            ele_osm: Some(uiaa),
            ele_uiaa: Some(uiaa),
            tier: Tier::B,
            catalog: true,
        }
    }

    fn names(hits: &[&Peak]) -> Vec<String> {
        hits.iter().map(|peak| peak.name_es.clone()).collect()
    }

    #[test]
    fn fold_drops_case_and_accents() {
        assert_eq!(fold_name("Pico Aneto"), "pico aneto");
        assert_eq!(fold_name("Tuc de Molières"), "tuc de molieres");
        assert_eq!(fold_name("ÁÉÍÓÚÑÇ"), "aeiounc");
        assert_eq!(fold_name("àèìòùâêîôûäëïöüã"), "aeiouaeiouaeioua");
    }

    #[test]
    fn accent_free_queries_match_spanish_and_local_names() {
        let peaks = vec![
            peak("Pico Aneto", Some("Tuca d'Aneto"), 3404.0),
            peak("Pico de la Maladeta", Some("Tuca de la Maladeta"), 3308.0),
            peak("Pico de Tempestades", Some("Tuca de Tempestats"), 3290.0),
            peak("Tuc de Mulleres", Some("Tuc de Molières"), 3010.0),
        ];
        assert_eq!(names(&search_peaks(&peaks, "aneto")), vec!["Pico Aneto"]);
        assert_eq!(names(&search_peaks(&peaks, "ANETO")), vec!["Pico Aneto"]);
        assert_eq!(names(&search_peaks(&peaks, "Áneto")), vec!["Pico Aneto"]);
        assert_eq!(
            names(&search_peaks(&peaks, "maladeta")),
            vec!["Pico de la Maladeta"]
        );
        assert_eq!(
            names(&search_peaks(&peaks, "tempestades")),
            vec!["Pico de Tempestades"]
        );
        assert_eq!(
            names(&search_peaks(&peaks, "tempestats")),
            vec!["Pico de Tempestades"]
        );
        assert_eq!(
            names(&search_peaks(&peaks, "molieres")),
            vec!["Tuc de Mulleres"]
        );
        assert_eq!(
            names(&search_peaks(&peaks, "Molières")),
            vec!["Tuc de Mulleres"]
        );
        assert!(search_peaks(&peaks, "   ").is_empty());
        assert!(search_peaks(&peaks, "zzzz").is_empty());
    }

    #[test]
    fn the_catalogue_lists_aneto_maladeta_and_tempestades_first() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/peaks.geojson");
        let text = std::fs::read_to_string(path).expect("peaks.geojson");
        let peaks = peaks_from_geojson(&text).unwrap();

        let aneto = search_peaks(&peaks, "aneto");
        assert_eq!(aneto[0].name_es, "Pico Aneto");
        assert_eq!(aneto[0].name_local.as_deref(), Some("Tuca d'Aneto"));
        assert!(aneto.iter().any(|peak| peak.name_es == "Espalda de Aneto"));

        assert_eq!(
            search_peaks(&peaks, "maladeta")[0].name_es,
            "Pico de la Maladeta"
        );
        let tempestades = search_peaks(&peaks, "tempestades");
        assert_eq!(tempestades[0].name_es, "Pico de Tempestades");
        assert_eq!(
            tempestades[0].name_local.as_deref(),
            Some("Tuca de Tempestats")
        );
        assert!(tempestades.len() <= SEARCH_LIMIT);

        let broad = search_peaks(&peaks, "de");
        assert!(!broad.is_empty());
        assert!(broad.len() <= SEARCH_LIMIT);
        assert!(search_peaks(&peaks, "zzzz-no-such-summit").is_empty());
    }
}
