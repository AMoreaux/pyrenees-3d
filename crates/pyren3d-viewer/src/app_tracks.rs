//! Imported tracks inside the app (US-11): import, draping, ribbons, picking,
//! the Traces panel and the track card state, framing, and storage writes.
//!
//! Child module of `app`, so it reads the camera and the heightmap directly.
//! The geometry and statistics are `pyren3d_terrain::track`.

use std::cell::RefCell;

use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    cursor_label, distance_to_projected, drape_track, frame_box, grade_at, ground_height,
    hex_to_linear_rgba, import_summary, name_from_file, occluded_by_ridge, panel_markup, parse_gpx,
    prepare_track, profile_at, push_ribbon, track_card_markup, CameraMode, DrapedTrack, GpxError,
    ProfileScale, RibbonVertex, RowMode, StoredTrack, TrackCardView, TrackRow, TrackStats,
    PICK_RADIUS_PX, RIBBON_LIFT_M, TRACK_PALETTE,
};
use wasm_bindgen::{JsCast, JsValue};

use super::{
    set_fly_state, App, Camera, FlightKind, SummitFlight, EYE_CLEARANCE_M, FLIGHT_FOV_DEG,
    MAX_FLIGHT_ALTITUDE_M,
};
use crate::project::project_css;
use crate::store;
use crate::tracks::{self, PendingImport, TrackAction};

/// Ribbon widths in CSS pixels (Designer: 3 at rest, 5 selected, 1 px dark
/// edge on each side, 11 px halo at 25 % when selected).
const WIDTH_REST_PX: f32 = 3.0;
const WIDTH_SELECTED_PX: f32 = 5.0;
const WIDTH_HALO_PX: f32 = 11.0;
const EDGE_COLOR: &str = "#0B1018";
/// Start and end closer than this read as a loop: one « D/A » marker.
const LOOP_M: f64 = 50.0;

pub(super) struct LoadedTrack {
    pub stored: StoredTrack,
    pub draped: DrapedTrack,
    /// Draped parts in the viewer frame, lifted by `RIBBON_LIFT_M`.
    pub world: Vec<Vec<[f32; 3]>>,
    pub json_len: usize,
}

thread_local! {
    static LOADED: RefCell<Option<Vec<StoredTrack>>> = const { RefCell::new(None) };
}

/// Records read back from storage, merged by the next frame.
pub(super) fn queue_loaded(tracks: Vec<StoredTrack>) {
    LOADED.with(|slot| *slot.borrow_mut() = Some(tracks));
}

pub(super) struct TrackState {
    pub tracks: Vec<LoadedTrack>,
    pub selected: Option<String>,
    pub panel_open: bool,
    pub row_mode: Option<(String, RowMode)>,
    pub card_confirm: bool,
    pub ribbons_dirty: bool,
    pub ui_dirty: bool,
    pub view_proj: Mat4,
}

impl TrackState {
    pub fn new() -> Self {
        Self {
            tracks: Vec::new(),
            selected: None,
            panel_open: false,
            row_mode: None,
            card_confirm: false,
            ribbons_dirty: true,
            ui_dirty: true,
            view_proj: Mat4::IDENTITY,
        }
    }

