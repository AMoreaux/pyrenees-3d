//! Refuges, gîtes and cabanes of the area (US-20): the static extract, the
//! type of each hut and its icon, the refuge card, the search rows, and the
//! visibility rule of the markers.
//!
//! The extract is a GeoJSON FeatureCollection of Points (lon/lat) curated
//! once from OpenStreetMap (`tourism=alpine_hut`, `tourism=wilderness_hut`)
//! and completed by refuges.info for the type and, when OSM lacks it, the
//! altitude or the capacity. Each completed field names its source
//! (`*_source`: `osm` or `refuges.info`); a missing field stays missing.

use serde::Deserialize;

use crate::peaks::{format_metres, Peak};
use crate::search::{fold_name, search_peaks, word_prefix, SEARCH_LIMIT};
use crate::trails::{OSM_COPYRIGHT_URL, TRAILS_ATTRIBUTION};

/// The extract, relative to the page (copied by Trunk's `copy-dir assets`).
pub const REFUGES_URL: &str = "assets/refuges.geojson";
/// refuges.info licence (CC BY-SA 2.0) mention.
pub const REFUGES_INFO_ATTRIBUTION: &str = "© Les contributeurs de Refuges.info";
pub const REFUGES_INFO_URL: &str = "https://www.refuges.info/";
/// Markers are kept this far outside the viewport before they are dropped,
/// CSS pixels (a name may still show while its icon is just off screen).
pub const MARKER_MARGIN_PX: f32 = 40.0;
/// Markers are lifted this much above the sampled ground, metres.
pub const MARKER_LIFT_M: f32 = 2.0;

/// Type of a hut (design spec table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefugeKind {
    /// Refuge gardé: solid ocre house.
    Garde,
    /// Refuge non gardé (not a cabane): the same house in outline. None in
    /// the current extract.
    NonGarde,
    /// Gîte d'étape: browner house with two windows.
    Gite,
    /// Cabane non gardée: discreet chevron, name on hover only.
    Cabane,
}

impl RefugeKind {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "garde" => Some(RefugeKind::Garde),
            "non_garde" => Some(RefugeKind::NonGarde),
            "gite" => Some(RefugeKind::Gite),
            "cabane" => Some(RefugeKind::Cabane),
            _ => None,
        }
    }

    /// Card subtitle and search row: « Refuge gardé ».
    pub fn label(self) -> &'static str {
        match self {
            RefugeKind::Garde => "Refuge gardé",
            RefugeKind::NonGarde => "Refuge non gardé",
            RefugeKind::Gite => "Gîte",
            RefugeKind::Cabane => "Cabane non gardée",
        }
    }

    /// Value of the TYPE row of the card.
    pub fn type_value(self) -> &'static str {
        match self {
            RefugeKind::Garde => "Gardé",
            RefugeKind::NonGarde => "Non gardé",
            RefugeKind::Gite => "Gîte d’étape",
            RefugeKind::Cabane => "Non gardé · cabane",
        }
    }

    /// CSS modifier of the marker (`rf-garde`…).
    pub fn css(self) -> &'static str {
        match self {
            RefugeKind::Garde => "garde",
            RefugeKind::NonGarde => "non-garde",
            RefugeKind::Gite => "gite",
            RefugeKind::Cabane => "cabane",
        }
    }

    /// Guarded refuges and gîtes show their name under the icon; cabanes
    /// only on hover.
    pub fn shows_name(self) -> bool {
        !matches!(self, RefugeKind::Cabane)
    }

    /// Inline SVG of the icon (marker, card and search glyph). Sizes come
    /// from the CSS: 22 px (gardé, gîte), 20 px (non gardé), 12 px (cabane).
    pub fn icon_svg(self) -> &'static str {
        match self {
            RefugeKind::Garde => concat!(
                r##"<svg class="rf-svg" viewBox="-14 -13 28 28" aria-hidden="true" focusable="false">"##,
                r##"<circle cx="0" cy="2" r="13" fill="#0B1018" opacity="0.88"/>"##,
                r##"<polygon points="0,-12 11,-2 11,10 -11,10 -11,-2" fill="#E8C07A" stroke="#0B1018" stroke-width="1.2"/>"##,
                r##"<rect x="-3" y="2" width="6" height="8" fill="#1A1206"/></svg>"##
            ),
            RefugeKind::NonGarde => concat!(
                r##"<svg class="rf-svg" viewBox="-14 -13 28 28" aria-hidden="true" focusable="false">"##,
                r##"<circle cx="0" cy="2" r="13" fill="#0B1018" opacity="0.8"/>"##,
                r##"<polygon points="0,-10.5 9.5,-1.5 9.5,9 -9.5,9 -9.5,-1.5" fill="none" stroke="#D8D2C6" stroke-width="2" stroke-linejoin="round"/></svg>"##
            ),
            RefugeKind::Gite => concat!(
                r##"<svg class="rf-svg" viewBox="-14 -13 28 28" aria-hidden="true" focusable="false">"##,
                r##"<circle cx="0" cy="2" r="13" fill="#0B1018" opacity="0.88"/>"##,
                r##"<polygon points="0,-12 11,-2 11,10 -11,10 -11,-2" fill="#C4A574" stroke="#0B1018" stroke-width="1.2"/>"##,
                r##"<rect x="-6" y="1" width="4" height="4" fill="#1A1206"/>"##,
                r##"<rect x="2" y="1" width="4" height="4" fill="#1A1206"/></svg>"##
            ),
            RefugeKind::Cabane => concat!(
                r##"<svg class="rf-svg" viewBox="-6.5 -8 13 9.5" aria-hidden="true" focusable="false">"##,
                r##"<polygon points="0,-6.5 5.5,0 -5.5,0" fill="#A8A296" stroke="#0B1018" stroke-width="1" stroke-linejoin="round" opacity="0.92"/></svg>"##
            ),
        }
    }
}

