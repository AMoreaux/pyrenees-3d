//! Page side of the personal photos (US-10): the file picker, the import
//! pipeline (checks, EXIF, thumbnail), the photo card, the pins, the
//! placement banner, and two dev hooks.
//!
//! Like `tracks` and `overlay`, this module never touches the app state. It
//! turns DOM events into [`PhotoAction`]s and finished imports that the next
//! frame consumes (`app_photos.rs`), and it paints markup it is handed.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use js_sys::{Promise, Uint8Array};
use pyren3d_terrain::{
    check_image_kind, check_photo_size, read_exif, route_file, ExifInfo, FileRoute, PanelTab,
    PhotoError, PhotoSource, StoredPhoto, SyncStatus, MAX_PHOTOS, PIN_ICON, STORED_PHOTO_VERSION,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, CanvasRenderingContext2d, Element, Event, HtmlCanvasElement, HtmlElement,
    HtmlInputElement, ImageBitmap, ImageBitmapOptions, ImageOrientation, MouseEvent,
};

use crate::photo_store::PhotoBlobs;
use crate::tracks::toast_error;

/// Thumbnail long edge in pixels, and JPEG quality.
const THUMB_EDGE_PX: f64 = 320.0;
const THUMB_QUALITY: f64 = 0.8;

/// A request from the page, handled by the next frame.
#[derive(Clone, Debug, PartialEq)]
pub enum PhotoAction {
    /// Panel row or summit thumbnail: opens the card.
    Open(String),
    /// Click on a pin: opens the card.
    Select(String),
    Close,
    Prev,
    Next,
    Tab(PanelTab),
    Menu(String),
    AskDelete(String),
    AskDeleteInCard,
    Delete(String),
    CancelRow,
    /// « Placer » / « Déplacer »: enters the placement mode.
    Place(String),
    CancelPlacement,
    /// The summit link of the card: opens that summit's card.
    OpenSummit(u64),
    /// Escape outside a text field: placement, else a prompt, else the card.
    Escape,
}

/// A photo that passed the checks, with its files, ready for the app.
pub struct ReadyPhoto {
    pub stored: StoredPhoto,
    pub exif: ExifInfo,
    pub blobs: PhotoBlobs,
    /// Files in the drop it came from.
    pub batch: usize,
}

thread_local! {
    static ACTIONS: RefCell<Vec<PhotoAction>> = const { RefCell::new(Vec::new()) };
    static READY: RefCell<Vec<ReadyPhoto>> = const { RefCell::new(Vec::new()) };
    static LOADED: RefCell<Option<Vec<StoredPhoto>>> = const { RefCell::new(None) };
    static THUMBS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static ORIGINALS: RefCell<Vec<(String, Option<String>)>> = const { RefCell::new(Vec::new()) };
    static PLACING: Cell<bool> = const { Cell::new(false) };
    static CARD_OPEN: Cell<bool> = const { Cell::new(false) };
    static STORED_COUNT: Cell<usize> = const { Cell::new(0) };
    static PENDING: Cell<usize> = const { Cell::new(0) };
    static POINTER: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
    static PHOTOS_JSON: RefCell<String> = RefCell::new(String::from("[]"));
}

pub fn push(action: PhotoAction) {
    ACTIONS.with(|queue| queue.borrow_mut().push(action));
}