    fn get(&self, id: &str) -> Option<&LoadedTrack> {
        self.tracks.iter().find(|t| t.stored.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut LoadedTrack> {
        self.tracks.iter_mut().find(|t| t.stored.id == id)
    }

    fn selected_track(&self) -> Option<&LoadedTrack> {
        self.selected.as_deref().and_then(|id| self.get(id))
    }

    fn next_color(&self) -> String {
        TRACK_PALETTE
            .iter()
            .find(|color| !self.tracks.iter().any(|t| t.stored.color == **color))
            .unwrap_or(&TRACK_PALETTE[self.tracks.len() % TRACK_PALETTE.len()])
            .to_string()
    }

    fn dirty(&mut self) {
        self.ribbons_dirty = true;
        self.ui_dirty = true;
    }
}

impl App {
    /// Once per frame, before drawing.
    pub(super) fn tracks_frame(&mut self) {
        if let Some(loaded) = LOADED.with(|slot| slot.borrow_mut().take()) {
            for stored in loaded {
                if self.track_state.get(&stored.id).is_none() {
                    let track = self.drape(stored);
                    self.track_state.tracks.push(track);
                }
            }
            self.sort_tracks();
            self.track_state.dirty();
        }
        let imports = tracks::take_imports();
        if !imports.is_empty() {
            let mut added = Vec::new();
            for import in imports {
                added.extend(self.import(import));
            }
            self.after_import(&added);
        }
        for action in tracks::take_actions() {
            self.apply_track_action(action);
        }
        if let Some(hover) = tracks::take_profile_hover() {
            self.paint_profile_cursor(hover);
        }
        if self.track_state.ribbons_dirty {
            self.track_state.ribbons_dirty = false;
            let ribbons = self.build_ribbons();
            self.gpu.set_ribbons(&ribbons);
        }
        if self.track_state.ui_dirty {
            self.track_state.ui_dirty = false;
            self.paint_track_ui();
        }
    }

    fn sort_tracks(&mut self) {
        self.track_state.tracks.sort_by(|a, b| {
            b.stored
                .created_at_ms
                .total_cmp(&a.stored.created_at_ms)
                .then_with(|| a.stored.name.cmp(&b.stored.name))
        });
    }

    fn sample_ground(&self) -> impl Fn(f64, f64) -> Option<f32> + '_ {
        |x, y| ground_height(&self.layout, &self.heights, x, y)
    }

    fn drape(&self, stored: StoredTrack) -> LoadedTrack {
        let parts = stored.local_parts(&self.layout.projection);
        let draped = drape_track(&parts, self.sample_ground(), self.elevation_min);
        let world = draped
            .parts
            .iter()
            .map(|part| {
                part.iter()
                    .map(|p| [p.x as f32, p.h + RIBBON_LIFT_M, p.y as f32])
                    .collect()
            })
            .collect();
        let json_len = stored.to_json().len();
        LoadedTrack {
            stored,
            draped,
            world,
            json_len,
        }
    }

    /// Parses one file and adds its tracks. Returns the new ids.
    fn import(&mut self, import: PendingImport) -> Vec<String> {
        let PendingImport { file_name, text } = import;
        let file = match parse_gpx(&text) {
            Ok(file) => file,
            Err(err) => {
                tracks::toast_gpx_error(&file_name, &err);
                return Vec::new();
            }
        };
        let single = file.tracks.len() == 1;
        let fallback = name_from_file(&file_name);
        let mut added = Vec::new();
        let mut outside = 0usize;
        let mut distance = 0.0;
        let mut clipped = false;
        for (index, gpx_track) in file.tracks.iter().enumerate() {
            let geometry =
                match prepare_track(&self.layout.projection, &self.bounds, &gpx_track.segments) {
                    Ok(geometry) => geometry,
                    Err(_) => {
                        outside += 1;
                        continue;
                    }
                };
            let name = gpx_track
                .name
                .clone()
                .or_else(|| single.then(|| file.name.clone()).flatten())
                .unwrap_or_else(|| {
                    if single {
                        fallback.clone()
                    } else {
                        format!("{fallback} ({})", index + 1)
                    }
                });
            let stored = StoredTrack::from_geometry(
                new_uuid(),
                name,
                file_name.clone(),
                self.track_state.next_color(),
                js_sys::Date::now(),
                &self.layout.projection,
                &geometry,
                TrackStats::default(),
            );
            // Statistics come from the draped heights.
            let mut track = self.drape(stored);
            track.stored.stats = track.draped.stats;
            track.json_len = track.stored.to_json().len();
            distance += track.draped.stats.distance_m;
            clipped |= geometry.clipped;
            store::persist(track.stored.clone());
            added.push(track.stored.id.clone());
            self.track_state.tracks.push(track);
        }
        if added.is_empty() {
            tracks::toast_gpx_error(&file_name, &GpxError::OutsideArea);
            return added;
        }
        let mut notes = Vec::new();
        if outside > 0 {
            notes.push(format!(
                "{outside} trace(s) du fichier hors de la zone Maladeta, non importée(s)."
            ));
        }
        if clipped {
            notes.push("Partie hors de la zone Maladeta rognée.".to_string());
        }
        if file.skipped_points > 0 {
            notes.push(format!(
                "{} point(s) aux coordonnées illisibles ignoré(s).",
                file.skipped_points
            ));
        }
        let note = notes.join(" ");
        tracks::toast_ok(
            &file_name,
            &import_summary(added.len(), distance, clipped),
            (!note.is_empty()).then_some(note.as_str()),
        );
        added
    }

    /// One new track: its card opens. Several: the panel opens. Then the
    /// camera frames them.
    fn after_import(&mut self, added: &[String]) {
        if added.is_empty() {
            return;
        }
        self.sort_tracks();
        if added.len() == 1 {
            self.open_track(Some(added[0].clone()));
        } else {
            self.track_state.panel_open = true;
        }
        self.frame_tracks(added);
        self.track_state.dirty();
    }

    pub(super) fn open_track(&mut self, id: Option<String>) {
        if id.is_some() {
            // One panel per edge: the track card replaces the summit card.
            crate::overlay::request_select(None);
            if let Some(track) = id.as_deref().and_then(|id| self.track_state.get_mut(id)) {
                if !track.stored.visible {
                    track.stored.visible = true;
                    track.stored.updated_at_ms = js_sys::Date::now();
                    store::persist(track.stored.clone());
                }
            }
        }
        if self.track_state.selected != id {
            self.track_state.selected = id;
            self.track_state.card_confirm = false;
            self.track_state.dirty();
            self.paint_profile_cursor(None);
        }
    }

    pub(super) fn track_is_open(&self) -> bool {
        self.track_state.selected.is_some()
    }

    fn apply_track_action(&mut self, action: TrackAction) {
        let state = &mut self.track_state;
        state.ui_dirty = true;
        match action {
            TrackAction::Open(id) => {
                state.row_mode = None;
                let open = if state.selected.as_deref() == Some(id.as_str()) {
                    None
                } else {
                    Some(id)
                };
                self.open_track(open);
            }
            TrackAction::Select(id) => {
                state.row_mode = None;
                self.open_track(Some(id));
            }
            TrackAction::ToggleVisible(id) => {
                if let Some(track) = state.get_mut(&id) {
                    track.stored.visible = !track.stored.visible;
                    track.stored.updated_at_ms = js_sys::Date::now();
                    store::persist(track.stored.clone());
                    // Hiding the open track closes its card.
                    if !track.stored.visible && state.selected.as_deref() == Some(id.as_str()) {
                        state.selected = None;
                    }
                    state.ribbons_dirty = true;
                }
            }
            TrackAction::ShowAll | TrackAction::HideAll => {
                let visible = action == TrackAction::ShowAll;
                for track in &mut state.tracks {
                    if track.stored.visible != visible {
                        track.stored.visible = visible;
                        track.stored.updated_at_ms = js_sys::Date::now();
                        store::persist(track.stored.clone());
                    }
                }
                if !visible {
                    state.selected = None;
                }
                state.ribbons_dirty = true;
            }
            TrackAction::Frame(id) => {
                state.row_mode = None;
                self.frame_tracks(&[id]);
            }
            TrackAction::Menu(id) => {
                state.row_mode = match &state.row_mode {
                    Some((open, RowMode::Menu)) if *open == id => None,
                    _ => Some((id, RowMode::Menu)),
                };
            }
            TrackAction::StartRename(id) => state.row_mode = Some((id, RowMode::Rename)),
            TrackAction::Rename(id, name) => {
                let renaming =
                    matches!(&state.row_mode, Some((open, RowMode::Rename)) if *open == id);
                if !renaming {
                    return;
                }
                state.row_mode = None;
                let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
                let name: String = name.chars().take(200).collect();
                if let Some(track) = state.get_mut(&id) {
                    if !name.is_empty() && name != track.stored.name {
                        track.stored.name = name;
                        track.stored.updated_at_ms = js_sys::Date::now();
                        track.json_len = track.stored.to_json().len();
                        store::persist(track.stored.clone());
                    }
                }
            }
            TrackAction::AskDelete(id) => state.row_mode = Some((id, RowMode::ConfirmDelete)),
            TrackAction::AskDeleteInCard(_) => state.card_confirm = true,
            TrackAction::Delete(id) => {
                state.row_mode = None;
                state.card_confirm = false;
                state.tracks.retain(|t| t.stored.id != id);
                if state.selected.as_deref() == Some(id.as_str()) {
                    state.selected = None;
                }
                store::remove(id);
                state.ribbons_dirty = true;
            }
            TrackAction::CancelRow => {
                state.row_mode = None;
                state.card_confirm = false;
            }
            TrackAction::TogglePanel => {
                state.panel_open = !state.panel_open;
                state.row_mode = None;
            }
            TrackAction::ClosePanel => {
                state.panel_open = false;
                state.row_mode = None;
            }
            TrackAction::CloseCard => self.open_track(None),
            TrackAction::Escape => {
                if state.row_mode.is_some() || state.card_confirm {
                    state.row_mode = None;
                    state.card_confirm = false;
                } else {
                    self.open_track(None);
                }
            }
        }
    }

    fn build_ribbons(&self) -> Vec<RibbonVertex> {
        let state = &self.track_state;
        let mut out = Vec::new();
        let selected = state.selected.as_deref();
        // Other tracks fade to half when one is open (Designer).
        let fade = if selected.is_some() { 0.5 } else { 1.0 };
        let edge = |alpha: f32| hex_to_linear_rgba(EDGE_COLOR, alpha);
        for track in state
            .tracks
            .iter()
            .filter(|t| t.stored.visible && Some(t.stored.id.as_str()) != selected)
        {
            let color = hex_to_linear_rgba(&track.stored.color, fade);
            for part in &track.world {
                push_ribbon(&mut out, part, WIDTH_REST_PX + 2.0, edge(0.6 * fade));
                push_ribbon(&mut out, part, WIDTH_REST_PX, color);
            }
        }
        if let Some(track) = state.selected_track().filter(|t| t.stored.visible) {
            let color = &track.stored.color;
            for part in &track.world {
                push_ribbon(
                    &mut out,
                    part,
                    WIDTH_HALO_PX,
                    hex_to_linear_rgba(color, 0.25),
                );
                push_ribbon(&mut out, part, WIDTH_SELECTED_PX + 2.0, edge(0.6));
                push_ribbon(
                    &mut out,
                    part,
                    WIDTH_SELECTED_PX,
                    hex_to_linear_rgba(color, 1.0),
                );
            }
        }
        out
    }

    fn paint_track_ui(&self) {
        let state = &self.track_state;
        let rows: Vec<TrackRow> = state
            .tracks
            .iter()
            .map(|t| TrackRow {
                id: t.stored.id.clone(),
                name: t.stored.name.clone(),
                color: t.stored.color.clone(),
                visible: t.stored.visible,
                selected: state.selected.as_deref() == Some(t.stored.id.as_str()),
                distance_m: t.draped.stats.distance_m,
                ascent_m: t.draped.stats.ascent_m,
                clipped: t.stored.clipped,
                sync: t.stored.sync,
            })
            .collect();
        let bytes = state.tracks.iter().map(|t| t.json_len).sum();
        let active = state
            .row_mode
            .as_ref()
            .map(|(id, mode)| (id.as_str(), *mode));
        tracks::paint_panel(
            state.panel_open,
            rows.len(),
            &panel_markup(&rows, active, bytes),
        );
        match state.selected_track() {
            Some(track) => {
                let s = &track.stored;
                let view = TrackCardView {
                    id: &s.id,
                    name: &s.name,
                    file_name: &s.original_filename,
                    color: &s.color,
                    segments: s.segment_count,
                    points: s.point_count,
                    raw_points: s.raw_point_count,
                    stats: track.draped.stats,
                    clipped: s.clipped,
                    outside_m: s.outside_m,
                    sync: s.sync,
                    duration_s: s.duration_s,
                    has_gpx_elevation: s.has_gpx_elevation,
                    visible: s.visible,
                    confirm_delete: state.card_confirm,
                    profile: &track.draped.profile,
                };
                let d_max = ProfileScale::of(&track.draped.profile).d_max;
                tracks::paint_card(Some((&s.id, &track_card_markup(&view), d_max)));
            }
            None => tracks::paint_card(None),
        }
        tracks::set_tracks_json(self.tracks_json());
    }

    fn tracks_json(&self) -> String {
        let state = &self.track_state;
        let list: Vec<serde_json::Value> = state
            .tracks
            .iter()
            .map(|t| {
                let s = &t.stored;
                let stats = t.draped.stats;
                serde_json::json!({
                    "id": s.id,
                    "name": s.name,
                    "file": s.original_filename,
                    "color": s.color,
                    "visible": s.visible,
                    "selected": state.selected.as_deref() == Some(s.id.as_str()),
                    "sync": s.sync,
                    "clipped": s.clipped,
                    "outsideM": s.outside_m.round(),
                    "distanceM": stats.distance_m.round(),
                    "ascentM": stats.ascent_m.round(),
                    "descentM": stats.descent_m.round(),
                    "minEleM": stats.min_ele_m.round(),
                    "maxEleM": stats.max_ele_m.round(),
                    "points": s.point_count,
                    "rawPoints": s.raw_point_count,
                    "drapedPoints": t.draped.parts.iter().map(Vec::len).sum::<usize>(),
                })
            })
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    fn paint_profile_cursor(&self, d: Option<f64>) {
        let Some((track, d)) = self.track_state.selected_track().zip(d) else {
            tracks::paint_profile_cursor(None);
            return;
        };
        let profile = &track.draped.profile;
        let Some(sample) = profile_at(profile, d) else {
            tracks::paint_profile_cursor(None);
            return;
        };
        let scale = ProfileScale::of(profile);
        let label = cursor_label(sample.d, f64::from(sample.h), grade_at(profile, sample.d));
        tracks::paint_profile_cursor(Some((
            scale.x(sample.d),
            scale.y(f64::from(sample.h)),
            &label,
        )));
    }

    /// Start, end and profile-cursor markers of the open track, each frame.
    pub(super) fn place_track_markers(&mut self, view_proj: Mat4) {
        self.track_state.view_proj = view_proj;
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let Some(track) = self
            .track_state
            .selected_track()
            .filter(|t| t.stored.visible)
        else {
            for id in ["track-start", "track-end", "track-cursor"] {
                tracks::place_marker(id, None, "");
            }
            return;
        };
        let color = track.stored.color.clone();
        let first = track.world.first().and_then(|part| part.first()).copied();
        let last = track.world.last().and_then(|part| part.last()).copied();
        let looped = match (first, last) {
            (Some(a), Some(b)) => {
                f64::from((a[0] - b[0]).hypot(a[2] - b[2])) < LOOP_M
                    && track.world.iter().map(Vec::len).sum::<usize>() > 2
            }
            _ => false,
        };
        let eye = self.camera.position;
        let place = |point: Option<[f32; 3]>| -> Option<(f32, f32, bool)> {
            let p = point?;
            let (x, y) = project_css(view_proj, Vec3::from(p), css_w, css_h)?;
            if x < -20.0 || y < -20.0 || x > css_w + 20.0 || y > css_h + 20.0 {
                return None;
            }
            let hidden = occluded_by_ridge(
                [eye.x, eye.y, eye.z],
                f64::from(p[0]),
                f64::from(p[2]),
                p[1] + 2.0,
                |sx, sy| self.layout.sample_elevation(&self.heights, sx, sy),
            );
            Some((x, y, hidden))
        };
        let start = place(first);
        let end = if looped { None } else { place(last) };
        let cursor = tracks::profile_hover()
            .and_then(|d| profile_at(&track.draped.profile, d))
            .map(|s| [s.x as f32, s.h + RIBBON_LIFT_M, s.y as f32]);
        let cursor = place(cursor);
        tracks::set_marker_text("track-start", if looped { "D/A" } else { "D" });
        for (id, at) in [
            ("track-start", start),
            ("track-end", end),
            ("track-cursor", cursor),
        ] {
            tracks::place_marker(id, at.map(|(x, y, _)| (x, y)), &color);
            set_ghost(id, at.is_some_and(|(_, _, hidden)| hidden));
        }
    }

    /// Track under a click, CSS pixels. Hidden tracks are not clickable.
    pub(super) fn pick_track(&self, x: f32, y: f32) -> Option<String> {
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let view_proj = self.track_state.view_proj;
        let mut best: Option<(f32, &str)> = None;
        for track in self.track_state.tracks.iter().filter(|t| t.stored.visible) {
            for part in &track.world {
                let projected: Vec<Option<[f32; 2]>> = part
                    .iter()
                    .map(|p| {
                        project_css(view_proj, Vec3::from(*p), css_w, css_h).map(|(a, b)| [a, b])
                    })
                    .collect();
                if let Some((d, _)) = distance_to_projected(&projected, [x, y]) {
                    if d <= PICK_RADIUS_PX && best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, track.stored.id.as_str()));
                    }
                }
            }
        }
        best.map(|(_, id)| id.to_string())
    }

    /// Flies to frame the given tracks: pitch −35°, 15 % margin, from the
    /// side the camera is on.
    fn frame_tracks(&mut self, ids: &[String]) {
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        let (mut min_h, mut max_h) = (f64::INFINITY, f64::NEG_INFINITY);
        for track in ids.iter().filter_map(|id| self.track_state.get(id)) {
            for p in track.draped.parts.iter().flatten() {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
                min_h = min_h.min(f64::from(p.h));
                max_h = max_h.max(f64::from(p.h));
            }
        }
        if !min_x.is_finite() {
            return;
        }
        let pose = frame_box(
            min_x,
            max_x,
            min_y,
            max_y,
            min_h,
            max_h,
            (
                f64::from(self.camera.position.x),
                f64::from(self.camera.position.z),
            ),
            f64::from(self.camera.heading_deg),
            f64::from(FLIGHT_FOV_DEG),
            f64::from(self.gpu_aspect()),
        );
        let mut eye = Vec3::new(pose.eye[0] as f32, pose.eye[1] as f32, pose.eye[2] as f32);
        let floor = self.ground_at(eye.x, eye.z) + EYE_CLEARANCE_M;
        eye.y = eye.y.max(floor).min(MAX_FLIGHT_ALTITUDE_M);
        let to = Camera {
            position: eye,
            heading_deg: pose.heading_deg as f32,
            pitch_deg: pose.pitch_deg as f32,
            fov_y_deg: FLIGHT_FOV_DEG,
        };
        if self.mode == CameraMode::Ground {
            self.set_mode(CameraMode::Flight);
        }
        let distance = self.camera.position.distance(to.position);
        self.flight = Some(SummitFlight {
            from: self.camera,
            to,
            elapsed: 0.0,
            duration: (distance / 1_200.0).clamp(1.15, 3.4),
            kind: FlightKind::Summit,
        });
        set_fly_state("going");
    }
}