/// Where a piece of information comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Osm,
    RefugesInfo,
    /// The product brief (the type of a hut that is not on refuges.info).
    Brief,
}

impl Source {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "osm" => Some(Source::Osm),
            "refuges.info" => Some(Source::RefugesInfo),
            "brief" => Some(Source::Brief),
            _ => None,
        }
    }

    /// Source line under a row of the card. The product brief is internal
    /// and is never shown to users.
    pub fn label(self) -> Option<&'static str> {
        match self {
            Source::Osm => Some("OpenStreetMap"),
            Source::RefugesInfo => Some("Refuges.info"),
            Source::Brief => None,
        }
    }
}

/// A value and its source (`None` when the extract does not say).
#[derive(Clone, Debug, PartialEq)]
pub struct Sourced<T> {
    pub value: T,
    pub source: Option<Source>,
}

/// One hut of the extract.
#[derive(Clone, Debug, PartialEq)]
pub struct Refuge {
    /// `way/220270171`.
    pub id: String,
    /// `way`, `node` or `relation`.
    pub osm_type: String,
    pub osm_id: u64,
    /// OSM `name`, as is.
    pub name: String,
    /// Other names (OSM `name:*`, `alt_name*`, the refuges.info name), for
    /// the search.
    pub aliases: Vec<String>,
    pub kind: RefugeKind,
    pub type_source: Option<Source>,
    /// OSM `tourism` tag.
    pub tourism: Option<String>,
    pub lon: f64,
    pub lat: f64,
    pub altitude_m: Option<Sourced<f64>>,
    pub manager: Option<Sourced<String>>,
    pub capacity: Option<Sourced<u32>>,
    pub refuges_info_id: Option<u64>,
}

impl Refuge {
    pub fn osm_url(&self) -> String {
        format!(
            "https://www.openstreetmap.org/{}/{}",
            self.osm_type, self.osm_id
        )
    }

    pub fn refuges_info_url(&self) -> Option<String> {
        self.refuges_info_id
            .map(|id| format!("https://www.refuges.info/point/{id}/"))
    }

    /// « 2 138 m », when known.
    pub fn altitude_text(&self) -> Option<String> {
        self.altitude_m.as_ref().map(|a| format_metres(a.value))
    }

    /// True when refuges.info contributed something to this hut.
    pub fn uses_refuges_info(&self) -> bool {
        let ri = Some(Source::RefugesInfo);
        self.refuges_info_id.is_some()
            || self.type_source == ri
            || self.altitude_m.as_ref().is_some_and(|a| a.source == ri)
            || self.manager.as_ref().is_some_and(|m| m.source == ri)
            || self.capacity.as_ref().is_some_and(|c| c.source == ri)
    }

    /// Matches `id` given as `way/123`, or as the bare OSM id `123`.
    pub fn matches_id(&self, id: &str) -> bool {
        let id = id.trim();
        self.id == id || self.osm_id.to_string() == id
    }
}

#[derive(Deserialize)]
struct RawCollection {
    features: Vec<RawFeature>,
}

#[derive(Deserialize)]
struct RawFeature {
    #[serde(default)]
    properties: Option<RawProperties>,
    geometry: Option<RawGeometry>,
}

#[derive(Default, Deserialize)]
struct RawProperties {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    tourism: Option<String>,
    #[serde(default)]
    altitude_m: Option<f64>,
    #[serde(default)]
    altitude_source: Option<String>,
    #[serde(default)]
    manager: Option<String>,
    #[serde(default)]
    manager_source: Option<String>,
    #[serde(default)]
    capacity: Option<f64>,
    #[serde(default)]
    capacity_source: Option<String>,
    #[serde(default)]
    refuges_info_id: Option<u64>,
    #[serde(default)]
    type_source: Option<String>,
}

#[derive(Deserialize)]
struct RawGeometry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    coordinates: serde_json::Value,
}

fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn source(text: Option<&str>) -> Option<Source> {
    text.and_then(Source::parse)
}

/// Parses the extract. A feature without a Point, a name, an OSM id or a
/// known kind is skipped; JSON that is not a FeatureCollection is an error.
pub fn parse_refuges(text: &str) -> Result<Vec<Refuge>, String> {
    let raw: RawCollection =
        serde_json::from_str(text).map_err(|err| format!("refuges GeoJSON: {err}"))?;
    let mut refuges = Vec::with_capacity(raw.features.len());
    for feature in raw.features {
        let (Some(geometry), Some(p)) = (feature.geometry, feature.properties) else {
            continue;
        };
        if geometry.kind != "Point" {
            continue;
        }
        let Some((lon, lat)) = geometry.coordinates.as_array().and_then(|c| {
            let lon = c.first()?.as_f64()?;
            let lat = c.get(1)?.as_f64()?;
            (lon.is_finite() && lat.is_finite()).then_some((lon, lat))
        }) else {
            continue;
        };
        let Some(id) = non_empty(p.id) else {
            continue;
        };
        let Some((osm_type, osm_id)) = id
            .split_once('/')
            .and_then(|(t, n)| Some((t.to_string(), n.parse::<u64>().ok()?)))
        else {
            continue;
        };
        let Some(name) = non_empty(p.name) else {
            continue;
        };
        let Some(kind) = p.kind.as_deref().and_then(RefugeKind::parse) else {
            continue;
        };
        let altitude_m = p.altitude_m.filter(|m| m.is_finite()).map(|value| Sourced {
            value,
            source: source(p.altitude_source.as_deref()),
        });
        let manager = non_empty(p.manager).map(|value| Sourced {
            value,
            source: source(p.manager_source.as_deref()),
        });
        let capacity = p
            .capacity
            .filter(|c| c.is_finite() && *c >= 1.0 && c.fract() == 0.0)
            .map(|c| Sourced {
                value: c as u32,
                source: source(p.capacity_source.as_deref()),
            });
        let aliases = p
            .aliases
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty() && *a != name)
            .collect();
        refuges.push(Refuge {
            id,
            osm_type,
            osm_id,
            name,
            aliases,
            kind,
            type_source: source(p.type_source.as_deref()),
            tourism: non_empty(p.tourism),
            lon,
            lat,
            altitude_m,
            manager,
            capacity,
            refuges_info_id: p.refuges_info_id,
        });
    }
    Ok(refuges)
}

