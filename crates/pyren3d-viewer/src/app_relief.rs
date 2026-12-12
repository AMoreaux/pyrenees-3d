//! « Détail du relief » (US-15) in the frame loop: which fine tiles to fetch,
//! when to drop them, the mesh density, and the slow-GPU guard.
//!
//! Levels 0 to 4 (GLO-30) are loaded at start and never leave. Levels 5 and 6
//! (MDT05) are fetched one by one while the camera is near and dropped when it
//! leaves or when the slider goes down. A fine tile is drawn only once all
//! four siblings are loaded, so the base shows through until then.
//!
//! Every height tile that arrives or leaves is noted in `App::tile_changes`
//! for the incremental re-drape of the trails and tracks (US-23).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use pyren3d_terrain::{
    build_mesh_strided, classify_renderer, decode_u16_le, fine_credit_visible, initial_level,
    relief_detail, select_gated, step_down, DetailMeta, FrameGovernor, GpuClass, Selection,
    SplitPolicy, TileChange, TileId, TileIndex, ATTRIBUTION_MDT05, RELIEF_LEVELS,
};

use super::{fetch_bytes, App};
use crate::relief;

/// Fine tiles kept in memory. About 200 KB of GPU buffers each.
const FINE_CACHE_MAX: usize = 420;
/// Fine tiles in flight at once.
const MAX_PENDING: usize = 10;
/// Fine tiles meshed per frame, so a burst of arrivals does not stall one.
const MAX_UPLOADS_PER_FRAME: usize = 6;

type Arrival = (TileId, Result<Vec<u16>, String>);

thread_local! {
    static INBOX: RefCell<Vec<Arrival>> = const { RefCell::new(Vec::new()) };
}

pub(super) struct ReliefState {
    pub level: u8,
    /// The user chose this step (slider or hook). Only then is it stored, and
    /// only an automatic step is lowered by the frame-time guard.
    pub chosen: bool,
    governor: FrameGovernor,
    detail: Option<DetailMeta>,
    base_max: u32,
    fine_min: u32,
    stride: u32,
    renderer: String,
    class: GpuClass,
    pending: HashSet<TileId>,
    failed: HashSet<TileId>,
    last_used: HashMap<TileId, u64>,
    frame_no: u64,
    note: Option<String>,
    wanted: usize,
}

impl ReliefState {
    pub fn new(index: &TileIndex) -> Self {
        let renderer = relief::probe_renderer();
        let class = classify_renderer(&renderer);
        let (level, chosen) = initial_level(relief::read_stored().as_deref(), class);
        let (base_max, fine_min) = match &index.detail {
            Some(detail) => (detail.min_level - 1, detail.min_level),
            None => (index.max_level, u32::MAX),
        };
        web_sys::console::log_1(
            &format!(
                "Détail du relief: {} ({}), GPU « {renderer} » classé {class:?}",
                RELIEF_LEVELS[usize::from(level)].label,
                if chosen { "mémorisé" } else { "par défaut" }
            )
            .into(),
        );
        Self {
            level,
            chosen,
            governor: FrameGovernor::new(),
            detail: index.detail.clone(),
            base_max,
            fine_min,
            stride: relief_detail(level).effective_stride(index.segments),
            renderer,
            class,
            pending: HashSet::new(),
            failed: HashSet::new(),
            last_used: HashMap::new(),
            frame_no: 0,
            note: None,
            wanted: 0,
        }
    }

    pub fn base_max(&self) -> u32 {
        self.base_max
    }

    pub fn stride(&self) -> u32 {
        self.stride
    }
}

impl App {
    fn relief_cap(&self) -> u32 {
        relief_detail(self.relief.level)
            .effective_max_level(self.relief.base_max, self.layout.max_level)
    }

    /// US-33 (S-5): fine relief tiles requested and not arrived yet.
    pub(super) fn relief_in_flight(&self) -> usize {
        self.relief.pending.len()
    }

    fn fine_loaded(&self) -> usize {
        self.meshes
            .keys()
            .filter(|id| id.level >= self.relief.fine_min)
            .count()
    }

