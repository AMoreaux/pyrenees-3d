//! Refuges, gîtes and cabanes inside the app (US-20): the DOM markers placed
//! on the ground each frame, hidden behind ridges like the summit labels,
//! the refuge card, and the flight from the search.
//!
//! Child module of `app`, so it reads the camera and the heightmap directly.
//! Parsing, icons and the card markup are `pyren3d_terrain::refuges`; the
//! DOM is `crate::refuges`.

use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    ground_height, marker_on_screen, marker_visible, occluded_by_ridge, refuge_card_markup, Refuge,
    MARKER_LIFT_M, MARKER_MARGIN_PX,
};

use super::App;
use crate::project::project_css;
use crate::refuges::{self, MarkerInfo, RefugeAction};

/// Occlusion and ground heights are refreshed when the eye moves, and at
/// least this often (fine tiles come and go).
const REFRESH_FRAMES: u32 = 30;

pub(super) struct RefugeState {
    pub refuges: Vec<Refuge>,
    /// Anchor in the viewer frame (X east, Y up, Z north): ground + lift.
    world: Vec<Vec3>,
    nodes: Vec<web_sys::Element>,
    /// Ridge test per marker; `None` once the eye has moved (re-tested
    /// when the marker is on screen).
    occluded: Vec<Option<bool>>,
    markers: Vec<MarkerInfo>,
    occlusion_eye: Vec3,
    frames: u32,
    pub loaded: bool,
    pub failed: bool,
    pub selected: Option<usize>,
    ui_dirty: bool,
}

impl RefugeState {
    pub fn new() -> Self {
        Self {
            refuges: Vec::new(),
            world: Vec::new(),
            nodes: Vec::new(),
            occluded: Vec::new(),
            markers: Vec::new(),
            occlusion_eye: Vec3::splat(f32::NAN),
            frames: 0,
            loaded: false,
            failed: false,
            selected: None,
            ui_dirty: true,
        }
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.refuges.iter().position(|r| r.matches_id(id))
    }
}

impl App {
    /// Once per frame, after the trails (same view).
    pub(super) fn refuges_frame(&mut self, view_proj: Mat4) {
        if let Some(result) = refuges::take_loaded() {
            match result {
                Ok(list) => self.install_refuges(list),
                Err(_) => self.refuge_state.failed = true,
            }
            self.refuge_state.ui_dirty = true;
        }
        for action in refuges::take_actions() {
            self.apply_refuge_action(action);
        }
        self.place_refuge_markers(view_proj);
        if self.refuge_state.ui_dirty {
            self.refuge_state.ui_dirty = false;
            let state = &self.refuge_state;
            let card = state
                .selected
                .and_then(|i| state.refuges.get(i))
                .map(refuge_card_markup);
            refuges::paint_card(card.as_deref());
            refuges::paint_credit(state.loaded && !state.refuges.is_empty());
        }
        let state = &self.refuge_state;
        refuges::set_info(state.loaded, state.failed, state.selected, &state.markers);
    }

    fn install_refuges(&mut self, list: Vec<Refuge>) {
        crate::overlay::set_search_refuges(&list);
        let state = &mut self.refuge_state;
        state.nodes = refuges::create_markers(&list);
        state.world = list
            .iter()
            .map(|r| {
                let (east, north) = self.layout.projection.to_local(r.lon, r.lat);
                Vec3::new(east as f32, self.elevation_min, north as f32)
            })
            .collect();
        state.occluded = vec![None; list.len()];
        state.markers = vec![MarkerInfo::default(); list.len()];
        state.occlusion_eye = Vec3::splat(f32::NAN);
        state.refuges = list;
        state.loaded = true;
        self.refresh_refuge_heights();
    }

    /// Ground under each refuge on the finest loaded tile, plus the lift.
    fn refresh_refuge_heights(&mut self) {
        let layout = &self.layout;
        let heights = &self.heights;
        for p in &mut self.refuge_state.world {
            if let Some(ground) = ground_height(layout, heights, f64::from(p.x), f64::from(p.z)) {
                p.y = ground + MARKER_LIFT_M;
            }
        }
    }

    fn apply_refuge_action(&mut self, action: RefugeAction) {
        match action {
            RefugeAction::Select(id) => {
                if let Some(index) = self.refuge_state.index_of(&id) {
                    self.open_refuge(Some(index));
                }
            }
            // US-37: in the Réaliste the card opens on the spot, no flight.
            RefugeAction::Fly(_) if self.trail_realiste_active() => {}
            RefugeAction::Fly(id) => {
                if let Some(index) = self.refuge_state.index_of(&id) {
                    let target = self.refuge_state.world[index];
                    self.fly_to_point(target);
                }
            }
            RefugeAction::CloseCard => self.open_refuge(None),
        }
    }

    /// Opens the card of a refuge (closing the other right-side cards), or
    /// closes it.
    pub(super) fn open_refuge(&mut self, index: Option<usize>) {
        if index.is_some() {
            crate::overlay::request_select(None);
            self.open_photo(None);
            self.open_track(None);
            self.open_trail(None);
        }
        if self.refuge_state.selected == index {
            return;
        }
        self.refuge_state.selected = index;
        self.refuge_state.ui_dirty = true;
    }

    /// Projects the markers; behind a ridge (same test and camera as the
    /// summit labels) or off screen, a marker is hidden. A marker's ridge
    /// test is redone only once the eye has moved (or every
    /// `REFRESH_FRAMES` frames), and only while it is on screen.
    fn place_refuge_markers(&mut self, view_proj: Mat4) {
        if self.refuge_state.refuges.is_empty() {
            return;
        }
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let eye = self.camera.position;
        self.refuge_state.frames += 1;
        // The first eye is NaN: the distance is NaN, never "unchanged".
        let moved = eye.distance(self.refuge_state.occlusion_eye);
        let refresh = self.refuge_state.frames >= REFRESH_FRAMES || moved.is_nan() || moved > 0.5;
        if refresh {
            self.refuge_state.frames = 0;
            self.refuge_state.occlusion_eye = eye;
            self.refresh_refuge_heights();
            self.refuge_state.occluded.fill(None);
        }
        let state = &mut self.refuge_state;
        for i in 0..state.refuges.len() {
            let world = state.world[i];
            let projected = project_css(view_proj, world, css_w, css_h);
            let on_screen = marker_on_screen(projected, (css_w, css_h), MARKER_MARGIN_PX);
            if on_screen && state.occluded[i].is_none() {
                let layout = &self.layout;
                let heights = &self.heights;
                state.occluded[i] = Some(occluded_by_ridge(
                    [eye.x, eye.y, eye.z],
                    f64::from(world.x),
                    f64::from(world.z),
                    world.y,
                    |sx, sy| layout.sample_elevation(heights, sx, sy),
                ));
            }
            let occluded = on_screen && state.occluded[i] == Some(true);
            let visible = marker_visible(on_screen, occluded);
            let (x, y) = projected.unwrap_or((0.0, 0.0));
            state.markers[i] = MarkerInfo {
                x,
                y,
                on_screen,
                occluded,
                visible,
            };
            if let Some(node) = state.nodes.get(i) {
                let at = visible.then_some((x, y));
                refuges::paint_marker(node, at, state.selected == Some(i));
            }
        }
    }
}
