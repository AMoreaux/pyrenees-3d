//! Deterministic placement of trees, blocks, clasts and névés (US-21).
//!
//! The local frame is cut into fixed 256 m tiles (column = ⌊x / 256⌋, row =
//! ⌊y / 256⌋, x east and y north from the projection centre, which never
//! moves). Each type has a candidate grid (trees 3 m, blocks 6 m, clasts
//! 1.2 m, névés 5 m); a candidate is moved by ±45 % of the step and kept when
//! its rank `u` in [0, 1) is below `p(x)`. The stored `key = u / p` lets the
//! density act at draw time: an element shows when `key < density`, which is
//! exactly `u < p × density`, so a lower density removes elements and never
//! moves one. Névés ignore the density (key 0).
//!
//! Everything comes from a [`PlacementEnv`] (ground, photo class, OSM areas,
//! exclusion corridors), so the rules run natively in the tests. A tile is
//! generated row by row ([`TileJob::step`]): the viewer has no worker and
//! spends at most about 1 ms per frame on it.

use super::photo::{is_determined, PhotoClass, PhotoSample};
use super::spec::*;
use super::{effective_altitude, smoothstep, tile_seed, CandidateRng, SeedKind};
use crate::ortho::Habillage;
use crate::osm_areas::{segment_distance, AreaFlags, LocalPolygon};

// ---------------------------------------------------------------------------
// Models

/// Tree species (three variants each).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Species {
    /// Pin à crochets, near the tree line.
    HookPine = 0,
    /// Sapin pectiné.
    Fir = 1,
    /// Hêtre.
    Beech = 2,
    /// Pin sylvestre.
    ScotsPine = 3,
}

impl Species {
    pub const ALL: [Species; 4] = [
        Species::HookPine,
        Species::Fir,
        Species::Beech,
        Species::ScotsPine,
    ];

    pub fn is_pine(self) -> bool {
        matches!(self, Species::HookPine | Species::ScotsPine)
    }

    /// Base colour of the crown (sRGB), summer foliage.
    pub fn base_color(self) -> [u8; 3] {
        match self {
            Species::HookPine => [50, 70, 46],
            Species::Fir => [36, 58, 42],
            Species::Beech => [68, 98, 48],
            Species::ScotsPine => [56, 78, 50],
        }
    }

    /// Height range, metres.
    fn height_m(self) -> (f32, f32) {
        match self {
            Species::HookPine => (6.0, 12.0),
            Species::Fir => (16.0, 30.0),
            Species::Beech => (12.0, 22.0),
            Species::ScotsPine => (12.0, 22.0),
        }
    }
}

pub const VARIANTS: u8 = 3;
/// Model ids: trees are `species × 3 + variant` (0..12).
pub const MODEL_SNAG: u8 = 12;
pub const MODEL_BLOCK: u8 = 13; // 13, 14, 15
pub const MODEL_CLAST: u8 = 16;
pub const MODEL_NEVE: u8 = 17;
pub const MODEL_COUNT: usize = 18;

pub fn tree_model(species: Species, variant: u8) -> u8 {
    species as u8 * VARIANTS + variant.min(VARIANTS - 1)
}

/// What a model id is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VegKind {
    Tree,
    Snag,
    Block,
    Clast,
    Neve,
}

pub fn kind_of_model(model: u8) -> VegKind {
    match model {
        0..=11 => VegKind::Tree,
        MODEL_SNAG => VegKind::Snag,
        13..=15 => VegKind::Block,
        MODEL_CLAST => VegKind::Clast,
        _ => VegKind::Neve,
    }
}

pub const SNAG_COLOR: [u8; 3] = [112, 102, 90];
pub const BLOCK_COLOR: [u8; 3] = [150, 146, 138];
pub const CLAST_COLOR: [u8; 3] = [138, 132, 122];
pub const NEVE_COLOR: [u8; 3] = [242, 245, 248];

/// One placed element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub model: u8,
    /// Local metres, east and north.
    pub x: f64,
    pub y: f64,
    /// Ground height at generation (the viewer snaps it to the drawn mesh).
    pub z: f32,
    /// Tree or snag height, block or clast diameter, névé radius (m).
    pub size: f32,
    pub yaw: f32,
    /// Shape parameter 0..1; for a névé its thickness in metres.
    pub shape: f32,
    /// Ground gradient (dz/dx, dz/dy), for draping.
    pub grad: [f32; 2],
    /// sRGB tint (60 / 40 photo rule in Photo and Mélange).
    pub tint: [u8; 3],
    /// Per-instance random byte (thinning by height above ground).
    pub rand: u8,
    /// `u / p`: shown while `key < density`. 0 for névés.
    pub key: f32,
    /// Candidate grid index (global), for the jitter bounds.
    pub grid: [i64; 2],
}

// ---------------------------------------------------------------------------
// Inputs

/// How the photo drives the placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhotoRule {
    /// Photo and Mélange: the photo decides the nature (and the névé mask).
    FollowPhoto,
    /// Relief: OSM, then the altitude / slope / aspect model.
    Relief,
}

/// Photo and Mélange follow the photo (Mélange: the ortho is still visible,
/// so no computed slab may contradict it); Relief uses the model.
pub fn photo_rule(habillage: Habillage) -> PhotoRule {
    match habillage {
        Habillage::Photo | Habillage::Mix(_) => PhotoRule::FollowPhoto,
        Habillage::Relief => PhotoRule::Relief,
    }
}

/// What the placement reads. Coordinates are local metres (east, north).
pub trait PlacementEnv {
    /// Height of the drawn ground.
    fn ground(&self, x: f64, y: f64) -> Option<f32>;
    /// Classified photo; `None` where no ortho tile is loaded.
    fn photo(&self, x: f64, y: f64) -> Option<PhotoSample>;
    fn areas(&self, x: f64, y: f64) -> AreaFlags;
    /// Exclusion corridors: 0 in a void, 1 clear (see [`ExclusionField`]).
    fn exclusion(&self, x: f64, y: f64) -> f32;
}

/// Ground height, slope and aspect at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainSample {
    pub h: f32,
    pub slope_deg: f32,
    /// +1 facing north, −1 facing south, 0 east, west or flat.
    pub north: f32,
    pub grad: [f32; 2],
}

pub fn terrain_at(env: &dyn PlacementEnv, x: f64, y: f64) -> Option<TerrainSample> {
    let h = env.ground(x, y)?;
    let s = GRADIENT_STEP_M;
    let at = |dx: f64, dy: f64| env.ground(x + dx, y + dy).unwrap_or(h);
    let gx = (at(s, 0.0) - at(-s, 0.0)) / (2.0 * s as f32);
    let gy = (at(0.0, s) - at(0.0, -s)) / (2.0 * s as f32);
    let g = gx.hypot(gy);
    Some(TerrainSample {
        h,
        slope_deg: g.atan().to_degrees(),
        // The outward normal leans against the gradient.
        north: if g > 1e-6 { -gy / g } else { 0.0 },
        grad: [gx, gy],
    })
}

// ---------------------------------------------------------------------------
// Probabilities

fn fade_down(x: f32, centre: f32, half: f32) -> f32 {
    1.0 - smoothstep(centre - half, centre + half, x)
}

/// Relief palette weight of rock (altitude or slope).
pub fn model_rock(t: &TerrainSample) -> f32 {
    smoothstep(ROCK_ALT_FROM_M, ROCK_ALT_TO_M, t.h).max(smoothstep(
        ROCK_SLOPE_FROM_DEG,
        ROCK_SLOPE_TO_DEG,
        t.slope_deg,
    ))
}

