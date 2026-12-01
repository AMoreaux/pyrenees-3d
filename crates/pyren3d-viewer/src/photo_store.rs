//! Where imported photos are kept (US-10).
//!
//! [`PhotoStore`] is the storage seam, like [`crate::store::TrackStore`].
//! [`IndexedDbPhotoStore`] writes three object stores of the `pyren3d`
//! database, all keyed by the photo UUID:
//!
//! | store | value |
//! | --- | --- |
//! | `photos` | the [`StoredPhoto`] JSON (metadata, sync status) |
//! | `photo_thumbs` | the ~320 px JPEG thumbnail, a `Blob` |
//! | `photo_files` | the original file, a `Blob` |
//!
//! Metadata, thumbnail and original are written in one transaction, so a
//! photo is never half stored. The panel only needs metadata and thumbnails
//! at load; the original is read when the photo card opens.
//!
//! [`SupabasePhotoStore`] marks the US-13 seam: unwired, no network call.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Array, Promise};
use pyren3d_terrain::{StoredPhoto, STORE_PHOTOS, STORE_PHOTO_FILES, STORE_PHOTO_THUMBS};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, IdbDatabase, IdbTransaction, IdbTransactionMode};

use crate::store::{request_done, StoreFuture, SUPABASE_PUBLISHABLE_KEY, SUPABASE_URL};

/// The image files of one photo.
#[derive(Clone)]
pub struct PhotoBlobs {
    pub original: Blob,
    pub thumb: Blob,
}

/// Asynchronous photo storage. Records are whole; the viewer owns ordering.
pub trait PhotoStore {
    /// Short label for logs.
    fn label(&self) -> &'static str;
    /// Every readable record. Records from another schema version are skipped.
    fn load_all(&self) -> StoreFuture<'_, Vec<StoredPhoto>>;
    /// `(id, thumbnail)` of every stored photo.
    fn load_thumbs(&self) -> StoreFuture<'_, Vec<(String, Blob)>>;
    /// The original file, when stored.
    fn load_original(&self, id: &str) -> StoreFuture<'_, Option<Blob>>;
    /// Inserts or replaces the metadata; with `blobs`, the files too, in the
    /// same transaction.
    fn put(&self, photo: &StoredPhoto, blobs: Option<&PhotoBlobs>) -> StoreFuture<'_, ()>;
    /// Removes metadata, thumbnail and original.
    fn delete(&self, id: &str) -> StoreFuture<'_, ()>;
}

pub struct IndexedDbPhotoStore {
    db: IdbDatabase,
}

impl IndexedDbPhotoStore {
    pub fn new(db: IdbDatabase) -> Self {
        Self { db }
    }

    fn tx(&self, names: &[&str], mode: IdbTransactionMode) -> Result<IdbTransaction, String> {
        let list = Array::new();
        for name in names {
            list.push(&JsValue::from_str(name));
        }
        self.db
            .transaction_with_str_sequence_and_mode(&list, mode)
            .map_err(|err| format!("IndexedDB transaction: {err:?}"))
    }
}

fn store_of(tx: &IdbTransaction, name: &str) -> Result<web_sys::IdbObjectStore, String> {
    tx.object_store(name)
        .map_err(|err| format!("IndexedDB store {name}: {err:?}"))
}

/// Resolves when the transaction commits, rejects when it fails or aborts.
async fn transaction_done(tx: &IdbTransaction) -> Result<(), String> {
    let tx = tx.clone();
    let promise = Promise::new(&mut |resolve, reject| {
        let ok = Closure::once_into_js(move |_event: web_sys::Event| {
            let _ = resolve.call0(&JsValue::NULL);
        });
        let failed = tx.clone();
        let reject_error = reject.clone();
        let err = Closure::once_into_js(move |_event: web_sys::Event| {
            let reason = failed
                .error()
                .map(|error| error.message())
                .unwrap_or_else(|| "IndexedDB transaction failed".to_string());
            let _ = reject_error.call1(&JsValue::NULL, &JsValue::from_str(&reason));
        });
        let aborted = Closure::once_into_js(move |_event: web_sys::Event| {
            let _ = reject.call1(
                &JsValue::NULL,
                &JsValue::from_str("transaction annulée (espace insuffisant ?)"),
            );
        });
        tx.set_oncomplete(Some(ok.unchecked_ref()));
        tx.set_onerror(Some(err.unchecked_ref()));
        tx.set_onabort(Some(aborted.unchecked_ref()));
    });
    JsFuture::from(promise)
        .await
        .map(|_| ())
        .map_err(|err| err.as_string().unwrap_or_else(|| format!("{err:?}")))
}

impl PhotoStore for IndexedDbPhotoStore {
    fn label(&self) -> &'static str {
        "IndexedDB"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredPhoto>> {
        Box::pin(async move {
            let tx = self.tx(&[STORE_PHOTOS], IdbTransactionMode::Readonly)?;
            let request = store_of(&tx, STORE_PHOTOS)?
                .get_all()
                .map_err(|err| format!("IndexedDB getAll: {err:?}"))?;
            let values: Array = request_done(&request).await?.unchecked_into();
            Ok(values
                .iter()
                .filter_map(|value| value.as_string())
                .filter_map(|json| StoredPhoto::from_json(&json))
                .collect())
        })
    }

