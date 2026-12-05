//! OpenStreetMap areas (US-21, decision 29): water and glacier outlines,
//! scree, bare rock and forest polygons, and the road and track centre lines
//! that `trails.geojson` does not already hold.
//!
//! The static extract `assets/osm-areas.geojson` is fetched with the US-19
//! trails, in the same batch and under the same ODbL credit. US-21 uses it
//! for the lake exclusions, « no névé on a glacier » and the OSM sub-type
//! (scree or rock, forest); US-22 reuses [`OsmAreas`] (stop at the shore,
//! glacier × 0.7) without a second load.
//!
//! Polygons keep their holes: a point is inside when it crosses an odd
//! number of the polygon's rings (outer and inner together). Queries run in
//! local metres through a bucket index.

use std::collections::HashMap;

use serde::Deserialize;

use crate::LocalProjection;

/// The extract, relative to the page (copied by Trunk's `copy-dir assets`).
pub const OSM_AREAS_URL: &str = "assets/osm-areas.geojson";
/// Bucket of the spatial index, metres.
const BUCKET_M: f64 = 256.0;

/// What an OSM polygon is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AreaKind {
    /// `natural=water` (lakes, reservoirs, ponds…).
    Water,
    Glacier,
    Scree,
    BareRock,
    /// `landuse=forest`.
    Forest,
    /// `natural=wood`.
    Wood,
}

impl AreaKind {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "water" => AreaKind::Water,
            "glacier" => AreaKind::Glacier,
            "scree" => AreaKind::Scree,
            "bare_rock" => AreaKind::BareRock,
            "forest" => AreaKind::Forest,
            "wood" => AreaKind::Wood,
            _ => return None,
        })
    }
}

/// One polygon (a multipolygon gives one per outer ring), lon/lat degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaPolygon {
    pub osm_id: u64,
    pub kind: AreaKind,
    pub name: Option<String>,
    /// Outer ring first, then its holes. Closed or not.
    pub rings: Vec<Vec<(f64, f64)>>,
}

/// A road or track centre line, lon/lat degrees.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadLine {
    pub osm_id: u64,
    pub highway: String,
    pub coords: Vec<(f64, f64)>,
}

/// The parsed extract.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OsmAreasExtract {
    pub polygons: Vec<AreaPolygon>,
    pub roads: Vec<RoadLine>,
}

#[derive(Deserialize)]
struct RawCollection {
    features: Vec<RawFeature>,
}

#[derive(Deserialize)]
struct RawFeature {
    #[serde(default)]
    properties: RawProperties,
    geometry: Option<RawGeometry>,
}

#[derive(Default, Deserialize)]
struct RawProperties {
    #[serde(default)]
    osm_id: u64,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    highway: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawGeometry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    coordinates: serde_json::Value,
}

fn positions(value: &serde_json::Value) -> Option<Vec<(f64, f64)>> {
    let out: Vec<(f64, f64)> = value
        .as_array()?
        .iter()
        .filter_map(|p| {
            let p = p.as_array()?;
            let (x, y) = (p.first()?.as_f64()?, p.get(1)?.as_f64()?);
            (x.is_finite() && y.is_finite()).then_some((x, y))
        })
        .collect();
    Some(out)
}

fn polygon_rings(value: &serde_json::Value) -> Option<Vec<Vec<(f64, f64)>>> {
    let rings: Vec<Vec<(f64, f64)>> = value
        .as_array()?
        .iter()
        .filter_map(positions)
        .filter(|ring| ring.len() >= 3)
        .collect();
    (!rings.is_empty()).then_some(rings)
}

