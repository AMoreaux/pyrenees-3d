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
//! US-31 adds the Vêtements column (layers, the worn switch, « Mettre /
//! Retirer » in the Réaliste, 30 s standing), the isolation bar, the hooks
//! `pyren3dSacSet({ vetements })` and `pyren3dSacLayer(index)`; an account
//! whose table has no `vetements` column yet (migration
//! `20261211220000_vetements.sql`) keeps the layers on this device, with one
//! discreet message (no retry loop). Clothing never changes the outfit
//! colour and is never broadcast (PO 6.11).
//!
//! DEV ONLY: `?sac=dev-compte` (or `?profil=dev-compte`) emulates a signed-in
//! account whose row lives in memory in `sac.js`; `?sac=dev-sans-table`
//! emulates an account whose table is missing. Off by default.

use std::cell::RefCell;

use pyren3d_terrain::catalogue::sac as cs;
use pyren3d_terrain::catalogue::Categorie;
use pyren3d_terrain::physio::hydratation::{
    Contenant, ContenantDraft, ContenantField, StockContenant, SweatFactors,
};
use pyren3d_terrain::physio::hydratation_ui::{
    water_dynamic_texts, ContenantFormView, NearPoint, WaterPanel, WaterRunView,
};
use pyren3d_terrain::physio::materiel::{
    self as mat, parse_mass_kg, GearRun, Gesture, Item, MaterielSac,
};
use pyren3d_terrain::physio::materiel_ui::{
    add_to_panel, mass_line, section_markup, MaterielPanel,
};
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::points_eau::RouteWater;
use pyren3d_terrain::physio::sac::{
    self as core, parse_duration_h, ArticleDraft, ArticleField, CarbKind, Sac, SacRow, SignIn,
    StockItem, LOCAL_KEY,
};
use pyren3d_terrain::physio::sac_ui::{
    dynamic_texts, panel_markup_full, planned, Banner, DurationView, FormView, PanelView, RunView,
    StartFrom,
};
use pyren3d_terrain::physio::thermique::{
    Balance, Couche, CoucheDraft, CoucheField, RunLayer, ThermalState, TypeCouche, TYPE_SELECT_ID,
};
use pyren3d_terrain::physio::thermique_ui::{
    clothing_dynamic_texts, BarView, ClothingPanel, ClothingRunView, CoucheFormView,
};
use pyren3d_terrain::ravitaillement::au_refuge::{self as rv, AuRefugeDraft, AuRefugeSac, Mode};
use pyren3d_terrain::ravitaillement::proximite::RouteRefuges;
use pyren3d_terrain::ravitaillement::ui as rvui;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    Element, Event, HtmlElement, HtmlInputElement, HtmlSelectElement, KeyboardEvent, MouseEvent,
};

use crate::backend::{parsed, BackendResult};

const DEV_UID: &str = "dev-compte";

/// US-38: the Catalogue drawer (state, fetch, actions, keyboard).
mod catalogue;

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
    /// US-31 « Mettre / Retirer » layer `i` of the run (30 s standing).
    Layer(usize),
    /// US-34 « Chausser », « Sortir le piolet »… (standing still).
    Gear(Vec<Gesture>),
    /// US-35: a chip of the hourly band (`live` or a scenario key).
    MeteoChoice(String),
    /// US-35: the band's start cursor, Unix s.
    Depart(f64),
}

/// US-31: the run's layers and thermal balance seen from the Sac.
#[derive(Clone, Debug, PartialEq)]
pub struct ClothingSnap {
    pub layers: Vec<RunLayer>,
    pub paused: bool,
    pub change_left_s: f64,
    pub refilling: bool,
    pub state: ThermalState,
    pub active: bool,
    pub g_v: f64,
    pub last: Option<Balance>,
    pub changes: u32,
    pub froid_s: f64,
    pub confort_s: f64,
    pub chaud_s: f64,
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
    /// US-31: the run's layers, the isolation bar, « Vous avez froid »
    /// shown.
    pub clothing: Option<ClothingSnap>,
    pub bar: BarView,
    pub cold_shown: u32,
    /// US-34: the run's gear (started run), and the followed itinerary
    /// `(name, badge, hint lines)`.
    pub gear: Option<GearRun>,
    pub gear_route: Option<pyren3d_terrain::physio::materiel_ui::RouteHint>,
    /// US-35: the hourly band's markup and what the hook reads of it.
    pub meteo_band: Option<String>,
    pub meteo_band_info: serde_json::Value,
    /// US-36: the guarded refuges and gîtes `(osm id, name)` (targets of
    /// « Au refuge »), the refuges of the route at their estimated
    /// passage, the departure line.
    pub refuge_targets: Vec<(String, String)>,
    pub route_refuges: Option<RouteRefuges>,
    pub refuge_depart: Option<String>,
    /// US-38: the state « Prête » (no run started): « + Ajouter » and the
    /// Catalogue drawer; hidden during a run (D38-13).
    pub ready: bool,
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
            clothing: None,
            bar: BarView::Loading,
            cold_shown: 0,
            gear: None,
            gear_route: None,
            meteo_band: None,
            meteo_band_info: serde_json::Value::Null,
            refuge_targets: Vec::new(),
            route_refuges: None,
            refuge_depart: None,
            ready: true,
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
    /// US-31: the layer form `(editing, draft)` and its errors.
    vform: Option<(Option<usize>, CoucheDraft)>,
    verrors: Vec<(CoucheField, &'static str)>,
    /// The account's table has no `vetements` column yet.
    clothing_column_missing: bool,
    /// US-34: the « Matériel technique » section, its own local key and
    /// column; the account's table may not have the column yet.
    materiel: MaterielSac,
    materiel_column_missing: bool,
    mat_error: Option<&'static str>,
    /// US-35: the hourly band unfolded.
    band_open: bool,
    /// US-36: the « Au refuge » articles (own local key and column), the
    /// form `(editing, draft)` and its errors.
    au_refuge: AuRefugeSac,
    au_refuge_column_missing: bool,
    rform: Option<(Option<usize>, AuRefugeDraft)>,
    rerrors: Vec<(ArticleField, &'static str)>,
    /// US-38: the Catalogue drawer.
    cat: catalogue::Drawer,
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
            vform: None,
            verrors: Vec::new(),
            clothing_column_missing: false,
            materiel: MaterielSac::default(),
            materiel_column_missing: false,
            mat_error: None,
            band_open: true,
            au_refuge: AuRefugeSac::default(),
            au_refuge_column_missing: false,
            rform: None,
            rerrors: Vec::new(),
            cat: catalogue::Drawer::default(),
        }
    }
}

