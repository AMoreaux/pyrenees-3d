//! OpenStreetMap hiking trails (US-19): the static extract, the difficulty
//! styles of the design spec, the labels of the hover tooltip and the card,
//! the draping (same as the GPX tracks), the segment instances the viewer
//! draws, and the state of the « Sentiers » toggle.
//!
//! The extract is a GeoJSON FeatureCollection of LineStrings (lon/lat) with
//! `osm_id`, `highway`, optional `sac_scale`, `name`, `ref` and `routes`
//! (`{ id, ref, name }` of the `route=hiking` relations holding the way).

use serde::Deserialize;

use crate::track::{
    drape_track, drape_track_with_levels, hex_to_linear_rgba, DrapedPoint, RIBBON_LIFT_M,
};
use crate::LocalProjection;

/// Credit line of the layer (ODbL 1.0).
pub const TRAILS_ATTRIBUTION: &str = "© les contributeurs OpenStreetMap";
pub const OSM_COPYRIGHT_URL: &str = "https://www.openstreetmap.org/copyright";
/// The extract, relative to the page (copied by Trunk's `copy-dir assets`).
pub const TRAILS_URL: &str = "assets/trails.geojson";
/// Dark casing under every trail, as under the GPX ribbons.
pub const TRAIL_CASING_COLOR: &str = "#0B1018";
/// The casing is this many CSS pixels wider than the line (1 px each side).
pub const TRAIL_CASING_EXTRA_PX: f32 = 2.0;
/// The open trail is drawn this much wider, over a halo of this width.
pub const TRAIL_SELECTED_EXTRA_PX: f32 = 1.5;
pub const TRAIL_HALO_PX: f32 = 12.0;
/// Length of path whose chord sets the pixel scale of the dashes, metres.
pub const DASH_CHUNK_M: f32 = 150.0;

/// Difficulty from `sac_scale` only (design spec table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Difficulty {
    /// Missing or unknown `sac_scale`: « non coté ».
    Unrated,
    T1,
    T2,
    T3,
    T4,
    T5,
    T6,
}

/// Stroke of a difficulty, CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Solid,
    Dashes { dash_px: f32, gap_px: f32 },
    Dots { dot_px: f32, gap_px: f32 },
}

impl Difficulty {
    /// Drawing order: the neutral layer first, the hardest on top.
    pub const ALL: [Difficulty; 7] = [
        Difficulty::Unrated,
        Difficulty::T1,
        Difficulty::T2,
        Difficulty::T3,
        Difficulty::T4,
        Difficulty::T5,
        Difficulty::T6,
    ];

    pub fn from_sac(sac_scale: Option<&str>) -> Self {
        match sac_scale.map(str::trim) {
            Some("hiking") => Difficulty::T1,
            Some("mountain_hiking") => Difficulty::T2,
            Some("demanding_mountain_hiking") => Difficulty::T3,
            Some("alpine_hiking") => Difficulty::T4,
            Some("demanding_alpine_hiking") => Difficulty::T5,
            Some("difficult_alpine_hiking") => Difficulty::T6,
            _ => Difficulty::Unrated,
        }
    }

