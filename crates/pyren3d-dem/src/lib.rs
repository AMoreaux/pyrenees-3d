//! Shared Maladeta data and label logic for Pyrénées 3D.
//!
//! The viewer and the `pyren3d-dem` CLI both sit on this crate: a Copernicus
//! heightfield, the OpenStreetMap peak catalogue, and the pure functions that
//! decide tier, anchor height, ridge occlusion and label placement.

pub mod controls;
pub mod geo;
pub mod heightmap;
pub mod labels;
pub mod occlusion;
pub mod peaks;
pub mod project;

pub use controls::{fly_axis, FlyAxis};
pub use geo::LocalFrame;
pub use heightmap::{crop_geotiff, HeightGrid, QuadTile, Quadtree};
pub use labels::{
    altitude_tooltip, format_distance_km, LabelInput, LabelLayout, LabelMember, LabelMode,
    LeaderStyle, PlacedLabel,
};
pub use occlusion::occluded_by_ridge;
pub use peaks::{
    format_metres, peaks_from_geojson, peaks_from_overpass, peaks_to_geojson, Peak, Tier,
};
pub use project::{opening_view, perspective_wgpu, project_to_screen, view_matrix, CameraPose};