/// Dense-forest and isolated-pine weights of the model (effective altitude
/// with Δ = 120 m, slope).
pub fn tree_envelope(t: &TerrainSample) -> (f32, f32) {
    let zeff = effective_altitude(t.h, t.north, t.slope_deg, DELTA_TREES_M);
    let forest = fade_down(zeff, FOREST_LIMIT_M, FOREST_LIMIT_FADE_M)
        * fade_down(t.slope_deg, FOREST_SLOPE_DEG, FOREST_SLOPE_FADE_DEG);
    let isolated = fade_down(zeff, ISOLATED_LIMIT_ZEFF_M, ISOLATED_LIMIT_FADE_M)
        * fade_down(t.slope_deg, ISOLATED_SLOPE_DEG, ISOLATED_SLOPE_FADE_DEG);
    (forest, isolated)
}

fn relief_tree_p(flags: AreaFlags, forest: f32, isolated: f32) -> f32 {
    let base = forest
        * if flags.forest {
            TREE_P_OSM_FOREST
        } else {
            TREE_P_MODEL_FOREST
        };
    let p = base.max(isolated * TREE_P_ISOLATED);
    if flags.scree || flags.bare_rock {
        p * TREE_P_ON_ROCK_FACTOR
    } else {
        p
    }
}

/// Keep probability of a 3 m tree candidate. With the photo: canopy cover
/// times the model envelope, nothing on grass, snow or water (even in an
/// OSM forest), half the Relief rule where the cell is undetermined.
pub fn tree_probability(
    rule: PhotoRule,
    photo: Option<&PhotoSample>,
    flags: AreaFlags,
    t: &TerrainSample,
) -> f32 {
    if flags.water || flags.glacier {
        return 0.0;
    }
    let (forest, isolated) = tree_envelope(t);
    match (rule, photo) {
        (PhotoRule::FollowPhoto, Some(s)) => {
            if !is_determined(s.confidence) || s.class == PhotoClass::Shadow {
                return relief_tree_p(flags, forest, isolated) / UNDETERMINED_DENSITY_DIVISOR;
            }
            match s.class {
                PhotoClass::Grass | PhotoClass::Snow | PhotoClass::Water | PhotoClass::NoPhoto => {
                    0.0
                }
                _ => s.canopy_cover * forest.max(isolated) * TREE_MAX_P,
            }
        }
        _ => relief_tree_p(flags, forest, isolated),
    }
}

/// Species weights at an effective altitude: beech and Scots pine low,
/// fir in the middle, hook pine up to the tree line.
pub fn species_weights(zeff: f32) -> [f32; 4] {
    let hook = smoothstep(1_650.0, 1_900.0, zeff);
    let fir = smoothstep(1_200.0, 1_450.0, zeff) * (1.0 - smoothstep(1_700.0, 1_950.0, zeff));
    let beech = 1.0 - smoothstep(1_500.0, 1_750.0, zeff);
    let scots = 0.6 * (1.0 - smoothstep(1_650.0, 1_850.0, zeff));
    [hook, fir, beech, scots]
}

pub fn pick_species(zeff: f32, r: f32) -> Species {
    let w = species_weights(zeff);
    let total: f32 = w.iter().sum();
    if total <= 0.0 {
        return Species::HookPine;
    }
    let mut acc = 0.0;
    for (i, weight) in w.iter().enumerate() {
        acc += weight / total;
        if r < acc {
            return Species::ALL[i];
        }
    }
    Species::ALL[3]
}

/// Share of the pines that are snags at a real altitude: 3 % above 2 100 m.
pub fn snag_share(h: f32) -> f32 {
    SNAG_SHARE
        * smoothstep(
            SNAG_MIN_ALTITUDE_M - SNAG_ALTITUDE_FADE_M,
            SNAG_MIN_ALTITUDE_M + SNAG_ALTITUDE_FADE_M,
            h,
        )
}

/// Mineral weight 0..1 and the density multiplier of the cell.
fn mineral(rule: PhotoRule, photo: Option<&PhotoSample>, relief: f32) -> Option<(f32, f32)> {
    match (rule, photo) {
        (PhotoRule::FollowPhoto, Some(s)) => {
            if !is_determined(s.confidence) || s.class == PhotoClass::Shadow {
                return Some((relief, 1.0 / UNDETERMINED_DENSITY_DIVISOR));
            }
            match s.class {
                PhotoClass::Rock | PhotoClass::Mineral => Some((1.0, 1.0)),
                PhotoClass::Snow | PhotoClass::Water => None,
                _ => Some((0.0, 1.0)),
            }
        }
        _ => Some((relief, 1.0)),
    }
}

/// Blocks per hectare: 4 in the background, 60 in a mineral zone, 120 at
/// the foot of a cliff, none above 40–50°.
pub fn block_density_per_ha(
    rule: PhotoRule,
    photo: Option<&PhotoSample>,
    flags: AreaFlags,
    t: &TerrainSample,
    cliff: f32,
) -> f32 {
    if flags.water || flags.glacier {
        return 0.0;
    }
    let relief = if flags.scree || flags.bare_rock {
        1.0
    } else {
        model_rock(t)
    };
    let Some((m, k)) = mineral(rule, photo, relief) else {
        return 0.0;
    };
    let per_ha = (BLOCKS_PER_HA_BACKGROUND
        + (BLOCKS_PER_HA_MINERAL - BLOCKS_PER_HA_BACKGROUND) * m)
        .max(BLOCKS_PER_HA_CLIFF_FOOT * cliff);
    per_ha * k * (1.0 - smoothstep(BLOCK_CUT_FROM_DEG, BLOCK_CUT_TO_DEG, t.slope_deg))
}

/// Scree weight of the slope: 22–42°, smooth edges.
pub fn scree_slope(slope_deg: f32) -> f32 {
    smoothstep(
        SCREE_SLOPE_MIN_DEG - SCREE_SLOPE_FADE_DEG,
        SCREE_SLOPE_MIN_DEG + SCREE_SLOPE_FADE_DEG,
        slope_deg,
    ) * (1.0
        - smoothstep(
            SCREE_SLOPE_MAX_DEG - SCREE_SLOPE_FADE_DEG,
            SCREE_SLOPE_MAX_DEG + SCREE_SLOPE_FADE_DEG,
            slope_deg,
        ))
}

/// Clasts per m² at a point (0.8 on sure scree).
pub fn clast_density_per_m2(
    rule: PhotoRule,
    photo: Option<&PhotoSample>,
    flags: AreaFlags,
    t: &TerrainSample,
) -> f32 {
    if flags.water || flags.glacier {
        return 0.0;
    }
    let model = model_rock(t) * smoothstep(SCREE_MODEL_FROM_M, SCREE_MODEL_TO_M, t.h);
    let relief = if flags.scree {
        1.0
    } else if flags.bare_rock {
        0.5f32.max(model)
    } else {
        model
    };
    let Some((m, k)) = mineral(rule, photo, relief) else {
        return 0.0;
    };
    CLASTS_PER_M2 * scree_slope(t.slope_deg) * m * k
}