    /// « T2 », or `None` when unrated.
    pub fn grade(self) -> Option<&'static str> {
        match self {
            Difficulty::Unrated => None,
            Difficulty::T1 => Some("T1"),
            Difficulty::T2 => Some("T2"),
            Difficulty::T3 => Some("T3"),
            Difficulty::T4 => Some("T4"),
            Difficulty::T5 => Some("T5"),
            Difficulty::T6 => Some("T6"),
        }
    }

    /// French name of the grade, capitalised.
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Unrated => "non coté",
            Difficulty::T1 => "Randonnée",
            Difficulty::T2 => "Randonnée en montagne",
            Difficulty::T3 => "Randonnée en montagne exigeante",
            Difficulty::T4 => "Randonnée alpine",
            Difficulty::T5 => "Randonnée alpine exigeante",
            Difficulty::T6 => "Randonnée alpine difficile",
        }
    }

    /// Card label: « T2 · Randonnée en montagne », or « non coté ».
    pub fn label(self) -> String {
        match self.grade() {
            Some(grade) => format!("{grade} · {}", self.name()),
            None => self.name().to_string(),
        }
    }

    /// Tooltip label, lower case after the grade: « T2 · randonnée en
    /// montagne ». `None` when unrated (the tooltip then says nothing).
    pub fn tooltip_label(self) -> Option<String> {
        let grade = self.grade()?;
        let name = self.name();
        let mut chars = name.chars();
        let first = chars.next().map(|c| c.to_lowercase().collect::<String>())?;
        Some(format!("{grade} · {first}{}", chars.as_str()))
    }

    pub fn color(self) -> &'static str {
        match self {
            Difficulty::Unrated => "#E8E4DC",
            Difficulty::T1 => "#F4D35E",
            Difficulty::T2 => "#2F7FBF",
            Difficulty::T3 => "#D6453D",
            Difficulty::T4 => "#6B3FA0",
            Difficulty::T5 | Difficulty::T6 => "#1C1C1C",
        }
    }

    /// Line width without the casing, CSS pixels.
    pub fn width_px(self) -> f32 {
        match self {
            Difficulty::Unrated | Difficulty::T1 => 2.0,
            Difficulty::T2 | Difficulty::T3 => 2.5,
            Difficulty::T4 => 2.8,
            Difficulty::T5 => 3.0,
            Difficulty::T6 => 3.4,
        }
    }

    pub fn stroke(self) -> Stroke {
        match self {
            Difficulty::T5 => Stroke::Dashes {
                dash_px: 7.0,
                gap_px: 5.0,
            },
            Difficulty::T6 => Stroke::Dots {
                dot_px: 3.0,
                gap_px: 4.0,
            },
            Difficulty::Unrated => Stroke::Dashes {
                dash_px: 5.0,
                gap_px: 4.0,
            },
            _ => Stroke::Solid,
        }
    }
}

/// A `route=hiking` relation holding a way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrailRoute {
    pub id: u64,
    pub reference: String,
    pub name: String,
}

impl TrailRoute {
    /// Its reference, else its name; `None` when it has neither.
    fn short_label(&self) -> Option<&str> {
        [self.reference.trim(), self.name.trim()]
            .into_iter()
            .find(|s| !s.is_empty())
    }
}

/// One OSM way of the extract.
#[derive(Clone, Debug, PartialEq)]
pub struct Trail {
    pub osm_id: u64,
    pub highway: String,
    pub sac_scale: Option<String>,
    pub difficulty: Difficulty,
    pub name: Option<String>,
    pub reference: Option<String>,
    pub routes: Vec<TrailRoute>,
    /// Longitude, latitude, degrees.
    pub coords: Vec<(f64, f64)>,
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
    highway: Option<String>,
    #[serde(default)]
    sac_scale: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "ref")]
    reference: Option<String>,
    #[serde(default)]
    routes: Vec<RawRoute>,
}