/// Parses the extract. Unknown kinds and broken geometries are skipped;
/// JSON that is not a FeatureCollection is an error.
pub fn parse_osm_areas(text: &str) -> Result<OsmAreasExtract, String> {
    let raw: RawCollection =
        serde_json::from_str(text).map_err(|err| format!("OSM areas GeoJSON: {err}"))?;
    let mut out = OsmAreasExtract::default();
    for feature in raw.features {
        let Some(geometry) = feature.geometry else {
            continue;
        };
        let props = feature.properties;
        let kind_text = props.kind.unwrap_or_default();
        if kind_text == "road" {
            if geometry.kind != "LineString" {
                continue;
            }
            if let Some(coords) = positions(&geometry.coordinates).filter(|c| c.len() >= 2) {
                out.roads.push(RoadLine {
                    osm_id: props.osm_id,
                    highway: props.highway.unwrap_or_default(),
                    coords,
                });
            }
            continue;
        }
        let Some(kind) = AreaKind::parse(&kind_text) else {
            continue;
        };
        let polygons: Vec<Vec<Vec<(f64, f64)>>> = match geometry.kind.as_str() {
            "Polygon" => polygon_rings(&geometry.coordinates).into_iter().collect(),
            "MultiPolygon" => geometry
                .coordinates
                .as_array()
                .map(|polys| polys.iter().filter_map(polygon_rings).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        for rings in polygons {
            out.polygons.push(AreaPolygon {
                osm_id: props.osm_id,
                kind,
                name: props.name.clone().filter(|n| !n.trim().is_empty()),
                rings,
            });
        }
    }
    Ok(out)
}

/// A polygon in local metres (x east, y north).
#[derive(Clone, Debug)]
pub struct LocalPolygon {
    pub osm_id: u64,
    pub kind: AreaKind,
    pub rings: Vec<Vec<[f64; 2]>>,
    pub min: [f64; 2],
    pub max: [f64; 2],
}

impl LocalPolygon {
    /// Even-odd over every ring: holes are outside.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        if x < self.min[0] || y < self.min[1] || x > self.max[0] || y > self.max[1] {
            return false;
        }
        let mut inside = false;
        for ring in &self.rings {
            let n = ring.len();
            let mut j = n - 1;
            for i in 0..n {
                let (a, b) = (ring[i], ring[j]);
                if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
                {
                    inside = !inside;
                }
                j = i;
            }
        }
        inside
    }

    /// Distance to the nearest edge of any ring, metres.
    pub fn edge_distance(&self, x: f64, y: f64) -> f64 {
        let mut best = f64::INFINITY;
        for ring in &self.rings {
            let n = ring.len();
            let mut j = n - 1;
            for i in 0..n {
                best = best.min(segment_distance([x, y], ring[j], ring[i]));
                j = i;
            }
        }
        best
    }

    fn box_distance(&self, x: f64, y: f64) -> f64 {
        let dx = (self.min[0] - x).max(0.0).max(x - self.max[0]);
        let dy = (self.min[1] - y).max(0.0).max(y - self.max[1]);
        dx.hypot(dy)
    }
}

/// Distance from `p` to the segment `a`–`b`.
pub fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// Which OSM areas hold a point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AreaFlags {
    pub water: bool,
    pub glacier: bool,
    pub scree: bool,
    pub bare_rock: bool,
    /// `landuse=forest` or `natural=wood`.
    pub forest: bool,
}

/// The extract in local metres, indexed. Shared by US-21 and US-22.
#[derive(Clone, Debug, Default)]
pub struct OsmAreas {
    pub polygons: Vec<LocalPolygon>,
    /// Road and track centre lines (`highway` value, points).
    pub roads: Vec<(String, Vec<[f64; 2]>)>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
}

fn bucket_of(x: f64, y: f64) -> (i32, i32) {
    ((x / BUCKET_M).floor() as i32, (y / BUCKET_M).floor() as i32)
}

impl OsmAreasExtract {
    /// Projects to the viewer's local frame and builds the index.
    pub fn project(&self, projection: &LocalProjection) -> OsmAreas {
        let mut areas = OsmAreas::default();
        for polygon in &self.polygons {
            let rings: Vec<Vec<[f64; 2]>> = polygon
                .rings
                .iter()
                .map(|ring| {
                    let mut pts: Vec<[f64; 2]> = ring
                        .iter()
                        .map(|&(lon, lat)| {
                            let (x, y) = projection.to_local(lon, lat);
                            [x, y]
                        })
                        .collect();
                    if pts.len() > 1 && pts.first() == pts.last() {
                        pts.pop();
                    }
                    pts
                })
                .filter(|r| r.len() >= 3)
                .collect();
            if rings.is_empty() {
                continue;
            }
            let mut min = [f64::INFINITY; 2];
            let mut max = [f64::NEG_INFINITY; 2];
            for p in rings.iter().flatten() {
                for k in 0..2 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
            areas.polygons.push(LocalPolygon {
                osm_id: polygon.osm_id,
                kind: polygon.kind,
                rings,
                min,
                max,
            });
        }
        for (index, polygon) in areas.polygons.iter().enumerate() {
            let (b0, b1) = (
                bucket_of(polygon.min[0], polygon.min[1]),
                bucket_of(polygon.max[0], polygon.max[1]),
            );
            for bx in b0.0..=b1.0 {
                for by in b0.1..=b1.1 {
                    areas
                        .buckets
                        .entry((bx, by))
                        .or_default()
                        .push(index as u32);
                }
            }
        }
        areas.roads = self
            .roads
            .iter()
            .map(|road| {
                let pts = road
                    .coords
                    .iter()
                    .map(|&(lon, lat)| {
                        let (x, y) = projection.to_local(lon, lat);
                        [x, y]
                    })
                    .collect();
                (road.highway.clone(), pts)
            })
            .collect();
        areas
    }
}

impl OsmAreas {
    fn candidates(&self, x: f64, y: f64) -> impl Iterator<Item = &LocalPolygon> {
        self.buckets
            .get(&bucket_of(x, y))
            .into_iter()
            .flatten()
            .map(|&i| &self.polygons[i as usize])
    }

