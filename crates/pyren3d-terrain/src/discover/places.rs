//! Starts and destinations of the discovery: refuges (US-20), summits (the
//! peaks catalogue), and the small OSM extract `discover-places.geojson`
//! (`tools/extract_discover_places.py`): named cols, parkings and named
//! lakes (with their simplified outline).

use serde::Deserialize;

use crate::peaks::Peak;
use crate::refuges::Refuge;
use crate::search::fold_name;

/// The extract, relative to the page (copied by Trunk's `copy-dir assets`).
pub const DISCOVER_PLACES_URL: &str = "assets/discover-places.geojson";

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PlaceKind {
    Refuge,
    Parking,
    Peak,
    Lake,
    Col,
}

impl PlaceKind {
    pub fn key(self) -> &'static str {
        match self {
            PlaceKind::Refuge => "refuge",
            PlaceKind::Parking => "parking",
            PlaceKind::Peak => "sommet",
            PlaceKind::Lake => "lac",
            PlaceKind::Col => "col",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "refuge" => Some(PlaceKind::Refuge),
            "parking" => Some(PlaceKind::Parking),
            "sommet" | "peak" => Some(PlaceKind::Peak),
            "lac" | "lake" => Some(PlaceKind::Lake),
            "col" => Some(PlaceKind::Col),
            _ => None,
        }
    }

    /// « Sommet », « Lac »…
    pub fn label(self) -> &'static str {
        match self {
            PlaceKind::Refuge => "Refuge",
            PlaceKind::Parking => "Parking",
            PlaceKind::Peak => "Sommet",
            PlaceKind::Lake => "Lac",
            PlaceKind::Col => "Col",
        }
    }

    /// A start of the page (« refuge, parking, position actuelle »).
    pub fn is_start(self) -> bool {
        matches!(self, PlaceKind::Refuge | PlaceKind::Parking)
    }

    /// A destination of the page (« sommet, lac, refuge, col »).
    pub fn is_destination(self) -> bool {
        !matches!(self, PlaceKind::Parking)
    }

    /// Farthest a place may be from the trail graph to be anchored on it,
    /// metres (designer choice, documented in `docs/decouverte.md`). Huts
    /// and car parks sit a little off the path; a summit, a col or a lake
    /// shore must be on it or almost.
    pub fn anchor_radius_m(self) -> f64 {
        match self {
            PlaceKind::Refuge | PlaceKind::Parking => 300.0,
            PlaceKind::Peak | PlaceKind::Col => 150.0,
            PlaceKind::Lake => 150.0,
        }
    }
}

/// One place, in lon/lat.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Stable id: `refuge:way/220270171`, `sommet:123`, `col:node/42`…
    pub id: String,
    pub kind: PlaceKind,
    pub name: String,
    pub lon: f64,
    pub lat: f64,
    pub altitude_m: Option<f64>,
    /// Lakes: outer rings (lon/lat), else empty.
    pub outline: Vec<Vec<(f64, f64)>>,
}

#[derive(Deserialize)]
struct RawCollection {
    features: Vec<RawFeature>,
}

#[derive(Deserialize)]
struct RawFeature {
    properties: RawProps,
    #[serde(default)]
    geometry: Option<RawGeometry>,
}

#[derive(Deserialize)]
struct RawProps {
    kind: String,
    #[serde(default)]
    osm_type: String,
    #[serde(default)]
    osm_id: u64,
    #[serde(default)]
    name: Option<String>,
    lon: f64,
    lat: f64,
}

#[derive(Deserialize)]
struct RawGeometry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    coordinates: serde_json::Value,
}

