//! The account in the page (US-13): session, sign-in window, sign-out,
//! the account row and sync offer in the panel, the « l'espace en ligne ne
//! répond pas » banner, and the screenshot hooks.
//!
//! Like `tracks`, this module never touches the app state. It keeps its own
//! state, paints `#auth-dialog` and `#service-banner` itself, hands the
//! panel the markup of its top block (`panel`), and exchanges three small
//! things with the frame loop: a dirty flag, the view to save while the mail
//! is on its way (`publish_view`) and the view to restore after it
//! (`take_restore`). The magic-link logic and the wording are in
//! `pyren3d_terrain` (`account.rs`, `account_ui.rs`) and are unit-tested.

use std::cell::RefCell;

use pyren3d_terrain::{
    account_row_markup, ago, classify_otp_failure, dialog_markup, read_link_return, restore_view,
    service_banner_markup, should_offer_sync, sync_error_markup, sync_offer_markup, validate_email,
    AccountLine, AccountPanel, AuthFailure, DialogView, LinkReturn, OtpOutcome, OtpRequest,
    SavedView, StoredPhoto, SyncStatus, AUTH_EMAIL_KEY, LAST_SYNC_KEY, RESEND_SECONDS,
    SYNC_LATER_KEY, VIEW_KEY,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent};

use crate::backend::{self, SessionInfo};
use crate::sync;
use crate::tracks::{toast_error, toast_ok};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Auth {
    SignedOut,
    SignedIn(SessionInfo),
}

#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    Form {
        email: String,
        error: Option<String>,
        sending: bool,
    },
    Sent {
        email: String,
        until_ms: f64,
    },
    Expired,
    Invalid,
    RateLimited {
        until_ms: Option<f64>,
    },
    Pause,
    Failed,
    ConfirmSignOut,
}

/// Screenshot-only fake account (`window.pyren3dDebugAuth`). Never a session.
#[derive(Clone, Debug, Default)]
struct Debug {
    email: String,
    sync: Option<String>,
    ago_s: f64,
    /// Forced sync offer: `(photos, tracks)`.
    offer: Option<(usize, usize)>,
}

#[derive(Default)]
struct State {
    auth: Option<Auth>,
    dialog: Option<Dialog>,
    service_down: bool,
    menu_open: bool,
    syncing: Option<(usize, usize)>,
    last_sync_ms: Option<f64>,
    dirty: bool,
    debug: Option<Debug>,
    restore: Option<SavedView>,
    view: Option<SavedView>,
    backend_ready: bool,
    local_imports: usize,
    prev_focus: Option<Element>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn st<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|state| f(&mut state.borrow_mut()))
}

fn now() -> f64 {
    js_sys::Date::now()
}

fn window() -> Option<web_sys::Window> {
    web_sys::window()
}

fn document() -> Option<web_sys::Document> {
    window().and_then(|w| w.document())
}

fn element(id: &str) -> Option<Element> {
    document().and_then(|d| d.get_element_by_id(id))
}

fn storage() -> Option<web_sys::Storage> {
    window().and_then(|w| w.local_storage().ok().flatten())
}

fn storage_get(key: &str) -> Option<String> {
    storage().and_then(|s| s.get_item(key).ok().flatten())
}

fn storage_set(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
}

fn storage_remove(key: &str) {
    if let Some(s) = storage() {
        let _ = s.remove_item(key);
    }
}

fn online() -> bool {
    window().is_none_or(|w| w.navigator().on_line())
}

// ---------------------------------------------------------------------------
// Questions the rest of the viewer asks

/// A session is there (or the screenshot hook fakes one).
pub fn signed_in() -> bool {
    st(|s| matches!(s.auth, Some(Auth::SignedIn(_))) || s.debug.is_some())
}

/// The signed-in user's UUID, from a real session only.
pub fn owner() -> Option<String> {
    st(|s| match &s.auth {
        Some(Auth::SignedIn(session)) if s.debug.is_none() => Some(session.uid.clone()),
        _ => None,
    })
}

/// Signed in with a loaded client, and the browser is online.
pub fn can_sync_now() -> bool {
    st(|s| s.backend_ready && s.debug.is_none() && matches!(s.auth, Some(Auth::SignedIn(_))))
        && online()
}

/// Imports start `Local` unless the account can take them right away.
pub fn status_for_new_import() -> SyncStatus {
    SyncStatus::for_new_import(can_sync_now())
}

/// A record already on the server needs the account to be changed.
pub fn can_modify(sync: SyncStatus) -> bool {
    pyren3d_terrain::can_modify(sync, signed_in())
}

/// Family photos are visible to everyone; only the owner may change one
/// that already lives on the server.
pub fn can_modify_photo(photo: &StoredPhoto) -> bool {
    pyren3d_terrain::can_modify_photo(
        photo.sync,
        signed_in(),
        photo.owner.as_deref(),
        owner().as_deref(),
    )
}

