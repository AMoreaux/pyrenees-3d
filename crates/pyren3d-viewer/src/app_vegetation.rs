//! « Végétation et rochers » (US-21) in the frame loop: which tiles to
//! generate, the generation itself (main thread, about 1 ms per frame: the
//! app has no worker), snapping onto the drawn terrain, the LOD lists, the
//! regulator and the tree range, and `pyren3dVegetationInfo`.
//!
//! Child module of `app`: it reads the camera, the heights, the drawn tiles,
//! the trails, refuges, photos and tracks (exclusions) and the OSM areas
//! loaded with the trails. It never moves the camera and is invisible to
//! picking and to « Voler jusqu'ici » (both read the heightmap only).
//!
//! The placement rules are `pyren3d_terrain::vegetation`; the pipeline is
//! `vegetation_gpu`; the switch and the hooks are `vegetation`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use glam::Mat4;
use pyren3d_terrain::vegetation::lod::{
    fade_width, height_visibility, initial_state, layer_visible, lod_distances, update_state,
    HeightGroup, LodDistances,
};
use pyren3d_terrain::vegetation::photo::PhotoGrids;
use pyren3d_terrain::vegetation::place::{
    is_path_like, kind_of_model, photo_rule, ExclusionField, ExclusionKind, JobKind, PhotoRule,
    PlacementEnv, TileJob, VegKind, MODEL_BLOCK, MODEL_SNAG,
};
use pyren3d_terrain::vegetation::regulator::{Regulator, TreeRange};
use pyren3d_terrain::vegetation::spec::*;
use pyren3d_terrain::vegetation::SIMPLIFIED_MESSAGE;
use pyren3d_terrain::{
    box_in_frustum, mercator_to_lonlat, mesh_height, sample_tile_lenient, tile_bounds, AreaFlags,
    AreaKind, AreaRaster, CameraMode, LocalProjection, OsmAreas, QuadtreeLayout, TileId,
};

use super::{now_ms, App};
use crate::vegetation as page;
use crate::vegetation_gpu::{
    DrawCall, DrawKind, DrawUniform, VegInstance, MESH_BLOCK, MESH_CLAST, MESH_IMPOSTOR, MESH_NEVE,
    MESH_SNAG_FULL, MESH_SNAG_SIMPLE, MESH_TREE_FULL, MESH_TREE_SIMPLE,
};

/// Lists are rebuilt when the camera moved this far or turned this much.
const REBIN_MOVE_M: f32 = 2.0;
const REBIN_TURN_DEG: f32 = 3.0;
/// An instance joins a neighbouring band this far before its fade window.
const BIN_MARGIN_M: f32 = 6.0;
/// Placement analysis: base heights cached every 4 m, areas every 4 m.
const GRID_STEP_M: f64 = 4.0;
const CONTEXT_MARGIN_M: f64 = 32.0;
/// Trees kept on the CPU, nearest tiles first (about twice what can be
/// drawn; the farther tiles wait or are dropped).
const TREE_KEEP: usize = 2 * MAX_INSTANCES;
/// Tiles kept this much beyond the distance that needs them.
const EVICT_FACTOR: f64 = 1.25;
/// The plan of what to generate is redone at most this often (frames) or
/// after this much camera travel.
const PLAN_FRAMES: u64 = 20;
const PLAN_MOVE_M: f32 = 32.0;
/// Draw slots: trees full (12), simplified (12), impostors, snags (2),
/// blocks (3), clasts, névés.
const SLOTS: usize = 32;

type RecKey = (JobKind, i32, i32);

/// One generated kind of one tile (or one scree sub-tile).
struct Record {
    items: Vec<VegInstance>,
    keys: Vec<f32>,
    states: Vec<u8>,
    rule: PhotoRule,
    photo_zoom_min: Option<u8>,
    missing_photo: bool,
    snap_sig: u64,
    lo: f32,
    hi: f32,
}

/// A regeneration waiting: when, and whether a nearby camera defers it
/// (photo arrivals; not a habillage or exclusion change).
#[derive(Clone, Copy)]
struct Regen {
    due_ms: f64,
    deferrable: bool,
}

/// Heights of the GLO-30 base (always loaded, the same in every session),
/// cached every 4 m around a job, computed on demand.
struct LazyGrid {
    min: [f64; 2],
    cols: usize,
    rows: usize,
    values: RefCell<Vec<f32>>,
}

impl LazyGrid {
    fn new(min: [f64; 2], size: f64) -> Self {
        let n = (size / GRID_STEP_M).ceil() as usize + 1;
        Self {
            min,
            cols: n,
            rows: n,
            values: RefCell::new(vec![f32::NAN; n * n]),
        }
    }

    fn post(&self, c: usize, r: usize, base: &dyn Fn(f64, f64) -> Option<f32>) -> Option<f32> {
        let i = r * self.cols + c;
        let v = self.values.borrow()[i];
        let v = if v.is_nan() {
            let h = base(
                self.min[0] + c as f64 * GRID_STEP_M,
                self.min[1] + r as f64 * GRID_STEP_M,
            )
            .unwrap_or(f32::NEG_INFINITY);
            self.values.borrow_mut()[i] = h;
            h
        } else {
            v
        };
        v.is_finite().then_some(v)
    }

    fn sample(&self, x: f64, y: f64, base: &dyn Fn(f64, f64) -> Option<f32>) -> Option<f32> {
        let fx = (x - self.min[0]) / GRID_STEP_M;
        let fy = (y - self.min[1]) / GRID_STEP_M;
        if fx < 0.0 || fy < 0.0 || fx >= (self.cols - 1) as f64 || fy >= (self.rows - 1) as f64 {
            return base(x, y);
        }
        let (c, r) = (fx as usize, fy as usize);
        let (tx, ty) = ((fx - c as f64) as f32, (fy - r as f64) as f32);
        let a = self.post(c, r, base)?;
        let b = self.post(c + 1, r, base)?;
        let d = self.post(c, r + 1, base)?;
        let e = self.post(c + 1, r + 1, base)?;
        Some((a * (1.0 - tx) + b * tx) * (1.0 - ty) + (d * (1.0 - tx) + e * tx) * ty)
    }
}