    /// Every kind of area holding the point.
    pub fn flags_at(&self, x: f64, y: f64) -> AreaFlags {
        let mut flags = AreaFlags::default();
        for polygon in self.candidates(x, y) {
            if polygon.contains(x, y) {
                match polygon.kind {
                    AreaKind::Water => flags.water = true,
                    AreaKind::Glacier => flags.glacier = true,
                    AreaKind::Scree => flags.scree = true,
                    AreaKind::BareRock => flags.bare_rock = true,
                    AreaKind::Forest | AreaKind::Wood => flags.forest = true,
                }
            }
        }
        flags
    }

    pub fn contains(&self, kind: AreaKind, x: f64, y: f64) -> bool {
        self.candidates(x, y)
            .any(|p| p.kind == kind && p.contains(x, y))
    }

    /// In a mapped lake, reservoir or pond.
    pub fn in_water(&self, x: f64, y: f64) -> bool {
        self.contains(AreaKind::Water, x, y)
    }

    /// On an OSM glacier.
    pub fn in_glacier(&self, x: f64, y: f64) -> bool {
        self.contains(AreaKind::Glacier, x, y)
    }

    /// Distance to the nearest outline of `kind` within `max_m`, metres.
    pub fn edge_distance(&self, kind: AreaKind, x: f64, y: f64, max_m: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for polygon in self.polygons.iter().filter(|p| p.kind == kind) {
            if polygon.box_distance(x, y) > max_m.min(best.unwrap_or(f64::INFINITY)) {
                continue;
            }
            let d = polygon.edge_distance(x, y);
            if d <= max_m && best.is_none_or(|b| d < b) {
                best = Some(d);
            }
        }
        best
    }

    /// Distance to the nearest lake shore within `max_m` (US-22: stop at the
    /// shore), whichever side of it the point is.
    pub fn shore_distance_m(&self, x: f64, y: f64, max_m: f64) -> Option<f64> {
        self.edge_distance(AreaKind::Water, x, y, max_m)
    }

    /// Water polygons whose box comes within `margin` of a rectangle.
    pub fn polygons_near(
        &self,
        kind: AreaKind,
        min: [f64; 2],
        max: [f64; 2],
        margin: f64,
    ) -> Vec<&LocalPolygon> {
        self.polygons
            .iter()
            .filter(|p| {
                p.kind == kind
                    && p.max[0] >= min[0] - margin
                    && p.min[0] <= max[0] + margin
                    && p.max[1] >= min[1] - margin
                    && p.min[1] <= max[1] + margin
            })
            .collect()
    }

    pub fn count(&self, kind: AreaKind) -> usize {
        self.polygons.iter().filter(|p| p.kind == kind).count()
    }
}

impl AreaFlags {
    /// One bit per kind, for a raster.
    pub fn bits(self) -> u8 {
        u8::from(self.water)
            | u8::from(self.glacier) << 1
            | u8::from(self.scree) << 2
            | u8::from(self.bare_rock) << 3
            | u8::from(self.forest) << 4
    }

    pub fn from_bits(bits: u8) -> Self {
        Self {
            water: bits & 1 != 0,
            glacier: bits & 2 != 0,
            scree: bits & 4 != 0,
            bare_rock: bits & 8 != 0,
            forest: bits & 16 != 0,
        }
    }