/// Névé probability and strength (thickness driver), decision 17: in Photo
/// and Mélange only on sure snow (≥ 0.7) in a patch of ≥ 50 m²; in Relief,
/// and where the photo is missing, from effective altitude (Δ = 250 m),
/// slope and concavity. Never on an OSM glacier. Not affected by density.
pub fn neve_probability(
    rule: PhotoRule,
    photo: Option<&PhotoSample>,
    flags: AreaFlags,
    t: &TerrainSample,
    concavity_m: f32,
) -> f32 {
    if flags.glacier || flags.water {
        return 0.0;
    }
    match (rule, photo) {
        (PhotoRule::FollowPhoto, Some(s)) => {
            let sure = s.class == PhotoClass::Snow && s.confidence >= SNOW_CONFIDENCE - 1e-3;
            if sure && s.snow_patch {
                1.0
            } else {
                0.0
            }
        }
        _ => {
            let zeff = effective_altitude(t.h, t.north, t.slope_deg, DELTA_NEVES_M);
            let snow = smoothstep(
                NEVE_LIMIT_ZEFF_M - NEVE_LIMIT_FADE_M,
                NEVE_LIMIT_ZEFF_M + NEVE_LIMIT_FADE_M,
                zeff,
            ) * (1.0 - smoothstep(NEVE_SLOPE_FROM_DEG, NEVE_SLOPE_TO_DEG, t.slope_deg));
            let hollow = smoothstep(NEVE_CONCAVITY_FROM_M, NEVE_CONCAVITY_TO_M, -concavity_m);
            snow * (NEVE_P_OPEN + (1.0 - NEVE_P_OPEN) * hollow)
        }
    }
}

/// Névé thickness from its strength 0..1: 0.3 to 1.2 m.
pub fn neve_thickness(strength: f32) -> f32 {
    NEVE_MIN_THICKNESS_M + (NEVE_MAX_THICKNESS_M - NEVE_MIN_THICKNESS_M) * strength.clamp(0.0, 1.0)
}

/// 60 % photo under the element, 40 % base colour (Photo and Mélange).
pub fn photo_tint(rule: PhotoRule, photo: Option<&PhotoSample>, base: [u8; 3]) -> [u8; 3] {
    match (rule, photo) {
        (PhotoRule::FollowPhoto, Some(s)) => {
            let mut out = [0u8; 3];
            for c in 0..3 {
                out[c] = (PHOTO_TINT_SHARE * f32::from(s.tint[c])
                    + (1.0 - PHOTO_TINT_SHARE) * f32::from(base[c]))
                .round() as u8;
            }
            out
        }
        _ => base,
    }
}

// ---------------------------------------------------------------------------
// Exclusions

/// Objects that keep a corridor free (design table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExclusionKind {
    /// US-19 trail, even when the layer is hidden.
    Trail,
    Road,
    /// US-20 refuge.
    Refuge,
    Lake,
    /// Photo point.
    Photo,
    /// GPX track, while it is loaded.
    Gpx,
}

impl ExclusionKind {
    pub const ALL: [ExclusionKind; 6] = [
        ExclusionKind::Trail,
        ExclusionKind::Road,
        ExclusionKind::Refuge,
        ExclusionKind::Lake,
        ExclusionKind::Photo,
        ExclusionKind::Gpx,
    ];

    /// (void, ramp) in metres.
    pub fn void_ramp(self) -> (f32, f32) {
        match self {
            ExclusionKind::Trail => TRAIL_VOID_RAMP_M,
            ExclusionKind::Road => ROAD_VOID_RAMP_M,
            ExclusionKind::Refuge => REFUGE_VOID_RAMP_M,
            ExclusionKind::Lake => LAKE_VOID_RAMP_M,
            ExclusionKind::Photo => PHOTO_VOID_RAMP_M,
            ExclusionKind::Gpx => GPX_VOID_RAMP_M,
        }
    }
}

/// `highway` values handled with the trail corridor; the others are roads.
pub fn is_path_like(highway: &str) -> bool {
    matches!(
        highway,
        "path" | "footway" | "steps" | "via_ferrata" | "bridleway" | "cycleway"
    )
}

/// Keep factor at `distance` from an object: 0 in the void, then a
/// smoothstep to 1 at the ramp distance.
pub fn exclusion_factor(kind: ExclusionKind, distance: f32) -> f32 {
    let (void, ramp) = kind.void_ramp();
    if distance < void {
        0.0
    } else {
        smoothstep(void, ramp, distance)
    }
}

const FIELD_BUCKET_M: f64 = 32.0;
const MAX_RAMP_M: f64 = 40.0;

#[derive(Clone, Copy, Debug)]
enum Shape {
    Segment([f64; 2], [f64; 2]),
    Point([f64; 2]),
}

/// Corridors around one tile: segments and points bucketed every 32 m, the
/// lakes near it. `factor` is the minimum keep factor over every object.
#[derive(Clone, Debug)]
pub struct ExclusionField {
    min: [f64; 2],
    cols: usize,
    rows: usize,
    items: Vec<(ExclusionKind, Shape)>,
    buckets: Vec<Vec<u32>>,
    lakes: Vec<LocalPolygon>,
}

impl ExclusionField {
    /// A field covering the rectangle `min`–`max` (local metres), grown by
    /// the largest candidate jitter so the edge candidates are covered too.
    pub fn new(min: [f64; 2], max: [f64; 2]) -> Self {
        let pad = JITTER * BLOCK_STEP_M + 1.0;
        let (min, max) = ([min[0] - pad, min[1] - pad], [max[0] + pad, max[1] + pad]);
        let cols = (((max[0] - min[0]) / FIELD_BUCKET_M).ceil() as usize).max(1);
        let rows = (((max[1] - min[1]) / FIELD_BUCKET_M).ceil() as usize).max(1);
        Self {
            min,
            cols,
            rows,
            items: Vec::new(),
            buckets: vec![Vec::new(); cols * rows],
            lakes: Vec::new(),
        }
    }

    fn insert(&mut self, kind: ExclusionKind, shape: Shape) {
        let reach = f64::from(kind.void_ramp().1);
        let (lo, hi) = match shape {
            Shape::Segment(a, b) => (
                [a[0].min(b[0]), a[1].min(b[1])],
                [a[0].max(b[0]), a[1].max(b[1])],
            ),
            Shape::Point(p) => (p, p),
        };
        let c0 = ((lo[0] - reach - self.min[0]) / FIELD_BUCKET_M).floor();
        let c1 = ((hi[0] + reach - self.min[0]) / FIELD_BUCKET_M).floor();
        let r0 = ((lo[1] - reach - self.min[1]) / FIELD_BUCKET_M).floor();
        let r1 = ((hi[1] + reach - self.min[1]) / FIELD_BUCKET_M).floor();
        if c1 < 0.0 || r1 < 0.0 || c0 >= self.cols as f64 || r0 >= self.rows as f64 {
            return;
        }
        let index = self.items.len() as u32;
        self.items.push((kind, shape));
        for r in (r0.max(0.0) as usize)..=(r1 as usize).min(self.rows - 1) {
            for c in (c0.max(0.0) as usize)..=(c1 as usize).min(self.cols - 1) {
                self.buckets[r * self.cols + c].push(index);
            }
        }
    }

    pub fn add_polyline(&mut self, kind: ExclusionKind, points: &[[f64; 2]]) {
        for pair in points.windows(2) {
            self.insert(kind, Shape::Segment(pair[0], pair[1]));
        }
    }

    pub fn add_point(&mut self, kind: ExclusionKind, p: [f64; 2]) {
        self.insert(kind, Shape::Point(p));
    }

