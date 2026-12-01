//! Content of the summit card opened from a label.
//!
//! The large figure is the UIAA altitude. The OSM `ele` and the gap between
//! the two stay on the card with the source of each figure. When the two
//! altitudes are equal, that gap reads « concordante avec UIAA ». Photos, the
//! fly button and the coordinates are later stories; the markup only reserves
//! a slot for the photos.

use crate::peaks::{format_metres, Peak};

pub const UIAA_SOURCE: &str = "Bulletin UIAA de décembre 1995, zone 9 Maladeta–Aneto";
pub const OSM_ELE_SOURCE: &str = "OpenStreetMap, tag ele";
pub const OSM_NODE_SOURCE: &str = "OpenStreetMap";

pub const PANEL_WIDTH_PX: f32 = 356.0;
pub const PANEL_MARGIN_PX: f32 = 16.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub metres: f64,
    pub text: String,
    pub source: &'static str,
    pub source_label: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeakCard {
    pub id: u64,
    pub name_es: String,
    pub name_local: Option<String>,
    pub uiaa: Option<Figure>,
    pub osm: Option<Figure>,
    pub gap_m: Option<f64>,
    pub gap_text: Option<String>,
    pub osm_node: u64,
    pub osm_url: String,
    pub osm_node_source: &'static str,
}

impl PeakCard {
    /// UIAA when the catalogue has one, otherwise the OSM `ele`.
    pub fn main_figure(&self) -> Option<&Figure> {
        self.uiaa.as_ref().or(self.osm.as_ref())
    }
}

pub fn peak_card(peak: &Peak) -> PeakCard {
    let uiaa = peak
        .ele_uiaa
        .map(|metres| figure(metres, "uiaa", UIAA_SOURCE));
    let osm = peak
        .ele_osm
        .map(|metres| figure(metres, "osm", OSM_ELE_SOURCE));
    let (gap_m, gap_text) = match (peak.ele_uiaa, peak.ele_osm) {
        (Some(uiaa_m), Some(osm_m)) => {
            let gap = gap_metres(uiaa_m, osm_m);
            (Some(gap), Some(format_metres(gap)))
        }
        _ => (None, None),
    };
    PeakCard {
        id: peak.id,
        name_es: peak.name_es.clone(),
        name_local: peak.name_local.clone(),
        uiaa,
        osm,
        gap_m,
        gap_text,
        osm_node: peak.id,
        osm_url: format!("https://www.openstreetmap.org/node/{}", peak.id),
        osm_node_source: OSM_NODE_SOURCE,
    }
}

fn figure(metres: f64, source: &'static str, source_label: &'static str) -> Figure {
    Figure {
        metres,
        text: format_metres(metres),
        source,
        source_label,
    }
}

fn gap_metres(uiaa: f64, osm: f64) -> f64 {
    ((uiaa - osm).abs() * 10.0).round() / 10.0
}

/// `écart 4 m` when the figures differ. A rounded gap of 0 m is the
/// designer's « concordante avec UIAA », not a zero écart.
fn osm_comparison(card: &PeakCard) -> String {
    if card.gap_m.is_some_and(|gap| gap.abs() < 0.05) {
        "concordante avec UIAA".to_string()
    } else {
        format!("écart {}", card.gap_text.as_deref().unwrap_or(""))
    }
}