    fn of(kind: AreaKind) -> Self {
        let mut f = Self::default();
        match kind {
            AreaKind::Water => f.water = true,
            AreaKind::Glacier => f.glacier = true,
            AreaKind::Scree => f.scree = true,
            AreaKind::BareRock => f.bare_rock = true,
            AreaKind::Forest | AreaKind::Wood => f.forest = true,
        }
        f
    }
}

/// Area flags on a regular grid (cell centres), built by scanlines: cheap
/// for a whole placement tile, where a point-in-polygon test per candidate
/// against large forest outlines would not be.
#[derive(Clone, Debug)]
pub struct AreaRaster {
    pub min: [f64; 2],
    pub cell: f64,
    pub cols: usize,
    pub rows: usize,
    pub bits: Vec<u8>,
}

impl AreaRaster {
    /// Flags of the cell holding `(x, y)`; nothing outside the raster.
    pub fn flags_at(&self, x: f64, y: f64) -> AreaFlags {
        let c = ((x - self.min[0]) / self.cell).floor();
        let r = ((y - self.min[1]) / self.cell).floor();
        if c < 0.0 || r < 0.0 || c as usize >= self.cols || r as usize >= self.rows {
            return AreaFlags::default();
        }
        AreaFlags::from_bits(self.bits[r as usize * self.cols + c as usize])
    }
}

impl OsmAreas {
    /// Rasterises every polygon over `cols × rows` cells of `cell` metres
    /// from `min`, testing the cell centres (even-odd per polygon).
    pub fn rasterize(&self, min: [f64; 2], cell: f64, cols: usize, rows: usize) -> AreaRaster {
        let mut bits = vec![0u8; cols * rows];
        let max = [min[0] + cell * cols as f64, min[1] + cell * rows as f64];
        let mut xs: Vec<f64> = Vec::new();
        for polygon in &self.polygons {
            if polygon.max[0] < min[0]
                || polygon.max[1] < min[1]
                || polygon.min[0] > max[0]
                || polygon.min[1] > max[1]
            {
                continue;
            }
            let bit = AreaFlags::of(polygon.kind).bits();
            for r in 0..rows {
                let y = min[1] + (r as f64 + 0.5) * cell;
                if y < polygon.min[1] || y > polygon.max[1] {
                    continue;
                }
                xs.clear();
                for ring in &polygon.rings {
                    let n = ring.len();
                    let mut j = n - 1;
                    for i in 0..n {
                        let (a, b) = (ring[i], ring[j]);
                        if (a[1] > y) != (b[1] > y) {
                            xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                        }
                        j = i;
                    }
                }
                xs.sort_by(f64::total_cmp);
                for pair in xs.chunks_exact(2) {
                    // Cells whose centre lies in [x0, x1).
                    let c0 = ((pair[0] - min[0]) / cell - 0.5).ceil().max(0.0) as usize;
                    let c1 = ((pair[1] - min[0]) / cell - 0.5).ceil().max(0.0) as usize;
                    for c in c0..c1.min(cols) {
                        bits[r * cols + c] |= bit;
                    }
                }
            }
        }
        AreaRaster {
            min,
            cell,
            cols,
            rows,
            bits,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A lake with an island (multipolygon), a glacier, a forest, a road.
    const SAMPLE: &str = r#"{"type":"FeatureCollection","license":"ODbL-1.0","features":[
      {"type":"Feature","properties":{"osm_id":1,"osm_type":"relation","kind":"water","water":"lake","name":"Ibón"},
       "geometry":{"type":"MultiPolygon","coordinates":[
         [[[0.600,42.600],[0.610,42.600],[0.610,42.610],[0.600,42.610],[0.600,42.600]],
          [[0.604,42.604],[0.604,42.606],[0.606,42.606],[0.606,42.604],[0.604,42.604]]],
         [[[0.620,42.600],[0.622,42.600],[0.622,42.602],[0.620,42.602],[0.620,42.600]]]]}},
      {"type":"Feature","properties":{"osm_id":2,"osm_type":"way","kind":"glacier"},
       "geometry":{"type":"Polygon","coordinates":[[[0.650,42.630],[0.660,42.630],[0.660,42.640],[0.650,42.630]]]}},
      {"type":"Feature","properties":{"osm_id":3,"osm_type":"way","kind":"forest"},
       "geometry":{"type":"Polygon","coordinates":[[[0.55,42.58],[0.56,42.58],[0.56,42.59],[0.55,42.59],[0.55,42.58]]]}},
      {"type":"Feature","properties":{"osm_id":4,"osm_type":"way","kind":"meadow"},
       "geometry":{"type":"Polygon","coordinates":[[[0.55,42.58],[0.56,42.58],[0.56,42.59],[0.55,42.58]]]}},
      {"type":"Feature","properties":{"osm_id":5,"osm_type":"way","kind":"road","highway":"track"},
       "geometry":{"type":"LineString","coordinates":[[0.57,42.6],[0.58,42.6]]}},
      {"type":"Feature","properties":{"osm_id":6,"kind":"road","highway":"track"},
       "geometry":{"type":"LineString","coordinates":[[0.57,42.6]]}},
      {"type":"Feature","properties":{"osm_id":7,"kind":"water"},"geometry":null}
    ]}"#;

