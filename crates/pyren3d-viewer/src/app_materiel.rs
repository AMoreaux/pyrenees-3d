//! « Matériel d'alpinisme » (US-34) in the frame loop: the ground around
//! the runner (2 m cells, sampled once), the gestures asked by a button
//! (Sac, pills), the persistent pills (refusal, freeze, approach,
//! « Crampons sur le rocher »), the itinerary hint of the Sac, the
//! Découvrir edge sampling, and the hooks `pyren3dMaterielSet({...})`,
//! `pyren3dMaterielInfo()`.
//!
//! Child module of `app`. The logic is `pyren3d_terrain::physio::{materiel,
//! materiel_ui}`; the matrix runs in the run's 1 s step
//! (`pyren3d_terrain::sortie::sim`) and, for the per-frame refusal by
//! hand, in `app_trail.rs`. No key: every gesture is a button (mouse,
//! Tab). Nothing here is broadcast (US-24).

use std::cell::{Cell, RefCell};

use pyren3d_terrain::physio::materiel::{
    approach_text, gestures_for, ground_at, route_hint_lines, route_need, Class, Gesture, Ground,
    GroundCache, Impact, RoutePoint, Winter,
};
use pyren3d_terrain::physio::materiel_ui::{
    block_pill_markup, gesture_pill_markup, RouteHint, FREEZE_TITLE, ROCK_TITLE,
};
use pyren3d_terrain::physio::model::Surface;
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::sortie::sim::Phase;
use pyren3d_terrain::weather::openmeteo::CellValues;
use pyren3d_terrain::AreaFlags;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use super::App;
use crate::trail_mode as ui;

/// Découvrir samples the edges every this much, m.
pub const EDGE_STEP_M: f64 = 5.0;
/// The approach pill looks this far along a followed route by hand,
/// refreshed this often.
const MANUAL_ROUTE_EVERY_S: f64 = 0.5;
const MANUAL_ROUTE_MAX_OFF_M: f64 = 30.0;

thread_local! {
    /// Clicks on `[data-mat]` and `pyren3dMaterielSet` (JSON), for the
    /// next frame.
    static ACTIONS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static INFO: RefCell<String> = RefCell::new(String::from("{}"));
    /// Metres of the last `walk` hook.
    static WALKED: Cell<f64> = const { Cell::new(0.0) };
    /// Last route profile enrichment: (ms, metres).
    static PROFILE_MS: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
}

fn now_s() -> f64 {
    super::now_ms() / 1_000.0
}

/// The time the last profile's classes and θ took (D32-16).
pub fn note_profile_ms(ms: f64, metres: usize) {
    PROFILE_MS.with(|c| c.set((ms, metres)));
}

/// The ground of one point (class and θ): the DEM, the OSM flags, the
/// US-25 snow surface, the US-21 Relief rule.
pub fn sample(
    height: &dyn Fn(f64, f64) -> Option<f64>,
    flags: &dyn Fn(f64, f64) -> AreaFlags,
    x: f64,
    y: f64,
    snow: bool,
) -> Ground {
    ground_at(x, y, height, flags(x, y), snow)
}

/// A graph edge sampled every 5 m (Découvrir badge), with its height.
pub fn sample_edge(
    line: &[[f64; 2]],
    surface: &[Surface],
    step_m: f64,
    height: &dyn Fn(f64, f64) -> Option<f64>,
    flags: &dyn Fn(f64, f64) -> AreaFlags,
) -> Vec<RoutePoint> {
    let mut out = Vec::new();
    let mut along = 0.0;
    let mut next = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        while next <= along + len + 1e-9 && len > 1e-9 {
            let u = (next - along) / len;
            let (x, y) = (a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1]));
            let piece = (next / step_m.max(1e-6)).floor().max(0.0) as usize;
            let snow = surface
                .get(piece.min(surface.len().saturating_sub(1)))
                .is_some_and(|s| *s == Surface::Snow);
            if let Some(h) = height(x, y) {
                out.push(RoutePoint {
                    ground: sample(height, flags, x, y, snow),
                    h,
                });
            }
            next += EDGE_STEP_M;
        }
        along += len;
    }
    out
}

