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

/// Suffixes « (2) », « (3) »… to the car parks of `starts` sharing a name,
/// in the order of their ids (the first keeps the bare name).
pub fn disambiguate_names(places: &mut [Place], starts: &[usize]) {
    let mut by_name: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
    for &i in starts {
        if places[i].kind == PlaceKind::Parking {
            by_name.entry(places[i].name.clone()).or_default().push(i);
        }
    }
    for (name, mut list) in by_name {
        if list.len() < 2 {
            continue;
        }
        list.sort_by(|&a, &b| places[a].id.cmp(&places[b].id));
        for (k, &i) in list.iter().enumerate().skip(1) {
            places[i].name = format!("{name} ({})", k + 1);
        }
    }
}

/// A car park offered as a start, for [`cluster_parkings`].
#[derive(Clone, Debug, PartialEq)]
pub struct ParkingPoint<'a> {
    /// Local position of the car park itself (not its trail anchor), m.
    pub xy: [f64; 2],
    /// Named in OSM (not « Parking · près de … » nor « Parking »).
    pub named: bool,
    /// Edges at its anchor node (connectivity to the trails).
    pub degree: usize,
    /// Stable id (`parking:way/123`), the last tie-break.
    pub id: &'a str,
}

/// Whether a car park name comes from OSM (not given by [`name_parkings`]).
///
/// [`name_parkings`]: super::places::name_parkings
pub fn parking_is_named(name: &str) -> bool {
    !(name.is_empty()
        || name == "Parking"
        || name.starts_with("Parking · ")
        || name.starts_with("Parking ("))
}