fn set_ghost(id: &str, ghost: bool) {
    if let Some(el) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id))
    {
        let has = el.class_list().contains("is-ghost");
        if has != ghost {
            let _ = el.class_list().toggle_with_force("is-ghost", ghost);
        }
    }
}

/// `crypto.randomUUID()`, or a v4 UUID from `Math.random` where it is missing
/// (plain-HTTP pages other than localhost).
fn new_uuid() -> String {
    let from_crypto = web_sys::window()
        .and_then(|window| js_sys::Reflect::get(&window, &"crypto".into()).ok())
        .and_then(|crypto| {
            let f = js_sys::Reflect::get(&crypto, &"randomUUID".into()).ok()?;
            let f: js_sys::Function = f.dyn_into().ok()?;
            f.call0(&crypto).ok()?.as_string()
        });
    if let Some(uuid) = from_crypto {
        return uuid;
    }
    let mut bytes = [0u8; 16];
    for byte in &mut bytes {
        *byte = (js_sys::Math::random() * 256.0) as u8;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Reads the stored tracks once the store is open.
pub(super) fn load_stored() {
    wasm_bindgen_futures::spawn_local(async {
        match store::load_all().await {
            Ok(list) => queue_loaded(list),
            Err(err) => web_sys::console::warn_1(&JsValue::from_str(&format!(
                "stored tracks unavailable: {err}"
            ))),
        }
    });
}
