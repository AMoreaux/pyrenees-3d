//! « Profil coureur » (US-25) in the page: the profile form (`#profil-dialog`),
//! where the profile lives (local copy in `localStorage`, or the account's
//! `profil_physio` row with consent), the bridge to `profil.js`
//! (`window.pyren3dProfil`), and the hooks `pyren3dProfilInfo()`,
//! `pyren3dProfilOpen()` and `pyren3dProfilSet({...})`.
//!
//! The decisions are pure and tested in `pyren3d_terrain::physio`
//! (`storage.rs`, `profile.rs`, `ui.rs`). Like `account`, this module keeps
//! its own state; the frame loop asks it for the active profile and tells
//! it the altitude and the model readout.
//!
//! DEV ONLY: `?profil=dev-compte` in the address emulates a signed-in
//! account (uid `dev-compte`) whose server is an in-memory store in
//! `profil.js`, so the consent flow can be screenshotted headless without a
//! real sign-in. Same code path above the storage layer. Off by default.

use std::cell::RefCell;

use pyren3d_terrain::physio::profile::Carbs;
use pyren3d_terrain::physio::profile::{
    Draft, Field, ProfilPhysioRow, Profile, ThresholdKind, LOCAL_KEY, MIGRATION_LATER_KEY,
};
use pyren3d_terrain::physio::storage::{self, Active, Role, SavePlan, SignIn};
use pyren3d_terrain::physio::ui::{derived_markup, form_markup, FormView};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent};

use crate::backend::{parsed, BackendResult};
use crate::tracks::{toast_error, toast_ok};

/// The emulated account of `?profil=dev-compte`.
const DEV_UID: &str = "dev-compte";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pyren3dProfil, js_name = configure, catch)]
    fn js_configure(mode: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dProfil, js_name = load, catch)]
    async fn js_load(uid: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dProfil, js_name = save, catch)]
    async fn js_save(row: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dProfil, js_name = remove, catch)]
    async fn js_remove(uid: &str) -> Result<JsValue, JsValue>;
}

/// The account's row as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Server {
    Unknown,
    Loading,
    Loaded,
    Failed,
}

