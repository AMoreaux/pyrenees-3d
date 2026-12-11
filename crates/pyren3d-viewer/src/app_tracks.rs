//! Imported tracks inside the app (US-11): import, draping, ribbons, picking,
//! the Traces panel and the track card state, framing, and storage writes.
//!
//! Child module of `app`, so it reads the camera and the heightmap directly.
//! The geometry and statistics are `pyren3d_terrain::track`.

use std::cell::RefCell;

use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    cursor_label, distance_to_projected, drape_track_with_levels, frame_box, grade_at,
    ground_height_and_level, hex_to_linear_rgba, import_summary, name_from_file, occluded_by_ridge,
    panel_markup, prepare_track, profile_at, push_ribbon, track_card_markup, DrapedTrack, GpxError,
    ProfileScale, RedrapeLine, RibbonVertex, RowMode, StoredTrack, SyncStatus, TrackCardView,
    TrackRow, TrackStats, PICK_RADIUS_PX, RIBBON_LIFT_M, TRACK_PALETTE,
};
use wasm_bindgen::JsValue;

use super::{
    set_fly_state, App, Camera, FlightKind, SummitFlight, EYE_CLEARANCE_M, FLIGHT_FOV_DEG,
    MAX_FLIGHT_ALTITUDE_M,
};
use crate::project::project_css;
use crate::sync::{self, TrackEvent};
use crate::tracks::{self, PendingImport, TrackAction};
use crate::{account, store};

/// Ribbon widths in CSS pixels. At rest 3 px with a 1 px dark edge. The open
/// track (PO request after US-11) is 6 px, with a white outline, a dark edge,
/// a brighter tint of its own colour and a 16 px halo at 35 % that pulses in
/// the shader (`vs_track` treats a width of 14 px or more as the halo).
const WIDTH_REST_PX: f32 = 3.0;
const WIDTH_SELECTED_PX: f32 = 6.0;
const WIDTH_HALO_PX: f32 = 16.0;
const WIDTH_OUTLINE_PX: f32 = WIDTH_SELECTED_PX + 3.0;
const WIDTH_EDGE_PX: f32 = WIDTH_OUTLINE_PX + 2.0;
/// Opacity of the other tracks while one is open.
const OTHERS_FADE: f32 = 0.3;
/// Share of white mixed into the open track's colour.
const SELECTED_TINT: f32 = 0.18;
const OUTLINE_COLOR: &str = "#F3F5F7";
const EDGE_COLOR: &str = "#0B1018";
/// Start and end closer than this read as a loop: one « D/A » marker.
const LOOP_M: f64 = 50.0;

pub(super) struct LoadedTrack {
    pub stored: StoredTrack,
    pub draped: DrapedTrack,
    /// Draped parts in the viewer frame, lifted by `RIBBON_LIFT_M`.
    pub world: Vec<Vec<[f32; 3]>>,
    /// Per part, its heights and spans for the re-drape on fine tiles
    /// (US-23). A re-drape moves `draped.parts` heights and `world`; the
    /// statistics and the profile stay those of the drape at import or load
    /// (see `app_redrape`).
    pub lines: Vec<RedrapeLine>,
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
    /// Trail replay (US-22): the active track and the runner's distance;
    /// the part ahead is drawn at 50 %.
    pub trail_split: Option<(String, f64)>,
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
            trail_split: None,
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
        self.apply_track_events();
        if account::take_dirty() {
            self.track_state.ui_dirty = true;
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

    fn drape(&self, stored: StoredTrack) -> LoadedTrack {
        let parts = stored.local_parts(&self.layout.projection);
        let (draped, levels) = drape_track_with_levels(
            &parts,
            |x, y| ground_height_and_level(&self.layout, &self.heights, x, y),
            self.elevation_min,
        );
        let lines = draped
            .parts
            .iter()
            .zip(&levels)
            .map(|(part, levels)| RedrapeLine::new(part, levels))
            .collect();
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
            lines,
            json_len,
        }
    }