    /// A mapped lake: nothing inside, the lake corridor around its shore.
    pub fn add_lake(&mut self, lake: &LocalPolygon) {
        let reach = MAX_RAMP_M;
        if lake.max[0] < self.min[0] - reach
            || lake.max[1] < self.min[1] - reach
            || lake.min[0] > self.min[0] + self.cols as f64 * FIELD_BUCKET_M + reach
            || lake.min[1] > self.min[1] + self.rows as f64 * FIELD_BUCKET_M + reach
        {
            return;
        }
        self.lakes.push(lake.clone());
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.lakes.is_empty()
    }

    /// Minimum keep factor over every object at `(x, y)`.
    pub fn factor(&self, x: f64, y: f64) -> f32 {
        let mut f = 1.0f32;
        let c = ((x - self.min[0]) / FIELD_BUCKET_M).floor();
        let r = ((y - self.min[1]) / FIELD_BUCKET_M).floor();
        if c >= 0.0 && r >= 0.0 && (c as usize) < self.cols && (r as usize) < self.rows {
            for &i in &self.buckets[r as usize * self.cols + c as usize] {
                let (kind, shape) = self.items[i as usize];
                let d = match shape {
                    Shape::Segment(a, b) => segment_distance([x, y], a, b),
                    Shape::Point(p) => (x - p[0]).hypot(y - p[1]),
                };
                f = f.min(exclusion_factor(kind, d as f32));
                if f <= 0.0 {
                    return 0.0;
                }
            }
        }
        let (_, ramp) = ExclusionKind::Lake.void_ramp();
        for lake in &self.lakes {
            if x < lake.min[0] - f64::from(ramp)
                || y < lake.min[1] - f64::from(ramp)
                || x > lake.max[0] + f64::from(ramp)
                || y > lake.max[1] + f64::from(ramp)
            {
                continue;
            }
            if lake.contains(x, y) {
                return 0.0;
            }
            let d = lake.edge_distance(x, y) as f32;
            f = f.min(exclusion_factor(ExclusionKind::Lake, d));
            if f <= 0.0 {
                return 0.0;
            }
        }
        f
    }
}

// ---------------------------------------------------------------------------
// Tile jobs

/// Tile of a local position.
pub fn tile_of(x: f64, y: f64) -> (i32, i32) {
    ((x / TILE_M).floor() as i32, (y / TILE_M).floor() as i32)
}

/// Scree sub-tile (64 m) of a local position.
pub fn subtile_of(x: f64, y: f64) -> (i32, i32) {
    (
        (x / SCREE_SUBTILE_M).floor() as i32,
        (y / SCREE_SUBTILE_M).floor() as i32,
    )
}

/// One kind of generation (each has its own seed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JobKind {
    Trees,
    Blocks,
    Neves,
    /// 64 m scree sub-tiles.
    Clasts,
}

