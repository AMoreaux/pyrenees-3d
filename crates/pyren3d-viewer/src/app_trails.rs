//! OpenStreetMap trails inside the app (US-19): draping the extract once,
//! the « Sentiers » toggle, picking, the hover tooltip and the trail card.
//!
//! Child module of `app`, so it reads the camera and the heightmap directly.
//! Parsing, styles and draping are `pyren3d_terrain::trails`; the pipeline is
//! `trails_gpu`.
//!
//! The extract is draped on the height tiles loaded when it arrives (the
//! whole GLO-30 base, and whatever fine tiles are already there), like a GPX
//! track. Fine tiles come and go with the camera: the spans of ways they
//! touch are then re-draped a few at a time (US-23, `app_redrape`), and only
//! those ways' segments are rewritten in the instance buffer.

use std::rc::Rc;

use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    distance_to_projected, drape_trail_with_levels, ground_height_and_level, push_trail_segments,
    trail_card_markup, trail_tooltip, Difficulty, OsmAreas, RedrapeLine, Trail, TrailSegment,
    TrailsToggle, PICK_RADIUS_PX, RIBBON_LIFT_M, TRAIL_SELECTED_EXTRA_PX,
};

use super::App;
use crate::project::project_css;
use crate::trails::{self, TrailAction};

pub(super) struct TrailState {
    pub toggle: TrailsToggle,
    pub trails: Vec<Trail>,
    /// Draped ways, viewer frame, lifted like the GPX ribbons.
    pub world: Vec<Vec<[f32; 3]>>,
    /// Per way, its draped heights and spans for the re-drape (US-23).
    pub lines: Vec<RedrapeLine>,
    /// Per way, its first segment and segment count in the instance buffer.
    slots: Vec<(usize, usize)>,
    pub loaded: bool,
    pub failed: bool,
    pub selected: Option<usize>,
    pub hover: Option<usize>,
    pub segment_count: usize,
    pub view_proj: Mat4,
    hover_view: Mat4,
    ui_dirty: bool,
    /// OSM water and glacier outlines, scree, rock, forest and roads, loaded
    /// with the trails (US-21, decision 29). Shared: US-21 reads them for
    /// its exclusions and névés, US-22 for the shore and the glaciers.
    pub areas: Option<Rc<OsmAreas>>,
}

impl TrailState {
    pub fn new() -> Self {
        Self {
            toggle: TrailsToggle::default(),
            trails: Vec::new(),
            world: Vec::new(),
            lines: Vec::new(),
            slots: Vec::new(),
            loaded: false,
            failed: false,
            selected: None,
            hover: None,
            segment_count: 0,
            view_proj: Mat4::IDENTITY,
            hover_view: Mat4::IDENTITY,
            ui_dirty: true,
            areas: None,
        }
    }

    fn shown(&self) -> bool {
        self.toggle.visible && self.loaded
    }
}

impl App {
    /// Once per frame, after the track markers (same view).
    pub(super) fn trails_frame(&mut self, view_proj: Mat4) {
        self.trail_state.view_proj = view_proj;
        if let Some(result) = trails::take_loaded() {
            match result {
                Ok(list) => self.drape_trails(list),
                Err(_) => self.trail_state.failed = true,
            }
            self.trail_state.ui_dirty = true;
        }
        if let Some(Ok(extract)) = trails::take_areas() {
            self.trail_state.areas = Some(Rc::new(extract.project(&self.layout.projection)));
        }
        for action in trails::take_actions() {
            self.apply_trail_action(action);
        }
        self.update_trail_hover(view_proj);
        if self.trail_state.ui_dirty {
            self.trail_state.ui_dirty = false;
            self.paint_trail_ui();
        }
    }

