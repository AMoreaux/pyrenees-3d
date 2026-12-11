//! The trail graph with its places anchored: what the panel works on.
//! Built once in the page (on demand, the first time « Découvrir » opens,
//! once the trails and the places are there); the routes of a start are
//! computed when the start changes, their times when the profile changes,
//! and only the filters and the sort run when a control moves.

use super::graph::{Anchor, Graph, WayInput};
use super::places::{Place, PlaceKind};
use super::routes::{estimate_all_with, generate, Destination, Limits, Route};
use crate::physio::model::{Engine, Surface};
use crate::physio::params::Params;
use crate::weather::openmeteo::CellValues;

/// How far the current position may be from a trail, metres.
pub const POSITION_RADIUS_M: f64 = 500.0;
/// Two car parks anchored closer than this are one start (the named one
/// first), metres.
const PARKING_DEDUP_M: f64 = 150.0;

/// Whether a way of the extract may be part of a route: everything but
/// the via ferrata (equipment, not a hike).
pub fn routable(highway: &str) -> bool {
    highway != "via_ferrata"
}

#[derive(Clone, Debug, Default)]
pub struct Network {
    pub graph: Graph,
    pub places: Vec<Place>,
    /// Local position of each place.
    pub place_xy: Vec<[f64; 2]>,
    /// The node each place is anchored to (`None`: too far from a trail).
    pub place_node: Vec<Option<usize>>,
    pub destinations: Vec<Destination>,
    /// Places offered as starts (refuges, then car parks; by name).
    pub starts: Vec<usize>,
}

impl Network {
    /// `project` turns lon/lat into local metres; `height` and `surface`
    /// as in [`Graph::build`].
    pub fn build(
        ways: &[WayInput<'_>],
        places: Vec<Place>,
        project: impl Fn(f64, f64) -> [f64; 2],
        height: impl Fn(f64, f64) -> Option<f64>,
        surface: impl Fn(f64, f64) -> Surface,
        params: &Params,
    ) -> Network {
        let mut graph = Graph::build(ways, height, surface, params);
        let place_xy: Vec<[f64; 2]> = places.iter().map(|p| project(p.lon, p.lat)).collect();
        let anchors: Vec<Option<Anchor>> = places
            .iter()
            .zip(&place_xy)
            .map(|(p, xy)| {
                let radius = p.kind.anchor_radius_m();
                if p.outline.is_empty() {
                    graph.nearest(*xy, radius)
                } else {
                    let rings: Vec<Vec<[f64; 2]>> = p
                        .outline
                        .iter()
                        .map(|r| r.iter().map(|&(lon, lat)| project(lon, lat)).collect())
                        .collect();
                    graph.nearest_to_outline(&rings, radius)
                }
            })
            .collect();
        let list: Vec<Anchor> = anchors.iter().flatten().copied().collect();
        let nodes = graph.split(&list);
        let mut it = nodes.into_iter();
        let place_node: Vec<Option<usize>> =
            anchors.iter().map(|a| a.and_then(|_| it.next())).collect();
        let destinations = places
            .iter()
            .enumerate()
            .filter(|(_, p)| p.kind.is_destination())
            .filter_map(|(i, p)| {
                Some(Destination {
                    place: i,
                    kind: p.kind,
                    name: p.name.clone(),
                    node: place_node[i]?,
                    altitude_m: p.altitude_m,
                })
            })
            .collect();
        let mut candidates: Vec<usize> = (0..places.len())
            .filter(|&i| places[i].kind.is_start() && place_node[i].is_some())
            .collect();
        // Refuges first, then named car parks, then by name.
        candidates.sort_by(|&i, &j| {
            let key = |k: usize| {
                let p = &places[k];
                (
                    p.kind != PlaceKind::Refuge,
                    p.name.starts_with("Parking · ") || p.name == "Parking",
                    p.name.clone(),
                )
            };
            key(i).cmp(&key(j))
        });
        let mut starts: Vec<usize> = Vec::new();
        for i in candidates {
            let n = graph.nodes[place_node[i].expect("anchored")];
            let dup = places[i].kind == PlaceKind::Parking
                && starts.iter().any(|&j| {
                    let m = graph.nodes[place_node[j].expect("anchored")];
                    places[j].kind == PlaceKind::Parking
                        && (m.x - n.x).hypot(m.y - n.y) < PARKING_DEDUP_M
                });
            if !dup {
                starts.push(i);
            }
        }
        Network {
            graph,
            places,
            place_xy,
            place_node,
            destinations,
            starts,
        }
    }

    /// The node of a place, if anchored.
    pub fn node_of(&self, place: usize) -> Option<usize> {
        self.place_node.get(place).copied().flatten()
    }

    /// The current position as a node (the graph is split there), if a
    /// trail is within [`POSITION_RADIUS_M`].
    pub fn anchor_point(&mut self, p: [f64; 2]) -> Option<usize> {
        let a = self.graph.nearest(p, POSITION_RADIUS_M)?;
        self.graph.split(&[a]).first().copied()
    }

    /// Every route from `start` with its time (profile or Tobler).
    pub fn routes(&self, start: usize, engine: Option<&Engine>, limits: &Limits) -> Vec<Route> {
        self.routes_with(start, engine, limits, None)
    }

    /// The same under the weather's grip (US-30).
    pub fn routes_with(
        &self,
        start: usize,
        engine: Option<&Engine>,
        limits: &Limits,
        weather: Option<&CellValues>,
    ) -> Vec<Route> {
        let mut routes = generate(&self.graph, start, &self.destinations, limits);
        estimate_all_with(&self.graph, &mut routes, engine, weather);
        routes
    }
}

#[cfg(test)]
mod tests {
    use super::super::graph::tests::{network, plane};
    use super::super::places::{
        name_parkings, parse_discover_places, places_from_peaks, places_from_refuges,
    };
    use super::super::routes::{select, Filters, RouteKind, SortKey, TimeSource};
    use super::*;
    use crate::physio::model::Athlete;
    use crate::{parse_refuges, parse_trails, peaks_from_geojson, LocalProjection};