    /// Slider and hook requests, the slow-GPU guard, and arrived tiles. Runs
    /// once per frame, before the selection.
    pub(super) fn relief_frame_start(&mut self, frame_ms: f64) {
        self.relief.frame_no += 1;
        if let Some(level) = relief::take_request() {
            self.set_relief_level(level, true);
        }
        if self.relief.level > 0 && self.relief.governor.push(frame_ms) {
            if self.relief.chosen {
                self.relief.note = Some("Images lentes : baissez le détail.".to_string());
            } else {
                let lower = step_down(self.relief.level);
                web_sys::console::warn_1(
                    &format!(
                        "Détail du relief abaissé à « {} » : images trop lentes",
                        RELIEF_LEVELS[usize::from(lower)].label
                    )
                    .into(),
                );
                self.set_relief_level(lower, false);
            }
        }
        self.receive_fine_tiles();
    }

    /// Applies a step. A user choice is remembered; an automatic one is not.
    pub(super) fn set_relief_level(&mut self, level: u8, by_user: bool) {
        let level = level.min(RELIEF_LEVELS.len() as u8 - 1);
        if by_user {
            self.relief.chosen = true;
            relief::write_stored(level);
        }
        self.relief.note = None;
        self.relief.governor.reset();
        if level == self.relief.level {
            return;
        }
        self.relief.level = level;
        let cap = self.relief_cap();
        // Tiles deeper than the cap go: the walker's height and the picking
        // then follow what is drawn, and the memory comes back.
        let too_deep: Vec<TileId> = self
            .meshes
            .keys()
            .copied()
            .filter(|id| id.level > cap)
            .collect();
        for id in too_deep {
            self.meshes.remove(&id);
            if self.heights.remove(&id).is_some() {
                self.tile_changes.push(TileChange::Unloaded(id));
            }
            self.relief.last_used.remove(&id);
        }
        let stride = relief_detail(level).effective_stride(self.layout.segments);
        if stride != self.relief.stride {
            self.relief.stride = stride;
            self.rebuild_meshes();
        }
    }

    fn rebuild_meshes(&mut self) {
        let ids: Vec<TileId> = self.meshes.keys().copied().collect();
        for id in ids {
            let Some(tile) = self.heights.get(&id) else {
                continue;
            };
            if let Ok(cpu) = build_mesh_strided(&self.layout, id, tile, self.relief.stride) {
                self.meshes.insert(id, self.gpu.upload_mesh(&cpu));
            }
        }
    }

    fn receive_fine_tiles(&mut self) {
        let arrived: Vec<Arrival> = INBOX.with(|inbox| {
            let mut inbox = inbox.borrow_mut();
            let take = inbox.len().min(MAX_UPLOADS_PER_FRAME);
            inbox.drain(..take).collect()
        });
        let cap = self.relief_cap();
        for (id, result) in arrived {
            self.relief.pending.remove(&id);
            if id.level > cap {
                continue;
            }
            match result {
                Ok(heights) => {
                    match build_mesh_strided(&self.layout, id, &heights, self.relief.stride) {
                        Ok(cpu) => {
                            self.meshes.insert(id, self.gpu.upload_mesh(&cpu));
                            self.heights.insert(id, heights);
                            self.tile_changes.push(TileChange::Loaded(id));
                            self.relief.last_used.insert(id, self.relief.frame_no);
                        }
                        Err(err) => {
                            web_sys::console::warn_1(&format!("tuile fine {id}: {err}").into());
                            self.relief.failed.insert(id);
                        }
                    }
                }
                Err(err) => {
                    web_sys::console::warn_1(&format!("tuile fine {id}: {err}").into());
                    self.relief.failed.insert(id);
                }
            }
        }
    }

    /// Tiles to draw this frame, and the fetches and evictions that go with it.
    pub(super) fn select_for_draw(&mut self) -> Vec<TileId> {
        let step = relief_detail(self.relief.level);
        let cap = self.relief_cap();
        let policy = SplitPolicy {
            max_level: cap,
            fine_min_level: self.relief.fine_min,
            split_factor: step.split_factor,
            fine_split_factor: step.fine_split_factor,
        };
        let camera = [
            f64::from(self.camera.position.x),
            f64::from(self.camera.position.y),
            f64::from(self.camera.position.z),
        ];
        let drawn = {
            let meshes = &self.meshes;
            select_gated(
                &self.layout,
                camera,
                self.reference_elevation,
                policy,
                &|id| meshes.contains_key(&id),
            )
        };
        if cap >= self.relief.fine_min && self.relief.detail.is_some() {
            self.plan_fine_tiles(camera, policy);
        } else {
            self.relief.wanted = 0;
        }
        for id in &drawn.leaves {
            if id.level >= self.relief.fine_min {
                self.relief.last_used.insert(*id, self.relief.frame_no);
            }
        }
        self.evict_fine_tiles();
        self.publish_relief(&drawn);
        drawn.leaves
    }

