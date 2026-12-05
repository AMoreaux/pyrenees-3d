//! Rust side of the supabase-js bridge (`auth.js`, US-13).
//!
//! The JavaScript functions return JSON text (`{"ok":true,"data":…}` or the
//! failure shape of [`AuthFailure`]); this module parses it and gives the
//! rest of the viewer plain `Result`s. The project URL and the publishable
//! key live in `store.rs` and are passed to the bridge: one source of truth,
//! and never a secret key.

use pyren3d_terrain::AuthFailure;
use serde_json::Value;
use wasm_bindgen::prelude::*;
use web_sys::Blob;

use crate::store::{SUPABASE_PUBLISHABLE_KEY, SUPABASE_URL};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = init, catch)]
    async fn js_init(url: &str, key: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = session, catch)]
    async fn js_session() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = onAuth, catch)]
    fn js_on_auth(callback: &js_sys::Function) -> Result<(), JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = requestOtp, catch)]
    async fn js_request_otp(options: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = completeLink, catch)]
    async fn js_complete_link(payload: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = signOut, catch)]
    async fn js_sign_out() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = ping, catch)]
    async fn js_ping(url: &str, key: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = select, catch)]
    async fn js_select(table: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = selectOne, catch)]
    async fn js_select_one(table: &str, id: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = upsert, catch)]
    async fn js_upsert(table: &str, row: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = remove, catch)]
    async fn js_remove(table: &str, id: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = upload, catch)]
    async fn js_upload(path: &str, blob: &Blob, content_type: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = download, catch)]
    async fn js_download(path: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dBackend, js_name = removeObjects, catch)]
    async fn js_remove_objects(paths: &js_sys::Array) -> Result<JsValue, JsValue>;
}

pub type BackendResult<T> = Result<T, AuthFailure>;

/// What a thrown value says: the bridge throws `Error(<failure JSON>)`.
fn thrown(error: JsValue) -> AuthFailure {
    let message = js_sys::Reflect::get(&error, &"message".into())
        .ok()
        .and_then(|m| m.as_string())
        .or_else(|| error.as_string())
        .unwrap_or_default();
    if let Ok(failure) = serde_json::from_str::<AuthFailure>(&message) {
        return failure;
    }
    // `pyren3dBackend` missing: the script did not load, as if offline.
    let network = message.contains("pyren3dBackend")
        || message.to_lowercase().contains("failed to fetch")
        || message.to_lowercase().contains("networkerror");
    AuthFailure {
        message,
        network,
        ..Default::default()
    }
}

/// Parses `{"ok":…}`; `Ok` carries `data`.
pub(crate) fn parsed(reply: Result<JsValue, JsValue>) -> BackendResult<Value> {
    let text = reply.map_err(thrown)?.as_string().unwrap_or_default();
    let value: Value = serde_json::from_str(&text).map_err(|err| AuthFailure {
        message: format!("réponse illisible : {err}"),
        ..Default::default()
    })?;
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(value.get("data").cloned().unwrap_or(Value::Null))
    } else {
        Err(serde_json::from_value(value).unwrap_or_default())
    }
}

/// The signed-in user, as the bridge reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub uid: String,
    pub email: String,
}

fn session_from(data: &Value) -> Option<SessionInfo> {
    Some(SessionInfo {
        uid: data.get("uid")?.as_str()?.to_string(),
        email: data.get("email")?.as_str()?.to_string(),
    })
}

pub async fn init() -> BackendResult<()> {
    parsed(js_init(SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY).await).map(|_| ())
}

pub async fn session() -> BackendResult<Option<SessionInfo>> {
    parsed(js_session().await).map(|data| session_from(&data))
}

/// `callback` gets the JSON `{"event":…,"session":…}` of every auth change.
pub fn on_auth(callback: impl FnMut(String) + 'static) {
    let closure = Closure::<dyn FnMut(String)>::new(callback);
    let _ = js_on_auth(closure.as_ref().unchecked_ref());
    closure.forget();
}

pub async fn request_otp(options_json: &str) -> BackendResult<()> {
    parsed(js_request_otp(options_json).await).map(|_| ())
}

pub async fn complete_link(payload_json: &str) -> BackendResult<Option<SessionInfo>> {
    parsed(js_complete_link(payload_json).await).map(|data| session_from(&data))
}

pub async fn sign_out() -> BackendResult<()> {
    parsed(js_sign_out().await).map(|_| ())
}

pub async fn ping() -> BackendResult<()> {
    parsed(js_ping(SUPABASE_URL, SUPABASE_PUBLISHABLE_KEY).await).map(|_| ())
}

pub async fn select(table: &str) -> BackendResult<Vec<Value>> {
    parsed(js_select(table).await).map(|data| data.as_array().cloned().unwrap_or_default())
}

pub async fn select_one(table: &str, id: &str) -> BackendResult<Option<Value>> {
    parsed(js_select_one(table, id).await).map(|data| (!data.is_null()).then_some(data))
}

/// Inserts or updates by `id`; answers with the row as stored.
pub async fn upsert(table: &str, row: &Value) -> BackendResult<Value> {
    parsed(js_upsert(table, &row.to_string()).await)
}

pub async fn remove(table: &str, id: &str) -> BackendResult<()> {
    parsed(js_remove(table, id).await).map(|_| ())
}

pub async fn upload(path: &str, blob: &Blob, content_type: &str) -> BackendResult<()> {
    js_upload(path, blob, content_type)
        .await
        .map(|_| ())
        .map_err(thrown)
}

pub async fn download(path: &str) -> BackendResult<Blob> {
    js_download(path)
        .await
        .map_err(thrown)?
        .dyn_into::<Blob>()
        .map_err(|_| AuthFailure {
            message: "fichier illisible".into(),
            ..Default::default()
        })
}

pub async fn remove_objects(paths: &[String]) -> BackendResult<()> {
    let array = js_sys::Array::new();
    for path in paths {
        array.push(&JsValue::from_str(path));
    }
    parsed(js_remove_objects(&array).await).map(|_| ())
}