    fn place(kind: PlaceKind, name: &str, x: f64, y: f64) -> Place {
        // 1 m = 1e-5 degrees here: the test projection is the identity × 1e5.
        Place {
            id: format!("{}:{name}", kind.key()),
            kind,
            name: name.to_string(),
            lon: x * 1e-5,
            lat: y * 1e-5,
            altitude_m: None,
            outline: Vec::new(),
        }
    }

    #[test]
    fn places_are_anchored_within_their_radius() {
        let net = network();
        let ways: Vec<WayInput<'_>> = net
            .iter()
            .enumerate()
            .map(|(i, (p, d))| WayInput {
                way: i,
                points: p,
                difficulty: *d,
            })
            .collect();
        let mut lake = place(PlaceKind::Lake, "Lac", 0.0, 0.0);
        // A shore 100 m east of the E–F way (x = 600).
        lake.outline = vec![vec![
            (700.0e-5, 200.0e-5),
            (900.0e-5, 200.0e-5),
            (900.0e-5, 300.0e-5),
            (700.0e-5, 200.0e-5),
        ]];
        let places = vec![
            place(PlaceKind::Refuge, "Refuge", 250.0, 0.0),
            place(PlaceKind::Peak, "Pic", 0.0, 1_100.0),
            // 200 m off: beyond a summit's 150 m.
            place(PlaceKind::Peak, "Loin", 200.0, 1_000.0),
            place(PlaceKind::Parking, "Parking A", 0.0, -20.0),
            place(PlaceKind::Parking, "Parking B", 30.0, -20.0),
            lake,
        ];
        let n = Network::build(
            &ways,
            places,
            |lon, lat| [lon * 1e5, lat * 1e5],
            plane,
            |_, _| Surface::Normal,
            Params::v1(),
        );
        let node = |i: usize| n.node_of(i).map(|k| n.graph.nodes[k]);
        let r = node(0).unwrap();
        assert_eq!((r.x, r.y), (250.0, 0.0));
        let p = node(1).unwrap();
        assert_eq!((p.x, p.y), (0.0, 1_000.0));
        assert!(node(2).is_none());
        let l = node(5).unwrap();
        assert_eq!(l.x, 600.0);
        assert!((l.y - 200.0).abs() <= 12.5);
        // Starts: the refuge, then one of the two car parks 30 m apart.
        assert_eq!(n.starts, vec![0, 3]);
        // Destinations: anchored and not car parks.
        let names: Vec<&str> = n.destinations.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["Refuge", "Pic", "Lac"]);
    }

    fn athlete() -> Athlete {
        Athlete {
            mass_kg: 70.0,
            vo2max: 50.0,
            hr_max: 190.0,
            hr_rest: 50.0,
            threshold_fcr: None,
            glycogen0_g: 540.0,
        }
    }

