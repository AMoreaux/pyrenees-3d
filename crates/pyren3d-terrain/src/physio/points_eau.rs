//! Water points (US-29): the static extract
//! `crates/pyren3d-viewer/assets/water-points.geojson` built by
//! `tools/extract_water_points.py` from the OSM downloads of the bbox —
//! `natural=spring`, `amenity=drinking_water`, and the US-20 refuges whose
//! OSM element carries `drinking_water=yes`. Potability: a tap or
//! `drinking_water=yes` is potable; a spring without that tag carries
//! « potabilité non garantie » (the game still lets the runner fill up, the
//! help says so); `drinking_water=no` is excluded by the extractor.
//!
//! Rules (page US-29, parameters `hydratation.visible_m` and `remplir_m`):
//! visible in the Trail Réaliste within 500 m of the runner, « Remplir »
//! within 15 m; the US-27 filter « Point d'eau sur le parcours » keeps the
//! routes passing within 15 m of a point (any potability). No permanent
//! layer in the other modes. Data © OpenStreetMap contributors (ODbL).

use serde_json::Value;

/// The extract, served with the page.
pub const WATER_POINTS_URL: &str = "assets/water-points.geojson";

/// What the point is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterKind {
    /// `natural=spring`.
    Source,
    /// `amenity=drinking_water`.
    Robinet,
    /// A US-20 refuge with `drinking_water=yes`.
    Refuge,
}

impl WaterKind {
    pub fn key(self) -> &'static str {
        match self {
            WaterKind::Source => "source",
            WaterKind::Robinet => "robinet",
            WaterKind::Refuge => "refuge",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "source" => Some(WaterKind::Source),
            "robinet" => Some(WaterKind::Robinet),
            "refuge" => Some(WaterKind::Refuge),
            _ => None,
        }
    }

    /// « Source », « Point d'eau potable », « Refuge ».
    pub fn label(self) -> &'static str {
        match self {
            WaterKind::Source => "Source",
            WaterKind::Robinet => "Point d’eau potable",
            WaterKind::Refuge => "Refuge (eau potable)",
        }
    }
}

/// One water point of the extract.
#[derive(Clone, Debug, PartialEq)]
pub struct WaterPoint {
    /// `node/123`…
    pub id: String,
    pub kind: WaterKind,
    pub potable: bool,
    pub name: Option<String>,
    pub lon: f64,
    pub lat: f64,
}

impl WaterPoint {
    /// « Fuente de Coronas », else the kind.
    pub fn title(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| self.kind.label().to_string())
    }
}

/// Parses the extract; features without a point, an id or a known kind
/// are skipped. `Err` only when the text is not a FeatureCollection.
pub fn parse_water_points(text: &str) -> Result<Vec<WaterPoint>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("points d’eau : {e}"))?;
    let features = v
        .get("features")
        .and_then(Value::as_array)
        .ok_or("points d’eau : pas de « features »")?;
    Ok(features
        .iter()
        .filter_map(|f| {
            let props = f.get("properties")?;
            let c = f.get("geometry")?.get("coordinates")?.as_array()?;
            let (lon, lat) = (c.first()?.as_f64()?, c.get(1)?.as_f64()?);
            if !(lon.is_finite() && lat.is_finite()) {
                return None;
            }
            let kind = WaterKind::parse(props.get("kind")?.as_str()?)?;
            Some(WaterPoint {
                id: props.get("id")?.as_str()?.to_string(),
                kind,
                potable: props
                    .get("potable")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                name: props
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_string),
                lon,
                lat,
            })
        })
        .collect())
}

/// The nearest point to `p` (local metres), `(index, distance)`.
pub fn nearest(points: &[[f64; 2]], p: [f64; 2]) -> Option<(usize, f64)> {
    points
        .iter()
        .enumerate()
        .map(|(i, q)| (i, (q[0] - p[0]).hypot(q[1] - p[1])))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Every point within `radius` of `p`, nearest first.
pub fn within(points: &[[f64; 2]], p: [f64; 2], radius: f64) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = points
        .iter()
        .enumerate()
        .map(|(i, q)| (i, (q[0] - p[0]).hypot(q[1] - p[1])))
        .filter(|(_, d)| *d <= radius)
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

/// Distance from `p` to the segment `a`–`b`.
pub fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = vx * vx + vy * vy;
    let u = if len2 > 0.0 {
        (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a[0] + u * vx - p[0]).hypot(a[1] + u * vy - p[1])
}

/// Distance from `p` to a polyline (∞ when empty).
pub fn polyline_distance(line: &[[f64; 2]], p: [f64; 2]) -> f64 {
    match line {
        [] => f64::INFINITY,
        [a] => (a[0] - p[0]).hypot(a[1] - p[1]),
        _ => line
            .windows(2)
            .map(|w| segment_distance(p, w[0], w[1]))
            .fold(f64::INFINITY, f64::min),
    }
}

/// Water points along a route (US-27 filter and row).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteWater {
    pub points: u32,
    /// Of which « potabilité non garantie ».
    pub non_guaranteed: u32,
}