pub fn take_actions() -> Vec<PhotoAction> {
    ACTIONS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

pub fn take_ready() -> Vec<ReadyPhoto> {
    READY.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

pub fn take_loaded() -> Option<Vec<StoredPhoto>> {
    LOADED.with(|slot| slot.borrow_mut().take())
}

/// A thumbnail URL for the next frame (photos pulled from the account).
pub fn queue_thumb(id: String, url: String) {
    THUMBS.with(|queue| queue.borrow_mut().push((id, url)));
}

pub fn take_thumbs() -> Vec<(String, String)> {
    THUMBS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

pub fn take_originals() -> Vec<(String, Option<String>)> {
    ORIGINALS.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

/// Keys and Escape need to know without asking the app.
pub fn set_flags(placing: bool, card_open: bool, stored: usize) {
    PLACING.with(|cell| cell.set(placing));
    CARD_OPEN.with(|cell| cell.set(card_open));
    STORED_COUNT.with(|cell| cell.set(stored));
}

pub fn placing() -> bool {
    PLACING.with(Cell::get)
}

pub fn card_open() -> bool {
    CARD_OPEN.with(Cell::get)
}

/// An import is done with its slot (consumed by the app, or failed).
pub fn release_slot() {
    PENDING.with(|cell| cell.set(cell.get().saturating_sub(1)));
}

fn reserve_slot() -> bool {
    let used = STORED_COUNT.with(Cell::get) + PENDING.with(Cell::get);
    if used >= MAX_PHOTOS {
        return false;
    }
    PENDING.with(|cell| cell.set(cell.get() + 1));
    true
}

pub fn set_pointer(at: Option<(f32, f32)>) {
    POINTER.with(|cell| cell.set(at));
}

pub fn pointer() -> Option<(f32, f32)> {
    POINTER.with(Cell::get)
}

pub fn set_photos_json(json: String) {
    PHOTOS_JSON.with(|slot| *slot.borrow_mut() = json);
}

fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|window| window.document())
}

fn element(id: &str) -> Option<Element> {
    document().and_then(|document| document.get_element_by_id(id))
}

fn set_hidden(el: &Element, hidden: bool) {
    if hidden && !el.has_attribute("hidden") {
        let _ = el.set_attribute("hidden", "");
    } else if !hidden && el.has_attribute("hidden") {
        let _ = el.remove_attribute("hidden");
    }
}

fn closest_with(event: &Event, selector: &str) -> Option<Element> {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|el| el.closest(selector).ok().flatten())
}

fn listen<E: wasm_bindgen::convert::FromWasmAbi + 'static>(
    target: &web_sys::EventTarget,
    kind: &str,
    f: impl FnMut(E) + 'static,
) {
    let closure = Closure::<dyn FnMut(E)>::new(f);
    let _ = target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
    closure.forget();
}

fn blur_after_click(event: &MouseEvent) {
    if event.detail() > 0 {
        if let Some(html) = event
            .target()
            .and_then(|target| target.dyn_into::<Element>().ok())
            .and_then(|el| el.closest("button").ok().flatten())
            .and_then(|el| el.dyn_into::<HtmlElement>().ok())
        {
            let _ = html.blur();
        }
    }
}

pub fn wire(document: &web_sys::Document) {
    wire_input(document);
    wire_card(document);
    wire_pins(document);
    wire_summit_card(document);
    wire_banner(document);
    expose_hooks();
}

/// Photo actions of the Traces · Photos panel. Returns `true` when the
/// action belongs to photos (the caller then skips the track actions).
pub fn panel_click(action: &str, button: &Element) -> bool {
    let id = button
        .closest("[data-photo]")
        .ok()
        .flatten()
        .and_then(|row| row.get_attribute("data-photo"))
        .unwrap_or_default();
    match action {
        // The picker has to open inside the click, not on the next frame.
        "ph-add" => open_file_picker(),
        "tab-tracks" => push(PhotoAction::Tab(PanelTab::Tracks)),
        "tab-photos" => push(PhotoAction::Tab(PanelTab::Photos)),
        "ph-open" => push(PhotoAction::Open(id)),
        "ph-menu" => push(PhotoAction::Menu(id)),
        "ph-place" => push(PhotoAction::Place(id)),
        "ph-delete" => push(PhotoAction::AskDelete(id)),
        "ph-delete-confirm" => push(PhotoAction::Delete(id)),
        "ph-delete-cancel" => push(PhotoAction::CancelRow),
        _ => return false,
    }
    true
}