    fn load_thumbs(&self) -> StoreFuture<'_, Vec<(String, Blob)>> {
        Box::pin(async move {
            let tx = self.tx(&[STORE_PHOTO_THUMBS], IdbTransactionMode::Readonly)?;
            let store = store_of(&tx, STORE_PHOTO_THUMBS)?;
            let keys = store
                .get_all_keys()
                .map_err(|err| format!("IndexedDB getAllKeys: {err:?}"))?;
            let values = store
                .get_all()
                .map_err(|err| format!("IndexedDB getAll: {err:?}"))?;
            let keys: Array = request_done(&keys).await?.unchecked_into();
            let values: Array = request_done(&values).await?.unchecked_into();
            Ok(keys
                .iter()
                .zip(values.iter())
                .filter_map(|(key, value)| Some((key.as_string()?, value.dyn_into::<Blob>().ok()?)))
                .collect())
        })
    }

    fn load_original(&self, id: &str) -> StoreFuture<'_, Option<Blob>> {
        let id = id.to_string();
        Box::pin(async move {
            let tx = self.tx(&[STORE_PHOTO_FILES], IdbTransactionMode::Readonly)?;
            let request = store_of(&tx, STORE_PHOTO_FILES)?
                .get(&JsValue::from_str(&id))
                .map_err(|err| format!("IndexedDB get: {err:?}"))?;
            Ok(request_done(&request).await?.dyn_into::<Blob>().ok())
        })
    }

    fn put(&self, photo: &StoredPhoto, blobs: Option<&PhotoBlobs>) -> StoreFuture<'_, ()> {
        let id = photo.id.clone();
        let json = photo.to_json();
        let blobs = blobs.cloned();
        Box::pin(async move {
            let names: &[&str] = if blobs.is_some() {
                &[STORE_PHOTOS, STORE_PHOTO_THUMBS, STORE_PHOTO_FILES]
            } else {
                &[STORE_PHOTOS]
            };
            let tx = self.tx(names, IdbTransactionMode::Readwrite)?;
            let key = JsValue::from_str(&id);
            store_of(&tx, STORE_PHOTOS)?
                .put_with_key(&JsValue::from_str(&json), &key)
                .map_err(|err| format!("IndexedDB put: {err:?}"))?;
            if let Some(blobs) = &blobs {
                store_of(&tx, STORE_PHOTO_THUMBS)?
                    .put_with_key(&blobs.thumb, &key)
                    .map_err(|err| format!("IndexedDB put thumb: {err:?}"))?;
                store_of(&tx, STORE_PHOTO_FILES)?
                    .put_with_key(&blobs.original, &key)
                    .map_err(|err| format!("IndexedDB put file: {err:?}"))?;
            }
            transaction_done(&tx).await
        })
    }

    fn delete(&self, id: &str) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        Box::pin(async move {
            let tx = self.tx(
                &[STORE_PHOTOS, STORE_PHOTO_THUMBS, STORE_PHOTO_FILES],
                IdbTransactionMode::Readwrite,
            )?;
            let key = JsValue::from_str(&id);
            for name in [STORE_PHOTOS, STORE_PHOTO_THUMBS, STORE_PHOTO_FILES] {
                store_of(&tx, name)?
                    .delete(&key)
                    .map_err(|err| format!("IndexedDB delete: {err:?}"))?;
            }
            transaction_done(&tx).await
        })
    }
}

/// Session-only store used when IndexedDB cannot be opened.
#[derive(Default)]
pub struct MemoryPhotoStore {
    photos: RefCell<Vec<(StoredPhoto, Option<PhotoBlobs>)>>,
}

impl PhotoStore for MemoryPhotoStore {
    fn label(&self) -> &'static str {
        "mémoire"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredPhoto>> {
        Box::pin(async move {
            Ok(self
                .photos
                .borrow()
                .iter()
                .map(|(p, _)| p.clone())
                .collect())
        })
    }

    fn load_thumbs(&self) -> StoreFuture<'_, Vec<(String, Blob)>> {
        Box::pin(async move {
            Ok(self
                .photos
                .borrow()
                .iter()
                .filter_map(|(p, blobs)| Some((p.id.clone(), blobs.as_ref()?.thumb.clone())))
                .collect())
        })
    }

    fn load_original(&self, id: &str) -> StoreFuture<'_, Option<Blob>> {
        let id = id.to_string();
        Box::pin(async move {
            Ok(self
                .photos
                .borrow()
                .iter()
                .find(|(p, _)| p.id == id)
                .and_then(|(_, blobs)| blobs.as_ref().map(|b| b.original.clone())))
        })
    }

    fn put(&self, photo: &StoredPhoto, blobs: Option<&PhotoBlobs>) -> StoreFuture<'_, ()> {
        let photo = photo.clone();
        let blobs = blobs.cloned();
        Box::pin(async move {
            let mut photos = self.photos.borrow_mut();
            let kept = photos
                .iter()
                .position(|(p, _)| p.id == photo.id)
                .map(|i| photos.remove(i).1);
            photos.push((photo, blobs.or_else(|| kept.flatten())));
            Ok(())
        })
    }

    fn delete(&self, id: &str) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        Box::pin(async move {
            self.photos.borrow_mut().retain(|(p, _)| p.id != id);
            Ok(())
        })
    }
}

