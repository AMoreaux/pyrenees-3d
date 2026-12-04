//! Where imported tracks are kept (US-11, US-13).
//!
//! [`TrackStore`] is the storage seam. The viewer opens [`IndexedDbStore`]
//! (database `pyren3d`, object store `tracks`, key = track UUID, value = the
//! [`StoredTrack`] JSON) and falls back to [`MemoryStore`] when the browser
//! refuses IndexedDB (some private windows). IndexedDB is the offline cache
//! and holds the local imports; every write goes there first.
//!
//! With an account (US-13) Supabase is the source of truth.
//! [`SupabaseTrackStore`] reads and upserts `public.tracks` through the
//! supabase-js bridge (`backend.rs`); `sync.rs` decides when: after sign-in
//! it pulls the rows into IndexedDB, and a write made while signed in and
//! online is pushed right after it is cached. The sync status of each record
//! (local, pending_sync, synced, sync_error) is kept in the cached record.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use js_sys::{Array, Promise};
use pyren3d_terrain::{
    is_missing_point_times_column, parse_timestamp_ms, stores_to_create, AuthFailure, StoredTrack,
    DB_VERSION, POINT_TIMES_COLUMN, STORE_TRACKS,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbOpenDbRequest, IdbRequest, IdbTransactionMode};

use crate::{account, backend};

pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + 'a>>;

/// Asynchronous track storage. Implementations keep whole records; the
/// viewer owns merging and ordering.
pub trait TrackStore {
    /// Short label for logs.
    fn label(&self) -> &'static str;
    /// Every readable record. Records from another schema version are skipped.
    fn load_all(&self) -> StoreFuture<'_, Vec<StoredTrack>>;
    /// Inserts or replaces the record with this id.
    fn put(&self, track: &StoredTrack) -> StoreFuture<'_, ()>;
    fn delete(&self, id: &str) -> StoreFuture<'_, ()>;
    /// One record, when stored.
    fn get(&self, id: &str) -> StoreFuture<'_, Option<StoredTrack>> {
        let id = id.to_string();
        Box::pin(async move {
            Ok(self
                .load_all()
                .await?
                .into_iter()
                .find(|track| track.id == id))
        })
    }
}

const DB_NAME: &str = "pyren3d";

/// The IndexedDB handle shared by the track and photo stores.
///
/// Version 2 adds the photo object stores. The upgrade handler only creates
/// the stores that are missing (`stores_to_create`), so a version 1 database
/// keeps its `tracks` records untouched.
pub async fn open_db() -> Result<IdbDatabase, String> {
    let window = web_sys::window().ok_or("no window")?;
    let factory = window
        .indexed_db()
        .map_err(|err| format!("IndexedDB: {err:?}"))?
        .ok_or("IndexedDB indisponible")?;
    let request: IdbOpenDbRequest = factory
        .open_with_u32(DB_NAME, DB_VERSION)
        .map_err(|err| format!("IndexedDB open: {err:?}"))?;
    let upgrade = Closure::once_into_js(move |event: web_sys::Event| {
        let Some(db) = event
            .target()
            .and_then(|target| target.dyn_into::<IdbRequest>().ok())
            .and_then(|request| request.result().ok())
            .and_then(|value| value.dyn_into::<IdbDatabase>().ok())
        else {
            return;
        };
        let names = db.object_store_names();
        let existing: Vec<String> = (0..names.length()).filter_map(|i| names.item(i)).collect();
        for name in stores_to_create(&existing) {
            let _ = db.create_object_store(name);
        }
    });
    request.set_onupgradeneeded(Some(upgrade.unchecked_ref()));
    let db = open_request_done(&request)
        .await?
        .dyn_into::<IdbDatabase>()
        .map_err(|_| "IndexedDB open returned no database".to_string())?;
    // A newer page asking to upgrade must not wait for this tab.
    let closing = db.clone();
    let on_change = Closure::<dyn FnMut(web_sys::Event)>::new(move |_event: web_sys::Event| {
        closing.close();
    });
    db.set_onversionchange(Some(on_change.as_ref().unchecked_ref()));
    on_change.forget();
    Ok(db)
}

/// Like [`request_done`], and rejects when another tab keeps an older
/// version of the database open (the upgrade would wait for it forever).
/// How long an upgrade may stay blocked before falling back to memory.
const BLOCKED_GRACE_MS: i32 = 5_000;