fn wire_input(document: &web_sys::Document) {
    let Some(input) = document
        .get_element_by_id("photo-input")
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
    else {
        return;
    };
    let picker = input.clone();
    listen(&input, "change", move |_event: Event| {
        if let Some(files) = picker.files() {
            let items = (0..files.length())
                .filter_map(|i| files.item(i))
                .map(|file| (file.name(), file.type_(), file.into()))
                .collect();
            import_routed(items);
        }
        // Choosing the same file again must fire `change` again.
        picker.set_value("");
    });
}

fn open_file_picker() {
    if let Some(input) = element("photo-input").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        input.click();
    }
}

fn wire_card(document: &web_sys::Document) {
    let Some(card) = document.get_element_by_id("photo-card") else {
        return;
    };
    listen(&card, "click", |event: MouseEvent| {
        let Some(button) = closest_with(&event, "[data-action]") else {
            return;
        };
        event.prevent_default();
        event.stop_propagation();
        let id = element("photo-card")
            .and_then(|card| card.get_attribute("data-photo"))
            .unwrap_or_default();
        match button.get_attribute("data-action").as_deref() {
            Some("close") => push(PhotoAction::Close),
            Some("prev") => push(PhotoAction::Prev),
            Some("next") => push(PhotoAction::Next),
            Some("move") => push(PhotoAction::Place(id)),
            Some("delete") => push(PhotoAction::AskDeleteInCard),
            Some("delete-confirm") => push(PhotoAction::Delete(id)),
            Some("delete-cancel") => push(PhotoAction::CancelRow),
            Some("summit") => {
                if let Some(peak) = button
                    .get_attribute("data-peak")
                    .and_then(|text| text.parse::<u64>().ok())
                {
                    push(PhotoAction::OpenSummit(peak));
                }
            }
            _ => {}
        }
        blur_after_click(&event);
    });
}

fn wire_pins(document: &web_sys::Document) {
    let Some(host) = document.get_element_by_id("photo-pins") else {
        return;
    };
    listen(&host, "click", |event: MouseEvent| {
        if let Some(pin) = closest_with(&event, ".pp") {
            event.stop_propagation();
            if let Some(id) = pin.get_attribute("data-photo") {
                push(PhotoAction::Select(id));
            }
            blur_after_click(&event);
        }
    });
}

/// Thumbnails in the summit card open the photo.
fn wire_summit_card(document: &web_sys::Document) {
    let Some(card) = document.get_element_by_id("fiche") else {
        return;
    };
    listen(&card, "click", |event: MouseEvent| {
        if let Some(thumb) = closest_with(&event, "[data-photo]") {
            event.stop_propagation();
            if let Some(id) = thumb.get_attribute("data-photo") {
                push(PhotoAction::Open(id));
            }
            blur_after_click(&event);
        }
    });
}

fn wire_banner(document: &web_sys::Document) {
    let Some(banner) = document.get_element_by_id("placement-banner") else {
        return;
    };
    listen(&banner, "click", |event: MouseEvent| {
        if closest_with(&event, "[data-action=cancel]").is_some() {
            event.stop_propagation();
            push(PhotoAction::CancelPlacement);
            blur_after_click(&event);
        }
    });
}

/// Clicks on photo UI never reach the terrain (no deselect, no placement).
pub fn pointer_on_photo_ui(event: &web_sys::PointerEvent) -> bool {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .is_some_and(|el| {
            el.closest("#photo-card, #placement-banner, .pp")
                .ok()
                .flatten()
                .is_some()
        })
}

