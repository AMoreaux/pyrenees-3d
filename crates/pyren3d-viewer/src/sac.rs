//! « Sac » (US-28) in the page: the panel (`#sac-dialog`, touche O), where
//! the Sac lives (`localStorage` for everybody; the account's `public.sac`
//! row too when signed in), the bridge to `sac.js` (`window.pyren3dSac`),
//! and the hooks `pyren3dSacInfo()`, `pyren3dSacOpen(bool)`,
//! `pyren3dSacSet({...})` and `pyren3dSacEat(index)`; US-29 adds the Eau
//! column (containers, « Boire », « Remplir »), `pyren3dSacSet({
//! contenants })`, `pyren3dSacDrink()` and `pyren3dSacRefill()`. An account
//! whose table has no `contenants` column yet (migration
//! `20261211200000_hydratation.sql` not applied) keeps its food saved, the
//! water locally only, with one discreet message (no retry loop).
//!
//! The decisions and the markup are pure and tested in
//! `pyren3d_terrain::physio::{sac, sac_ui}`. Like `profil`, this module keeps
//! its own state; the frame loop (`app_sac.rs`) hands it a [`Ctx`] each frame
//! (forecast banner, the run's stock and gut pool, where « Partir en
//! Réaliste » starts) and takes its [`SacAction`]s (« Manger », « Partir »).
//!
//! The panel does not capture the keyboard (the run goes on, no pause):
//! only Escape (closes the form, then the panel) is taken while it is open;
//! O toggles it from `app.rs`. Food items are not health data: no consent.
//! Nothing here is broadcast (US-24).
//!
//! DEV ONLY: `?sac=dev-compte` (or `?profil=dev-compte`) emulates a signed-in
//! account whose row lives in memory in `sac.js`; `?sac=dev-sans-table`
//! emulates an account whose table is missing. Off by default.

use std::cell::RefCell;

use pyren3d_terrain::physio::hydratation::{
    Contenant, ContenantDraft, ContenantField, StockContenant, SweatFactors,
};
use pyren3d_terrain::physio::hydratation_ui::{
    water_dynamic_texts, ContenantFormView, NearPoint, WaterPanel, WaterRunView,
};
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::points_eau::RouteWater;
use pyren3d_terrain::physio::sac::{
    self as core, parse_duration_h, ArticleDraft, ArticleField, CarbKind, Sac, SacRow, SignIn,
    StockItem, LOCAL_KEY,
};
use pyren3d_terrain::physio::sac_ui::{
    dynamic_texts, panel_markup_with, planned, Banner, DurationView, FormView, PanelView, RunView,
    StartFrom,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent};

use crate::backend::{parsed, BackendResult};

const DEV_UID: &str = "dev-compte";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = pyren3dSac, js_name = configure, catch)]
    fn js_configure(mode: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dSac, js_name = load, catch)]
    async fn js_load(uid: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = pyren3dSac, js_name = save, catch)]
    async fn js_save(row: &str) -> Result<JsValue, JsValue>;
}

/// What the frame loop must do.
#[derive(Clone, Debug, PartialEq)]
pub enum SacAction {
    /// « Manger » on the run's stock item.
    Eat(usize),
    /// « Partir en Réaliste ».
    Go,
    /// US-29 « Boire » (one gorgée).
    Drink,
    /// US-29 « Remplir » (within 15 m of a water point).
    Refill,
}

/// US-29: the run's water seen from the Sac (copied each frame of the
/// Réaliste).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaterSnap {
    pub stock: Vec<StockContenant>,
    pub paused: bool,
    pub refill_left_s: f64,
    pub units_to_fill: usize,
    pub water_left_l: f64,
    pub drunk_l: f64,
    pub lost_l: f64,
    pub deficit: f64,
    pub max_deficit: f64,
    pub replacement: f64,
    pub fluid_factor: f64,
    pub cap: f64,
    pub factors: SweatFactors,
    pub carried_kg: f64,
    pub refills: u32,
    pub near: Option<NearPoint>,
    pub near_index: Option<usize>,
    pub can_refill: bool,
}

/// Where « Partir en Réaliste » starts, as the frame loop sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Start {
    Route(String),
    Trail,
    #[default]
    View,
    Running,
}

