//! Peak catalogue for the Maladeta bbox.
//!
//! Spanish names come from OSM `name:es`, falling back to `name`. The line
//! underneath is the local Aragonese or Catalan name (`name:an`, then
//! `name:ca`, then a `name` that differs). The 15 summits of the product
//! catalogue use the names fixed by the visual spec, and their displayed
//! altitude is the UIAA figure when it disagrees with OSM.

use serde_json::{json, Map, Value};

/// UIAA zone 9 (Maladeta–Aneto), as published by the UIAA:
/// <https://www.theuiaa.org/3000-pyrenees/> (bulletin of December 1995,
/// Jean Buyse). Metres.
struct CatalogEntry {
    id: u64,
    spanish: &'static str,
    local: Option<&'static str>,
    uiaa: f64,
}

const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: 4_252_339_778,
        spanish: "Pico Aneto",
        local: Some("Tuca d'Aneto"),
        uiaa: 3404.0,
    },
    CatalogEntry {
        id: 1_250_020_206,
        spanish: "Punta de Astorg",
        local: Some("Punta d'Astorg"),
        uiaa: 3355.0,
    },
    CatalogEntry {
        id: 255_545_541,
        spanish: "Pico Maldito",
        local: None,
        uiaa: 3350.0,
    },
    CatalogEntry {
        id: 5_003_473_125,
        spanish: "Espalda de Aneto",
        local: Some("Esquena de l'Aneto"),
        uiaa: 3350.0,
    },
    CatalogEntry {
        id: 1_250_020_531,
        spanish: "Pico del Medio",
        local: Some("Tuca d'el Mich"),
        uiaa: 3346.0,
    },
    CatalogEntry {
        id: 623_866_300,
        spanish: "Pico de la Maladeta",
        local: Some("Tuca de la Maladeta"),
        uiaa: 3308.0,
    },
    CatalogEntry {
        id: 623_866_271,
        spanish: "Pico de Coronas",
        local: Some("Tuca de Corones"),
        uiaa: 3293.0,
    },
    CatalogEntry {
        id: 255_545_807,
        spanish: "Pico de Tempestades",
        local: Some("Tuca de Tempestats"),
        uiaa: 3290.0,
    },
    CatalogEntry {
        id: 255_545_818,
        spanish: "Margalida",
        local: Some("Tuca d'el Cabo de Barrancs"),
        uiaa: 3241.0,
    },
    CatalogEntry {
        id: 626_949_753,
        spanish: "Pico de Russell",
        local: Some("Tuca d'el Cap de la Vall"),
        uiaa: 3205.0,
    },
    CatalogEntry {
        id: 3_208_807_850,
        spanish: "Diente de Alba",
        local: Some("Dien d'Alba"),
        uiaa: 3136.0,
    },
    CatalogEntry {
        id: 2_411_007_271,
        spanish: "Pico del Alba",
        local: Some("Tuca d'Alba"),
        uiaa: 3118.0,
    },
    CatalogEntry {
        id: 1_250_040_083,
        spanish: "Tuca de Vallibierna",
        local: Some("Roca Bllanca"),
        uiaa: 3067.0,
    },
    CatalogEntry {
        id: 3_429_961_790,
        spanish: "Tuca de Culebras",
        local: Some("Tuca de Culebres"),
        uiaa: 3062.0,
    },
    CatalogEntry {
        id: 255_545_933,
        spanish: "Tuc de Mulleres",
        local: Some("Tuc de Molières"),
        uiaa: 3010.0,
    },
];

const ANETO: u64 = 4_252_339_778;
const MALADETA: u64 = 623_866_300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Aneto and Maladeta: labelled at any distance.
    A,
    /// Other catalogue summits at or above 3 250 m UIAA. Labelled within 9 km.
    B,
    /// The rest of the catalogue. Labelled within 5 km.
    C,
    /// Every other `natural=peak` in the bbox. A dot within 2 km, a name on hover.
    D,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::A => "A",
            Tier::B => "B",
            Tier::C => "C",
            Tier::D => "D",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "A" => Some(Tier::A),
            "B" => Some(Tier::B),
            "C" => Some(Tier::C),
            "D" => Some(Tier::D),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peak {
    pub id: u64,
    pub lon: f64,
    pub lat: f64,
    pub name_es: String,
    pub name_local: Option<String>,
    pub ele_osm: Option<f64>,
    pub ele_uiaa: Option<f64>,
    pub tier: Tier,
    pub catalog: bool,
}