    fn drape_trails(&mut self, list: Vec<Trail>) {
        let layout = &self.layout;
        let heights = &self.heights;
        let sample = |x: f64, y: f64| ground_height_and_level(layout, heights, x, y);
        let mut world: Vec<Vec<[f32; 3]>> = Vec::with_capacity(list.len());
        let mut lines = Vec::with_capacity(list.len());
        for trail in &list {
            let (lifted, points, levels) = drape_trail_with_levels(
                &layout.projection,
                &trail.coords,
                sample,
                self.elevation_min,
            );
            world.push(lifted);
            lines.push(RedrapeLine::new(&points, &levels));
        }
        let state = &mut self.trail_state;
        state.trails = list;
        state.world = world;
        state.lines = lines;
        state.loaded = true;
        self.upload_trails();
        self.update_redrape_gaps();
    }

    /// Builds every segment again and uploads them, noting where each way's
    /// segments sit for the partial updates.
    fn upload_trails(&mut self) {
        let state = &mut self.trail_state;
        // Neutral layer first, the hardest grades on top.
        let mut segments: Vec<TrailSegment> = Vec::new();
        let mut slots = vec![(0, 0); state.trails.len()];
        for difficulty in Difficulty::ALL {
            for (i, (trail, points)) in state.trails.iter().zip(&state.world).enumerate() {
                if trail.difficulty == difficulty {
                    let first = segments.len();
                    push_trail_segments(&mut segments, points, difficulty, 0.0);
                    slots[i] = (first, segments.len() - first);
                }
            }
        }
        state.slots = slots;
        state.segment_count = segments.len();
        self.gpu.set_trails(&segments);
    }

    /// After a re-drape (US-23): the lifted points of way `index` over
    /// `range` follow its new heights, and its segments are rewritten in
    /// place. Returns `false` when its segment count changed (then the caller
    /// uploads everything again).
    pub(super) fn redraped_trail(
        &mut self,
        index: usize,
        range: std::ops::RangeInclusive<usize>,
    ) -> bool {
        let state = &mut self.trail_state;
        let (Some(line), Some(points), Some(trail)) = (
            state.lines.get(index),
            state.world.get_mut(index),
            state.trails.get(index),
        ) else {
            return true;
        };
        for k in range {
            if let (Some(p), Some(&h)) = (points.get_mut(k), line.heights().get(k)) {
                p[1] = h + RIBBON_LIFT_M;
            }
        }
        let mut segments = Vec::new();
        push_trail_segments(&mut segments, points, trail.difficulty, 0.0);
        let (first, count) = state.slots.get(index).copied().unwrap_or((0, 0));
        if segments.len() != count {
            return false;
        }
        self.gpu.update_trails(first, &segments);
        if self.trail_state.selected == Some(index) {
            self.upload_selected_trail();
        }
        true
    }

    /// Uploads the whole instance buffer again (a way's segment count moved).
    pub(super) fn reupload_trails(&mut self) {
        self.upload_trails();
        self.upload_selected_trail();
    }

    fn apply_trail_action(&mut self, action: TrailAction) {
        self.trail_state.ui_dirty = true;
        match action {
            TrailAction::Toggle => {
                let visible = !self.trail_state.toggle.visible;
                self.set_trails_visible(visible);
            }
            TrailAction::SetVisible(visible) => self.set_trails_visible(visible),
            TrailAction::Select(osm_id) => {
                let index = self
                    .trail_state
                    .trails
                    .iter()
                    .position(|t| t.osm_id == osm_id);
                if index.is_some() && !self.trail_state.toggle.visible {
                    self.set_trails_visible(true);
                }
                if index.is_some() {
                    self.open_trail(index);
                }
            }
            TrailAction::CloseCard => self.open_trail(None),
        }
    }

    fn set_trails_visible(&mut self, visible: bool) {
        let state = &mut self.trail_state;
        if state.toggle.visible != visible {
            state.toggle.toggle();
        }
        self.gpu.trails.visible = visible;
        if !visible {
            // Hiding the layer closes its card and its tooltip.
            self.open_trail(None);
            self.trail_state.hover = None;
            trails::paint_tooltip(None);
        }
    }

    /// Opens the card of a trail (closing the other right-side cards), or
    /// closes it.
    pub(super) fn open_trail(&mut self, index: Option<usize>) {
        if index.is_some() {
            crate::overlay::request_select(None);
            self.open_photo(None);
            self.open_track(None);
            self.open_refuge(None);
        }
        if self.trail_state.selected == index {
            return;
        }
        self.trail_state.selected = index;
        self.trail_state.ui_dirty = true;
        self.upload_selected_trail();
    }

