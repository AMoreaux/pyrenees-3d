//! Moves tracks and photos between the browser (IndexedDB) and the account
//! (Supabase) (US-13).
//!
//! - **Pull** after sign-in, on reload, on « Réessayer » and when the
//!   browser comes back `online`: the user's rows become `Synced` records in
//!   IndexedDB, so another computer's data appears. A record present on both
//!   sides keeps the copy with the larger `updated_at` (last write wins); a
//!   synced record that is gone from the server leaves the browser; every
//!   `pending_sync` and `sync_error` record is uploaded again. The decisions
//!   come from `pyren3d_terrain::plan_pull` (pure, unit-tested with a fake
//!   server); this module only carries them out.
//! - **Push**: one record is upserted (photos: the files first, at
//!   `<uid>/…`), then marked `Synced`, or `SyncError` with « Réessayer ».
//!   Family photos are pulled for every visitor (signed out included).
//! - **Sign-out**: the synced copies are removed from IndexedDB, the rest
//!   stays as `Local`.
//!
//! The page learns of every change through two event queues drained by the
//! next frame (`take_track_events`, `take_photo_events`): this module never
//! touches the app state.

use std::cell::{Cell, RefCell};

use futures_util::future::join_all;
use pyren3d_terrain::{
    plan_pull, plan_sign_out, plan_upload, AuthFailure, LocalEntry, RemoteEntry, StoredPhoto,
    StoredTrack, SyncStatus, SyncStep,
};
use serde_json::Value;

use crate::photo_store::{self, PhotoBlobs, PhotoStore, SupabasePhotoStore};
use crate::store::{self, SupabaseTrackStore, TrackStore};
use crate::tracks::{toast_error, toast_ok};
use crate::{account, photos};

/// A change to a track record, for the page.
#[derive(Clone, Debug)]
pub enum TrackEvent {
    /// Add the record, or replace the one with this id.
    Upsert(StoredTrack),
    /// New status. `snapshot_ms`: the change concerns the version of the
    /// record last edited at that time, and is ignored when the page has
    /// edited it since. `server_ms`: the server's `updated_at` to adopt.
    Status {
        id: String,
        sync: SyncStatus,
        snapshot_ms: Option<f64>,
        server_ms: Option<f64>,
    },
    Remove(String),
}

#[derive(Clone, Debug)]
pub enum PhotoEvent {
    Upsert(StoredPhoto),
    Status {
        id: String,
        sync: SyncStatus,
        snapshot_ms: Option<f64>,
        server_ms: Option<f64>,
    },
    Remove(String),
}

thread_local! {
    static TRACK_EVENTS: RefCell<Vec<TrackEvent>> = const { RefCell::new(Vec::new()) };
    static PHOTO_EVENTS: RefCell<Vec<PhotoEvent>> = const { RefCell::new(Vec::new()) };
}

pub fn emit_track(event: TrackEvent) {
    TRACK_EVENTS.with(|queue| queue.borrow_mut().push(event));
    account::mark_dirty();
}

pub fn emit_photo(event: PhotoEvent) {
    PHOTO_EVENTS.with(|queue| queue.borrow_mut().push(event));
    account::mark_dirty();
}