async fn open_request_done(request: &IdbOpenDbRequest) -> Result<JsValue, String> {
    let blocked_request = request.clone();
    let promise = Promise::new(&mut |_resolve, reject| {
        // `blocked` is often transient: the older connection usually closes
        // on `versionchange` (or is a page that is just going away), and the
        // open then succeeds by itself. Only give up after a grace period.
        let blocked = Closure::once_into_js(move |_event: web_sys::Event| {
            let reject = reject.clone();
            let give_up = Closure::once_into_js(move || {
                let _ = reject.call1(
                    &JsValue::NULL,
                    &JsValue::from_str(
                        "un autre onglet Pyrénées 3D garde l’ancienne version ouverte : fermez-le puis rechargez",
                    ),
                );
            });
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                    give_up.unchecked_ref(),
                    BLOCKED_GRACE_MS,
                );
            }
        });
        blocked_request.set_onblocked(Some(blocked.unchecked_ref()));
    });
    let opened = request_done(request);
    futures_util::pin_mut!(opened);
    let blocked = JsFuture::from(promise);
    futures_util::pin_mut!(blocked);
    match futures_util::future::select(opened, blocked).await {
        futures_util::future::Either::Left((result, _)) => result,
        futures_util::future::Either::Right((blocked, _)) => Err(blocked
            .err()
            .and_then(|err| err.as_string())
            .unwrap_or_else(|| "IndexedDB bloqué".to_string())),
    }
}

pub struct IndexedDbStore {
    db: IdbDatabase,
}

impl IndexedDbStore {
    pub fn new(db: IdbDatabase) -> Self {
        Self { db }
    }

    fn store(&self, mode: IdbTransactionMode) -> Result<web_sys::IdbObjectStore, String> {
        self.db
            .transaction_with_str_and_mode(STORE_TRACKS, mode)
            .and_then(|tx| tx.object_store(STORE_TRACKS))
            .map_err(|err| format!("IndexedDB transaction: {err:?}"))
    }
}

impl TrackStore for IndexedDbStore {
    fn label(&self) -> &'static str {
        "IndexedDB"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredTrack>> {
        Box::pin(async move {
            let store = self.store(IdbTransactionMode::Readonly)?;
            let request = store
                .get_all()
                .map_err(|err| format!("IndexedDB getAll: {err:?}"))?;
            let values: Array = request_done(&request).await?.unchecked_into();
            Ok(values
                .iter()
                .filter_map(|value| value.as_string())
                .filter_map(|json| StoredTrack::from_json(&json))
                .collect())
        })
    }

    fn put(&self, track: &StoredTrack) -> StoreFuture<'_, ()> {
        let id = track.id.clone();
        let json = track.to_json();
        Box::pin(async move {
            let store = self.store(IdbTransactionMode::Readwrite)?;
            let request = store
                .put_with_key(&JsValue::from_str(&json), &JsValue::from_str(&id))
                .map_err(|err| format!("IndexedDB put: {err:?}"))?;
            request_done(&request).await.map(|_| ())
        })
    }

    fn delete(&self, id: &str) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        Box::pin(async move {
            let store = self.store(IdbTransactionMode::Readwrite)?;
            let request = store
                .delete(&JsValue::from_str(&id))
                .map_err(|err| format!("IndexedDB delete: {err:?}"))?;
            request_done(&request).await.map(|_| ())
        })
    }

    fn get(&self, id: &str) -> StoreFuture<'_, Option<StoredTrack>> {
        let id = id.to_string();
        Box::pin(async move {
            let store = self.store(IdbTransactionMode::Readonly)?;
            let request = store
                .get(&JsValue::from_str(&id))
                .map_err(|err| format!("IndexedDB get: {err:?}"))?;
            Ok(request_done(&request)
                .await?
                .as_string()
                .and_then(|json| StoredTrack::from_json(&json)))
        })
    }
}

