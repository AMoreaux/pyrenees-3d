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
//! With an account (US-13) [`SupabasePhotoStore`] is the source of truth:
//! rows in `public.photos`, files in the private `photos` bucket under
//! `<uid>/…`. IndexedDB stays the offline cache and holds the local imports;
//! `sync.rs` decides when records move between the two.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Array, Promise};
use pyren3d_terrain::{
    parse_timestamp_ms, path_in_owner_folder, AuthFailure, StoredPhoto, STORE_PHOTOS,
    STORE_PHOTO_FILES, STORE_PHOTO_THUMBS,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, IdbDatabase, IdbTransaction, IdbTransactionMode};

use crate::store::{request_done, StoreFuture};
use crate::{account, backend};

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
    /// One record, when stored.
    fn get(&self, id: &str) -> StoreFuture<'_, Option<StoredPhoto>> {
        let id = id.to_string();
        Box::pin(async move { Ok(self.load_all().await?.into_iter().find(|p| p.id == id)) })
    }
    /// The thumbnail alone, when stored.
    fn load_thumb(&self, id: &str) -> StoreFuture<'_, Option<Blob>>;
    /// Writes the thumbnail and/or the original without touching metadata:
    /// the cache of a photo pulled from the account.
    fn put_files(
        &self,
        id: &str,
        thumb: Option<&Blob>,
        original: Option<&Blob>,
    ) -> StoreFuture<'_, ()>;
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

    fn get(&self, id: &str) -> StoreFuture<'_, Option<StoredPhoto>> {
        let id = id.to_string();
        Box::pin(async move {
            let tx = self.tx(&[STORE_PHOTOS], IdbTransactionMode::Readonly)?;
            let request = store_of(&tx, STORE_PHOTOS)?
                .get(&JsValue::from_str(&id))
                .map_err(|err| format!("IndexedDB get: {err:?}"))?;
            Ok(request_done(&request)
                .await?
                .as_string()
                .and_then(|json| StoredPhoto::from_json(&json)))
        })
    }

    fn load_thumb(&self, id: &str) -> StoreFuture<'_, Option<Blob>> {
        let id = id.to_string();
        Box::pin(async move {
            let tx = self.tx(&[STORE_PHOTO_THUMBS], IdbTransactionMode::Readonly)?;
            let request = store_of(&tx, STORE_PHOTO_THUMBS)?
                .get(&JsValue::from_str(&id))
                .map_err(|err| format!("IndexedDB get: {err:?}"))?;
            Ok(request_done(&request).await?.dyn_into::<Blob>().ok())
        })
    }

    fn put_files(
        &self,
        id: &str,
        thumb: Option<&Blob>,
        original: Option<&Blob>,
    ) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        let thumb = thumb.cloned();
        let original = original.cloned();
        Box::pin(async move {
            let tx = self.tx(
                &[STORE_PHOTO_THUMBS, STORE_PHOTO_FILES],
                IdbTransactionMode::Readwrite,
            )?;
            let key = JsValue::from_str(&id);
            if let Some(thumb) = &thumb {
                store_of(&tx, STORE_PHOTO_THUMBS)?
                    .put_with_key(thumb, &key)
                    .map_err(|err| format!("IndexedDB put thumb: {err:?}"))?;
            }
            if let Some(original) = &original {
                store_of(&tx, STORE_PHOTO_FILES)?
                    .put_with_key(original, &key)
                    .map_err(|err| format!("IndexedDB put file: {err:?}"))?;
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

    fn load_thumb(&self, id: &str) -> StoreFuture<'_, Option<Blob>> {
        let id = id.to_string();
        Box::pin(async move {
            Ok(self
                .photos
                .borrow()
                .iter()
                .find(|(p, _)| p.id == id)
                .and_then(|(_, blobs)| blobs.as_ref().map(|b| b.thumb.clone())))
        })
    }

    fn put_files(
        &self,
        id: &str,
        thumb: Option<&Blob>,
        original: Option<&Blob>,
    ) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        let thumb = thumb.cloned();
        let original = original.cloned();
        Box::pin(async move {
            let mut photos = self.photos.borrow_mut();
            if let Some((_, blobs)) = photos.iter_mut().find(|(p, _)| p.id == id) {
                // The memory store keeps both files together or neither.
                if let (Some(thumb), Some(original)) = (
                    thumb.or_else(|| blobs.as_ref().map(|b| b.thumb.clone())),
                    original.or_else(|| blobs.as_ref().map(|b| b.original.clone())),
                ) {
                    *blobs = Some(PhotoBlobs { original, thumb });
                }
            }
            Ok(())
        })
    }
}