pub fn take_track_events() -> Vec<TrackEvent> {
    TRACK_EVENTS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

pub fn take_photo_events() -> Vec<PhotoEvent> {
    PHOTO_EVENTS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

// ---------------------------------------------------------------------------
// Push

/// Sends one track, then records the outcome in the browser copy.
pub async fn push_track(snapshot: StoredTrack) {
    let result = SupabaseTrackStore.push(&snapshot).await;
    finish_track(&snapshot, result).await;
}

async fn finish_track(snapshot: &StoredTrack, result: Result<f64, AuthFailure>) {
    report(&result);
    let Some(local) = store::local() else {
        return;
    };
    let Ok(Some(mut record)) = local.get(&snapshot.id).await else {
        return;
    };
    // Edited again while this upload ran: that edit has its own upload.
    if (record.updated_at_ms - snapshot.updated_at_ms).abs() > 0.5 {
        return;
    }
    let ok = result.is_ok();
    record.sync = record.sync.finish_upload(ok);
    let server_ms = result.as_ref().ok().copied();
    if let Some(ms) = server_ms {
        record.updated_at_ms = ms;
    }
    let _ = local.put(&record).await;
    emit_track(TrackEvent::Status {
        id: record.id.clone(),
        sync: record.sync,
        snapshot_ms: Some(snapshot.updated_at_ms),
        server_ms,
    });
    if let Err(failure) = result {
        toast_error(
            &snapshot.name,
            "non synchronisée",
            Some(&upload_failure_text(&failure)),
        );
    }
}

/// Sends one photo; `with_files` uploads the original and the thumbnail
/// first (a photo never uploaded). The files come from the browser copy; a
/// record without them (pulled from the account, original not opened yet)
/// only has its row sent.
pub async fn push_photo(snapshot: StoredPhoto, with_files: bool) {
    let Some(owner) = account::owner() else {
        return;
    };
    let remote = SupabasePhotoStore { owner };
    let blobs = if with_files {
        local_blobs(&snapshot.id).await
    } else {
        None
    };
    let result = remote.push(&snapshot, blobs.as_ref()).await;
    finish_photo(&snapshot, result).await;
}

async fn local_blobs(id: &str) -> Option<PhotoBlobs> {
    let local = photo_store::local()?;
    let original = local.load_original(id).await.ok()??;
    let thumb = local.load_thumb(id).await.ok()??;
    Some(PhotoBlobs { original, thumb })
}

async fn finish_photo(snapshot: &StoredPhoto, result: Result<f64, AuthFailure>) {
    report(&result);
    let Some(local) = photo_store::local() else {
        return;
    };
    let Ok(Some(mut record)) = local.get(&snapshot.id).await else {
        return;
    };
    if (record.updated_at_ms - snapshot.updated_at_ms).abs() > 0.5 {
        return;
    }
    let ok = result.is_ok();
    record.sync = record.sync.finish_upload(ok);
    let server_ms = result.as_ref().ok().copied();
    if let Some(ms) = server_ms {
        record.updated_at_ms = ms;
    }
    let _ = local.put(&record, None).await;
    emit_photo(PhotoEvent::Status {
        id: record.id.clone(),
        sync: record.sync,
        snapshot_ms: Some(snapshot.updated_at_ms),
        server_ms,
    });
    if let Err(failure) = result {
        toast_error(
            &snapshot.file_name,
            "non synchronisée",
            Some(&upload_failure_text(&failure)),
        );
    }
}

fn upload_failure_text(failure: &AuthFailure) -> String {
    if failure.network {
        "L’espace en ligne ne répond pas. L’élément reste sur cet ordinateur : utilisez « Réessayer ».".to_string()
    } else {
        format!(
            "Envoi refusé ({}). L’élément reste sur cet ordinateur : utilisez « Réessayer ».",
            failure.message
        )
    }
}

/// Records a backend answer: a network failure shows the banner, any answer
/// clears it, and a success stamps « Synchronisé il y a … ».
fn report<T>(result: &Result<T, AuthFailure>) {
    match result {
        Ok(_) => account::report_success(),
        Err(failure) => account::report_failure(failure),
    }
}

// ---------------------------------------------------------------------------
// Pull

thread_local! {
    /// A pull is running; `PULL_AGAIN` asks it to run once more when done
    /// (an `online` event during the sign-in pull, for instance).
    static PULL_BUSY: Cell<bool> = const { Cell::new(false) };
    static PULL_AGAIN: Cell<bool> = const { Cell::new(false) };
}

/// Brings the account's tracks and photos into the browser, then pushes what
/// is waiting: every `pending_sync` and `sync_error` record (the retry after
/// sign-in, reload or the browser's `online` event) and every browser copy
/// newer than the server's. Local imports are not sent: they wait for
/// « Synchroniser (N) ». The decisions are `pyren3d_terrain::plan_pull`,
/// unit-tested against a fake server. Network failures are returned (and
/// shown by `report`).
pub async fn pull() -> Result<(), AuthFailure> {
    if PULL_BUSY.with(|busy| busy.replace(true)) {
        PULL_AGAIN.with(|again| again.set(true));
        return Ok(());
    }
    let result = loop {
        let result = pull_once().await;
        if !PULL_AGAIN.with(|again| again.replace(false)) || result.is_err() {
            break result;
        }
    };
    PULL_BUSY.with(|busy| busy.set(false));
    result
}

async fn pull_once() -> Result<(), AuthFailure> {
    let (Some(tracks), Some(photos_store)) = (store::local(), photo_store::local()) else {
        return Ok(());
    };
    if account::owner().is_none() {
        return Ok(());
    }
    let mut pending_tracks = Vec::new();
    let mut pending_photos = Vec::new();
    let outcome = async {
        pending_tracks = pull_tracks(&tracks).await?;
        pending_photos = pull_photos(&photos_store).await?;
        Ok::<(), AuthFailure>(())
    }
    .await;
    report(&outcome);
    outcome?;
    for track in pending_tracks {
        push_track(track).await;
    }
    // A photo the server has no row for was never uploaded: its files go too.
    for (photo, on_server) in pending_photos {
        push_photo(photo, !on_server).await;
    }
    Ok(())
}

fn local_entries<'a>(
    items: impl IntoIterator<Item = (&'a str, f64, SyncStatus)>,
) -> Vec<LocalEntry> {
    items
        .into_iter()
        .map(|(id, updated_at_ms, sync)| LocalEntry {
            id: id.to_string(),
            updated_at_ms,
            sync,
        })
        .collect()
}

fn remote_entries<'a>(items: impl IntoIterator<Item = (&'a str, f64)>) -> Vec<RemoteEntry> {
    items
        .into_iter()
        .map(|(id, updated_at_ms)| RemoteEntry {
            id: id.to_string(),
            updated_at_ms,
        })
        .collect()
}