/// Resolves with `request.result` on `success`, rejects on `error`.
pub(crate) async fn request_done(request: &IdbRequest) -> Result<JsValue, String> {
    let request = request.clone();
    let promise = Promise::new(&mut |resolve, reject| {
        let done = request.clone();
        let ok = Closure::once_into_js(move |_event: web_sys::Event| {
            let value = done.result().unwrap_or(JsValue::UNDEFINED);
            let _ = resolve.call1(&JsValue::NULL, &value);
        });
        let failed = request.clone();
        let err = Closure::once_into_js(move |_event: web_sys::Event| {
            let reason = failed
                .error()
                .ok()
                .flatten()
                .map(|error| error.message())
                .unwrap_or_else(|| "IndexedDB request failed".to_string());
            let _ = reject.call1(&JsValue::NULL, &JsValue::from_str(&reason));
        });
        request.set_onsuccess(Some(ok.unchecked_ref()));
        request.set_onerror(Some(err.unchecked_ref()));
    });
    JsFuture::from(promise)
        .await
        .map_err(|err| err.as_string().unwrap_or_else(|| format!("{err:?}")))
}

/// Session-only store used when IndexedDB cannot be opened.
#[derive(Default)]
pub struct MemoryStore {
    tracks: RefCell<Vec<StoredTrack>>,
}

impl TrackStore for MemoryStore {
    fn label(&self) -> &'static str {
        "mémoire"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredTrack>> {
        Box::pin(async move { Ok(self.tracks.borrow().clone()) })
    }

    fn put(&self, track: &StoredTrack) -> StoreFuture<'_, ()> {
        let track = track.clone();
        Box::pin(async move {
            let mut tracks = self.tracks.borrow_mut();
            tracks.retain(|t| t.id != track.id);
            tracks.push(track);
            Ok(())
        })
    }

    fn delete(&self, id: &str) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        Box::pin(async move {
            self.tracks.borrow_mut().retain(|t| t.id != id);
            Ok(())
        })
    }
}

/// Supabase project (US-13). Both values are public: the publishable key
/// only grants what RLS allows to the signed-in user. Never put a
/// `service_role` or secret key in the front end. `backend.rs` hands them to
/// the JavaScript bridge, so they are written once, here.
pub const SUPABASE_URL: &str = "https://qhqeihwpukhviwmrvhll.supabase.co";
pub const SUPABASE_PUBLISHABLE_KEY: &str = "sb_publishable_e84iAz6fItzq06JNIUw2ag_Nu2gGsxl";

/// `public.tracks` through the session of the bridge. RLS limits every row
/// to `owner = auth.uid()`; `owner` is filled by the database default.
pub struct SupabaseTrackStore;

impl SupabaseTrackStore {
    /// Upserts one track. Answers with the server's `updated_at` (ms), which
    /// the browser copy adopts so that both sides compare equal.
    ///
    /// `point_times` needs the migration `20261201020000_track_point_times.sql`.
    /// Until it is applied PostgREST refuses the row (`PGRST204`, unknown
    /// column): the same upsert is then sent once more without that field,
    /// and the rest of this session leaves it out.
    pub async fn push(&self, track: &StoredTrack) -> Result<f64, AuthFailure> {
        let mut row = serde_json::to_value(track.to_supabase_row()).map_err(|err| AuthFailure {
            message: err.to_string(),
            ..Default::default()
        })?;
        if POINT_TIMES_MISSING.with(Cell::get) {
            strip_point_times(&mut row);
        }
        let stored = match backend::upsert("tracks", &row).await {
            Err(failure)
                if row.get(POINT_TIMES_COLUMN).is_some()
                    && is_missing_point_times_column(failure.code.as_deref(), &failure.message) =>
            {
                POINT_TIMES_MISSING.with(|flag| flag.set(true));
                web_sys::console::warn_1(&JsValue::from_str(
                    "public.tracks has no point_times column yet (migration 20261201020000 not applied): tracks are sent without per-point times",
                ));
                strip_point_times(&mut row);
                backend::upsert("tracks", &row).await?
            }
            other => other?,
        };
        Ok(stored
            .get("updated_at")
            .and_then(|v| v.as_str())
            .and_then(parse_timestamp_ms)
            .unwrap_or_else(js_sys::Date::now))
    }

    /// The raw rows, newest first.
    pub async fn rows(&self) -> Result<Vec<serde_json::Value>, AuthFailure> {
        backend::select("tracks").await
    }
}

thread_local! {
    /// The server said `point_times` does not exist (migration not applied).
    static POINT_TIMES_MISSING: Cell<bool> = const { Cell::new(false) };
}

