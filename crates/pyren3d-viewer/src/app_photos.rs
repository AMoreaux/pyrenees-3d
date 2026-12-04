//! Personal photos inside the app (US-10): import results, pins draped on the
//! terrain, the photo card, the Photos tab, the placement mode, and the
//! thumbnails of the summit card.
//!
//! Child module of `app`, so it reads the camera and the heightmap directly.
//! The pure parts (EXIF, placement ray, markup, clustering) are in
//! `pyren3d_terrain`.
//!
//! **Placement API.** `App::place_poi(id, kind)` puts the app in placement
//! mode for one item; a click on the terrain ends it through
//! `App::apply_placement`. US-14 (Google Photos) calls the same entry point
//! with `PoiKind::GooglePhoto` and adds its record to the `match` there.

use std::collections::HashMap;

use glam::{Mat4, Vec3};
use pyren3d_terrain::{
    cluster_pins, ground_height, initial_placement, nearest_summit, occluded_by_ridge,
    photo_card_markup, photo_meta, photos_near, photos_panel_markup, place_from_ray, preview_lines,
    screen_ray, summit_photos_markup, AccountPanel, InitialPlacement, NearSummit, PanelTab,
    PanelTabs, PhotoCardView, PhotoRow, PinInput, PlaceError, PlacedPoint, PlacementRequest,
    PlacementSource, PoiKind, RowMode, StoredPhoto, BANNER_HINT, CLUSTER_RADIUS_PX, NEAR_SUMMIT_M,
    PIN_LIFT_M,
};

use super::{set_fly_state, viewpoint_for, App, FlightKind, SummitFlight};
use crate::photos::{self, PhotoAction, PinPaint, ReadyPhoto};
use crate::project::project_css;
use crate::sync::{self, PhotoEvent};
use crate::{account, overlay, photo_store, tracks};

/// Occlusion tests per frame (each marches the ray to the pin).
const OCCLUSION_BUDGET: usize = 40;

pub(super) struct LoadedPhoto {
    pub stored: StoredPhoto,
    /// Pin position in the viewer frame, ground + 2 m.
    pub world: Option<[f32; 3]>,
    pub occluded: bool,
    /// Camera position the `occluded` flag was computed for.
    pub occlusion_eye: Vec3,
}

pub(super) struct PhotoState {
    pub photos: Vec<LoadedPhoto>,
    pub thumbs: HashMap<String, String>,
    pub tab: PanelTab,
    pub selected: Option<String>,
    pub row_mode: Option<(String, RowMode)>,
    pub card_confirm: bool,
    pub placing: Option<PlacementRequest>,
    /// Object URL of the original of the open photo.
    pub original: Option<(String, String)>,
    pub dirty: bool,
    pub summit_sig: Option<String>,
    pub pin_nodes: HashMap<String, web_sys::Element>,
    pub inv_view_proj: Mat4,
}

impl PhotoState {
    pub fn new() -> Self {
        Self {
            photos: Vec::new(),
            thumbs: HashMap::new(),
            tab: PanelTab::Tracks,
            selected: None,
            row_mode: None,
            card_confirm: false,
            placing: None,
            original: None,
            dirty: true,
            summit_sig: None,
            pin_nodes: HashMap::new(),
            inv_view_proj: Mat4::IDENTITY,
        }
    }