/// Rectangles `(x, y, w, h)` of every open panel and control, CSS pixels,
/// for the summit label layout. Hidden elements have no box and are skipped.
pub fn blocked_rects() -> Vec<[f32; 4]> {
    const IDS: [&str; 15] = [
        "traces-panel",
        "traces-toggle",
        "trails-toggle",
        "track-card",
        "trail-card",
        "refuge-card",
        "photo-card",
        "fiche",
        "placement-banner",
        "summit-search",
        "mode-switch",
        "ground-hud",
        "nav-tools",
        "mp-toggle",
        "mp-panel",
    ];
    IDS.iter()
        .filter_map(|id| element(id))
        .filter(|el| !el.has_attribute("hidden"))
        .map(|el| {
            let rect = el.get_bounding_client_rect();
            [
                rect.left() as f32,
                rect.top() as f32,
                rect.width() as f32,
                rect.height() as f32,
            ]
        })
        .filter(|rect| rect[2] > 1.0 && rect[3] > 1.0)
        .collect()
}

// ---------------------------------------------------------------------------
// Import

/// Routes files by name and type: photos go to the pipeline, anything else
/// that is not a GPX gets a clear refusal. (GPX files are the caller's.)
pub fn import_routed(items: Vec<(String, String, Blob)>) {
    let mut photos = Vec::new();
    for (name, mime, blob) in items {
        match route_file(&name, &mime) {
            FileRoute::Photo => photos.push((name, blob)),
            FileRoute::Heic => {
                let err = PhotoError::Heic;
                toast_error(&name, err.short(), Some(&err.message(&name)));
            }
            FileRoute::Gpx | FileRoute::Other => {
                let err = PhotoError::UnsupportedType;
                toast_error(&name, err.short(), Some(&err.message(&name)));
            }
        }
    }
    if !photos.is_empty() {
        wasm_bindgen_futures::spawn_local(import_batch(photos));
    }
}

/// Imports one drop, one file after the other (bounded memory). Each photo
/// that passes is queued for the next frame; each refusal gets a toast.
pub async fn import_batch(items: Vec<(String, Blob)>) {
    let batch = items.len();
    for (name, blob) in items {
        match import_one(&name, &blob, batch).await {
            Ok(ready) => READY.with(|queue| queue.borrow_mut().push(ready)),
            Err(err) => toast_error(&name, err.short(), Some(&err.message(&name))),
        }
    }
}

async fn import_one(name: &str, blob: &Blob, batch: usize) -> Result<ReadyPhoto, PhotoError> {
    check_photo_size(blob.size() as u64)?;
    if !reserve_slot() {
        return Err(PhotoError::LimitReached);
    }
    let result = read_and_thumb(name, blob, batch).await;
    if result.is_err() {
        release_slot();
    }
    result
}

async fn read_and_thumb(name: &str, blob: &Blob, batch: usize) -> Result<ReadyPhoto, PhotoError> {
    let buffer = JsFuture::from(blob.array_buffer())
        .await
        .map_err(|_| PhotoError::ReadFailed)?;
    let (kind, exif) = {
        let bytes = Uint8Array::new(&buffer).to_vec();
        (check_image_kind(&bytes)?, read_exif(&bytes))
    };
    let (thumb, width, height) = make_thumbnail(blob).await?;
    let now = js_sys::Date::now();
    let stored = StoredPhoto {
        version: STORED_PHOTO_VERSION,
        id: crate::tracks::new_uuid(),
        file_name: name.to_string(),
        mime_type: kind.mime().to_string(),
        size_bytes: blob.size() as u64,
        width,
        height,
        taken_at: exif.taken.clone(),
        taken_offset: exif.taken_offset.clone(),
        lon: None,
        lat: None,
        alt_m: None,
        placement_source: None,
        near_summit_osm_id: None,
        source: PhotoSource::Upload,
        owner: crate::account::owner(),
        sync: SyncStatus::Local,
        created_at_ms: now,
        updated_at_ms: now,
    };
    // Keep the original under its real type, whatever the browser reported.
    let original = blob
        .slice_with_f64_and_f64_and_content_type(0.0, blob.size(), kind.mime())
        .unwrap_or_else(|_| blob.clone());
    Ok(ReadyPhoto {
        stored,
        exif,
        blobs: PhotoBlobs { original, thumb },
        batch,
    })
}