    /// Parses one file and adds its tracks. Returns the new ids.
    fn import(&mut self, import: PendingImport) -> Vec<String> {
        let PendingImport { file_name, text } = import;
        // US-32: the ghost markers (M1–M4) per track, read from the text.
        let (file, marks) = match pyren3d_terrain::parse_gpx_with_marks(&text) {
            Ok(file) => file,
            Err(err) => {
                tracks::toast_gpx_error(&file_name, &err);
                return Vec::new();
            }
        };
        let fingerprint = pyren3d_terrain::fantome::tracks::fingerprint(&text);
        let mut duplicates: Vec<String> = Vec::new();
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
            let mut stored = StoredTrack::from_geometry(
                tracks::new_uuid(),
                name,
                file_name.clone(),
                self.track_state.next_color(),
                js_sys::Date::now(),
                &self.layout.projection,
                &geometry,
                TrackStats::default(),
            );
            // Signed in and online: uploaded right after it is cached.
            stored.sync = account::status_for_new_import();
            // US-32: a ghost stays local (IndexedDB, « Local »): never in
            // `tracks`, never offered to the sync (6.6).
            stored.ghost = marks.get(index).is_some_and(|m| m.any());
            if stored.ghost {
                stored.sync = pyren3d_terrain::SyncStatus::Local;
            }
            stored.fingerprint = Some(format!("{fingerprint}:{index}"));
            // Statistics come from the draped heights.
            let mut track = self.drape(stored);
            track.stored.stats = track.draped.stats;
            // US-32: the same file again is refused; a probable duplicate
            // (start within 2 min, distance within 5 %) only within a class.
            let existing: Vec<pyren3d_terrain::StoredTrack> = self
                .track_state
                .tracks
                .iter()
                .map(|t| t.stored.clone())
                .collect();
            match pyren3d_terrain::fantome::tracks::duplicate_of(&track.stored, &existing) {
                Some(pyren3d_terrain::fantome::tracks::Duplicate::SameFile(_)) => {
                    duplicates.push(pyren3d_terrain::fantome::tracks::SAME_FILE.to_string());
                    continue;
                }
                Some(pyren3d_terrain::fantome::tracks::Duplicate::Probable(name)) => {
                    duplicates.push(format!("Doublon probable de « {name} »."));
                }
                None => {}
            }
            track.json_len = track.stored.to_json().len();
            distance += track.draped.stats.distance_m;
            clipped |= geometry.clipped;
            store::persist(track.stored.clone());
            added.push(track.stored.id.clone());
            self.track_state.tracks.push(track);
        }
        if added.is_empty() {
            if duplicates
                .iter()
                .any(|d| d == pyren3d_terrain::fantome::tracks::SAME_FILE)
            {
                tracks::toast_error(
                    &file_name,
                    pyren3d_terrain::fantome::tracks::SAME_FILE,
                    None,
                );
            } else {
                tracks::toast_gpx_error(&file_name, &GpxError::OutsideArea);
            }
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
        notes.extend(
            duplicates
                .into_iter()
                .filter(|d| d != pyren3d_terrain::fantome::tracks::SAME_FILE),
        );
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
        // The Trail keeps its camera on the runner (US-22).
        if self.mode != pyren3d_terrain::CameraMode::Trail {
            self.frame_tracks(added);
        }
        self.track_state.dirty();
    }