/// Carries out the plan for tracks; answers with the records to upload.
async fn pull_tracks(local: &std::rc::Rc<dyn TrackStore>) -> Result<Vec<StoredTrack>, AuthFailure> {
    let rows = SupabaseTrackStore.rows().await?;
    let server: Vec<StoredTrack> = rows
        .iter()
        .filter_map(StoredTrack::from_server_row)
        .collect();
    let mine = local.load_all().await.unwrap_or_default();
    let plan = plan_pull(
        // US-32: a re-imported ghost is never synced nor offered.
        &local_entries(
            mine.iter()
                .filter(|m| !m.ghost)
                .map(|m| (m.id.as_str(), m.updated_at_ms, m.sync)),
        ),
        &remote_entries(server.iter().map(|s| (s.id.as_str(), s.updated_at_ms))),
    );
    let mut to_push = Vec::new();
    for step in &plan.steps {
        let existing = mine.iter().find(|m| m.id == step.id());
        match step {
            SyncStep::TakeServer { id } => {
                if let Some(s) = server.iter().find(|s| &s.id == id) {
                    if local.put(s).await.is_ok() {
                        emit_track(TrackEvent::Upsert(s.clone()));
                    }
                }
            }
            SyncStep::MarkSynced { .. } | SyncStep::Push { .. } => {
                let Some(m) = existing else { continue };
                let mut m = m.clone();
                let push = matches!(step, SyncStep::Push { .. });
                m.sync = if push {
                    SyncStatus::PendingSync
                } else {
                    SyncStatus::Synced
                };
                if m.sync != existing.map_or(m.sync, |e| e.sync) && local.put(&m).await.is_err() {
                    continue;
                }
                emit_track(TrackEvent::Status {
                    id: m.id.clone(),
                    sync: m.sync,
                    snapshot_ms: None,
                    server_ms: None,
                });
                if push {
                    to_push.push(m);
                }
            }
            SyncStep::DeleteLocal { id } => {
                if local.delete(id).await.is_ok() {
                    emit_track(TrackEvent::Remove(id.clone()));
                }
            }
            SyncStep::Keep { .. } => {}
        }
    }
    Ok(to_push)
}

/// Every family photo, for visitors who are not signed in (and again after
/// sign-out, once the synced copies have been dropped from this browser).
/// Does not upload local imports: that stays behind « Synchroniser » and a
/// session.
pub async fn pull_shared_photos() -> Result<(), AuthFailure> {
    let Some(photos_store) = photo_store::local() else {
        return Ok(());
    };
    let _ = pull_photos(&photos_store).await?;
    Ok(())
}