struct State {
    started: bool,
    dev: bool,
    /// Signed-in account (or the dev one).
    uid: Option<String>,
    server_state: Server,
    local: Option<Profile>,
    server: Option<(Profile, f64)>,
    open: bool,
    draft: Draft,
    errors: Vec<(Field, &'static str)>,
    consent_checked: bool,
    confirm_revoke: bool,
    migration: bool,
    message: Option<String>,
    saving: bool,
    /// Opened by the Réaliste sub-mode: switch to it once saved.
    for_realistic: bool,
    saved_for_realistic: bool,
    altitude: Option<f64>,
    readout: serde_json::Value,
    trail_sub: String,
    /// Bumped whenever the active profile changes.
    version: u64,
    prev_focus: Option<Element>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            started: false,
            dev: false,
            uid: None,
            server_state: Server::Unknown,
            local: None,
            server: None,
            open: false,
            draft: Draft::default(),
            errors: Vec::new(),
            consent_checked: false,
            confirm_revoke: false,
            migration: false,
            message: None,
            saving: false,
            for_realistic: false,
            saved_for_realistic: false,
            altitude: None,
            readout: serde_json::Value::Null,
            trail_sub: String::new(),
            version: 0,
            prev_focus: None,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// US-33 (S-2): the text last painted in the HUD « Profil » pill.
    static PILL: RefCell<String> = const { RefCell::new(String::new()) };
}

/// US-33 (S-2): « Profil » / « Profil · VO2 52 » in the HUD pill.
fn paint_pill() {
    let text = pyren3d_terrain::physio::ui::hud_pill_text(active_profile().as_ref());
    if PILL.with(|p| *p.borrow() == text) {
        return;
    }
    if let Some(el) = element("profil-pill-text") {
        el.set_text_content(Some(&text));
        PILL.with(|p| *p.borrow_mut() = text);
    }
}

fn st<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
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

fn read_local() -> Option<Profile> {
    let text = storage()?.get_item(LOCAL_KEY).ok().flatten()?;
    Profile::from_local_json(&text)
}

fn write_local(profile: &Profile) {
    if let Some(s) = storage() {
        let _ = s.set_item(LOCAL_KEY, &profile.to_local_json());
    }
}

fn later_uids() -> Vec<String> {
    storage()
        .and_then(|s| s.get_item(MIGRATION_LATER_KEY).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn remember_later(uid: &str) {
    let mut uids = later_uids();
    if !uids.iter().any(|u| u == uid) {
        uids.push(uid.to_string());
    }
    if let Some(s) = storage() {
        let _ = s.set_item(
            MIGRATION_LATER_KEY,
            &serde_json::to_string(&uids).unwrap_or_default(),
        );
    }
}

fn role_of(s: &State) -> Role {
    match &s.uid {
        None => Role::Visitor,
        Some(_) => Role::Account {
            consent_at_ms: s.server.as_ref().map(|(_, at)| *at),
        },
    }
}

fn active_of(s: &State) -> Option<Profile> {
    match storage::active(role_of(s), s.local.is_some(), s.server.is_some()) {
        Active::Server => s.server.as_ref().map(|(p, _)| p.clone()),
        Active::Local => s.local.clone(),
        Active::None => None,
    }
}

// ---------------------------------------------------------------------------
// Questions the frame loop asks

/// The profile the model uses, if complete.
pub fn active_profile() -> Option<Profile> {
    st(|s| active_of(s))
}

/// Changes whenever the active profile does.
pub fn version() -> u64 {
    st(|s| s.version)
}

pub fn is_open() -> bool {
    st(|s| s.open)
}

/// True once after a save made from the Réaliste sub-mode.
pub fn take_saved_for_realistic() -> bool {
    st(|s| std::mem::take(&mut s.saved_for_realistic))
}

/// Once per frame: follows the account, reads its row, offers the
/// migration. `altitude`: the ground under the runner or the camera.
pub fn frame(altitude: Option<f64>, readout: serde_json::Value, trail_sub: &str) {
    let first = st(|s| {
        s.altitude = altitude;
        s.readout = readout;
        if s.trail_sub != trail_sub {
            s.trail_sub = trail_sub.to_string();
        }
        !std::mem::replace(&mut s.started, true)
    });
    if first {
        start();
    }
    paint_pill();
    let dev = st(|s| s.dev);
    let uid = if dev {
        Some(DEV_UID.to_string())
    } else {
        crate::account::owner()
    };
    let changed = st(|s| {
        if s.uid != uid {
            s.uid = uid.clone();
            s.server = None;
            s.server_state = Server::Unknown;
            s.migration = false;
            s.version += 1;
            true
        } else {
            false
        }
    });
    if changed && is_open() {
        paint();
    }
    let ready = dev || crate::account::can_sync_now();
    let fetch = st(|s| s.uid.is_some() && s.server_state == Server::Unknown && ready);
    if let (true, Some(uid)) = (fetch, uid) {
        st(|s| s.server_state = Server::Loading);
        wasm_bindgen_futures::spawn_local(load_server(uid));
    }
}

fn start() {
    let dev = window()
        .and_then(|w| w.location().search().ok())
        .is_some_and(|q| q.contains("profil=dev-compte"));
    if dev {
        let _ = js_configure("dev");
        web_sys::console::info_1(&JsValue::from_str(
            "?profil=dev-compte : compte émulé, profil serveur en mémoire (développement uniquement).",
        ));
    }
    let local = read_local();
    st(|s| {
        s.dev = dev;
        s.local = local;
        s.version += 1;
    });
}

async fn load_server(uid: String) {
    let reply: BackendResult<serde_json::Value> = parsed(js_load(&uid).await);
    if st(|s| s.uid.as_deref() != Some(uid.as_str())) {
        return;
    }
    match reply {
        Ok(value) => {
            let row = if value.is_null() {
                None
            } else {
                ProfilPhysioRow::from_json(&value)
            };
            // US-29: a table without the sweat columns yet: the sweat rate
            // of this device's copy (written when the account could not
            // take it) completes the account's profile.
            let no_sweat_columns = !value.is_null() && value.get("sweat_rate_l_h").is_none();
            let row = row.map(|(mut p, at)| {
                if no_sweat_columns {
                    if let Some(local) = read_local() {
                        p.sweat_rate_l_h = local.sweat_rate_l_h;
                        p.sweat_ref_temp_c = local.sweat_ref_temp_c;
                        p.sweat_ref_zone = local.sweat_ref_zone;
                    }
                }
                (p, at)
            });
            let (has_local, later) = st(|s| {
                s.server = row;
                s.server_state = Server::Loaded;
                s.version += 1;
                (s.local.is_some(), later_uids().contains(&uid))
            });
            let has_server = st(|s| s.server.is_some());
            match storage::on_sign_in(has_server, has_local, later) {
                SignIn::OfferMigration => {
                    let local = st(|s| s.local.clone());
                    if let Some(local) = local {
                        open_with(Draft::from_profile(&local), false, true);
                    }
                }
                SignIn::UseServer | SignIn::Nothing => {
                    if is_open() {
                        paint();
                    }
                }
            }
        }
        Err(failure) => {
            web_sys::console::warn_1(&format!("profil : {}", failure.message).into());
            st(|s| s.server_state = Server::Failed);
            if is_open() {
                paint();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The form

/// Opens the form on the active profile (empty without one).
pub fn open(for_realistic: bool) {
    let draft = active_profile()
        .map(|p| Draft::from_profile(&p))
        .unwrap_or_default();
    open_with(draft, for_realistic, false);
}

fn open_with(draft: Draft, for_realistic: bool, migration: bool) {
    // US-28: the profile form and the Sac are exclusive.
    crate::sac::close();
    let first = st(|s| !s.open);
    if first {
        let active = document().and_then(|d| d.active_element());
        st(|s| s.prev_focus = active);
    }
    st(|s| {
        s.open = true;
        s.draft = draft;
        s.errors.clear();
        s.consent_checked = false;
        s.confirm_revoke = false;
        s.migration = migration;
        s.message = None;
        s.saving = false;
        s.for_realistic = for_realistic;
    });
    paint();
    if let Some(input) = element(Field::Mass.id()).and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
        let _ = input.focus();
    }
}

fn close() {
    let (prev, migration, uid) = st(|s| {
        s.open = false;
        s.for_realistic = false;
        s.confirm_revoke = false;
        (
            s.prev_focus.take(),
            std::mem::take(&mut s.migration),
            s.uid.clone(),
        )
    });
    // « Plus tard » to the migration offer: not asked again on this device.
    if let (true, Some(uid)) = (migration, uid) {
        remember_later(&uid);
    }
    paint();
    if let Some(html) = prev.and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = html.focus();
    }
}

fn view_message(s: &State) -> Option<String> {
    if s.message.is_some() {
        return s.message.clone();
    }
    match (s.uid.is_some(), s.server_state) {
        (true, Server::Unknown | Server::Loading) => {
            Some("Lecture du profil de votre compte…".to_string())
        }
        (true, Server::Failed) => {
            Some("Espace en ligne injoignable : le profil de cet appareil est utilisé.".to_string())
        }
        _ => None,
    }
}

fn paint() {
    let Some(host) = element("profil-dialog") else {
        return;
    };
    let html = st(|s| {
        if !s.open {
            return None;
        }
        let message = view_message(s);
        let waiting =
            s.uid.is_some() && matches!(s.server_state, Server::Unknown | Server::Loading);
        Some(form_markup(&FormView {
            draft: &s.draft,
            errors: &s.errors,
            role: role_of(s),
            consent_checked: s.consent_checked,
            confirm_revoke: s.confirm_revoke,
            migration: s.migration,
            message: message.as_deref(),
            saving: s.saving || waiting,
            altitude_m: s.altitude,
        }))
    });
    match html {
        Some(html) => {
            host.set_inner_html(&html);
            let _ = host.remove_attribute("hidden");
        }
        None => {
            let _ = host.set_attribute("hidden", "");
            host.set_inner_html("");
        }
    }
}

/// While typing: the right column, the errors and the badges only (the
/// fields keep their focus and caret).
fn refresh_live() {
    let (derived, errors, est_vo2, est_hr, stock) = st(|s| {
        s.errors = match s.draft.validate(false) {
            Ok(_) => Vec::new(),
            Err(e) => e,
        };
        let p = pyren3d_terrain::physio::params::Params::v1();
        let stock = pyren3d_terrain::physio::profile::parse_number(&s.draft.stock)
            .ok()
            .flatten()
            .filter(|_| s.draft.advanced)
            .unwrap_or_else(|| s.draft.carbs.preset_g(p));
        (
            derived_markup(&s.draft, s.altitude),
            s.errors.clone(),
            s.draft.vo2max_estimated,
            s.draft.hr_max_estimated,
            stock,
        )
    });
    if let Some(el) = element("pf-derived") {
        el.set_inner_html(&derived);
    }
    for f in Field::ALL {
        let text = errors.iter().find(|(g, _)| *g == f).map_or("", |(_, e)| *e);
        if let Some(el) = element(&format!("{}-err", f.id())) {
            el.set_text_content(Some(text));
        }
        if let Some(el) = element(f.id()) {
            if text.is_empty() {
                let _ = el.remove_attribute("aria-invalid");
            } else {
                let _ = el.set_attribute("aria-invalid", "true");
            }
        }
    }
    for (id, shown) in [("pf-vo2max-badge", est_vo2), ("pf-hrmax-badge", est_hr)] {
        if let Some(el) = element(id) {
            if shown {
                let _ = el.remove_attribute("hidden");
            } else {
                let _ = el.set_attribute("hidden", "");
            }
        }
    }
    if let Some(el) = element("pf-stock-value") {
        el.set_text_content(Some(&format!("{stock:.0}\u{202f}g")));
    }
}

/// Reads every field of the page into the draft.
fn read_fields() {
    for f in Field::ALL {
        if let Some(input) = element(f.id()).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
            let value = input.value();
            st(|s| s.draft.set(f, &value));
        }
    }
    if let Some(check) = element("pf-consent").and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
        let checked = check.checked();
        st(|s| s.consent_checked = checked);
    }
}

/// « Estimer »: the value and its method, or the missing fields, inline
/// under the field (US-33, P1-3).
fn estimate(which: &str) {
    read_fields();
    st(|s| {
        s.draft.estimate_with_note(which != "hrmax");
    });
    paint();
    refresh_live();
}

fn save() {
    read_fields();
    let checked = st(|s| {
        (
            s.draft.validate(true),
            role_of(s),
            s.consent_checked,
            s.uid.clone(),
        )
    });
    let (result, role, consent, uid) = checked;
    let profile = match result {
        Ok(p) => p,
        Err(errors) => {
            st(|s| {
                s.errors = errors;
                s.message = Some("Vérifiez les champs signalés.".into());
            });
            paint();
            return;
        }
    };
    match storage::plan_save(role, consent, js_sys::Date::now()) {
        SavePlan::Local => {
            write_local(&profile);
            st(|s| {
                s.local = Some(profile);
                s.version += 1;
                s.migration = false;
                s.saved_for_realistic = s.for_realistic;
            });
            close();
            toast_ok("Profil coureur", "enregistré sur cet appareil", None);
        }
        SavePlan::Server { consent_at_ms } => {
            let Some(uid) = uid else {
                return;
            };
            st(|s| {
                s.saving = true;
                s.message = None;
            });
            paint();
            wasm_bindgen_futures::spawn_local(async move {
                let row = ProfilPhysioRow::new(&uid, &profile, consent_at_ms);
                let text = row.to_json(true).to_string();
                let mut reply = parsed(js_save(&text).await);
                // US-29: a table without the sweat columns yet: the profile
                // is saved once more without them (one retry, no loop); the
                // sweat rate stays in the local copy.
                let mut sweat_kept_local = false;
                if let Err(f) = &reply {
                    let missing = pyren3d_terrain::physio::profile::SWEAT_COLUMNS
                        .iter()
                        .any(|c| {
                            pyren3d_terrain::physio::sac::missing_column(
                                f.code.as_deref(),
                                &f.message,
                                c,
                            )
                        });
                    if missing {
                        sweat_kept_local = true;
                        reply = parsed(js_save(&row.to_json(false).to_string()).await);
                    }
                }
                if sweat_kept_local && reply.is_ok() {
                    write_local(&profile);
                }
                match reply {
                    Ok(_) => {
                        st(|s| {
                            s.server = Some((profile, consent_at_ms));
                            s.server_state = Server::Loaded;
                            s.version += 1;
                            s.saving = false;
                            s.migration = false;
                            s.saved_for_realistic = s.for_realistic;
                        });
                        close();
                        toast_ok(
                            "Profil coureur",
                            "enregistré dans votre compte",
                            sweat_kept_local.then_some(
                                "Taux de sueur gardé sur cet appareil (base du compte à mettre à jour).",
                            ),
                        );
                    }
                    Err(failure) => {
                        st(|s| {
                            s.saving = false;
                            s.message = Some(format!(
                                "Enregistrement dans le compte impossible ({}). Rien n’a été envoyé ni modifié.",
                                if failure.network {
                                    "espace en ligne injoignable".to_string()
                                } else {
                                    failure.message
                                }
                            ));
                        });
                        paint();
                    }
                }
            });
        }
    }
}

fn revoke() {
    let (role, uid, server) = st(|s| (role_of(s), s.uid.clone(), s.server.clone()));
    let (Some(_plan), Some(uid), Some((profile, _))) = (storage::plan_revoke(role), uid, server)
    else {
        return;
    };
    st(|s| s.saving = true);
    paint();
    wasm_bindgen_futures::spawn_local(async move {
        match parsed(js_remove(&uid).await) {
            Ok(_) => {
                // US-32: the bilan's HR came from this profile (6.3).
                crate::sortie::forget_bilan();
                write_local(&profile);
                st(|s| {
                    s.local = Some(profile);
                    s.server = None;
                    s.saving = false;
                    s.confirm_revoke = false;
                    s.version += 1;
                });
                paint();
                toast_ok(
                    "Profil coureur",
                    "supprimé du compte",
                    Some("Accord retiré. Une copie reste sur cet appareil."),
                );
            }
            Err(failure) => {
                st(|s| {
                    s.saving = false;
                    s.message = Some(format!(
                        "Suppression impossible ({}). Réessayez.",
                        if failure.network {
                            "espace en ligne injoignable".to_string()
                        } else {
                            failure.message
                        }
                    ));
                });
                paint();
                toast_error("Profil coureur", "suppression impossible", None);
            }
        }
    });
}

fn action(name: &str, value: Option<String>) {
    match name {
        "close" => close(),
        "save" => save(),
        "est-vo2" => estimate("vo2"),
        "est-hrmax" => estimate("hrmax"),
        "carbs" => {
            read_fields();
            if let Some(c) = value.as_deref().and_then(Carbs::parse) {
                st(|s| s.draft.carbs = c);
            }
            paint();
        }
        "tkind" => {
            read_fields();
            let kind = if value.as_deref() == Some("pace") {
                ThresholdKind::Pace
            } else {
                ThresholdKind::Hr
            };
            st(|s| {
                if s.draft.threshold_kind != kind {
                    s.draft.threshold_kind = kind;
                    s.draft.threshold.clear();
                }
            });
            paint();
        }
        "advanced" => {
            read_fields();
            st(|s| s.draft.advanced = !s.draft.advanced);
            paint();
        }
        // US-29: the zone of the sweat-rate measurement (click again: none).
        "szone" => {
            read_fields();
            let z = value.as_deref().and_then(|v| v.parse::<u8>().ok());
            st(|s| {
                s.draft.sweat_zone = if s.draft.sweat_zone == z { None } else { z };
            });
            paint();
        }
        "revoke" => {
            read_fields();
            st(|s| {
                s.confirm_revoke = true;
                s.message = None;
            });
            paint();
        }
        "revoke-cancel" => {
            st(|s| s.confirm_revoke = false);
            paint();
        }
        "revoke-confirm" => revoke(),
        _ => {}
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
    // US-33 (S-2): the HUD pill opens the form.
    if let Some(pill) = document.get_element_by_id("profil-pill") {
        listen(&pill, "click", |event: MouseEvent| {
            event.prevent_default();
            event.stop_propagation();
            if is_open() {
                close();
            } else {
                open(false);
            }
        });
    }
    if let Some(host) = document.get_element_by_id("profil-dialog") {
        listen(&host, "click", |event: MouseEvent| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            event.stop_propagation();
            if target.id() == "profil-dialog" {
                close();
                return;
            }
            let Some(button) = target.closest("[data-pf]").ok().flatten() else {
                return;
            };
            let name = button.get_attribute("data-pf").unwrap_or_default();
            action(&name, button.get_attribute("data-v"));
        });
        listen(&host, "input", |event: Event| {
            let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            if input.id() == "pf-consent" {
                st(|s| s.consent_checked = input.checked());
                return;
            }
            if let Some(field) = Field::from_id(&input.id()) {
                let value = input.value();
                // A typed input in an estimate's field makes its note stale.
                let stale = st(|s| {
                    s.draft.set(field, &value);
                    s.message = None;
                    let stale = matches!(
                        field,
                        Field::Vo2max | Field::HrMax | Field::HrRest | Field::Age
                    ) && s.draft.estimate_note.is_some();
                    if stale {
                        s.draft.estimate_note = None;
                    }
                    stale
                });
                if stale {
                    for id in ["pf-vo2max-est", "pf-hrmax-est"] {
                        if let Some(el) = element(id) {
                            el.remove();
                        }
                    }
                }
                refresh_live();
            }
        });
        listen(&host, "change", |event: Event| {
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == "pf-consent")
            {
                st(|s| s.consent_checked = input.checked());
            }
        });
        listen(&host, "submit", |event: Event| {
            event.prevent_default();
            save();
        });
    }
    // While the form is open, no viewer shortcut fires (capture phase on
    // `window`, before the viewer's handler); Escape closes it. Typing
    // still reaches the fields (default actions).
    if let Some(window) = window() {
        let handler = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            if !is_open() {
                return;
            }
            event.stop_immediate_propagation();
            match event.code().as_str() {
                "Escape" => {
                    event.prevent_default();
                    if st(|s| s.confirm_revoke) {
                        action("revoke-cancel", None);
                    } else {
                        close();
                    }
                }
                "Enter" | "NumpadEnter" => {
                    let in_field = event
                        .target()
                        .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                        .is_some_and(|i| i.type_() == "text");
                    if in_field {
                        event.prevent_default();
                        save();
                    }
                }
                _ => {}
            }
        });
        let _ = window.add_event_listener_with_callback_and_bool(
            "keydown",
            handler.as_ref().unchecked_ref(),
            true,
        );
        handler.forget();
        expose_hooks(&window);
    }
}