pub fn card_markup(card: &PeakCard) -> String {
    let mut html = String::new();
    html.push_str(&format!(
        r#"<h2 id="fiche-title" class="fiche-title">{}</h2>"#,
        esc(&card.name_es)
    ));
    if let Some(local) = &card.name_local {
        html.push_str(&format!(
            r#"<p class="fiche-local">{} <span class="fiche-local-tag">(nom local)</span></p>"#,
            esc(local)
        ));
    }
    if let Some(main) = card.main_figure() {
        let badge = if main.source == "uiaa" { "UIAA" } else { "OSM" };
        html.push_str(&format!(
            r#"<p class="fiche-altitude"><span class="fiche-metres">{}</span><span class="fiche-badge">{badge}</span></p><p class="fiche-source">{}</p>"#,
            esc(&main.text),
            esc(main.source_label),
        ));
    }
    if let (Some(_uiaa), Some(osm)) = (&card.uiaa, &card.osm) {
        let comparison = osm_comparison(card);
        html.push_str(&format!(
            r#"<div class="fiche-row"><span class="fiche-k">Altitude OSM</span><span class="fiche-v">{} · {}</span><span class="fiche-source">{}</span></div>"#,
            esc(&osm.text),
            esc(&comparison),
            esc(osm.source_label),
        ));
    }
    html.push_str(&format!(
        r#"<div class="fiche-row"><span class="fiche-k">OSM</span><a class="fiche-v" href="{url}" target="_blank" rel="noopener noreferrer">nœud {id} ↗</a><span class="fiche-source">{src}</span></div>"#,
        url = card.osm_url,
        id = card.osm_node,
        src = esc(card.osm_node_source),
    ));
    // US-10 fills this slot. It stays empty until a summit has photos.
    html.push_str(r#"<section class="fiche-photos" data-slot="photos" hidden></section>"#);
    html
}

/// Physical key (`KeyboardEvent.code`) that dismisses the card.
pub fn key_closes_card(code: &str) -> bool {
    code == "Escape"
}

/// Glass panel on the right. `(x, y, width, height)` in CSS pixels.
pub fn panel_rect(viewport: (f32, f32), card: &PeakCard) -> (f32, f32, f32, f32) {
    let (width, height) = viewport;
    let mut panel_h: f32 = 168.0;
    if card.name_local.is_some() {
        panel_h += 22.0;
    }
    if card.uiaa.is_some() && card.osm.is_some() {
        panel_h += 72.0;
    }
    let max_h = (height - PANEL_MARGIN_PX * 2.0).max(0.0);
    (
        width - PANEL_MARGIN_PX - PANEL_WIDTH_PX,
        PANEL_MARGIN_PX,
        PANEL_WIDTH_PX,
        panel_h.min(max_h),
    )
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peaks::{peaks_from_geojson, Peak, Tier};

    fn peak(
        id: u64,
        name_es: &str,
        local: Option<&str>,
        osm: Option<f64>,
        uiaa: Option<f64>,
    ) -> Peak {
        Peak {
            id,
            lon: 0.65665,
            lat: 42.63115,
            name_es: name_es.into(),
            name_local: local.map(str::to_string),
            ele_osm: osm,
            ele_uiaa: uiaa,
            tier: Tier::A,
            catalog: uiaa.is_some(),
        }
    }

    fn aneto() -> Peak {
        peak(
            4_252_339_778,
            "Pico Aneto",
            Some("Tuca d'Aneto"),
            Some(3404.0),
            Some(3404.0),
        )
    }

    fn maladeta() -> Peak {
        peak(
            623_866_300,
            "Pico de la Maladeta",
            Some("Tuca de la Maladeta"),
            Some(3312.0),
            Some(3308.0),
        )
    }

    #[test]
    fn aneto_leads_with_the_spanish_name_and_the_uiaa_figure() {
        let card = peak_card(&aneto());
        assert_eq!(card.name_es, "Pico Aneto");
        assert_eq!(card.name_local.as_deref(), Some("Tuca d'Aneto"));
        let main = card.main_figure().expect("main figure");
        assert_eq!(main.source, "uiaa");
        assert_eq!(main.metres, 3404.0);
        assert_eq!(main.text, "3\u{202f}404\u{202f}m");
        assert_eq!(main.source_label, UIAA_SOURCE);
        let osm = card.osm.as_ref().expect("osm figure");
        assert_eq!(osm.metres, 3404.0);
        assert_eq!(osm.source, "osm");
        assert_eq!(osm.source_label, OSM_ELE_SOURCE);
        assert_eq!(card.gap_m, Some(0.0));
        assert_eq!(card.gap_text.as_deref(), Some("0\u{202f}m"));
        assert_eq!(card.osm_node, 4_252_339_778);
        assert_eq!(
            card.osm_url,
            "https://www.openstreetmap.org/node/4252339778"
        );
        assert_eq!(card.osm_node_source, OSM_NODE_SOURCE);
    }

    #[test]
    fn maladeta_shows_the_osm_value_and_the_gap_under_the_uiaa_figure() {
        let card = peak_card(&maladeta());
        assert_eq!(card.main_figure().unwrap().metres, 3308.0);
        assert_eq!(card.main_figure().unwrap().source, "uiaa");
        assert_eq!(card.osm.as_ref().unwrap().metres, 3312.0);
        assert_eq!(card.osm.as_ref().unwrap().text, "3\u{202f}312\u{202f}m");
        assert_eq!(card.gap_m, Some(4.0));
        assert_eq!(card.gap_text.as_deref(), Some("4\u{202f}m"));
    }

    #[test]
    fn maldito_has_no_local_name_and_still_shows_the_gap() {
        let card = peak_card(&peak(
            255_545_541,
            "Pico Maldito",
            None,
            Some(3354.0),
            Some(3350.0),
        ));
        assert_eq!(card.name_es, "Pico Maldito");
        assert_eq!(card.name_local, None);
        assert_eq!(card.gap_m, Some(4.0));
    }

    #[test]
    fn mulleres_keeps_the_decimetre_in_the_gap() {
        let card = peak_card(&peak(
            255_545_933,
            "Tuc de Mulleres",
            Some("Tuc de Molières"),
            Some(3010.1),
            Some(3010.0),
        ));
        assert_eq!(card.main_figure().unwrap().metres, 3010.0);
        assert_eq!(card.gap_m, Some(0.1));
        assert_eq!(card.gap_text.as_deref(), Some("0,1\u{202f}m"));
        assert_eq!(card.osm.as_ref().unwrap().text, "3\u{202f}010,1\u{202f}m");
    }

    #[test]
    fn a_peak_outside_the_catalogue_shows_only_the_osm_figure() {
        let card = peak_card(&peak(
            5_003_473_130,
            "Pico de Paderna",
            None,
            Some(2517.0),
            None,
        ));
        assert!(card.uiaa.is_none());
        assert_eq!(card.main_figure().unwrap().source, "osm");
        assert_eq!(card.main_figure().unwrap().metres, 2517.0);
        assert_eq!(card.main_figure().unwrap().source_label, OSM_ELE_SOURCE);
        assert_eq!(card.gap_m, None);
        assert_eq!(card.gap_text, None);
        assert_eq!(card.osm_node, 5_003_473_130);
    }

    #[test]
    fn equal_altitudes_say_concordante_avec_uiaa_instead_of_a_zero_gap() {
        let html = card_markup(&peak_card(&aneto()));
        assert!(html.contains("concordante avec UIAA"), "{html}");
        assert!(
            !html.contains("écart"),
            "a zero gap is not an écart: {html}"
        );
        let gap = card_markup(&peak_card(&maladeta()));
        assert!(gap.contains("écart"), "{gap}");
        assert!(gap.contains("4\u{202f}m"), "{gap}");
        assert!(!gap.contains("concordante"), "{gap}");
    }

    #[test]
    fn markup_names_both_figures_their_sources_and_the_osm_node() {
        let html = card_markup(&peak_card(&maladeta()));
        assert!(html.contains("Pico de la Maladeta"), "{html}");
        assert!(html.contains("Tuca de la Maladeta"), "{html}");
        assert!(html.contains("nom local"), "{html}");
        assert!(html.contains("3\u{202f}308\u{202f}m"), "{html}");
        assert!(html.contains("3\u{202f}312\u{202f}m"), "{html}");
        assert!(html.contains("écart"), "{html}");
        assert!(html.contains("4\u{202f}m"), "{html}");
        assert!(html.contains("UIAA"), "{html}");
        assert!(html.contains(UIAA_SOURCE), "{html}");
        assert!(html.contains(OSM_ELE_SOURCE), "{html}");
        assert!(
            html.contains("https://www.openstreetmap.org/node/623866300"),
            "{html}"
        );
        assert!(html.contains(OSM_NODE_SOURCE), "{html}");
        assert!(html.contains("data-slot=\"photos\""), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(!html.to_lowercase().contains("voler"), "{html}");
        assert!(!html.to_lowercase().contains("coordonn"), "{html}");
    }

    #[test]
    fn markup_omits_the_local_line_and_the_gap_when_they_do_not_exist() {
        let html = card_markup(&peak_card(&peak(9, "Aguja", None, Some(2804.0), None)));
        assert!(html.contains("Aguja"), "{html}");
        assert!(!html.contains("nom local"), "{html}");
        assert!(!html.contains("écart"), "{html}");
        assert!(html.contains(OSM_ELE_SOURCE), "{html}");
        assert!(!html.contains(UIAA_SOURCE), "{html}");
    }

    #[test]
    fn markup_escapes_a_name() {
        let html = card_markup(&peak_card(&peak(
            1,
            "Pico <Aneto>",
            Some("Tuca & Aneto"),
            Some(1.0),
            Some(2.0),
        )));
        assert!(html.contains("Pico &lt;Aneto&gt;"), "{html}");
        assert!(html.contains("Tuca &amp; Aneto"), "{html}");
        assert!(!html.contains("<Aneto>"), "{html}");
    }

    #[test]
    fn escape_closes_the_card_and_flight_keys_do_not() {
        assert!(key_closes_card("Escape"));
        assert!(!key_closes_card("KeyW"));
        assert!(!key_closes_card("KeyQ"));
        assert!(!key_closes_card("Esc"));
        assert!(!key_closes_card(""));
    }

    #[test]
    fn the_glass_panel_sits_on_the_right() {
        let card = peak_card(&aneto());
        let (x, y, w, h) = panel_rect((960.0, 540.0), &card);
        assert_eq!(w, PANEL_WIDTH_PX);
        assert_eq!(y, PANEL_MARGIN_PX);
        assert!((x - (960.0 - PANEL_MARGIN_PX - PANEL_WIDTH_PX)).abs() < 0.1);
        assert!(h > 80.0 && h <= 540.0 - 32.0);
        let short = panel_rect((400.0, 200.0), &card);
        assert!(short.3 <= 200.0 - 32.0);
    }

    #[test]
    fn the_compiled_catalogue_opens_aneto_with_both_figures() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/peaks.geojson");
        let text = std::fs::read_to_string(path).expect("peaks.geojson");
        let peaks = peaks_from_geojson(&text).unwrap();
        let aneto = peaks.iter().find(|p| p.id == 4_252_339_778).unwrap();
        let card = peak_card(aneto);
        assert_eq!(card.name_es, "Pico Aneto");
        assert_eq!(card.name_local.as_deref(), Some("Tuca d'Aneto"));
        assert_eq!(card.main_figure().unwrap().metres, 3404.0);
        assert_eq!(card.main_figure().unwrap().source, "uiaa");
        assert_eq!(card.osm.as_ref().unwrap().metres, 3404.0);
        assert_eq!(card.gap_m, Some(0.0));
        let maladeta = peaks.iter().find(|p| p.id == 623_866_300).unwrap();
        let card = peak_card(maladeta);
        assert_eq!(card.gap_m, Some(4.0));
        assert_eq!(card.main_figure().unwrap().source, "uiaa");
    }
}