#[allow(dead_code)]
impl SupabasePhotoStore {
    /// Adapter for the project of `store.rs`, without a session. Not called.
    pub fn for_project(session_jwt: Option<String>) -> Self {
        Self {
            url: SUPABASE_URL.to_owned(),
            publishable_key: SUPABASE_PUBLISHABLE_KEY.to_owned(),
            session_jwt,
        }
    }
}

/// Supabase adapter for US-13. **Not wired**: nothing constructs it, it holds
/// no session, and every method returns an error without touching the
/// network. It reuses the public project URL and publishable key of
/// `store.rs`; no secret key ever goes in the front end.
///
/// When US-13 lands, with the user's session JWT in `Authorization: Bearer …`
/// (RLS limits every row and every object to `owner = auth.uid()`):
/// - `load_all`: `GET {url}/rest/v1/photos?select=*&order=created_at.desc`,
///   rows mapped back to [`StoredPhoto`] with `sync = Synced`.
/// - `load_thumbs` / `load_original`: `GET {url}/storage/v1/object/photos/{thumb_path | storage_path}`
///   (private bucket: authenticated, or signed URLs).
/// - `put`: upload the files first,
///   `POST {url}/storage/v1/object/photos/{owner}/{id}.jpg` and
///   `…/{owner}/{id}_thumb.jpg`, then upsert
///   [`StoredPhoto::to_supabase_row`] with `POST {url}/rest/v1/photos` and
///   `Prefer: resolution=merge-duplicates`. On success the IndexedDB copy is
///   rewritten with `sync = Synced`, on failure with `SyncError`.
/// - `delete`: `DELETE {url}/rest/v1/photos?id=eq.{id}` and the two objects.
/// - Local photos (`sync = Local`) are offered for upload after sign-in.
///
/// US-14 (Google Photos) writes the same rows with `source = 'google_photos'`.
#[allow(dead_code)]
pub struct SupabasePhotoStore {
    pub url: String,
    pub publishable_key: String,
    pub session_jwt: Option<String>,
}

#[allow(dead_code)]
const SUPABASE_NOT_WIRED: &str = "Supabase n’est pas encore branché (US-13).";

impl PhotoStore for SupabasePhotoStore {
    fn label(&self) -> &'static str {
        "Supabase"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredPhoto>> {
        // TODO(US-13): GET /rest/v1/photos with the session JWT.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }

    fn load_thumbs(&self) -> StoreFuture<'_, Vec<(String, Blob)>> {
        // TODO(US-13): GET /storage/v1/object/photos/{thumb_path}.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }

    fn load_original(&self, _id: &str) -> StoreFuture<'_, Option<Blob>> {
        // TODO(US-13): GET /storage/v1/object/photos/{storage_path}.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }

    fn put(&self, _photo: &StoredPhoto, _blobs: Option<&PhotoBlobs>) -> StoreFuture<'_, ()> {
        // TODO(US-13): upload both files, then upsert `to_supabase_row()`.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }

    fn delete(&self, _id: &str) -> StoreFuture<'_, ()> {
        // TODO(US-13): DELETE the row and both objects.
        Box::pin(async { Err(SUPABASE_NOT_WIRED.to_string()) })
    }
}

thread_local! {
    static STORE: RefCell<Option<Rc<dyn PhotoStore>>> = const { RefCell::new(None) };
}

pub fn set_store(store: Rc<dyn PhotoStore>) {
    STORE.with(|slot| *slot.borrow_mut() = Some(store));
}

fn current() -> Option<Rc<dyn PhotoStore>> {
    STORE.with(|slot| slot.borrow().clone())
}

pub async fn load_all() -> Result<Vec<StoredPhoto>, String> {
    current().ok_or("no photo store")?.load_all().await
}

pub async fn load_thumbs() -> Result<Vec<(String, Blob)>, String> {
    current().ok_or("no photo store")?.load_thumbs().await
}

pub async fn load_original(id: &str) -> Result<Option<Blob>, String> {
    current().ok_or("no photo store")?.load_original(id).await
}

/// Writes in the background; a failure becomes an error notification.
pub fn persist(photo: StoredPhoto, blobs: Option<PhotoBlobs>) {
    let Some(store) = current() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = store.put(&photo, blobs.as_ref()).await {
            crate::tracks::toast_error(
                &photo.file_name,
                "non enregistrée",
                Some(&format!(
                    "Le navigateur a refusé l’enregistrement ({err}). La photo reste visible jusqu’à la fermeture de l’onglet."
                )),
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
                "{}: delete photo {id}: {err}",
                store.label()
            )));
        }
    });
}