/// `public.photos` and the private `photos` bucket, through the session of
/// the bridge. RLS limits rows and objects to the owner: every path starts
/// with `<owner>/`, which the migration also checks.
pub struct SupabasePhotoStore {
    pub owner: String,
}

fn failure_text(failure: AuthFailure) -> String {
    failure.message
}

impl SupabasePhotoStore {
    /// Uploads the files (when given), then upserts the row. Answers with the
    /// server's `updated_at` (ms). The files go first: a row never points at
    /// a file that is not there.
    pub async fn push(
        &self,
        photo: &StoredPhoto,
        blobs: Option<&PhotoBlobs>,
    ) -> Result<f64, AuthFailure> {
        let row = photo.to_supabase_row(&self.owner);
        let thumb_path = row.thumb_path.clone().unwrap_or_default();
        if !path_in_owner_folder(&self.owner, &row.storage_path)
            || !path_in_owner_folder(&self.owner, &thumb_path)
        {
            return Err(AuthFailure {
                message: "chemin hors du dossier du compte".into(),
                ..Default::default()
            });
        }
        if let Some(blobs) = blobs {
            backend::upload(&row.storage_path, &blobs.original, &row.mime_type).await?;
            backend::upload(&thumb_path, &blobs.thumb, "image/jpeg").await?;
        }
        let value = serde_json::to_value(&row).map_err(|err| AuthFailure {
            message: err.to_string(),
            ..Default::default()
        })?;
        let stored = backend::upsert("photos", &value).await?;
        Ok(stored
            .get("updated_at")
            .and_then(|v| v.as_str())
            .and_then(parse_timestamp_ms)
            .unwrap_or_else(js_sys::Date::now))
    }

    /// The raw rows, newest first.
    pub async fn rows(&self) -> Result<Vec<serde_json::Value>, AuthFailure> {
        backend::select("photos").await
    }

    /// Row first, then the two files (a leftover file is harmless, a row
    /// without its files is not).
    pub async fn delete_photo(&self, photo: &StoredPhoto) -> Result<(), AuthFailure> {
        backend::remove("photos", &photo.id).await?;
        let row = photo.to_supabase_row(&self.owner);
        let mut paths = vec![row.storage_path];
        paths.extend(row.thumb_path);
        // Best effort: the row is gone, a failed cleanup is not an error.
        let _ = backend::remove_objects(&paths).await;
        Ok(())
    }
}

impl PhotoStore for SupabasePhotoStore {
    fn label(&self) -> &'static str {
        "Supabase"
    }

    fn load_all(&self) -> StoreFuture<'_, Vec<StoredPhoto>> {
        Box::pin(async move {
            let rows = self.rows().await.map_err(failure_text)?;
            Ok(rows
                .iter()
                .filter_map(StoredPhoto::from_server_row)
                .collect())
        })
    }

    fn load_thumbs(&self) -> StoreFuture<'_, Vec<(String, Blob)>> {
        Box::pin(async move {
            let photos = self.load_all().await?;
            let mut out = Vec::new();
            for photo in photos {
                if let Some(blob) = self.load_thumb(&photo.id).await? {
                    out.push((photo.id, blob));
                }
            }
            Ok(out)
        })
    }

    fn load_original(&self, id: &str) -> StoreFuture<'_, Option<Blob>> {
        let id = id.to_string();
        Box::pin(async move { self.download(&id, false).await })
    }

    fn put(&self, photo: &StoredPhoto, blobs: Option<&PhotoBlobs>) -> StoreFuture<'_, ()> {
        let photo = photo.clone();
        let blobs = blobs.cloned();
        Box::pin(async move {
            self.push(&photo, blobs.as_ref())
                .await
                .map(|_| ())
                .map_err(failure_text)
        })
    }

    fn delete(&self, id: &str) -> StoreFuture<'_, ()> {
        let id = id.to_string();
        Box::pin(async move {
            let row = backend::select_one("photos", &id)
                .await
                .map_err(failure_text)?;
            match row.as_ref().and_then(StoredPhoto::from_server_row) {
                Some(photo) => self.delete_photo(&photo).await.map_err(failure_text),
                None => Ok(()),
            }
        })
    }

    fn load_thumb(&self, id: &str) -> StoreFuture<'_, Option<Blob>> {
        let id = id.to_string();
        Box::pin(async move { self.download(&id, true).await })
    }

    fn put_files(
        &self,
        _id: &str,
        _thumb: Option<&Blob>,
        _original: Option<&Blob>,
    ) -> StoreFuture<'_, ()> {
        Box::pin(async { Err("écriture des fichiers : utiliser put".to_string()) })
    }
}