    fn get(&self, id: &str) -> Option<&LoadedPhoto> {
        self.photos.iter().find(|p| p.stored.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut LoadedPhoto> {
        self.photos.iter_mut().find(|p| p.stored.id == id)
    }

    /// Placed photos in browsing order: by date taken, then name.
    fn browse_order(&self) -> Vec<&LoadedPhoto> {
        let mut list: Vec<&LoadedPhoto> = self
            .photos
            .iter()
            .filter(|p| p.stored.is_placed())
            .collect();
        list.sort_by(|a, b| {
            a.stored
                .taken_at
                .cmp(&b.stored.taken_at)
                .then_with(|| a.stored.file_name.cmp(&b.stored.file_name))
                .then_with(|| a.stored.id.cmp(&b.stored.id))
        });
        list
    }

    pub fn card_open(&self) -> bool {
        self.selected.is_some()
    }
}

impl App {
    /// Once per frame, before the tracks.
    pub(super) fn photos_frame(&mut self, inv_view_proj: Mat4) {
        self.photo_state.inv_view_proj = inv_view_proj;
        self.apply_photo_events();
        if let Some(list) = photos::take_loaded() {
            for stored in list {
                if self.photo_state.get(&stored.id).is_none() {
                    let photo = self.load_photo(stored);
                    self.photo_state.photos.push(photo);
                }
            }
            self.photo_state.dirty = true;
        }
        for (id, url) in photos::take_thumbs() {
            self.photo_state.thumbs.insert(id, url);
            self.photo_state.dirty = true;
        }
        let ready = photos::take_ready();
        if !ready.is_empty() {
            self.import_ready(ready);
        }
        for (id, url) in photos::take_originals() {
            if self.photo_state.selected.as_deref() == Some(id.as_str()) {
                if let Some((_, old)) = self.photo_state.original.take() {
                    photos::revoke_url(&old);
                }
                if let Some(url) = url {
                    self.photo_state.original = Some((id, url));
                }
                self.photo_state.dirty = true;
            } else if let Some(url) = url {
                photos::revoke_url(&url);
            }
        }
        for action in photos::take_actions() {
            self.apply_photo_action(action);
        }
        photos::set_flags(
            self.photo_state.placing.is_some(),
            self.photo_state.card_open(),
            self.photo_state.photos.len(),
        );
        if self.photo_state.dirty {
            self.photo_state.dirty = false;
            self.track_state.ui_dirty = true;
            self.paint_photo_card();
            photos::set_photos_json(self.photos_json());
        }
        self.paint_placement();
        self.paint_summit_photos();
    }

    fn near_osm(&self, lon: f64, lat: f64) -> Option<u64> {
        nearest_summit(
            lon,
            lat,
            &self.peaks,
            &self.layout.projection,
            NEAR_SUMMIT_M,
        )
        .map(|(index, _)| self.peaks[index].id)
    }

    fn pin_world(&self, lon: f64, lat: f64) -> [f32; 3] {
        let (x, y) = self.layout.projection.to_local(lon, lat);
        let ground = ground_height(&self.layout, &self.heights, x, y).unwrap_or(self.elevation_min);
        [x as f32, ground + PIN_LIFT_M, y as f32]
    }

    fn load_photo(&self, stored: StoredPhoto) -> LoadedPhoto {
        let world = stored
            .lon
            .zip(stored.lat)
            .map(|(lon, lat)| self.pin_world(lon, lat));
        LoadedPhoto {
            stored,
            world,
            occluded: false,
            occlusion_eye: Vec3::splat(f32::MAX),
        }
    }

    /// Changes made by the sync (pull, upload results, sign-out).
    fn apply_photo_events(&mut self) {
        for event in sync::take_photo_events() {
            match event {
                PhotoEvent::Upsert(stored) => {
                    self.photo_state.photos.retain(|p| p.stored.id != stored.id);
                    let photo = self.load_photo(stored);
                    self.photo_state.photos.push(photo);
                }
                PhotoEvent::Status {
                    id,
                    sync,
                    snapshot_ms,
                    server_ms,
                } => {
                    if let Some(photo) = self.photo_state.get_mut(&id) {
                        let current = snapshot_ms
                            .is_none_or(|ms| (photo.stored.updated_at_ms - ms).abs() < 0.5);
                        if current {
                            photo.stored.sync = sync;
                            if let Some(ms) = server_ms {
                                photo.stored.updated_at_ms = ms;
                            }
                        }
                    }
                }
                PhotoEvent::Remove(id) => self.drop_photo(&id),
            }
            self.photo_state.dirty = true;
            self.photo_state.summit_sig = None;
        }
    }

    /// Photos that passed the checks: place them, store them, tell the user.
    fn import_ready(&mut self, ready: Vec<ReadyPhoto>) {
        let mut fly_to: Option<String> = None;
        let mut any_unplaced = false;
        for item in ready {
            photos::release_slot();
            let ReadyPhoto {
                mut stored,
                exif,
                blobs,
                batch,
            } = item;
            let now = js_sys::Date::now();
            // Signed in and online: uploaded right after it is cached.
            stored.sync = account::status_for_new_import();
            let note = match initial_placement(&exif, &self.layout.projection, &self.bounds) {
                InitialPlacement::Placed { lon, lat, alt_m } => {
                    let near = self.near_osm(lon, lat);
                    stored.set_position(lon, lat, alt_m, PlacementSource::Exif, near, now);
                    None
                }
                InitialPlacement::OutsideBox { .. } => Some(
                    "GPS hors de la zone Maladeta : photo non placée. Utilisez « Placer » pour la poser sur le relief.",
                ),
                InitialPlacement::NoGps => Some(
                    "Pas de GPS dans la photo : non placée. Utilisez « Placer » pour la poser sur le relief.",
                ),
            };
            if let Some(url) = photos::object_url(&blobs.thumb) {
                self.photo_state.thumbs.insert(stored.id.clone(), url);
            }
            photo_store::persist(stored.clone(), Some(blobs));
            let placed = stored.is_placed();
            match note {
                None => {
                    tracks::toast_ok(&stored.file_name, "placée sur le relief (GPS EXIF)", None)
                }
                Some(note) => {
                    tracks::toast_ok(&stored.file_name, "importée, non placée", Some(note))
                }
            }
            let id = stored.id.clone();
            let photo = self.load_photo(stored);
            self.photo_state.photos.push(photo);
            if placed && batch == 1 {
                fly_to = Some(id);
            }
            any_unplaced |= !placed;
        }
        if any_unplaced {
            self.photo_state.tab = PanelTab::Photos;
            self.track_state.panel_open = true;
        }
        if let Some(id) = fly_to {
            self.open_photo(Some(id.clone()));
            if let Some(world) = self.photo_state.get(&id).and_then(|p| p.world) {
                self.fly_to_world(Vec3::from(world));
            }
        }
        self.photo_state.dirty = true;
    }

    fn fly_to_world(&mut self, point: Vec3) {
        let to = viewpoint_for(point);
        let distance = self.camera.position.distance(to.position);
        self.leave_ground();
        self.map.compass_stop();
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

    /// Opens a photo in the right-hand card, or closes it. One card per edge:
    /// the summit and track cards close.
    pub(super) fn open_photo(&mut self, id: Option<String>) {
        if self.photo_state.selected == id {
            return;
        }
        if let Some((_, url)) = self.photo_state.original.take() {
            photos::revoke_url(&url);
        }
        self.photo_state.card_confirm = false;
        if let Some(id) = &id {
            overlay::request_select(None);
            self.open_track(None);
            self.open_trail(None);
            self.open_refuge(None);
            photos::load_original(id.clone());
        }
        self.photo_state.selected = id;
        self.photo_state.dirty = true;
    }

    fn apply_photo_action(&mut self, action: PhotoAction) {
        self.photo_state.dirty = true;
        match action {
            PhotoAction::Open(id) | PhotoAction::Select(id) => {
                if self.photo_state.get(&id).is_some() {
                    self.photo_state.row_mode = None;
                    self.open_photo(Some(id));
                }
            }
            PhotoAction::Close => self.open_photo(None),
            PhotoAction::Prev | PhotoAction::Next => {
                let step: isize = if action == PhotoAction::Next { 1 } else { -1 };
                let target = {
                    let order = self.photo_state.browse_order();
                    let current = self
                        .photo_state
                        .selected
                        .as_deref()
                        .and_then(|id| order.iter().position(|p| p.stored.id == id));
                    current.and_then(|i| {
                        let n = order.len() as isize;
                        (n > 1).then(|| {
                            order[(i as isize + step).rem_euclid(n) as usize]
                                .stored
                                .id
                                .clone()
                        })
                    })
                };
                if let Some(id) = target {
                    self.open_photo(Some(id));
                }
            }
            PhotoAction::Tab(tab) => {
                self.photo_state.tab = tab;
                self.photo_state.row_mode = None;
                self.track_state.row_mode = None;
            }
            PhotoAction::Menu(id) => {
                self.photo_state.row_mode = match &self.photo_state.row_mode {
                    Some((open, RowMode::Menu)) if *open == id => None,
                    _ => Some((id, RowMode::Menu)),
                };
            }
            PhotoAction::AskDelete(id) => {
                self.photo_state.row_mode = Some((id, RowMode::ConfirmDelete))
            }
            PhotoAction::AskDeleteInCard => self.photo_state.card_confirm = true,
            PhotoAction::Delete(id) => self.delete_photo(&id),
            PhotoAction::CancelRow => {
                self.photo_state.row_mode = None;
                self.photo_state.card_confirm = false;
            }
            PhotoAction::Place(id) => self.place_poi(id, PoiKind::Photo),
            PhotoAction::CancelPlacement => self.photo_state.placing = None,
            PhotoAction::OpenSummit(id) => {
                self.open_photo(None);
                overlay::request_select(Some(id));
            }
            PhotoAction::Escape => {
                if self.photo_state.placing.is_some() {
                    self.photo_state.placing = None;
                } else if self.photo_state.row_mode.is_some() || self.photo_state.card_confirm {
                    self.photo_state.row_mode = None;
                    self.photo_state.card_confirm = false;
                } else {
                    self.open_photo(None);
                }
            }
        }
    }

    fn delete_photo(&mut self, id: &str) {
        self.photo_state.row_mode = None;
        self.photo_state.card_confirm = false;
        let Some(stored) = self.photo_state.get(id).map(|p| p.stored.clone()) else {
            return;
        };
        if !account::can_modify_photo(&stored) || !account::can_delete_photo(&stored) {
            account::toast_needs_account(&stored.file_name, true);
            return;
        }
        self.drop_photo(id);
        photo_store::remove(stored);
    }

    /// Takes a photo out of the page (card, placement, pin, thumbnail)
    /// without touching storage.
    fn drop_photo(&mut self, id: &str) {
        if self.photo_state.selected.as_deref() == Some(id) {
            self.open_photo(None);
        }
        if self
            .photo_state
            .placing
            .as_ref()
            .is_some_and(|r| r.id == id)
        {
            self.photo_state.placing = None;
        }
        self.photo_state.photos.retain(|p| p.stored.id != id);
        if let Some(url) = self.photo_state.thumbs.remove(id) {
            photos::revoke_url(&url);
        }
        self.photo_state.summit_sig = None;
    }

    // -- placement ---------------------------------------------------------

    /// Enters the placement mode for one item. Reused by US-14 for Google
    /// Photos items (`PoiKind::GooglePhoto`). Escape or « Annuler » leaves it;
    /// a click on the terrain inside the box ends it with the new position.
    pub(super) fn place_poi(&mut self, id: String, kind: PoiKind) {
        if self.photo_state.get(&id).is_none() {
            return;
        }
        overlay::release_pointer_lock();
        self.dragging = false;
        self.photo_state.row_mode = None;
        self.photo_state.card_confirm = false;
        self.photo_state.placing = Some(PlacementRequest { id, kind });
        self.photo_state.dirty = true;
    }

    pub(super) fn is_placing(&self) -> bool {
        self.photo_state.placing.is_some()
    }

    fn pointer_hit(&self, x: f32, y: f32) -> Result<PlacedPoint, PlaceError> {
        let css_w = f64::from(self.canvas.client_width().max(1));
        let css_h = f64::from(self.canvas.client_height().max(1));
        let eye = self.camera.position;
        let (origin, dir) = screen_ray(
            &self.photo_state.inv_view_proj.to_cols_array_2d(),
            [f64::from(eye.x), f64::from(eye.y), f64::from(eye.z)],
            f64::from(x),
            f64::from(y),
            css_w,
            css_h,
        )
        .ok_or(PlaceError::NoTerrain)?;
        place_from_ray(
            &self.layout.projection,
            &self.bounds,
            origin,
            dir,
            |sx, sy| ground_height(&self.layout, &self.heights, sx, sy),
        )
    }

    /// A click (not a drag) on the canvas while placing.
    pub(super) fn placement_click(&mut self, x: f32, y: f32) {
        let Some(request) = self.photo_state.placing.clone() else {
            return;
        };
        match self.pointer_hit(x, y) {
            Ok(point) => self.apply_placement(request, point),
            Err(err) => tracks::toast_error("Placement", "refusé", Some(err.message())),
        }
    }

    fn apply_placement(&mut self, request: PlacementRequest, point: PlacedPoint) {
        let near = self.near_osm(point.lon, point.lat);
        let world = self.pin_world(point.lon, point.lat);
        let now = js_sys::Date::now();
        // US-14: add the `PoiKind::GooglePhoto` record here.
        let (PoiKind::Photo | PoiKind::GooglePhoto) = request.kind;
        let Some(photo) = self.photo_state.get_mut(&request.id) else {
            self.photo_state.placing = None;
            return;
        };
        if !account::can_modify_photo(&photo.stored) {
            let name = photo.stored.file_name.clone();
            self.photo_state.placing = None;
            account::toast_needs_account(&name, false);
            return;
        }
        photo.stored.set_position(
            point.lon,
            point.lat,
            Some(f64::from(point.ground_m)),
            PlacementSource::Manual,
            near,
            now,
        );
        photo.world = Some(world);
        photo.occlusion_eye = Vec3::splat(f32::MAX);
        let stored = photo.stored.clone();
        photo_store::persist(stored.clone(), None);
        tracks::toast_ok(
            &stored.file_name,
            "placée à la main",
            Some(&format!(
                "{} · MNT Copernicus",
                pyren3d_terrain::format_metres(f64::from(point.ground_m).round())
            )),
        );
        self.photo_state.placing = None;
        self.photo_state.summit_sig = None;
        self.open_photo(Some(request.id));
        self.photo_state.dirty = true;
    }

    /// Banner and ghost pin of the placement mode.
    fn paint_placement(&mut self) {
        let Some(request) = &self.photo_state.placing else {
            photos::paint_banner(None);
            photos::paint_ghost(None);
            return;
        };
        photos::paint_banner(Some((request.kind.banner(), BANNER_HINT)));
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let ghost = photos::pointer().and_then(|(x, y)| {
            let point = self.pointer_hit(x, y).ok()?;
            let world = self.pin_world(point.lon, point.lat);
            let at = project_css(self.view_proj_cached(), Vec3::from(world), css_w, css_h)?;
            let (alt, coords) = preview_lines(&point);
            Some((at, alt, coords))
        });
        match &ghost {
            Some((at, alt, coords)) => photos::paint_ghost(Some((*at, alt, coords))),
            None => photos::paint_ghost(None),
        }
    }

    fn view_proj_cached(&self) -> Mat4 {
        self.track_state.view_proj
    }

    // -- pins --------------------------------------------------------------

    /// Pins of the placed photos, each frame: projected, hidden behind
    /// ridges like the summit labels, merged within 24 px.
    pub(super) fn place_photo_pins(&mut self, view_proj: Mat4) {
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let eye = self.camera.position;
        let mut budget = OCCLUSION_BUDGET;
        let mut visible: Vec<(f32, PinInput)> = Vec::new();
        for index in 0..self.photo_state.photos.len() {
            let Some(world) = self.photo_state.photos[index].world else {
                continue;
            };
            let Some((x, y)) = project_css(view_proj, Vec3::from(world), css_w, css_h) else {
                continue;
            };
            if x < -30.0 || y < -40.0 || x > css_w + 30.0 || y > css_h + 40.0 {
                continue;
            }
            let photo = &self.photo_state.photos[index];
            if budget > 0 && eye.distance(photo.occlusion_eye) > 0.5 {
                budget -= 1;
                let hidden = occluded_by_ridge(
                    [eye.x, eye.y, eye.z],
                    f64::from(world[0]),
                    f64::from(world[2]),
                    world[1],
                    |sx, sy| self.layout.sample_elevation(&self.heights, sx, sy),
                );
                let photo = &mut self.photo_state.photos[index];
                photo.occluded = hidden;
                photo.occlusion_eye = eye;
            }
            let photo = &self.photo_state.photos[index];
            if photo.occluded {
                continue;
            }
            visible.push((
                eye.distance(Vec3::from(world)),
                PinInput {
                    id: photo.stored.id.clone(),
                    x,
                    y,
                },
            ));
        }
        visible.sort_by(|a, b| a.0.total_cmp(&b.0));
        let inputs: Vec<PinInput> = visible.into_iter().map(|(_, pin)| pin).collect();
        let selected = self.photo_state.selected.as_deref();
        let paints: Vec<PinPaint> = cluster_pins(&inputs, CLUSTER_RADIUS_PX)
            .into_iter()
            .map(|cluster| {
                let key = cluster.ids[0].clone();
                let label = self
                    .photo_state
                    .get(&key)
                    .map(|p| p.stored.file_name.clone())
                    .unwrap_or_default();
                PinPaint {
                    selected: selected.is_some_and(|s| cluster.ids.iter().any(|id| id == s)),
                    count: cluster.ids.len(),
                    key,
                    label,
                    x: cluster.x,
                    y: cluster.y,
                }
            })
            .collect();
        photos::paint_pins(&paints, &mut self.photo_state.pin_nodes);
    }

    // -- markup ------------------------------------------------------------

    pub(super) fn panel_tabs(&self) -> PanelTabs {
        PanelTabs {
            active: self.photo_state.tab,
            tracks: self.track_state.tracks.len(),
            photos: self.photo_state.photos.len(),
            unplaced: self
                .photo_state
                .photos
                .iter()
                .filter(|p| !p.stored.is_placed())
                .count(),
        }
    }

    pub(super) fn photos_panel_html(&self, tabs: &PanelTabs, account: &AccountPanel) -> String {
        let state = &self.photo_state;
        let mut sorted: Vec<&LoadedPhoto> = state.photos.iter().collect();
        sorted.sort_by(|a, b| {
            b.stored
                .created_at_ms
                .total_cmp(&a.stored.created_at_ms)
                .then_with(|| a.stored.file_name.cmp(&b.stored.file_name))
        });
        let rows: Vec<PhotoRow> = sorted
            .iter()
            .enumerate()
            .map(|(index, p)| {
                let s = &p.stored;
                let near = s
                    .lon
                    .zip(s.lat)
                    .and_then(|(lon, lat)| self.near_summit(lon, lat))
                    .map(|n| n.name);
                let altitude = self.display_altitude(s).map(|(m, _)| m);
                PhotoRow {
                    id: s.id.clone(),
                    name: s.file_name.clone(),
                    meta: photo_meta(
                        s.placement_source.filter(|_| s.is_placed()),
                        altitude,
                        near.as_deref(),
                    ),
                    thumb_url: state.thumbs.get(&s.id).cloned(),
                    placed: s.is_placed(),
                    selected: state.selected.as_deref() == Some(s.id.as_str()),
                    sync: account::display_sync(s.sync, index),
                    editable: account::can_modify_photo(s),
                }
            })
            .collect();
        let bytes = state
            .photos
            .iter()
            .map(|p| p.stored.size_bytes as usize)
            .sum();
        let active = state
            .row_mode
            .as_ref()
            .map(|(id, mode)| (id.as_str(), *mode));
        photos_panel_markup(tabs, &rows, active, bytes, account)
    }

    fn near_summit(&self, lon: f64, lat: f64) -> Option<NearSummit> {
        nearest_summit(
            lon,
            lat,
            &self.peaks,
            &self.layout.projection,
            NEAR_SUMMIT_M,
        )
        .map(|(index, distance_m)| NearSummit {
            id: self.peaks[index].id,
            name: self.peaks[index].name_es.clone(),
            distance_m,
        })
    }

    /// EXIF altitude for a photo placed by GPS, else the heightmap under it.
    fn display_altitude(&self, photo: &StoredPhoto) -> Option<(f64, bool)> {
        let (lon, lat) = photo.lon.zip(photo.lat)?;
        match (photo.placement_source, photo.alt_m) {
            (Some(PlacementSource::Exif), Some(alt)) => Some((alt, true)),
            _ => {
                let (x, y) = self.layout.projection.to_local(lon, lat);
                ground_height(&self.layout, &self.heights, x, y).map(|g| (f64::from(g), false))
            }
        }
    }

    fn paint_photo_card(&self) {
        let state = &self.photo_state;
        let Some(photo) = state.selected.as_deref().and_then(|id| state.get(id)) else {
            photos::paint_card(None);
            return;
        };
        let s = &photo.stored;
        let order = state.browse_order();
        let rank = order
            .iter()
            .position(|p| p.stored.id == s.id)
            .map(|i| (i + 1, order.len()));
        let image = state
            .original
            .as_ref()
            .filter(|(id, _)| *id == s.id)
            .map(|(_, url)| url.as_str())
            .or_else(|| state.thumbs.get(&s.id).map(String::as_str));
        let view = PhotoCardView {
            id: &s.id,
            file_name: &s.file_name,
            image_url: image,
            rank,
            placed: s.is_placed(),
            source: s.placement_source,
            lon: s.lon,
            lat: s.lat,
            altitude_m: self.display_altitude(s),
            taken_at: s.taken_at.as_deref(),
            near: s
                .lon
                .zip(s.lat)
                .and_then(|(lon, lat)| self.near_summit(lon, lat)),
            width: s.width,
            height: s.height,
            size_bytes: s.size_bytes,
            sync: account::display_sync(s.sync, 0),
            confirm_delete: state.card_confirm,
            editable: account::can_modify_photo(s),
        };
        photos::paint_card(Some((&s.id, &photo_card_markup(&view))));
    }

    /// « Photos à moins de 500 m (n) » in the open summit card.
    fn paint_summit_photos(&mut self) {
        let peak = self
            .label_layout
            .selected()
            .and_then(|id| self.peaks.iter().find(|p| p.id == id));
        let items: Vec<(String, String, Option<String>)> = match peak {
            Some(peak) => photos_near(
                peak,
                self.photo_state.photos.iter().map(|p| &p.stored),
                &self.layout.projection,
                NEAR_SUMMIT_M,
            )
            .into_iter()
            .map(|(p, _)| {
                (
                    p.id.clone(),
                    p.file_name.clone(),
                    self.photo_state.thumbs.get(&p.id).cloned(),
                )
            })
            .collect(),
            None => Vec::new(),
        };
        let sig = format!(
            "{:?}|{}",
            self.label_layout.selected(),
            items
                .iter()
                .map(|(id, _, url)| format!("{id}:{}", url.is_some()))
                .collect::<Vec<_>>()
                .join(",")
        );
        if self.photo_state.summit_sig.as_deref() != Some(sig.as_str()) {
            photos::paint_summit_photos(&summit_photos_markup(&items));
            self.photo_state.summit_sig = Some(sig);
        }
    }

    fn photos_json(&self) -> String {
        let list: Vec<serde_json::Value> = self
            .photo_state
            .photos
            .iter()
            .map(|p| {
                let s = &p.stored;
                serde_json::json!({
                    "id": s.id,
                    "file": s.file_name,
                    "mime": s.mime_type,
                    "sizeBytes": s.size_bytes,
                    "width": s.width,
                    "height": s.height,
                    "takenAt": s.taken_at,
                    "lon": s.lon,
                    "lat": s.lat,
                    "altM": s.alt_m,
                    "placed": s.is_placed(),
                    "placementSource": s.placement_source,
                    "nearSummitOsmId": s.near_summit_osm_id,
                    "sync": s.sync,
                    "selected": self.photo_state.selected.as_deref() == Some(s.id.as_str()),
                    "hasThumb": self.photo_state.thumbs.contains_key(&s.id),
                })
            })
            .collect();
        serde_json::Value::Array(list).to_string()
    }
}

/// Reads the stored photos once the store is open.
pub(super) fn load_stored() {
    photos::load_stored();
}
