//! Shared terrain model for the Maladeta heightmap quadtree.
//!
//! The native CLI writes this format. The wasm viewer reads it. Neither side
//! owns a second copy of the projection, the tile indexing, or the mesh build.

mod card;
mod encoding;
mod gpx;
mod ground;
mod labels;
mod lod;
mod mesh;
mod occlusion;
mod peaks;
mod projection;
mod quadtree;
mod raster;
mod search;
mod tileindex;
mod track;
mod track_store;
mod track_ui;

pub use card::{
    card_markup, key_closes_card, panel_rect, peak_card, Figure, PeakCard, OSM_ELE_SOURCE,
    OSM_NODE_SOURCE, PANEL_MARGIN_PX, PANEL_WIDTH_PX, UIAA_SOURCE,
};
pub use encoding::{decode_u16_le, encode_u16_le, meters_to_u16, u16_to_meters, NODATA_U16};
pub use gpx::{
    check_size, format_megabytes, group_digits, is_gpx_name, name_from_file, parse_gpx,
    parse_iso8601, GpxError, GpxFile, GpxPoint, GpxTrack, MAX_GPX_BYTES, MAX_GPX_POINTS,
};
pub use ground::{
    apply_mode_command, choose_landing, clamp_ground_pitch, ground_height, ground_hud_lines,
    heading_towards, is_text_entry, is_walk_key, mode_command, sample_tile_lenient, slope_at,
    slope_factor, walk_displacement, walk_speed, walk_step, AreaBounds, CameraMode, EyeFollower,
    ModeCommand, SlopeReading, WalkKeys, WalkStep, DEFAULT_FACING_LAT, DEFAULT_FACING_LON,
    DEFAULT_LANDING_LAT, DEFAULT_LANDING_LON, EYE_HEIGHT_M, FLIGHT_LIFT_M, FLIGHT_RETURN_PITCH_DEG,
    GROUND_FOV_DEG, RUN_MULTIPLIER, WALK_SPEED_MPS,
};
pub use labels::{
    altitude_tooltip, format_distance_km, visibility, LabelInput, LabelLayout, LabelMember,
    LabelMode, LeaderStyle, PlacedLabel,
};
pub use lod::select_tiles;
pub use mesh::{build_mesh, MeshError, TerrainMesh, TerrainVertex};
pub use occlusion::{anchor_metres, occluded_by_ridge};
pub use peaks::{
    format_metres, peaks_from_geojson, peaks_from_overpass, peaks_to_geojson, tier_of, Peak, Tier,
};
pub use projection::LocalProjection;
pub use quadtree::{LayoutError, QuadtreeLayout, TileId, DEFAULT_SEGMENTS, TARGET_SPACING_M};
pub use raster::{DemRaster, RasterError};
pub use search::{fold_name, search_peaks, SEARCH_LIMIT};
pub use tileindex::{
    IndexMeta, TileIndex, Wgs84Bounds, ATTRIBUTION_WORLDDEM30, ENCODING_U16_DECIMETERS,
    FORMAT_NAME, FORMAT_VERSION,
};
pub use track::{
    clip_to_box, densify, distance_to_projected, drape_track, elevation_gain, frame_box, grade_at,
    hex_to_linear_rgba, median_filter, prepare_track, profile_at, project_segments, push_ribbon,
    simplify, ClipResult, DrapedPoint, DrapedTrack, FramePose, LocalPoint, ProfileSample,
    RibbonVertex, TrackGeometry, TrackStats, DRAPE_SPACING_M, ELEVATION_THRESHOLD_M, MEDIAN_WINDOW,
    PICK_RADIUS_PX, PROFILE_MAX_SAMPLES, RIBBON_LIFT_M, SIMPLIFY_TOLERANCE_M, TRACK_PALETTE,
};
pub use track_store::{
    format_storage, StoredTrack, SupabaseTrackRow, SyncStatus, TrackSource, STORED_TRACK_VERSION,
};
pub use track_ui::{
    cursor_label, format_duration, format_km, import_summary, panel_markup, profile_svg,
    row_summary, toast_markup, track_card_markup, ProfileScale, RowMode, TrackCardView, TrackRow,
    DEM_SOURCE, PROFILE_H, PROFILE_W,
};