/// A record that may exist on the server is deleted there first, which
/// needs a connection; a local import never does.
pub fn can_delete(sync: SyncStatus) -> bool {
    sync == SyncStatus::Local || can_sync_now()
}

/// Like [`can_delete`], and also requires ownership of a family photo.
pub fn can_delete_photo(photo: &StoredPhoto) -> bool {
    can_modify_photo(photo) && can_delete(photo.sync)
}

/// The backend is loaded and the browser is online: family photos can be
/// fetched without a session.
pub fn can_fetch_shared() -> bool {
    st(|s| s.backend_ready) && online()
}

/// The notification for a refused change or deletion.
pub fn toast_needs_account(name: &str, delete: bool) {
    let text = if signed_in() {
        "Cet élément est dans votre espace en ligne : la suppression demande une connexion."
    } else if delete {
        "Connectez-vous pour supprimer un élément déjà synchronisé."
    } else {
        "Connectez-vous pour modifier un élément déjà synchronisé."
    };
    toast_error(name, "action refusée", Some(text));
}

pub fn mark_dirty() {
    st(|s| s.dirty = true);
}

/// True once after any change the panel should show.
pub fn take_dirty() -> bool {
    st(|s| std::mem::take(&mut s.dirty))
}

/// Badge of a row. The screenshot hook can override it.
pub fn display_sync(real: SyncStatus, index: usize) -> SyncStatus {
    let mode = st(|s| s.debug.as_ref().and_then(|d| d.sync.clone()));
    match mode.as_deref() {
        Some("synced") => SyncStatus::Synced,
        Some("local") => SyncStatus::Local,
        Some("pending") => SyncStatus::PendingSync,
        Some("error") => SyncStatus::SyncError,
        Some("mixed") => [
            SyncStatus::Synced,
            SyncStatus::Local,
            SyncStatus::Local,
            SyncStatus::Synced,
            SyncStatus::SyncError,
        ][index % 5],
        _ => real,
    }
}

pub fn set_syncing(progress: Option<(usize, usize)>) {
    st(|s| {
        s.syncing = progress;
        s.dirty = true;
    });
}

/// A backend call worked: the service answers, and « Synchronisé » is fresh.
pub fn report_success() {
    let at = now();
    st(|s| {
        s.service_down = false;
        s.last_sync_ms = Some(at);
        s.dirty = true;
    });
    storage_set(LAST_SYNC_KEY, &format!("{at}"));
    paint_banner();
}

/// A backend call failed. Only a network failure means « ne répond pas ».
pub fn report_failure(failure: &AuthFailure) {
    let down = failure.network;
    st(|s| {
        s.service_down = down;
        s.dirty = true;
    });
    paint_banner();
}

// ---------------------------------------------------------------------------
// Panel