    /// The open trail's segments, drawn again on top.
    fn upload_selected_trail(&mut self) {
        let mut segments = Vec::new();
        if let Some(i) = self.trail_state.selected {
            let state = &self.trail_state;
            if let (Some(trail), Some(points)) = (state.trails.get(i), state.world.get(i)) {
                push_trail_segments(
                    &mut segments,
                    points,
                    trail.difficulty,
                    TRAIL_SELECTED_EXTRA_PX,
                );
            }
        }
        self.gpu.set_selected_trail(&segments);
    }

    /// Trail under a point, CSS pixels: 8 px tolerance, like the GPX tracks.
    pub(super) fn pick_trail(&self, x: f32, y: f32) -> Option<usize> {
        let state = &self.trail_state;
        if !state.shown() {
            return None;
        }
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let view_proj = state.view_proj;
        let mut best: Option<(f32, usize)> = None;
        for (index, points) in state.world.iter().enumerate() {
            let projected: Vec<Option<[f32; 2]>> = points
                .iter()
                .map(|p| project_css(view_proj, Vec3::from(*p), css_w, css_h).map(|(a, b)| [a, b]))
                .collect();
            if let Some((d, _)) = distance_to_projected(&projected, [x, y]) {
                if d <= PICK_RADIUS_PX && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, index));
                }
            }
        }
        best.map(|(_, index)| index)
    }

    /// Tooltip of the trail under the pointer (marked routes and named
    /// ways), refreshed when the pointer or the view moves. Nothing while
    /// dragging, or when a GPX track is under the pointer (it has priority).
    fn update_trail_hover(&mut self, view_proj: Mat4) {
        let moved = trails::take_pointer().is_some();
        let view_changed = view_proj != self.trail_state.hover_view;
        if !moved && !view_changed {
            return;
        }
        self.trail_state.hover_view = view_proj;
        let at = trails::pointer().filter(|_| !self.dragging && self.trail_state.shown());
        let hover = at.and_then(|(x, y)| {
            if self.pick_track(x, y).is_some() {
                return None;
            }
            self.pick_trail(x, y)
        });
        if self.trail_state.hover != hover {
            self.trail_state.hover = hover;
            self.trail_state.ui_dirty = true;
        }
        let tip = at.zip(hover).and_then(|((x, y), i)| {
            let (title, grade) = trail_tooltip(self.trail_state.trails.get(i)?)?;
            Some((x, y, title, grade))
        });
        match &tip {
            Some((x, y, title, grade)) => {
                trails::paint_tooltip(Some((*x, *y, title, grade.as_deref())))
            }
            None => trails::paint_tooltip(None),
        }
    }

    fn paint_trail_ui(&self) {
        let state = &self.trail_state;
        trails::paint_toggle(state.toggle.aria_pressed(), !state.failed, state.shown());
        let card = state
            .selected
            .and_then(|i| state.trails.get(i))
            .map(trail_card_markup);
        trails::paint_card(card.as_deref());
        self.publish_trails_info();
    }

    /// `pyren3dTrailsInfo()`: the layer, and the re-drape counters (US-23).
    pub(super) fn publish_trails_info(&self) {
        let state = &self.trail_state;
        let id = |i: Option<usize>| {
            i.and_then(|i| state.trails.get(i))
                .map(|t| serde_json::Value::from(t.osm_id))
                .unwrap_or(serde_json::Value::Null)
        };
        let info = serde_json::json!({
            "loaded": state.loaded,
            "failed": state.failed,
            "visible": state.toggle.visible,
            "trails": state.trails.len(),
            "segments": state.segment_count,
            "vertices": state.world.iter().map(Vec::len).sum::<usize>(),
            "selected": id(state.selected),
            "hover": id(state.hover),
            "redrape": self.redrape_info(),
        });
        trails::set_info_json(info.to_string());
    }
}