/// The run seen from the Sac (copied each frame of the Réaliste).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunSnap {
    pub stock: Vec<StockItem>,
    pub paused: bool,
    pub pending_g: f64,
    pub waiting_g: f64,
    pub rate_g_h: f64,
    pub cap_g_h: f64,
    pub eaten_g: f64,
    pub absorbed_g: f64,
    pub since_intake_s: f64,
    pub portions: u32,
    /// The run's reminder setting (follows the Sac's `rappel_actif`).
    pub reminder_enabled: bool,
}

/// What the frame loop tells the Sac each frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Ctx {
    pub banner: Banner,
    /// The altitude the banner is at (rounded to 100 m) and whose it is.
    pub banner_altitude_m: f64,
    pub reference: &'static str,
    pub run: Option<RunSnap>,
    /// The US-27 estimate of the route of « Partir en Réaliste »: seconds.
    pub route_s: Option<f64>,
    pub start: Start,
    pub reminders_shown: u32,
    pub reminder_text: Option<String>,
    /// US-29: the run's water, the sweat line, the route's water points,
    /// the water pill on screen.
    pub water: Option<WaterSnap>,
    pub sweat_line: String,
    pub route_water: Option<RouteWater>,
    pub water_pill: Option<String>,
}

impl Default for Ctx {
    fn default() -> Self {
        Self {
            banner: Banner {
                line: "Prévision en cours de chargement…".into(),
                note: None,
                credit: false,
            },
            banner_altitude_m: 0.0,
            reference: "view",
            run: None,
            route_s: None,
            start: Start::View,
            reminders_shown: 0,
            reminder_text: None,
            water: None,
            sweat_line: String::new(),
            route_water: None,
            water_pill: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Server {
    Unknown,
    Loading,
    Loaded,
    Failed,
}

struct State {
    started: bool,
    dev: Option<&'static str>,
    uid: Option<String>,
    server: Server,
    sac: Sac,
    version: u64,
    open: bool,
    /// The inline form: `(editing, draft)`.
    form: Option<(Option<usize>, ArticleDraft)>,
    errors: Vec<(ArticleField, &'static str)>,
    duree_text: String,
    duree_error: Option<&'static str>,
    message: Option<String>,
    last_error: Option<String>,
    saving: bool,
    resave: bool,
    ctx: Ctx,
    painted: String,
    actions: Vec<SacAction>,
    /// US-29: the container form `(editing, draft)` and its errors.
    wform: Option<(Option<usize>, ContenantDraft)>,
    werrors: Vec<(ContenantField, &'static str)>,
    /// The account's table has no `contenants` column yet.
    water_column_missing: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            started: false,
            dev: None,
            uid: None,
            server: Server::Unknown,
            sac: Sac::default(),
            version: 0,
            open: false,
            form: None,
            errors: Vec::new(),
            duree_text: String::new(),
            duree_error: None,
            message: None,
            last_error: None,
            saving: false,
            resave: false,
            ctx: Ctx::default(),
            painted: String::new(),
            actions: Vec::new(),
            wform: None,
            werrors: Vec::new(),
            water_column_missing: false,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn st<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn window() -> Option<web_sys::Window> {
    web_sys::window()
}

fn element(id: &str) -> Option<Element> {
    window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))
}

fn storage() -> Option<web_sys::Storage> {
    window().and_then(|w| w.local_storage().ok().flatten())
}

fn read_local() -> Option<Sac> {
    let text = storage()?.get_item(LOCAL_KEY).ok().flatten()?;
    Sac::from_local_json(&text)
}

fn write_local(sac: &Sac) {
    if let Some(s) = storage() {
        let _ = s.set_item(LOCAL_KEY, &sac.to_local_json());
    }
}

fn alimentation() -> &'static pyren3d_terrain::physio::params::Alimentation {
    &Params::v1().alimentation
}

// ---------------------------------------------------------------------------
// Questions and orders of the frame loop

/// The Sac in use (the preparation).
pub fn current() -> Sac {
    st(|s| s.sac.clone())
}

/// Changes whenever the Sac does.
pub fn version() -> u64 {
    st(|s| s.version)
}

pub fn is_open() -> bool {
    st(|s| s.open)
}

pub fn take_actions() -> Vec<SacAction> {
    st(|s| std::mem::take(&mut s.actions))
}

pub fn toggle() {
    if is_open() {
        close();
    } else {
        open();
    }
}

pub fn open() {
    st(|s| {
        s.open = true;
        s.form = None;
        s.errors.clear();
        s.wform = None;
        s.werrors.clear();
        s.duree_text = s
            .sac
            .duree_prevue_h
            .map(|h| format!("{h}").replace('.', ","))
            .unwrap_or_default();
        s.duree_error = None;
        s.painted.clear();
    });
    paint();
}

pub fn close() {
    let was = st(|s| std::mem::replace(&mut s.open, false));
    if was {
        st(|s| {
            s.form = None;
            s.painted.clear();
        });
        paint();
    }
}

/// Once per frame: follows the account, reads its row, paints.
pub fn frame(ctx: Ctx) {
    let first = st(|s| {
        s.ctx = ctx;
        !std::mem::replace(&mut s.started, true)
    });
    if first {
        start();
    }
    let dev = st(|s| s.dev);
    let uid = if dev.is_some() {
        Some(DEV_UID.to_string())
    } else {
        crate::account::owner()
    };
    st(|s| {
        if s.uid != uid {
            s.uid = uid.clone();
            s.server = Server::Unknown;
            s.water_column_missing = false;
            s.last_error = None;
            s.message = None;
        }
    });
    let ready = dev.is_some() || crate::account::can_sync_now();
    let fetch = st(|s| s.uid.is_some() && s.server == Server::Unknown && ready);
    if let (true, Some(uid)) = (fetch, uid) {
        st(|s| s.server = Server::Loading);
        wasm_bindgen_futures::spawn_local(load_server(uid));
    }
    if is_open() {
        paint_if_changed();
    }
}

fn start() {
    let search = window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    let dev = if search.contains("sac=dev-sans-table") {
        Some("dev-missing")
    } else if search.contains("sac=dev-compte") || search.contains("profil=dev-compte") {
        Some("dev")
    } else {
        None
    };
    if let Some(mode) = dev {
        let _ = js_configure(mode);
        web_sys::console::info_1(&JsValue::from_str(
            "?sac=dev-… : compte émulé, sac serveur en mémoire (développement uniquement).",
        ));
    }
    let local = read_local().unwrap_or_default();
    st(|s| {
        s.dev = dev;
        s.sac = local;
        s.version += 1;
    });
}

fn failure_text(f: &pyren3d_terrain::AuthFailure) -> String {
    if f.network {
        "espace en ligne injoignable".into()
    } else if f.code.as_deref() == Some("PGRST205") || f.code.as_deref() == Some("42P01") {
        "table du sac absente".into()
    } else if f.message.is_empty() {
        "erreur du serveur".into()
    } else {
        f.message.clone()
    }
}

async fn load_server(uid: String) {
    let reply: BackendResult<serde_json::Value> = parsed(js_load(&uid).await);
    if st(|s| s.uid.as_deref() != Some(uid.as_str())) {
        return;
    }
    match reply {
        Ok(value) => {
            let local = st(|s| s.sac.clone());
            // US-29: a table without `contenants` yet: the local water stays.
            let no_column = !value.is_null() && value.get(core::WATER_COLUMN).is_none();
            let row = if value.is_null() {
                None
            } else {
                SacRow::sac_from_json(&value).map(|mut sac| {
                    if no_column {
                        sac.contenants = local.contenants.clone();
                    }
                    sac
                })
            };
            if no_column {
                st(|s| s.water_column_missing = true);
            }
            st(|s| s.server = Server::Loaded);
            match core::on_sign_in(row.is_some(), &local) {
                SignIn::UseServer => {
                    if let Some(sac) = row {
                        write_local(&sac);
                        st(|s| {
                            s.sac = sac;
                            s.version += 1;
                            s.painted.clear();
                        });
                    }
                }
                SignIn::UploadLocal => save_server(),
                SignIn::Nothing => {}
            }
        }
        Err(failure) => {
            let text = failure_text(&failure);
            web_sys::console::warn_1(&format!("sac : {text}").into());
            st(|s| {
                s.server = Server::Failed;
                s.last_error = Some(text.clone());
                s.message = Some(format!(
                    "Compte : sac injoignable ({text}). La copie de cet appareil est utilisée."
                ));
                s.painted.clear();
            });
        }
    }
}

/// Stores the Sac: always locally; in the account when its row could be
/// read. One request at a time; a change during it sends once more after
/// (no retry loop on failure: the next change tries again).
fn persist() {
    let sac = st(|s| {
        s.version += 1;
        s.painted.clear();
        s.sac.clone()
    });
    write_local(&sac);
    save_server();
}

fn save_server() {
    let (uid, ok, busy) = st(|s| (s.uid.clone(), s.server == Server::Loaded, s.saving));
    let Some(uid) = uid.filter(|_| ok) else {
        return;
    };
    if busy {
        st(|s| s.resave = true);
        return;
    }
    st(|s| s.saving = true);
    wasm_bindgen_futures::spawn_local(async move {
        let (row, with_water) = st(|s| (SacRow::new(&uid, &s.sac), !s.water_column_missing));
        let text = row.to_json(with_water).to_string();
        let reply = parsed(js_save(&text).await);
        let again = st(|s| {
            s.saving = false;
            match &reply {
                Ok(_) => {
                    s.last_error = None;
                    s.message = s
                        .water_column_missing
                        .then(|| WATER_COLUMN_MESSAGE.to_string());
                }
                // US-29: the column is missing: once more without it (the
                // flag stops any loop), the water kept on this device.
                Err(f)
                    if with_water
                        && core::missing_column(
                            f.code.as_deref(),
                            &f.message,
                            core::WATER_COLUMN,
                        ) =>
                {
                    s.water_column_missing = true;
                    s.resave = true;
                    s.message = Some(WATER_COLUMN_MESSAGE.to_string());
                }
                Err(f) => {
                    let t = failure_text(f);
                    s.message = Some(format!(
                        "Enregistré sur cet appareil ; compte injoignable ({t})."
                    ));
                    s.last_error = Some(t);
                }
            }
            s.painted.clear();
            let missing_retry = with_water && s.water_column_missing && reply.is_err();
            std::mem::take(&mut s.resave) && (reply.is_ok() || missing_retry)
        });
        if again {
            save_server();
        }
    });
}

/// US-29: the account's table predates the water column.
const WATER_COLUMN_MESSAGE: &str =
    "Compte : l’eau du sac est gardée sur cet appareil (base du compte à mettre à jour).";

// ---------------------------------------------------------------------------
// Painting

fn storage_line(s: &State) -> &'static str {
    match (&s.uid, s.server) {
        (Some(_), Server::Loaded) => "Enregistré dans votre compte et sur cet appareil",
        (Some(_), Server::Unknown | Server::Loading) => "Lecture du sac de votre compte…",
        _ => "Enregistré sur cet appareil",
    }
}

fn with_view<R>(s: &State, blank: bool, f: impl FnOnce(&PanelView<'_>, &WaterPanel<'_>) -> R) -> R {
    let wrun = s.ctx.water.as_ref().map(|w| WaterRunView {
        stock: &w.stock,
        paused: w.paused,
        refill_left_s: w.refill_left_s,
        units_to_fill: w.units_to_fill,
        drunk_l: w.drunk_l,
        lost_l: w.lost_l,
        deficit: w.deficit,
        rate_l_h: w.factors.rate_l_h,
        near: w.near.as_ref(),
        can_refill: w.can_refill,
    });
    let water = WaterPanel {
        contenants: &s.sac.contenants,
        form: s.wform.as_ref().map(|(editing, draft)| ContenantFormView {
            editing: *editing,
            draft,
            errors: &s.werrors,
        }),
        sweat_line: &s.ctx.sweat_line,
        route: s.ctx.route_water,
        run: wrun,
        blank_dynamic: blank,
    };
    let run = s.ctx.run.as_ref().map(|r| RunView {
        stock: &r.stock,
        paused: r.paused,
        pending_g: r.pending_g,
        waiting_g: r.waiting_g,
        rate_g_h: r.rate_g_h,
        cap_g_h: r.cap_g_h,
        eaten_g: r.eaten_g,
    });
    let form = s.form.as_ref().map(|(editing, draft)| FormView {
        editing: *editing,
        draft,
        errors: &s.errors,
    });
    let duration = match s.ctx.route_s {
        Some(seconds) => DurationView::Route { seconds },
        None => DurationView::Field {
            text: &s.duree_text,
            error: s.duree_error,
        },
    };
    let start = match &s.ctx.start {
        Start::Route(name) => StartFrom::Route(name),
        Start::Trail => StartFrom::Trail,
        Start::View => StartFrom::View,
        Start::Running => StartFrom::Running,
    };
    let view = PanelView {
        sac: &s.sac,
        run,
        banner: &s.ctx.banner,
        form,
        duration,
        storage: storage_line(s),
        message: s.message.as_deref(),
        start,
        blank_dynamic: blank,
    };
    f(&view, &water)
}

fn host() -> Option<Element> {
    element("sac-dialog")
}

fn paint() {
    let Some(host) = host() else {
        return;
    };
    let html = st(|s| {
        if !s.open {
            return None;
        }
        s.painted = with_view(s, true, |v, w| {
            panel_markup_with(alimentation(), v, Some(w))
        });
        Some(with_view(s, false, |v, w| {
            panel_markup_with(alimentation(), v, Some(w))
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

/// Rebuilds the panel only when its structure changed (so a field keeps its
/// focus and caret); the per-frame texts are written by id.
fn paint_if_changed() {
    let changed = st(|s| {
        with_view(s, true, |v, w| {
            panel_markup_with(alimentation(), v, Some(w))
        }) != s.painted
    });
    if changed {
        paint();
        return;
    }
    let texts = st(|s| {
        with_view(s, false, |v, w| {
            let mut t = dynamic_texts(alimentation(), v);
            t.extend(water_dynamic_texts(w));
            t
        })
    });
    for (id, text) in texts {
        if let Some(el) = element(id) {
            if el.text_content().as_deref() != Some(text.as_str()) {
                el.set_text_content(Some(&text));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Actions

fn read_form() {
    for f in ArticleField::ALL {
        if let Some(input) = element(f.id()).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
            let value = input.value();
            st(|s| {
                if let Some((_, d)) = s.form.as_mut() {
                    d.set(f, &value);
                }
            });
        }
    }
}

fn save_form() {
    read_form();
    let result = st(|s| -> Option<bool> {
        let (editing, draft) = s.form.clone()?;
        Some(match draft.validate() {
            Ok(article) => {
                match editing {
                    Some(i) if i < s.sac.articles.len() => s.sac.articles[i] = article,
                    Some(_) => {}
                    None => {
                        if let Err(e) = s.sac.add(article) {
                            s.message = Some(e.to_string());
                            return Some(false);
                        }
                    }
                }
                s.form = None;
                s.errors.clear();
                true
            }
            Err(errors) => {
                s.errors = errors;
                false
            }
        })
    });
    match result {
        Some(true) => persist(),
        Some(false) => {
            st(|s| s.painted.clear());
        }
        None => {}
    }
    paint();
}

/// US-29: the container form's inputs into its draft.
fn read_wform() {
    for f in ContenantField::ALL {
        if let Some(input) = element(f.id()).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
            let value = input.value();
            st(|s| {
                if let Some((_, d)) = s.wform.as_mut() {
                    d.set(f, &value);
                }
            });
        }
    }
}

fn save_wform() {
    read_wform();
    let result = st(|s| -> Option<bool> {
        let (editing, draft) = s.wform.clone()?;
        Some(match draft.validate() {
            Ok(c) => {
                match editing {
                    Some(i) if i < s.sac.contenants.len() => s.sac.contenants[i] = c,
                    Some(_) => {}
                    None => {
                        if let Err(e) = s.sac.add_contenant(c) {
                            s.message = Some(e.to_string());
                            return Some(false);
                        }
                    }
                }
                s.wform = None;
                s.werrors.clear();
                true
            }
            Err(errors) => {
                s.werrors = errors;
                false
            }
        })
    });
    match result {
        Some(true) => persist(),
        Some(false) => st(|s| s.painted.clear()),
        None => {}
    }
    paint();
}

/// Sets the planned duration from the field (`persist` on change only).
fn duration_input(text: &str, persist_now: bool) {
    let changed = st(|s| {
        s.duree_text = text.to_string();
        match parse_duration_h(text) {
            Ok(h) => {
                s.duree_error = None;
                let changed = s.sac.duree_prevue_h != h;
                s.sac.duree_prevue_h = h;
                changed
            }
            Err(e) => {
                s.duree_error = Some(e);
                false
            }
        }
    });
    if let Some(el) = element("sac-duree-err") {
        el.set_text_content(Some(st(|s| s.duree_error).unwrap_or("")));
    }
    if persist_now || changed {
        if persist_now {
            persist();
        } else {
            st(|s| s.version += 1);
        }
    }
}

fn action(name: &str, index: Option<usize>, value: Option<String>) {
    match name {
        "close" => close(),
        "add" => {
            st(|s| {
                s.form = Some((None, ArticleDraft::default()));
                s.errors.clear();
                s.message = None;
            });
            paint();
            focus(ArticleField::Nom.id());
        }
        "edit" => {
            if let Some(i) = index {
                st(|s| {
                    if let Some(a) = s.sac.articles.get(i) {
                        s.form = Some((Some(i), ArticleDraft::from_article(a)));
                        s.errors.clear();
                    }
                });
                paint();
                focus(ArticleField::Nom.id());
            }
        }
        "del" => {
            let removed = st(|s| match index.filter(|i| *i < s.sac.articles.len()) {
                Some(i) => {
                    s.sac.articles.remove(i);
                    s.form = None;
                    true
                }
                None => false,
            });
            if removed {
                persist();
                paint();
            }
        }
        "cancel" => {
            st(|s| {
                s.form = None;
                s.errors.clear();
            });
            paint();
        }
        "save" => save_form(),
        "kind" => {
            read_form();
            if let Some(k) = value.as_deref().and_then(CarbKind::parse) {
                st(|s| {
                    if let Some((_, d)) = s.form.as_mut() {
                        d.kind = k;
                    }
                });
            }
            paint();
        }
        "rappel" => {
            st(|s| s.sac.rappel_actif = !s.sac.rappel_actif);
            persist();
            paint();
        }
        "eat" => {
            if let Some(i) = index {
                st(|s| s.actions.push(SacAction::Eat(i)));
            }
        }
        "go" => {
            st(|s| s.actions.push(SacAction::Go));
        }
        // US-29: the Eau column.
        "drink" => st(|s| s.actions.push(SacAction::Drink)),
        "refill" => st(|s| s.actions.push(SacAction::Refill)),
        "wadd" => {
            st(|s| {
                s.wform = Some((None, ContenantDraft::default()));
                s.werrors.clear();
                s.message = None;
            });
            paint();
            focus(ContenantField::Nom.id());
        }
        "wedit" => {
            if let Some(i) = index {
                st(|s| {
                    if let Some(c) = s.sac.contenants.get(i) {
                        s.wform = Some((Some(i), ContenantDraft::from_contenant(c)));
                        s.werrors.clear();
                    }
                });
                paint();
                focus(ContenantField::Nom.id());
            }
        }
        "wdel" => {
            let removed = st(|s| match index.filter(|i| *i < s.sac.contenants.len()) {
                Some(i) => {
                    s.sac.contenants.remove(i);
                    s.wform = None;
                    true
                }
                None => false,
            });
            if removed {
                persist();
                paint();
            }
        }
        "wcancel" => {
            st(|s| {
                s.wform = None;
                s.werrors.clear();
            });
            paint();
        }
        "wsave" => save_wform(),
        "wplein" => {
            read_wform();
            st(|s| {
                if let Some((_, d)) = s.wform.as_mut() {
                    d.plein = !d.plein;
                }
            });
            paint();
        }
        _ => {}
    }
}

fn focus(id: &str) {
    if let Some(el) = element(id).and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
        let _ = el.focus();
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
    if let Some(host) = document.get_element_by_id("sac-dialog") {
        listen(&host, "click", |event: MouseEvent| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
                return;
            };
            event.stop_propagation();
            let Some(button) = target.closest("[data-sac]").ok().flatten() else {
                return;
            };
            let name = button.get_attribute("data-sac").unwrap_or_default();
            if name == "save" || name == "wsave" {
                // The form's submit event does it.
                return;
            }
            let index = button
                .get_attribute("data-i")
                .and_then(|i| i.parse::<usize>().ok());
            // A focused button would take Space (the Réaliste's pause).
            if let Some(b) = button.dyn_ref::<HtmlElement>() {
                let _ = b.blur();
            }
            action(&name, index, button.get_attribute("data-v"));
        });
        listen(&host, "submit", |event: Event| {
            event.prevent_default();
            let water = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .is_some_and(|f| f.id() == "sac-wform");
            if water {
                save_wform();
            } else {
                save_form();
            }
        });
        listen(&host, "input", |event: Event| {
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == "sac-duree")
            {
                duration_input(&input.value(), false);
            }
        });
        listen(&host, "change", |event: Event| {
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == "sac-duree")
            {
                duration_input(&input.value(), true);
            }
        });
    }
    // Escape while open (capture phase, before the viewer): the form first,
    // then the panel. Every other key goes on to the viewer (the run goes
    // on; O toggles from `app.rs`).
    if let Some(window) = window() {
        let handler = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            if !is_open() || event.code() != "Escape" {
                return;
            }
            event.stop_immediate_propagation();
            event.prevent_default();
            if st(|s| s.form.is_some()) {
                action("cancel", None, None);
            } else if st(|s| s.wform.is_some()) {
                action("wcancel", None, None);
            } else {
                close();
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
        let a = alimentation();
        let duration_h = s.ctx.route_s.map(|x| x / 3_600.0).or(s.sac.duree_prevue_h);
        let p = planned(a, &s.sac, duration_h);
        let run = s.ctx.run.as_ref().map(|r| {
            serde_json::json!({
                "stock": r.stock.iter().map(|i| serde_json::json!({
                    "nom": i.nom, "glucides_g": i.glucides_g, "kind": i.kind.key(),
                    "left": i.left, "packed": i.packed,
                })).collect::<Vec<_>>(),
                "paused": r.paused,
                "poolG": r.pending_g,
                "waitingG": r.waiting_g,
                "absorptionGPerH": r.rate_g_h,
                "capGPerH": r.cap_g_h,
                "eatenG": r.eaten_g,
                "absorbedG": r.absorbed_g,
                "portions": r.portions,
                "minutesSinceIntake": r.since_intake_s / 60.0,
                "reminderEnabled": r.reminder_enabled,
            })
        });
        let water = s.ctx.water.as_ref().map(|w| {
            serde_json::json!({
                "stock": w.stock.iter().map(|c| serde_json::json!({
                    "nom": c.nom, "contenanceL": c.contenance_l, "unitsL": c.units,
                })).collect::<Vec<_>>(),
                "paused": w.paused,
                "waterLeftL": w.water_left_l,
                "drunkL": w.drunk_l,
                "lostL": w.lost_l,
                "deficitPct": w.deficit * 100.0,
                "maxDeficitPct": w.max_deficit * 100.0,
                "replacement": w.replacement,
                "fluidDriftFactor": w.fluid_factor,
                "dehydrationCapVo2r": w.cap,
                "sweatLPerH": w.factors.rate_l_h,
                "gT": w.factors.g_t,
                "gI": w.factors.g_i,
                "gV": w.factors.g_v,
                "carriedKg": w.carried_kg,
                "refills": w.refills,
                "refillLeftS": w.refill_left_s,
                "unitsToFill": w.units_to_fill,
                "nearest": w.near.as_ref().map(|n| serde_json::json!({
                    "index": w.near_index,
                    "name": n.title,
                    "distanceM": n.distance_m,
                    "potable": n.potable,
                })),
                "remplirAvailable": w.can_refill && !w.paused && w.units_to_fill > 0 && w.refill_left_s <= 0.0,
                "boireAvailable": !w.paused && w.water_left_l > 1e-9,
            })
        });
        serde_json::json!({
            "open": s.open,
            "articles": s.sac.articles,
            "contenants": s.sac.contenants,
            "waterStartL": s.sac.water_start_l(),
            "water": water,
            "sweatLine": s.ctx.sweat_line,
            "routeWater": s.ctx.route_water.map(|r| serde_json::json!({
                "points": r.points, "nonGuaranteed": r.non_guaranteed,
            })),
            "waterPill": s.ctx.water_pill,
            "waterColumnMissing": s.water_column_missing,
            "totals": { "carbsG": s.sac.carbs_g(), "massG": s.sac.mass_g() },
            "massText": pyren3d_terrain::physio::sac_ui::format_mass(s.sac.mass_g()),
            "plannedText": p.value,
            "landmark": p.landmark,
            "plannedNote": p.note,
            "durationH": duration_h,
            "durationSource": if s.ctx.route_s.is_some() { "route" } else if s.sac.duree_prevue_h.is_some() { "field" } else { "none" },
            "rappelActif": s.sac.rappel_actif,
            "reminder": {
                "enabled": s.sac.rappel_actif,
                "shown": s.ctx.reminders_shown,
                "lastText": s.ctx.reminder_text,
            },
            "run": run,
            "banner": {
                "text": s.ctx.banner.line,
                "note": s.ctx.banner.note,
                "credit": s.ctx.banner.credit,
                "altitudeM": s.ctx.banner_altitude_m,
                "reference": s.ctx.reference,
            },
            "start": match &s.ctx.start {
                Start::Route(n) => format!("route:{n}"),
                Start::Trail => "trail".into(),
                Start::View => "view".into(),
                Start::Running => "running".into(),
            },
            "storage": {
                "target": if s.uid.is_some() && s.server == Server::Loaded { "account" } else { "local" },
                "account": s.uid.is_some(),
                "server": format!("{:?}", s.server).to_lowercase(),
                "lastError": s.last_error,
                "dev": s.dev,
            },
            "form": s.form.as_ref().map(|(e, _)| serde_json::json!({ "editing": e })),
            "errors": s.errors.iter().map(|(f, e)| serde_json::json!({"field": f.id(), "message": e})).collect::<Vec<_>>(),
            "message": s.message,
            "version": s.version,
        })
        .to_string()
    })
}

/// `pyren3dSacSet({ articles: [{nom, glucides_g_par_portion, kind,
/// masse_g_par_portion, quantite}], rappel, duree_h, clear })`: `clear`
/// empties first; invalid articles are refused (listed in the return
/// value); stored like a change made in the panel.
fn debug_set(options: JsValue) -> String {
    let text = js_sys::JSON::stringify(&options)
        .ok()
        .and_then(|t| t.as_string())
        .unwrap_or_default();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let mut refused = Vec::new();
    let mut refused_water = Vec::new();
    st(|s| {
        if v["clear"].as_bool() == Some(true) {
            s.sac.articles.clear();
        }
        if let Some(items) = v["articles"].as_array() {
            for (k, item) in items.iter().enumerate() {
                match serde_json::from_value::<core::Article>(item.clone()) {
                    Ok(a) if a.is_valid() => {
                        if s.sac.add(a).is_err() {
                            refused.push(k);
                        }
                    }
                    _ => refused.push(k),
                }
            }
        }
        if let Some(r) = v["rappel"].as_bool() {
            s.sac.rappel_actif = r;
        }
        // US-29: `contenants` replaces the containers (invalid ones refused,
        // listed as `refusedContenants`).
        if let Some(items) = v["contenants"].as_array() {
            s.sac.contenants.clear();
            for (k, item) in items.iter().enumerate() {
                match serde_json::from_value::<Contenant>(item.clone()) {
                    Ok(c) if c.is_valid() => {
                        if s.sac.add_contenant(c).is_err() {
                            refused_water.push(k);
                        }
                    }
                    _ => refused_water.push(k),
                }
            }
            s.wform = None;
        }
        if v.get("duree_h").is_some() {
            s.sac.duree_prevue_h = v["duree_h"]
                .as_f64()
                .filter(|h| (core::DURATION_MIN_H..=core::DURATION_MAX_H).contains(h));
            s.duree_text = s
                .sac
                .duree_prevue_h
                .map(|h| format!("{h}").replace('.', ","))
                .unwrap_or_default();
        }
        s.form = None;
    });
    persist();
    if is_open() {
        paint();
    }
    serde_json::json!({ "refused": refused, "refusedContenants": refused_water }).to_string()
}

fn expose_hooks(window: &web_sys::Window) {
    let info = Closure::<dyn FnMut() -> String>::new(info_json);
    let _ = js_sys::Reflect::set(window, &"pyren3dSacInfo".into(), info.as_ref());
    info.forget();
    let open_hook = Closure::<dyn FnMut(JsValue)>::new(|v: JsValue| {
        if v.as_bool() == Some(false) {
            close();
        } else {
            open();
        }
    });
    let _ = js_sys::Reflect::set(window, &"pyren3dSacOpen".into(), open_hook.as_ref());
    open_hook.forget();
    let set = Closure::<dyn FnMut(JsValue) -> String>::new(debug_set);
    let _ = js_sys::Reflect::set(window, &"pyren3dSacSet".into(), set.as_ref());
    set.forget();
    let eat = Closure::<dyn FnMut(JsValue)>::new(|v: JsValue| {
        if let Some(i) = v.as_f64().filter(|i| *i >= 0.0) {
            st(|s| s.actions.push(SacAction::Eat(i as usize)));
        }
    });
    let _ = js_sys::Reflect::set(window, &"pyren3dSacEat".into(), eat.as_ref());
    eat.forget();
    // US-29: the Sac's « Boire » and « Remplir » buttons, for tests.
    let drink = Closure::<dyn FnMut()>::new(|| st(|s| s.actions.push(SacAction::Drink)));
    let _ = js_sys::Reflect::set(window, &"pyren3dSacDrink".into(), drink.as_ref());
    drink.forget();
    let refill = Closure::<dyn FnMut()>::new(|| st(|s| s.actions.push(SacAction::Refill)));
    let _ = js_sys::Reflect::set(window, &"pyren3dSacRefill".into(), refill.as_ref());
    refill.forget();
}