impl JobKind {
    fn stage(self) -> Stage {
        match self {
            JobKind::Trees => Stage::Trees,
            JobKind::Blocks => Stage::Blocks,
            JobKind::Neves => Stage::Neves,
            JobKind::Clasts => Stage::Clasts,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Trees,
    Blocks,
    Neves,
    Clasts,
    Done,
}

/// Generation of one 256 m tile (trees, blocks, névés) or of one 64 m scree
/// sub-tile (clasts), row by row.
#[derive(Clone, Debug)]
pub struct TileJob {
    pub col: i32,
    pub row: i32,
    pub scree: bool,
    pub rule: PhotoRule,
    /// Only one kind (the viewer generates each kind where it is in range).
    single: bool,
    stage: Stage,
    next_row: i64,
    out: Vec<Placed>,
    /// Coarsest photo zoom read; `None` when no photo was read.
    pub photo_zoom_min: Option<u8>,
    /// Some candidate fell back to the Relief rules for lack of a photo.
    pub missing_photo: bool,
}

/// Grid index range `[first, end)` of step `step` over `[a, b)`.
fn grid_range(a: f64, b: f64, step: f64) -> (i64, i64) {
    ((a / step).ceil() as i64, (b / step).ceil() as i64)
}

impl TileJob {
    pub fn tile(col: i32, row: i32, rule: PhotoRule) -> Self {
        Self::new(col, row, false, rule)
    }

    pub fn scree(col: i32, row: i32, rule: PhotoRule) -> Self {
        Self::new(col, row, true, rule)
    }

    /// One kind only: trees, blocks or névés of a 256 m tile, or the
    /// clasts of a 64 m sub-tile. The same elements as in a full job.
    pub fn of_kind(kind: JobKind, col: i32, row: i32, rule: PhotoRule) -> Self {
        let mut job = Self::new(col, row, kind == JobKind::Clasts, rule);
        job.single = true;
        job.stage = kind.stage();
        job
    }

    fn new(col: i32, row: i32, scree: bool, rule: PhotoRule) -> Self {
        Self {
            col,
            row,
            scree,
            rule,
            single: false,
            stage: if scree { Stage::Clasts } else { Stage::Trees },
            next_row: i64::MIN,
            out: Vec::new(),
            photo_zoom_min: None,
            missing_photo: false,
        }
    }

    pub fn size_m(&self) -> f64 {
        if self.scree {
            SCREE_SUBTILE_M
        } else {
            TILE_M
        }
    }

    /// South-west corner, local metres.
    pub fn origin(&self) -> [f64; 2] {
        let s = self.size_m();
        [f64::from(self.col) * s, f64::from(self.row) * s]
    }

    pub fn done(&self) -> bool {
        self.stage == Stage::Done
    }

    fn step_m(&self) -> f64 {
        match self.stage {
            Stage::Trees => TREE_STEP_M,
            Stage::Blocks => BLOCK_STEP_M,
            Stage::Neves => NEVE_STEP_M,
            _ => CLAST_STEP_M,
        }
    }

    fn seed_kind(&self) -> SeedKind {
        match self.stage {
            Stage::Trees => SeedKind::Trees,
            Stage::Blocks => SeedKind::Blocks,
            Stage::Neves => SeedKind::Neves,
            _ => SeedKind::Clasts,
        }
    }

    /// Runs up to `rows` candidate rows. True once the job is done.
    pub fn step(&mut self, env: &dyn PlacementEnv, rows: u32) -> bool {
        let mut left = rows;
        while left > 0 && self.stage != Stage::Done {
            let step = self.step_m();
            let o = self.origin();
            let s = self.size_m();
            let (j0, j1) = grid_range(o[1], o[1] + s, step);
            if self.next_row == i64::MIN {
                self.next_row = j0;
            }
            if self.next_row >= j1 {
                self.stage = match self.stage {
                    _ if self.single => Stage::Done,
                    Stage::Trees => Stage::Blocks,
                    Stage::Blocks => Stage::Neves,
                    _ => Stage::Done,
                };
                self.next_row = i64::MIN;
                continue;
            }
            let (i0, i1) = grid_range(o[0], o[0] + s, step);
            let seed = tile_seed(self.col, self.row, self.seed_kind(), GENERATOR_VERSION);
            let gj = self.next_row;
            for gi in i0..i1 {
                let mut rng = CandidateRng::new(seed, (gi - i0) as u32, (gj - j0) as u32);
                match self.stage {
                    Stage::Trees => self.tree(env, &mut rng, gi, gj),
                    Stage::Blocks => self.block(env, &mut rng, gi, gj),
                    Stage::Neves => self.neve(env, &mut rng, gi, gj),
                    _ => self.clasts(env, &mut rng, gi, gj),
                }
            }
            self.next_row += 1;
            left -= 1;
        }
        self.done()
    }

    /// The placed elements, by key (a density is a prefix of each model).
    pub fn finish(mut self) -> Vec<Placed> {
        self.out.sort_by(|a, b| a.key.total_cmp(&b.key));
        self.out
    }

    fn photo(&mut self, env: &dyn PlacementEnv, x: f64, y: f64) -> Option<PhotoSample> {
        if self.rule != PhotoRule::FollowPhoto {
            return None;
        }
        let sample = env.photo(x, y);
        match &sample {
            Some(s) => {
                self.photo_zoom_min = Some(self.photo_zoom_min.map_or(s.zoom, |z| z.min(s.zoom)))
            }
            None => self.missing_photo = true,
        }
        sample
    }

    fn position(rng: &mut CandidateRng, gi: i64, gj: i64, step: f64) -> (f64, f64) {
        let jx = (f64::from(rng.next_f32()) - 0.5) * 2.0 * JITTER;
        let jy = (f64::from(rng.next_f32()) - 0.5) * 2.0 * JITTER;
        ((gi as f64 + 0.5 + jx) * step, (gj as f64 + 0.5 + jy) * step)
    }

    fn tree(&mut self, env: &dyn PlacementEnv, rng: &mut CandidateRng, gi: i64, gj: i64) {
        let (x, y) = Self::position(rng, gi, gj, TREE_STEP_M);
        let u = rng.next_f32();
        let (r_species, r_size, r_yaw, r_shape, r_rand, r_snag, r_variant) = (
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
        );
        // No probability can reach this rank: skip the lookups.
        if u >= TREE_MAX_P.max(TREE_P_OSM_FOREST) {
            return;
        }
        let excl = env.exclusion(x, y);
        if excl <= 0.0 {
            return;
        }
        let Some(t) = terrain_at(env, x, y) else {
            return;
        };
        let flags = env.areas(x, y);
        let photo = self.photo(env, x, y);
        let p = tree_probability(self.rule, photo.as_ref(), flags, &t) * excl;
        if p <= 0.0 || u >= p {
            return;
        }
        let zeff = effective_altitude(t.h, t.north, t.slope_deg, DELTA_TREES_M);
        let species = pick_species(zeff, r_species);
        let (lo, hi) = species.height_m();
        let shrink = 1.0 - 0.45 * smoothstep(2_000.0, 2_350.0, zeff);
        let size = (lo + (hi - lo) * r_size) * shrink;
        let snag = species.is_pine() && r_snag < snag_share(t.h);
        let (model, base) = if snag {
            (MODEL_SNAG, SNAG_COLOR)
        } else {
            (
                tree_model(species, (r_variant * f32::from(VARIANTS)) as u8),
                species.base_color(),
            )
        };
        self.out.push(Placed {
            model,
            x,
            y,
            z: t.h,
            size,
            yaw: r_yaw * std::f32::consts::TAU,
            shape: r_shape,
            grad: t.grad,
            tint: photo_tint(self.rule, photo.as_ref(), base),
            rand: (r_rand * 255.0) as u8,
            key: u / p,
            grid: [gi, gj],
        });
    }

    fn block(&mut self, env: &dyn PlacementEnv, rng: &mut CandidateRng, gi: i64, gj: i64) {
        let (x, y) = Self::position(rng, gi, gj, BLOCK_STEP_M);
        let u = rng.next_f32();
        let (r_size, r_yaw, r_shape, r_rand, r_variant) = (
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
            rng.next_f32(),
        );
        let cell_ha = (BLOCK_STEP_M * BLOCK_STEP_M / 10_000.0) as f32;
        if u >= BLOCKS_PER_HA_CLIFF_FOOT * cell_ha {
            return;
        }
        let excl = env.exclusion(x, y);
        if excl <= 0.0 {
            return;
        }
        let Some(t) = terrain_at(env, x, y) else {
            return;
        };
        let flags = env.areas(x, y);
        let photo = self.photo(env, x, y);
        let probe = CLIFF_PROBE_M;
        let rise = [(probe, 0.0), (-probe, 0.0), (0.0, probe), (0.0, -probe)]
            .iter()
            .filter_map(|(dx, dy)| env.ground(x + dx, y + dy))
            .map(|h| (h - t.h) / probe as f32)
            .fold(0.0f32, f32::max);
        let cliff = smoothstep(
            CLIFF_FROM_DEG.to_radians().tan(),
            CLIFF_TO_DEG.to_radians().tan(),
            rise,
        );
        let per_ha = block_density_per_ha(self.rule, photo.as_ref(), flags, &t, cliff);
        let p = (per_ha * cell_ha).min(1.0) * excl;
        if p <= 0.0 || u >= p {
            return;
        }
        let size = 0.6 + 3.4 * r_size.powf(2.5) + 1.0 * cliff * r_size;
        self.out.push(Placed {
            model: MODEL_BLOCK + (r_variant * 3.0) as u8 % 3,
            x,
            y,
            z: t.h,
            size,
            yaw: r_yaw * std::f32::consts::TAU,
            shape: r_shape,
            grad: t.grad,
            tint: photo_tint(self.rule, photo.as_ref(), BLOCK_COLOR),
            rand: (r_rand * 255.0) as u8,
            key: u / p,
            grid: [gi, gj],
        });
    }

    fn neve(&mut self, env: &dyn PlacementEnv, rng: &mut CandidateRng, gi: i64, gj: i64) {
        let (x, y) = Self::position(rng, gi, gj, NEVE_STEP_M);
        let u = rng.next_f32();
        let (r_size, r_yaw, r_rand) = (rng.next_f32(), rng.next_f32(), rng.next_f32());
        let excl = env.exclusion(x, y);
        if excl <= 0.0 {
            return;
        }
        let Some(t) = terrain_at(env, x, y) else {
            return;
        };
        let flags = env.areas(x, y);
        let photo = self.photo(env, x, y);
        let probe = NEVE_CONCAVITY_PROBE_M;
        let around: Vec<f32> = [(probe, 0.0), (-probe, 0.0), (0.0, probe), (0.0, -probe)]
            .iter()
            .filter_map(|(dx, dy)| env.ground(x + dx, y + dy))
            .collect();
        let concavity = if around.is_empty() {
            0.0
        } else {
            t.h - around.iter().sum::<f32>() / around.len() as f32
        };
        let p = neve_probability(self.rule, photo.as_ref(), flags, &t, concavity) * excl;
        if p <= 0.0 || u >= p {
            return;
        }
        let strength = photo.map_or(p, |s| s.confidence);
        self.out.push(Placed {
            model: MODEL_NEVE,
            x,
            y,
            z: t.h,
            size: 4.5 + 2.5 * r_size,
            yaw: r_yaw * std::f32::consts::TAU,
            shape: neve_thickness(strength),
            grad: t.grad,
            tint: NEVE_COLOR,
            rand: (r_rand * 255.0) as u8,
            // The density never removes a névé.
            key: 0.0,
            grid: [gi, gj],
        });
    }

    fn clasts(&mut self, env: &dyn PlacementEnv, rng: &mut CandidateRng, gi: i64, gj: i64) {
        // Two draws per cell, each with its own position and rank.
        let draws: Vec<_> = (0..CLASTS_PER_CANDIDATE)
            .map(|_| {
                let (x, y) = Self::position(rng, gi, gj, CLAST_STEP_M);
                (
                    x,
                    y,
                    rng.next_f32(),
                    rng.next_f32(),
                    rng.next_f32(),
                    rng.next_f32(),
                )
            })
            .collect();
        let per_draw = (CLAST_STEP_M * CLAST_STEP_M) as f32 / CLASTS_PER_CANDIDATE as f32;
        for (x, y, u, r_size, r_yaw, r_rand) in draws {
            if u >= CLASTS_PER_M2 * per_draw {
                continue;
            }
            let excl = env.exclusion(x, y);
            if excl <= 0.0 {
                continue;
            }
            let Some(t) = terrain_at(env, x, y) else {
                continue;
            };
            let flags = env.areas(x, y);
            let photo = self.photo(env, x, y);
            let p = (clast_density_per_m2(self.rule, photo.as_ref(), flags, &t) * per_draw)
                .min(1.0)
                * excl;
            if p <= 0.0 || u >= p {
                continue;
            }
            self.out.push(Placed {
                model: MODEL_CLAST,
                x,
                y,
                z: t.h,
                size: 0.2 + 0.4 * r_size * r_size,
                yaw: r_yaw * std::f32::consts::TAU,
                shape: r_size,
                grad: t.grad,
                tint: photo_tint(self.rule, photo.as_ref(), CLAST_COLOR),
                rand: (r_rand * 255.0) as u8,
                key: u / p,
                grid: [gi, gj],
            });
        }
    }
}

/// Runs a whole job (tests, small tiles).
pub fn generate(mut job: TileJob, env: &dyn PlacementEnv) -> Vec<Placed> {
    while !job.step(env, 64) {}
    job.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vegetation::photo::PhotoSource;

    /// A test world: ground from a closure, one photo class everywhere
    /// (or none), OSM flags and an exclusion field.
    struct World {
        ground: Box<dyn Fn(f64, f64) -> f32>,
        photo: Option<PhotoSample>,
        flags: AreaFlags,
        field: Option<ExclusionField>,
    }

    impl PlacementEnv for World {
        fn ground(&self, x: f64, y: f64) -> Option<f32> {
            Some((self.ground)(x, y))
        }
        fn photo(&self, _x: f64, _y: f64) -> Option<PhotoSample> {
            self.photo
        }
        fn areas(&self, _x: f64, _y: f64) -> AreaFlags {
            self.flags
        }
        fn exclusion(&self, x: f64, y: f64) -> f32 {
            self.field.as_ref().map_or(1.0, |f| f.factor(x, y))
        }
    }

    fn sample(class: PhotoClass, confidence: f32, cover: f32) -> PhotoSample {
        PhotoSample {
            class,
            confidence,
            canopy_cover: cover,
            snow_patch: false,
            tint: [40, 60, 40],
            zoom: 17,
            source: PhotoSource::Pnoa,
        }
    }

    fn flat(h: f32) -> World {
        World {
            ground: Box::new(move |_, _| h),
            photo: None,
            flags: AreaFlags::default(),
            field: None,
        }
    }

    fn forest_world() -> World {
        let mut w = flat(1_600.0);
        w.photo = Some(sample(PhotoClass::Canopy, 0.9, 1.0));
        w
    }

    #[test]
    fn same_tile_same_instances() {
        let world = forest_world();
        let a = generate(TileJob::tile(4, -3, PhotoRule::FollowPhoto), &world);
        let b = generate(TileJob::tile(4, -3, PhotoRule::FollowPhoto), &world);
        assert!(a.len() > 1_000, "{}", a.len());
        assert_eq!(a, b);
        // Generating in one go or row by row gives the same result.
        let mut job = TileJob::tile(4, -3, PhotoRule::FollowPhoto);
        while !job.step(&world, 1) {}
        assert_eq!(job.finish(), a);
        // Kind by kind: the same elements.
        let mut parts = Vec::new();
        for kind in [JobKind::Trees, JobKind::Blocks, JobKind::Neves] {
            parts.extend(generate(
                TileJob::of_kind(kind, 4, -3, PhotoRule::FollowPhoto),
                &world,
            ));
        }
        parts.sort_by(|a, b| a.key.total_cmp(&b.key));
        assert_eq!(parts, a);
        // Another tile is different.
        let c = generate(TileJob::tile(5, -3, PhotoRule::FollowPhoto), &world);
        assert_ne!(a[0].x, c[0].x);
    }

    #[test]
    fn density_only_removes_elements() {
        let world = forest_world();
        let all = generate(TileJob::tile(0, 0, PhotoRule::FollowPhoto), &world);
        let shown = |d: f32| -> Vec<Placed> { all.iter().filter(|p| p.key < d).copied().collect() };
        let leger = shown(crate::vegetation::Density::Leger.factor());
        let moyen = shown(crate::vegetation::Density::Moyen.factor());
        let complet = shown(crate::vegetation::Density::Complet.factor());
        assert_eq!(complet.len(), all.len());
        // Léger ⊂ Moyen ⊂ Complet, with identical positions.
        for p in &leger {
            assert!(moyen.contains(p));
        }
        for p in &moyen {
            assert!(complet.contains(p));
        }
        let ratio = leger.len() as f32 / complet.len() as f32;
        assert!((ratio - 0.35).abs() < 0.04, "{ratio}");
        // The sorted keys make each density a prefix.
        assert!(all.windows(2).all(|w| w[0].key <= w[1].key));
        assert_eq!(&all[..leger.len()], &leger[..]);
    }

    #[test]
    fn jitter_stays_within_45_percent() {
        let mut world = forest_world();
        world.ground = Box::new(|x, y| 1_600.0 + (x * 0.3 + y * 0.1) as f32);
        let all = generate(TileJob::tile(-2, 1, PhotoRule::FollowPhoto), &world);
        let mut max = 0.0f64;
        for p in all
            .iter()
            .filter(|p| kind_of_model(p.model) == VegKind::Tree)
        {
            let cx = (p.grid[0] as f64 + 0.5) * TREE_STEP_M;
            let cy = (p.grid[1] as f64 + 0.5) * TREE_STEP_M;
            let dx = (p.x - cx).abs() / TREE_STEP_M;
            let dy = (p.y - cy).abs() / TREE_STEP_M;
            assert!(dx <= JITTER + 1e-9 && dy <= JITTER + 1e-9, "{dx} {dy}");
            max = max.max(dx).max(dy);
            // Its grid cell starts in this tile.
            let (gx, gy) = (
                p.grid[0] as f64 * TREE_STEP_M,
                p.grid[1] as f64 * TREE_STEP_M,
            );
            assert_eq!(tile_of(gx, gy), (-2, 1));
        }
        assert!(max > 0.4, "jitter is used: {max}");
    }

    #[test]
    fn no_tree_on_photographed_grass_even_in_an_osm_forest() {
        let mut world = flat(1_600.0);
        world.photo = Some(sample(PhotoClass::Grass, 0.9, 0.0));
        world.flags.forest = true;
        let all = generate(TileJob::tile(0, 0, PhotoRule::FollowPhoto), &world);
        assert!(all.iter().all(|p| kind_of_model(p.model) != VegKind::Tree));
        // Undetermined cells: half of the Relief rule.
        let s = sample(PhotoClass::Grass, 0.4, 0.0);
        let t = TerrainSample {
            h: 1_600.0,
            slope_deg: 10.0,
            north: 0.0,
            grad: [0.0, 0.0],
        };
        let flags = AreaFlags {
            forest: true,
            ..AreaFlags::default()
        };
        let relief = tree_probability(PhotoRule::Relief, None, flags, &t);
        let unsure = tree_probability(PhotoRule::FollowPhoto, Some(&s), flags, &t);
        assert!((unsure - relief / 2.0).abs() < 1e-6, "{unsure} {relief}");
        // Missing photo under the photo rule: Relief rules.
        assert_eq!(
            tree_probability(PhotoRule::FollowPhoto, None, flags, &t),
            relief
        );
    }

    #[test]
    fn tree_line_fades_without_a_hard_line() {
        // Altitude rising 1 m per metre east, gentle north-facing tilt below
        // the 5° ramp of z_eff.
        let t = |h: f32| TerrainSample {
            h,
            slope_deg: 3.0,
            north: 0.0,
            grad: [0.0, 0.0],
        };
        let flags = AreaFlags {
            forest: true,
            ..AreaFlags::default()
        };
        let mut last = tree_probability(PhotoRule::Relief, None, flags, &t(1_800.0));
        assert!(last > 0.5);
        for i in 1..=800 {
            let h = 1_800.0 + i as f32;
            let p = tree_probability(PhotoRule::Relief, None, flags, &t(h));
            assert!(p <= last + 1e-6, "density rises at {h}");
            assert!(last - p < 0.01, "hard line at {h}: {last} → {p}");
            last = p;
        }
        assert_eq!(last, 0.0, "nothing far above the isolated pines");
        // Isolated pines go higher on the south (−Δ) than on the north.
        let iso = |north: f32| {
            tree_envelope(&TerrainSample {
                h: 2_250.0,
                slope_deg: 25.0,
                north,
                grad: [0.0, 0.0],
            })
            .1
        };
        assert!(iso(-1.0) > 0.9 && iso(1.0) < 0.05);
    }

    #[test]
    fn species_follow_altitude_and_snags_are_rare_high_pines() {
        assert_eq!(pick_species(2_300.0, 0.5), Species::HookPine);
        let low: Vec<Species> = (0..100)
            .map(|i| pick_species(1_300.0, i as f32 / 100.0))
            .collect();
        assert!(low.contains(&Species::Beech) && low.contains(&Species::ScotsPine));
        assert!(!low.contains(&Species::HookPine));
        assert_eq!(snag_share(1_900.0), 0.0);
        assert_eq!(snag_share(2_200.0), SNAG_SHARE);
        // A high pine forest has about 3 % snags.
        let mut world = flat(2_150.0);
        world.photo = Some(sample(PhotoClass::Canopy, 0.9, 1.0));
        let all = generate(TileJob::tile(1, 1, PhotoRule::FollowPhoto), &world);
        let trees = all.iter().filter(|p| p.model <= MODEL_SNAG).count() as f32;
        let snags = all.iter().filter(|p| p.model == MODEL_SNAG).count() as f32;
        assert!(trees > 200.0, "{trees}");
        assert!((snags / trees - 0.03).abs() < 0.015, "{}", snags / trees);
    }

    #[test]
    fn neves_follow_the_rule_of_each_habillage() {
        let t = TerrainSample {
            h: 2_700.0,
            slope_deg: 20.0,
            north: 1.0,
            grad: [0.0, -0.36],
        };
        let none = AreaFlags::default();
        let mut snow = sample(PhotoClass::Snow, 0.8, 0.0);
        // Photo and Mélange: sure snow in a ≥ 50 m² patch only.
        assert_eq!(photo_rule(Habillage::Photo), PhotoRule::FollowPhoto);
        assert_eq!(photo_rule(Habillage::Mix(40)), PhotoRule::FollowPhoto);
        assert_eq!(photo_rule(Habillage::Relief), PhotoRule::Relief);
        assert_eq!(
            neve_probability(PhotoRule::FollowPhoto, Some(&snow), none, &t, 0.0),
            0.0
        );
        snow.snow_patch = true;
        assert_eq!(
            neve_probability(PhotoRule::FollowPhoto, Some(&snow), none, &t, 0.0),
            1.0
        );
        snow.confidence = 0.65;
        assert_eq!(
            neve_probability(PhotoRule::FollowPhoto, Some(&snow), none, &t, 0.0),
            0.0
        );
        // The photo shows rock: no computed slab, even high and in a hollow.
        let rock = sample(PhotoClass::Rock, 0.9, 0.0);
        assert_eq!(
            neve_probability(PhotoRule::FollowPhoto, Some(&rock), none, &t, -3.0),
            0.0
        );
        // Relief: altitude, slope, aspect and concavity, no photo needed.
        let open = neve_probability(PhotoRule::Relief, Some(&rock), none, &t, 0.0);
        let hollow = neve_probability(PhotoRule::Relief, None, none, &t, -3.0);
        assert!(open > 0.0 && hollow > open, "{open} {hollow}");
        let south = TerrainSample { north: -1.0, ..t };
        assert_eq!(
            neve_probability(PhotoRule::Relief, None, none, &south, -3.0),
            0.0
        );
        // A tile in Relief fallback (no ortho) under Photo uses the model.
        assert_eq!(
            neve_probability(PhotoRule::FollowPhoto, None, none, &t, -3.0),
            hollow
        );
        // Never on a glacier.
        let glacier = AreaFlags {
            glacier: true,
            ..none
        };
        assert_eq!(
            neve_probability(PhotoRule::Relief, None, glacier, &t, -3.0),
            0.0
        );
        snow.confidence = 0.9;
        assert_eq!(
            neve_probability(PhotoRule::FollowPhoto, Some(&snow), glacier, &t, 0.0),
            0.0
        );
        assert_eq!(neve_thickness(0.0), 0.3);
        assert_eq!(neve_thickness(1.0), 1.2);
    }

    #[test]
    fn neves_ignore_the_density() {
        let mut world = flat(2_900.0);
        world.photo = Some(PhotoSample {
            snow_patch: true,
            ..sample(PhotoClass::Snow, 0.9, 0.0)
        });
        let all = generate(TileJob::tile(2, 2, PhotoRule::FollowPhoto), &world);
        let neves: Vec<_> = all.iter().filter(|p| p.model == MODEL_NEVE).collect();
        assert!(neves.len() > 1_000);
        assert!(neves.iter().all(|p| p.key == 0.0));
        assert!(neves
            .iter()
            .all(|p| (NEVE_MIN_THICKNESS_M..=NEVE_MAX_THICKNESS_M).contains(&p.shape)));
        // Shown at the lightest density.
        let leger = all
            .iter()
            .filter(|p| p.key < 0.35)
            .filter(|p| p.model == MODEL_NEVE);
        assert_eq!(leger.count(), neves.len());
    }

    #[test]
    fn blocks_follow_mineral_cliffs_and_slope_cut() {
        let t = |slope: f32| TerrainSample {
            h: 2_000.0,
            slope_deg: slope,
            north: 0.0,
            grad: [0.0, 0.0],
        };
        let none = AreaFlags::default();
        let grass = sample(PhotoClass::Grass, 0.9, 0.0);
        let rock = sample(PhotoClass::Rock, 0.9, 0.0);
        let r = PhotoRule::FollowPhoto;
        assert_eq!(
            block_density_per_ha(r, Some(&grass), none, &t(5.0), 0.0),
            4.0
        );
        assert_eq!(
            block_density_per_ha(r, Some(&rock), none, &t(5.0), 0.0),
            60.0
        );
        assert_eq!(
            block_density_per_ha(r, Some(&grass), none, &t(5.0), 1.0),
            120.0
        );
        assert_eq!(
            block_density_per_ha(r, Some(&rock), none, &t(55.0), 1.0),
            0.0
        );
        let mid = block_density_per_ha(r, Some(&rock), none, &t(45.0), 0.0);
        assert!(mid > 0.0 && mid < 60.0);
        // Generated counts match the densities (60 / ha on 6.55 ha).
        let mut world = flat(2_000.0);
        world.photo = Some(rock);
        let all = generate(TileJob::tile(0, 0, PhotoRule::FollowPhoto), &world);
        let blocks = all
            .iter()
            .filter(|p| kind_of_model(p.model) == VegKind::Block)
            .count();
        let expected = 60.0 * (TILE_M * TILE_M / 10_000.0) as f32;
        assert!(
            (blocks as f32 - expected).abs() < expected * 0.2,
            "{blocks} vs {expected}"
        );
    }

    #[test]
    fn scree_takes_its_slope_band_and_density() {
        assert_eq!(scree_slope(15.0), 0.0);
        assert_eq!(scree_slope(30.0), 1.0);
        assert_eq!(scree_slope(50.0), 0.0);
        assert!(scree_slope(22.0) > 0.4 && scree_slope(22.0) < 0.6);
        // 0.8 clast per m² on a 30° photographed scree.
        let mut world = flat(0.0);
        world.ground = Box::new(|x, _| (x * 30f64.to_radians().tan()) as f32 + 2_300.0);
        world.photo = Some(sample(PhotoClass::Mineral, 0.9, 0.0));
        let all = generate(TileJob::scree(3, 5, PhotoRule::FollowPhoto), &world);
        let per_m2 = all.len() as f64 / (SCREE_SUBTILE_M * SCREE_SUBTILE_M);
        assert!((per_m2 - 0.8).abs() < 0.05, "{per_m2}");
        assert!(all.iter().all(|p| p.model == MODEL_CLAST && p.size >= 0.2));
    }

    #[test]
    fn exclusion_void_and_ramp_for_each_object() {
        for kind in ExclusionKind::ALL {
            let (void, ramp) = kind.void_ramp();
            assert!(void < ramp);
            assert_eq!(exclusion_factor(kind, 0.0), 0.0);
            assert_eq!(exclusion_factor(kind, void - 0.01), 0.0);
            assert_eq!(exclusion_factor(kind, ramp), 1.0);
            assert_eq!(exclusion_factor(kind, ramp + 10.0), 1.0);
            let mid = exclusion_factor(kind, 0.5 * (void + ramp));
            assert!((mid - 0.5).abs() < 1e-5, "{kind:?} {mid}");
        }
        assert_eq!(ExclusionKind::Trail.void_ramp(), (2.0, 6.0));
        assert_eq!(ExclusionKind::Road.void_ramp(), (5.0, 9.0));
        assert_eq!(ExclusionKind::Refuge.void_ramp(), (25.0, 40.0));
        assert_eq!(ExclusionKind::Lake.void_ramp(), (4.0, 10.0));
        assert_eq!(ExclusionKind::Photo.void_ramp(), (6.0, 12.0));
        assert_eq!(ExclusionKind::Gpx.void_ramp(), (1.5, 4.0));
        assert!(is_path_like("path") && is_path_like("steps"));
        assert!(!is_path_like("track") && !is_path_like("service"));
    }

    #[test]
    fn corridors_are_respected_by_every_type() {
        let mut field = ExclusionField::new([0.0, 0.0], [256.0, 256.0]);
        // A trail along y = 100, a refuge at (50, 200), a GPX along x = 200.
        field.add_polyline(ExclusionKind::Trail, &[[-10.0, 100.0], [300.0, 100.0]]);
        field.add_point(ExclusionKind::Refuge, [50.0, 200.0]);
        field.add_polyline(ExclusionKind::Gpx, &[[200.0, -5.0], [200.0, 260.0]]);
        field.add_point(ExclusionKind::Photo, [150.0, 30.0]);
        field.add_polyline(ExclusionKind::Road, &[[0.0, 20.0], [256.0, 20.0]]);
        let lake = crate::osm_areas::LocalPolygon {
            osm_id: 1,
            kind: crate::osm_areas::AreaKind::Water,
            rings: vec![vec![
                [100.0, 150.0],
                [140.0, 150.0],
                [140.0, 180.0],
                [100.0, 180.0],
            ]],
            min: [100.0, 150.0],
            max: [140.0, 180.0],
        };
        field.add_lake(&lake);
        assert_eq!(field.factor(120.0, 101.5), 0.0);
        assert_eq!(field.factor(120.0, 160.0), 0.0, "in the lake");
        assert_eq!(field.factor(98.0, 160.0), 0.0, "lake void");
        assert_eq!(field.factor(80.0, 160.0), 1.0);
        assert!(field.factor(120.0, 104.0) > 0.0 && field.factor(120.0, 104.0) < 1.0);
        let mut world = forest_world();
        world.field = Some(field);
        // Rock everywhere too, for the blocks; scree on a slope for clasts.
        let all = generate(TileJob::tile(0, 0, PhotoRule::FollowPhoto), &world);
        assert!(!all.is_empty());
        for p in &all {
            assert!((p.y - 100.0).abs() >= 2.0, "trail void {p:?}");
            assert!((p.x - 50.0).hypot(p.y - 200.0) >= 25.0, "refuge void");
            assert!((p.x - 200.0).abs() >= 1.5, "GPX void");
            assert!((p.x - 150.0).hypot(p.y - 30.0) >= 6.0, "photo void");
            assert!((p.y - 20.0).abs() >= 5.0, "road void {p:?}");
            assert!(!lake.contains(p.x, p.y) && lake.edge_distance(p.x, p.y) >= 4.0);
        }
    }

    #[test]
    fn nothing_in_a_mapped_lake_or_on_a_glacier() {
        let mut world = forest_world();
        world.flags.water = true;
        assert!(generate(TileJob::tile(0, 0, PhotoRule::FollowPhoto), &world).is_empty());
        world.flags.water = false;
        world.flags.glacier = true;
        world.photo = Some(PhotoSample {
            snow_patch: true,
            ..sample(PhotoClass::Snow, 0.95, 0.0)
        });
        let all = generate(TileJob::tile(0, 0, PhotoRule::Relief), &world);
        assert!(all.iter().all(|p| p.model != MODEL_NEVE));
    }

    #[test]
    fn photo_tint_is_sixty_forty() {
        let s = PhotoSample {
            tint: [200, 100, 0],
            ..sample(PhotoClass::Rock, 0.9, 0.0)
        };
        assert_eq!(
            photo_tint(PhotoRule::FollowPhoto, Some(&s), [0, 100, 200]),
            [120, 100, 80]
        );
        assert_eq!(
            photo_tint(PhotoRule::Relief, Some(&s), [0, 100, 200]),
            [0, 100, 200]
        );
        // Missing photo records the fallback; a photo records its zoom.
        let mut job = TileJob::tile(0, 0, PhotoRule::FollowPhoto);
        let world = flat(1_500.0);
        while !job.step(&world, 8) {}
        assert!(job.missing_photo && job.photo_zoom_min.is_none());
        let mut job = TileJob::tile(0, 0, PhotoRule::FollowPhoto);
        while !job.step(&forest_world(), 8) {}
        assert!(!job.missing_photo && job.photo_zoom_min == Some(17));
    }
}