/// The account block at the top of the panel, and the foot's counts.
/// `local_*` are the imports without an account, `failed` the uploads that
/// failed; the app counts them from its own lists.
pub fn panel(local_photos: usize, local_tracks: usize, failed: usize) -> AccountPanel {
    let at = now();
    let local_total = local_photos + local_tracks;
    st(|s| s.local_imports = local_total);
    let (line, forced_offer) = st(|s| {
        let line = match (&s.auth, &s.debug) {
            (_, Some(debug)) => AccountLine::SignedIn {
                email: debug.email.clone(),
                status: format!("Synchronisé {}", ago(debug.ago_s)),
                menu_open: s.menu_open,
            },
            (Some(Auth::SignedIn(session)), None) => {
                let status = if let Some((done, total)) = s.syncing {
                    format!("Synchronisation… {done} / {total}")
                } else if s.service_down {
                    "Espace en ligne injoignable".to_string()
                } else if !online() {
                    "Hors connexion".to_string()
                } else if let Some(last) = s.last_sync_ms {
                    format!("Synchronisé {}", ago((at - last) / 1000.0))
                } else {
                    "Connecté".to_string()
                };
                AccountLine::SignedIn {
                    email: session.email.clone(),
                    status,
                    menu_open: s.menu_open,
                }
            }
            (None, None) => AccountLine::Checking,
            (Some(Auth::SignedOut), None) => AccountLine::SignedOut,
        };
        (line, s.debug.as_ref().and_then(|d| d.offer))
    });
    let signed = signed_in();
    let mut html = account_row_markup(&line);
    if signed {
        let progress = st(|s| s.syncing);
        let dismissed = storage_get(SYNC_LATER_KEY).and_then(|v| v.parse::<f64>().ok());
        if let Some((photos, tracks)) = forced_offer {
            html.push_str(&sync_offer_markup(photos, tracks, None));
        } else if progress.is_some() {
            html.push_str(&sync_offer_markup(local_photos, local_tracks, progress));
            if local_total == 0 {
                html.push_str(&sync_offer_markup(1, 0, progress));
            }
        } else if should_offer_sync(local_total, dismissed, at) {
            html.push_str(&sync_offer_markup(local_photos, local_tracks, None));
        }
        html.push_str(&sync_error_markup(failed));
    }
    AccountPanel {
        top_html: format!(r#"<div class="ac">{html}</div>"#),
        signed_in: signed,
        local_total,
    }
}

/// Clicks of the panel that belong to the account. `true` when handled.
pub fn panel_click(action: &str, button: &Element) -> bool {
    match action {
        "acct-signin" => open_signin(),
        "acct-menu" => {
            st(|s| s.menu_open = !s.menu_open);
            mark_dirty();
        }
        "acct-profil" => {
            st(|s| s.menu_open = false);
            mark_dirty();
            crate::profil::open(false);
        }
        "acct-signout" => {
            st(|s| s.menu_open = false);
            open_dialog(Dialog::ConfirmSignOut);
            mark_dirty();
        }
        "acct-later" => {
            storage_set(SYNC_LATER_KEY, &format!("{}", now()));
            mark_dirty();
        }
        "acct-sync" => start_sync(false),
        "acct-retry-all" => start_sync(true),
        "sync-retry" => {
            let id = button
                .closest("[data-track], [data-photo]")
                .ok()
                .flatten()
                .and_then(|row| {
                    row.get_attribute("data-track")
                        .or_else(|| row.get_attribute("data-photo"))
                });
            if let Some(id) = id {
                wasm_bindgen_futures::spawn_local(async move { sync::retry(&id).await });
            }
        }
        _ => return false,
    }
    true
}

fn start_sync(only_failed: bool) {
    if !can_sync_now() {
        toast_error(
            "Synchronisation",
            "impossible",
            Some("Connexion à l’espace en ligne indisponible pour le moment."),
        );
        return;
    }
    wasm_bindgen_futures::spawn_local(async move { sync::sync_locals(only_failed).await });
}

// ---------------------------------------------------------------------------
// View saved while the mail is on its way

/// The frame loop publishes the view while the window is open, so that the
/// click on « Recevoir le lien » can save it.
pub fn wants_view() -> bool {
    st(|s| s.dialog.is_some())
}

pub fn publish_view(view: SavedView) {
    st(|s| s.view = Some(view));
}

/// The view saved by the request this link answers, once.
pub fn take_restore() -> Option<SavedView> {
    st(|s| s.restore.take())
}

fn save_view() {
    let Some(mut view) = st(|s| s.view.clone()) else {
        return;
    };
    view.saved_at_ms = now();
    storage_set(VIEW_KEY, &view.to_json());
}

fn read_saved_view() -> Option<SavedView> {
    let json = storage_get(VIEW_KEY)?;
    storage_remove(VIEW_KEY);
    restore_view(&json, now())
}

// ---------------------------------------------------------------------------
// Sign-in window

fn open_signin() {
    let email = storage_get(AUTH_EMAIL_KEY).unwrap_or_default();
    open_dialog(Dialog::Form {
        email,
        error: None,
        sending: false,
    });
}

fn open_dialog(dialog: Dialog) {
    let first = st(|s| s.dialog.is_none());
    if first {
        let active = document().and_then(|d| d.active_element());
        st(|s| s.prev_focus = active);
    }
    st(|s| s.dialog = Some(dialog));
    paint_dialog();
}

fn close_dialog() {
    let prev = st(|s| {
        s.dialog = None;
        s.prev_focus.take()
    });
    paint_dialog();
    if let Some(html) = prev.and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = html.focus();
    }
}

fn dialog_view(dialog: &Dialog) -> DialogView {
    let at = now();
    let secs = |until: f64| ((until - at) / 1000.0).ceil().max(0.0) as u32;
    match dialog {
        Dialog::Form {
            email,
            error,
            sending,
        } => DialogView::Form {
            email: email.clone(),
            error: error.clone(),
            sending: *sending,
        },
        Dialog::Sent { email, until_ms } => DialogView::Sent {
            email: email.clone(),
            resend_in_s: secs(*until_ms),
        },
        Dialog::Expired => DialogView::Expired,
        Dialog::Invalid => DialogView::Invalid,
        Dialog::RateLimited { until_ms } => DialogView::RateLimited {
            wait_s: until_ms.map(secs),
        },
        Dialog::Pause => DialogView::Pause,
        Dialog::Failed => DialogView::Failed,
        Dialog::ConfirmSignOut => DialogView::ConfirmSignOut {
            local_imports: st(|s| s.local_imports),
        },
    }
}

