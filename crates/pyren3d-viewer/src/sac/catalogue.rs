//! US-38 « Catalogue d'équipements et de ravitaillement » in the Sac: the
//! drawer's state, the runtime fetch of `donnees/catalogue-equipements.v1.json`
//! (never compiled into the wasm; fetched at the first opening of the Sac or
//! of the drawer, cached by the browser), the actions of its buttons, the
//! keyboard inside its search field (↑ / ↓ / Entrée; Échap is the panel's
//! capture handler: the drawer first, then the Sac), « Récents » in
//! `localStorage` (never sent to Supabase), the preview flag of decision
//! 38.2 and the debug state.
//!
//! The logic and the markup are pure and tested in
//! `pyren3d_terrain::catalogue`. Nothing here is broadcast (US-24).

use std::rc::Rc;

use pyren3d_terrain::catalogue::sac::{self as cs, Ligne, Retrait};
use pyren3d_terrain::catalogue::search::{garder_marques, Chip, Filtre, Index};
use pyren3d_terrain::catalogue::ui::{self as cui, Chargement, DrawerView};
use pyren3d_terrain::catalogue::{preview_build, Catalogue, Categorie, Entree, RECENTS_KEY, URL};
use wasm_bindgen::JsCast;
use web_sys::{HtmlInputElement, KeyboardEvent};

use super::{element, st, State};

/// The catalogue as loaded.
#[derive(Clone, Default)]
pub(super) enum Load {
    #[default]
    Idle,
    Loading,
    Failed,
    Ready(Rc<(Catalogue, Index)>),
}

/// The drawer's state (inside the Sac's).
#[derive(Default)]
pub(super) struct Drawer {
    pub open: bool,
    pub load: Load,
    pub preview: bool,
    pub query: String,
    pub chip: Chip,
    pub marques_on: Vec<String>,
    pub marques_open: bool,
    /// Row chosen with ↑ / ↓ (index in the results).
    pub selected: Option<usize>,
    pub recents: Vec<String>,
    pub recents_read: bool,
    /// The line removed at 0 and when (s), for « Annuler » (5 s).
    pub undo: Option<(Retrait, f64)>,
    pub error: Option<&'static str>,
    /// The category the drawer was opened on (« + Personnalisé »).
    pub origin: Option<Categorie>,
}

fn now_s() -> f64 {
    js_sys::Date::now() / 1_000.0
}

/// The loaded catalogue (and its index).
pub(super) fn loaded(s: &State) -> Option<Rc<(Catalogue, Index)>> {
    match &s.cat.load {
        Load::Ready(c) => Some(c.clone()),
        _ => None,
    }
}

/// Fetches the catalogue once (first opening of the Sac or the drawer); a
/// failure (offline without cache) can be retried at the next opening.
pub(super) fn ensure_loaded() {
    let start = st(|s| {
        if !s.cat.recents_read {
            s.cat.recents_read = true;
            s.cat.recents = super::storage()
                .and_then(|st| st.get_item(RECENTS_KEY).ok().flatten())
                .map(|t| cs::recents_from_json(&t))
                .unwrap_or_default();
            let w = super::window();
            let search = w
                .as_ref()
                .and_then(|w| w.location().search().ok())
                .unwrap_or_default();
            let host = w
                .as_ref()
                .and_then(|w| w.location().hostname().ok())
                .unwrap_or_default();
            s.cat.preview = preview_build(&search, &host);
        }
        if matches!(s.cat.load, Load::Idle | Load::Failed) {
            s.cat.load = Load::Loading;
            true
        } else {
            false
        }
    });
    if !start {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        let result = crate::trails::fetch_text(URL)
            .await
            .and_then(|t| Catalogue::parse(&t));
        let preview = st(|s| s.cat.preview);
        st(|s| {
            s.cat.load = match result {
                Ok(c) => {
                    let idx = Index::new(&c, preview);
                    Load::Ready(Rc::new((c, idx)))
                }
                Err(e) => {
                    web_sys::console::warn_1(&format!("catalogue : {e}").into());
                    Load::Failed
                }
            };
            s.painted.clear();
        });
        super::paint();
    });
}

