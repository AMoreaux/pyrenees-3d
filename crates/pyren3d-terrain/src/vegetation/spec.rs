//! Every number of the US-21 design spec (« Éléments 3D procéduraux »), in
//! one place. The placement, the LOD, the regulator and the viewer read them
//! from here; the tests check the behaviour they drive.

// ---------------------------------------------------------------------------
// Placement grid

/// Generator version, part of every tile seed. Bump it when the placement
/// rules change so that a new rule never reuses old random draws by accident.
pub const GENERATOR_VERSION: u32 = 1;
/// Fixed tile grid of the placement, metres (local frame, east and north).
pub const TILE_M: f64 = 256.0;
/// Candidate grid steps, metres.
pub const TREE_STEP_M: f64 = 3.0;
pub const BLOCK_STEP_M: f64 = 6.0;
pub const CLAST_STEP_M: f64 = 1.2;
/// Névé slabs (not in the spec: a slab every 5 m makes patches).
pub const NEVE_STEP_M: f64 = 5.0;
/// Random offset of a candidate, share of the step on each axis (±45 %).
pub const JITTER: f64 = 0.45;

/// Altitude effective: `z_eff = z + Δ · n · smoothstep(5°, 20°, θ)`.
pub const ZEFF_SLOPE_FROM_DEG: f32 = 5.0;
pub const ZEFF_SLOPE_TO_DEG: f32 = 20.0;
pub const DELTA_TREES_M: f32 = 120.0;
pub const DELTA_NEVES_M: f32 = 250.0;
pub const DELTA_BLOCKS_M: f32 = 0.0;
/// Terrain slope and aspect: central differences over ± this distance.
pub const GRADIENT_STEP_M: f64 = 5.0;

// ---------------------------------------------------------------------------
// Orthophoto classification

/// Cells of the classification grid aim at this size, metres.
pub const CLASS_CELL_M: f64 = 2.0;
/// Below this confidence a cell is undetermined…
pub const MIN_CONFIDENCE: f32 = 0.6;
/// … and the density there is divided by this.
pub const UNDETERMINED_DENSITY_DIVISOR: f32 = 2.0;
/// Snow is « sure » from this confidence…
pub const SNOW_CONFIDENCE: f32 = 0.7;
/// … in a patch of at least this area.
pub const SNOW_MIN_AREA_M2: f64 = 50.0;
/// Zooms whose photos feed the placement: the finest loaded one, never
/// finer than `PLACEMENT_MAX_ZOOM` (2 m cells of z17 pixels are enough and a
/// tile then stays the same however close the camera comes).
pub const PLACEMENT_MAX_ZOOM: u8 = 17;
pub const PLACEMENT_MIN_ZOOM: u8 = 13;
/// Mean colour grid of a photo tile (for the 60/40 tint), cells per side.
pub const TINT_GRID: usize = 16;

// ---------------------------------------------------------------------------
// Trees

/// Dense forest: same fades as the Relief palette (2 100 m ± 75 m, slope
/// 35° ± 4°).
pub const FOREST_LIMIT_M: f32 = 2_100.0;
pub const FOREST_LIMIT_FADE_M: f32 = 75.0;
pub const FOREST_SLOPE_DEG: f32 = 35.0;
pub const FOREST_SLOPE_FADE_DEG: f32 = 4.0;
/// Isolated pines (pin à crochets) up to about 2 300–2 400 m on the south,
/// about 240 m lower on the north: with Δ = 120 m that is one limit of
/// effective altitude, 2 350 − 120 = 2 230 m, faded over ± 60 m.
pub const ISOLATED_LIMIT_ZEFF_M: f32 = 2_230.0;
pub const ISOLATED_LIMIT_FADE_M: f32 = 60.0;
/// Isolated trees stand on steeper ground than the forest.
pub const ISOLATED_SLOPE_DEG: f32 = 41.0;
pub const ISOLATED_SLOPE_FADE_DEG: f32 = 5.0;
/// Keep probability of a 3 m candidate under full canopy cover (≈ 780
/// trees per hectare).
pub const TREE_MAX_P: f32 = 0.7;
/// Relief (no photo): share of the candidates kept in an OSM forest, out of
/// one, and in open model forest.
pub const TREE_P_OSM_FOREST: f32 = 0.6;
pub const TREE_P_MODEL_FOREST: f32 = 0.25;
pub const TREE_P_ISOLATED: f32 = 0.05;
/// OSM scree or bare rock under a model forest: few trees.
pub const TREE_P_ON_ROCK_FACTOR: f32 = 0.15;
/// Snags: 3 % of the pines above 2 100 m.
pub const SNAG_SHARE: f32 = 0.03;
pub const SNAG_MIN_ALTITUDE_M: f32 = 2_100.0;
pub const SNAG_ALTITUDE_FADE_M: f32 = 25.0;