fn esc(text: &str) -> String {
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

/// « 92 places ».
pub fn format_capacity(places: u32) -> String {
    if places == 1 {
        "1 place".to_string()
    } else {
        format!("{places} places")
    }
}

fn row(key: &str, value_html: &str, source: Option<&str>) -> String {
    let source = source
        .map(|s| format!(r#"<span class="fiche-source">{}</span>"#, esc(s)))
        .unwrap_or_default();
    format!(
        r#"<div class="fiche-row"><span class="fiche-k">{key}</span><span class="fiche-v">{value_html}</span>{source}</div>"#
    )
}

/// Body of the refuge card (the close button is in the page). Rows whose
/// value is unknown are left out.
pub fn refuge_card_markup(refuge: &Refuge) -> String {
    let mut html = String::new();
    let subtitle = match &refuge.manager {
        Some(manager) => format!("{} · {}", refuge.kind.label(), manager.value),
        None => refuge.kind.label().to_string(),
    };
    html.push_str(&format!(
        concat!(
            r#"<div class="rfc-head"><span class="rfc-glyph rf-{css}">{icon}</span>"#,
            r#"<div class="rfc-names"><h2 id="refuge-card-title" class="rfc-title">{name}</h2>"#,
            r#"<p class="rfc-sub">{sub}</p></div></div>"#
        ),
        css = refuge.kind.css(),
        icon = refuge.kind.icon_svg(),
        name = esc(&refuge.name),
        sub = esc(&subtitle),
    ));
    if let (Some(text), Some(altitude)) = (refuge.altitude_text(), &refuge.altitude_m) {
        html.push_str(&row(
            "Altitude",
            &esc(&text),
            altitude.source.and_then(Source::label),
        ));
    }
    html.push_str(&row(
        "Type",
        &esc(refuge.kind.type_value()),
        refuge.type_source.and_then(Source::label),
    ));
    if let Some(manager) = &refuge.manager {
        html.push_str(&row(
            "Gestionnaire",
            &esc(&manager.value),
            manager.source.and_then(Source::label),
        ));
    }
    if let Some(capacity) = &refuge.capacity {
        html.push_str(&row(
            "Capacité",
            &esc(&format_capacity(capacity.value)),
            capacity.source.and_then(Source::label),
        ));
    }
    let tag = refuge
        .tourism
        .as_ref()
        .map(|t| format!("tourism={t}"))
        .unwrap_or_default();
    html.push_str(&format!(
        r#"<div class="fiche-row"><span class="fiche-k">OSM</span><a class="fiche-v" href="{url}" target="_blank" rel="noopener noreferrer">{kind} {id} ↗</a>{tag}</div>"#,
        url = esc(&refuge.osm_url()),
        kind = esc(&refuge.osm_type),
        id = refuge.osm_id,
        tag = if tag.is_empty() {
            String::new()
        } else {
            format!(r#"<span class="fiche-source">{}</span>"#, esc(&tag))
        },
    ));
    let mut sources = format!(
        r#"<span class="fiche-source">Nom, position : <a href="{OSM_COPYRIGHT_URL}" target="_blank" rel="noopener">{TRAILS_ATTRIBUTION}</a></span>"#
    );
    if refuge.uses_refuges_info() {
        let link = refuge
            .refuges_info_url()
            .unwrap_or_else(|| REFUGES_INFO_URL.to_string());
        sources.push_str(&format!(
            r#"<span class="fiche-source">Complété par <a href="{link}" target="_blank" rel="noopener">{REFUGES_INFO_ATTRIBUTION} ↗</a></span>"#,
            link = esc(&link),
        ));
    }
    html.push_str(&format!(
        r#"<div class="fiche-row rfc-sources"><span class="fiche-k">Sources</span>{sources}</div>"#
    ));
    html
}

/// Inner markup of a marker: the icon and the name under it.
pub fn refuge_marker_markup(refuge: &Refuge) -> String {
    format!(
        r#"<span class="rf-icon">{icon}</span><span class="rf-name">{name}</span>"#,
        icon = refuge.kind.icon_svg(),
        name = esc(&refuge.name),
    )
}

/// A search result row for a refuge (same `hit` classes as the summits).
/// `place` (distance and direction, e.g. `8,2 km S`) follows the kind.
pub fn refuge_hit_markup(refuge: &Refuge, active: bool, place: &str) -> String {
    let active = if active { " is-active" } else { "" };
    let altitude = refuge
        .altitude_text()
        .map(|text| format!(r#"<span class="hit-alt">{}</span>"#, esc(&text)))
        .unwrap_or_default();
    format!(
        concat!(
            r#"<li role="presentation"><button type="button" role="option" class="hit hit-refuge{active}" data-refuge="{id}">"#,
            r#"<span class="hit-glyph rf-{css}">{icon}</span><span class="hit-name">{name}</span>{altitude}"#,
            r#"<span class="hit-local">{kind}</span></button></li>"#
        ),
        active = active,
        id = esc(&refuge.id),
        css = refuge.kind.css(),
        icon = refuge.kind.icon_svg(),
        name = esc(&refuge.name),
        altitude = altitude,
        kind = if place.is_empty() {
            esc(refuge.kind.label())
        } else {
            esc(&format!("{} · {place}", refuge.kind.label()))
        },
    )
}

/// One row of the merged search.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaceHit<'a> {
    Peak(&'a Peak),
    Refuge(&'a Refuge),
}

fn kind_rank(kind: RefugeKind) -> u8 {
    match kind {
        RefugeKind::Garde => 0,
        RefugeKind::Gite => 1,
        RefugeKind::NonGarde => 2,
        RefugeKind::Cabane => 3,
    }
}

/// Refuges whose name or an alias contains the query (folded), with the
/// word-prefix flag: word-prefix matches first, then guarded refuges, gîtes,
/// cabanes, then by name.
pub fn search_refuges<'a>(refuges: &'a [Refuge], query: &str) -> Vec<(bool, &'a Refuge)> {
    let query = fold_name(query.trim());
    if query.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(bool, String, &Refuge)> = refuges
        .iter()
        .filter_map(|refuge| {
            let names: Vec<String> = std::iter::once(&refuge.name)
                .chain(&refuge.aliases)
                .map(|n| fold_name(n))
                .collect();
            if !names.iter().any(|n| n.contains(&query)) {
                return None;
            }
            let word = names.iter().any(|n| word_prefix(n, &query));
            Some((word, fold_name(&refuge.name), refuge))
        })
        .collect();
    hits.sort_by(|a, b| (!a.0, kind_rank(a.2.kind), &a.1).cmp(&(!b.0, kind_rank(b.2.kind), &b.1)));
    hits.into_iter().map(|(word, _, r)| (word, r)).collect()
}

/// Summits and refuges for the search field. The summits keep their own
/// ranking (`search_peaks`); refuges merge in with the same idea: every
/// word-prefix match before every substring match, then, within each group,
/// catalogue summits, guarded refuges and gîtes, other summits, cabanes.
/// `SEARCH_LIMIT` rows at most in all.
pub fn search_places<'a>(
    peaks: &'a [Peak],
    refuges: &'a [Refuge],
    query: &str,
) -> Vec<PlaceHit<'a>> {
    let folded = fold_name(query.trim());
    if folded.is_empty() {
        return Vec::new();
    }
    let peak_word = |peak: &Peak| {
        word_prefix(&fold_name(&peak.name_es), &folded)
            || peak
                .name_local
                .as_deref()
                .is_some_and(|local| word_prefix(&fold_name(local), &folded))
    };
    let mut rows: Vec<(u8, u8, usize, PlaceHit<'a>)> = Vec::new();
    for (order, peak) in search_peaks(peaks, query).into_iter().enumerate() {
        let group = if peak.catalog { 0 } else { 2 };
        rows.push((
            u8::from(!peak_word(peak)),
            group,
            order,
            PlaceHit::Peak(peak),
        ));
    }
    for (order, (word, refuge)) in search_refuges(refuges, query).into_iter().enumerate() {
        let group = if refuge.kind == RefugeKind::Cabane {
            3
        } else {
            1
        };
        rows.push((u8::from(!word), group, order, PlaceHit::Refuge(refuge)));
    }
    rows.sort_by_key(|(bucket, kind, order, _)| (*bucket, *kind, *order));
    rows.truncate(SEARCH_LIMIT);
    rows.into_iter().map(|(_, _, _, hit)| hit).collect()
}

/// A projected marker is on screen when it lies within the viewport plus
/// `margin` CSS pixels.
pub fn marker_on_screen(projected: Option<(f32, f32)>, viewport: (f32, f32), margin: f32) -> bool {
    projected.is_some_and(|(x, y)| {
        x.is_finite()
            && y.is_finite()
            && x >= -margin
            && y >= -margin
            && x <= viewport.0 + margin
            && y <= viewport.1 + margin
    })
}

/// A marker is drawn when it is on screen and no ridge hides it.
pub fn marker_visible(on_screen: bool, occluded: bool) -> bool {
    on_screen && !occluded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peaks::{peaks_from_geojson, Tier};

    const SAMPLE: &str = r#"{
      "type": "FeatureCollection",
      "features": [
        {"type": "Feature", "geometry": {"type": "Point", "coordinates": [0.650797, 42.669332]},
         "properties": {"id": "way/220270171", "name": "Refugio de la Renclusa", "kind": "garde",
           "tourism": "alpine_hut", "aliases": ["Refuge de la Rencluse", "Refugi de la Renclusa"],
           "altitude_m": 2138, "altitude_source": "osm", "manager": "FAM", "manager_source": "osm",
           "capacity": 92, "capacity_source": "osm", "refuges_info_id": 5620, "type_source": "refuges.info"}},
        {"type": "Feature", "geometry": {"type": "Point", "coordinates": [0.70473, 42.678549]},
         "properties": {"id": "way/188469292", "name": "Refugi dera Artiga de Lin", "kind": "gite",
           "tourism": "alpine_hut", "altitude_m": 1466, "altitude_source": "refuges.info",
           "capacity": 28, "capacity_source": "refuges.info", "refuges_info_id": 8649, "type_source": "refuges.info"}},
        {"type": "Feature", "geometry": {"type": "Point", "coordinates": [0.697752, 42.612512]},
         "properties": {"id": "way/390281738", "name": "Refugio Cap de la Vall", "kind": "cabane",
           "tourism": "wilderness_hut", "type_source": "brief"}},
        {"type": "Feature", "geometry": {"type": "Point", "coordinates": [0.6, 42.6]},
         "properties": {"id": "way/1", "name": "Unknown kind", "kind": "shelter"}},
        {"type": "Feature", "geometry": {"type": "LineString", "coordinates": [[0.6, 42.6], [0.61, 42.6]]},
         "properties": {"id": "way/2", "name": "Not a point", "kind": "garde"}},
        {"type": "Feature", "geometry": {"type": "Point", "coordinates": [0.6, 42.6]},
         "properties": {"id": "way/3", "kind": "garde"}}
      ]
    }"#;

    fn sample() -> Vec<Refuge> {
        parse_refuges(SAMPLE).expect("sample parses")
    }

    fn committed() -> Vec<Refuge> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../pyren3d-viewer/assets/refuges.geojson"
        );
        let text = std::fs::read_to_string(path).expect("refuges.geojson");
        parse_refuges(&text).expect("committed extract parses")
    }

    #[test]
    fn parses_kinds_coordinates_and_sources() {
        let list = sample();
        assert_eq!(list.len(), 3, "unknown kind, non-point, unnamed skipped");
        let renclusa = &list[0];
        assert_eq!(renclusa.id, "way/220270171");
        assert_eq!(renclusa.osm_type, "way");
        assert_eq!(renclusa.osm_id, 220_270_171);
        assert_eq!(renclusa.kind, RefugeKind::Garde);
        assert_eq!((renclusa.lon, renclusa.lat), (0.650797, 42.669332));
        assert_eq!(renclusa.tourism.as_deref(), Some("alpine_hut"));
        assert_eq!(renclusa.aliases.len(), 2);
        let alt = renclusa.altitude_m.as_ref().unwrap();
        assert_eq!((alt.value, alt.source), (2138.0, Some(Source::Osm)));
        let manager = renclusa.manager.as_ref().unwrap();
        assert_eq!(manager.value, "FAM");
        assert_eq!(manager.source, Some(Source::Osm));
        assert_eq!(renclusa.capacity.as_ref().unwrap().value, 92);
        assert_eq!(renclusa.type_source, Some(Source::RefugesInfo));
        assert_eq!(renclusa.refuges_info_id, Some(5620));

        let artiga = &list[1];
        assert_eq!(artiga.kind, RefugeKind::Gite);
        assert!(artiga.manager.is_none());
        assert!(artiga.aliases.is_empty());
        assert_eq!(
            artiga.altitude_m.as_ref().unwrap().source,
            Some(Source::RefugesInfo)
        );
        assert_eq!(
            artiga.capacity.as_ref().unwrap().source,
            Some(Source::RefugesInfo)
        );

        let vall = &list[2];
        assert_eq!(vall.kind, RefugeKind::Cabane);
        assert!(vall.altitude_m.is_none());
        assert!(vall.manager.is_none());
        assert!(vall.capacity.is_none());
        assert!(vall.refuges_info_id.is_none());
        assert_eq!(vall.type_source, Some(Source::Brief));
        assert!(!vall.uses_refuges_info());
    }

    #[test]
    fn malformed_json_is_an_error_not_a_panic() {
        assert!(parse_refuges("").is_err());
        assert!(parse_refuges("{ not json").is_err());
        assert!(parse_refuges(r#"{"type":"FeatureCollection"}"#).is_err());
        assert!(parse_refuges("[1,2,3]").is_err());
        assert_eq!(
            parse_refuges(r#"{"features":[{"geometry":null}]}"#).unwrap(),
            vec![]
        );
    }

    #[test]
    fn the_committed_extract_has_the_fourteen_huts_of_the_brief() {
        let list = committed();
        assert_eq!(list.len(), 14);
        let count = |kind| list.iter().filter(|r| r.kind == kind).count();
        assert_eq!(count(RefugeKind::Garde), 4);
        assert_eq!(count(RefugeKind::Gite), 1);
        assert_eq!(count(RefugeKind::Cabane), 9);
        assert_eq!(count(RefugeKind::NonGarde), 0);
        let names_of = |kind| {
            let mut names: Vec<&str> = list
                .iter()
                .filter(|r| r.kind == kind)
                .map(|r| r.name.as_str())
                .collect();
            names.sort_unstable();
            names
        };
        assert_eq!(
            names_of(RefugeKind::Garde),
            vec![
                "Refuge de Vénasque",
                "Refuge du Portillon",
                "Refugio Cap de Llauset",
                "Refugio de la Renclusa",
            ]
        );
        assert_eq!(
            names_of(RefugeKind::Gite),
            vec!["Refugi dera Artiga de Lin"]
        );
        assert_eq!(
            names_of(RefugeKind::Cabane),
            vec![
                "Abrigo de la Besurta",
                "Cabana de Pomero",
                "Cabaña de Ardonés",
                "Cabaña de Lliterola",
                "Cabaña de Santa Ana",
                "Refugi d'Angliós",
                "Refugi de Molières",
                "Refugio Cap de la Vall",
                "Refugio de Coronas",
            ]
        );
        for refuge in &list {
            assert!((0.50..=0.73).contains(&refuge.lon), "{}", refuge.name);
            assert!((42.57..=42.71).contains(&refuge.lat), "{}", refuge.name);
            assert_eq!(refuge.osm_type, "way");
        }
    }

    #[test]
    fn card_shows_known_rows_with_their_sources() {
        let html = refuge_card_markup(&sample()[0]);
        assert!(html.contains("Refugio de la Renclusa"), "{html}");
        assert!(html.contains("Refuge gardé · FAM"), "{html}");
        assert!(html.contains("2\u{202f}138\u{202f}m"), "{html}");
        assert!(html.contains(">Altitude<"), "{html}");
        assert!(html.contains(">Type<"), "{html}");
        assert!(html.contains(">Gardé<"), "{html}");
        assert!(html.contains(">Gestionnaire<"), "{html}");
        assert!(html.contains(">Capacité<"), "{html}");
        assert!(html.contains("92 places"), "{html}");
        assert!(
            html.contains(r#"href="https://www.openstreetmap.org/way/220270171""#),
            "{html}"
        );
        assert!(html.contains("way 220270171 ↗"), "{html}");
        assert!(html.contains("tourism=alpine_hut"), "{html}");
        assert!(html.contains("OpenStreetMap"), "{html}");
        assert!(html.contains("Refuges.info"), "{html}");
        assert!(html.contains(REFUGES_INFO_ATTRIBUTION), "{html}");
        assert!(
            html.contains("https://www.refuges.info/point/5620/"),
            "{html}"
        );
        assert!(html.contains("les contributeurs OpenStreetMap"), "{html}");
    }

    #[test]
    fn card_never_invents_a_missing_altitude_capacity_or_manager() {
        let list = sample();
        let artiga = refuge_card_markup(&list[1]);
        assert!(artiga.contains("<p class=\"rfc-sub\">Gîte</p>"), "{artiga}");
        assert!(!artiga.contains("Gestionnaire"), "{artiga}");
        assert!(artiga.contains("28 places"), "{artiga}");
        assert!(artiga.contains(">Refuges.info<"), "{artiga}");

        let vall = refuge_card_markup(&list[2]);
        assert!(vall.contains("Cabane non gardée"), "{vall}");
        assert!(!vall.contains("Altitude"), "{vall}");
        assert!(!vall.contains("Capacité"), "{vall}");
        assert!(!vall.contains("places"), "{vall}");
        assert!(!vall.contains("Gestionnaire"), "{vall}");
        assert!(!vall.contains("\u{202f}m"), "{vall}");
        assert!(!vall.contains("refuges.info/point"), "{vall}");
        assert!(!vall.contains(REFUGES_INFO_ATTRIBUTION), "{vall}");
        assert!(!vall.contains("Fiche produit"), "{vall}");
        // The type row stays, without any source line under it.
        assert!(
            vall.contains(concat!(
                r#"<div class="fiche-row"><span class="fiche-k">Type</span>"#,
                r#"<span class="fiche-v">Non gardé · cabane</span></div>"#
            )),
            "{vall}"
        );
        assert!(vall.contains("https://www.openstreetmap.org/way/390281738"));
    }

    #[test]
    fn card_and_rows_escape_html() {
        let mut refuge = sample()[0].clone();
        refuge.name = "Refuge <b>&\"x\"".into();
        refuge.manager = Some(Sourced {
            value: "<script>".into(),
            source: Some(Source::Osm),
        });
        let html = refuge_card_markup(&refuge);
        assert!(
            html.contains("Refuge &lt;b&gt;&amp;&quot;x&quot;"),
            "{html}"
        );
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
        assert!(!html.contains("<b>"), "{html}");
        let row = refuge_hit_markup(&refuge, true, "");
        assert!(row.contains("Refuge &lt;b&gt;"), "{row}");
        assert!(row.contains("is-active"), "{row}");
        let marker = refuge_marker_markup(&refuge);
        assert!(!marker.contains("<b>"), "{marker}");
    }

    #[test]
    fn search_rows_carry_glyph_name_type_and_altitude() {
        let list = sample();
        let row = refuge_hit_markup(&list[0], false, "");
        assert!(row.contains(r#"data-refuge="way/220270171""#), "{row}");
        assert!(row.contains("<svg"), "{row}");
        assert!(row.contains("Refuge gardé"), "{row}");
        assert!(row.contains("2\u{202f}138\u{202f}m"), "{row}");
        assert!(!row.contains("is-active"), "{row}");
        let vall = refuge_hit_markup(&list[2], false, "2,4 km NE");
        assert!(vall.contains("Cabane non gardée · 2,4 km NE"), "{vall}");
        assert!(!vall.contains("hit-alt"), "{vall}");
    }

    #[test]
    fn kinds_have_distinct_icons_and_cabanes_hide_their_name() {
        let kinds = [
            RefugeKind::Garde,
            RefugeKind::NonGarde,
            RefugeKind::Gite,
            RefugeKind::Cabane,
        ];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert_ne!(a.icon_svg(), b.icon_svg());
            }
        }
        assert!(RefugeKind::Garde.icon_svg().contains("#E8C07A"));
        assert!(RefugeKind::NonGarde.icon_svg().contains("#D8D2C6"));
        assert!(RefugeKind::Gite.icon_svg().contains("#C4A574"));
        assert!(RefugeKind::Cabane.icon_svg().contains("#A8A296"));
        assert!(RefugeKind::Garde.shows_name());
        assert!(RefugeKind::Gite.shows_name());
        assert!(!RefugeKind::Cabane.shows_name());
        assert_eq!(RefugeKind::parse("non_garde"), Some(RefugeKind::NonGarde));
        assert_eq!(RefugeKind::parse("shelter"), None);
    }

    fn refuge_names(hits: &[PlaceHit<'_>]) -> Vec<String> {
        hits.iter()
            .filter_map(|hit| match hit {
                PlaceHit::Refuge(r) => Some(r.name.clone()),
                PlaceHit::Peak(_) => None,
            })
            .collect()
    }

    fn peak_names(hits: &[PlaceHit<'_>]) -> Vec<String> {
        hits.iter()
            .filter_map(|hit| match hit {
                PlaceHit::Peak(p) => Some(p.name_es.clone()),
                PlaceHit::Refuge(_) => None,
            })
            .collect()
    }

    fn catalogue() -> Vec<Peak> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/peaks.geojson");
        let text = std::fs::read_to_string(path).expect("peaks.geojson");
        peaks_from_geojson(&text).unwrap()
    }

    #[test]
    fn search_finds_refuges_without_accents_or_case() {
        let peaks = catalogue();
        let refuges = committed();
        let first = |q: &str| match search_places(&peaks, &refuges, q).first() {
            Some(PlaceHit::Refuge(r)) => r.name.clone(),
            other => panic!("{q}: {other:?}"),
        };
        assert_eq!(first("renclu"), "Refugio de la Renclusa");
        assert_eq!(first("RENCLUSA"), "Refugio de la Renclusa");
        assert_eq!(first("besurta"), "Abrigo de la Besurta");
        assert_eq!(first("artiga"), "Refugi dera Artiga de Lin");
        assert_eq!(first("venasque"), "Refuge de Vénasque");
        assert_eq!(first("Vénasque"), "Refuge de Vénasque");
        assert_eq!(first("llauset"), "Refugio Cap de Llauset");
        // An alias only (French name of the Renclusa).
        assert_eq!(first("rencluse"), "Refugio de la Renclusa");
        // A cabane comes after a summit of the same word (Tuca de Anglios).
        let anglios = search_places(&peaks, &refuges, "anglios");
        assert!(refuge_names(&anglios).contains(&"Refugi d'Angliós".to_string()));
        assert!(matches!(anglios[0], PlaceHit::Peak(p) if p.name_es == "Tuca de Anglios"));
        assert!(search_places(&peaks, &refuges, "   ").is_empty());
        assert!(search_places(&peaks, &refuges, "zzzz").is_empty());
    }

    #[test]
    fn summit_queries_keep_their_summits_in_order() {
        let peaks = catalogue();
        let refuges = committed();
        for query in ["aneto", "maladeta", "tempestades", "de", "pico", "tuc"] {
            let before: Vec<String> = search_peaks(&peaks, query)
                .iter()
                .map(|p| p.name_es.clone())
                .collect();
            let merged = search_places(&peaks, &refuges, query);
            assert!(merged.len() <= SEARCH_LIMIT, "{query}");
            let after = peak_names(&merged);
            assert_eq!(after, before[..after.len()], "{query}");
            if refuge_names(&merged).is_empty() {
                assert_eq!(after, before, "{query}");
            }
        }
        // No refuge carries these names: the summit lists are unchanged.
        for query in ["aneto", "maladeta", "tempestades"] {
            let merged = search_places(&peaks, &refuges, query);
            assert!(refuge_names(&merged).is_empty(), "{query}");
        }
        let aneto = search_places(&peaks, &refuges, "aneto");
        assert!(matches!(aneto[0], PlaceHit::Peak(p) if p.name_es == "Pico Aneto"));
    }

    #[test]
    fn word_prefix_matches_come_before_substrings_across_kinds() {
        let peaks = vec![Peak {
            id: 1,
            lon: 0.65,
            lat: 42.63,
            name_es: "Pico Xrenclu".into(),
            name_local: None,
            ele_osm: Some(3000.0),
            ele_uiaa: None,
            tier: Tier::B,
            catalog: false,
        }];
        let refuges = sample();
        let hits = search_places(&peaks, &refuges, "renclu");
        assert!(matches!(hits[0], PlaceHit::Refuge(_)), "{hits:?}");
        assert!(matches!(hits[1], PlaceHit::Peak(_)), "{hits:?}");
    }

    #[test]
    fn markers_show_only_on_screen_and_unoccluded() {
        let vp = (800.0, 600.0);
        assert!(marker_on_screen(Some((10.0, 10.0)), vp, 0.0));
        assert!(marker_on_screen(Some((-30.0, 610.0)), vp, MARKER_MARGIN_PX));
        assert!(!marker_on_screen(Some((-60.0, 10.0)), vp, MARKER_MARGIN_PX));
        assert!(!marker_on_screen(Some((900.0, 10.0)), vp, MARKER_MARGIN_PX));
        assert!(!marker_on_screen(None, vp, MARKER_MARGIN_PX));
        assert!(!marker_on_screen(Some((f32::NAN, 1.0)), vp, 0.0));
        assert!(marker_visible(true, false));
        assert!(!marker_visible(true, true));
        assert!(!marker_visible(false, false));
        assert!(!marker_visible(false, true));
    }

    #[test]
    fn ids_match_with_or_without_the_osm_type() {
        let renclusa = &sample()[0];
        assert!(renclusa.matches_id("way/220270171"));
        assert!(renclusa.matches_id("220270171"));
        assert!(!renclusa.matches_id("way/1"));
        assert_eq!(format_capacity(1), "1 place");
        assert_eq!(format_capacity(2), "2 places");
    }
}