fn paint_dialog() {
    let Some(host) = element("auth-dialog") else {
        return;
    };
    let dialog = st(|s| s.dialog.clone());
    let Some(dialog) = dialog else {
        let _ = host.set_attribute("hidden", "");
        host.set_inner_html("");
        return;
    };
    host.set_inner_html(&dialog_markup(&dialog_view(&dialog)));
    let _ = host.remove_attribute("hidden");
    let focus = if matches!(dialog, Dialog::Form { .. }) {
        host.query_selector("#ad-email")
    } else {
        host.query_selector(".ad-primary:not([disabled]), .ad-secondary:not([disabled]), .ad-card")
    };
    if let Some(html) = focus
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<HtmlElement>().ok())
    {
        let _ = html.focus();
        if let Some(input) = html.dyn_ref::<HtmlInputElement>() {
            let end = input.value().len() as u32;
            let _ = input.set_selection_range(end, end);
        }
    }
}

/// Once a second: the countdown of « Renvoyer » and « Réessayer dans … ».
fn tick_countdown() {
    let dialog = st(|s| s.dialog.clone());
    match dialog {
        Some(Dialog::Sent { email, until_ms }) => {
            let view = dialog_view(&Dialog::Sent { email, until_ms });
            if let (DialogView::Sent { resend_in_s, .. }, Some(button)) =
                (view, element("ad-resend"))
            {
                button.set_text_content(Some(&pyren3d_terrain::resend_label(resend_in_s)));
                if resend_in_s == 0 {
                    let _ = button.remove_attribute("disabled");
                }
            }
        }
        Some(Dialog::RateLimited {
            until_ms: Some(until),
        }) => {
            if until - now() <= 0.0 {
                paint_dialog();
            } else if let Some(text) = element("ad-wait-text") {
                let s = ((until - now()) / 1000.0).ceil() as u32;
                text.set_text_content(Some(&format!(
                    "Un nouveau lien pourra être demandé dans {s}\u{a0}s. Pensez à vérifier le dossier des indésirables."
                )));
                if let Some(button) = element("ad-retry") {
                    button.set_text_content(Some(&format!("Réessayer dans {s}\u{a0}s")));
                }
            }
        }
        _ => {}
    }
}

fn submit(raw: String) {
    let email = match validate_email(&raw) {
        Ok(email) => email,
        Err(message) => {
            open_dialog(Dialog::Form {
                email: raw,
                error: Some(message.to_string()),
                sending: false,
            });
            return;
        }
    };
    save_view();
    storage_set(AUTH_EMAIL_KEY, &email);
    // The button reads « Envoi… » and stays disabled until the answer.
    open_dialog(Dialog::Form {
        email: email.clone(),
        error: None,
        sending: true,
    });
    wasm_bindgen_futures::spawn_local(async move {
        let outcome = request_link(&email).await;
        // The window may have been closed while the request was in flight.
        if st(|s| s.dialog.is_none()) {
            return;
        }
        let dialog = match outcome {
            OtpOutcome::Sent => Dialog::Sent {
                email,
                until_ms: now() + f64::from(RESEND_SECONDS) * 1000.0,
            },
            OtpOutcome::WaitSeconds(s) => Dialog::RateLimited {
                until_ms: Some(now() + f64::from(s) * 1000.0),
            },
            OtpOutcome::HourlyLimit => Dialog::RateLimited { until_ms: None },
            OtpOutcome::Unreachable => Dialog::Pause,
            OtpOutcome::Failed => Dialog::Failed,
        };
        open_dialog(dialog);
    });
}

async fn request_link(email: &str) -> OtpOutcome {
    // Screenshot hook: no network.
    if st(|s| s.debug.is_some()) {
        return OtpOutcome::Sent;
    }
    if let Err(failure) = ensure_backend().await {
        report_failure(&failure);
        return OtpOutcome::Unreachable;
    }
    let origin = window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default();
    let request = OtpRequest::new(email, &origin);
    match backend::request_otp(&request.to_json()).await {
        Ok(()) => OtpOutcome::Sent,
        Err(failure) => {
            let outcome = classify_otp_failure(&failure);
            if outcome == OtpOutcome::Unreachable {
                report_failure(&failure);
            }
            outcome
        }
    }
}