/// Decodes the image (EXIF orientation applied) and draws it at ~320 px on
/// the long edge as a JPEG at 0.8. Returns the thumbnail and the size of the
/// decoded image.
async fn make_thumbnail(blob: &Blob) -> Result<(Blob, u32, u32), PhotoError> {
    let window = web_sys::window().ok_or(PhotoError::Unreadable)?;
    let options = ImageBitmapOptions::new();
    options.set_image_orientation(ImageOrientation::FromImage);
    let promise = window
        .create_image_bitmap_with_blob_and_image_bitmap_options(blob, &options)
        .or_else(|_| window.create_image_bitmap_with_blob(blob))
        .map_err(|_| PhotoError::Unreadable)?;
    let bitmap: ImageBitmap = JsFuture::from(promise)
        .await
        .map_err(|_| PhotoError::Unreadable)?
        .dyn_into()
        .map_err(|_| PhotoError::Unreadable)?;
    let (width, height) = (bitmap.width(), bitmap.height());
    let drawn = draw_thumbnail(&bitmap, width, height).await;
    bitmap.close();
    Ok((drawn?, width, height))
}

async fn draw_thumbnail(bitmap: &ImageBitmap, width: u32, height: u32) -> Result<Blob, PhotoError> {
    if width == 0 || height == 0 {
        return Err(PhotoError::Unreadable);
    }
    let scale = (THUMB_EDGE_PX / f64::from(width.max(height))).min(1.0);
    let (tw, th) = (
        (f64::from(width) * scale).round().max(1.0),
        (f64::from(height) * scale).round().max(1.0),
    );
    let canvas: HtmlCanvasElement = document()
        .and_then(|d| d.create_element("canvas").ok())
        .and_then(|el| el.dyn_into().ok())
        .ok_or(PhotoError::Unreadable)?;
    canvas.set_width(tw as u32);
    canvas.set_height(th as u32);
    let ctx: CanvasRenderingContext2d = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|ctx| ctx.dyn_into().ok())
        .ok_or(PhotoError::Unreadable)?;
    // A PNG with transparency would turn black in JPEG: paint the panel colour.
    ctx.set_fill_style_str("#0b1018");
    ctx.fill_rect(0.0, 0.0, tw, th);
    ctx.draw_image_with_image_bitmap_and_dw_and_dh(bitmap, 0.0, 0.0, tw, th)
        .map_err(|_| PhotoError::Unreadable)?;
    let target = canvas.clone();
    let promise = Promise::new(&mut |resolve, reject| {
        let done = Closure::once_into_js(move |blob: JsValue| {
            let _ = resolve.call1(&JsValue::NULL, &blob);
        });
        let queued = target.to_blob_with_type_and_encoder_options(
            done.unchecked_ref(),
            "image/jpeg",
            &JsValue::from_f64(THUMB_QUALITY),
        );
        if queued.is_err() {
            // The callback will never run: resolve with null ourselves.
            let _ = reject.call0(&JsValue::NULL);
        }
    });
    JsFuture::from(promise)
        .await
        .ok()
        .and_then(|value| value.dyn_into::<Blob>().ok())
        .ok_or(PhotoError::Unreadable)
}

// ---------------------------------------------------------------------------
// Loading

/// Reads the stored photos and their thumbnails once the store is open.
pub fn load_stored() {
    wasm_bindgen_futures::spawn_local(async {
        match crate::photo_store::load_all().await {
            Ok(list) => LOADED.with(|slot| *slot.borrow_mut() = Some(list)),
            Err(err) => web_sys::console::warn_1(&JsValue::from_str(&format!(
                "stored photos unavailable: {err}"
            ))),
        }
        match crate::photo_store::load_thumbs().await {
            Ok(list) => {
                for (id, blob) in list {
                    if let Some(url) = object_url(&blob) {
                        THUMBS.with(|queue| queue.borrow_mut().push((id, url)));
                    }
                }
            }
            Err(err) => web_sys::console::warn_1(&JsValue::from_str(&format!(
                "stored thumbnails unavailable: {err}"
            ))),
        }
    });
}