struct JobContext {
    heights: LazyGrid,
    areas: Option<AreaRaster>,
    field: ExclusionField,
}

struct ActiveJob {
    key: RecKey,
    job: TileJob,
    ctx: JobContext,
}

struct JobEnv<'a> {
    ctx: &'a JobContext,
    base: &'a dyn Fn(f64, f64) -> Option<f32>,
    grids: &'a PhotoGrids,
    projection: &'a LocalProjection,
}

impl PlacementEnv for JobEnv<'_> {
    fn ground(&self, x: f64, y: f64) -> Option<f32> {
        self.ctx.heights.sample(x, y, self.base)
    }

    fn photo(&self, x: f64, y: f64) -> Option<pyren3d_terrain::vegetation::photo::PhotoSample> {
        let (lon, lat) = self.projection.to_wgs84(x, y);
        self.grids.sample(lon, lat)
    }

    fn areas(&self, x: f64, y: f64) -> AreaFlags {
        self.ctx
            .areas
            .as_ref()
            .map_or_else(AreaFlags::default, |r| r.flags_at(x, y))
    }

    fn exclusion(&self, x: f64, y: f64) -> f32 {
        self.ctx.field.factor(x, y)
    }
}

/// One instance list of the frame.
#[derive(Clone, Copy, Default)]
struct Slot {
    first: u32,
    count: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct BinView {
    pos: [f32; 3],
    heading: f32,
    pitch: f32,
}

pub(super) struct VegetationState {
    records: HashMap<RecKey, Record>,
    job: Option<ActiveJob>,
    queue: Vec<RecKey>,
    regen: HashMap<RecKey, Regen>,
    rule: Option<PhotoRule>,
    exclusion_sig: u64,
    regulator: Regulator,
    range: TreeRange,
    off_since_ms: Option<f64>,
    released: bool,
    drawn_sig: u64,
    drawn: Vec<TileId>,
    resnap: Vec<RecKey>,
    /// Bumped whenever the stored elements change.
    generation: u64,
    binned: Option<(BinView, u64, u64)>,
    slots: [Slot; SLOTS],
    instances: usize,
    tree_reach_m: f32,
    planned_at: Option<([f32; 3], u64)>,
    frame_no: u64,
    lod: Option<LodDistances>,
    reduced_motion: bool,
    gen_ms: f64,
    jobs_done: u64,
    published_sig: u64,
}

impl VegetationState {
    pub fn new() -> Self {
        Self {
            records: HashMap::new(),
            job: None,
            queue: Vec::new(),
            regen: HashMap::new(),
            rule: None,
            exclusion_sig: 0,
            regulator: Regulator::new(),
            range: TreeRange::new(),
            off_since_ms: None,
            released: false,
            drawn_sig: 0,
            drawn: Vec::new(),
            resnap: Vec::new(),
            generation: 0,
            binned: None,
            slots: [Slot::default(); SLOTS],
            instances: 0,
            tree_reach_m: 0.0,
            planned_at: None,
            frame_no: 0,
            lod: None,
            reduced_motion: super::app_map::reduced_motion(),
            gen_ms: 0.0,
            jobs_done: 0,
            published_sig: 0,
        }
    }