fn wire_dialog(document: &web_sys::Document) {
    let Some(host) = document.get_element_by_id("auth-dialog") else {
        return;
    };
    listen(&host, "click", |event: MouseEvent| {
        let target = event.target().and_then(|t| t.dyn_into::<Element>().ok());
        let Some(target) = target else {
            return;
        };
        event.stop_propagation();
        // A click on the dimmed view closes the window.
        if target.id() == "auth-dialog" {
            close_dialog();
            return;
        }
        let Some(button) = target.closest("[data-action]").ok().flatten() else {
            return;
        };
        match button.get_attribute("data-action").as_deref() {
            Some("auth-close") => close_dialog(),
            Some("auth-resend") => {
                if let Some(Dialog::Sent { email, .. }) = st(|s| s.dialog.clone()) {
                    submit(email);
                }
            }
            Some("auth-change") | Some("auth-new") => open_signin(),
            Some("auth-signout-cancel") => close_dialog(),
            Some("auth-signout-confirm") => {
                close_dialog();
                sign_out();
            }
            _ => {}
        }
    });
    listen(&host, "submit", |event: Event| {
        event.prevent_default();
        event.stop_propagation();
        let value = element("ad-email")
            .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
            .map(|input| input.value())
            .unwrap_or_default();
        submit(value);
    });
    // While the window is open, the camera keys must not fly the camera
    // behind it. Capture phase on `window`, before the viewer's handler;
    // typing and Enter still reach the field (those are default actions).
    if let Some(window) = window() {
        let handler = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            if st(|s| s.dialog.is_none()) {
                return;
            }
            event.stop_propagation();
            match event.code().as_str() {
                "Escape" => {
                    event.prevent_default();
                    close_dialog();
                }
                "Tab" => trap_focus(&event),
                _ => {}
            }
        });
        let _ = window.add_event_listener_with_callback_and_bool(
            "keydown",
            handler.as_ref().unchecked_ref(),
            true,
        );
        handler.forget();
    }
}

/// Tab and Shift+Tab stay inside the window.
fn trap_focus(event: &KeyboardEvent) {
    let Some(host) = element("auth-dialog") else {
        return;
    };
    let Ok(list) = host.query_selector_all(
        "button:not([disabled]), input:not([disabled]), [href], [tabindex]:not([tabindex='-1'])",
    ) else {
        return;
    };
    let count = list.length();
    if count == 0 {
        event.prevent_default();
        return;
    }
    let first = list.item(0).and_then(|n| n.dyn_into::<HtmlElement>().ok());
    let last = list
        .item(count - 1)
        .and_then(|n| n.dyn_into::<HtmlElement>().ok());
    let active = document().and_then(|d| d.active_element());
    let (Some(first), Some(last)) = (first, last) else {
        return;
    };
    let on = |el: &HtmlElement| active.as_ref().is_some_and(|a| a == el.as_ref());
    let outside = active
        .as_ref()
        .is_none_or(|a| !host.contains(Some(a.as_ref())));
    if event.shift_key() && (on(&first) || outside) {
        event.prevent_default();
        let _ = last.focus();
    } else if !event.shift_key() && (on(&last) || outside) {
        event.prevent_default();
        let _ = first.focus();
    }
}

// ---------------------------------------------------------------------------
// Banner « L'espace en ligne ne répond pas »

fn paint_banner() {
    let Some(host) = element("service-banner") else {
        return;
    };
    let show =
        st(|s| s.service_down && (matches!(s.auth, Some(Auth::SignedIn(_))) || s.debug.is_some()));
    if show {
        if host.get_attribute("hidden").is_some() || host.inner_html().is_empty() {
            host.set_inner_html(&service_banner_markup());
        }
        let _ = host.remove_attribute("hidden");
    } else {
        let _ = host.set_attribute("hidden", "");
    }
}

fn retry_service() {
    wasm_bindgen_futures::spawn_local(async {
        if let Err(failure) = ensure_backend().await {
            report_failure(&failure);
            return;
        }
        match backend::ping().await {
            Ok(()) => {
                st(|s| s.service_down = false);
                paint_banner();
                resume().await;
            }
            Err(failure) => report_failure(&failure),
        }
    });
}

// ---------------------------------------------------------------------------
// Session

/// Loads supabase-js once and listens to auth changes (including from
/// another tab: the link opened there signs this one in too).
async fn ensure_backend() -> Result<(), AuthFailure> {
    if st(|s| s.backend_ready) {
        return Ok(());
    }
    backend::init().await?;
    st(|s| s.backend_ready = true);
    backend::on_auth(|json| {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
            return;
        };
        let event = value.get("event").and_then(|e| e.as_str()).unwrap_or("");
        let session = value.get("session").and_then(|s| {
            Some(SessionInfo {
                uid: s.get("uid")?.as_str()?.to_string(),
                email: s.get("email")?.as_str()?.to_string(),
            })
        });
        match (event, session) {
            ("SIGNED_IN", Some(session)) => {
                if st(|s| s.auth != Some(Auth::SignedIn(session.clone()))) {
                    wasm_bindgen_futures::spawn_local(signed_in_now(session, false));
                }
            }
            ("SIGNED_OUT", _) if st(|s| matches!(s.auth, Some(Auth::SignedIn(_)))) => {
                wasm_bindgen_futures::spawn_local(signed_out_elsewhere());
            }
            _ => {}
        }
    });
    Ok(())
}

