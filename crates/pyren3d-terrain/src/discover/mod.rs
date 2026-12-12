//! « Découverte » (US-27): routes on the US-19 trail graph from a refuge, a
//! car park or the current position, filtered strictly and sorted by one
//! criterion (choice 6.7 A, no composite score), with the time of the
//! US-25 engine (middle of Z2, moving time) or, without a profile, the
//! generic Tobler estimate, clearly marked. Pure, native, tested.
//!
//! * [`places`]: starts and destinations (refuges, summits, and the small
//!   OSM extract of cols, car parks and lakes);
//! * [`graph`]: the trail graph, its 25 m height profile and technicity,
//!   anchoring, shortest paths;
//! * [`network`]: the graph with its places anchored, the starts;
//! * [`routes`]: aller simple, aller-retour, boucle; metrics, time, filters
//!   and sorts;
//! * [`ui`]: the panel (MockDecouverte) and its French texts.
//!
//! Nothing here is stored or broadcast: no history, no favourites (6.6 A),
//! nothing in the multiplayer (US-24); the visitor's profile never leaves
//! the device (the estimate runs in the page).

pub mod graph;
pub mod network;
pub mod places;
pub mod routes;
pub mod ui;

pub use graph::{Anchor, Edge, Graph, Leg, Node, WayInput, STEP_M};
pub use network::{
    cluster_parkings, disambiguate_names, parking_is_named, routable, Network, ParkingPoint,
    POSITION_RADIUS_M,
};
pub use places::{
    approx_distance_m, find_place, name_parkings, parse_discover_places, places_from_peaks,
    places_from_refuges, Place, PlaceKind, DISCOVER_PLACES_URL,
};
pub use routes::{
    estimate_all, estimate_all_with, generate, route_segments, route_segments_with, route_time,
    select, select_with_water, tobler_seconds, tobler_speed_kmh, Destination, Filters, Limits,
    Route, RouteKind, RouteTime, SortKey, TimeSource, DESTINATION_KINDS,
};