/// The points within `radius` of the route `line` (local metres), with a
/// bounding-box test first.
pub fn route_water(
    line: &[[f64; 2]],
    points: &[[f64; 2]],
    potable: &[bool],
    radius: f64,
) -> RouteWater {
    let mut out = RouteWater::default();
    if line.is_empty() {
        return out;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in line {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    for (i, q) in points.iter().enumerate() {
        if q[0] < x0 - radius || q[0] > x1 + radius || q[1] < y0 - radius || q[1] > y1 + radius {
            continue;
        }
        if polyline_distance(line, *q) <= radius {
            out.points += 1;
            if !potable.get(i).copied().unwrap_or(false) {
                out.non_guaranteed += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physio::params::Params;

    const FIXTURE: &str = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"id":"node/1","kind":"source","potable":false,"name":"Fuente de Coronas"},"geometry":{"type":"Point","coordinates":[0.52927,42.6498]}},
      {"type":"Feature","properties":{"id":"node/2","kind":"robinet","potable":true},"geometry":{"type":"Point","coordinates":[0.65032,42.66912]}},
      {"type":"Feature","properties":{"id":"way/3","kind":"refuge","potable":true,"name":"Refugio","refuge_id":"way/3"},"geometry":{"type":"Point","coordinates":[0.6508,42.6693]}},
      {"type":"Feature","properties":{"id":"node/4","kind":"source","potable":true,"name":"  "},"geometry":{"type":"Point","coordinates":[0.6,42.6]}},
      {"type":"Feature","properties":{"id":"node/5","kind":"lavoir","potable":true},"geometry":{"type":"Point","coordinates":[0.6,42.6]}},
      {"type":"Feature","properties":{"id":"node/6","kind":"source"},"geometry":null}
    ]}"#;

    #[test]
    fn parses_the_extract_with_potability() {
        let pts = parse_water_points(FIXTURE).unwrap();
        assert_eq!(pts.len(), 4, "unknown kind and missing geometry skipped");
        assert_eq!(pts[0].kind, WaterKind::Source);
        assert!(!pts[0].potable, "spring without the tag");
        assert_eq!(pts[0].title(), "Fuente de Coronas");
        assert!(pts[1].potable && pts[1].kind == WaterKind::Robinet);
        assert_eq!(pts[1].title(), "Point d’eau potable");
        assert_eq!(pts[2].kind, WaterKind::Refuge);
        assert!(
            pts[3].potable && pts[3].name.is_none(),
            "blank name dropped"
        );
        assert_eq!((pts[1].lon, pts[1].lat), (0.65032, 42.66912));
        assert!(parse_water_points("nope").is_err());
        assert!(parse_water_points("{}").is_err());
    }

    #[test]
    fn visible_within_500_m_and_refill_within_15_m() {
        let h = &Params::v1().hydratation;
        let pts = [[0.0, 0.0], [10.0, 0.0], [400.0, 300.0], [600.0, 0.0]];
        let runner = [0.0, 5.0];
        let seen = within(&pts, runner, h.visible_m);
        assert_eq!(
            seen.iter().map(|x| x.0).collect::<Vec<_>>(),
            vec![0, 1, 2],
            "nearest first, 600 m out"
        );
        let (i, d) = nearest(&pts, runner).unwrap();
        assert_eq!((i, d), (0, 5.0));
        assert!(d <= h.remplir_m);
        assert_eq!(within(&pts, [0.0, 16.0], h.remplir_m).len(), 0);
        assert_eq!(within(&pts, [0.0, 15.0], h.remplir_m).len(), 1);
        assert!(nearest(&[], runner).is_none());
    }

    #[test]
    fn route_water_counts_points_within_15_m_of_the_route() {
        let line = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]];
        let pts = [
            [50.0, 14.0],
            [50.0, 16.0],
            [115.0, 50.0],
            [100.0, 115.0],
            [-500.0, 0.0],
        ];
        let potable = [true, true, false, true, true];
        let w = route_water(&line, &pts, &potable, 15.0);
        assert_eq!(
            w,
            RouteWater {
                points: 3,
                non_guaranteed: 1
            }
        );
        assert_eq!(
            route_water(&[], &pts, &potable, 15.0),
            RouteWater::default()
        );
        assert!(
            (segment_distance([5.0, 5.0], [0.0, 0.0], [0.0, 0.0]) - 50f64.sqrt()).abs() < 1e-12
        );
        assert_eq!(polyline_distance(&[[1.0, 1.0]], [1.0, 4.0]), 3.0);
    }
}