/// Reads the original of a photo for the card. `None` when it is missing.
pub fn load_original(id: String) {
    wasm_bindgen_futures::spawn_local(async move {
        let url = match crate::photo_store::load_original(&id).await {
            Ok(Some(blob)) => object_url(&blob),
            _ => None,
        };
        ORIGINALS.with(|queue| queue.borrow_mut().push((id, url)));
    });
}

pub fn object_url(blob: &Blob) -> Option<String> {
    web_sys::Url::create_object_url_with_blob(blob).ok()
}

pub fn revoke_url(url: &str) {
    let _ = web_sys::Url::revoke_object_url(url);
}

// ---------------------------------------------------------------------------
// Painting

fn signature(html: &str) -> String {
    // FNV-1a: cheap change detection for the markup.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in html.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}:{}", html.len())
}

/// Shows the photo card for `id`, or hides it.
pub fn paint_card(card: Option<(&str, &str)>) {
    let Some(host) = element("photo-card") else {
        return;
    };
    let Some(body) = element("photo-card-body") else {
        return;
    };
    match card {
        None => {
            set_hidden(&host, true);
            let _ = host.remove_attribute("data-photo");
            if host.has_attribute("data-sig") {
                let _ = host.remove_attribute("data-sig");
                body.set_inner_html("");
            }
        }
        Some((id, html)) => {
            let sig = signature(html);
            if host.get_attribute("data-sig").as_deref() != Some(&sig) {
                body.set_inner_html(html);
                let _ = host.set_attribute("data-sig", &sig);
            }
            let _ = host.set_attribute("data-photo", id);
            set_hidden(&host, false);
        }
    }
}

/// Top banner of the placement mode, or hides it. Also `body[data-placing]`.
pub fn paint_banner(text: Option<(&str, &str)>) {
    if let Some(body) = document().and_then(|d| d.body()) {
        if text.is_some() {
            let _ = body.set_attribute("data-placing", "");
        } else {
            let _ = body.remove_attribute("data-placing");
        }
    }
    let Some(banner) = element("placement-banner") else {
        return;
    };
    match text {
        None => set_hidden(&banner, true),
        Some((title, hint)) => {
            if let Some(el) = element("placement-title") {
                if el.text_content().as_deref() != Some(title) {
                    el.set_text_content(Some(title));
                }
            }
            if let Some(el) = element("placement-hint") {
                if el.text_content().as_deref() != Some(hint) {
                    el.set_text_content(Some(hint));
                }
            }
            set_hidden(&banner, false);
        }
    }
}

/// The dashed pin that follows the pointer in placement mode.
pub fn paint_ghost(at: Option<((f32, f32), &str, &str)>) {
    let Some(ghost) = element("photo-ghost") else {
        return;
    };
    match at {
        None => set_hidden(&ghost, true),
        Some(((x, y), altitude, coordinates)) => {
            let _ = ghost.set_attribute("style", &format!("--x:{x:.1}px;--y:{y:.1}px"));
            if let Some(el) = element("photo-ghost-alt") {
                if el.text_content().as_deref() != Some(altitude) {
                    el.set_text_content(Some(altitude));
                }
            }
            if let Some(el) = element("photo-ghost-coords") {
                if el.text_content().as_deref() != Some(coordinates) {
                    el.set_text_content(Some(coordinates));
                }
            }
            set_hidden(&ghost, false);
        }
    }
}

/// One pin (or cluster) to draw.
pub struct PinPaint {
    /// Id of the first photo: the one a click opens, and the node key.
    pub key: String,
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub count: usize,
    pub selected: bool,
}