    fn projection() -> LocalProjection {
        LocalProjection::local_equirectangular(0.615, 42.64)
    }

    fn at(lon: f64, lat: f64) -> (f64, f64) {
        projection().to_local(lon, lat)
    }

    #[test]
    fn parses_polygons_multipolygons_and_roads() {
        let extract = parse_osm_areas(SAMPLE).expect("sample parses");
        // The lake gives two polygons (two outer rings), the meadow and the
        // broken features are skipped.
        assert_eq!(extract.polygons.len(), 4);
        let lake = &extract.polygons[0];
        assert_eq!(lake.kind, AreaKind::Water);
        assert_eq!(lake.rings.len(), 2);
        assert_eq!(lake.name.as_deref(), Some("Ibón"));
        assert_eq!(extract.roads.len(), 1);
        assert_eq!(extract.roads[0].highway, "track");
        assert!(parse_osm_areas("[]").is_err());
    }

    #[test]
    fn point_in_polygon_respects_holes() {
        let areas = parse_osm_areas(SAMPLE).unwrap().project(&projection());
        let (x, y) = at(0.602, 42.602);
        assert!(areas.in_water(x, y));
        // On the island: outside the lake.
        let (x, y) = at(0.605, 42.605);
        assert!(!areas.in_water(x, y));
        // The second outer ring of the same multipolygon.
        let (x, y) = at(0.621, 42.601);
        assert!(areas.in_water(x, y));
        let (x, y) = at(0.615, 42.605);
        assert!(!areas.in_water(x, y));
        // Glacier triangle (unclosed rings are closed implicitly).
        let (x, y) = at(0.658, 42.632);
        assert!(areas.in_glacier(x, y));
        assert!(!areas.in_water(x, y));
        let (x, y) = at(0.652, 42.638);
        assert!(!areas.in_glacier(x, y));
        let flags = {
            let (x, y) = at(0.555, 42.585);
            areas.flags_at(x, y)
        };
        assert!(flags.forest && !flags.water && !flags.scree);
        assert_eq!(areas.count(AreaKind::Water), 2);
        assert_eq!(areas.roads.len(), 1);
    }

    #[test]
    fn shore_distance_is_measured_both_sides() {
        let areas = parse_osm_areas(SAMPLE).unwrap().project(&projection());
        let (ex, _) = at(0.610, 42.605);
        let (_, ny) = at(0.610, 42.605);
        // 20 m east of the east shore, and 20 m inside it.
        let outside = areas.shore_distance_m(ex + 20.0, ny, 100.0).unwrap();
        assert!((outside - 20.0).abs() < 0.01, "{outside}");
        let inside = areas.shore_distance_m(ex - 20.0, ny, 100.0).unwrap();
        assert!((inside - 20.0).abs() < 0.01, "{inside}");
        assert!(areas.shore_distance_m(ex + 500.0, ny, 100.0).is_none());
    }

    #[test]
    fn the_shipped_extract_parses() {
        let text = include_str!("../../pyren3d-viewer/assets/osm-areas.geojson");
        let extract = parse_osm_areas(text).expect("asset parses");
        let areas = extract.project(&projection());
        assert!(areas.count(AreaKind::Water) > 100);
        assert!(areas.count(AreaKind::Glacier) > 5);
        assert!(areas.count(AreaKind::Scree) > 50);
        assert!(!areas.roads.is_empty());
        // The Aneto glacier holds the point below the summit's north face.
        let (x, y) = at(0.6480, 42.6390);
        assert!(areas.in_glacier(x, y), "Aneto glacier");
        assert!(text.len() < 1_000_000);
    }

    #[test]
    fn raster_matches_point_in_polygon() {
        let areas = parse_osm_areas(SAMPLE).unwrap().project(&projection());
        let (x0, y0) = at(0.598, 42.598);
        let raster = areas.rasterize([x0, y0], 4.0, 400, 350);
        let mut inside = 0;
        for r in 0..raster.rows {
            for c in 0..raster.cols {
                let x = x0 + (c as f64 + 0.5) * 4.0;
                let y = y0 + (r as f64 + 0.5) * 4.0;
                assert_eq!(raster.flags_at(x, y), areas.flags_at(x, y), "{c} {r}");
                inside += usize::from(raster.flags_at(x, y).water);
            }
        }
        assert!(inside > 1_000);
        let (x, y) = at(0.602, 42.602);
        assert!(AreaFlags::from_bits(areas.flags_at(x, y).bits()).water);
    }
}