/// The state « Prête » (no run started): « + Ajouter » and the drawer.
pub(super) fn ready(s: &State) -> bool {
    s.ctx.ready
}

/// The brand chips of the current category.
fn marques(s: &State, idx: &Index) -> Vec<String> {
    idx.marques(s.cat.chip, &s.cat.recents)
}

/// The results, best first (indices in the catalogue's articles).
fn results(s: &State, idx: &Index) -> Vec<usize> {
    idx.resultats(&Filtre {
        query: &s.cat.query,
        chip: s.cat.chip,
        marques: &s.cat.marques_on,
        recents: &s.cat.recents,
    })
}

/// The panel decorated for US-38: the lines' pills, the US-34 « + Ajouter »,
/// every « + Ajouter » hidden during a run, the drawer when open.
pub(super) fn decorate(s: &State, html: String) -> String {
    let ready = ready(s);
    let cat = loaded(s);
    let catalogue = cat.as_ref().map(|c| &c.0);
    let html = cui::add_mat_button(&html);
    let html = cui::fill_sac(&html, &s.sac, &s.materiel, catalogue, ready);
    if !ready {
        return cui::hide_add(&html);
    }
    if !s.cat.open {
        return html;
    }
    let left = cui::compact_markup(&s.sac, &s.materiel, catalogue, ready);
    let undo = s
        .cat
        .undo
        .as_ref()
        .filter(|(_, at)| cs::undo_open(*at, now_s()))
        .map(|(r, _)| r.nom());
    let drawer = match &cat {
        Some(c) => {
            let (catalogue, idx) = (&c.0, &c.1);
            let marques = marques(s, idx);
            let results = results(s, idx);
            cui::drawer_markup(&DrawerView {
                chargement: Chargement::Ready(catalogue),
                offered: idx.len(),
                query: &s.cat.query,
                chip: s.cat.chip,
                marques: &marques,
                marques_on: &s.cat.marques_on,
                marques_open: s.cat.marques_open,
                results: &results,
                selected: s.cat.selected.filter(|k| *k < results.len()),
                preview: s.cat.preview,
                sac: &s.sac,
                materiel: &s.materiel,
                undo: undo.as_deref(),
                error: s.cat.error,
            })
        }
        None => cui::drawer_markup(&DrawerView {
            chargement: if matches!(s.cat.load, Load::Failed) {
                Chargement::Failed
            } else {
                Chargement::Loading
            },
            offered: 0,
            query: "",
            chip: s.cat.chip,
            marques: &[],
            marques_on: &[],
            marques_open: false,
            results: &[],
            selected: None,
            preview: s.cat.preview,
            sac: &s.sac,
            materiel: &s.materiel,
            undo: None,
            error: None,
        }),
    };
    cui::with_drawer(&html, &left, &drawer)
}

/// After a paint: the search field keeps the focus and its caret.
pub(super) fn after_paint() {
    if !st(|s| s.open && s.cat.open && ready(s)) {
        return;
    }
    if let Some(input) = element(cui::SEARCH_ID).and_then(|e| e.dyn_into::<HtmlInputElement>().ok())
    {
        let _ = input.focus();
        let n = input.value().encode_utf16().count() as u32;
        let _ = input.set_selection_range(n, n);
    }
}

/// Once per frame (open Sac): the 5 s undo expires; a run started closes
/// the drawer.
pub(super) fn frame() {
    let repaint = st(|s| {
        let mut changed = false;
        if s.cat
            .undo
            .as_ref()
            .is_some_and(|(_, at)| !cs::undo_open(*at, now_s()))
        {
            s.cat.undo = None;
            changed = true;
        }
        if s.cat.open && !ready(s) {
            s.cat.open = false;
            changed = true;
        }
        if changed {
            s.painted.clear();
        }
        changed
    });
    if repaint {
        super::paint();
    }
}

/// « + Ajouter » of a column (or of « Dans le Sac »): the drawer on its
/// category, the focus in the search.
pub(super) fn open_drawer(c: Categorie) {
    if !st(|s| ready(s)) {
        return;
    }
    st(|s| {
        s.cat.open = true;
        s.cat.origin = Some(c);
        s.cat.chip = Chip::Categorie(c);
        s.cat.query.clear();
        s.cat.marques_on.clear();
        s.cat.marques_open = false;
        s.cat.selected = None;
        s.cat.error = None;
        s.form = None;
        s.wform = None;
        s.vform = None;
        s.painted.clear();
    });
    ensure_loaded();
    super::paint();
}