impl SupabasePhotoStore {
    /// The thumbnail or the original of one photo, `None` when the row or
    /// the file is not there.
    async fn download(&self, id: &str, thumb: bool) -> Result<Option<Blob>, String> {
        let row = backend::select_one("photos", id)
            .await
            .map_err(failure_text)?;
        let key = if thumb { "thumb_path" } else { "storage_path" };
        let Some(path) = row
            .as_ref()
            .and_then(|r| r.get(key))
            .and_then(|p| p.as_str())
            .filter(|p| path_in_owner_folder(&self.owner, p))
        else {
            return Ok(None);
        };
        backend::download(path)
            .await
            .map(Some)
            .map_err(failure_text)
    }
}

thread_local! {
    static STORE: RefCell<Option<Rc<dyn PhotoStore>>> = const { RefCell::new(None) };
}

pub fn set_store(store: Rc<dyn PhotoStore>) {
    STORE.with(|slot| *slot.borrow_mut() = Some(store));
}

/// The browser store (IndexedDB, or memory when the browser refuses it).
pub(crate) fn local() -> Option<Rc<dyn PhotoStore>> {
    STORE.with(|slot| slot.borrow().clone())
}

pub async fn load_all() -> Result<Vec<StoredPhoto>, String> {
    local().ok_or("no photo store")?.load_all().await
}

pub async fn load_thumbs() -> Result<Vec<(String, Blob)>, String> {
    local().ok_or("no photo store")?.load_thumbs().await
}

/// The original for the card: the browser copy first; a photo pulled from
/// the account has none until it is opened, so it is downloaded from the
/// private bucket then and cached.
pub async fn load_original(id: &str) -> Result<Option<Blob>, String> {
    let store = local().ok_or("no photo store")?;
    if let Some(blob) = store.load_original(id).await? {
        return Ok(Some(blob));
    }
    let Some(owner) = account::owner() else {
        return Ok(None);
    };
    if !account::can_sync_now() {
        return Ok(None);
    }
    let remote = SupabasePhotoStore { owner };
    let blob = remote.load_original(id).await?;
    if let Some(blob) = &blob {
        let _ = store.put_files(id, None, Some(blob)).await;
    }
    Ok(blob)
}

/// Caches a change in the browser and, signed in and online, sends it to the
/// account in the background (files included for a photo that was never
/// uploaded). A failure becomes a notification. See
/// [`crate::store::persist`] for the status rules.
pub fn persist(photo: StoredPhoto, blobs: Option<PhotoBlobs>) {
    let Some(store) = local() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let mut photo = photo;
        let before = photo.sync;
        photo.sync = before.after_edit();
        if let Err(err) = store.put(&photo, blobs.as_ref()).await {
            crate::tracks::toast_error(
                &photo.file_name,
                "non enregistrée",
                Some(&format!(
                    "Le navigateur a refusé l’enregistrement ({err}). La photo reste visible jusqu’à la fermeture de l’onglet."
                )),
            );
            return;
        }
        if photo.sync != before {
            crate::sync::emit_photo(crate::sync::PhotoEvent::Status {
                id: photo.id.clone(),
                sync: photo.sync,
                snapshot_ms: None,
                server_ms: None,
            });
        }
        if photo.sync == pyren3d_terrain::SyncStatus::PendingSync && account::can_sync_now() {
            let with_files = blobs.is_some() || before == pyren3d_terrain::SyncStatus::SyncError;
            crate::sync::push_photo(photo, with_files).await;
        }
    });
}

/// Deletes a photo. One that may exist on the server is deleted there first
/// (row, then files); a local import only in the browser.
pub fn remove(photo: StoredPhoto) {
    let Some(store) = local() else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        let id = photo.id.clone();
        if photo.sync != pyren3d_terrain::SyncStatus::Local {
            let Some(owner) = account::owner() else {
                return;
            };
            if let Err(failure) = (SupabasePhotoStore { owner }).delete_photo(&photo).await {
                account::report_failure(&failure);
                crate::tracks::toast_error(
                    &photo.file_name,
                    "non supprimée",
                    Some("La suppression dans votre espace en ligne a échoué : la photo reste en place. Réessayez avec une connexion."),
                );
                if let Ok(Some(kept)) = store.get(&id).await {
                    crate::sync::emit_photo(crate::sync::PhotoEvent::Upsert(kept));
                }
                return;
            }
        }
        if let Err(err) = store.delete(&id).await {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "{}: delete photo {id}: {err}",
                store.label()
            )));
        }
    });
}
