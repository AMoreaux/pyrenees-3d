//! « Ravitaillement aux refuges » (US-36) in the frame loop: the US-20
//! extract as refuge sites (local metres) handed to the run and to the
//! route profiles, the markers of the Trail Réaliste (pictogram of the
//! type, cyan « eau » dot for an open refuge, within 500 m; nothing in the
//! other modes), the proposal card top centre under the pill (or the
//! information pill, or the stop's progress bar), its buttons (mouse, Tab,
//! Entrée; Échap ignores), and the hooks `pyren3dRefugeInfo()` and
//! `pyren3dRefugeSet({...})`.
//!
//! Child module of `app`. The logic is `pyren3d_terrain::ravitaillement`
//! and the run's step (`pyren3d_terrain::sortie::sim`). No key is added.
//! Nothing here is broadcast (US-24).

use std::cell::RefCell;

use glam::{Mat4, Vec3};
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::ravitaillement::arret::{supply_s, water_s};
use pyren3d_terrain::ravitaillement::proximite::{source_near, RefugeSite};
use pyren3d_terrain::ravitaillement::saisons::{Etat, Saisons, SAISONS_FILE};
use pyren3d_terrain::ravitaillement::ui::{card_kind, card_markup, progress_markup, CardView};
use pyren3d_terrain::sortie::sim::Phase;
use pyren3d_terrain::{ground_height, MARKER_LIFT_M};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use super::App;
use crate::project::project_css;
use crate::trail_mode as ui;