/// Mirrors the pins into `#photo-pins`, reusing nodes by key.
pub fn paint_pins(pins: &[PinPaint], nodes: &mut HashMap<String, Element>) {
    let Some(document) = document() else {
        return;
    };
    let Some(host) = document.get_element_by_id("photo-pins") else {
        return;
    };
    let mut live = Vec::with_capacity(pins.len());
    for pin in pins {
        live.push(pin.key.as_str());
        let el = nodes.entry(pin.key.clone()).or_insert_with(|| {
            let el = document.create_element("button").expect("button");
            let _ = el.set_attribute("type", "button");
            let _ = el.set_attribute("data-photo", &pin.key);
            let _ = host.append_child(&el);
            el
        });
        let count = pin.count.to_string();
        if el.get_attribute("data-n").as_deref() != Some(count.as_str()) {
            let _ = el.set_attribute("data-n", &count);
            let badge = if pin.count > 1 {
                format!(r#"<span class="pp-count">{}</span>"#, pin.count)
            } else {
                String::new()
            };
            el.set_inner_html(&format!(
                r#"{PIN_ICON}<span class="pp-stem"></span>{badge}"#
            ));
            let label = if pin.count > 1 {
                format!("{} photos, dont {}", pin.count, pin.label)
            } else {
                format!("Photo {}", pin.label)
            };
            let _ = el.set_attribute("aria-label", &label);
        }
        let class = if pin.selected { "pp is-selected" } else { "pp" };
        if el.get_attribute("class").as_deref() != Some(class) {
            let _ = el.set_attribute("class", class);
        }
        let _ = el.set_attribute("style", &format!("--x:{:.1}px;--y:{:.1}px", pin.x, pin.y));
    }
    nodes.retain(|key, el| {
        if live.contains(&key.as_str()) {
            true
        } else {
            el.remove();
            false
        }
    });
}

/// Fills the photos slot of the open summit card.
pub fn paint_summit_photos(html: &str) {
    let Some(slot) =
        document().and_then(|d| d.query_selector("#fiche .fiche-photos").ok().flatten())
    else {
        return;
    };
    slot.set_inner_html(html);
    set_hidden(&slot, html.is_empty());
}

// ---------------------------------------------------------------------------
// Dev hooks

/// `window.pyren3dImportPhotoUrl(url)` fetches a URL as a Blob and runs the
/// import path of a drop (returns a Promise that resolves when the photo is
/// queued); `window.pyren3dPhotos()` returns the loaded photos as JSON. Both
/// exist for screenshots and manual tests.
fn expose_hooks() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let import = Closure::<dyn FnMut(String) -> Promise>::new(|url: String| {
        wasm_bindgen_futures::future_to_promise(async move {
            let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
            let name = file_name_of(&url);
            let response: web_sys::Response = JsFuture::from(window.fetch_with_str(&url))
                .await?
                .dyn_into()?;
            if !response.ok() {
                let err = PhotoError::ReadFailed;
                toast_error(&name, err.short(), Some(&err.message(&name)));
                return Err(JsValue::from_str(&format!(
                    "GET {url}: HTTP {}",
                    response.status()
                )));
            }
            let blob: Blob = JsFuture::from(response.blob()?).await?.dyn_into()?;
            // The pipeline checks the bytes, so a URL without an extension works.
            import_batch(vec![(name, blob)]).await;
            Ok(JsValue::UNDEFINED)
        })
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dImportPhotoUrl".into(), import.as_ref());
    import.forget();
    let list =
        Closure::<dyn FnMut() -> String>::new(|| PHOTOS_JSON.with(|slot| slot.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dPhotos".into(), list.as_ref());
    list.forget();
}

/// Last path segment of a URL, without query or fragment.
fn file_name_of(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit('/').next().unwrap_or(path);
    let decoded = js_sys::decode_uri_component(last)
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_else(|| last.to_string());
    if decoded.is_empty() {
        "photo".to_string()
    } else {
        decoded
    }
}