// ---------------------------------------------------------------------------
// Blocks, scree, névés

/// Blocks per hectare: background, mineral zone, foot of a cliff.
pub const BLOCKS_PER_HA_BACKGROUND: f32 = 4.0;
pub const BLOCKS_PER_HA_MINERAL: f32 = 60.0;
pub const BLOCKS_PER_HA_CLIFF_FOOT: f32 = 120.0;
/// No block above 40–50° of slope.
pub const BLOCK_CUT_FROM_DEG: f32 = 40.0;
pub const BLOCK_CUT_TO_DEG: f32 = 50.0;
/// A cliff: the ground rises faster than tan(45–55°) within this distance.
pub const CLIFF_PROBE_M: f64 = 25.0;
pub const CLIFF_FROM_DEG: f32 = 45.0;
pub const CLIFF_TO_DEG: f32 = 55.0;
/// Blocks of at least 2 m are drawn to 300 m, smaller ones to 150 m.
pub const BIG_BLOCK_M: f32 = 2.0;
/// Relief palette: rock from 2 450–2 800 m or 32–48° of slope.
pub const ROCK_ALT_FROM_M: f32 = 2_450.0;
pub const ROCK_ALT_TO_M: f32 = 2_800.0;
pub const ROCK_SLOPE_FROM_DEG: f32 = 32.0;
pub const ROCK_SLOPE_TO_DEG: f32 = 48.0;

/// Scree: slope 22–42° (each edge faded over ± 2°), 0.8 clast per m²,
/// generated in 64 m sub-tiles within 120 m of the camera.
pub const SCREE_SLOPE_MIN_DEG: f32 = 22.0;
pub const SCREE_SLOPE_MAX_DEG: f32 = 42.0;
pub const SCREE_SLOPE_FADE_DEG: f32 = 2.0;
pub const CLASTS_PER_M2: f32 = 0.8;
/// Two draws per 1.2 m candidate cell: 0.8 / m² needs more than one.
pub const CLASTS_PER_CANDIDATE: u32 = 2;
pub const SCREE_SUBTILE_M: f64 = 64.0;
pub const SCREE_RADIUS_M: f64 = 120.0;
/// Relief model: scree only above this altitude (faded over 300 m).
pub const SCREE_MODEL_FROM_M: f32 = 1_900.0;
pub const SCREE_MODEL_TO_M: f32 = 2_200.0;

/// Relief model of the névés: effective altitude (Δ = 250 m) and slope.
pub const NEVE_LIMIT_ZEFF_M: f32 = 2_800.0;
pub const NEVE_LIMIT_FADE_M: f32 = 100.0;
pub const NEVE_SLOPE_FROM_DEG: f32 = 35.0;
pub const NEVE_SLOPE_TO_DEG: f32 = 50.0;
/// Concavities hold snow: ground this much below the mean of its
/// neighbours (at `NEVE_CONCAVITY_PROBE_M`) counts fully.
pub const NEVE_CONCAVITY_PROBE_M: f64 = 15.0;
pub const NEVE_CONCAVITY_FROM_M: f32 = 0.3;
pub const NEVE_CONCAVITY_TO_M: f32 = 2.5;
pub const NEVE_P_OPEN: f32 = 0.35;
/// Thickness 0.3 to 1.2 m.
pub const NEVE_MIN_THICKNESS_M: f32 = 0.3;
pub const NEVE_MAX_THICKNESS_M: f32 = 1.2;