    fn plan_fine_tiles(&mut self, camera: [f64; 3], policy: SplitPolicy) {
        let Some(detail) = self.relief.detail.clone() else {
            return;
        };
        let base_max = self.relief.base_max;
        let wanted: Selection = {
            let failed = &self.relief.failed;
            select_gated(
                &self.layout,
                camera,
                self.reference_elevation,
                policy,
                &|id| id.level <= base_max || (detail.has_tile(id) && !failed.contains(&id)),
            )
        };
        let mut missing = Vec::new();
        let mut count = 0usize;
        for id in &wanted.visited {
            if id.level < self.relief.fine_min {
                continue;
            }
            count += 1;
            self.relief.last_used.insert(*id, self.relief.frame_no);
            if !self.meshes.contains_key(id) && !self.relief.pending.contains(id) {
                missing.push(*id);
            }
        }
        self.relief.wanted = count;
        // Shallow tiles first: a parent must be there before its children matter.
        missing.sort_by_key(|id| id.level);
        for id in missing {
            if self.relief.pending.len() >= MAX_PENDING {
                break;
            }
            self.relief.pending.insert(id);
            let samples = (self.layout.samples() * self.layout.samples()) as usize;
            wasm_bindgen_futures::spawn_local(async move {
                let url = format!("tiles/{}/{}/{}.u16", id.level, id.x, id.y);
                let result = match fetch_bytes(&url).await {
                    Ok(bytes) => {
                        decode_u16_le(&bytes, samples).map_err(|err| format!("{url}: {err}"))
                    }
                    Err(err) => Err(err),
                };
                INBOX.with(|inbox| inbox.borrow_mut().push((id, result)));
            });
        }
    }

    /// Past the cache size, the fine tiles unused for longest go first. A tile
    /// used this frame stays.
    fn evict_fine_tiles(&mut self) {
        let fine_min = self.relief.fine_min;
        let mut loaded: Vec<(u64, TileId)> = self
            .meshes
            .keys()
            .filter(|id| id.level >= fine_min)
            .map(|id| (self.relief.last_used.get(id).copied().unwrap_or(0), *id))
            .collect();
        if loaded.len() <= FINE_CACHE_MAX {
            return;
        }
        loaded.sort_by_key(|(used, _)| *used);
        let excess = loaded.len() - FINE_CACHE_MAX;
        for (used, id) in loaded.into_iter().take(excess) {
            if used >= self.relief.frame_no {
                break;
            }
            self.meshes.remove(&id);
            if self.heights.remove(&id).is_some() {
                self.tile_changes.push(TileChange::Unloaded(id));
            }
            self.relief.last_used.remove(&id);
        }
    }

    fn publish_relief(&mut self, drawn: &Selection) {
        let cap = self.relief_cap();
        let loaded = self.fine_loaded();
        let has_fine = self.relief.detail.is_some();
        relief::sync(
            self.relief.level,
            !self.relief.chosen,
            has_fine,
            self.relief.note.as_deref(),
        );
        let visible = has_fine && fine_credit_visible(cap, self.relief.fine_min, loaded);
        let text = self
            .relief
            .detail
            .as_ref()
            .map_or(ATTRIBUTION_MDT05, |detail| detail.attribution.as_str());
        relief::sync_credit(visible, text);
        let drawn_fine = drawn
            .leaves
            .iter()
            .filter(|id| id.level >= self.relief.fine_min)
            .count();
        if self.relief.frame_no & 15 == 0 {
            relief::publish_info(format!(
                "{{\"level\":{},\"label\":\"{}\",\"chosen\":{},\"maxLevel\":{},\"stride\":{},\"fineLoaded\":{},\"fineDrawn\":{},\"fineWanted\":{},\"pending\":{},\"failed\":{},\"renderer\":{},\"gpuClass\":\"{:?}\"}}",
                self.relief.level,
                relief_detail(self.relief.level).label,
                self.relief.chosen,
                cap,
                self.relief.stride,
                loaded,
                drawn_fine,
                self.relief.wanted,
                self.relief.pending.len(),
                self.relief.failed.len(),
                serde_json::Value::String(self.relief.renderer.clone()),
                self.relief.class,
            ));
        }
    }
}