/// The session a previous visit left in `localStorage`
/// (`sb-<project>-auth-token`), read without the library: it is what lets a
/// page that is offline, or whose CDN is blocked, still know who is signed
/// in. It is never trusted for requests (`can_sync_now` needs the client).
fn stored_session() -> Option<SessionInfo> {
    let storage = storage()?;
    let length = storage.length().ok()?;
    for i in 0..length {
        let key = storage.key(i).ok().flatten()?;
        if key.starts_with("sb-") && key.ends_with("-auth-token") {
            let value: serde_json::Value =
                serde_json::from_str(&storage.get_item(&key).ok().flatten()?).ok()?;
            let user = value.get("user")?;
            return Some(SessionInfo {
                uid: user.get("id")?.as_str()?.to_string(),
                email: user.get("email")?.as_str()?.to_string(),
            });
        }
    }
    None
}

async fn signed_in_now(session: SessionInfo, from_link: bool) {
    st(|s| {
        s.auth = Some(Auth::SignedIn(session));
        s.dialog = None;
        s.dirty = true;
    });
    paint_dialog();
    if from_link {
        let view = read_saved_view();
        let detail = if view.is_some() { "vue restaurée" } else { "" };
        st(|s| s.restore = view);
        toast_ok("Connecté", detail, None);
    }
    resume().await;
}

/// Pull, then the pending uploads; the account row and the offer follow.
async fn resume() {
    if !signed_in() || st(|s| s.debug.is_some()) {
        return;
    }
    if let Some(at) = storage_get(LAST_SYNC_KEY).and_then(|v| v.parse::<f64>().ok()) {
        st(|s| s.last_sync_ms = s.last_sync_ms.or(Some(at)));
    }
    if online() {
        let _ = sync::pull().await;
    }
    mark_dirty();
}

/// The browser's `online` event, signed in: the same path as a sign-in
/// (`resume`: pull, then every `pending_sync` and `sync_error` record is
/// uploaded again). A page that started offline with a stored session has
/// no client yet: it is loaded and the session checked first.
async fn reconnect() {
    if st(|s| s.debug.is_some()) {
        return;
    }
    if !signed_in() {
        if !st(|s| s.backend_ready) {
            if let Err(failure) = ensure_backend().await {
                web_sys::console::warn_1(&format!("photos famille : {}", failure.message).into());
                return;
            }
        }
        let _ = sync::pull_shared_photos().await;
        return;
    }
    if st(|s| s.backend_ready) {
        resume().await;
        return;
    }
    if let Err(failure) = ensure_backend().await {
        report_failure(&failure);
        return;
    }
    match backend::session().await {
        Ok(Some(session)) => signed_in_now(session, false).await,
        Ok(None) => st(|s| {
            s.auth = Some(Auth::SignedOut);
            s.dirty = true;
        }),
        Err(failure) => report_failure(&failure),
    }
}

async fn signed_out_elsewhere() {
    st(|s| {
        s.auth = Some(Auth::SignedOut);
        s.menu_open = false;
        s.last_sync_ms = None;
        s.dirty = true;
    });
    storage_remove(LAST_SYNC_KEY);
    // US-32: the last bilan goes with the session (6.3).
    crate::sortie::forget_bilan();
    sync::after_sign_out().await;
    if can_fetch_shared() {
        let _ = sync::pull_shared_photos().await;
    }
    paint_banner();
}

fn sign_out() {
    if st(|s| s.debug.is_some()) {
        st(|s| {
            s.debug = None;
            s.dirty = true;
        });
        paint_banner();
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        // A failing network never keeps the user signed in: the bridge
        // removes the stored token itself.
        let _ = backend::sign_out().await;
        signed_out_elsewhere().await;
        toast_ok(
            "Déconnecté",
            "traces synchronisées retirées",
            Some("Les photos de la famille restent visibles. Vos imports locaux jamais synchronisés restent sur cet ordinateur."),
        );
    });
}

/// Page load: finish a returning link, restore the session, pull.
pub async fn boot() {
    let (search, hash) = window()
        .map(|w| {
            let l = w.location();
            (l.search().unwrap_or_default(), l.hash().unwrap_or_default())
        })
        .unwrap_or_default();
    let link = read_link_return(&search, &hash);
    let stored = stored_session();
    st(|s| {
        s.auth = Some(match &stored {
            Some(session) => Auth::SignedIn(session.clone()),
            None => Auth::SignedOut,
        });
        s.dirty = true;
    });
    if let Some(at) = storage_get(LAST_SYNC_KEY).and_then(|v| v.parse::<f64>().ok()) {
        st(|s| s.last_sync_ms = Some(at));
    }
    // supabase-js is loaded on every visit so family photos can be fetched
    // without a session. A blocked CDN leaves the relief usable; only the
    // online album is missing.
    if let Err(failure) = ensure_backend().await {
        if link != LinkReturn::None {
            open_dialog(Dialog::Pause);
        }
        if stored.is_some() || link != LinkReturn::None {
            report_failure(&failure);
        }
        return;
    }
    match link {
        LinkReturn::None => match backend::session().await {
            Ok(Some(session)) => signed_in_now(session, false).await,
            Ok(None) => {
                st(|s| {
                    s.auth = Some(Auth::SignedOut);
                    s.dirty = true;
                });
                let _ = sync::pull_shared_photos().await;
            }
            Err(failure) => {
                report_failure(&failure);
                let _ = sync::pull_shared_photos().await;
            }
        },
        LinkReturn::Expired => {
            clean_address();
            open_dialog(Dialog::Expired);
        }
        LinkReturn::Invalid => {
            clean_address();
            open_dialog(Dialog::Invalid);
        }
        LinkReturn::TokenHash { token_hash, kind } => {
            let payload = serde_json::json!({ "token_hash": token_hash, "type": kind });
            complete_link(payload).await;
        }
        LinkReturn::Session {
            access_token,
            refresh_token,
        } => {
            let payload =
                serde_json::json!({ "access_token": access_token, "refresh_token": refresh_token });
            complete_link(payload).await;
        }
    }
}