fn ring_of(value: &serde_json::Value) -> Vec<(f64, f64)> {
    value
        .as_array()
        .map(|points| {
            points
                .iter()
                .filter_map(|p| {
                    let p = p.as_array()?;
                    Some((p.first()?.as_f64()?, p.get(1)?.as_f64()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parses `discover-places.geojson`. Unknown kinds are skipped; unnamed
/// parkings are kept with an empty name (see [`name_parkings`]).
pub fn parse_discover_places(text: &str) -> Result<Vec<Place>, String> {
    let raw: RawCollection =
        serde_json::from_str(text).map_err(|err| format!("discover places: {err}"))?;
    let mut out = Vec::new();
    for f in raw.features {
        let p = f.properties;
        let kind = match p.kind.as_str() {
            "col" => PlaceKind::Col,
            "parking" => PlaceKind::Parking,
            "lake" => PlaceKind::Lake,
            _ => continue,
        };
        if !(p.lon.is_finite() && p.lat.is_finite()) {
            continue;
        }
        let name = p.name.unwrap_or_default().trim().to_string();
        if name.is_empty() && kind != PlaceKind::Parking {
            continue;
        }
        let outline = match &f.geometry {
            Some(g) if g.kind == "MultiLineString" => g
                .coordinates
                .as_array()
                .map(|rings| rings.iter().map(ring_of).filter(|r| r.len() >= 2).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        out.push(Place {
            id: format!("{}:{}/{}", kind.key(), p.osm_type, p.osm_id),
            kind,
            name,
            lon: p.lon,
            lat: p.lat,
            altitude_m: None,
            outline,
        });
    }
    Ok(out)
}

/// The refuges of US-20 as places.
pub fn places_from_refuges(refuges: &[Refuge]) -> Vec<Place> {
    refuges
        .iter()
        .map(|r| Place {
            id: format!("refuge:{}", r.id),
            kind: PlaceKind::Refuge,
            name: r.name.clone(),
            lon: r.lon,
            lat: r.lat,
            altitude_m: r.altitude_m.as_ref().map(|a| a.value),
            outline: Vec::new(),
        })
        .collect()
}

/// The named summits of the catalogue as places.
pub fn places_from_peaks(peaks: &[Peak]) -> Vec<Place> {
    peaks
        .iter()
        .filter(|p| !p.name_es.trim().is_empty())
        .map(|p| Place {
            id: format!("sommet:{}", p.id),
            kind: PlaceKind::Peak,
            name: p.name_es.clone(),
            lon: p.lon,
            lat: p.lat,
            altitude_m: p.display_altitude_m(),
            outline: Vec::new(),
        })
        .collect()
}

/// Rough ground distance between two lon/lat points, metres (equirectangular,
/// fine at the scale of the massif).
pub fn approx_distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let lat0 = (0.5 * (a.1 + b.1)).to_radians();
    let dx = (b.0 - a.0) * 111_320.0 * lat0.cos();
    let dy = (b.1 - a.1) * 111_320.0;
    dx.hypot(dy)
}

/// Gives unnamed parkings a name: « Parking · près de <nearest named
/// refuge, lake or col within 3 km> », else « Parking ». A named parking
/// keeps its name.
pub fn name_parkings(places: &mut [Place]) {
    const NEAR_M: f64 = 3_000.0;
    let named: Vec<(String, (f64, f64))> = places
        .iter()
        .filter(|p| {
            matches!(p.kind, PlaceKind::Refuge | PlaceKind::Lake | PlaceKind::Col)
                && !p.name.is_empty()
        })
        .map(|p| (p.name.clone(), (p.lon, p.lat)))
        .collect();
    for p in places
        .iter_mut()
        .filter(|p| p.kind == PlaceKind::Parking && p.name.is_empty())
    {
        let near = named
            .iter()
            .map(|(name, at)| (approx_distance_m((p.lon, p.lat), *at), name))
            .filter(|(d, _)| *d <= NEAR_M)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        p.name = match near {
            Some((_, name)) => format!("Parking · près de {name}"),
            None => "Parking".to_string(),
        };
    }
}

/// The place whose id is `key`, else the first whose folded name contains
/// the folded `key` (for the debug hooks: `"Renclusa"`).
pub fn find_place(places: &[Place], key: &str) -> Option<usize> {
    if let Some(i) = places.iter().position(|p| p.id == key) {
        return Some(i);
    }
    let folded = fold_name(key.trim());
    if folded.is_empty() {
        return None;
    }
    places
        .iter()
        .position(|p| fold_name(&p.name).contains(&folded))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"kind":"col","osm_type":"node","osm_id":1,"name":"Collado de Cregüeña","lon":0.64,"lat":42.63},"geometry":{"type":"Point","coordinates":[0.64,42.63]}},
      {"type":"Feature","properties":{"kind":"col","osm_type":"node","osm_id":2,"lon":0.64,"lat":42.63},"geometry":{"type":"Point","coordinates":[0.64,42.63]}},
      {"type":"Feature","properties":{"kind":"parking","osm_type":"way","osm_id":3,"lon":0.6405,"lat":42.6305},"geometry":{"type":"Point","coordinates":[0.6405,42.6305]}},
      {"type":"Feature","properties":{"kind":"parking","osm_type":"way","osm_id":4,"name":"Parking Llanos del Hospital","lon":0.6,"lat":42.6},"geometry":{"type":"Point","coordinates":[0.6,42.6]}},
      {"type":"Feature","properties":{"kind":"parking","osm_type":"node","osm_id":5,"lon":0.9,"lat":42.9},"geometry":{"type":"Point","coordinates":[0.9,42.9]}},
      {"type":"Feature","properties":{"kind":"lake","osm_type":"way","osm_id":6,"name":"Ibón de Cregüeña","lon":0.65,"lat":42.64},
       "geometry":{"type":"MultiLineString","coordinates":[[[0.649,42.639],[0.651,42.639],[0.651,42.641],[0.649,42.639]]]}},
      {"type":"Feature","properties":{"kind":"other","osm_type":"node","osm_id":7,"name":"x","lon":0.6,"lat":42.6}}
    ]}"#;

    #[test]
    fn parses_cols_parkings_and_lakes() {
        let mut places = parse_discover_places(SAMPLE).expect("parses");
        // The unnamed col and the unknown kind are skipped.
        assert_eq!(places.len(), 5);
        assert_eq!(places[0].kind, PlaceKind::Col);
        assert_eq!(places[0].id, "col:node/1");
        assert_eq!(places[1].name, "");
        let lake = places.iter().find(|p| p.kind == PlaceKind::Lake).unwrap();
        assert_eq!(lake.outline.len(), 1);
        assert_eq!(lake.outline[0].len(), 4);
        name_parkings(&mut places);
        assert_eq!(places[1].name, "Parking · près de Collado de Cregüeña");
        assert_eq!(places[2].name, "Parking Llanos del Hospital");
        assert_eq!(places[3].name, "Parking");
        assert!(parse_discover_places("[").is_err());
    }

    #[test]
    fn kinds_keys_starts_and_destinations() {
        for kind in [
            PlaceKind::Refuge,
            PlaceKind::Parking,
            PlaceKind::Peak,
            PlaceKind::Lake,
            PlaceKind::Col,
        ] {
            assert_eq!(PlaceKind::from_key(kind.key()), Some(kind));
        }
        assert!(PlaceKind::Refuge.is_start() && PlaceKind::Parking.is_start());
        assert!(!PlaceKind::Peak.is_start());
        assert!(!PlaceKind::Parking.is_destination());
        assert!(PlaceKind::Lake.is_destination() && PlaceKind::Refuge.is_destination());
    }

    #[test]
    fn find_place_by_id_or_folded_name() {
        let places = parse_discover_places(SAMPLE).expect("parses");
        assert_eq!(find_place(&places, "lac:way/6"), Some(4));
        assert_eq!(find_place(&places, "cregueña"), Some(0));
        assert_eq!(find_place(&places, "IBON"), Some(4));
        assert_eq!(find_place(&places, "nowhere"), None);
    }

    #[test]
    fn the_committed_extract_parses() {
        let text = include_str!("../../../pyren3d-viewer/assets/discover-places.geojson");
        let places = parse_discover_places(text).expect("extract parses");
        let count = |k| places.iter().filter(|p| p.kind == k).count();
        assert_eq!(count(PlaceKind::Col), 75);
        assert_eq!(count(PlaceKind::Parking), 88);
        assert_eq!(count(PlaceKind::Lake), 83);
        assert!(places.iter().any(|p| p.name == "Ibón de Cregüeña"));
    }
}