/// US-33 (P0-1): groups the car parks closer than `radius_m` (designer
/// hypothesis `decouverte.fusion_parkings_m`, 200 m) and returns, for each
/// input, the index of its group's representative (itself when alone).
///
/// Single linkage: two car parks closer than `radius_m` are in the same
/// group, and so on from one to the next, so two kept starts are always at
/// least `radius_m` apart (the rows of one large car park, mapped as
/// several OSM areas, become one start). Deterministic, independent of the
/// input order. The representative of a group is a named car park if there
/// is one, then the one closest to the group's centroid, then the best
/// connected to the trails, then the smallest id.
pub fn cluster_parkings(points: &[ParkingPoint<'_>], radius_m: f64) -> Vec<usize> {
    let dist = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    // Union–find, the smaller index as root.
    let mut parent: Vec<usize> = (0..points.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            if dist(points[i].xy, points[j].xy) < radius_m {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..points.len() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let groups: Vec<Vec<usize>> = groups.into_values().collect();
    let mut rep = (0..points.len()).collect::<Vec<usize>>();
    for g in &groups {
        let n = g.len() as f64;
        let c = g.iter().fold([0.0, 0.0], |acc, &i| {
            [acc[0] + points[i].xy[0] / n, acc[1] + points[i].xy[1] / n]
        });
        let best = g
            .iter()
            .copied()
            .min_by(|&a, &b| {
                let (p, q) = (&points[a], &points[b]);
                // Centimetres: float noise never decides.
                let d = |x: &ParkingPoint<'_>| (dist(x.xy, c) * 100.0).round() as i64;
                (!p.named, d(p), std::cmp::Reverse(p.degree), p.id).cmp(&(
                    !q.named,
                    d(q),
                    std::cmp::Reverse(q.degree),
                    q.id,
                ))
            })
            .expect("a group is never empty");
        for &i in g {
            rep[i] = best;
        }
    }
    rep
}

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
    /// US-33 (P0-1): per place, the start it stands for (a car park merged
    /// into a nearby one points at its representative; else itself).
    pub start_of: Vec<usize>,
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
        let candidates: Vec<usize> = (0..places.len())
            .filter(|&i| places[i].kind.is_start() && place_node[i].is_some())
            .collect();
        // US-33 (P0-1): nearby car parks are one start; refuges are never
        // merged (with each other nor with a car park).
        let parkings: Vec<usize> = candidates
            .iter()
            .copied()
            .filter(|&i| places[i].kind == PlaceKind::Parking)
            .collect();
        let points: Vec<ParkingPoint<'_>> = parkings
            .iter()
            .map(|&i| ParkingPoint {
                xy: place_xy[i],
                named: parking_is_named(&places[i].name),
                degree: place_node[i].map_or(0, |n| graph.degree(n)),
                id: &places[i].id,
            })
            .collect();
        let rep = cluster_parkings(&points, params.decouverte.fusion_m());
        let mut start_of: Vec<usize> = (0..places.len()).collect();
        for (k, &i) in parkings.iter().enumerate() {
            start_of[i] = parkings[rep[k]];
        }
        let mut starts: Vec<usize> = candidates
            .into_iter()
            .filter(|&i| start_of[i] == i)
            .collect();
        // Car parks kept apart but with the same name (« Parking »,
        // « Parking · près de … »): « (2) », « (3) » by id, so the list never
        // shows two identical lines.
        let mut places = places;
        disambiguate_names(&mut places, &starts);
        // Refuges first, then named car parks, then by name (then id).
        starts.sort_by(|&i, &j| {
            let key = |k: usize| {
                let p = &places[k];
                (
                    p.kind != PlaceKind::Refuge,
                    !parking_is_named(&p.name),
                    p.name.clone(),
                    p.id.clone(),
                )
            };
            key(i).cmp(&key(j))
        });
        Network {
            graph,
            places,
            place_xy,
            place_node,
            destinations,
            starts,
            start_of,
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

    fn pp<'a>(x: f64, y: f64, named: bool, degree: usize, id: &'a str) -> ParkingPoint<'a> {
        ParkingPoint {
            xy: [x, y],
            named,
            degree,
            id,
        }
    }

    /// US-33 (P0-1): 120 m apart, one start; 300 m apart, two.
    #[test]
    fn nearby_car_parks_merge_far_ones_do_not() {
        let near = [
            pp(0.0, 0.0, false, 1, "parking:a"),
            pp(120.0, 0.0, false, 1, "parking:b"),
        ];
        let rep = cluster_parkings(&near, 200.0);
        assert_eq!(rep[0], rep[1]);
        let far = [
            pp(0.0, 0.0, false, 1, "parking:a"),
            pp(300.0, 0.0, false, 1, "parking:b"),
        ];
        assert_eq!(cluster_parkings(&far, 200.0), vec![0, 1]);
        // Inside the admitted 150–250 m, 200 m is the default.
        assert_eq!(Params::v1().decouverte.fusion_m(), 200.0);
    }

    /// The named car park represents its group, wherever it sits.
    #[test]
    fn the_named_car_park_is_kept() {
        let pts = [
            pp(0.0, 0.0, false, 3, "parking:node/1"),
            pp(60.0, 0.0, false, 3, "parking:node/2"),
            pp(150.0, 0.0, true, 1, "parking:way/9"),
        ];
        assert_eq!(cluster_parkings(&pts, 200.0), vec![2, 2, 2]);
        // Unnamed only: the closest to the centroid (x = 50 → the 60 m one).
        let pts = [
            pp(0.0, 0.0, false, 1, "parking:node/1"),
            pp(60.0, 0.0, false, 1, "parking:node/2"),
            pp(90.0, 0.0, false, 1, "parking:node/3"),
        ];
        assert_eq!(cluster_parkings(&pts, 200.0), vec![1, 1, 1]);
        // Equal distances: the better connected, then the smaller id.
        let pts = [
            pp(0.0, 0.0, false, 1, "parking:node/1"),
            pp(100.0, 0.0, false, 4, "parking:node/2"),
        ];
        assert_eq!(cluster_parkings(&pts, 200.0), vec![1, 1]);
        let pts = [
            pp(0.0, 0.0, false, 2, "parking:node/7"),
            pp(100.0, 0.0, false, 2, "parking:node/3"),
        ];
        assert_eq!(cluster_parkings(&pts, 200.0), vec![1, 1]);
        assert!(parking_is_named("Aparcamiento de Besurta"));
        assert!(!parking_is_named("Parking · près de Refugi de la Renclusa"));
        assert!(!parking_is_named("Parking"));
        assert!(!parking_is_named("Parking (2)"));
        assert!(parking_is_named("Parking El Molino"));
    }

    /// The same set in any order gives the same groups and representatives
    /// (by id); the rows of one large car park become one start, and two
    /// kept starts are always at least the radius apart.
    #[test]
    fn clustering_is_deterministic_and_keeps_starts_apart() {
        let ids = [
            "parking:1",
            "parking:2",
            "parking:3",
            "parking:4",
            "parking:5",
        ];
        let pts: Vec<ParkingPoint<'_>> = ids
            .iter()
            .enumerate()
            .map(|(k, id)| pp(k as f64 * 150.0, 0.0, false, 1, id))
            .collect();
        let rep_ids = |pts: &[ParkingPoint<'_>]| -> Vec<(String, String)> {
            let rep = cluster_parkings(pts, 200.0);
            let mut v: Vec<(String, String)> = pts
                .iter()
                .zip(&rep)
                .map(|(p, &r)| (p.id.to_string(), pts[r].id.to_string()))
                .collect();
            v.sort();
            v
        };
        let a = rep_ids(&pts);
        let mut rev = pts.clone();
        rev.reverse();
        assert_eq!(a, rep_ids(&rev));
        let groups: std::collections::BTreeSet<&String> = a.iter().map(|(_, r)| r).collect();
        // Rows every 150 m: one car park.
        assert_eq!(groups.len(), 1);
        // A scatter: every pair of representatives ≥ 200 m apart.
        let xy = [
            (0.0, 0.0),
            (170.0, 40.0),
            (390.0, 0.0),
            (600.0, 0.0),
            (610.0, 190.0),
            (1_000.0, 0.0),
        ];
        let ids: Vec<String> = (0..xy.len()).map(|k| format!("parking:{k}")).collect();
        let pts: Vec<ParkingPoint<'_>> = xy
            .iter()
            .zip(&ids)
            .map(|(&(x, y), id)| pp(x, y, false, 1, id))
            .collect();
        let rep = cluster_parkings(&pts, 200.0);
        let kept: std::collections::BTreeSet<usize> = rep.iter().copied().collect();
        assert_eq!(kept.len(), 4);
        for &i in &kept {
            for &j in &kept {
                if i != j {
                    let d = (pts[i].xy[0] - pts[j].xy[0]).hypot(pts[i].xy[1] - pts[j].xy[1]);
                    assert!(d >= 200.0, "{i} {j} {d}");
                }
            }
        }
    }

    /// In the network: a refuge next to two car parks keeps its own start;
    /// the merged car park resolves to its representative.
    #[test]
    fn refuges_are_never_merged_with_car_parks() {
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
        let places = vec![
            place(PlaceKind::Refuge, "Refuge", 0.0, -10.0),
            place(PlaceKind::Parking, "", 0.0, -20.0),
            place(PlaceKind::Parking, "Aparcamiento", 120.0, -20.0),
            place(PlaceKind::Parking, "", 0.0, 400.0),
        ];
        let mut places = places;
        for (k, p) in places.iter_mut().enumerate() {
            p.id = format!("{}:{k}", p.kind.key());
        }
        name_parkings(&mut places);
        let n = Network::build(
            &ways,
            places,
            |lon, lat| [lon * 1e5, lat * 1e5],
            plane,
            |_, _| Surface::Normal,
            Params::v1(),
        );
        assert_eq!(n.starts, vec![0, 2, 3]);
        assert_eq!(n.start_of, vec![0, 2, 2, 3]);
        assert_eq!(n.places[2].name, "Aparcamiento");
    }

    /// Two kept car parks with the same name read « Parking », « Parking (2) ».
    #[test]
    fn same_names_get_a_number() {
        let mut places = vec![
            place(PlaceKind::Parking, "Parking", 0.0, 0.0),
            place(PlaceKind::Refuge, "Refuge", 0.0, 0.0),
            place(PlaceKind::Parking, "Parking", 500.0, 0.0),
            place(PlaceKind::Parking, "Parking", 900.0, 0.0),
        ];
        places[0].id = "parking:b".into();
        places[2].id = "parking:a".into();
        places[3].id = "parking:c".into();
        disambiguate_names(&mut places, &[0, 1, 2, 3]);
        let names: Vec<&str> = places.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Parking (2)", "Refuge", "Parking", "Parking (3)"]
        );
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