/// US-35: the hourly band is unfolded.
pub fn band_open() -> bool {
    st(|s| s.band_open)
}

/// US-35: the band inside the banner (after the US-34 section).
fn with_band(s: &State, html: String) -> String {
    match &s.ctx.meteo_band {
        Some(band) => pyren3d_terrain::weather::band::add_to_panel(&html, band),
        None => html,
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

fn read_local_materiel() -> Option<MaterielSac> {
    let text = storage()?.get_item(mat::LOCAL_KEY).ok().flatten()?;
    MaterielSac::from_local_json(&text)
}

fn write_local_materiel(m: &MaterielSac) {
    if let Some(s) = storage() {
        let _ = s.set_item(mat::LOCAL_KEY, &m.to_local_json());
    }
}

/// US-34: the Sac's « Matériel technique » (the preparation).
pub fn materiel() -> MaterielSac {
    st(|s| s.materiel.clone())
}

fn read_local_au_refuge() -> Option<AuRefugeSac> {
    let text = storage()?.get_item(rv::LOCAL_KEY).ok().flatten()?;
    AuRefugeSac::from_local_json(&text)
}

fn write_local_au_refuge(a: &AuRefugeSac) {
    if let Some(s) = storage() {
        let _ = s.set_item(rv::LOCAL_KEY, &a.to_local_json());
    }
}

/// US-36: the Sac's « Au refuge » articles (the preparation).
pub fn au_refuge() -> AuRefugeSac {
    st(|s| s.au_refuge.clone())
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
        s.vform = None;
        s.verrors.clear();
        s.duree_text = s
            .sac
            .duree_prevue_h
            .map(|h| format!("{h}").replace('.', ","))
            .unwrap_or_default();
        s.duree_error = None;
        s.cat.open = false;
        s.painted.clear();
    });
    // US-38: the catalogue is fetched at the first opening of the Sac.
    catalogue::ensure_loaded();
    paint();
}