pub(super) fn close_drawer() {
    let was = st(|s| {
        let was = s.cat.open;
        s.cat.open = false;
        s.cat.undo = None;
        s.painted.clear();
        was
    });
    if was {
        super::paint();
    }
}

pub(super) fn is_open() -> bool {
    st(|s| s.cat.open)
}

fn entry(s: &State, id: &str) -> Option<(Entree, String)> {
    let c = loaded(s)?;
    let e = c.0.get(id)?.clone();
    Some((e, c.0.revision.clone()))
}

fn write_recents(recents: &[String]) {
    if let Some(s) = super::storage() {
        let _ = s.set_item(RECENTS_KEY, &cs::recents_to_json(recents));
    }
}

/// « + » or Entrée: one unit of entry `id`.
pub(super) fn plus(id: &str) {
    let done = st(|s| {
        let (e, rev) = entry(s, id)?;
        match cs::add_one(&mut s.sac, &mut s.materiel, &e, &rev) {
            Ok(_) => {
                s.cat.error = None;
                cs::push_recent(&mut s.cat.recents, &e.id);
                Some(s.cat.recents.clone())
            }
            Err(err) => {
                s.cat.error = Some(err);
                s.painted.clear();
                None
            }
        }
    });
    if let Some(recents) = done {
        write_recents(&recents);
        super::persist();
    }
    super::paint();
}

/// « − »: one unit less; at 0 the line leaves, « Annuler » for 5 s.
pub(super) fn minus(id: &str) {
    st(|s| {
        if let Some((e, _)) = entry(s, id) {
            if let Some(r) = cs::remove_one(&mut s.sac, &mut s.materiel, &e) {
                s.cat.undo = Some((r, now_s()));
            }
        }
    });
    super::persist();
    super::paint();
}

fn undo() {
    let done = st(|s| match s.cat.undo.take() {
        Some((r, at)) if cs::undo_open(at, now_s()) => {
            cs::undo(&mut s.sac, &mut s.materiel, r);
            true
        }
        _ => false,
    });
    if done {
        super::persist();
    }
    super::paint();
}

/// The drawer's buttons (`data-sac="cat-…"`). `true` when handled.
pub(super) fn action(name: &str, value: Option<&str>) -> bool {
    match name {
        "cat-open" => {
            if let Some(c) = value.and_then(Categorie::parse) {
                open_drawer(c);
            }
        }
        "cat-close" => close_drawer(),
        "cat-chip" => {
            if let Some(chip) = value.and_then(Chip::parse) {
                st(|s| {
                    s.cat.chip = chip;
                    s.cat.selected = None;
                    if let Some(c) = loaded(s) {
                        let present = c.1.marques(chip, &s.cat.recents);
                        s.cat.marques_on = garder_marques(&s.cat.marques_on, &present);
                    }
                });
                super::paint();
            }
        }
        "cat-brand" => {
            if let Some(m) = value {
                st(|s| {
                    if let Some(k) = s.cat.marques_on.iter().position(|x| x == m) {
                        s.cat.marques_on.remove(k);
                    } else {
                        s.cat.marques_on.push(m.to_string());
                    }
                    s.cat.selected = None;
                });
                super::paint();
            }
        }
        "cat-brands-more" => {
            st(|s| s.cat.marques_open = !s.cat.marques_open);
            super::paint();
        }
        "cat-clear" => {
            st(|s| {
                s.cat.query.clear();
                s.cat.selected = None;
            });
            super::paint();
        }
        "cat-plus" => {
            if let Some(id) = value {
                plus(id);
            }
        }
        "cat-minus" => {
            if let Some(id) = value {
                minus(id);
            }
        }
        "cat-undo" => undo(),
        "cat-perso" => {
            let origin = st(|s| s.cat.origin);
            close_drawer();
            // The manual form of the category (US-28 for the food).
            match origin.unwrap_or(Categorie::Alimentation) {
                Categorie::Alimentation => super::action("add", None, None),
                Categorie::Hydratation => super::action("wadd", None, None),
                Categorie::Vetement => super::action("vadd", None, None),
                Categorie::Alpinisme => {
                    // The US-34 rows are the manual entry (type, « Emporté »,
                    // mass; every usage).
                    if let Some(el) = super::host()
                        .and_then(|h| h.query_selector(".sac-mat .sac-switch").ok().flatten())
                        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
                    {
                        let _ = el.focus();
                    }
                }
            }
        }
        "cat-appliquer" | "cat-garder" => {
            if let Some(l) = value.and_then(Ligne::parse) {
                let changed = st(|s| {
                    let Some(c) = loaded(s) else {
                        return false;
                    };
                    if !ready(s) {
                        return false;
                    }
                    if name == "cat-appliquer" {
                        cs::appliquer(&mut s.sac, &mut s.materiel, l, &c.0)
                    } else {
                        cs::garder(&mut s.sac, &mut s.materiel, l, &c.0.revision)
                    }
                });
                if changed {
                    super::persist();
                }
                super::paint();
            }
        }
        _ => return false,
    }
    true
}