/// What the app keeps for the gear.
#[derive(Default)]
pub(super) struct GearAppState {
    /// The ground around the runner by 2 m cells.
    pub cache: GroundCache,
    /// The pill painted (its markup).
    pill: String,
    pill_kind: &'static str,
    /// The followed itinerary's hint: (key, hint).
    hint: Option<(String, RouteHint)>,
    /// By hand along a route: the nearest metre and when it was found.
    manual_d: Option<f64>,
    manual_at: f64,
    /// `pyren3dMaterielSet({ weather })`: values replacing the live ones.
    pub forced: Option<CellValues>,
    /// Per-frame cost of the matrix by hand, µs (last frame).
    pub frame_us: f64,
    wired: bool,
    /// DEM tiles loaded when the cache was filled (new tiles: resampled).
    tiles: usize,
}

impl App {
    /// US-34: the gestures of a button (Sac, pill, alert): a run in
    /// « Prête » starts, the runner stands their total.
    pub(super) fn gear_gesture_by_hand(&mut self, gs: &[Gesture]) {
        let [x, h, z] = self.trail.feet;
        let Some(run) = self.trail_run_mut() else {
            ui::show_pill("Matériel : en Trail Réaliste", 3.0, false, now_s());
            return;
        };
        if run.phase == Phase::Ready {
            run.start(false, [x, z, h]);
        }
        if let Err(e) = run.gear_gesture(gs, false) {
            ui::show_pill(e, 3.0, false, now_s());
        }
    }

    /// The Sac's « Itinéraire suivi » block: name, badge, thresholds (once
    /// per route, from its profile and the weather at the start).
    pub(super) fn gear_route_hint(
        &mut self,
    ) -> Option<(String, Option<&'static str>, Vec<String>)> {
        let run = self.trail_run()?;
        let route = run.route.as_ref()?;
        let name = route.name.clone()?;
        let key = format!("{name}:{}", route.pts.len());
        if let Some((k, h)) = &self.gear.hint {
            if *k == key {
                return Some(h.clone());
            }
        }
        let values = run
            .setup
            .weather
            .values_at(run.setup.start_unix_s)
            .map(|(v, _)| v);
        let pts: Vec<RoutePoint> = route
            .pts
            .iter()
            .step_by(5)
            .map(|q| RoutePoint {
                ground: q.ground,
                h: q.h,
            })
            .collect();
        let need = route_need(&pts, values.as_ref());
        let mut classes = Vec::new();
        for q in &pts {
            let c = match q.ground.winter {
                Winter::Glacier => Class::Glacier,
                Winter::None => continue,
                _ => Class::Snow,
            };
            if !classes.contains(&c) {
                classes.push(c);
            }
        }
        if need.weather.requires() && !classes.contains(&Class::Frozen) {
            classes.push(Class::Frozen);
        }
        let hint = (
            name,
            need.badge(),
            route_hint_lines(&Params::v1().materiel, &classes),
        );
        self.gear.hint = Some((key, hint.clone()));
        Some(hint)
    }

    /// Once per frame, after the Trail: clicks and hooks, the pills, the
    /// info.
    pub(super) fn gear_frame(&mut self) {
        if !self.gear.wired {
            self.gear.wired = true;
            wire();
        }
        // Finer DEM tiles arrived: the cells sampled before are resampled.
        if self.heights.len() != self.gear.tiles {
            self.gear.tiles = self.heights.len();
            self.gear.cache.clear();
        }
        for (kind, value) in ACTIONS.with(|a| std::mem::take(&mut *a.borrow_mut())) {
            match kind.as_str() {
                "gesture" => {
                    let gs: Vec<Gesture> = value.split(',').filter_map(Gesture::from_key).collect();
                    if !gs.is_empty() {
                        self.gear_gesture_by_hand(&gs);
                    }
                }
                "sac" => crate::sac::open(),
                "debug" => self.gear_debug(&value),
                _ => {}
            }
        }
        self.gear_pill();
        self.gear_publish();
    }

    /// The impact at the runner this frame (by hand) or this step.
    fn gear_here(&self) -> Option<Impact> {
        let physio = self.trail.physio.as_ref()?;
        physio.gear_here.or(physio.run.gear_impact)
    }