fn strip_point_times(row: &mut serde_json::Value) {
    if let Some(object) = row.as_object_mut() {
        object.remove(POINT_TIMES_COLUMN);
    }
}

fn failure_text(failure: AuthFailure) -> String {
    failure.message
}

impl TrackStore for SupabaseTrackStore {
    fn label(&self) -> &'static str {
        "Supabase"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredTrack>> {
        Box::pin(async move {
            let rows = self.rows().await.map_err(failure_text)?;
            Ok(rows
                .iter()
                .filter_map(StoredTrack::from_server_row)
                .collect())
        })
    }

    fn put(&self, track: &StoredTrack) -> StoreFuture<'_, ()> {
        let track = track.clone();
        Box::pin(async move { self.push(&track).await.map(|_| ()).map_err(failure_text) })
    }

    fn delete(&self, id: &str) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        Box::pin(async move { backend::remove("tracks", &id).await.map_err(failure_text) })
    }
}

thread_local! {
    static STORE: RefCell<Option<Rc<dyn TrackStore>>> = const { RefCell::new(None) };
}

/// Opens IndexedDB for tracks and photos, or the memory fallbacks. `Ok`
/// means storage persists; `Err` carries the reason it does not.
pub async fn open() -> Result<(), String> {
    let (tracks, photos, result): (
        Rc<dyn TrackStore>,
        Rc<dyn crate::photo_store::PhotoStore>,
        _,
    ) = match open_db().await {
        Ok(db) => (
            Rc::new(IndexedDbStore::new(db.clone())),
            Rc::new(crate::photo_store::IndexedDbPhotoStore::new(db)),
            Ok(()),
        ),
        Err(err) => {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "IndexedDB unavailable, data is kept for this session only: {err}"
            )));
            (
                Rc::new(MemoryStore::default()),
                Rc::new(crate::photo_store::MemoryPhotoStore::default()),
                Err(err),
            )
        }
    };
    STORE.with(|slot| *slot.borrow_mut() = Some(tracks));
    crate::photo_store::set_store(photos);
    result
}

/// The browser store (IndexedDB, or memory when the browser refuses it).
pub(crate) fn local() -> Option<Rc<dyn TrackStore>> {
    STORE.with(|slot| slot.borrow().clone())
}

pub async fn load_all() -> Result<Vec<StoredTrack>, String> {
    let store = local().ok_or("no track store")?;
    store.load_all().await
}

/// Caches a change in the browser and, signed in and online, sends it to the
/// account in the background. A failure becomes a notification.
///
/// The status follows [`pyren3d_terrain::SyncStatus::after_edit`]: a local
/// import stays local, any other record waits for its upload. The page
/// learns the new status through `sync::take_track_events`.
pub fn persist(track: StoredTrack) {
    let Some(store) = local() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let mut track = track;
        let before = track.sync;
        track.sync = before.after_edit();
        if let Err(err) = store.put(&track).await {
            crate::tracks::toast_error(
                &track.name,
                "non enregistrée",
                Some(&format!("Le navigateur a refusé l’enregistrement ({err}).")),
            );
            return;
        }
        if track.sync != before {
            crate::sync::emit_track(crate::sync::TrackEvent::Status {
                id: track.id.clone(),
                sync: track.sync,
                snapshot_ms: None,
                server_ms: None,
            });
        }
        if track.sync == pyren3d_terrain::SyncStatus::PendingSync && account::can_sync_now() {
            crate::sync::push_track(track).await;
        }
    });
}

/// Deletes a track. One that may exist on the server is deleted there first
/// (a failure leaves it in place and in the panel); a local import only in
/// the browser.
pub fn remove(id: String, sync: pyren3d_terrain::SyncStatus) {
    let Some(store) = local() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        if sync != pyren3d_terrain::SyncStatus::Local {
            if let Err(failure) = backend::remove("tracks", &id).await {
                account::report_failure(&failure);
                crate::tracks::toast_error(
                    "Trace",
                    "non supprimée",
                    Some("La suppression dans votre espace en ligne a échoué : la trace reste en place. Réessayez avec une connexion."),
                );
                if let Ok(Some(track)) = store.get(&id).await {
                    crate::sync::emit_track(crate::sync::TrackEvent::Upsert(track));
                }
                return;
            }
        }
        if let Err(err) = store.delete(&id).await {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "{}: delete {id}: {err}",
                store.label()
            )));
        }
    });
}