fn info_json() -> String {
    st(|s| {
        let role = role_of(s);
        let active = active_of(s);
        let which = match storage::active(role, s.local.is_some(), s.server.is_some()) {
            Active::Server => "server",
            Active::Local => "local",
            Active::None => "none",
        };
        serde_json::json!({
            "role": role.key(),
            "dev": s.dev,
            "has_local": s.local.is_some(),
            "has_server": s.server.is_some(),
            "server_state": format!("{:?}", s.server_state).to_lowercase(),
            "consent_at": s.server.as_ref().map(|(_, at)| pyren3d_terrain::physio::profile::iso_utc(*at)),
            "active": which,
            "profile": active,
            "estimated": active.as_ref().map(|p| serde_json::json!({
                "vo2max": p.vo2max_estimated,
                "hr_max": p.hr_max_estimated,
            })),
            "open": s.open,
            "migration": s.migration,
            "confirm_revoke": s.confirm_revoke,
            "draft": {
                "mass": s.draft.mass, "vo2max": s.draft.vo2max, "hr_max": s.draft.hr_max,
                "hr_rest": s.draft.hr_rest, "age": s.draft.age, "threshold": s.draft.threshold,
                "carbs": s.draft.carbs.key(), "vo2max_estimated": s.draft.vo2max_estimated,
                "hr_max_estimated": s.draft.hr_max_estimated,
                "sweat_rate": s.draft.sweat_rate, "sweat_temp": s.draft.sweat_temp,
                "sweat_zone": s.draft.sweat_zone,
                "estimate_note": s.draft.estimate_note.as_ref().map(|n| serde_json::json!({
                    "field": n.field.id(), "ok": n.ok, "text": n.text, "method": n.method,
                })),
            },
            "errors": s.errors.iter().map(|(f, e)| serde_json::json!({"field": f.id(), "message": e})).collect::<Vec<_>>(),
            "message": view_message(s),
            "altitude": s.altitude,
            "readout": s.readout,
            "trail_submode": s.trail_sub,
        })
        .to_string()
    })
}