    pub(super) fn open_track(&mut self, id: Option<String>) {
        if id.is_some() {
            // One panel per edge: the track card replaces the summit card.
            crate::overlay::request_select(None);
            self.open_photo(None);
            self.open_trail(None);
            self.open_refuge(None);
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

    /// Changes made by the sync (pull, upload results, sign-out).
    fn apply_track_events(&mut self) {
        for event in sync::take_track_events() {
            match event {
                TrackEvent::Upsert(stored) => {
                    self.track_state.tracks.retain(|t| t.stored.id != stored.id);
                    let track = self.drape(stored);
                    self.track_state.tracks.push(track);
                    self.sort_tracks();
                }
                TrackEvent::Status {
                    id,
                    sync,
                    snapshot_ms,
                    server_ms,
                } => {
                    if let Some(track) = self.track_state.get_mut(&id) {
                        // Edited since the upload started: that edit has its own.
                        let current = snapshot_ms
                            .is_none_or(|ms| (track.stored.updated_at_ms - ms).abs() < 0.5);
                        if current {
                            track.stored.sync = sync;
                            if let Some(ms) = server_ms {
                                track.stored.updated_at_ms = ms;
                            }
                        }
                    }
                }
                TrackEvent::Remove(id) => {
                    let state = &mut self.track_state;
                    state.tracks.retain(|t| t.stored.id != id);
                    if state.selected.as_deref() == Some(id.as_str()) {
                        state.selected = None;
                    }
                    if state.row_mode.as_ref().is_some_and(|(open, _)| *open == id) {
                        state.row_mode = None;
                    }
                }
            }
            self.track_state.dirty();
        }
    }

    pub(super) fn track_is_open(&self) -> bool {
        self.track_state.selected.is_some()
    }

    fn apply_track_action(&mut self, action: TrackAction) {
        // US-32: hiding the track the run follows asks first.
        let hides_followed = self
            .sortie_followed_track()
            .is_some_and(|id| match &action {
                TrackAction::ToggleVisible(t) => *t == id,
                TrackAction::HideAll => true,
                _ => false,
            });
        if hides_followed && self.sortie_guard(super::app_sortie::Deferred::Track(action.clone())) {
            return;
        }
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
                    if !account::can_modify(track.stored.sync) {
                        account::toast_needs_account(&track.stored.name, false);
                        return;
                    }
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
                let mut refused = false;
                for track in &mut state.tracks {
                    if !account::can_modify(track.stored.sync) {
                        refused |= track.stored.visible != visible;
                        continue;
                    }
                    if track.stored.visible != visible {
                        track.stored.visible = visible;
                        track.stored.updated_at_ms = js_sys::Date::now();
                        store::persist(track.stored.clone());
                    }
                }
                if refused {
                    account::toast_needs_account("Traces", false);
                }
                if !visible {
                    state.selected = state.selected.take().filter(|id| {
                        state
                            .tracks
                            .iter()
                            .any(|t| t.stored.id == *id && t.stored.visible)
                    });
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
                        if !account::can_modify(track.stored.sync) {
                            account::toast_needs_account(&track.stored.name, false);
                            return;
                        }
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
                let Some(sync) = state.get(&id).map(|t| t.stored.sync) else {
                    return;
                };
                if !account::can_modify(sync) || !account::can_delete(sync) {
                    let name = state
                        .get(&id)
                        .map(|t| t.stored.name.clone())
                        .unwrap_or_default();
                    account::toast_needs_account(&name, true);
                    return;
                }
                state.tracks.retain(|t| t.stored.id != id);
                if state.selected.as_deref() == Some(id.as_str()) {
                    state.selected = None;
                }
                store::remove(id, sync);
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
        // Other tracks fade back when one is open.
        let fade = if selected.is_some() { OTHERS_FADE } else { 1.0 };
        let edge = |alpha: f32| hex_to_linear_rgba(EDGE_COLOR, alpha);
        for track in state
            .tracks
            .iter()
            .filter(|t| t.stored.visible && Some(t.stored.id.as_str()) != selected)
        {
            for (part, alpha) in self.trail_pieces(track) {
                let fade = fade * alpha;
                let color = hex_to_linear_rgba(&track.stored.color, fade);
                push_ribbon(&mut out, &part, WIDTH_REST_PX + 2.0, edge(0.6 * fade));
                push_ribbon(&mut out, &part, WIDTH_REST_PX, color);
            }
        }
        if let Some(track) = state.selected_track().filter(|t| t.stored.visible) {
            let color = &track.stored.color;
            for (part, alpha) in self.trail_pieces(track) {
                let part = &part;
                push_ribbon(
                    &mut out,
                    part,
                    WIDTH_HALO_PX,
                    hex_to_linear_rgba(color, 0.35 * alpha),
                );
                push_ribbon(&mut out, part, WIDTH_EDGE_PX, edge(0.7 * alpha));
                push_ribbon(
                    &mut out,
                    part,
                    WIDTH_OUTLINE_PX,
                    hex_to_linear_rgba(OUTLINE_COLOR, 0.95 * alpha),
                );
                let mut tinted = hex_to_linear_rgba(color, alpha);
                for channel in &mut tinted[..3] {
                    *channel += (1.0 - *channel) * SELECTED_TINT;
                }
                push_ribbon(&mut out, part, WIDTH_SELECTED_PX, tinted);
            }
        }
        out
    }

    /// Parts of a track with their opacity: whole at 1, except the Trail's
    /// active track, cut at the runner, the part ahead at 50 % (US-22).
    fn trail_pieces(&self, track: &LoadedTrack) -> Vec<(Vec<[f32; 3]>, f32)> {
        let split = self
            .track_state
            .trail_split
            .as_ref()
            .filter(|(id, _)| *id == track.stored.id)
            .map(|(_, d)| *d);
        let Some(d) = split else {
            return track.world.iter().map(|p| (p.clone(), 1.0)).collect();
        };
        let mut out = Vec::new();
        for (part, draped) in track.world.iter().zip(&track.draped.parts) {
            let k = draped.partition_point(|p| p.d <= d);
            if k == 0 {
                out.push((part.clone(), 0.5));
            } else if k >= part.len() {
                out.push((part.clone(), 1.0));
            } else {
                let (a, b) = (draped[k - 1], draped[k]);
                let u = if b.d > a.d {
                    ((d - a.d) / (b.d - a.d)) as f32
                } else {
                    0.0
                };
                let (pa, pb) = (part[k - 1], part[k]);
                let mid = [
                    pa[0] + (pb[0] - pa[0]) * u,
                    pa[1] + (pb[1] - pa[1]) * u,
                    pa[2] + (pb[2] - pa[2]) * u,
                ];
                let mut played = part[..k].to_vec();
                played.push(mid);
                let mut ahead = vec![mid];
                ahead.extend_from_slice(&part[k..]);
                out.push((played, 1.0));
                out.push((ahead, 0.5));
            }
        }
        out
    }

    fn paint_track_ui(&self) {
        let state = &self.track_state;
        let rows: Vec<TrackRow> = state
            .tracks
            .iter()
            .enumerate()
            .map(|(index, t)| TrackRow {
                id: t.stored.id.clone(),
                name: t.stored.name.clone(),
                color: t.stored.color.clone(),
                visible: t.stored.visible,
                selected: state.selected.as_deref() == Some(t.stored.id.as_str()),
                distance_m: t.draped.stats.distance_m,
                ascent_m: t.draped.stats.ascent_m,
                clipped: t.stored.clipped,
                sync: account::display_sync(t.stored.sync, index),
            })
            .collect();
        let count = |status: SyncStatus| {
            state
                .tracks
                .iter()
                .filter(|t| t.stored.sync == status)
                .count()
                + self
                    .photo_state
                    .photos
                    .iter()
                    .filter(|p| p.stored.sync == status)
                    .count()
        };
        let local_tracks = state
            .tracks
            .iter()
            .filter(|t| t.stored.sync == SyncStatus::Local)
            .count();
        let local_photos = count(SyncStatus::Local) - local_tracks;
        // US-32: ghosts are never offered to the sync (6.6).
        let local_tracks = local_tracks
            - state
                .tracks
                .iter()
                .filter(|t| t.stored.ghost && t.stored.sync == SyncStatus::Local)
                .count();
        let account = account::panel(local_photos, local_tracks, count(SyncStatus::SyncError));
        let bytes = state.tracks.iter().map(|t| t.json_len).sum();
        let active = state
            .row_mode
            .as_ref()
            .map(|(id, mode)| (id.as_str(), *mode));
        let tabs = self.panel_tabs();
        let html = match tabs.active {
            pyren3d_terrain::PanelTab::Tracks => {
                // US-32: « Fantôme » after the name of a re-imported ghost.
                let ghosts: Vec<(String, String)> = state
                    .tracks
                    .iter()
                    .filter(|t| t.stored.ghost)
                    .map(|t| {
                        (
                            t.stored.id.clone(),
                            pyren3d_terrain::fantome::tracks::tooltip(
                                &t.stored.name,
                                t.draped.stats.distance_m,
                                t.draped.stats.ascent_m,
                            ),
                        )
                    })
                    .collect();
                pyren3d_terrain::fantome::tracks::mark_rows(
                    &panel_markup(&tabs, &rows, active, bytes, &account),
                    &ghosts,
                )
            }
            pyren3d_terrain::PanelTab::Photos => self.photos_panel_html(&tabs, &account),
        };
        tracks::paint_panel(state.panel_open, &html);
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
                    sync: account::display_sync(s.sync, 0),
                    duration_s: s.duration_s,
                    has_gpx_elevation: s.has_gpx_elevation,
                    visible: s.visible,
                    confirm_delete: state.card_confirm,
                    profile: &track.draped.profile,
                };
                let d_max = ProfileScale::of(&track.draped.profile).d_max;
                let mut card = track_card_markup(&view);
                if s.ghost {
                    // US-32: the badge replaces the altitude-source pill,
                    // « Durée simulée ».
                    card = pyren3d_terrain::fantome::tracks::mark_card(
                        &card,
                        &pyren3d_terrain::fantome::tracks::tooltip(
                            &s.name,
                            track.draped.stats.distance_m,
                            track.draped.stats.ascent_m,
                        ),
                    );
                }
                tracks::paint_card(Some((&s.id, &card, d_max)));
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

    pub(super) fn paint_profile_cursor(&self, d: Option<f64>) {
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
        self.leave_ground();
        self.map.compass_stop();
        let distance = self.camera.position.distance(to.position);
        self.flight = Some(SummitFlight {
            from: self.camera,
            to,
            clock: pyren3d_terrain::GotoFlight::new(f64::from(
                (distance / 1_200.0).clamp(1.15, 3.4),
            )),
            kind: FlightKind::Summit,
            focus: None,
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