impl Peak {
    /// UIAA wins. Summits outside the 1995 list keep the OSM `ele`.
    pub fn display_altitude_m(&self) -> Option<f64> {
        self.ele_uiaa.or(self.ele_osm)
    }

    pub fn altitude_source(&self) -> Option<&'static str> {
        if self.ele_uiaa.is_some() {
            Some("uiaa")
        } else if self.ele_osm.is_some() {
            Some("osm")
        } else {
            None
        }
    }

    pub fn format_altitude(&self) -> Option<String> {
        self.display_altitude_m().map(format_metres)
    }
}

pub fn tier_of(id: u64, uiaa_m: Option<f64>) -> Tier {
    if id == ANETO || id == MALADETA {
        return Tier::A;
    }
    if let Some(entry) = catalog(id) {
        if entry.uiaa >= 3250.0 {
            Tier::B
        } else {
            Tier::C
        }
    } else if uiaa_m.is_some() {
        Tier::D
    } else {
        Tier::D
    }
}

fn catalog(id: u64) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|e| e.id == id)
}

/// French typography: narrow no-break space as the thousands separator,
/// comma as the decimal mark, and the unit stuck to the number.
pub fn format_metres(metres: f64) -> String {
    let tenths = (metres * 10.0).round() as i64;
    let whole = tenths / 10;
    let frac = tenths.abs() % 10;
    if frac == 0 {
        format!("{}\u{202f}m", group_thousands(whole))
    } else {
        format!("{},{frac}\u{202f}m", group_thousands(whole))
    }
}

fn group_thousands(n: i64) -> String {
    let neg = n < 0;
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    let mut s: String = out.chars().rev().collect();
    if neg {
        s.insert(0, '-');
    }
    s
}

pub fn peaks_from_overpass(json_text: &str) -> Result<Vec<Peak>, String> {
    let root: Value = serde_json::from_str(json_text).map_err(|e| format!("overpass json: {e}"))?;
    let elements = root
        .get("elements")
        .and_then(|v| v.as_array())
        .ok_or("overpass json has no elements")?;
    let mut peaks = Vec::new();
    for el in elements {
        if el.get("type").and_then(|v| v.as_str()) != Some("node") {
            continue;
        }
        let tags = el.get("tags").and_then(|v| v.as_object());
        let Some(tags) = tags else { continue };
        if tags.get("natural").and_then(|v| v.as_str()) != Some("peak") {
            continue;
        }
        let id = el
            .get("id")
            .and_then(|v| v.as_u64())
            .ok_or("peak without id")?;
        let lon = el
            .get("lon")
            .and_then(|v| v.as_f64())
            .ok_or("peak without lon")?;
        let lat = el
            .get("lat")
            .and_then(|v| v.as_f64())
            .ok_or("peak without lat")?;
        if !(0.50..=0.73).contains(&lon) || !(42.57..=42.71).contains(&lat) {
            continue;
        }
        let ele_osm = tags.get("ele").and_then(|v| v.as_str()).and_then(parse_ele);
        let (name_es, name_local, ele_uiaa, catalog_peak) = if let Some(entry) = catalog(id) {
            (
                entry.spanish.to_string(),
                entry.local.map(str::to_string),
                Some(entry.uiaa),
                true,
            )
        } else {
            let (spanish, local) = resolve_generic(tags);
            (spanish, local, None, false)
        };
        peaks.push(Peak {
            id,
            lon,
            lat,
            name_es,
            name_local,
            ele_osm,
            ele_uiaa,
            tier: tier_of(id, ele_uiaa),
            catalog: catalog_peak,
        });
    }
    peaks.sort_by(|a, b| {
        b.display_altitude_m()
            .partial_cmp(&a.display_altitude_m())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });
    Ok(peaks)
}

fn resolve_generic(tags: &Map<String, Value>) -> (String, Option<String>) {
    let name = tag_str(tags, "name");
    let name_es = tag_str(tags, "name:es");
    let spanish = if !name_es.is_empty() {
        name_es
    } else {
        name.clone()
    };
    if spanish.is_empty() {
        return (String::new(), None);
    }
    let local = ["name:an", "name:ca", "name"].iter().find_map(|key| {
        let raw = tag_str(tags, key);
        first_distinct(&raw, &spanish)
    });
    (spanish, local)
}