/// Carries out the plan for photos; answers with the records to upload and
/// whether the server already has a row for them. The server list is the
/// whole family album: anyone may read it.
async fn pull_photos(
    local: &std::rc::Rc<dyn PhotoStore>,
) -> Result<Vec<(StoredPhoto, bool)>, AuthFailure> {
    let remote = SupabasePhotoStore {
        owner: account::owner().unwrap_or_default(),
    };
    let rows = remote.rows().await?;
    let server: Vec<(StoredPhoto, Value)> = rows
        .into_iter()
        .filter_map(|row| Some((StoredPhoto::from_server_row(&row)?, row)))
        .collect();
    let mine = local.load_all().await.unwrap_or_default();
    let plan = plan_pull(
        &local_entries(
            mine.iter()
                .map(|m| (m.id.as_str(), m.updated_at_ms, m.sync)),
        ),
        &remote_entries(server.iter().map(|(s, _)| (s.id.as_str(), s.updated_at_ms))),
    );
    let mut to_push = Vec::new();
    for step in &plan.steps {
        let existing = mine.iter().find(|m| m.id == step.id());
        match step {
            SyncStep::TakeServer { id } => {
                if let Some((s, _)) = server.iter().find(|(s, _)| &s.id == id) {
                    if local.put(s, None).await.is_ok() {
                        emit_photo(PhotoEvent::Upsert(s.clone()));
                    }
                }
            }
            SyncStep::MarkSynced { .. } | SyncStep::Push { .. } => {
                let Some(m) = existing else { continue };
                let mut m = m.clone();
                let on_server = match step {
                    SyncStep::Push { on_server, .. } => Some(*on_server),
                    _ => None,
                };
                m.sync = if on_server.is_some() {
                    SyncStatus::PendingSync
                } else {
                    SyncStatus::Synced
                };
                if m.sync != existing.map_or(m.sync, |e| e.sync)
                    && local.put(&m, None).await.is_err()
                {
                    continue;
                }
                emit_photo(PhotoEvent::Status {
                    id: m.id.clone(),
                    sync: m.sync,
                    snapshot_ms: None,
                    server_ms: None,
                });
                if let Some(on_server) = on_server {
                    to_push.push((m, on_server));
                }
            }
            SyncStep::DeleteLocal { id } => {
                if local.delete(id).await.is_ok() {
                    emit_photo(PhotoEvent::Remove(id.clone()));
                }
            }
            SyncStep::Keep { .. } => {}
        }
    }
    // Thumbnails of the photos this browser does not have yet, a few at a
    // time. A failed download leaves the photo without one; the next pull
    // tries again.
    let missing: Vec<&(StoredPhoto, Value)> = {
        let mut list = Vec::new();
        for item in &server {
            if matches!(local.load_thumb(&item.0.id).await, Ok(None)) {
                list.push(item);
            }
        }
        list
    };
    for chunk in missing.chunks(6) {
        join_all(chunk.iter().map(|(photo, row)| async move {
            let Some(path) = row.get("thumb_path").and_then(Value::as_str) else {
                return;
            };
            if !pyren3d_terrain::safe_storage_path(path) {
                return;
            }
            if let Ok(blob) = crate::backend::download(path).await {
                if local.put_files(&photo.id, Some(&blob), None).await.is_ok() {
                    if let Some(url) = photos::object_url(&blob) {
                        photos::queue_thumb(photo.id.clone(), url);
                    }
                }
            }
        }))
        .await;
    }
    Ok(to_push)
}

// ---------------------------------------------------------------------------
// « Synchroniser (N) » and « Réessayer »

