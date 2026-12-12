//! Shared terrain model for the Maladeta heightmap quadtree.
//!
//! The native CLI writes this format. The wasm viewer reads it. Neither side
//! owns a second copy of the projection, the tile indexing, or the mesh build.

mod account;
mod account_ui;
mod card;
pub mod catalogue;
pub mod destination;
pub mod discover;
mod encoding;
mod exif;
pub mod fantome;
mod fine;
mod gpx;
mod ground;
mod labels;
mod lod;
mod map_camera;
mod mesh;
pub mod multiplayer;
mod occlusion;
mod ortho;
mod ortho_fr;
mod osm_areas;
mod peaks;
mod photo_store;
mod photo_ui;
pub mod physio;
mod placement;
mod projection;
mod quadtree;
mod raster;
pub mod ravitaillement;
mod redrape;
mod refuges;
mod relief;
mod search;
pub mod sortie;
mod sun;
mod sync_plan;
mod tileindex;
mod track;
mod track_store;
mod track_ui;
pub mod trail_mode;
mod trails;
pub mod ux;
pub mod vegetation;
pub mod weather;

pub use account::{
    can_modify, can_modify_photo, classify_otp_failure, last_write_wins, parse_timestamp_ms,
    path_in_owner_folder, plan_sign_out, pull_decision, read_link_return, redirect_url,
    removed_on_server, resend_label, restore_view, safe_storage_path, should_offer_sync,
    validate_email, AuthFailure, LinkReturn, OtpOutcome, OtpRequest, PullAction, SavedCard,
    SavedView, SignOutPlan, Winner, AUTH_EMAIL_KEY, LAST_SYNC_KEY, RESEND_SECONDS, SYNC_LATER_KEY,
    SYNC_LATER_MS, VIEW_KEY, VIEW_TTL_MS,
};
pub use account_ui::{
    account_row_markup, ago, dialog_markup, foot_markup, import_counts, initials,
    service_banner_markup, sync_error_markup, sync_offer_markup, AccountLine, AccountPanel,
    DialogView,
};
pub use card::{
    card_markup, key_closes_card, panel_rect, peak_card, Figure, PeakCard, OSM_ELE_SOURCE,
    OSM_NODE_SOURCE, PANEL_MARGIN_PX, PANEL_WIDTH_PX, UIAA_SOURCE,
};
pub use encoding::{decode_u16_le, encode_u16_le, meters_to_u16, u16_to_meters, NODATA_U16};
pub use exif::{parse_exif_date, read_exif, sniff_image, ExifInfo, ImageKind};
pub use fine::{
    blend_toward_parent, encode_fine_tile, feather_weight, inside_distance_m, level_ranges,
    tiles_in, DEFAULT_FEATHER_M, FINE_MAX_LEVEL, FINE_MIN_LEVEL,
};
pub use gpx::parse_gpx_with_marks;
pub use gpx::{
    check_size, format_megabytes, group_digits, is_gpx_name, name_from_file, parse_gpx,
    parse_iso8601, GpxError, GpxFile, GpxPoint, GpxTrack, MAX_GPX_BYTES, MAX_GPX_POINTS,
};
pub use ground::{
    apply_mode_command, choose_landing, clamp_ground_pitch, ground_height, ground_height_and_level,
    ground_hud_lines, heading_towards, is_text_entry, is_walk_key, mode_command, mode_digit,
    mode_digit_target, sample_tile_lenient, slope_at, slope_factor, walk_displacement, walk_speed,
    walk_step, AreaBounds, CameraMode, EyeFollower, ModeCommand, SlopeReading, WalkKeys, WalkStep,
    DEFAULT_FACING_LAT, DEFAULT_FACING_LON, DEFAULT_LANDING_LAT, DEFAULT_LANDING_LON, EYE_HEIGHT_M,
    FLIGHT_LIFT_M, FLIGHT_RETURN_PITCH_DEG, GROUND_FOV_DEG, MODE_BAR, RUN_MULTIPLIER,
    WALK_SPEED_MPS,
};
pub use labels::{
    altitude_tooltip, format_distance_km, visibility, LabelInput, LabelLayout, LabelMember,
    LabelMode, LeaderStyle, PlacedLabel,
};
pub use lod::{select_gated, select_tiles, Selection, SplitPolicy};
pub use map_camera::{
    aim, cancels_flight, cap_map_tilt, centred_on_terrain, clamp_map_pitch, clamp_map_pitch_to,
    clamp_to_extent, constrain, distance, ease_in_out, ease_out_cubic, eye_looking_at, forward,
    goto_duration_s, goto_on_terrain, goto_pose, is_clear, keep_in_extent, key_orbit, key_pan,
    key_zoom_amount, map_extent_margin_m, map_extent_scale, map_tilt_reach_m, max_map_pitch,
    min_eye_altitude, north_pose, orbit, orbit_angles, orbit_in_extent, orbit_on_terrain,
    orbit_pixel, orbit_press_pivot, pan_to, project, ray_plane, ray_through, shortest_arc,
    wheel_zoom_amount, wrap_heading, zoom_about, GotoFlight, Inertia, Lens, MapPose, Vec3d,
    VelocityTracker, ZoomGlide, COMPASS_REDUCED_S, COMPASS_S, GOTO_DISTANCE_FACTOR, GOTO_MAX_S,
    GOTO_MIN_S, GOTO_REDUCED_S, INERTIA_MAX_S, INERTIA_TAU_S, KEY_ORBIT_DEG_S, KEY_ZOOM_STEP,
    MAP_EXTENT_MARGIN_FRACTION, MAP_EXTENT_SCALE_MIN, MAP_EXTENT_SHRINK_FROM_M, MAP_MAX_ALTITUDE_M,
    MAP_MAX_DISTANCE_M, MAP_MIN_CLEARANCE_M, MAP_MIN_DISTANCE_M, MAP_PITCH_MAX_DEG,
    MAP_PITCH_MIN_DEG, MAP_TILT_REACH_FRACTION, ORBIT_TILT_DEG_PER_PX, ORBIT_YAW_DEG_PER_PX,
    PINCH_ZOOM_PER_PX, WHEEL_LINE_PX, WHEEL_MAX_PX, WHEEL_ZOOM_PER_PX, ZOOM_GLIDE_TAU_S,
};
pub use mesh::{
    build_mesh, build_mesh_strided, mesh_height, MeshError, TerrainMesh, TerrainVertex,
};
pub use occlusion::{anchor_metres, occluded_by_ridge};
pub use ortho::{
    animate_factor, box_in_frustum, desired_zoom_f, detect_coverage, distance_to_tile,
    downsample_rgba, fit_zoom, ground_resolution, initial_habillage, lonlat_to_mercator,
    mercator_to_lonlat, mip_count, ortho_label_halo, plan_frame, pnoa_credit_visible,
    range_for_rect, reprojection, resolve_cell, screen_metres_per_pixel, shader_pixel, tile_bounds,
    tile_for_lonlat, tile_uniform, world_pixel, zoom_for_resolution, zoom_with_hysteresis,
    CellBinding, CellSource, CoverageReport, FetchHealth, FramePlan, Habillage, LocalRect,
    OrthoTileUniform, PlanParams, SlotCache, SlotEntry, TerrainTileView, TilePlan, WmtsKey,
    WmtsRange, ATTRIBUTION_PNOA, DEFAULT_HABILLAGE, DEFAULT_MIX_PERCENT, FADE_S,
    HABILLAGE_STORAGE_KEY, MAX_CELLS, MAX_GRID, MAX_ZOOM, MIN_ZOOM, TILE_PX, WMTS_ENDPOINT,
    WMTS_LAYER, WMTS_MATRIX_SET,
};
pub use ortho_fr::{
    blend_pixel, border_weights, composite_sources, detect_french_coverage, french_credit_visible,
    french_url, needs_french, CompositeReport, FrenchResponse, ATTRIBUTION_IGN_FR,
    FRENCH_FETCH_MIN_LAT_DEG, FR_WMTS_ENDPOINT, FR_WMTS_LAYER, FR_WMTS_MATRIX_SET, FR_WMTS_STYLE,
};
pub use osm_areas::{
    parse_osm_areas, segment_distance, AreaFlags, AreaKind, AreaPolygon, AreaRaster, LocalPolygon,
    OsmAreas, OsmAreasExtract, RoadLine, OSM_AREAS_URL,
};
pub use peaks::{
    format_metres, peaks_from_geojson, peaks_from_overpass, peaks_to_geojson, tier_of, Peak, Tier,
};
pub use photo_store::{
    check_image_kind, check_photo_size, initial_placement, nearest_summit, photos_near, route_file,
    stores_to_create, FileRoute, InitialPlacement, PhotoError, PhotoSource, PlacementSource,
    StoredPhoto, SupabasePhotoRow, DB_VERSION, MAX_PHOTOS, MAX_PHOTO_BYTES, NEAR_SUMMIT_M,
    STORED_PHOTO_VERSION, STORE_PHOTOS, STORE_PHOTO_FILES, STORE_PHOTO_THUMBS, STORE_TRACKS,
};
pub use photo_ui::{
    cluster_pins, count_text, format_coordinates, format_taken, photo_card_markup, photo_meta,
    photos_panel_markup, summit_photos_markup, tabs_markup, NearSummit, PanelTab, PanelTabs,
    PhotoCardView, PhotoRow, PinCluster, PinInput, CLUSTER_RADIUS_PX, PHOTO_CARD_WIDTH_PX,
    PIN_ICON,
};
pub use placement::{
    intersect_terrain, place_from_ray, preview_lines, screen_ray, unproject, PlaceError,
    PlacedPoint, PlacementRequest, PoiKind, TerrainHit, BANNER_HINT, MAX_RAY_M, PIN_LIFT_M,
};
pub use projection::LocalProjection;
pub use quadtree::{LayoutError, QuadtreeLayout, TileId, DEFAULT_SEGMENTS, TARGET_SPACING_M};
pub use raster::{DemRaster, RasterError};
pub use redrape::{
    mark_lines, max_line_gap, max_queued_gap, pending_spans, redrape_step, RedrapeLine,
    RedrapeReport, TileChange, REDRAPE_GAP_SAMPLES, REDRAPE_POINTS_PER_FRAME,
    REDRAPE_SPAN_SEGMENTS,
};
pub use refuges::{
    format_capacity, marker_on_screen, marker_visible, parse_refuges, refuge_card_markup,
    refuge_hit_markup, refuge_marker_markup, search_places, search_refuges, PlaceHit, Refuge,
    RefugeKind, Source, Sourced, MARKER_LIFT_M, MARKER_MARGIN_PX, REFUGES_INFO_ATTRIBUTION,
    REFUGES_INFO_URL, REFUGES_URL,
};
pub use relief::{
    classify_renderer, default_level, fine_credit_visible, initial_level, parse_stored,
    relief_detail, step_down, stored_value, FrameGovernor, GpuClass, ReliefDetail,
    CONSERVATIVE_LEVEL, RELIEF_LEVELS, RELIEF_STORAGE_KEY, SLOW_FRAME_MS,
};
pub use search::{
    compass_fr, distance_direction, fold_name, format_place_distance, no_results_markup,
    search_peaks, summit_hit_detail, CATALOGUE_SUMMITS, SEARCH_LIMIT,
};
pub use sun::{
    civil_from_days, days_from_civil, dst_end_utc_ms, dst_start_utc_ms, flat_light,
    format_hour_minute, format_hours, hour_sun, light_for, lighting, madrid_offset_hours,
    madrid_to_utc_ms, night_palette, parse_sun_hook, parse_sun_query, realtime_palette,
    refresh_photo_gain, solar_position, sun_direction, sun_label, utc_to_madrid, CivilTime,
    Lighting, Palette, SunMode, SunPosition, SunPreset, ANETO_LAT_DEG, ANETO_LON_DEG,
    DEFAULT_SUN_MODE, HOUR_MAX, HOUR_MIN, HOUR_STEP, SUN_PRESETS,
};
pub use sync_plan::{plan_pull, plan_upload, LocalEntry, RemoteEntry, SyncPlan, SyncStep};
pub use tileindex::{
    DetailMeta, IndexMeta, LevelRange, TileIndex, Wgs84Bounds, ATTRIBUTION_MDT05,
    ATTRIBUTION_WORLDDEM30, ENCODING_U16_DECIMETERS, FORMAT_NAME, FORMAT_VERSION,
};
pub use track::{
    clip_to_box, densify, distance_to_projected, drape_track, drape_track_with_levels,
    elevation_gain, frame_box, grade_at, hex_to_linear_rgba, median_filter, prepare_track,
    profile_at, project_segments, push_ribbon, simplify, ClipResult, DrapedPoint, DrapedTrack,
    FramePose, LocalPoint, ProfileSample, RibbonVertex, TrackGeometry, TrackStats, DRAPE_SPACING_M,
    ELEVATION_THRESHOLD_M, MEDIAN_WINDOW, PICK_RADIUS_PX, PROFILE_MAX_SAMPLES, RIBBON_LIFT_M,
    SIMPLIFY_TOLERANCE_M, TRACK_PALETTE,
};
pub use track_store::{
    format_storage, is_missing_point_times_column, point_times_from_json, StoredTrack,
    SupabaseTrackRow, SyncStatus, TrackSource, POINT_TIMES_COLUMN, STORED_TRACK_VERSION,
};
pub use track_ui::{
    cursor_label, format_duration, format_km, import_summary, panel_markup, profile_svg,
    row_summary, toast_markup, track_card_markup, ProfileScale, RowMode, TrackCardView, TrackRow,
    DEM_SOURCE, PROFILE_H, PROFILE_W,
};
pub use trails::{
    drape_trail, drape_trail_with_levels, key_toggles_trails, parse_trails, push_trail_segments,
    trail_card_markup, trail_tooltip, Difficulty, Stroke, Trail, TrailRoute, TrailSegment,
    TrailsToggle, DASH_CHUNK_M, OSM_COPYRIGHT_URL, TRAILS_ATTRIBUTION, TRAILS_URL,
    TRAIL_CASING_COLOR, TRAIL_CASING_EXTRA_PX, TRAIL_HALO_PX, TRAIL_SELECTED_EXTRA_PX,
};