fn tag_str(tags: &Map<String, Value>, key: &str) -> String {
    tags.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn first_distinct(raw: &str, spanish: &str) -> Option<String> {
    for part in raw.split('/') {
        let part = part.trim();
        if !part.is_empty() && !same_name(part, spanish) {
            return Some(part.to_string());
        }
    }
    None
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn parse_ele(raw: &str) -> Option<f64> {
    let s = raw.trim().replace(',', ".");
    let bytes = s.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let start = i;
    let mut dot = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            i += 1;
        } else if bytes[i] == b'.' && !dot {
            dot = true;
            i += 1;
        } else {
            break;
        }
    }
    if i == start {
        return None;
    }
    s[start..i].parse().ok()
}

pub fn peaks_to_geojson(peaks: &[Peak]) -> String {
    let features: Vec<Value> = peaks
        .iter()
        .map(|p| {
            json!({
                "type": "Feature",
                "id": p.id,
                "geometry": {
                    "type": "Point",
                    "coordinates": [round6(p.lon), round6(p.lat)],
                },
                "properties": {
                    "name_es": p.name_es,
                    "name_local": p.name_local,
                    "ele_osm": p.ele_osm,
                    "ele_uiaa": p.ele_uiaa,
                    "ele_display": p.display_altitude_m(),
                    "ele_source": p.altitude_source(),
                    "tier": p.tier.as_str(),
                    "catalog": p.catalog,
                }
            })
        })
        .collect();
    let root = json!({
        "type": "FeatureCollection",
        "bbox": [0.50, 42.57, 0.73, 42.71],
        "pyren3d": {
            "retrieved": "2026-12-01",
            "query": "node[natural=peak](42.57,0.50,42.71,0.73)",
            "license": "ODbL-1.0",
            "attribution": "© OpenStreetMap contributors",
            "altitude": "UIAA 1995 zone 9 (https://www.theuiaa.org/3000-pyrenees/) wins for the 15 catalogue summits; other summits use OSM ele"
        },
        "features": features,
    });
    serde_json::to_string_pretty(&root).expect("geojson")
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

pub fn peaks_from_geojson(json_text: &str) -> Result<Vec<Peak>, String> {
    let root: Value = serde_json::from_str(json_text).map_err(|e| format!("geojson: {e}"))?;
    let features = root
        .get("features")
        .and_then(|v| v.as_array())
        .ok_or("geojson has no features")?;
    let mut peaks = Vec::with_capacity(features.len());
    for f in features {
        let id = f
            .get("id")
            .and_then(|v| v.as_u64())
            .ok_or("feature without id")?;
        let coords = f
            .pointer("/geometry/coordinates")
            .and_then(|v| v.as_array())
            .ok_or("feature without coordinates")?;
        let lon = coords.first().and_then(|v| v.as_f64()).ok_or("bad lon")?;
        let lat = coords.get(1).and_then(|v| v.as_f64()).ok_or("bad lat")?;
        let props = f
            .get("properties")
            .and_then(|v| v.as_object())
            .ok_or("no properties")?;
        let name_es = props
            .get("name_es")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let name_local = props
            .get("name_local")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let ele_osm = props.get("ele_osm").and_then(|v| v.as_f64());
        let ele_uiaa = props.get("ele_uiaa").and_then(|v| v.as_f64());
        let tier = props
            .get("tier")
            .and_then(|v| v.as_str())
            .and_then(Tier::parse)
            .unwrap_or_else(|| tier_of(id, ele_uiaa));
        let catalog = props
            .get("catalog")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        peaks.push(Peak {
            id,
            lon,
            lat,
            name_es,
            name_local,
            ele_osm,
            ele_uiaa,
            tier,
            catalog,
        });
    }
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uiaa_wins_and_is_grouped_the_french_way() {
        let aneto = Peak {
            id: ANETO,
            lon: 0.0,
            lat: 0.0,
            name_es: "Pico Aneto".into(),
            name_local: Some("Tuca d'Aneto".into()),
            ele_osm: Some(3404.0),
            ele_uiaa: Some(3404.0),
            tier: Tier::A,
            catalog: true,
        };
        assert_eq!(aneto.display_altitude_m(), Some(3404.0));
        assert_eq!(aneto.altitude_source(), Some("uiaa"));
        assert_eq!(
            aneto.format_altitude().as_deref(),
            Some("3\u{202f}404\u{202f}m")
        );

        let margalida = Peak {
            id: 255_545_818,
            lon: 0.0,
            lat: 0.0,
            name_es: "Margalida".into(),
            name_local: None,
            ele_osm: Some(3251.0),
            ele_uiaa: Some(3241.0),
            tier: Tier::C,
            catalog: true,
        };
        assert_eq!(margalida.display_altitude_m(), Some(3241.0));
        assert_eq!(format_metres(3010.1), "3\u{202f}010,1\u{202f}m");
    }

    #[test]
    fn osm_is_kept_when_there_is_no_uiaa_figure() {
        let peak = Peak {
            id: 1,
            lon: 0.0,
            lat: 0.0,
            name_es: "Aguja".into(),
            name_local: None,
            ele_osm: Some(2804.0),
            ele_uiaa: None,
            tier: Tier::D,
            catalog: false,
        };
        assert_eq!(peak.display_altitude_m(), Some(2804.0));
        assert_eq!(peak.altitude_source(), Some("osm"));
    }

    #[test]
    fn tiers_follow_the_catalogue_not_raw_altitude() {
        assert_eq!(tier_of(ANETO, Some(3404.0)), Tier::A);
        assert_eq!(tier_of(MALADETA, Some(3308.0)), Tier::A);
        assert_eq!(tier_of(1_250_020_206, Some(3355.0)), Tier::B);
        assert_eq!(tier_of(255_545_818, Some(3241.0)), Tier::C);
        assert_eq!(tier_of(5_003_473_130, None), Tier::D);
    }

    #[test]
    fn overpass_snapshot_resolves_the_fifteen_summits() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/sources/overpass-natural-peak-2026-12-01.json"
        );
        let text = std::fs::read_to_string(path).expect("overpass snapshot");
        let peaks = peaks_from_overpass(&text).unwrap();
        assert!(peaks.len() > 100, "the bbox holds the secondary peaks too");
        assert_eq!(peaks.iter().filter(|p| p.catalog).count(), 15);

        let aneto = peaks.iter().find(|p| p.id == ANETO).unwrap();
        assert_eq!(aneto.name_es, "Pico Aneto");
        assert_eq!(aneto.name_local.as_deref(), Some("Tuca d'Aneto"));
        assert_eq!(aneto.ele_osm, Some(3404.0));
        assert_eq!(aneto.ele_uiaa, Some(3404.0));
        assert_eq!(aneto.tier, Tier::A);
        assert!((aneto.lat - 42.63115).abs() < 1e-5);
        assert!((aneto.lon - 0.65665).abs() < 1e-5);

        let maldito = peaks.iter().find(|p| p.id == 255_545_541).unwrap();
        assert_eq!(maldito.name_es, "Pico Maldito");
        assert_eq!(maldito.name_local, None);
        assert_eq!(maldito.ele_uiaa, Some(3350.0));
        assert_eq!(maldito.ele_osm, Some(3354.0));

        let culebras = peaks.iter().find(|p| p.id == 3_429_961_790).unwrap();
        assert_eq!(culebras.name_es, "Tuca de Culebras");
        assert_eq!(culebras.name_local.as_deref(), Some("Tuca de Culebres"));

        let mulleres = peaks.iter().find(|p| p.id == 255_545_933).unwrap();
        assert_eq!(mulleres.name_local.as_deref(), Some("Tuc de Molières"));
        assert_eq!(mulleres.display_altitude_m(), Some(3010.0));

        let maladeta = peaks.iter().find(|p| p.id == MALADETA).unwrap();
        assert_eq!(maladeta.tier, Tier::A);
        assert_eq!(maladeta.ele_uiaa, Some(3308.0));
        assert_eq!(maladeta.ele_osm, Some(3312.0));

        let margalida = peaks.iter().find(|p| p.id == 255_545_818).unwrap();
        assert_eq!(margalida.tier, Tier::C);

        let daviu = peaks.iter().find(|p| p.id == 5_003_473_130).unwrap();
        assert_eq!(daviu.tier, Tier::D);
        assert!(!daviu.catalog);

        let json = peaks_to_geojson(&peaks);
        let back = peaks_from_geojson(&json).unwrap();
        assert_eq!(back.len(), peaks.len());
        assert_eq!(
            back.iter().find(|p| p.id == ANETO).unwrap().name_local,
            aneto.name_local
        );
    }
}