/// Uploads every local import and every failed upload (only the failed ones
/// with `only_failed`), one after the other, with a progress count in the
/// panel.
pub async fn sync_locals(only_failed: bool) {
    let (Some(tracks), Some(photos_store)) = (store::local(), photo_store::local()) else {
        return;
    };
    let all_tracks = tracks.load_all().await.unwrap_or_default();
    let wanted = plan_upload(
        &local_entries(
            all_tracks
                .iter()
                .filter(|t| !t.ghost)
                .map(|t| (t.id.as_str(), t.updated_at_ms, t.sync)),
        ),
        only_failed,
    );
    let track_list: Vec<StoredTrack> = all_tracks
        .into_iter()
        .filter(|t| wanted.contains(&t.id))
        .collect();
    let all_photos = photos_store.load_all().await.unwrap_or_default();
    let wanted = plan_upload(
        &local_entries(
            all_photos
                .iter()
                .map(|p| (p.id.as_str(), p.updated_at_ms, p.sync)),
        ),
        only_failed,
    );
    let photo_list: Vec<StoredPhoto> = all_photos
        .into_iter()
        .filter(|p| wanted.contains(&p.id))
        .collect();
    let total = track_list.len() + photo_list.len();
    if total == 0 {
        return;
    }
    let mut done = 0;
    let mut failed = 0;
    account::set_syncing(Some((0, total)));
    for mut track in track_list {
        track.sync = track.sync.start_upload();
        if tracks.put(&track).await.is_ok() {
            emit_track(TrackEvent::Status {
                id: track.id.clone(),
                sync: track.sync,
                snapshot_ms: None,
                server_ms: None,
            });
            push_track(track.clone()).await;
            if tracks
                .get(&track.id)
                .await
                .ok()
                .flatten()
                .is_some_and(|t| t.sync == SyncStatus::SyncError)
            {
                failed += 1;
            }
        }
        done += 1;
        account::set_syncing(Some((done, total)));
    }
    for mut photo in photo_list {
        photo.sync = photo.sync.start_upload();
        if photos_store.put(&photo, None).await.is_ok() {
            emit_photo(PhotoEvent::Status {
                id: photo.id.clone(),
                sync: photo.sync,
                snapshot_ms: None,
                server_ms: None,
            });
            push_photo(photo.clone(), true).await;
            if photos_store
                .get(&photo.id)
                .await
                .ok()
                .flatten()
                .is_some_and(|p| p.sync == SyncStatus::SyncError)
            {
                failed += 1;
            }
        }
        done += 1;
        account::set_syncing(Some((done, total)));
    }
    account::set_syncing(None);
    if failed == 0 {
        toast_ok(
            "Synchronisation",
            "terminée",
            Some(&format!(
                "{total} {} dans votre espace en ligne.",
                if total == 1 {
                    "élément"
                } else {
                    "éléments"
                }
            )),
        );
    }
}

/// « Réessayer » on one row.
pub async fn retry(id: &str) {
    if let Some(track_store) = store::local() {
        if let Ok(Some(mut track)) = track_store.get(id).await {
            if track.sync == SyncStatus::SyncError {
                track.sync = track.sync.start_upload();
                if track_store.put(&track).await.is_ok() {
                    emit_track(TrackEvent::Status {
                        id: track.id.clone(),
                        sync: track.sync,
                        snapshot_ms: None,
                        server_ms: None,
                    });
                    push_track(track).await;
                }
            }
            return;
        }
    }
    if let Some(photo_local) = photo_store::local() {
        if let Ok(Some(mut photo)) = photo_local.get(id).await {
            if photo.sync == SyncStatus::SyncError {
                photo.sync = photo.sync.start_upload();
                if photo_local.put(&photo, None).await.is_ok() {
                    emit_photo(PhotoEvent::Status {
                        id: photo.id.clone(),
                        sync: photo.sync,
                        snapshot_ms: None,
                        server_ms: None,
                    });
                    push_photo(photo, true).await;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Sign-out

/// Removes the synced copies from this browser and keeps the rest as local
/// imports. Idempotent: it also runs when another tab signed out.
pub async fn after_sign_out() {
    if let Some(tracks) = store::local() {
        let list = tracks.load_all().await.unwrap_or_default();
        let plan = plan_sign_out(list.iter().map(|t| (t.id.as_str(), t.sync)));
        for id in plan.drop_ids {
            if tracks.delete(&id).await.is_ok() {
                emit_track(TrackEvent::Remove(id));
            }
        }
        for mut track in list.into_iter().filter(|t| plan.keep_ids.contains(&t.id)) {
            if track.sync != SyncStatus::Local {
                track.sync = SyncStatus::Local;
                if tracks.put(&track).await.is_ok() {
                    emit_track(TrackEvent::Status {
                        id: track.id.clone(),
                        sync: SyncStatus::Local,
                        snapshot_ms: None,
                        server_ms: None,
                    });
                }
            }
        }
    }
    if let Some(local) = photo_store::local() {
        let list = local.load_all().await.unwrap_or_default();
        let plan = plan_sign_out(list.iter().map(|p| (p.id.as_str(), p.sync)));
        for id in plan.drop_ids {
            if local.delete(&id).await.is_ok() {
                emit_photo(PhotoEvent::Remove(id));
            }
        }
        for mut photo in list.into_iter().filter(|p| plan.keep_ids.contains(&p.id)) {
            if photo.sync != SyncStatus::Local {
                photo.sync = SyncStatus::Local;
                if local.put(&photo, None).await.is_ok() {
                    emit_photo(PhotoEvent::Status {
                        id: photo.id.clone(),
                        sync: SyncStatus::Local,
                        snapshot_ms: None,
                        server_ms: None,
                    });
                }
            }
        }
    }
}