thread_local! {
    /// Clicks on `[data-rv]`, Échap and `pyren3dRefugeSet` (JSON), for the
    /// next frame.
    static ACTIONS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static INFO: RefCell<String> = RefCell::new(String::from("{}"));
    /// The card is a proposal (Échap ignores it).
    static CARD_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn now_s() -> f64 {
    super::now_ms() / 1_000.0
}

#[derive(Default)]
pub(super) struct RavitState {
    wired: bool,
    /// The extract as sites (local metres), once the refuges are loaded.
    pub sites: Vec<RefugeSite>,
    markers: Vec<web_sys::Element>,
    shown: Vec<usize>,
    /// The card painted (its markup) and its kind.
    card: String,
    card_kind: &'static str,
    /// `crate::sac::version()` the run's « au refuge » articles follow.
    seen: u64,
    /// Test hook: the start of the next run (Unix s, Paris wall clock).
    pub forced_start: Option<f64>,
    last_error: Option<String>,
}

impl App {
    /// The refuge sites (empty until the US-20 extract is loaded).
    pub(super) fn refuge_sites(&mut self) -> Vec<RefugeSite> {
        if self.ravit.sites.is_empty() && !self.refuge_state.refuges.is_empty() {
            let projection = self.layout.projection;
            self.ravit.sites = self
                .refuge_state
                .refuges
                .iter()
                .map(|r| {
                    let (x, y) = projection.to_local(r.lon, r.lat);
                    RefugeSite::of(r, [x, y])
                })
                .collect();
        }
        self.ravit.sites.clone()
    }

    /// Guarded refuges and gîtes `(osm id, name)` (the Sac's targets).
    pub(super) fn refuge_targets(&self) -> Vec<(String, String)> {
        self.refuge_state
            .refuges
            .iter()
            .filter(|r| {
                matches!(
                    r.kind,
                    pyren3d_terrain::RefugeKind::Garde | pyren3d_terrain::RefugeKind::Gite
                )
            })
            .map(|r| (r.id.clone(), r.name.clone()))
            .collect()
    }

    /// The scene time a new run starts at (the test hook may force it).
    pub(super) fn refuge_start_override(&self) -> Option<f64> {
        self.ravit.forced_start
    }

    /// Once per frame, after the Trail and the water points.
    pub(super) fn ravit_frame(&mut self, view_proj: Mat4) {
        if !self.ravit.wired {
            self.ravit.wired = true;
            wire();
        }
        let sites = self.refuge_sites();
        // The run knows the refuges and the Sac's « au refuge » articles.
        let version = crate::sac::version();
        let changed = version != self.ravit.seen;
        if let Some(run) = self.trail_run_mut() {
            if run.refuges.sites.is_empty() && !sites.is_empty() {
                let arts = crate::sac::au_refuge().articles;
                run.set_refuges(sites.clone(), arts);
            } else if changed {
                run.follow_au_refuge(crate::sac::au_refuge().articles);
            }
        }
        self.ravit.seen = version;
        for (kind, value) in ACTIONS.with(|a| std::mem::take(&mut *a.borrow_mut())) {
            self.ravit_action(&kind, &value);
        }
        self.ravit_markers(view_proj);
        self.ravit_card();
        self.ravit_publish();
    }

    /// US-37: « Ravitailler » of the action panel: the card's own action
    /// (`water` or `supply`).
    pub(super) fn ravit_do(&mut self, kind: &str) {
        self.ravit_action(kind, "");
    }

    fn ravit_action(&mut self, kind: &str, value: &str) {
        match kind {
            "water" | "supply" => {
                let Some(run) = self.trail_run_mut() else {
                    return;
                };
                let r = if kind == "water" {
                    run.refuge_water()
                } else {
                    run.refuge_supply()
                };
                match r {
                    Ok(_) => self.ravit.last_error = None,
                    Err(e) => {
                        self.ravit.last_error = Some(e.to_string());
                        ui::show_pill(e, 3.0, false, now_s());
                    }
                }
            }
            "ignore" => {
                if let Some(run) = self.trail_run_mut() {
                    run.refuge_ignore();
                }
            }
            "interrupt" => {
                if let Some(run) = self.trail_run_mut() {
                    run.refuge_interrupt();
                }
            }
            "sac" => crate::sac::open(),
            "debug" => self.ravit_debug(value),
            _ => {}
        }
    }

    /// The markers: in the Réaliste, the refuges within 500 m.
    fn ravit_markers(&mut self, view_proj: Mat4) {
        if self.ravit.markers.is_empty() && !self.ravit.sites.is_empty() {
            self.ravit.markers = create_markers(&self.ravit.sites);
        }
        let p = &Params::v1().refuges;
        let active = self.trail_realiste_active() && !self.trail_realiste_hidden();
        let feet = self.trail_feet();
        let runner = [feet[0], feet[2]];
        let now = self.ravit_scene_s();
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        let mut shown = Vec::new();
        for (i, node) in self.ravit.markers.iter().enumerate() {
            let s = &self.ravit.sites[i];
            let at = (active && s.dist(runner) <= p.visible_m)
                .then(|| {
                    let [x, y] = s.xy;
                    let g =
                        ground_height(&self.layout, &self.heights, x, y).unwrap_or(feet[1] as f32);
                    project_css(
                        view_proj,
                        Vec3::new(x as f32, g + MARKER_LIFT_M + 6.0, y as f32),
                        css_w,
                        css_h,
                    )
                })
                .flatten();
            if at.is_some() {
                shown.push(i);
            }
            let open = matches!(s.etat(now), Etat::Ouvert { .. });
            paint_marker(node, at, open);
        }
        self.ravit.shown = shown;
    }

    /// The simulated time now: the run's, else the scene's.
    fn ravit_scene_s(&self) -> f64 {
        match self.trail_run().filter(|r| r.started()) {
            Some(r) => r.scene_unix_s(),
            None => self
                .ravit
                .forced_start
                .unwrap_or(self.scene_unix_ms() / 1_000.0),
        }
    }

    /// The card, the information pill or the progress bar (manual run
    /// only; the autoplay plays its own policies).
    fn ravit_card(&mut self) {
        let mut html = String::new();
        let mut kind = "";
        let active = self.trail_realiste_active() && self.trail_realiste_hud_visible();
        if let (true, Some(run)) = (active, self.trail_run()) {
            let p = Params::v1();
            let live = matches!(run.phase, Phase::Running | Phase::Paused) && !run.auto;
            if let Some(stop) = run.rt.refuge.as_ref().filter(|_| live) {
                html = progress_markup(stop, run.phase == Phase::Paused);
                kind = "arret";
            } else if let Some(v) = run.refuge_view().filter(|v| live && !v.handled) {
                let site = &run.refuges.sites[v.site];
                let h = run.rt.hydration.as_ref();
                let units = h.map_or(0, |h| h.units_to_fill());
                let planned = run.refuges.planned_for(site);
                let (water, potable) = (&self.water.local, &self.water.potable);
                let source = (!site.guarded())
                    .then(|| source_near(&p.refuges, site.xy, water, potable))
                    .flatten()
                    .map(|(i, d, pot)| {
                        let title = self
                            .water
                            .points
                            .get(i)
                            .map(|w| w.title())
                            .unwrap_or_default();
                        let title = if title.is_empty() || title == "Source" {
                            "Source".to_string()
                        } else {
                            format!("Source {title}")
                        };
                        (title, d, pot)
                    });
                html = card_markup(&CardView {
                    site,
                    etat: &v.etat,
                    dist_m: v.dist_m,
                    source_line: Saisons::v1().source_text(&site.id),
                    water_left_l: h.map_or(0.0, |h| h.water_left_l()),
                    capacity_l: h.map_or(0.0, |h| h.capacity_l()),
                    units,
                    articles: planned.iter().map(|i| &run.refuges.articles[*i]).collect(),
                    energy: run.samples.last().map(|q| q.glycogen_frac),
                    deficit: h.map(|h| h.deficit()),
                    source,
                    water_s: water_s(p, units as u32),
                    supply_s: supply_s(p, units as u32),
                    paused: run.phase == Phase::Paused,
                });
                kind = card_kind(site, &v.etat);
            }
        }
        CARD_OPEN.with(|c| c.set(matches!(kind, "proposition" | "non-verifie")));
        if html == self.ravit.card {
            return;
        }
        self.ravit.card = html.clone();
        self.ravit.card_kind = kind;
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let host = match document.get_element_by_id("rv-host") {
            Some(el) => el,
            None => {
                let Ok(el) = document.create_element("div") else {
                    return;
                };
                el.set_id("rv-host");
                let _ = el.set_attribute("class", "rv-host");
                let _ = el.set_attribute("lang", "fr");
                if let Some(body) = document.body() {
                    let _ = body.append_child(&el);
                }
                el
            }
        };
        host.set_inner_html(&html);
        if html.is_empty() {
            let _ = host.set_attribute("hidden", "");
        } else {
            let _ = host.remove_attribute("hidden");
        }
    }

    /// `pyren3dRefugeSet({...})`: `teleport: {refuge, distanceM}` (the
    /// runner placed `distanceM` east of the refuge whose name or id
    /// contains `refuge`), `time: "2026-12-12T20:59"` (Paris: the current
    /// simulated time of a started run, else the start of the next one;
    /// `null` clears), `action: "water" | "supply" | "ignore" |
    /// "interrupt"`.
    fn ravit_debug(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if v.get("time").is_some_and(|t| t.is_null()) {
            self.ravit.forced_start = None;
        }
        if let Some(t) = v["time"].as_str().and_then(parse_local) {
            let t = t as f64;
            match self.trail_run_mut().filter(|r| r.started()) {
                Some(run) => run.setup.start_unix_s = t - f64::from(run.clock_s),
                None => self.ravit.forced_start = Some(t),
            }
        }
        if let Some(tp) = v["teleport"].as_object() {
            let key = tp
                .get("refuge")
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_lowercase();
            let d = tp.get("distanceM").and_then(|x| x.as_f64()).unwrap_or(15.0);
            let sites = self.refuge_sites();
            if let Some(s) = sites
                .iter()
                .find(|s| s.name.to_lowercase().contains(&key) || s.id == key)
            {
                let (x, y) = (s.xy[0] + d, s.xy[1]);
                if self.trail_realiste_active() {
                    self.trail.free = pyren3d_terrain::trail_mode::speed::FreeRunner::new(
                        x,
                        y,
                        self.trail.heading,
                    );
                    self.trail_place_free();
                    self.trail.camera.snap();
                } else {
                    self.trail_start_realiste_at(x, y, 0.0);
                }
            }
        }
        if let Some(a) = v["action"].as_str() {
            let a = a.to_string();
            self.ravit_action(&a, "");
        }
    }

    fn ravit_publish(&self) {
        let run = self.trail_run();
        let now = self.ravit_scene_s();
        let feet = self.trail_feet();
        let runner = [feet[0], feet[2]];
        let near = run.and_then(|r| r.refuge_view()).map(|v| {
            let s = &self.ravit.sites[v.site];
            serde_json::json!({
                "id": s.id,
                "name": s.name,
                "kind": s.kind.css(),
                "distanceM": v.dist_m,
                "state": v.etat.key(),
                "pill": v.etat.pill(s.kind),
                "handled": v.handled,
                "departure": v.departure,
            })
        });
        let nearest = self
            .ravit
            .sites
            .iter()
            .map(|s| (s, s.dist(runner)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(s, d)| {
                serde_json::json!({
                    "id": s.id, "name": s.name, "distanceM": d,
                    "state": s.etat(now).key(), "pill": s.etat(now).pill(s.kind),
                })
            });
        let stop = run.and_then(|r| r.rt.refuge.as_ref()).map(|s| {
            serde_json::json!({
                "name": s.name, "totalS": s.total_s(), "elapsedS": s.elapsed_s,
                "leftS": s.left_s(), "units": s.units, "filled": s.filled,
                "supply": s.supplying(), "articles": s.articles.len(),
            })
        });
        let text = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("rv-host"))
            .and_then(|e| e.text_content())
            .unwrap_or_default();
        let buttons: Vec<serde_json::Value> = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.query_selector_all("#rv-host [data-rv]").ok())
            .map(|list| {
                (0..list.length())
                    .filter_map(|i| list.item(i))
                    .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
                    .map(|e| {
                        serde_json::json!({
                            "action": e.get_attribute("data-rv"),
                            "text": e.text_content(),
                            "disabled": e.has_attribute("disabled"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let events: Vec<serde_json::Value> = run
            .map(|r| {
                r.events
                    .iter()
                    .filter_map(|e| {
                        let key = pyren3d_terrain::sortie::bilan::event_key(&e.kind);
                        let label = match &e.kind {
                            pyren3d_terrain::sortie::sim::EventKind::Alert(a) => {
                                Some(pyren3d_terrain::sortie::text::alert_label(*a, e.t_s, r))
                            }
                            k => pyren3d_terrain::sortie::text::event_label(k),
                        };
                        (key.starts_with("refuge") || key.starts_with("alerte-refuge"))
                            .then(|| serde_json::json!({ "tS": e.t_s, "key": key, "label": label }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let json = serde_json::json!({
            "seasonsFile": SAISONS_FILE,
            "seasonsVersion": Saisons::v1().version,
            "sites": self.ravit.sites.len(),
            "realiste": self.trail_realiste_active(),
            "phase": run.map(|r| r.phase.key()),
            "auto": run.map(|r| r.auto),
            "sceneLocal": local_text(now),
            "near": near,
            "nearest": nearest,
            "markers": self.ravit.shown.iter().map(|&i| self.ravit.sites[i].name.clone()).collect::<Vec<_>>(),
            "card": self.ravit.card_kind,
            "cardVisible": !self.ravit.card.is_empty(),
            "cardText": text,
            "buttons": buttons,
            "stop": stop,
            "standing": run.is_some_and(|r| r.rt.standing_still()),
            "waterLeftL": run.and_then(|r| r.rt.hydration.as_ref().map(|h| h.water_left_l())),
            "capacityL": run.and_then(|r| r.rt.hydration.as_ref().map(|h| h.capacity_l())),
            "eatenG": run.map(|r| r.rt.fuel.eaten_g),
            "carriedKg": run.map(|r| r.rt.mods_now().carried_kg),
            "movingS": run.map(|r| r.rt.session.moving_s),
            "totalS": run.map(|r| r.rt.session.total_s),
            "articles": run.map(|r| r.refuges.articles.len()),
            "taken": run.map(|r| r.refuges.taken.iter().filter(|t| **t).count()),
            "routeRefuges": run.and_then(|r| r.route.as_ref()).map(|route| route.refuges.iter().map(|p| serde_json::json!({
                "name": p.name, "kind": p.kind.css(), "d": p.d, "offM": p.off_m, "departure": p.departure,
            })).collect::<Vec<_>>()),
            "events": events,
            "unused": run.map(|r| r.unused_refuges()),
            "lastError": self.ravit.last_error,
            "forcedStart": self.ravit.forced_start.map(local_text),
        });
        INFO.with(|i| *i.borrow_mut() = json.to_string());
    }
}

/// « 2026-12-12T10:00 » (Paris) → Unix s.
fn parse_local(text: &str) -> Option<i64> {
    let (date, time) = text.split_once('T')?;
    let mut d = date.split('-');
    let y = d.next()?.parse().ok()?;
    let mo = d.next()?.parse().ok()?;
    let da = d.next()?.parse().ok()?;
    let mut t = time.split(':');
    let h = t.next()?.parse().ok()?;
    let mi = t.next()?.parse().ok()?;
    let s: i64 = t.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    Some(pyren3d_terrain::fantome::tz::paris_to_utc(y, mo, da, h, mi) + s)
}

fn local_text(unix_s: f64) -> String {
    let c = pyren3d_terrain::fantome::tz::paris_civil(unix_s.floor() as i64);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        c.y, c.mo, c.d, c.h, c.mi, c.s
    )
}

const DOT: &str = r#"<span class="rvm-dot" aria-hidden="true"><svg viewBox="0 0 16 20"><path d="M8 3 C8 3 4 9 4 12 a4 4 0 0 0 8 0 C12 9 8 3 8 3 Z"/></svg></span>"#;

/// One marker per refuge in `#rv-markers` (created on demand), hidden
/// until placed: the US-20 pictogram, the cyan « eau » dot when open.
fn create_markers(sites: &[RefugeSite]) -> Vec<web_sys::Element> {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return Vec::new();
    };
    let host = match document.get_element_by_id("rv-markers") {
        Some(h) => h,
        None => {
            let Ok(h) = document.create_element("div") else {
                return Vec::new();
            };
            h.set_id("rv-markers");
            let _ = h.set_attribute("aria-hidden", "true");
            if let Some(body) = document.body() {
                let _ = body.append_child(&h);
            }
            h
        }
    };
    sites
        .iter()
        .filter_map(|s| {
            let el = document.create_element("span").ok()?;
            let _ = el.set_attribute("class", &format!("rvm rvm-{}", s.kind.css()));
            let _ = el.set_attribute("data-refuge", &s.id);
            let _ = el.set_attribute("title", &s.name);
            let _ = el.set_attribute("hidden", "");
            el.set_inner_html(&format!("{}{DOT}", s.kind.icon_svg()));
            let _ = host.append_child(&el);
            Some(el)
        })
        .collect()
}

fn paint_marker(el: &web_sys::Element, at: Option<(f32, f32)>, open: bool) {
    match at {
        Some((x, y)) => {
            let style = format!("--x:{x:.1}px;--y:{y:.1}px");
            if el.get_attribute("style").as_deref() != Some(style.as_str()) {
                let _ = el.set_attribute("style", &style);
            }
            let class = el.get_attribute("class").unwrap_or_default();
            let want_open = class.contains(" is-open");
            if open != want_open {
                let c = if open {
                    format!("{class} is-open")
                } else {
                    class.replace(" is-open", "")
                };
                let _ = el.set_attribute("class", &c);
            }
            if el.has_attribute("hidden") {
                let _ = el.remove_attribute("hidden");
            }
        }
        None => {
            if !el.has_attribute("hidden") {
                let _ = el.set_attribute("hidden", "");
            }
        }
    }
}

/// `[data-rv]` clicks (capture phase), Échap on an open proposal, the
/// hooks.
fn wire() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
        let Some(el) = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|t| t.closest("[data-rv]").ok().flatten())
        else {
            return;
        };
        event.prevent_default();
        event.stop_propagation();
        if el.has_attribute("disabled") {
            return;
        }
        let kind = el.get_attribute("data-rv").unwrap_or_default();
        // A focused button would take Space (the Réaliste's pause).
        if event.detail() > 0 {
            if let Some(b) = el.dyn_ref::<web_sys::HtmlElement>() {
                let _ = b.blur();
            }
        }
        ACTIONS.with(|a| a.borrow_mut().push((kind, String::new())));
    });
    let _ = window.add_event_listener_with_callback_and_bool(
        "click",
        click.as_ref().unchecked_ref(),
        true,
    );
    click.forget();
    // Échap ignores an open proposal (no new key); Entrée on a focused
    // button is the browser's click.
    let key = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(|event: web_sys::KeyboardEvent| {
        if event.code() != "Escape"
            || !CARD_OPEN.with(std::cell::Cell::get)
            || crate::sac::is_open()
        {
            return;
        }
        event.stop_immediate_propagation();
        event.prevent_default();
        ACTIONS.with(|a| a.borrow_mut().push(("ignore".into(), String::new())));
    });
    let _ = window.add_event_listener_with_callback_and_bool(
        "keydown",
        key.as_ref().unchecked_ref(),
        true,
    );
    key.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dRefugeInfo".into(), info.as_ref());
    info.forget();
    let set = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        let text = js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        ACTIONS.with(|a| a.borrow_mut().push(("debug".into(), text)));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dRefugeSet".into(), set.as_ref());
    set.forget();
}
