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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peaks::{peaks_from_geojson, Peak, Tier};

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
