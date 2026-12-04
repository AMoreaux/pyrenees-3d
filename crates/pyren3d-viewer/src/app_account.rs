//! The account inside the app (US-13): the view saved while the magic link
//! is on its way, and restored when it comes back.
//!
//! Child module of `app`, so it reads and sets the camera directly. The
//! pure parts (the saved record, its one-hour lifetime) are
//! `pyren3d_terrain::account`; the page side is `crate::account`.

use glam::Vec3;
use pyren3d_terrain::{CameraMode, ModeCommand, PanelTab, SavedCard, SavedView};

use super::{App, Camera};
use crate::{account, overlay};

/// How long a restored card waits for its track or photo to be loaded.
const CARD_WAIT_MS: f64 = 10_000.0;

pub(super) struct PendingRestore {
    card: SavedCard,
    until_ms: f64,
}

impl App {
    /// Once per frame.
    pub(super) fn account_frame(&mut self) {
        if account::wants_view() {
            account::publish_view(self.capture_view());
        }
        if let Some(view) = account::take_restore() {
            self.apply_view(&view);
        }
        if let Some((kind, id, until_ms)) = self
            .restore
            .as_ref()
            .map(|p| (p.card.kind.clone(), p.card.id.clone(), p.until_ms))
        {
            let done = match kind.as_str() {
                "track" => {
                    let found = self.track_state.tracks.iter().any(|t| t.stored.id == id);
                    if found {
                        self.open_track(Some(id.clone()));
                    }
                    found
                }
                "photo" => {
                    let found = self.photo_state.photos.iter().any(|p| p.stored.id == id);
                    if found {
                        self.open_photo(Some(id.clone()));
                    }
                    found
                }
                _ => true,
            };
            if done || super::now_ms() > until_ms {
                self.restore = None;
            }
        }
    }

    /// Camera, mode, panel and open card, as the request for the link saw
    /// them.
    fn capture_view(&self) -> SavedView {
        let card = if let Some(id) = self.label_layout.selected() {
            Some(SavedCard {
                kind: "summit".into(),
                id: id.to_string(),
            })
        } else if let Some(id) = &self.track_state.selected {
            Some(SavedCard {
                kind: "track".into(),
                id: id.clone(),
            })
        } else {
            self.photo_state.selected.as_ref().map(|id| SavedCard {
                kind: "photo".into(),
                id: id.clone(),
            })
        };
        let camera = self.camera;
        SavedView {
            saved_at_ms: js_sys::Date::now(),
            position: camera.position.to_array(),
            heading_deg: camera.heading_deg,
            pitch_deg: camera.pitch_deg,
            fov_deg: camera.fov_y_deg,
            ground: self.mode == CameraMode::Ground,
            mode: Some(self.mode.as_str().into()),
            panel_open: self.track_state.panel_open,
            panel_tab: match self.photo_state.tab {
                PanelTab::Tracks => "tracks".into(),
                PanelTab::Photos => "photos".into(),
            },
            card,
        }
    }

    fn apply_view(&mut self, view: &SavedView) {
        self.flight = None;
        self.camera = Camera {
            position: Vec3::from_array(view.position),
            heading_deg: view.heading_deg,
            pitch_deg: view.pitch_deg.clamp(-85.0, 85.0),
            fov_y_deg: view.fov_deg.clamp(20.0, 100.0),
        };
        // US-16: the saved mode; a view saved before it has none and keeps
        // its meaning (flight, or a walk).
        let mode = view.camera_mode();
        if mode != self.mode {
            self.pending_mode = Some(ModeCommand::Set(mode));
        } else if mode == CameraMode::Map {
            self.camera.pitch_deg = super::app_map::map_entry_pitch(self.camera.pitch_deg);
        }
        self.track_state.panel_open = view.panel_open;
        self.photo_state.tab = if view.panel_tab == "photos" {
            PanelTab::Photos
        } else {
            PanelTab::Tracks
        };
        self.track_state.ui_dirty = true;
        self.photo_state.dirty = true;
        if let Some(card) = &view.card {
            match card.kind.as_str() {
                "summit" => {
                    if let Ok(id) = card.id.parse::<u64>() {
                        overlay::request_select(Some(id));
                    }
                }
                "track" | "photo" => {
                    self.restore = Some(PendingRestore {
                        card: card.clone(),
                        until_ms: super::now_ms() + CARD_WAIT_MS,
                    });
                }
                _ => {}
            }
        }
    }
}