/// `pyren3dProfilSet({...})`, for tests and screenshots: opens the form if
/// needed, then `fields` (`{mass, vo2max, hr_max, hr_rest, age, threshold,
/// stock}` as typed), `carbs`, `estimate` (`"hrmax"` or `"vo2"`),
/// `consent` (ticks the box), then one of `save`, `revoke`, `confirm`,
/// `close`.
fn debug_set(options: JsValue) {
    let text = js_sys::JSON::stringify(&options)
        .ok()
        .and_then(|t| t.as_string())
        .unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if !is_open() {
        open(false);
    }
    if let Some(fields) = v.get("fields").and_then(|f| f.as_object()) {
        for (key, value) in fields {
            let field = match key.as_str() {
                "mass" => Field::Mass,
                "vo2max" => Field::Vo2max,
                "hr_max" => Field::HrMax,
                "hr_rest" => Field::HrRest,
                "age" => Field::Age,
                "threshold" => Field::Threshold,
                "stock" => Field::Stock,
                "sweat_rate" => Field::SweatRate,
                "sweat_temp" => Field::SweatTemp,
                "sweat_zone" => {
                    let z = value.as_u64().map(|z| z.clamp(1, 5) as u8);
                    st(|s| s.draft.sweat_zone = z);
                    continue;
                }
                _ => continue,
            };
            let text = value
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| value.to_string());
            if field == Field::Stock {
                st(|s| s.draft.advanced = true);
            }
            st(|s| s.draft.set(field, &text));
        }
        paint();
        refresh_live();
    }
    if let Some(c) = v.get("carbs").and_then(|c| c.as_str()) {
        action("carbs", Some(c.to_string()));
    }
    if let Some(which) = v.get("estimate").and_then(|e| e.as_str()) {
        estimate(which);
    }
    if v.get("consent").and_then(|c| c.as_bool()) == Some(true) {
        if let Some(check) =
            element("pf-consent").and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
        {
            check.set_checked(true);
        }
        st(|s| s.consent_checked = true);
    }
    if v.get("save").and_then(|c| c.as_bool()) == Some(true) {
        save();
    } else if v.get("revoke").and_then(|c| c.as_bool()) == Some(true) {
        action("revoke", None);
    } else if v.get("confirm").and_then(|c| c.as_bool()) == Some(true) {
        action("revoke-confirm", None);
    } else if v.get("close").and_then(|c| c.as_bool()) == Some(true)
        || v.get("cancel").and_then(|c| c.as_bool()) == Some(true)
    {
        close();
    }
}

fn expose_hooks(window: &web_sys::Window) {
    let info = Closure::<dyn FnMut() -> String>::new(info_json);
    let _ = js_sys::Reflect::set(window, &"pyren3dProfilInfo".into(), info.as_ref());
    info.forget();
    let open_hook = Closure::<dyn FnMut()>::new(|| open(false));
    let _ = js_sys::Reflect::set(window, &"pyren3dProfilOpen".into(), open_hook.as_ref());
    open_hook.forget();
    let set = Closure::<dyn FnMut(JsValue)>::new(debug_set);
    let _ = js_sys::Reflect::set(window, &"pyren3dProfilSet".into(), set.as_ref());
    set.forget();
}