// ---------------------------------------------------------------------------
// Exclusions: (void, ramp) in metres. Nothing within the void; the keep
// probability rises along a smoothstep from the void to the ramp distance.

pub const TRAIL_VOID_RAMP_M: (f32, f32) = (2.0, 6.0);
pub const ROAD_VOID_RAMP_M: (f32, f32) = (5.0, 9.0);
pub const REFUGE_VOID_RAMP_M: (f32, f32) = (25.0, 40.0);
pub const LAKE_VOID_RAMP_M: (f32, f32) = (4.0, 10.0);
pub const PHOTO_VOID_RAMP_M: (f32, f32) = (6.0, 12.0);
pub const GPX_VOID_RAMP_M: (f32, f32) = (1.5, 4.0);

// ---------------------------------------------------------------------------
// LOD and visibility (Au sol, factor 1.0)

pub const TREE_FULL_M: f32 = 80.0;
pub const TREE_SIMPLIFIED_M: f32 = 250.0;
pub const TREE_FULL_MAX_TRIANGLES: usize = 1_500;
pub const TREE_SIMPLIFIED_MAX_TRIANGLES: usize = 120;
pub const BLOCK_BIG_RANGE_M: f32 = 300.0;
pub const BLOCK_SMALL_RANGE_M: f32 = 150.0;
/// Clasts are volumes to 70 m, then draped (flattened) to the scree radius.
pub const CLAST_VOLUME_M: f32 = 70.0;
/// Névés are volumes to 500 m, then draped.
pub const NEVE_VOLUME_M: f32 = 500.0;
/// Tree range on foot: 1 500 m, 3 000 m when the budget holds (decision 19).
pub const TREE_RANGE_DEFAULT_M: f32 = 1_500.0;
pub const TREE_RANGE_EXTENDED_M: f32 = 3_000.0;
/// Draped névés go as far as the default tree range.
pub const NEVE_RANGE_M: f32 = 1_500.0;
/// Dithered fade over 10 % of a threshold, at least 5 m; hysteresis ± 3 %.
pub const FADE_SHARE: f32 = 0.10;
pub const FADE_MIN_M: f32 = 5.0;
pub const HYSTERESIS: f32 = 0.03;
/// Distance factors per camera mode.
pub const FACTOR_GROUND: f32 = 1.0;
pub const FACTOR_FLIGHT: f32 = 0.8;
pub const FACTOR_MAP: f32 = 0.7;
/// Map and flight: visibility by height above ground (full below the first
/// value, none from the second).
pub const TREES_HEIGHT_M: (f32, f32) = (400.0, 1_200.0);
pub const ROCKS_HEIGHT_M: (f32, f32) = (150.0, 500.0);
pub const NEVES_HEIGHT_M: (f32, f32) = (800.0, 1_500.0);
/// Nothing at all from this height above ground (map and flight).
pub const NOTHING_ABOVE_M: f32 = 1_500.0;
/// No collision: elements fade out between 2.0 m and 0.8 m of the camera.
pub const NEAR_FADE_M: (f32, f32) = (0.8, 2.0);

// ---------------------------------------------------------------------------
// Density, tint, light