/// Typing in the search field: the results follow at each keystroke.
pub(super) fn input(text: &str) {
    st(|s| {
        s.cat.query = text.to_string();
        s.cat.selected = None;
    });
    super::paint();
}

/// ↑ / ↓ / Entrée inside the search field (nothing else is bound).
pub(super) fn keydown(event: &KeyboardEvent) {
    let code = event.key();
    if !matches!(code.as_str(), "ArrowDown" | "ArrowUp" | "Enter") {
        return;
    }
    event.prevent_default();
    let pick = st(|s| {
        let c = loaded(s)?;
        let res = results(s, &c.1);
        if res.is_empty() {
            return None;
        }
        let last = res.len() - 1;
        match code.as_str() {
            "ArrowDown" => {
                s.cat.selected = Some(s.cat.selected.map_or(0, |k| (k + 1).min(last)));
                None
            }
            "ArrowUp" => {
                s.cat.selected = Some(s.cat.selected.map_or(0, |k| k.saturating_sub(1)));
                None
            }
            _ => {
                let k = s.cat.selected.unwrap_or(0).min(last);
                s.cat.selected = Some(k);
                c.0.articles.get(res[k]).map(|e| e.id.clone())
            }
        }
    });
    match pick {
        Some(id) => plus(&id),
        None => super::paint(),
    }
}

/// The debug state (`pyren3dSacInfo().catalogue`).
pub(super) fn info(s: &State) -> serde_json::Value {
    let c = loaded(s);
    let (results, marques) = match &c {
        Some(c) => (
            results(s, &c.1)
                .iter()
                .filter_map(|&i| c.0.articles.get(i).map(|e| e.id.clone()))
                .collect::<Vec<_>>(),
            marques(s, &c.1),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let lines: Vec<serde_json::Value> = cs::lignes(&s.sac, &s.materiel)
        .into_iter()
        .map(|l| {
            let e = cs::etat(&s.sac, &s.materiel, l, c.as_ref().map(|c| &c.0));
            serde_json::json!({ "line": l.key(), "etat": format!("{e:?}") })
        })
        .collect();
    serde_json::json!({
        "state": match s.cat.load {
            Load::Idle => "idle",
            Load::Loading => "loading",
            Load::Failed => "failed",
            Load::Ready(_) => "ready",
        },
        "loaded": c.is_some(),
        "revision": c.as_ref().map(|c| c.0.revision.clone()),
        "count": c.as_ref().map_or(0, |c| c.0.articles.len()),
        "offered": c.as_ref().map_or(0, |c| c.1.len()),
        "preview": s.cat.preview,
        "drawerOpen": s.cat.open,
        "ready": ready(s),
        "chip": s.cat.chip.key(),
        "query": s.cat.query,
        "brands": marques,
        "brandsOn": s.cat.marques_on,
        "results": results,
        "selected": s.cat.selected,
        "recents": s.cat.recents,
        "undo": s.cat.undo.as_ref().map(|(r, _)| r.nom()),
        "error": s.cat.error,
        "filterInSac": s.sac.contenants.iter().any(|c| c.filtre),
        "lines": lines,
    })
}