async fn complete_link(payload: serde_json::Value) {
    let result = backend::complete_link(&payload.to_string()).await;
    clean_address();
    match result {
        Ok(Some(session)) => signed_in_now(session, true).await,
        Ok(None) => open_dialog(Dialog::Expired),
        Err(failure) if failure.network => {
            report_failure(&failure);
            open_dialog(Dialog::Pause);
        }
        // Used, expired or altered: the same screen.
        Err(_) => open_dialog(Dialog::Expired),
    }
}

/// Removes the link's parameters from the address bar, keeps the rest
/// (`#cam=…` in particular).
fn clean_address() {
    let Some(window) = window() else {
        return;
    };
    let location = window.location();
    let pathname = location.pathname().unwrap_or_else(|_| "/".into());
    let search = location.search().unwrap_or_default();
    let hash = location.hash().unwrap_or_default();
    let kept: Vec<&str> = search
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            !pair.is_empty()
                && !matches!(
                    key,
                    "token_hash" | "type" | "error" | "error_code" | "error_description"
                )
        })
        .collect();
    let search = if kept.is_empty() {
        String::new()
    } else {
        format!("?{}", kept.join("&"))
    };
    let hash = if hash.starts_with("#cam=") {
        hash
    } else {
        String::new()
    };
    if let Ok(history) = window.history() {
        let _ = history.replace_state_with_url(
            &JsValue::NULL,
            "",
            Some(&format!("{pathname}{search}{hash}")),
        );
    }
}

// ---------------------------------------------------------------------------
// Wiring and hooks

fn listen<E: wasm_bindgen::convert::FromWasmAbi + 'static>(
    target: &web_sys::EventTarget,
    kind: &str,
    f: impl FnMut(E) + 'static,
) {
    let closure = Closure::<dyn FnMut(E)>::new(f);
    let _ = target.add_event_listener_with_callback(kind, closure.as_ref().unchecked_ref());
    closure.forget();
}

pub fn wire(document: &web_sys::Document) {
    wire_dialog(document);
    if let Some(banner) = document.get_element_by_id("service-banner") {
        listen(&banner, "click", |event: MouseEvent| {
            let on_retry = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .and_then(|el| {
                    el.closest("[data-action=acct-retry-service]")
                        .ok()
                        .flatten()
                })
                .is_some();
            if on_retry {
                event.stop_propagation();
                retry_service();
            }
        });
    }
    if let Some(window) = window() {
        // Back online: pull, and send every pending and failed record.
        listen(window.as_ref(), "online", |_: Event| {
            mark_dirty();
            wasm_bindgen_futures::spawn_local(reconnect());
        });
        listen(window.as_ref(), "offline", |_: Event| mark_dirty());
        let tick = Closure::<dyn FnMut()>::new(|| {
            tick_countdown();
            // « Synchronisé il y a … » ages.
            if signed_in() {
                let at = now();
                st(|s| {
                    if ((at / 1000.0) as u64).is_multiple_of(30) {
                        s.dirty = true;
                    }
                });
            }
        });
        let _ = window.set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            1_000,
        );
        tick.forget();
        expose_hooks(&window);
    }
    paint_banner();
}