    fn clear_elements(&mut self) {
        self.records.clear();
        self.job = None;
        self.queue.clear();
        self.regen.clear();
        self.resnap.clear();
        self.binned = None;
        self.slots = [Slot::default(); SLOTS];
        self.instances = 0;
        self.generation += 1;
    }
}

fn record_size(kind: JobKind) -> f64 {
    if kind == JobKind::Clasts {
        SCREE_SUBTILE_M
    } else {
        TILE_M
    }
}

fn record_rect(key: RecKey) -> ([f64; 2], [f64; 2]) {
    let s = record_size(key.0);
    let min = [f64::from(key.1) * s, f64::from(key.2) * s];
    (min, [min[0] + s, min[1] + s])
}

fn rect_distance(rect: ([f64; 2], [f64; 2]), x: f64, y: f64) -> f64 {
    let dx = (rect.0[0] - x).max(0.0).max(x - rect.1[0]);
    let dy = (rect.0[1] - y).max(0.0).max(y - rect.1[1]);
    dx.hypot(dy)
}

/// Height under `(x, z)` on the GLO-30 base only.
fn base_height(
    layout: &QuadtreeLayout,
    heights: &HashMap<TileId, Vec<u16>>,
    base_max: u32,
    x: f64,
    y: f64,
) -> Option<f32> {
    let (ox, oy) = (layout.origin_x, layout.origin_y);
    for level in (0..=base_max.min(layout.max_level)).rev() {
        let n = layout.tiles_per_side(level);
        let size = layout.tile_size(level);
        let tx = (((x - ox) / size).floor().max(0.0) as u32).min(n - 1);
        let ty = (((y - oy) / size).floor().max(0.0) as u32).min(n - 1);
        let id = TileId {
            level,
            x: tx,
            y: ty,
        };
        if let Some(h) = heights
            .get(&id)
            .and_then(|tile| sample_tile_lenient(layout, tile, id, x, y))
        {
            return Some(h);
        }
    }
    None
}

/// The drawn terrain tile under a point, and the height of its mesh there.
fn drawn_height(
    layout: &QuadtreeLayout,
    heights: &HashMap<TileId, Vec<u16>>,
    drawn: &HashSet<TileId>,
    stride: u32,
    x: f64,
    y: f64,
) -> Option<f32> {
    let (ox, oy) = (layout.origin_x, layout.origin_y);
    for level in (0..=layout.max_level).rev() {
        let n = layout.tiles_per_side(level);
        let size = layout.tile_size(level);
        let tx = (((x - ox) / size).floor().max(0.0) as u32).min(n - 1);
        let ty = (((y - oy) / size).floor().max(0.0) as u32).min(n - 1);
        let id = TileId {
            level,
            x: tx,
            y: ty,
        };
        if drawn.contains(&id) {
            return heights
                .get(&id)
                .and_then(|tile| mesh_height(layout, id, tile, stride, x, y));
        }
    }
    pyren3d_terrain::ground_height(layout, heights, x, y)
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// Draw slot of a model in a band.
fn slot_of(model: u8, band: u8) -> Option<usize> {
    match kind_of_model(model) {
        VegKind::Tree => match band {
            0 => Some(usize::from(model)),
            1 => Some(12 + usize::from(model)),
            2 => Some(24),
            _ => None,
        },
        VegKind::Snag => match band {
            0 => Some(25),
            1 => Some(26),
            _ => None,
        },
        VegKind::Block => (band == 0).then(|| 27 + usize::from(model - MODEL_BLOCK)),
        VegKind::Clast => (band == 0).then_some(30),
        VegKind::Neve => (band == 0).then_some(31),
    }
}

/// Mesh, kind and band of a slot.
fn slot_info(slot: usize) -> (usize, DrawKind, u8) {
    match slot {
        0..=11 => (MESH_TREE_FULL + slot, DrawKind::Tree, 0),
        12..=23 => (MESH_TREE_SIMPLE + slot - 12, DrawKind::Tree, 1),
        24 => (MESH_IMPOSTOR, DrawKind::Impostor, 2),
        25 => (MESH_SNAG_FULL, DrawKind::Snag, 0),
        26 => (MESH_SNAG_SIMPLE, DrawKind::Snag, 1),
        27..=29 => (MESH_BLOCK + slot - 27, DrawKind::Block, 0),
        30 => (MESH_CLAST, DrawKind::Clast, 0),
        _ => (MESH_NEVE, DrawKind::Neve, 0),
    }
}

/// Thresholds of a model (and the instance's size, for blocks).
fn thresholds(lod: &LodDistances, model: u8, size: f32) -> ([f32; 3], usize) {
    match kind_of_model(model) {
        VegKind::Tree => (lod.trees, 3),
        VegKind::Snag => ([lod.snags[0], lod.snags[1], 0.0], 2),
        VegKind::Block => {
            let t = if size >= BIG_BLOCK_M {
                lod.big_blocks
            } else {
                lod.small_blocks
            };
            ([t, 0.0, 0.0], 1)
        }
        VegKind::Clast => ([lod.clasts[1], 0.0, 0.0], 1),
        VegKind::Neve => ([lod.neves[1], 0.0, 0.0], 1),
    }
}

fn group_of(model: u8) -> HeightGroup {
    match kind_of_model(model) {
        VegKind::Tree | VegKind::Snag => HeightGroup::Trees,
        VegKind::Block | VegKind::Clast => HeightGroup::Rocks,
        VegKind::Neve => HeightGroup::Neves,
    }
}

/// Local rectangle of a WMTS tile.
fn wmts_rect(projection: &LocalProjection, key: pyren3d_terrain::WmtsKey) -> ([f64; 2], [f64; 2]) {
    let b = tile_bounds(key);
    let (lon0, lat0) = mercator_to_lonlat(b[0], b[1]);
    let (lon1, lat1) = mercator_to_lonlat(b[2], b[3]);
    let (x0, y0) = projection.to_local(lon0, lat0);
    let (x1, y1) = projection.to_local(lon1, lat1);
    ([x0.min(x1), y0.min(y1)], [x0.max(x1), y0.max(y1)])
}

impl App {
    /// Once per frame, after the lighting and before drawing.
    pub(super) fn vegetation_frame(
        &mut self,
        drawn: &[TileId],
        view_proj: Mat4,
        frame_ms: f64,
        dt: f32,
    ) {
        let start = now_ms();
        self.vegetation.frame_no += 1;
        let settings = page::current();
        let habillage = crate::ortho::current();
        let cam = self.camera.position;
        let ground = self.ground_at(cam.x, cam.z);
        let height = if self.mode == CameraMode::Ground {
            pyren3d_terrain::EYE_HEIGHT_M
        } else {
            (cam.y - ground).max(0.0)
        };
        crate::trails::set_vegetation_credit(settings.enabled);

        // Classification of the photos the terrain shows (one tile per
        // frame at most).
        // One 1 ms budget per frame (no worker in the app): classification
        // of the photos the terrain shows first (a third of it while tiles
        // wait to be generated), then the generation.
        let deadline = start + GENERATION_BUDGET_MS;
        let generating = self.vegetation.job.is_some() || !self.vegetation.queue.is_empty();
        let classify_until = if generating {
            start + GENERATION_BUDGET_MS / 3.0
        } else {
            deadline
        };
        self.gpu
            .ortho
            .classify_pending(&|| now_ms() < classify_until);
        let classified = self.gpu.ortho.take_classified();

        if !settings.enabled {
            self.gpu.vegetation.active = false;
            self.gpu.understory = [0.0; 4];
            let off = *self.vegetation.off_since_ms.get_or_insert(start);
            if !self.vegetation.released && start - off >= RELEASE_AFTER_MS {
                self.gpu.vegetation.release();
                self.vegetation.clear_elements();
                self.vegetation.released = true;
            }
            self.vegetation.regulator.reset();
            page::paint_note(false);
            self.publish_vegetation(settings, height, false);
            return;
        }
        self.vegetation.off_since_ms = None;
        self.vegetation.released = false;

        // Regulator and tree range (decisions 18 and 19).
        let state = &mut self.vegetation;
        if state.regulator.push(frame_ms) {
            web_sys::console::info_1(
                &format!(
                    "Végétation : palier {} du régulateur{}",
                    state.regulator.step(),
                    if state.regulator.floor_range() {
                        " (éléments jusqu’à 400 m)"
                    } else {
                        ""
                    }
                )
                .into(),
            );
        }
        state.range.update(
            f64::from(dt),
            self.mode == CameraMode::Ground,
            state.regulator.step(),
            state.regulator.p90(),
        );
        page::paint_note(state.regulator.simplified());
        let deg = state.regulator.degradation();
        let lod = lod_distances(self.mode, state.range.range_m(), &deg);
        let lod_changed = state.lod != Some(lod);
        state.lod = Some(lod);

        // Habillage rule and exclusions: regenerate everything on a change.
        let rule = photo_rule(habillage);
        let exclusion_sig = self.exclusion_signature();
        let state = &mut self.vegetation;
        let mut force = Vec::new();
        if state.rule != Some(rule) {
            state.rule = Some(rule);
            force.extend(state.records.keys().copied());
            state.job = None;
        }
        if state.exclusion_sig != exclusion_sig {
            state.exclusion_sig = exclusion_sig;
            force.extend(state.records.keys().copied());
            state.job = None;
        }
        for key in force {
            state.regen.insert(
                key,
                Regen {
                    due_ms: start,
                    deferrable: false,
                },
            );
        }
        // A photo arrived over a tile placed without it (or coarser): again
        // in 600 ms, later while the camera is within 150 m.
        for key in classified {
            let rect = wmts_rect(&self.layout.projection, key);
            for (rec_key, rec) in &state.records {
                if rec.rule != PhotoRule::FollowPhoto
                    || !(rec.missing_photo || rec.photo_zoom_min.is_some_and(|z| z < key.z))
                {
                    continue;
                }
                let (lo, hi) = record_rect(*rec_key);
                if hi[0] < rect.0[0] || lo[0] > rect.1[0] || hi[1] < rect.0[1] || lo[1] > rect.1[1]
                {
                    continue;
                }
                state.regen.entry(*rec_key).or_insert(Regen {
                    due_ms: start + REGENERATE_DELAY_MS,
                    deferrable: true,
                });
            }
        }

        let visible = layer_visible(self.mode, height);
        if visible {
            self.plan_vegetation(&lod, height);
            self.track_drawn(drawn);
            self.run_vegetation_jobs(deadline);
            self.resnap_vegetation(deadline);
        }
        let generation_ms = now_ms() - start;
        self.vegetation.gen_ms = self.vegetation.gen_ms * 0.95 + generation_ms * 0.05;

        // Lists and draws.
        let density = settings.density.factor() * deg.density_factor;
        if !visible {
            self.gpu.vegetation.active = false;
            self.gpu.understory = [0.0; 4];
        } else {
            let view = BinView {
                pos: cam.to_array(),
                heading: self.camera.heading_deg,
                pitch: self.camera.pitch_deg,
            };
            let key = hash_of(&(
                density.to_bits(),
                self.mode as u8,
                ((height / 50.0) as i32).min(40),
            ));
            let stale = match self.vegetation.binned {
                None => true,
                Some((last, gen, k)) => {
                    gen != self.vegetation.generation
                        || k != key
                        || lod_changed
                        || glam::Vec3::from(last.pos).distance(cam) > REBIN_MOVE_M
                        || (last.heading - view.heading).abs() > REBIN_TURN_DEG
                        || (last.pitch - view.pitch).abs() > REBIN_TURN_DEG
                }
            };
            if stale {
                self.rebin_vegetation(&lod, density, height, view_proj);
                self.vegetation.binned = Some((view, self.vegetation.generation, key));
            }
            self.vegetation_draws(&lod, height, density);
        }
        self.publish_vegetation(settings, height, visible);
    }

    /// Exclusions in force: trails (also hidden), roads, refuges, lakes,
    /// photo points, loaded GPX tracks. A change regenerates the tiles.
    fn exclusion_signature(&self) -> u64 {
        let photos: Vec<(i32, i32)> = self
            .photo_state
            .photos
            .iter()
            .filter_map(|p| p.world)
            .map(|w| (w[0] as i32, w[2] as i32))
            .collect();
        let tracks: Vec<&str> = self
            .track_state
            .tracks
            .iter()
            .map(|t| t.stored.id.as_str())
            .collect();
        hash_of(&(
            self.trail_state.world.len(),
            self.trail_state.areas.is_some(),
            self.refuge_state.refuges.len(),
            photos,
            tracks,
        ))
    }

    /// What to generate (nearest first) and what to drop.
    fn plan_vegetation(&mut self, lod: &LodDistances, height: f32) {
        let cam = self.camera.position;
        let state = &mut self.vegetation;
        let replan = match state.planned_at {
            None => true,
            Some((pos, frame)) => {
                glam::Vec3::from(pos).distance(cam) > PLAN_MOVE_M
                    || state.frame_no - frame >= PLAN_FRAMES
            }
        };
        if !replan {
            return;
        }
        state.planned_at = Some((cam.to_array(), state.frame_no));
        let (cx, cy) = (f64::from(cam.x), f64::from(cam.z));
        let ground = self.mode == CameraMode::Ground;
        let vis = |g: HeightGroup| height_visibility(g, self.mode, height) > 0.0;
        let trees_r = f64::from(lod.trees[2] + fade_width(lod.trees[2]));
        let blocks_r = f64::from(lod.big_blocks.max(lod.small_blocks) * 1.1);
        let neves_r = f64::from(lod.neves[1] * 1.1);
        let scree_r = SCREE_RADIUS_M;
        let mut wanted: Vec<(f64, RecKey)> = Vec::new();
        let add = |kind: JobKind, r: f64, wanted: &mut Vec<(f64, RecKey)>| {
            let s = record_size(kind);
            let n = (r / s).ceil() as i32 + 1;
            let (c0, r0) = ((cx / s).floor() as i32, (cy / s).floor() as i32);
            for col in c0 - n..=c0 + n {
                for row in r0 - n..=r0 + n {
                    let key = (kind, col, row);
                    let d = rect_distance(record_rect(key), cx, cy);
                    if d <= r {
                        wanted.push((d, key));
                    }
                }
            }
        };
        if vis(HeightGroup::Trees) {
            add(JobKind::Trees, trees_r, &mut wanted);
        }
        if vis(HeightGroup::Rocks) {
            add(JobKind::Blocks, blocks_r, &mut wanted);
            if ground || height < ROCKS_HEIGHT_M.1 {
                add(JobKind::Clasts, scree_r, &mut wanted);
            }
        }
        if vis(HeightGroup::Neves) {
            add(JobKind::Neves, neves_r, &mut wanted);
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // Trees: nearest tiles first, up to the CPU budget.
        let mut trees = 0usize;
        let mut keep: HashSet<RecKey> = HashSet::new();
        let mut keep_r: HashMap<JobKind, f64> = HashMap::new();
        for (d, key) in &wanted {
            if key.0 == JobKind::Trees {
                if trees > TREE_KEEP {
                    continue;
                }
                trees += state.records.get(key).map_or(0, |r| r.items.len());
            }
            keep.insert(*key);
            let entry = keep_r.entry(key.0).or_insert(0.0);
            *entry = entry.max(*d);
        }
        // Drop what is no longer needed (with some slack).
        let before = state.records.len();
        state.records.retain(|key, _| {
            keep.contains(key)
                || keep_r
                    .get(&key.0)
                    .is_some_and(|r| rect_distance(record_rect(*key), cx, cy) <= r * EVICT_FACTOR)
        });
        let now = now_ms();
        let records = &state.records;
        let regen = &state.regen;
        let mut queue: Vec<RecKey> = Vec::new();
        for (_, key) in &wanted {
            if !keep.contains(key) {
                continue;
            }
            match regen.get(key) {
                _ if !records.contains_key(key) => queue.push(*key),
                Some(r) if r.due_ms <= now => {
                    let near = rect_distance(record_rect(*key), cx, cy) < REGENERATE_NEAR_M;
                    if !(r.deferrable && near) {
                        queue.push(*key);
                    }
                }
                _ => {}
            }
        }
        // Missing first, then regenerations; nearest first within each.
        queue.sort_by_key(|k| records.contains_key(k));
        state.regen.retain(|k, _| records.contains_key(k));
        state.queue = queue;
        if state.records.len() != before {
            state.generation += 1;
        }
    }

    /// Re-snaps the tiles whose drawn terrain changed.
    fn track_drawn(&mut self, drawn: &[TileId]) {
        let mut sorted = drawn.to_vec();
        sorted.sort_by_key(|id| (id.level, id.x, id.y));
        let sig = hash_of(&sorted);
        if sig == self.vegetation.drawn_sig {
            return;
        }
        self.vegetation.drawn_sig = sig;
        self.vegetation.drawn = sorted.clone();
        let layout = &self.layout;
        let rects: Vec<(TileId, [f64; 4])> = sorted
            .iter()
            .map(|id| {
                let (x0, y0) = layout.tile_origin(*id);
                let s = layout.tile_size(id.level);
                (*id, [x0, y0, x0 + s, y0 + s])
            })
            .collect();
        let state = &mut self.vegetation;
        for (key, rec) in state.records.iter_mut() {
            let (lo, hi) = record_rect(*key);
            let ids: Vec<&TileId> = rects
                .iter()
                .filter(|(_, r)| r[2] >= lo[0] && r[0] <= hi[0] && r[3] >= lo[1] && r[1] <= hi[1])
                .map(|(id, _)| id)
                .collect();
            let s = hash_of(&ids);
            if s != rec.snap_sig {
                rec.snap_sig = s;
                if !state.resnap.contains(key) {
                    state.resnap.push(*key);
                }
            }
        }
    }

    fn resnap_vegetation(&mut self, deadline: f64) {
        if self.vegetation.resnap.is_empty() {
            return;
        }
        let cam = self.camera.position;
        let drawn = self.drawn_set();
        let stride = self.relief.stride();
        let state = &mut self.vegetation;
        state.resnap.sort_by(|a, b| {
            let da = rect_distance(record_rect(*a), f64::from(cam.x), f64::from(cam.z));
            let db = rect_distance(record_rect(*b), f64::from(cam.x), f64::from(cam.z));
            db.total_cmp(&da)
        });
        while now_ms() < deadline {
            let Some(key) = state.resnap.pop() else {
                break;
            };
            let Some(rec) = state.records.get_mut(&key) else {
                continue;
            };
            snap_record(rec, &self.layout, &self.heights, &drawn, stride);
            state.generation += 1;
        }
    }

    fn drawn_set(&self) -> HashSet<TileId> {
        self.vegetation.drawn.iter().copied().collect()
    }

    /// Runs the generation jobs until the frame's budget is spent.
    fn run_vegetation_jobs(&mut self, deadline: f64) {
        loop {
            if now_ms() >= deadline {
                return;
            }
            if self.vegetation.job.is_none() {
                let Some(key) = self.next_job_key() else {
                    return;
                };
                let ctx = self.job_context(key);
                let rule = self.vegetation.rule.unwrap_or(PhotoRule::FollowPhoto);
                self.vegetation.job = Some(ActiveJob {
                    key,
                    job: TileJob::of_kind(key.0, key.1, key.2, rule),
                    ctx,
                });
            }
            let base_max = self.relief.base_max();
            let layout = &self.layout;
            let heights = &self.heights;
            let base = move |x: f64, y: f64| base_height(layout, heights, base_max, x, y);
            let Some(active) = self.vegetation.job.as_mut() else {
                return;
            };
            let env = JobEnv {
                ctx: &active.ctx,
                base: &base,
                grids: &self.gpu.ortho.photo_grids,
                projection: &self.layout.projection,
            };
            // At least one row per frame, whatever the classification took.
            let mut done = false;
            loop {
                if active.job.step(&env, 1) {
                    done = true;
                    break;
                }
                if now_ms() >= deadline {
                    break;
                }
            }
            if !done {
                return;
            }
            let Some(active) = self.vegetation.job.take() else {
                return;
            };
            self.finish_job(active);
        }
    }

    fn next_job_key(&mut self) -> Option<RecKey> {
        let state = &mut self.vegetation;
        while !state.queue.is_empty() {
            let key = state.queue.remove(0);
            let missing = !state.records.contains_key(&key);
            if missing || state.regen.contains_key(&key) {
                return Some(key);
            }
        }
        None
    }

    fn finish_job(&mut self, active: ActiveJob) {
        let ActiveJob { key, job, .. } = active;
        let rule = job.rule;
        let zoom = job.photo_zoom_min;
        let missing = job.missing_photo;
        let placed = job.finish();
        let mut rec = Record {
            items: Vec::with_capacity(placed.len()),
            keys: Vec::with_capacity(placed.len()),
            states: vec![u8::MAX; placed.len()],
            rule,
            photo_zoom_min: zoom,
            missing_photo: missing,
            snap_sig: 0,
            lo: f32::INFINITY,
            hi: f32::NEG_INFINITY,
        };
        for p in placed {
            rec.items.push(VegInstance {
                pos: [p.x as f32, p.z, p.y as f32],
                a: [p.size, p.yaw, p.shape, 0.0],
                b: [
                    p.grad[0],
                    p.grad[1],
                    f32::from(p.rand) / 255.0,
                    f32::from(p.model),
                ],
                tint: [p.tint[0], p.tint[1], p.tint[2], 255],
            });
            rec.keys.push(p.key);
        }
        let drawn = self.drawn_set();
        snap_record(
            &mut rec,
            &self.layout,
            &self.heights,
            &drawn,
            self.relief.stride(),
        );
        let state = &mut self.vegetation;
        state.regen.remove(&key);
        state.records.insert(key, rec);
        state.generation += 1;
        state.jobs_done += 1;
        // Its snap signature is computed by the next drawn-set change.
        state.drawn_sig = 0;
    }

    /// Everything a job reads around its tile: base heights, OSM areas,
    /// exclusion corridors.
    fn job_context(&self, key: RecKey) -> JobContext {
        let (lo, hi) = record_rect(key);
        let size = hi[0] - lo[0];
        let min = [lo[0] - CONTEXT_MARGIN_M, lo[1] - CONTEXT_MARGIN_M];
        let span = size + 2.0 * CONTEXT_MARGIN_M;
        let areas = self.trail_state.areas.as_deref();
        let raster = areas.map(|a: &OsmAreas| {
            let pad = 8.0;
            let n = ((size + 2.0 * pad) / GRID_STEP_M).ceil() as usize;
            a.rasterize([lo[0] - pad, lo[1] - pad], GRID_STEP_M, n, n)
        });
        let mut field = ExclusionField::new(lo, hi);
        // A polyline matters when its box comes within the largest ramp.
        let near = |line: &[[f64; 2]]| {
            let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for p in line {
                for k in 0..2 {
                    a[k] = a[k].min(p[k]);
                    b[k] = b[k].max(p[k]);
                }
            }
            line.len() >= 2
                && b[0] >= lo[0] - 60.0
                && a[0] <= hi[0] + 60.0
                && b[1] >= lo[1] - 60.0
                && a[1] <= hi[1] + 60.0
        };
        // Trails, even when the layer is hidden (L), and the ways of the
        // trails extract that are roads or tracks.
        for (trail, points) in self.trail_state.trails.iter().zip(&self.trail_state.world) {
            let line: Vec<[f64; 2]> = points
                .iter()
                .map(|p| [f64::from(p[0]), f64::from(p[2])])
                .collect();
            if !near(&line) {
                continue;
            }
            let kind = if is_path_like(&trail.highway) {
                ExclusionKind::Trail
            } else {
                ExclusionKind::Road
            };
            field.add_polyline(kind, &line);
        }
        if let Some(areas) = areas {
            for (highway, line) in &areas.roads {
                let kind = if is_path_like(highway) {
                    ExclusionKind::Trail
                } else {
                    ExclusionKind::Road
                };
                field.add_polyline(kind, line);
            }
            for lake in areas.polygons_near(AreaKind::Water, lo, hi, 40.0) {
                field.add_lake(lake);
            }
        }
        for refuge in &self.refuge_state.refuges {
            let (x, y) = self.layout.projection.to_local(refuge.lon, refuge.lat);
            field.add_point(ExclusionKind::Refuge, [x, y]);
        }
        for photo in &self.photo_state.photos {
            if let Some(w) = photo.world {
                field.add_point(ExclusionKind::Photo, [f64::from(w[0]), f64::from(w[2])]);
            }
        }
        for track in &self.track_state.tracks {
            for part in &track.world {
                let line: Vec<[f64; 2]> = part
                    .iter()
                    .map(|p| [f64::from(p[0]), f64::from(p[2])])
                    .collect();
                field.add_polyline(ExclusionKind::Gpx, &line);
            }
        }
        JobContext {
            heights: LazyGrid::new(min, span),
            areas: raster,
            field,
        }
    }

    /// Builds the instance lists: tiles in view, nearest first; per
    /// instance its LOD band (hysteresis) and the neighbouring band while it
    /// is in a fade window.
    fn rebin_vegetation(&mut self, lod: &LodDistances, density: f32, height: f32, view_proj: Mat4) {
        let cam = self.camera.position;
        let matrix = view_proj.to_cols_array_2d();
        let mode = self.mode;
        let vis = [
            height_visibility(HeightGroup::Trees, mode, height),
            height_visibility(HeightGroup::Rocks, mode, height),
            height_visibility(HeightGroup::Neves, mode, height),
        ];
        let state = &mut self.vegetation;
        let mut order: Vec<(f64, RecKey)> = state
            .records
            .iter()
            .filter(|(key, rec)| {
                let (lo, hi) = record_rect(**key);
                !rec.items.is_empty()
                    && box_in_frustum(
                        &matrix,
                        [lo[0] as f32 - 30.0, rec.lo - 40.0, lo[1] as f32 - 30.0],
                        [hi[0] as f32 + 30.0, rec.hi + 40.0, hi[1] as f32 + 30.0],
                    )
            })
            .map(|(key, _)| {
                (
                    rect_distance(record_rect(*key), f64::from(cam.x), f64::from(cam.z)),
                    *key,
                )
            })
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut lists: Vec<Vec<VegInstance>> = vec![Vec::new(); SLOTS];
        let mut total = 0usize;
        let mut reach = lod.trees[2];
        let h = HYSTERESIS;
        'tiles: for (_, key) in order {
            let Some(rec) = state.records.get_mut(&key) else {
                continue;
            };
            for i in 0..rec.items.len() {
                if rec.keys[i] >= density {
                    break;
                }
                let mut inst = rec.items[i];
                let model = inst.b[3] as u8;
                let group = match group_of(model) {
                    HeightGroup::Trees => 0,
                    HeightGroup::Rocks => 1,
                    HeightGroup::Neves => 2,
                };
                if inst.b[2] >= vis[group] {
                    continue;
                }
                let d = glam::Vec3::from(inst.pos).distance(cam);
                let (t, n) = thresholds(lod, model, inst.a[0]);
                let t = &t[..n];
                let s = match rec.states[i] {
                    u8::MAX => initial_state(d, t),
                    prev => update_state(d, prev, t),
                };
                rec.states[i] = s;
                inst.a[3] = f32::from(s);
                let mut bands: [Option<u8>; 2] = [None, None];
                if usize::from(s) < n {
                    bands[0] = Some(s);
                    let k = usize::from(s);
                    let w = fade_width(t[k]);
                    if k + 1 < n && d >= t[k] * (1.0 + h) - w - BIN_MARGIN_M {
                        bands[1] = Some(s + 1);
                    }
                }
                if s > 0 {
                    let k = usize::from(s - 1);
                    if d <= t[k] * (1.0 - h) + BIN_MARGIN_M {
                        bands[1] = bands[1].or(Some(s - 1));
                    }
                }
                for band in bands.into_iter().flatten() {
                    if let Some(slot) = slot_of(model, band) {
                        lists[slot].push(inst);
                        total += 1;
                    }
                }
                if total >= MAX_INSTANCES {
                    if kind_of_model(model) == VegKind::Tree {
                        reach = reach.min(d);
                    }
                    break 'tiles;
                }
            }
        }
        let mut flat: Vec<VegInstance> = Vec::with_capacity(total);
        for (slot, list) in lists.iter().enumerate() {
            state.slots[slot] = Slot {
                first: flat.len() as u32,
                count: list.len() as u32,
            };
            flat.extend_from_slice(list);
        }
        state.instances = total;
        state.tree_reach_m = reach;
        self.gpu.set_vegetation_instances(&flat);
    }

    /// The regulator's degradation tier (US-30 turns the wind off from 2).
    pub(super) fn vegetation_tier(&self) -> u8 {
        self.vegetation.regulator.step()
    }

    /// Per-frame uniforms of the draws, and the understory of the terrain.
    fn vegetation_draws(&mut self, lod: &LodDistances, height: f32, density: f32) {
        let mode = self.mode;
        let vis = |g| height_visibility(g, mode, height);
        // US-30: the wind widens the sway (1 when calm, and from the
        // regulator's tier 2 on).
        let sway = if self.vegetation.reduced_motion {
            0.0
        } else {
            self.weather_sway(self.vegetation.regulator.step())
        };
        let mut draws = Vec::with_capacity(SLOTS);
        for (slot, s) in self.vegetation.slots.iter().enumerate() {
            let (mesh, kind, band) = slot_info(slot);
            let (thresholds, count, group, shadow, flatten) = match kind {
                DrawKind::Tree | DrawKind::Impostor => {
                    (lod.trees, 3.0, HeightGroup::Trees, lod.tree_shadow, 0.0)
                }
                DrawKind::Snag => (
                    [lod.snags[0], lod.snags[1], 0.0],
                    2.0,
                    HeightGroup::Trees,
                    lod.tree_shadow,
                    0.0,
                ),
                DrawKind::Block => (
                    [lod.big_blocks, 0.0, 0.0],
                    1.0,
                    HeightGroup::Rocks,
                    lod.block_shadow,
                    0.0,
                ),
                DrawKind::Clast => (
                    [lod.clasts[1], 0.0, 0.0],
                    1.0,
                    HeightGroup::Rocks,
                    0.0,
                    lod.clasts[0],
                ),
                DrawKind::Neve => (
                    [lod.neves[1], 0.0, 0.0],
                    1.0,
                    HeightGroup::Neves,
                    0.0,
                    lod.neves[0],
                ),
            };
            draws.push(DrawCall {
                mesh,
                first: s.first,
                count: s.count,
                uniform: DrawUniform {
                    info: [kind as u8 as f32, f32::from(band), count, sway],
                    thresholds: [thresholds[0], thresholds[1], thresholds[2], 0.0],
                    params: [vis(group), shadow, flatten, lod.small_blocks],
                    pad: [0.0; 4],
                },
            });
        }
        self.gpu.set_vegetation_draws(draws);
        self.gpu.vegetation.active = self.vegetation.instances > 0;
        // Understory: the photographed canopy darkens where 3D trees stand.
        let range = lod.trees[2].min(self.vegetation.tree_reach_m.max(lod.trees[1]));
        let strength = vis(HeightGroup::Trees) * density.min(1.0);
        self.gpu.understory = if strength > 0.0 && self.vegetation.instances > 0 {
            [strength, range, fade_width(range), 0.0]
        } else {
            [0.0; 4]
        };
    }

    fn publish_vegetation(
        &mut self,
        settings: pyren3d_terrain::vegetation::VegetationSettings,
        height: f32,
        visible: bool,
    ) {
        let sig = hash_of(&(
            settings.enabled,
            settings.density.key(),
            crate::ortho::current().stored_value(),
            visible,
        ));
        if !self.vegetation.frame_no.is_multiple_of(15) && sig == self.vegetation.published_sig {
            return;
        }
        self.vegetation.published_sig = sig;
        let state = &self.vegetation;
        let count =
            |slots: std::ops::Range<usize>| -> u32 { slots.map(|i| state.slots[i].count).sum() };
        let active = self.gpu.vegetation.active;
        let (draw_calls, triangles) = if active {
            self.gpu.vegetation.stats()
        } else {
            (0, 0)
        };
        let mut kinds: HashMap<&str, usize> = HashMap::new();
        let mut stored = 0usize;
        for (key, rec) in &state.records {
            stored += rec.items.len();
            let name = match key.0 {
                JobKind::Trees => "trees",
                JobKind::Blocks => "blocks",
                JobKind::Neves => "neves",
                JobKind::Clasts => "scree",
            };
            *kinds.entry(name).or_default() += 1;
        }
        let snags_stored: usize = state
            .records
            .values()
            .flat_map(|r| r.items.iter())
            .filter(|i| i.b[3] as u8 == MODEL_SNAG)
            .count();
        let lod = state.lod;
        let json = serde_json::json!({
            "enabled": settings.enabled,
            "density": settings.density.key(),
            "densityFactor": settings.density.factor(),
            "habillage": crate::ortho::current().stored_value(),
            "rule": match state.rule { Some(PhotoRule::Relief) => "relief", _ => "photo" },
            "mode": self.mode.as_str(),
            "heightAboveGroundM": height,
            "visible": visible && active,
            "instances": {
                "trees": {
                    "full": if active { count(0..12) } else { 0 },
                    "simplified": if active { count(12..24) } else { 0 },
                    "impostor": if active { count(24..25) } else { 0 },
                },
                "snags": if active { count(25..27) } else { 0 },
                "blocks": if active { count(27..30) } else { 0 },
                "clasts": if active { count(30..31) } else { 0 },
                "neves": if active { count(31..32) } else { 0 },
                "total": if active { state.instances } else { 0 },
                "stored": stored,
                "snagsStored": snags_stored,
            },
            "drawCalls": draw_calls,
            "triangles": triangles,
            "tiles": {
                "generated": state.records.len(),
                "byKind": kinds,
                "pending": state.queue.len() + usize::from(state.job.is_some()),
                "regenerating": state.regen.len(),
                "resnapPending": state.resnap.len(),
                "jobsDone": state.jobs_done,
            },
            "treeRangeM": state.range.range_m(),
            "treeRangeExtended": state.range.extended(),
            "distances": lod.map(|l| serde_json::json!({
                "trees": l.trees, "snags": l.snags, "bigBlocks": l.big_blocks,
                "smallBlocks": l.small_blocks, "clasts": l.clasts, "neves": l.neves,
                "treeShadow": l.tree_shadow, "blockShadow": l.block_shadow,
            })),
            "treeReachM": state.tree_reach_m,
            "regulator": {
                "step": state.regulator.step(),
                "p90Ms": state.regulator.p90(),
                "floor400": state.regulator.floor_range(),
                "message": state.regulator.simplified().then_some(SIMPLIFIED_MESSAGE),
            },
            "understory": self.gpu.understory,
            "photoGrids": self.gpu.ortho.photo_grids.len(),
            "photoGridBytes": self.gpu.ortho.photo_grids.bytes(),
            "classifyBacklog": self.gpu.ortho.classify_backlog(),
            "osmAreas": self.trail_state.areas.as_ref().map(|a| serde_json::json!({
                "water": a.count(AreaKind::Water),
                "glacier": a.count(AreaKind::Glacier),
                "scree": a.count(AreaKind::Scree),
                "bareRock": a.count(AreaKind::BareRock),
                "forest": a.count(AreaKind::Forest) + a.count(AreaKind::Wood),
                "roads": a.roads.len(),
            })),
            "gpuBytes": self.gpu.vegetation.bytes(),
            "cpuMsAvg": state.gen_ms,
            "reducedMotion": state.reduced_motion,
        });
        page::publish_info(json.to_string());
    }
}

/// Sets every instance on the drawn terrain surface (no element floats).
fn snap_record(
    rec: &mut Record,
    layout: &QuadtreeLayout,
    heights: &HashMap<TileId, Vec<u16>>,
    drawn: &HashSet<TileId>,
    stride: u32,
) {
    rec.lo = f32::INFINITY;
    rec.hi = f32::NEG_INFINITY;
    for inst in &mut rec.items {
        let (x, z) = (f64::from(inst.pos[0]), f64::from(inst.pos[2]));
        if let Some(h) = drawn_height(layout, heights, drawn, stride, x, z) {
            inst.pos[1] = h;
        }
        rec.lo = rec.lo.min(inst.pos[1]);
        rec.hi = rec.hi.max(inst.pos[1] + inst.a[0]);
    }
}
