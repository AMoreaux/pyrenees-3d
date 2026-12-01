//! Where imported tracks are kept (US-11).
//!
//! [`TrackStore`] is the storage seam. Today the viewer opens
//! [`IndexedDbStore`] (database `pyren3d`, object store `tracks`, key = track
//! UUID, value = the [`StoredTrack`] JSON) and falls back to [`MemoryStore`]
//! when the browser refuses IndexedDB (some private windows). Every track is
//! [`pyren3d_terrain::SyncStatus::Local`].
//!
//! Supabase becomes the source of truth with the account (US-13); IndexedDB
//! then stays as the offline cache. [`SupabaseTrackStore`] marks that seam:
//! it is not constructed anywhere and makes no network call.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use js_sys::{Array, Promise};
use pyren3d_terrain::StoredTrack;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbOpenDbRequest, IdbRequest, IdbTransactionMode};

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
}

const DB_NAME: &str = "pyren3d";
const DB_VERSION: u32 = 1;
const TRACKS: &str = "tracks";

pub struct IndexedDbStore {
    db: IdbDatabase,
}

impl IndexedDbStore {
    pub async fn open() -> Result<Self, String> {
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
            if !db.object_store_names().contains(TRACKS) {
                let _ = db.create_object_store(TRACKS);
            }
        });
        request.set_onupgradeneeded(Some(upgrade.unchecked_ref()));
        let db = request_done(&request)
            .await?
            .dyn_into::<IdbDatabase>()
            .map_err(|_| "IndexedDB open returned no database".to_string())?;
        Ok(Self { db })
    }

    fn store(&self, mode: IdbTransactionMode) -> Result<web_sys::IdbObjectStore, String> {
        self.db
            .transaction_with_str_and_mode(TRACKS, mode)
            .and_then(|tx| tx.object_store(TRACKS))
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
}

/// Resolves with `request.result` on `success`, rejects on `error`.
async fn request_done(request: &IdbRequest) -> Result<JsValue, String> {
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

/// Supabase project for the adapter (US-13). Both values are public: the
/// publishable key only grants what RLS allows to the signed-in user. Never put
/// a `service_role` or secret key in the front end.
#[allow(dead_code)]
pub const SUPABASE_URL: &str = "https://qhqeihwpukhviwmrvhll.supabase.co";
#[allow(dead_code)]
pub const SUPABASE_PUBLISHABLE_KEY: &str = "sb_publishable_e84iAz6fItzq06JNIUw2ag_Nu2gGsxl";

#[allow(dead_code)]
impl SupabaseTrackStore {
    /// Adapter for the project above, without a session. Not called yet.
    pub fn for_project(session_jwt: Option<String>) -> Self {
        Self {
            url: SUPABASE_URL.to_owned(),
            publishable_key: SUPABASE_PUBLISHABLE_KEY.to_owned(),
            session_jwt,
        }
    }
}

/// Supabase adapter for US-13. **Not wired**: nothing constructs it, it holds
/// no session, and every method returns an error without touching the network.
///
/// When US-13 lands:
/// - `url` is the project URL and `publishable_key` the publishable (anon)
///   key, the only key allowed in the front end; requests carry the user's
///   session JWT in `Authorization: Bearer …`. RLS on `public.tracks`
///   restricts every row to `owner = auth.uid()`.
/// - `load_all`: `GET {url}/rest/v1/tracks?select=*&order=created_at.desc`,
///   then map rows back to [`StoredTrack`] with `sync = Synced`.
/// - `put`: `POST {url}/rest/v1/tracks` with
///   `Prefer: resolution=merge-duplicates` and the body
///   [`StoredTrack::to_supabase_row`]; on success the IndexedDB copy is
///   rewritten with `sync = Synced`, on failure with `SyncError`.
/// - `delete`: `DELETE {url}/rest/v1/tracks?id=eq.{id}`.
/// - Local tracks (`sync = Local`) are offered for upload after sign-in; the
///   viewer then reads through a cache store that writes IndexedDB first.
#[allow(dead_code)]
pub struct SupabaseTrackStore {
    pub url: String,
    pub publishable_key: String,
    pub session_jwt: Option<String>,
}

#[allow(dead_code)]
const SUPABASE_NOT_WIRED: &str = "Supabase n’est pas encore branché (US-13).";

impl TrackStore for SupabaseTrackStore {
    fn label(&self) -> &'static str {
        "Supabase"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredTrack>> {
        // TODO(US-13): GET /rest/v1/tracks with the session JWT.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }

    fn put(&self, _track: &StoredTrack) -> StoreFuture<'_, ()> {
        // TODO(US-13): upsert `to_supabase_row()` into public.tracks.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }

    fn delete(&self, _id: &str) -> StoreFuture<'_, ()> {
        // TODO(US-13): DELETE /rest/v1/tracks?id=eq.{id}.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }
}

thread_local! {
    static STORE: RefCell<Option<Rc<dyn TrackStore>>> = const { RefCell::new(None) };
}

/// Opens IndexedDB, or the memory fallback. Returns whether storage persists.
pub async fn open() -> bool {
    let (store, persistent): (Rc<dyn TrackStore>, bool) = match IndexedDbStore::open().await {
        Ok(store) => (Rc::new(store), true),
        Err(err) => {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "IndexedDB unavailable, tracks are kept for this session only: {err}"
            )));
            (Rc::new(MemoryStore::default()), false)
        }
    };
    STORE.with(|slot| *slot.borrow_mut() = Some(store));
    persistent
}

fn current() -> Option<Rc<dyn TrackStore>> {
    STORE.with(|slot| slot.borrow().clone())
}

pub async fn load_all() -> Result<Vec<StoredTrack>, String> {
    let store = current().ok_or("no track store")?;
    store.load_all().await
}

/// Writes in the background; a failure becomes an error notification.
pub fn persist(track: StoredTrack) {
    let Some(store) = current() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = store.put(&track).await {
            crate::tracks::toast_error(
                &track.name,
                "non enregistrée",
                Some(&format!("Le navigateur a refusé l’enregistrement ({err}).")),
            );
        }
    });
}

pub fn remove(id: String) {
    let Some(store) = current() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = store.delete(&id).await {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "{}: delete {id}: {err}",
                store.label()
            )));
        }
    });
}