/// Global density: Léger 35 %, Moyen 65 %, Complet 100 % (default).
pub const DENSITY_LEGER: f32 = 0.35;
pub const DENSITY_MOYEN: f32 = 0.65;
pub const DENSITY_COMPLET: f32 = 1.0;
/// Photo and Mélange: an element takes 60 % of the photo under it, 40 % of
/// its base colour.
pub const PHOTO_TINT_SHARE: f32 = 0.6;
/// Under a 3D tree the photo canopy is darkened and desaturated, weighted by
/// the trees' opacity.
pub const UNDERSTORY_DARKEN: f32 = 0.55;
pub const UNDERSTORY_SATURATION: f32 = 0.6;
/// Cast-shadow (received) ranges: trees 150 m, blocks of 1 m and more 60 m.
pub const TREE_SHADOW_M: f32 = 150.0;
pub const BLOCK_SHADOW_M: f32 = 60.0;
pub const BLOCK_SHADOW_MIN_SIZE_M: f32 = 1.0;

// ---------------------------------------------------------------------------
// Performance budget and regulator (decision 18)

pub const MAX_DRAW_CALLS: usize = 40;
pub const MAX_INSTANCES: usize = 45_000;
/// Regulator: steps down when the 90th percentile of the frame time over 2 s
/// exceeds 18.5 ms.
pub const REGULATOR_WINDOW_MS: f64 = 2_000.0;
pub const REGULATOR_SLOW_P90_MS: f64 = 18.5;
pub const REGULATOR_LAST_STEP: u8 = 5;
/// At the last step, still too slow: about 45 fps accepted, elements kept to
/// 400 m.
pub const REGULATOR_FLOOR_RANGE_M: f32 = 400.0;
/// Step effects.
pub const REGULATOR_SHADOW_FACTOR: f32 = 0.5;
pub const REGULATOR_LOD_FACTOR: f32 = 0.75;
pub const REGULATOR_DENSITY_FACTOR: f32 = 0.7;
pub const REGULATOR_IMPOSTOR_CAP_M: f32 = 750.0;
/// Recovery (not in the spec): one step back after 15 s under 14 ms.
pub const REGULATOR_RECOVER_P90_MS: f64 = 14.0;
pub const REGULATOR_RECOVER_MS: f64 = 15_000.0;
/// Frames longer than this are a hidden tab or a stall, not a slow GPU.
pub const IGNORED_FRAME_MS: f64 = 1_000.0;

/// Range rule (decision 19): 15 s on foot at step 0 with the p90 under
/// 14 ms for 15 s → 3 000 m; back to 1 500 m as soon as the regulator leaves
/// step 0 or the p90 exceeds 16.7 ms for 2 s; 20 s before a new rise.
pub const RANGE_RISE_GROUND_S: f64 = 15.0;
pub const RANGE_RISE_P90_MS: f64 = 14.0;
pub const RANGE_RISE_HOLD_S: f64 = 15.0;
pub const RANGE_FALL_P90_MS: f64 = 16.7;
pub const RANGE_FALL_HOLD_S: f64 = 2.0;
pub const RANGE_RISE_AFTER_FALL_S: f64 = 20.0;

// ---------------------------------------------------------------------------
// Missing orthophoto and switch

/// A tile placed without photo is placed again 600 ms after the photo
/// arrives, later while the camera is within 150 m of it.
pub const REGENERATE_DELAY_MS: f64 = 600.0;
pub const REGENERATE_NEAR_M: f64 = 150.0;
/// Switched off: drawing stops at once, GPU memory is freed after 20 s.
pub const RELEASE_AFTER_MS: f64 = 20_000.0;
/// The V announcement, when the panel is closed, stays 2 s.
pub const ANNOUNCE_MS: f64 = 2_000.0;
/// Main-thread generation budget per frame (no worker in the app).
pub const GENERATION_BUDGET_MS: f64 = 1.0;

/// `localStorage` keys (decision 20).
pub const VEGETATION_STORAGE_KEY: &str = "pyrenees3d.vegetation";
pub const VEGETATION_DENSITY_STORAGE_KEY: &str = "pyrenees3d.vegetation.densite";