pub fn close() {
    let was = st(|s| std::mem::replace(&mut s.open, false));
    if was {
        st(|s| {
            s.form = None;
            s.cat.open = false;
            s.cat.undo = None;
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
            s.clothing_column_missing = false;
            s.materiel_column_missing = false;
            s.au_refuge_column_missing = false;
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
        catalogue::frame();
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
    let gear = read_local_materiel().unwrap_or_default();
    let au = read_local_au_refuge().unwrap_or_default();
    st(|s| {
        s.dev = dev;
        s.sac = local;
        s.materiel = gear;
        s.au_refuge = au;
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
            // US-31: a table without `vetements` yet: the local layers stay.
            let no_clothing = !value.is_null() && value.get(core::CLOTHING_COLUMN).is_none();
            let row = if value.is_null() {
                None
            } else {
                SacRow::sac_from_json(&value).map(|mut sac| {
                    if no_column {
                        sac.contenants = local.contenants.clone();
                    }
                    if no_clothing {
                        sac.vetements = local.vetements.clone();
                    }
                    sac
                })
            };
            if no_column {
                st(|s| s.water_column_missing = true);
            }
            if no_clothing {
                st(|s| s.clothing_column_missing = true);
            }
            // US-34: a table without `materiel` yet: the local gear stays.
            let no_gear = !value.is_null() && value.get(mat::COLUMN).is_none();
            if no_gear {
                st(|s| s.materiel_column_missing = true);
            }
            let server_gear = MaterielSac::from_row(&value);
            // US-36: a table without `au_refuge` yet: the local articles stay.
            if !value.is_null() && value.get(rv::COLUMN).is_none() {
                st(|s| s.au_refuge_column_missing = true);
            }
            let server_au = AuRefugeSac::from_row(&value);
            st(|s| s.server = Server::Loaded);
            match core::on_sign_in(row.is_some(), &local) {
                SignIn::UseServer => {
                    if let Some(sac) = row {
                        write_local(&sac);
                        let gear = server_gear.unwrap_or_else(|| st(|s| s.materiel.clone()));
                        write_local_materiel(&gear);
                        let au = server_au.unwrap_or_else(|| st(|s| s.au_refuge.clone()));
                        write_local_au_refuge(&au);
                        st(|s| {
                            s.sac = sac;
                            s.materiel = gear;
                            s.au_refuge = au;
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
    let (sac, gear, au) = st(|s| {
        s.version += 1;
        s.painted.clear();
        (s.sac.clone(), s.materiel.clone(), s.au_refuge.clone())
    });
    write_local(&sac);
    write_local_materiel(&gear);
    write_local_au_refuge(&au);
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
        let (row, with_water, with_clothing, gear) = st(|s| {
            (
                SacRow::new(&uid, &s.sac),
                !s.water_column_missing,
                !s.water_column_missing && !s.clothing_column_missing,
                s.materiel.clone(),
            )
        });
        // US-34: the gear in its own column, only when the table has it.
        let with_gear = with_clothing && !st(|s| s.materiel_column_missing);
        let mut json = row.to_json_with(with_water, with_clothing);
        if with_gear {
            mat::add_to_row(&mut json, &gear);
        }
        // US-36: the « Au refuge » articles in their own column too.
        let with_au = with_gear && !st(|s| s.au_refuge_column_missing);
        if with_au {
            st(|s| s.au_refuge.add_to_row(&mut json));
        }
        let text = json.to_string();
        let reply = parsed(js_save(&text).await);
        let again = st(|s| {
            s.saving = false;
            match &reply {
                Ok(_) => {
                    s.last_error = None;
                    s.message = if s.water_column_missing {
                        Some(WATER_COLUMN_MESSAGE.to_string())
                    } else if s.clothing_column_missing {
                        Some(CLOTHING_COLUMN_MESSAGE.to_string())
                    } else if s.materiel_column_missing {
                        Some(GEAR_COLUMN_MESSAGE.to_string())
                    } else if s.au_refuge_column_missing {
                        Some(AU_REFUGE_COLUMN_MESSAGE.to_string())
                    } else {
                        None
                    };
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
                // US-31: same for the clothing column (the flag stops any
                // loop), the layers kept on this device.
                Err(f)
                    if with_clothing
                        && core::missing_column(
                            f.code.as_deref(),
                            &f.message,
                            core::CLOTHING_COLUMN,
                        ) =>
                {
                    s.clothing_column_missing = true;
                    s.resave = true;
                    s.message = Some(CLOTHING_COLUMN_MESSAGE.to_string());
                }
                // US-34: same for the gear column.
                Err(f)
                    if with_gear
                        && core::missing_column(f.code.as_deref(), &f.message, mat::COLUMN) =>
                {
                    s.materiel_column_missing = true;
                    s.resave = true;
                    s.message = Some(GEAR_COLUMN_MESSAGE.to_string());
                }
                // US-36: same for the « au refuge » column.
                Err(f)
                    if with_au
                        && core::missing_column(f.code.as_deref(), &f.message, rv::COLUMN) =>
                {
                    s.au_refuge_column_missing = true;
                    s.resave = true;
                    s.message = Some(AU_REFUGE_COLUMN_MESSAGE.to_string());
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
            let missing_retry = reply.is_err()
                && ((with_water && s.water_column_missing)
                    || (with_clothing && s.clothing_column_missing)
                    || (with_gear && s.materiel_column_missing)
                    || (with_au && s.au_refuge_column_missing));
            std::mem::take(&mut s.resave) && (reply.is_ok() || missing_retry)
        });
        if again {
            save_server();
        }
    });
}

/// US-36: the account's table predates the « au refuge » column.
const AU_REFUGE_COLUMN_MESSAGE: &str =
    "Compte : les articles « au refuge » sont gardés sur cet appareil (base du compte à mettre à jour).";

/// US-34: the account's table predates the gear column.
const GEAR_COLUMN_MESSAGE: &str =
    "Compte : le matériel technique est gardé sur cet appareil (base du compte à mettre à jour).";

/// US-31: the account's table predates the clothing column.
const CLOTHING_COLUMN_MESSAGE: &str =
    "Compte : les vêtements du sac sont gardés sur cet appareil (base du compte à mettre à jour).";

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

fn with_view<R>(
    s: &State,
    blank: bool,
    f: impl FnOnce(&PanelView<'_>, &WaterPanel<'_>, &ClothingPanel<'_>) -> R,
) -> R {
    let crun = s.ctx.clothing.as_ref().map(|c| ClothingRunView {
        layers: &c.layers,
        paused: c.paused,
        change_left_s: c.change_left_s,
        refilling: c.refilling,
        state: c.state,
        active: c.active,
    });
    let clothing = ClothingPanel {
        couches: &s.sac.vetements,
        form: s.vform.as_ref().map(|(editing, draft)| CoucheFormView {
            editing: *editing,
            draft,
            errors: &s.verrors,
        }),
        run: crun,
        bar: &s.ctx.bar,
        blank_dynamic: blank,
    };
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
    f(&view, &water, &clothing)
}

fn host() -> Option<Element> {
    element("sac-dialog")
}

/// US-34: the « Matériel technique » section under the Vêtements column.
fn with_gear(s: &State, html: String) -> String {
    let route = s
        .ctx
        .gear_route
        .as_ref()
        .map(|(n, b, l)| (n.as_str(), *b, l.clone()));
    let section = section_markup(&MaterielPanel {
        sac: &s.materiel,
        run: s.ctx.gear.as_ref(),
        paused: s.ctx.run.as_ref().is_some_and(|r| r.paused),
        route,
        error: s.mat_error,
    });
    with_refuges(s, add_to_panel(&html, &section))
}

/// US-36: the « Au refuge » sub-section of the Alimentation column, the
/// Eau column's counters with the refuges, the departure line.
fn with_refuges(s: &State, html: String) -> String {
    // US-38: the « Catalogue » presets are the loaded catalogue's
    // Alimentation entries offered (decision 38.2).
    let loaded = catalogue::loaded(s);
    let offered: Vec<&pyren3d_terrain::catalogue::Entree> = loaded
        .as_ref()
        .map(|c| {
            c.0.offered(s.cat.preview)
                .filter(|e| e.categorie == Categorie::Alimentation)
                .collect()
        })
        .unwrap_or_default();
    let section = rvui::au_refuge_section(&rvui::AuRefugeView {
        sac: &s.au_refuge,
        presets: &s.sac.articles,
        catalogue: offered,
        targets: &s.ctx.refuge_targets,
        form: s
            .rform
            .as_ref()
            .map(|(editing, draft)| rvui::AuRefugeFormView {
                editing: *editing,
                draft,
                errors: &s.rerrors,
            }),
    });
    let html = rvui::add_to_food_column(&html, &section);
    let lines = match (&s.ctx.route_refuges, s.ctx.route_water) {
        (Some(r), Some(w)) => rvui::route_water_lines(w, r),
        (Some(r), None) => rvui::route_water_lines(RouteWater::default(), r),
        _ => Vec::new(),
    };
    let html = if lines.is_empty() && s.ctx.refuge_depart.is_none() {
        html
    } else {
        rvui::replace_route_water(&html, &lines, s.ctx.refuge_depart.as_deref())
    };
    // US-38: pills, « + Ajouter » (hidden in a run), the drawer.
    catalogue::decorate(s, html)
}

/// « 3,9 kg dont matériel 1,8 kg ».
fn gear_mass_line(s: &State) -> String {
    mass_line(s.sac.mass_g(), s.materiel.mass_g())
}

thread_local! {
    /// US-32: a route or an active track is chosen (the ghost button).
    static GHOST_READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// US-32: « Générer un fantôme (GPX) » enabled (an itinerary from
/// « Partir en Réaliste » or an active track) or disabled with its tooltip.
pub fn set_ghost_ready(ready: bool) {
    GHOST_READY.with(|g| g.set(ready));
}

fn paint() {
    let Some(host) = host() else {
        return;
    };
    let html = st(|s| {
        if !s.open {
            return None;
        }
        s.painted = with_band(
            s,
            with_gear(
                s,
                with_view(s, true, |v, w, c| {
                    pyren3d_terrain::fantome::ui::add_sac_ghost(
                        &panel_markup_full(alimentation(), v, Some(w), Some(c)),
                        GHOST_READY.with(std::cell::Cell::get),
                    )
                }),
            ),
        );
        Some((
            with_band(
                s,
                with_gear(
                    s,
                    with_view(s, false, |v, w, c| {
                        pyren3d_terrain::fantome::ui::add_sac_ghost(
                            &panel_markup_full(alimentation(), v, Some(w), Some(c)),
                            GHOST_READY.with(std::cell::Cell::get),
                        )
                    }),
                ),
            ),
            gear_mass_line(s),
        ))
    });
    match html {
        Some((html, mass)) => {
            host.set_inner_html(&html);
            let _ = host.remove_attribute("hidden");
            if let Some(el) = element("sac-mass") {
                el.set_text_content(Some(&mass));
            }
            // US-38: the drawer's search keeps the focus.
            catalogue::after_paint();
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
        with_band(
            s,
            with_gear(
                s,
                with_view(s, true, |v, w, c| {
                    pyren3d_terrain::fantome::ui::add_sac_ghost(
                        &panel_markup_full(alimentation(), v, Some(w), Some(c)),
                        GHOST_READY.with(std::cell::Cell::get),
                    )
                }),
            ),
        ) != s.painted
    });
    if changed {
        paint();
        return;
    }
    let texts = st(|s| {
        with_view(s, false, |v, w, c| {
            let mut t = dynamic_texts(alimentation(), v);
            t.extend(water_dynamic_texts(w));
            t.extend(clothing_dynamic_texts(c));
            // US-34: the Sac's mass includes the gear.
            let line = gear_mass_line(s);
            for e in t.iter_mut().filter(|e| e.0 == "sac-mass") {
                e.1 = line.clone();
            }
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
            Ok(mut article) => {
                match editing {
                    Some(i) if i < s.sac.articles.len() => {
                        // US-38: a changed copy is « modifié ».
                        cs::edited_article(&s.sac.articles[i], &mut article);
                        s.sac.articles[i] = article
                    }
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
            Ok(mut c) => {
                match editing {
                    Some(i) if i < s.sac.contenants.len() => {
                        cs::edited_contenant(&s.sac.contenants[i], &mut c);
                        s.sac.contenants[i] = c
                    }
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

/// US-31: the layer form's inputs (and its type select) into its draft.
fn read_vform() {
    for f in CoucheField::ALL {
        if let Some(input) = element(f.id()).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
            let value = input.value();
            st(|s| {
                if let Some((_, d)) = s.vform.as_mut() {
                    d.set(f, &value);
                }
            });
        }
    }
    if let Some(sel) = element(TYPE_SELECT_ID).and_then(|e| e.dyn_into::<HtmlSelectElement>().ok())
    {
        if let Some(t) = TypeCouche::parse(&sel.value()) {
            st(|s| {
                if let Some((_, d)) = s.vform.as_mut() {
                    d.type_couche = t;
                }
            });
        }
    }
}

fn save_vform() {
    read_vform();
    let result = st(|s| -> Option<bool> {
        let (editing, draft) = s.vform.clone()?;
        Some(match draft.validate() {
            Ok(mut c) => {
                match editing {
                    Some(i) if i < s.sac.vetements.len() => {
                        cs::edited_couche(&s.sac.vetements[i], &mut c);
                        s.sac.vetements[i] = c
                    }
                    Some(_) => {}
                    None => {
                        if let Err(e) = s.sac.add_couche(c) {
                            s.message = Some(e.to_string());
                            return Some(false);
                        }
                    }
                }
                s.vform = None;
                s.verrors.clear();
                true
            }
            Err(errors) => {
                s.verrors = errors;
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
        // US-35: the hourly band.
        "meteo-bande" => {
            st(|s| s.band_open = !s.band_open);
            paint();
        }
        "meteo-choix" => {
            if let Some(v) = value {
                st(|s| s.actions.push(SacAction::MeteoChoice(v)));
            }
        }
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
        // US-34: « Emporté » and the gestures.
        "mat-toggle" => {
            if let Some(item) = value.as_deref().and_then(Item::from_key) {
                st(|s| {
                    let r = s.materiel.get_mut(item);
                    r.emporte = !r.emporte;
                    s.mat_error = None;
                });
                persist();
                paint();
            }
        }
        "mat-gesture" => {
            if let Some(g) = value.as_deref().and_then(Gesture::from_key) {
                st(|s| s.actions.push(SacAction::Gear(vec![g])));
            }
        }
        // US-36: the « Au refuge » sub-section.
        "r-edit" => {
            if let Some(i) = index {
                st(|s| {
                    if let Some(a) = s.au_refuge.articles.get(i) {
                        s.rform = Some((Some(i), AuRefugeDraft::from_article(a)));
                        s.rerrors.clear();
                    }
                });
                paint();
                focus(rvui::field_id(ArticleField::Nom));
            }
        }
        "r-del" => {
            let removed = st(
                |s| match index.filter(|i| *i < s.au_refuge.articles.len()) {
                    Some(i) => {
                        s.au_refuge.articles.remove(i);
                        s.rform = None;
                        true
                    }
                    None => false,
                },
            );
            if removed {
                persist();
                paint();
            }
        }
        "r-cancel" => {
            st(|s| {
                s.rform = None;
                s.rerrors.clear();
            });
            paint();
        }
        "r-kind" => {
            read_rform();
            if let Some(k) = value.as_deref().and_then(CarbKind::parse) {
                st(|s| {
                    if let Some((_, d)) = s.rform.as_mut() {
                        d.article.kind = k;
                    }
                });
            }
            paint();
        }
        "r-mode" => {
            read_rform();
            if let Some(m) = value.as_deref().and_then(Mode::parse) {
                st(|s| {
                    if let Some((_, d)) = s.rform.as_mut() {
                        d.mode = m;
                    }
                });
            }
            paint();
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
        // US-31: the Vêtements column.
        "vtoggle" => {
            if let Some(i) = index {
                st(|s| s.actions.push(SacAction::Layer(i)));
            }
        }
        "vadd" => {
            st(|s| {
                s.vform = Some((None, CoucheDraft::default()));
                s.verrors.clear();
                s.message = None;
            });
            paint();
            focus(CoucheField::Nom.id());
        }
        "vedit" => {
            if let Some(i) = index {
                st(|s| {
                    if let Some(c) = s.sac.vetements.get(i) {
                        s.vform = Some((Some(i), CoucheDraft::from_couche(c)));
                        s.verrors.clear();
                    }
                });
                paint();
                focus(CoucheField::Nom.id());
            }
        }
        "vdel" => {
            let removed = st(|s| match index.filter(|i| *i < s.sac.vetements.len()) {
                Some(i) => {
                    s.sac.vetements.remove(i);
                    s.vform = None;
                    true
                }
                None => false,
            });
            if removed {
                persist();
                paint();
            }
        }
        "vcancel" => {
            st(|s| {
                s.vform = None;
                s.verrors.clear();
            });
            paint();
        }
        "vsave" => save_vform(),
        "vimp" | "vporte" | "vvent" => {
            read_vform();
            st(|s| {
                if let Some((_, d)) = s.vform.as_mut() {
                    if name == "vimp" {
                        d.impermeable = !d.impermeable;
                    } else if name == "vvent" {
                        d.coupe_vent = !d.coupe_vent;
                    } else {
                        d.portee = !d.portee;
                    }
                }
            });
            paint();
        }
        "vworn" => {
            let changed = st(|s| match index.and_then(|i| s.sac.vetements.get_mut(i)) {
                Some(c) => {
                    c.portee_au_depart = !c.portee_au_depart;
                    true
                }
                None => false,
            });
            if changed {
                persist();
                paint();
            }
        }
        "wplein" | "wfiltre" => {
            read_wform();
            st(|s| {
                if let Some((_, d)) = s.wform.as_mut() {
                    if name == "wplein" {
                        d.plein = !d.plein;
                    } else {
                        d.filtre = !d.filtre;
                    }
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
            // US-32: the panel stops the click, so the document listener
            // of the ghost buttons never sees « Générer un fantôme (GPX) ».
            if crate::sortie::ghost_button(&event) {
                event.prevent_default();
                return;
            }
            let Some(button) = target.closest("[data-sac]").ok().flatten() else {
                return;
            };
            let name = button.get_attribute("data-sac").unwrap_or_default();
            if name == "save" || name == "wsave" || name == "vsave" || name == "r-save" {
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
            // US-38: every « + Ajouter » opens the Catalogue drawer on its
            // category; the drawer's own buttons.
            let value = button.get_attribute("data-v");
            if let Some(c) = pyren3d_terrain::catalogue::ui::add_category(&name) {
                catalogue::open_drawer(c);
                return;
            }
            if catalogue::action(&name, value.as_deref()) {
                return;
            }
            action(&name, index, value);
        });
        listen(&host, "submit", |event: Event| {
            event.prevent_default();
            let id = event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .map(|f| f.id())
                .unwrap_or_default();
            match id.as_str() {
                "sac-wform" => save_wform(),
                "sac-vform" => save_vform(),
                "sac-rform" => save_rform(),
                _ => save_form(),
            }
        });
        // US-38: ↑ / ↓ / Entrée inside the drawer's search field only.
        listen(&host, "keydown", |event: KeyboardEvent| {
            if event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .is_some_and(|e| e.id() == pyren3d_terrain::catalogue::ui::SEARCH_ID)
            {
                catalogue::keydown(&event);
            }
        });
        listen(&host, "input", |event: Event| {
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == pyren3d_terrain::catalogue::ui::SEARCH_ID)
            {
                catalogue::input(&input.value());
                return;
            }
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == "sac-duree")
            {
                duration_input(&input.value(), false);
            }
            // US-35: the band's start cursor (quarter hours from now).
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == "sac-depart")
            {
                let from = input
                    .get_attribute("data-from")
                    .and_then(|f| f.parse::<f64>().ok())
                    .unwrap_or(0.0);
                let k = input.value().parse::<f64>().unwrap_or(0.0);
                let at = from + k * pyren3d_terrain::weather::band::CURSOR_STEP_S;
                st(|s| s.actions.push(SacAction::Depart(at)));
            }
        });
        listen(&host, "change", |event: Event| {
            // US-36: « + Ajouter au refuge… » (Personnalisé, an article of
            // the Sac, a catalogue entry).
            if let Some(sel) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlSelectElement>().ok())
                .filter(|e| e.id() == rvui::PRESET_SELECT_ID)
            {
                preset_chosen(&sel.value());
                return;
            }
            // US-31: the type select changes the clo placeholder.
            if event
                .target()
                .and_then(|t| t.dyn_into::<Element>().ok())
                .is_some_and(|e| e.id() == TYPE_SELECT_ID)
            {
                read_vform();
                paint();
                return;
            }
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id() == "sac-duree")
            {
                duration_input(&input.value(), true);
            }
            // US-34: a mass of the « Matériel technique » rows.
            if let Some(input) = event
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                .filter(|i| i.id().starts_with("sac-mat-"))
            {
                let id = input.id();
                if let Some(item) = Item::from_key(id.trim_start_matches("sac-mat-")) {
                    mass_input(item, &input.value());
                }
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
            // US-38: Échap closes the drawer first, then the Sac.
            if catalogue::is_open() {
                catalogue::close_drawer();
            } else if st(|s| s.rform.is_some()) {
                action("r-cancel", None, None);
            } else if st(|s| s.form.is_some()) {
                action("cancel", None, None);
            } else if st(|s| s.wform.is_some()) {
                action("wcancel", None, None);
            } else if st(|s| s.vform.is_some()) {
                action("vcancel", None, None);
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

/// US-36: the « Au refuge » form's inputs into its draft.
fn read_rform() {
    for f in ArticleField::ALL {
        if let Some(input) =
            element(rvui::field_id(f)).and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
        {
            let value = input.value();
            st(|s| {
                if let Some((_, d)) = s.rform.as_mut() {
                    d.article.set(f, &value);
                }
            });
        }
    }
    if let Some(sel) =
        element(rvui::TARGET_SELECT_ID).and_then(|e| e.dyn_into::<HtmlSelectElement>().ok())
    {
        let value = sel.value();
        st(|s| {
            if let Some((_, d)) = s.rform.as_mut() {
                d.cible = value;
            }
        });
    }
}

/// US-36: the add picker: `perso`, `sac:<i>` (the article's typed values
/// copied) or `cat:<id>` (a verified catalogue entry).
fn preset_chosen(value: &str) {
    let draft = st(|s| {
        if value == "perso" {
            Some(AuRefugeDraft::personnalise())
        } else if let Some(i) = value
            .strip_prefix("sac:")
            .and_then(|i| i.parse::<usize>().ok())
        {
            s.sac.articles.get(i).map(AuRefugeDraft::from_sac_article)
        } else if let Some(id) = value.strip_prefix("cat:") {
            catalogue::loaded(s).and_then(|c| {
                c.0.offered(s.cat.preview)
                    .find(|e| e.id == id)
                    .and_then(AuRefugeDraft::from_catalogue)
            })
        } else {
            None
        }
    });
    if let Some(d) = draft {
        st(|s| {
            s.rform = Some((None, d));
            s.rerrors.clear();
            s.message = None;
        });
        paint();
        focus(rvui::field_id(ArticleField::Nom));
    }
}

fn save_rform() {
    read_rform();
    let result = st(|s| -> Option<bool> {
        let (editing, draft) = s.rform.clone()?;
        Some(match draft.validate() {
            Ok(a) => {
                match editing {
                    Some(i) if i < s.au_refuge.articles.len() => s.au_refuge.articles[i] = a,
                    Some(_) => {}
                    None => {
                        if let Err(e) = s.au_refuge.add(a) {
                            s.message = Some(e.to_string());
                            return Some(false);
                        }
                    }
                }
                s.rform = None;
                s.rerrors.clear();
                true
            }
            Err(errors) => {
                s.rerrors = errors;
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

/// US-34: a typed mass (decimal comma, kg); refused outside 0,01 … 3 kg.
fn mass_input(item: Item, text: &str) {
    match parse_mass_kg(text) {
        Ok(kg) => {
            st(|s| {
                cs::edited_item_mass(s.materiel.get_mut(item), kg);
                s.mat_error = None;
            });
            persist();
        }
        Err(e) => st(|s| {
            s.mat_error = Some(e);
            s.painted.clear();
        }),
    }
    paint();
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
        let clothing = s.ctx.clothing.as_ref().map(|c| {
            serde_json::json!({
                "layers": c.layers.iter().map(|l| serde_json::json!({
                    "nom": l.nom, "clo": l.clo, "masseG": l.masse_g,
                    "impermeable": l.impermeable, "worn": l.worn,
                })).collect::<Vec<_>>(),
                "paused": c.paused,
                "changeLeftS": c.change_left_s,
                "state": c.state.key(),
                "active": c.active,
                "gV": c.g_v,
                "effectiveClo": c.last.map(|b| b.effective_clo),
                "ireqMinClo": c.last.map(|b| b.ireq_min_clo),
                "ireqNeutralClo": c.last.map(|b| b.ireq_neutral_clo),
                "changes": c.changes,
                "froidS": c.froid_s,
                "confortS": c.confort_s,
                "chaudS": c.chaud_s,
                "toggleAvailable": !c.paused && c.change_left_s <= 0.0 && !c.refilling,
            })
        });
        let bar = match &s.ctx.bar {
            BarView::NoProfile => serde_json::json!({ "kind": "no-profile" }),
            BarView::Loading => serde_json::json!({ "kind": "loading" }),
            BarView::Ready(b) => serde_json::json!({
                "kind": "ready",
                "ireqMinClo": b.ireq_min_clo,
                "ireqNeutralClo": b.ireq_neutral_clo,
                "inDomain": b.in_domain,
                "effectiveClo": b.effective_clo,
                "wornClo": b.worn_clo,
                "wetted": b.wetted,
                "context": b.context,
            }),
        };
        let gear = s.ctx.gear.as_ref().map(|g| {
            serde_json::json!({
                "equip": { "crampons": g.equip.crampons, "piolet": g.equip.piolet, "batons": g.equip.batons },
                "busy": g.busy(),
                "leftS": g.left_s(),
                "current": g.current.map(|c| c.0.key()),
                "cramponsS": g.crampons_s,
                "precariousS": g.precarious_s,
                "gestures": g.log.len(),
            })
        });
        let extra = serde_json::json!({
            "materiel": s.materiel,
            "materielMassG": s.materiel.mass_g(),
            "massLine": gear_mass_line(s),
            "materielColumnMissing": s.materiel_column_missing,
            "materielError": s.mat_error,
            "gear": gear,
            "gearRoute": s.ctx.gear_route.as_ref().map(|(n, b, l)| serde_json::json!({"name": n, "badge": b, "lines": l})),
            "auRefuge": s.au_refuge.articles,
            "auRefugeColumnMissing": s.au_refuge_column_missing,
            "rform": s.rform.as_ref().map(|(e, d)| serde_json::json!({
                "editing": e, "nom": d.article.nom, "glucides": d.article.glucides,
                "masse": d.article.masse, "kind": d.article.kind.key(), "mode": d.mode.key(), "cible": d.cible,
            })),
            "rerrors": s.rerrors.iter().map(|(f, e)| serde_json::json!({"field": rvui::field_id(*f), "message": e})).collect::<Vec<_>>(),
            "catalogueEntries": catalogue::loaded(s).map_or(0, |c| c.0.offered(s.cat.preview).filter(|e| e.categorie == Categorie::Alimentation).count()),
            "catalogue": catalogue::info(s),
            "refugeTargets": s.ctx.refuge_targets,
            "routeRefuges": s.ctx.route_refuges.as_ref().map(|r| serde_json::json!({
                "open": r.open, "unverified": r.unverified,
                "closed": r.closed.iter().map(|(n, t)| serde_json::json!({"name": n, "at": rvui::clock_fr(*t)})).collect::<Vec<_>>(),
                "depart": r.depart.as_ref().map(|(n, e)| serde_json::json!({"name": n, "state": e.key()})),
            })),
            "routeWaterLines": match (&s.ctx.route_refuges, s.ctx.route_water) {
                (Some(r), w) => rvui::route_water_lines(w.unwrap_or_default(), r),
                _ => Vec::new(),
            },
            "refugeDepart": s.ctx.refuge_depart,
        });
        let mut out = serde_json::json!({
            "open": s.open,
            "articles": s.sac.articles,
            "vetements": s.sac.vetements,
            "clothingMassG": s.sac.clothing_mass_g(),
            "clothing": clothing,
            "isolationBar": bar,
            "coldShown": s.ctx.cold_shown,
            "clothingColumnMissing": s.clothing_column_missing,
            "vform": s.vform.as_ref().map(|(e, _)| serde_json::json!({ "editing": e })),
            "verrors": s.verrors.iter().map(|(f, e)| serde_json::json!({"field": f.id(), "message": e})).collect::<Vec<_>>(),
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
            "meteoBand": s.ctx.meteo_band_info,
            "meteoBandOpen": s.band_open,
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
        });
        // US-34.
        if let (Some(o), Some(e)) = (out.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                o.insert(k.clone(), v.clone());
            }
        }
        out.to_string()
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
    let mut refused_clothing = Vec::new();
    let mut refused_au = Vec::new();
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
        // US-31: `vetements` replaces the layers (invalid ones refused,
        // listed as `refusedVetements`).
        if let Some(items) = v["vetements"].as_array() {
            s.sac.vetements.clear();
            for (k, item) in items.iter().enumerate() {
                match serde_json::from_value::<Couche>(item.clone()) {
                    Ok(c) if c.is_valid() => {
                        if s.sac.add_couche(c).is_err() {
                            refused_clothing.push(k);
                        }
                    }
                    _ => refused_clothing.push(k),
                }
            }
            s.vform = None;
        }
        // US-34: `materiel: {crampons: true | {emporte, masse_kg}, …}`.
        if let Some(o) = v["materiel"].as_object() {
            for (k, val) in o {
                let Some(item) = Item::from_key(k) else {
                    continue;
                };
                let r = s.materiel.get_mut(item);
                if let Some(b) = val.as_bool() {
                    r.emporte = b;
                }
                if let Some(b) = val.get("emporte").and_then(|x| x.as_bool()) {
                    r.emporte = b;
                }
                if let Some(m) = val
                    .get("masse_kg")
                    .and_then(|x| x.as_f64())
                    .filter(|m| parse_mass_kg(&m.to_string()).is_ok())
                {
                    r.masse_kg = m;
                }
            }
        }
        // US-36: `auRefuge` replaces the « Au refuge » articles (invalid
        // ones refused, listed as `refusedAuRefuge`); `auRefugePreset:
        // "perso" | "sac:0" | "cat:<id>"` opens the form like the picker.
        if let Some(items) = v["auRefuge"].as_array() {
            s.au_refuge.articles.clear();
            for (k, item) in items.iter().enumerate() {
                match serde_json::from_value::<rv::AuRefuge>(item.clone()) {
                    Ok(a) if a.is_valid() => {
                        if s.au_refuge.add(a).is_err() {
                            refused_au.push(k);
                        }
                    }
                    _ => refused_au.push(k),
                }
            }
            s.rform = None;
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
        // US-35: the band unfolded or not, its start (Unix s).
        if let Some(b) = v["bandOpen"].as_bool() {
            s.band_open = b;
        }
        if let Some(t) = v["depart"].as_f64() {
            s.actions.push(SacAction::Depart(t));
        }
        if let Some(k) = v["meteo"].as_str() {
            s.actions.push(SacAction::MeteoChoice(k.to_string()));
        }
    });
    persist();
    if let Some(p) = v["auRefugePreset"].as_str() {
        preset_chosen(p);
    }
    if is_open() {
        paint();
    }
    serde_json::json!({
        "refusedAuRefuge": refused_au,
        "refused": refused,
        "refusedContenants": refused_water,
        "refusedVetements": refused_clothing,
    })
    .to_string()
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
    // US-31: the Sac's « Mettre / Retirer » button of layer `index`.
    let layer = Closure::<dyn FnMut(JsValue)>::new(|v: JsValue| {
        if let Some(i) = v.as_f64().filter(|i| *i >= 0.0) {
            st(|s| s.actions.push(SacAction::Layer(i as usize)));
        }
    });
    let _ = js_sys::Reflect::set(window, &"pyren3dSacLayer".into(), layer.as_ref());
    layer.forget();
}