/// `window.pyren3dOpenAuth()` opens the sign-in window;
/// `window.pyren3dAuthState()` returns the state as JSON;
/// `window.pyren3dDebugAuth({...})` fakes an account **for screenshots**
/// (see the README). Nothing here reaches the network or `localStorage`.
fn expose_hooks(window: &web_sys::Window) {
    let open = Closure::<dyn FnMut()>::new(open_signin);
    let _ = js_sys::Reflect::set(window, &"pyren3dOpenAuth".into(), open.as_ref());
    open.forget();
    let state = Closure::<dyn FnMut() -> String>::new(state_json);
    let _ = js_sys::Reflect::set(window, &"pyren3dAuthState".into(), state.as_ref());
    state.forget();
    let debug = Closure::<dyn FnMut(JsValue)>::new(debug_auth);
    let _ = js_sys::Reflect::set(window, &"pyren3dDebugAuth".into(), debug.as_ref());
    debug.forget();
    // `?debug=1` only announces the hook; it changes nothing by itself.
    if window
        .location()
        .search()
        .is_ok_and(|q| q.contains("debug=1"))
    {
        web_sys::console::info_1(&JsValue::from_str(
            "pyren3dDebugAuth({email, sync, dialog, offer}) fake un compte pour les captures d’écran.",
        ));
    }
}

fn state_json() -> String {
    let at = now();
    st(|s| {
        let auth = match &s.auth {
            Some(Auth::SignedIn(_)) => "signed_in",
            Some(Auth::SignedOut) => "signed_out",
            None => "checking",
        };
        let dialog = s.dialog.as_ref().map(|d| match d {
            Dialog::Form { .. } => "form",
            Dialog::Sent { .. } => "sent",
            Dialog::Expired => "expired",
            Dialog::Invalid => "invalid",
            Dialog::RateLimited { .. } => "rate_limited",
            Dialog::Pause => "pause",
            Dialog::Failed => "failed",
            Dialog::ConfirmSignOut => "confirm_sign_out",
        });
        let email = match (&s.debug, &s.auth) {
            (Some(d), _) => Some(d.email.clone()),
            (None, Some(Auth::SignedIn(session))) => Some(session.email.clone()),
            _ => None,
        };
        serde_json::json!({
            "auth": if s.debug.is_some() { "signed_in" } else { auth },
            "debug": s.debug.is_some(),
            "email": email,
            "dialog": dialog,
            "serviceDown": s.service_down,
            "online": online(),
            "backendReady": s.backend_ready,
            "syncing": s.syncing.map(|(done, total)| serde_json::json!({"done": done, "total": total})),
            "lastSyncAgoS": s.last_sync_ms.map(|t| ((at - t) / 1000.0).round()),
            "localImports": s.local_imports,
            "viewSaved": storage_get(VIEW_KEY).is_some(),
        })
        .to_string()
    })
}

/// `pyren3dDebugAuth(null)` clears the fake. Otherwise an object:
/// `email` (default `antoine.moreaux@exemple.fr`), `sync` (`synced`, `local`,
/// `pending`, `error`, `mixed`: the badges of every row), `agoS` (« il y a »,
/// default 60), `offer` (`{photos, tracks}`: shows the sync offer),
/// `serviceDown` (the banner), `dialog` (`form`, `sent`, `expired`,
/// `invalid`, `rate`, `hour`, `pause`, `failed`, `confirm`).
fn debug_auth(options: JsValue) {
    if options.is_null() || options.is_undefined() {
        st(|s| {
            s.debug = None;
            s.dialog = None;
            s.service_down = false;
            s.dirty = true;
        });
        paint_dialog();
        paint_banner();
        return;
    }
    let text = js_sys::JSON::stringify(&options)
        .ok()
        .and_then(|t| t.as_string())
        .unwrap_or_default();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let get = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let signed = value.get("email").is_some()
        || value.get("sync").is_some()
        || value.get("offer").is_some()
        || value.get("serviceDown").is_some();
    st(|s| {
        s.debug = signed.then(|| Debug {
            email: get("email").unwrap_or_else(|| "antoine.moreaux@exemple.fr".into()),
            sync: get("sync"),
            ago_s: value.get("agoS").and_then(|v| v.as_f64()).unwrap_or(60.0),
            offer: value.get("offer").map(|o| {
                (
                    o.get("photos").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                    o.get("tracks").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                )
            }),
        });
        s.service_down = value
            .get("serviceDown")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        s.dirty = true;
    });
    let at = now();
    match get("dialog").as_deref() {
        Some("form") => open_dialog(Dialog::Form {
            email: String::new(),
            error: None,
            sending: false,
        }),
        Some("sent") => open_dialog(Dialog::Sent {
            email: get("email").unwrap_or_else(|| "antoine.moreaux@exemple.fr".into()),
            until_ms: at + 42_000.0,
        }),
        Some("expired") => open_dialog(Dialog::Expired),
        Some("invalid") => open_dialog(Dialog::Invalid),
        Some("rate") => open_dialog(Dialog::RateLimited {
            until_ms: Some(at + 42_000.0),
        }),
        Some("hour") => open_dialog(Dialog::RateLimited { until_ms: None }),
        Some("pause") => open_dialog(Dialog::Pause),
        Some("failed") => open_dialog(Dialog::Failed),
        Some("confirm") => open_dialog(Dialog::ConfirmSignOut),
        _ => {}
    }
    paint_banner();
}