    /// The committed extracts, on a tilted plane (no DEM natively): the
    /// network, the starts, the routes from the Renclusa, and the times.
    #[test]
    fn the_committed_extracts_from_the_renclusa() {
        let t0 = std::time::Instant::now();
        let trails = parse_trails(include_str!(
            "../../../pyren3d-viewer/assets/trails.geojson"
        ))
        .unwrap();
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        let lines: Vec<Vec<[f64; 2]>> = trails
            .iter()
            .map(|t| {
                t.coords
                    .iter()
                    .map(|&(lon, lat)| {
                        let (x, y) = projection.to_local(lon, lat);
                        [x, y]
                    })
                    .collect()
            })
            .collect();
        let ways: Vec<WayInput<'_>> = trails
            .iter()
            .zip(&lines)
            .enumerate()
            .filter(|(_, (t, _))| routable(&t.highway))
            .map(|(i, (t, l))| WayInput {
                way: i,
                points: l,
                difficulty: t.difficulty,
            })
            .collect();
        let refuges = parse_refuges(include_str!(
            "../../../pyren3d-viewer/assets/refuges.geojson"
        ))
        .unwrap();
        let peaks = peaks_from_geojson(include_str!("../../../../data/peaks.geojson")).unwrap();
        let mut places = places_from_refuges(&refuges);
        places.extend(places_from_peaks(&peaks));
        places.extend(
            parse_discover_places(include_str!(
                "../../../pyren3d-viewer/assets/discover-places.geojson"
            ))
            .unwrap(),
        );
        name_parkings(&mut places);
        let t_parse = t0.elapsed();
        let t1 = std::time::Instant::now();
        // Relief stand-in: 1 500 m in the valley, rising to the south-east.
        let height = |x: f64, y: f64| Some(1_800.0 + 0.05 * x - 0.08 * y);
        let net = Network::build(
            &ways,
            places,
            |lon, lat| {
                let (x, y) = projection.to_local(lon, lat);
                [x, y]
            },
            height,
            |_, _| Surface::Normal,
            Params::v1(),
        );
        let t_build = t1.elapsed();
        let renclusa = net
            .starts
            .iter()
            .copied()
            .find(|&i| net.places[i].name.contains("Renclusa"))
            .expect("the Renclusa is a start");
        let start = net.node_of(renclusa).unwrap();
        let engine = Engine::new(athlete());
        let t2 = std::time::Instant::now();
        let routes = net.routes(start, Some(&engine), &Limits::default());
        let t_routes = t2.elapsed();
        let t3 = std::time::Instant::now();
        let tobler = net.routes(start, None, &Limits::default());
        let t_tobler = t3.elapsed();
        let kinds = |k: RouteKind| routes.iter().filter(|r| r.kind == k).count();
        println!(
            "parse {:?}, build {:?} ({} nodes, {} edges, {} starts, {} destinations), \
             routes+profile {:?} ({} routes: {} boucles, {} A/R, {} AS), tobler {:?}",
            t_parse,
            t_build,
            net.graph.nodes.len(),
            net.graph.edges.len(),
            net.starts.len(),
            net.destinations.len(),
            t_routes,
            routes.len(),
            kinds(RouteKind::Loop),
            kinds(RouteKind::OutAndBack),
            kinds(RouteKind::OneWay),
            t_tobler,
        );
        assert!(net.starts.len() >= 10);
        assert!(net.destinations.len() >= 40);
        assert!(kinds(RouteKind::OutAndBack) >= 10);
        assert!(kinds(RouteKind::OneWay) >= 10);
        assert!(routes.iter().all(|r| r.distance_m <= 40_000.0 + 1e-6));
        assert!(routes
            .iter()
            .all(|r| r.time.source == TimeSource::Profile && r.time.seconds > 0.0));
        assert!(tobler.iter().all(|r| r.time.source == TimeSource::Tobler));
        // « Que puis-je faire en 3 h depuis ce refuge ? »
        let three = Filters {
            duration_max_s: Some(3.0 * 3_600.0),
            ..Filters::default()
        };
        let shown = select(&routes, &three, SortKey::Time);
        assert!(!shown.is_empty());
        assert!(shown
            .iter()
            .all(|&i| routes[i].time.seconds <= 3.0 * 3_600.0));
    }
}