#[derive(Deserialize)]
struct RawRoute {
    #[serde(default)]
    id: u64,
    #[serde(default, rename = "ref")]
    reference: Option<String>,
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

fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Parses the extract. Features that are not LineStrings of at least two
/// finite positions are skipped; JSON that is not a FeatureCollection is an
/// error.
pub fn parse_trails(text: &str) -> Result<Vec<Trail>, String> {
    let raw: RawCollection =
        serde_json::from_str(text).map_err(|err| format!("trails GeoJSON: {err}"))?;
    let mut trails = Vec::with_capacity(raw.features.len());
    for feature in raw.features {
        let Some(geometry) = feature.geometry else {
            continue;
        };
        if geometry.kind != "LineString" {
            continue;
        }
        let coords: Vec<(f64, f64)> = geometry
            .coordinates
            .as_array()
            .map(|positions| {
                positions
                    .iter()
                    .filter_map(|p| {
                        let p = p.as_array()?;
                        let lon = p.first()?.as_f64()?;
                        let lat = p.get(1)?.as_f64()?;
                        (lon.is_finite() && lat.is_finite()).then_some((lon, lat))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if coords.len() < 2 {
            continue;
        }
        let p = feature.properties;
        let sac_scale = non_empty(p.sac_scale);
        trails.push(Trail {
            osm_id: p.osm_id,
            highway: p.highway.unwrap_or_default(),
            difficulty: Difficulty::from_sac(sac_scale.as_deref()),
            sac_scale,
            name: non_empty(p.name),
            reference: non_empty(p.reference),
            routes: p
                .routes
                .into_iter()
                .map(|r| TrailRoute {
                    id: r.id,
                    reference: r.reference.unwrap_or_default().trim().to_string(),
                    name: r.name.unwrap_or_default().trim().to_string(),
                })
                .collect(),
            coords,
        });
    }
    Ok(trails)
}

impl Trail {
    /// Marked routes first: one route reads « GR 11 · Senda Pirenaica »
    /// (reference and name), several read « GR 11 · HRP » (each reference,
    /// else its name). Without routes, the way's own reference and name.
    /// `None` for an anonymous path.
    pub fn route_label(&self) -> Option<String> {
        let mut labels: Vec<&str> = Vec::new();
        for route in &self.routes {
            if let Some(label) = route.short_label() {
                if !labels.contains(&label) {
                    labels.push(label);
                }
            }
        }
        match labels.len() {
            0 => {}
            1 => {
                let only = self
                    .routes
                    .iter()
                    .find(|r| r.short_label() == Some(labels[0]))
                    .expect("label comes from a route");
                let (reference, name) = (only.reference.trim(), only.name.trim());
                return Some(if !reference.is_empty() && !name.is_empty() {
                    format!("{reference} · {name}")
                } else {
                    labels[0].to_string()
                });
            }
            _ => return Some(labels.join(" · ")),
        }
        match (self.reference.as_deref(), self.name.as_deref()) {
            (Some(r), Some(n)) if r != n => Some(format!("{r} · {n}")),
            (Some(r), _) => Some(r.to_string()),
            (None, Some(n)) => Some(n.to_string()),
            (None, None) => None,
        }
    }

    /// Card title: the route label, else « Sentier ».
    pub fn title(&self) -> String {
        self.route_label().unwrap_or_else(|| "Sentier".to_string())
    }

    pub fn way_url(&self) -> String {
        format!("https://www.openstreetmap.org/way/{}", self.osm_id)
    }
}

/// Hover tooltip: the route label and the difficulty when known. `None` for
/// an anonymous path (nothing to tell before a click).
pub fn trail_tooltip(trail: &Trail) -> Option<(String, Option<String>)> {
    Some((trail.route_label()?, trail.difficulty.tooltip_label()))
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

/// Body of the trail card (the close button is in the page).
pub fn trail_card_markup(trail: &Trail) -> String {
    let difficulty = trail.difficulty;
    let stroke = match difficulty.stroke() {
        Stroke::Solid => "is-solid",
        Stroke::Dashes { .. } => "is-dashed",
        Stroke::Dots { .. } => "is-dotted",
    };
    let dark = if matches!(difficulty, Difficulty::T5 | Difficulty::T6) {
        " is-dark"
    } else {
        ""
    };
    format!(
        concat!(
            "<p class=\"trc-kicker\">Sentier</p>",
            "<h2 id=\"trail-card-title\" class=\"trc-title\">{title}</h2>",
            "<p class=\"trc-grade\"><span class=\"trc-swatch {stroke}{dark}\" style=\"--c:{color}\" aria-hidden=\"true\"></span>",
            "<span>{label}</span></p>",
            "<p class=\"trc-source\">Source : <a href=\"{copyright}\" target=\"_blank\" rel=\"noopener\">{attribution}</a>",
            " · <a href=\"{way}\" target=\"_blank\" rel=\"noopener\">voir sur OpenStreetMap</a></p>"
        ),
        title = esc(&trail.title()),
        stroke = stroke,
        dark = dark,
        color = difficulty.color(),
        label = esc(&difficulty.label()),
        copyright = OSM_COPYRIGHT_URL,
        attribution = TRAILS_ATTRIBUTION,
        way = esc(&trail.way_url()),
    )
}

/// Drapes a way like a GPX track (`drape_track`: resampled every 20 m or
/// less, heightmap heights) and lifts it by `RIBBON_LIFT_M`. Viewer frame:
/// X east, Y up, Z north.
pub fn drape_trail(
    projection: &LocalProjection,
    coords: &[(f64, f64)],
    sample: impl Fn(f64, f64) -> Option<f32>,
    fallback: f32,
) -> Vec<[f32; 3]> {
    let local: Vec<(f64, f64)> = coords
        .iter()
        .map(|&(lon, lat)| projection.to_local(lon, lat))
        .collect();
    let draped = drape_track(&[local], sample, fallback);
    draped
        .parts
        .iter()
        .flatten()
        .map(|p| [p.x as f32, p.h + RIBBON_LIFT_M, p.y as f32])
        .collect()
}

/// [`drape_trail`] that also returns the draped points (heights before the
/// lift) and the level of the height tile behind each, for the incremental
/// re-drape (US-23). The lifted points are the same as `drape_trail`'s.
pub fn drape_trail_with_levels(
    projection: &LocalProjection,
    coords: &[(f64, f64)],
    sample: impl Fn(f64, f64) -> Option<(f32, u32)>,
    fallback: f32,
) -> (Vec<[f32; 3]>, Vec<DrapedPoint>, Vec<u32>) {
    let local: Vec<(f64, f64)> = coords
        .iter()
        .map(|&(lon, lat)| projection.to_local(lon, lat))
        .collect();
    let (draped, levels) = drape_track_with_levels(&[local], sample, fallback);
    let points: Vec<DrapedPoint> = draped.parts.into_iter().flatten().collect();
    let lifted = points
        .iter()
        .map(|p| [p.x as f32, p.h + RIBBON_LIFT_M, p.y as f32])
        .collect();
    (lifted, points, levels.into_iter().flatten().collect())
}

/// One segment of a trail, drawn as an instanced screen-space quad.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TrailSegment {
    /// Ends of the segment, viewer frame.
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Ends of the chunk (≤ `DASH_CHUNK_M` of path) holding the segment: the
    /// ratio of its screen and world chords turns metres into pixels.
    pub chunk_a: [f32; 3],
    pub chunk_b: [f32; 3],
    /// Path distance from the chunk start to `a` and to `b`, metres.
    pub d: [f32; 2],
    /// Width, dash (or dot) and gap in CSS pixels; w 0 solid, 1 dashes, 2 dots.
    pub style: [f32; 4],
    /// Linear RGBA.
    pub color: [f32; 4],
}

impl Difficulty {
    fn style(self, extra_width_px: f32) -> [f32; 4] {
        let width = self.width_px() + extra_width_px;
        match self.stroke() {
            Stroke::Solid => [width, 0.0, 0.0, 0.0],
            Stroke::Dashes { dash_px, gap_px } => [width, dash_px, gap_px, 1.0],
            Stroke::Dots { dot_px, gap_px } => [width, dot_px, gap_px, 2.0],
        }
    }
}

/// Appends the segments of one draped way. Consecutive segments are grouped
/// in chunks of at most `DASH_CHUNK_M` of path; the dash pattern runs
/// continuously inside a chunk.
pub fn push_trail_segments(
    out: &mut Vec<TrailSegment>,
    points: &[[f32; 3]],
    difficulty: Difficulty,
    extra_width_px: f32,
) {
    let style = difficulty.style(extra_width_px);
    let color = hex_to_linear_rgba(difficulty.color(), 1.0);
    let length = |p: [f32; 3], q: [f32; 3]| {
        ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt()
    };
    let mut start = 0;
    while start + 1 < points.len() {
        // The chunk ends once it holds DASH_CHUNK_M of path.
        let mut end = start + 1;
        let mut run = length(points[start], points[end]);
        while end + 1 < points.len() && run < DASH_CHUNK_M {
            run += length(points[end], points[end + 1]);
            end += 1;
        }
        let mut d = 0.0;
        for i in start..end {
            let (a, b) = (points[i], points[i + 1]);
            let step = length(a, b);
            if step > 0.0 {
                out.push(TrailSegment {
                    a,
                    b,
                    chunk_a: points[start],
                    chunk_b: points[end],
                    d: [d, d + step],
                    style,
                    color,
                });
            }
            d += step;
        }
        start = end;
    }
}

/// State of the « Sentiers » layer button (also the L key).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrailsToggle {
    pub visible: bool,
}

impl Default for TrailsToggle {
    /// The layer is shown by default (button lit).
    fn default() -> Self {
        Self { visible: true }
    }
}

impl TrailsToggle {
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
    }

    /// `aria-pressed` of the button.
    pub fn aria_pressed(self) -> &'static str {
        if self.visible {
            "true"
        } else {
            "false"
        }
    }
}

/// Whether a keydown toggles the trails: the L key (`KeyboardEvent.code`, so
/// AZERTY too), not repeated, without Ctrl, Meta or Alt. The caller has
/// already left out keys typed in a text field.
pub fn key_toggles_trails(code: &str, repeat: bool, ctrl: bool, meta: bool, alt: bool) -> bool {
    code == "KeyL" && !repeat && !ctrl && !meta && !alt
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"osm_id":1,"highway":"path","sac_scale":"mountain_hiking",
        "routes":[{"id":10,"ref":"GR 11","name":"Senda Pirenaica"}]},
       "geometry":{"type":"LineString","coordinates":[[0.6,42.6],[0.601,42.6005],[0.602,42.601]]}},
      {"type":"Feature","properties":{"osm_id":2,"highway":"footway","name":"Camino <de> Ixeia","ref":"X1"},
       "geometry":{"type":"LineString","coordinates":[[0.61,42.62],[0.611,42.621]]}},
      {"type":"Feature","properties":{"osm_id":3,"highway":"path","sac_scale":"difficult_alpine_hiking",
        "routes":[{"id":10,"ref":"GR 11","name":"Senda Pirenaica"},{"id":11,"ref":"HRP","name":"Haute Randonnée Pyrénéenne"}]},
       "geometry":{"type":"LineString","coordinates":[[0.62,42.63],[0.621,42.631]]}},
      {"type":"Feature","properties":{"osm_id":4,"highway":"steps","sac_scale":"strange_value"},
       "geometry":{"type":"LineString","coordinates":[[0.63,42.64],[0.631,42.641]]}},
      {"type":"Feature","properties":{"osm_id":5,"highway":"path","routes":[{"id":12,"ref":"","name":"Tour de l'Aneto"}]},
       "geometry":{"type":"LineString","coordinates":[[0.64,42.65],[0.641,42.651]]}},
      {"type":"Feature","properties":{"osm_id":6,"highway":"path"},
       "geometry":{"type":"Point","coordinates":[0.64,42.65]}},
      {"type":"Feature","properties":{"osm_id":7,"highway":"path"},
       "geometry":{"type":"LineString","coordinates":[[0.64,42.65]]}}
    ]}"#;

    #[test]
    fn parses_line_strings_with_their_tags() {
        let trails = parse_trails(SAMPLE).expect("sample parses");
        // The Point and the one-position line are skipped.
        assert_eq!(trails.len(), 5);
        let gr = &trails[0];
        assert_eq!(gr.osm_id, 1);
        assert_eq!(gr.highway, "path");
        assert_eq!(gr.coords.len(), 3);
        assert_eq!(gr.coords[1], (0.601, 42.6005));
        assert_eq!(gr.difficulty, Difficulty::T2);
        assert_eq!(gr.routes[0].reference, "GR 11");
        assert_eq!(gr.routes[0].name, "Senda Pirenaica");
        assert_eq!(trails[1].name.as_deref(), Some("Camino <de> Ixeia"));
        assert_eq!(trails[1].reference.as_deref(), Some("X1"));
        assert_eq!(trails[1].difficulty, Difficulty::Unrated);
        assert_eq!(trails[2].difficulty, Difficulty::T6);
        assert_eq!(trails[2].routes.len(), 2);
        // An unknown value is not a grade.
        assert_eq!(trails[3].sac_scale.as_deref(), Some("strange_value"));
        assert_eq!(trails[3].difficulty, Difficulty::Unrated);
    }

    #[test]
    fn malformed_json_is_an_error_not_a_panic() {
        assert!(parse_trails("").is_err());
        assert!(parse_trails("{\"type\":\"FeatureCollection\",\"features\":[").is_err());
        assert!(parse_trails("[1,2,3]").is_err());
        assert!(parse_trails("{\"features\":{}}").is_err());
        // Odd coordinates are skipped, not fatal.
        let odd = r#"{"features":[{"properties":{},"geometry":{"type":"LineString","coordinates":"x"}}]}"#;
        assert_eq!(parse_trails(odd).expect("parses").len(), 0);
    }

    #[test]
    fn sac_scale_maps_to_the_design_table() {
        let cases = [
            ("hiking", Difficulty::T1, "T1 · Randonnée", "#F4D35E", 2.0),
            (
                "mountain_hiking",
                Difficulty::T2,
                "T2 · Randonnée en montagne",
                "#2F7FBF",
                2.5,
            ),
            (
                "demanding_mountain_hiking",
                Difficulty::T3,
                "T3 · Randonnée en montagne exigeante",
                "#D6453D",
                2.5,
            ),
            (
                "alpine_hiking",
                Difficulty::T4,
                "T4 · Randonnée alpine",
                "#6B3FA0",
                2.8,
            ),
            (
                "demanding_alpine_hiking",
                Difficulty::T5,
                "T5 · Randonnée alpine exigeante",
                "#1C1C1C",
                3.0,
            ),
            (
                "difficult_alpine_hiking",
                Difficulty::T6,
                "T6 · Randonnée alpine difficile",
                "#1C1C1C",
                3.4,
            ),
        ];
        for (sac, difficulty, label, color, width) in cases {
            let d = Difficulty::from_sac(Some(sac));
            assert_eq!(d, difficulty);
            assert_eq!(d.label(), label);
            assert_eq!(d.color(), color);
            assert_eq!(d.width_px(), width);
        }
        let none = Difficulty::from_sac(None);
        assert_eq!(none, Difficulty::Unrated);
        assert_eq!(none.label(), "non coté");
        assert_eq!(none.color(), "#E8E4DC");
        assert_eq!(none.width_px(), 2.0);
        assert_eq!(
            none.stroke(),
            Stroke::Dashes {
                dash_px: 5.0,
                gap_px: 4.0
            }
        );
        assert_eq!(
            Difficulty::T5.stroke(),
            Stroke::Dashes {
                dash_px: 7.0,
                gap_px: 5.0
            }
        );
        assert_eq!(
            Difficulty::T6.stroke(),
            Stroke::Dots {
                dot_px: 3.0,
                gap_px: 4.0
            }
        );
        for d in [
            Difficulty::T1,
            Difficulty::T2,
            Difficulty::T3,
            Difficulty::T4,
        ] {
            assert_eq!(d.stroke(), Stroke::Solid);
        }
        assert_eq!(
            Difficulty::T2.tooltip_label().as_deref(),
            Some("T2 · randonnée en montagne")
        );
        assert_eq!(Difficulty::Unrated.tooltip_label(), None);
    }

    #[test]
    fn route_labels_prefer_route_references() {
        let trails = parse_trails(SAMPLE).expect("sample parses");
        assert_eq!(
            trails[0].route_label().as_deref(),
            Some("GR 11 · Senda Pirenaica")
        );
        assert_eq!(trails[2].route_label().as_deref(), Some("GR 11 · HRP"));
        // No reference: the route's name.
        assert_eq!(trails[4].route_label().as_deref(), Some("Tour de l'Aneto"));
        // No route: the way's own reference and name.
        assert_eq!(
            trails[1].route_label().as_deref(),
            Some("X1 · Camino <de> Ixeia")
        );
        assert_eq!(trails[3].route_label(), None);
        assert_eq!(trails[3].title(), "Sentier");
        assert_eq!(
            trail_tooltip(&trails[0]),
            Some((
                "GR 11 · Senda Pirenaica".to_string(),
                Some("T2 · randonnée en montagne".to_string())
            ))
        );
        assert_eq!(
            trail_tooltip(&trails[4]),
            Some(("Tour de l'Aneto".to_string(), None))
        );
        assert_eq!(trail_tooltip(&trails[3]), None);
    }

    #[test]
    fn card_escapes_and_credits_openstreetmap() {
        let trails = parse_trails(SAMPLE).expect("sample parses");
        let html = trail_card_markup(&trails[1]);
        assert!(html.contains("X1 · Camino &lt;de&gt; Ixeia"));
        assert!(html.contains("non coté"));
        assert!(html.contains("© les contributeurs OpenStreetMap"));
        assert!(html.contains("https://www.openstreetmap.org/copyright"));
        assert!(html.contains("https://www.openstreetmap.org/way/2"));
        let html = trail_card_markup(&trails[0]);
        assert!(html.contains("T2 · Randonnée en montagne"));
        assert!(html.contains("--c:#2F7FBF"));
    }

    #[test]
    fn the_committed_extract_has_the_expected_counts() {
        let text = include_str!("../../pyren3d-viewer/assets/trails.geojson");
        let trails = parse_trails(text).expect("extract parses");
        assert_eq!(trails.len(), 1426);
        let count = |sac: Option<&str>| {
            trails
                .iter()
                .filter(|t| t.sac_scale.as_deref() == sac)
                .count()
        };
        assert_eq!(count(None), 756);
        assert_eq!(count(Some("mountain_hiking")), 317);
        assert_eq!(count(Some("hiking")), 108);
        assert_eq!(count(Some("alpine_hiking")), 98);
        assert_eq!(count(Some("demanding_mountain_hiking")), 94);
        assert_eq!(count(Some("demanding_alpine_hiking")), 35);
        assert_eq!(count(Some("difficult_alpine_hiking")), 18);
        assert!(trails.iter().all(|t| t.osm_id > 0));
        let gr11 = trails
            .iter()
            .filter(|t| t.routes.iter().any(|r| r.reference == "GR 11"))
            .count();
        assert!(gr11 > 0, "the GR 11 crosses the extent");
    }

    fn maladeta() -> LocalProjection {
        LocalProjection::local_equirectangular(0.615, 42.64)
    }

    #[test]
    fn draping_follows_the_ground_every_20_m_or_less() {
        let projection = maladeta();
        // A tilted plane: 2000 m at the centre, rising 0.1 m per metre east.
        let plane = |x: f64, y: f64| Some((2_000.0 + 0.1 * x - 0.05 * y) as f32);
        // About 820 m east then 550 m north of the centre.
        let coords = [(0.615, 42.64), (0.625, 42.64), (0.625, 42.645)];
        let points = drape_trail(&projection, &coords, plane, 0.0);
        assert!(points.len() > 60);
        for p in &points {
            let ground = plane(f64::from(p[0]), f64::from(p[2])).expect("plane");
            assert!((p[1] - (ground + RIBBON_LIFT_M)).abs() < 0.01, "{p:?}");
        }
        for pair in points.windows(2) {
            let step = (pair[1][0] - pair[0][0]).hypot(pair[1][2] - pair[0][2]);
            assert!(step <= 20.0 + 1e-3, "step {step}");
        }
        // X is local east, Z local north.
        let first = points[0];
        assert!(first[0].abs() < 1e-3 && first[2].abs() < 1e-3);
        let corner = points.iter().find(|p| p[2] < 1.0 && p[0] > 800.0);
        assert!(corner.is_some(), "the point east of the centre has X > 0");
        let last = *points.last().expect("points");
        assert!(last[0] > 800.0 && last[2] > 500.0, "{last:?}");
        let (east, north) = projection.to_local(0.625, 42.645);
        assert!((f64::from(last[0]) - east).abs() < 0.5);
        assert!((f64::from(last[2]) - north).abs() < 0.5);
    }

    #[test]
    fn draping_without_ground_uses_the_fallback() {
        let points = drape_trail(
            &maladeta(),
            &[(0.6, 42.6), (0.6001, 42.6)],
            |_, _| None,
            1_500.0,
        );
        assert!(points
            .iter()
            .all(|p| (p[1] - 1_500.0 - RIBBON_LIFT_M).abs() < 1e-3));
    }

    #[test]
    fn segments_carry_chunked_distances_and_the_style() {
        // 40 points 10 m apart along X: 39 segments, 390 m.
        let points: Vec<[f32; 3]> = (0..40).map(|i| [i as f32 * 10.0, 0.0, 0.0]).collect();
        let mut out = Vec::new();
        push_trail_segments(&mut out, &points, Difficulty::T5, 0.0);
        assert_eq!(out.len(), 39);
        assert_eq!(out[0].style, [3.0, 7.0, 5.0, 1.0]);
        assert_eq!(out[0].d, [0.0, 10.0]);
        // Inside a chunk distances run on; the next chunk restarts at 0.
        for pair in out.windows(2) {
            let same_chunk = pair[0].chunk_a == pair[1].chunk_a;
            if same_chunk {
                assert!((pair[1].d[0] - pair[0].d[1]).abs() < 1e-3);
                assert_eq!(pair[0].chunk_b, pair[1].chunk_b);
            } else {
                assert_eq!(pair[1].d[0], 0.0);
                assert_eq!(pair[1].chunk_a, pair[0].chunk_b);
            }
        }
        for s in &out {
            assert!(s.d[1] <= DASH_CHUNK_M + 1e-3);
        }
        // Repeated points make no segment.
        let mut out = Vec::new();
        push_trail_segments(
            &mut out,
            &[[0.0; 3], [0.0; 3], [5.0, 0.0, 0.0]],
            Difficulty::T1,
            1.5,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].style, [3.5, 0.0, 0.0, 0.0]);
        assert_eq!(out[0].color, hex_to_linear_rgba("#F4D35E", 1.0));
    }

    #[test]
    fn toggle_is_on_by_default_and_flips() {
        let mut state = TrailsToggle::default();
        assert!(state.visible);
        assert_eq!(state.aria_pressed(), "true");
        state.toggle();
        assert!(!state.visible);
        assert_eq!(state.aria_pressed(), "false");
        state.toggle();
        assert!(state.visible);
        assert_eq!(state.aria_pressed(), "true");
    }

    #[test]
    fn only_a_plain_l_press_toggles() {
        assert!(key_toggles_trails("KeyL", false, false, false, false));
        assert!(!key_toggles_trails("KeyL", true, false, false, false));
        assert!(!key_toggles_trails("KeyL", false, true, false, false));
        assert!(!key_toggles_trails("KeyL", false, false, true, false));
        assert!(!key_toggles_trails("KeyL", false, false, false, true));
        // T, H and ? keep their own jobs.
        for code in ["KeyT", "KeyH", "Slash", "KeyI"] {
            assert!(!key_toggles_trails(code, false, false, false, false));
        }
    }
}