    /// One persistent pill at most: refusal > freeze > approach > rock.
    fn gear_pill(&mut self) {
        let mut html = String::new();
        let mut kind = "";
        let active = self.trail_realiste_active() && self.trail_realiste_hud_visible();
        let here = self.gear_here();
        let pos = [self.trail.free.x, self.trail.free.y];
        let now = now_s();
        // By hand along a route: the nearest metre (throttled).
        let manual_route = self
            .trail_run()
            .is_some_and(|r| !r.auto && r.route.is_some());
        if manual_route && now >= self.gear.manual_at {
            self.gear.manual_at = now + MANUAL_ROUTE_EVERY_S;
            self.gear.manual_d = self.trail_run().and_then(|r| {
                r.route
                    .as_ref()
                    .and_then(|route| route.nearest_downstream(pos, 0.0))
                    .filter(|(_, off)| *off <= MANUAL_ROUTE_MAX_OFF_M)
                    .map(|(d, _)| d)
            });
        }
        if let (true, Some(run)) = (active, self.trail_run()) {
            if let Some(gear) = run.rt.gear.as_ref().filter(|_| run.phase != Phase::Ended) {
                let p = &Params::v1().materiel;
                if let Some(b) = run.gear_block.filter(|_| !run.auto) {
                    html = block_pill_markup(b.missing, b.class, b.label, b.theta_deg, gear);
                    kind = "blocage";
                } else if here.is_some_and(|i| i.precarious) && !gear.equip.crampons && !gear.busy()
                {
                    let gs: Vec<Gesture> = if gear.sac.crampons.emporte {
                        vec![Gesture::Chausser]
                    } else {
                        Vec::new()
                    };
                    let line = if gs.is_empty() {
                        "Pas de crampons dans le Sac · 0,6\u{202f}m/s au plus"
                    } else {
                        "Sol gelé sans crampons · 0,6\u{202f}m/s au plus"
                    };
                    html = gesture_pill_markup(FREEZE_TITLE, Some(line), &gs);
                    kind = "gel";
                } else if !gear.busy() {
                    let from = if run.auto {
                        Some(run.cursor_d)
                    } else {
                        self.gear.manual_d
                    };
                    let ahead = from.and_then(|d| run.gear_ahead(d, p.approche_m).map(|a| (d, a)));
                    if let Some((_, (dist, imp))) = ahead.filter(|_| !run.auto) {
                        let gs: Vec<Gesture> = imp
                            .missing
                            .map(|m| gestures_for(m, gear.equip))
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|g| gear.sac.carried(g.item()))
                            .collect();
                        html = gesture_pill_markup(
                            &approach_text(p, imp.class, imp.label, imp.need, dist),
                            None,
                            &gs,
                        );
                        kind = "approche";
                    } else if gear.equip.crampons
                        && !run.auto
                        && here.is_some_and(|i| i.class == Class::Dry)
                    {
                        html = gesture_pill_markup(ROCK_TITLE, None, &[Gesture::Dechausser]);
                        kind = "rocher";
                    }
                }
            }
        }
        if html == self.gear.pill {
            return;
        }
        self.gear.pill = html.clone();
        self.gear.pill_kind = kind;
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let host = match document.get_element_by_id("mat-pill") {
            Some(el) => el,
            None => {
                let Ok(el) = document.create_element("div") else {
                    return;
                };
                el.set_id("mat-pill");
                let _ = el.set_attribute("class", "mat-host");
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

    /// `pyren3dMaterielSet({...})`: `walk: {heading, metres}`, `weather` (`{t_c, elevation_m,
    /// recent_precip_mm, recent_snow_cm}` replacing the live values, `null`
    /// to clear), `teleport: {x, y}` (local metres), `findGlacier: {minDeg,
    /// maxDeg}` (the runner placed on the nearest OSM glacier point with θ
    /// in range), `gesture: "chausser"` or `["chausser", "sortir-piolet"]`,
    /// `clearCache`.
    fn gear_debug(&mut self, json: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            return;
        };
        if let Some(w) = v.get("weather") {
            self.gear.forced = if w.is_null() {
                None
            } else {
                let mut values = self.weather.resolved.map(|r| r.values).unwrap_or_else(|| {
                    pyren3d_terrain::weather::ScenarioId::BeauFroid
                        .scenario()
                        .values
                });
                let num = |k: &str| w.get(k).and_then(|x| x.as_f64());
                if let Some(t) = num("t_c") {
                    values.t_c = t;
                }
                if let Some(e) = num("elevation_m") {
                    values.elevation_m = e;
                }
                if let Some(r) = num("recent_precip_mm") {
                    values.recent_precip_mm = r;
                }
                if let Some(r) = num("recent_snow_cm") {
                    values.recent_snow_cm = r;
                }
                Some(values)
            };
        }
        if v["clearCache"].as_bool() == Some(true) {
            self.gear.cache.clear();
        }
        let mut target = None;
        if let (Some(x), Some(y)) = (v["teleport"]["x"].as_f64(), v["teleport"]["y"].as_f64()) {
            target = Some((x, y));
        }
        if let Some(f) = v["findGlacier"].as_object() {
            let lo = f.get("minDeg").and_then(|x| x.as_f64()).unwrap_or(10.5);
            let hi = f.get("maxDeg").and_then(|x| x.as_f64()).unwrap_or(25.0);
            target = self.gear_find_glacier(lo, hi);
        }
        if let Some((x, y)) = target {
            if self.trail_realiste_active() {
                self.trail.free =
                    pyren3d_terrain::trail_mode::speed::FreeRunner::new(x, y, self.trail.heading);
                self.trail_place_free();
                self.trail.camera.snap();
            } else {
                self.trail_start_realiste_at(x, y, 0.0);
            }
        }
        // `walk: { heading, metres }`: the runner driven forward by the
        // real per-frame path of the Réaliste (0,1 s substeps, the US-22
        // and US-34 refusals), until the distance, a refusal or 600 s.
        if let Some(w) = v["walk"]
            .as_object()
            .filter(|_| self.trail_realiste_active())
        {
            let heading = w.get("heading").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let metres = w.get("metres").and_then(|x| x.as_f64()).unwrap_or(10.0);
            self.trail.camera.heading = heading;
            self.trail.camera.yaw_offset = 0.0;
            let keys = pyren3d_terrain::trail_mode::speed::RunKeys {
                forward: true,
                ..Default::default()
            };
            let mut done = 0.0;
            for _ in 0..6_000 {
                let step = self.trail_free_substep(keys, true, 0.1);
                done += step;
                let refused = self.trail_run().is_some_and(|r| r.gear_block.is_some())
                    || self.trail.free.blocked.is_some();
                if done >= metres || (step <= 0.0 && refused) {
                    break;
                }
            }
            WALKED.with(|c| c.set(done));
        }
        let gs: Vec<Gesture> = match &v["gesture"] {
            serde_json::Value::String(k) => Gesture::from_key(k).into_iter().collect(),
            serde_json::Value::Array(a) => a
                .iter()
                .filter_map(|k| k.as_str().and_then(Gesture::from_key))
                .collect(),
            _ => Vec::new(),
        };
        if !gs.is_empty() {
            self.gear_gesture_by_hand(&gs);
        }
    }

    /// The nearest glacier point to the runner (or the view) with θ in
    /// `[lo, hi]`: the glacier polygons' rings sampled inwards.
    fn gear_find_glacier(&self, lo: f64, hi: f64) -> Option<(f64, f64)> {
        let areas = self.trail_state.areas.as_deref()?;
        let layout = &self.layout;
        let heights = &self.heights;
        let height =
            |x: f64, y: f64| pyren3d_terrain::ground_height(layout, heights, x, y).map(f64::from);
        let from = [self.trail.free.x, self.trail.free.y];
        let mut best: Option<(f64, (f64, f64))> = None;
        for poly in areas
            .polygons
            .iter()
            .filter(|p| p.kind == pyren3d_terrain::AreaKind::Glacier)
        {
            let Some(ring) = poly.rings.first() else {
                continue;
            };
            let n = ring.len().max(1);
            let c = ring
                .iter()
                .fold([0.0, 0.0], |a, q| [a[0] + q[0], a[1] + q[1]]);
            let c = [c[0] / n as f64, c[1] / n as f64];
            for (k, q) in ring.iter().enumerate().step_by(3) {
                for f in [0.15, 0.35, 0.6] {
                    let x = q[0] + (c[0] - q[0]) * f;
                    let y = q[1] + (c[1] - q[1]) * f;
                    if !areas.in_glacier(x, y) {
                        continue;
                    }
                    let t = pyren3d_terrain::physio::materiel::theta_at(x, y, &height);
                    if t < lo || t > hi {
                        continue;
                    }
                    let d = (x - from[0]).hypot(y - from[1]) + k as f64 * 1e-9;
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, (x, y)));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn gear_publish(&self) {
        let run = self.trail_run();
        let gear = run.and_then(|r| r.rt.gear.as_ref());
        let here = self.gear_here();
        let block = run.and_then(|r| r.gear_block);
        let (profile_ms, profile_m) = PROFILE_MS.with(Cell::get);
        let json = serde_json::json!({
            "active": self.trail_realiste_active(),
            "model": gear.is_some(),
            "carried": gear.map(|g| g.sac.carried_items().iter().map(|i| i.key()).collect::<Vec<_>>()),
            "massG": gear.map(|g| g.sac.mass_g()),
            "carriedKg": run.map(|r| r.rt.mods_now().carried_kg),
            "equip": gear.map(|g| serde_json::json!({
                "crampons": g.equip.crampons, "piolet": g.equip.piolet, "batons": g.equip.batons,
            })),
            "busy": gear.is_some_and(|g| g.busy()),
            "leftS": gear.map(|g| g.left_s()),
            "current": gear.and_then(|g| g.current.map(|c| c.0.key())),
            "cramponsS": gear.map(|g| g.crampons_s),
            "precariousS": gear.map(|g| g.precarious_s),
            "gestures": run.map(|r| r.events.iter().filter_map(|e| match &e.kind {
                pyren3d_terrain::sortie::sim::EventKind::Gesture { gesture, duration_s, auto } =>
                    Some(serde_json::json!({"tS": e.t_s, "gesture": gesture.key(), "durationS": duration_s, "auto": auto})),
                _ => None,
            }).collect::<Vec<_>>()),
            "here": here.map(|i| serde_json::json!({
                "class": i.class.key(),
                "label": i.label.text(),
                "thetaDeg": i.theta_deg,
                "need": i.need.key(),
                "missing": i.missing.map(|m| m.lower()),
                "precarious": i.precarious,
                "extraMTech": i.extra_m_tech,
                "vMax": i.v_max,
                "walkOnly": i.walk_only,
            })),
            "mTech": self.weather.realiste.map(|w| w.m_tech),
            "statusLine": match (here, gear) {
                (Some(i), Some(g)) => pyren3d_terrain::physio::materiel::status_line(&i, g),
                _ => String::new(),
            },
            "block": block.map(|b| serde_json::json!({
                "title": pyren3d_terrain::physio::materiel::block_title(b.missing, b.class, b.label, b.theta_deg),
                "cause": b.cause(),
                "inSac": b.in_sac,
                "tS": b.t_s,
                "dM": b.d_m,
            })),
            "blocks": run.map(|r| r.blocks.len()),
            "freezes": run.map(|r| r.freezes.clone()),
            "pill": self.gear.pill_kind,
            "pillHtml": self.gear.pill,
            "cacheCells": self.gear.cache.len(),
            "frameUs": self.gear.frame_us,
            "profileMs": profile_ms,
            "profileM": profile_m,
            "forcedWeather": self.gear.forced.is_some(),
            "walkedM": WALKED.with(Cell::get),
            "position": [self.trail.free.x, self.trail.free.y],
            "discover": self.discover_gear_report(),
        });
        INFO.with(|i| *i.borrow_mut() = json.to_string());
    }
}

/// `[data-mat]` clicks (pills, the ghost's « Ajouter au Sac ») in the
/// capture phase, and the hooks.
fn wire() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let click = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(|event: web_sys::MouseEvent| {
        let Some(el) = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|t| t.closest("[data-mat]").ok().flatten())
        else {
            return;
        };
        event.prevent_default();
        event.stop_propagation();
        let kind = el.get_attribute("data-mat").unwrap_or_default();
        let value = el.get_attribute("data-v").unwrap_or_default();
        // A focused button would take Space (the Réaliste's pause).
        if event.detail() > 0 {
            if let Some(b) = el.dyn_ref::<web_sys::HtmlElement>() {
                let _ = b.blur();
            }
        }
        ACTIONS.with(|a| a.borrow_mut().push((kind, value)));
    });
    let _ = window.add_event_listener_with_callback_and_bool(
        "click",
        click.as_ref().unchecked_ref(),
        true,
    );
    click.forget();
    let info = Closure::<dyn FnMut() -> String>::new(|| INFO.with(|i| i.borrow().clone()));
    let _ = js_sys::Reflect::set(&window, &"pyren3dMaterielInfo".into(), info.as_ref());
    info.forget();
    let set = Closure::<dyn FnMut(JsValue)>::new(|value: JsValue| {
        let text = js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|s| s.as_string())
            .unwrap_or_default();
        ACTIONS.with(|a| a.borrow_mut().push(("debug".into(), text)));
    });
    let _ = js_sys::Reflect::set(&window, &"pyren3dMaterielSet".into(), set.as_ref());
    set.forget();
}
