//! « Sac et alimentation » (US-28) in the frame loop: the Sac panel's
//! context (forecast banner at the reference altitude, the run's stock and
//! gut pool, where « Partir en Réaliste » starts), its actions (« Manger »,
//! « Partir en Réaliste »), the Sac's changes reaching the run, and the
//! Réaliste messages (45 min reminder, « Réserves basses (25 %) · Sac : O »).
//! US-29: « Boire » / « Remplir » (within 15 m of a water point), the run's
//! water and the sweat line in the Sac, the water pills (« Déshydratation »,
//! « Point d'eau · Remplir : O », « Flasques vides », « Remplissage »).
//!
//! US-31: « Mettre / Retirer » a layer (30 s standing), the run's layers
//! and thermal state in the Sac, the isolation bar at the planned effort
//! (forecast's most demanding hour), the pills « Vous avez froid » and
//! « Changement de couche ».
//!
//! Child module of `app`. The logic is `pyren3d_terrain::physio::{sac,
//! sac_ui}`; the page side is `crate::sac`. Nothing here is broadcast (US-24).

use pyren3d_terrain::physio::hydratation::SweatProfile;
use pyren3d_terrain::physio::hydratation_ui::{
    is_water_pill, sweat_line, water_pill, WaterPill, WaterState,
};
use pyren3d_terrain::physio::model::Zones;
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::points_eau::RouteWater;
use pyren3d_terrain::physio::sac_ui::{banner_altitude, forecast_banner, fuel_pill, FuelPill};
use pyren3d_terrain::physio::thermique_ui::{
    is_thermal_pill, sac_bar, thermal_pill, BarView, PillState, ThermalPill,
};
use pyren3d_terrain::trail_mode::keys::SubMode;
use pyren3d_terrain::weather::MeteoParams;
use pyren3d_terrain::CameraMode;

use super::App;
use crate::sac::{ClothingSnap, Ctx, RunSnap, SacAction, Start, WaterSnap};
use crate::trail_mode as ui;
use pyren3d_terrain::sortie::sim::EventKind;

/// The forecast banner is rebuilt this often.
const BANNER_EVERY_MS: f64 = 1_000.0;
/// The reminder pill stays this long.
const REMINDER_S: f64 = 10.0;

#[derive(Default)]
pub(super) struct SacAppState {
    /// « Partir en Réaliste » from a route (US-27): its estimated time, s,
    /// until that session ends.
    pub route_s: Option<f64>,
    /// `crate::sac::version()` the run's fuel last read.
    seen: u64,
    banner_at_ms: f64,
    banner: Option<(pyren3d_terrain::physio::sac_ui::Banner, f64)>,
    pub reminders_shown: u32,
    pub reminder_text: Option<String>,
    /// A low-reserve pill of ours is shown.
    low_shown: bool,
    /// US-29: the water points of the route of « Partir en Réaliste ».
    pub route_water: Option<RouteWater>,
    /// US-36: the refuges of that route at their estimated passage.
    pub route_refuges: Option<pyren3d_terrain::ravitaillement::proximite::RouteRefuges>,
    /// The water pill on screen (ours).
    water_pill: Option<String>,
    /// US-31: the isolation bar (rebuilt with the banner).
    bar: Option<BarView>,
    /// « Vous avez froid » shown this session (count, for the hooks).
    pub cold_shown: u32,
    /// US-35: the band's chosen start (Unix s; `None`: the scene time),
    /// its markup and hook info, rebuilt every second while the Sac is open.
    pub depart_s: Option<f64>,
    pub band_at_ms: f64,
    pub band: Option<(String, serde_json::Value)>,
}

/// The pill's clock (`trail_mode::tick_pill` compares with
/// `performance.now()`, not the wall clock).
fn now_s() -> f64 {
    super::now_ms() / 1_000.0
}

impl App {
    /// Once per frame, after the weather and the Trail.
    pub(super) fn sac_frame(&mut self) {
        // US-32: the ghost button follows the route choice.
        crate::sac::set_ghost_ready(self.sortie_ghost_ready());
        self.sac_actions();
        self.sac_follow_changes();
        self.sac_messages();
        let ctx = self.sac_ctx();
        crate::sac::frame(ctx);
    }

    /// « Manger », « Partir en Réaliste »: right after the Trail's actions
    /// (so the dock of this frame shows the portion), and again late in the
    /// frame for clicks made meanwhile.
    pub(super) fn sac_actions(&mut self) {
        for action in crate::sac::take_actions() {
            match action {
                SacAction::Eat(i) => self.sac_eat(i),
                SacAction::Go => self.sac_go(),
                SacAction::Drink => self.sac_drink(),
                SacAction::Refill => self.sac_refill(),
                SacAction::Layer(i) => self.sac_layer(i),
                SacAction::Gear(gs) => self.gear_gesture_by_hand(&gs),
                SacAction::MeteoChoice(k) => {
                    crate::weather::choose_key(&k);
                    self.sac.band_at_ms = 0.0;
                }
                SacAction::Depart(t) => {
                    self.sac.depart_s = Some(t);
                    self.sac.band_at_ms = 0.0;
                }
            }
        }
    }

    /// The Sac changed: the reminder setting reaches the run's fuel (the
    /// Réaliste's engine, running or kept for the next session); the stock
    /// too as long as nothing was eaten in this session. Called at the
    /// start of the frame, before anything ticks the run (the Trail's
    /// actions, `pyren3dRealisteSet({ advance_s })`), and again in
    /// `sac_frame`.
    pub(super) fn sac_follow_changes(&mut self) {
        let version = crate::sac::version();
        if self.sac.seen == version {
            return;
        }
        self.sac.seen = version;
        let sac = crate::sac::current();
        if let Some(rt) = self.trail_physio_mut() {
            rt.fuel.follow(&sac);
            // US-29: the run's water follows while nothing was drunk.
            if let Some(h) = rt.hydration.as_mut() {
                h.follow(&sac.contenants);
            }
            // US-31: the run's layers follow while none was changed.
            if let Some(t) = rt.thermal.as_mut() {
                t.follow(&Params::v1().vetements, &sac.vetements);
            }
            // US-34: the run carries the gear of the Sac.
            if let Some(g) = rt.gear.as_mut() {
                g.follow(crate::sac::materiel());
            }
        }
        self.sac.bar = None;
    }

    /// US-31 « Mettre / Retirer »: layer `i` of the run, 30 s standing. Not
    /// in pause, one change at a time.
    fn sac_layer(&mut self, i: usize) {
        let Some(rt) = self.trail_realiste_mut() else {
            return;
        };
        let name = rt
            .thermal
            .as_ref()
            .and_then(|t| t.layers.get(i))
            .map(|l| l.nom.clone());
        match rt.toggle_layer(i) {
            Err(e) => ui::show_pill(e, 3.0, false, now_s()),
            Ok(_) => {
                let worn = rt.thermal.as_ref().is_some_and(|t| t.layers[i].worn);
                // US-32: a timestamped event of the run.
                if let (Some(run), Some(name)) = (self.trail_run_mut(), name) {
                    run.note(EventKind::Layer {
                        index: i,
                        name,
                        worn,
                        auto: false,
                    });
                }
            }
        }
    }

    /// US-29 « Boire »: one gorgée of the run's water. Not in pause.
    fn sac_drink(&mut self) {
        let Some(rt) = self.trail_realiste_mut() else {
            return;
        };
        if rt.paused {
            return;
        }
        match rt.drink() {
            Err(e) => ui::show_pill(e, 3.0, false, now_s()),
            Ok(l) => {
                if let Some(run) = self.trail_run_mut() {
                    run.note(EventKind::Drink { l, auto: false });
                }
            }
        }
    }

    /// US-29 « Remplir »: only within 15 m of a water point (any
    /// potability: « potabilité non garantie » is said, not refused). Not
    /// in pause.
    /// US-37: « Remplir » of the action panel (the Sac's function).
    pub(super) fn sac_refill_now(&mut self) {
        self.sac_refill();
    }

    fn sac_refill(&mut self) {
        let (near, in_reach) = self.water_near();
        // US-38 (38.1 A): a source without a potability tag with a filter
        // in the Sac: « Remplir et filtrer » (the source keeps its label).
        let unsure = near.as_ref().is_some_and(|n| !n.potable);
        let Some(rt) = self.trail_realiste_mut() else {
            return;
        };
        if rt.paused {
            return;
        }
        if !in_reach {
            ui::show_pill(
                pyren3d_terrain::physio::hydratation::ERR_TOO_FAR,
                3.0,
                false,
                now_s(),
            );
            return;
        }
        let filtered = unsure && rt.has_filter();
        let result = if filtered {
            rt.refill_filtered()
        } else {
            rt.refill()
        };
        match result {
            Err(e) => ui::show_pill(e, 3.0, false, now_s()),
            Ok(stand_s) => {
                if let Some(run) = self.trail_run_mut() {
                    run.note(EventKind::Refill {
                        water: None,
                        stand_s,
                        auto: false,
                        filtered,
                    });
                }
            }
        }
    }

    /// « Manger »: one portion of the run's stock (not of the preparation).
    /// Not in pause.
    fn sac_eat(&mut self, i: usize) {
        let a = &Params::v1().alimentation;
        let Some(rt) = self.trail_realiste_mut() else {
            return;
        };
        if rt.paused {
            return;
        }
        let name = rt
            .fuel
            .stock
            .get(i)
            .map(|s| s.nom.clone())
            .unwrap_or_default();
        match rt.fuel.eat(a, i) {
            Err(e) => ui::show_pill(e, 3.0, false, now_s()),
            Ok(g) => {
                if let Some(run) = self.trail_run_mut() {
                    run.note(EventKind::Eat {
                        item: i,
                        name,
                        g,
                        auto: false,
                    });
                }
            }
        }
    }

    /// « Partir en Réaliste », the existing ways: the route in focus in
    /// Découvrir (US-27), else the Réaliste sub-mode of the Trail (B), else
    /// the Trail at the centre of the view (R). Without a profile, the US-25
    /// form opens first.
    fn sac_go(&mut self) {
        if self.trail_realiste_active() {
            return;
        }
        crate::sac::close();
        if let Some(rank) = self.discover_focus().map(|f| f.0) {
            self.discover_realiste_from_sac(rank);
        } else if self.mode == CameraMode::Trail {
            self.trail_go_realiste();
        } else {
            let (x, y) = self.centre_target().map(|p| (p[0], p[2])).unwrap_or((
                f64::from(self.camera.position.x),
                f64::from(self.camera.position.z),
            ));
            let heading = f64::from(self.camera.heading_deg);
            self.trail_start_realiste_at(x, y, heading);
        }
    }

    /// The reminder and the low-reserve pill (only with the gauges shown;
    /// low reserves first).
    fn sac_messages(&mut self) {
        let visible = self.trail_realiste_hud_visible();
        let low = self
            .trail_realiste_frame()
            .and_then(|(frac, refuel)| refuel.then_some(frac))
            .filter(|_| visible);
        // US-29: low reserves come before our water pill.
        if low.is_some()
            && ui::pill_text().is_some_and(|t| is_water_pill(&t) || is_thermal_pill(&t))
        {
            ui::hide_pill();
        }
        let Some(rt) = self.trail_realiste_mut() else {
            self.sac.low_shown = false;
            self.sac_water_pill(false);
            return;
        };
        let reminder = (rt.fuel.take_reminder() && visible).then_some(rt.fuel.since_intake_s);
        let now = now_s();
        let shown = ui::pill_text();
        match fuel_pill(reminder, low, shown.as_deref(), self.sac.low_shown) {
            FuelPill::Keep => {}
            FuelPill::Reminder(text) => {
                ui::show_pill(&text, REMINDER_S, false, now);
                self.sac.reminders_shown += 1;
                self.sac.reminder_text = Some(text);
                self.sac.low_shown = false;
            }
            FuelPill::Low(text) => {
                ui::show_pill(&text, 1.0, true, now);
                self.sac.low_shown = true;
            }
            FuelPill::HideLow => {
                ui::hide_pill();
                self.sac.low_shown = false;
            }
        }
        if low.is_none() {
            self.sac.low_shown = false;
        }
        self.sac_thermal_pill(visible);
        self.sac_water_pill(visible);
    }

    /// US-31: « Changement de couche · 25 s » and « Vous avez froid » (before
    /// the water pill: they outrank « Point d'eau » and « Flasques vides »,
    /// never low reserves, the reminder, dehydration or a refill).
    fn sac_thermal_pill(&mut self, visible: bool) {
        let active = self.trail_realiste_active();
        let Some(t) = self
            .trail_physio_mut()
            .and_then(|rt| rt.thermal.as_mut())
            .filter(|_| visible && active)
        else {
            if ui::pill_text().is_some_and(|t| is_thermal_pill(&t)) {
                ui::hide_pill();
            }
            return;
        };
        let state = PillState {
            change_left_s: t.changing().then_some(t.change_left_s),
            cold_due: t.cold_message_due(),
        };
        let (pill, consumed) = thermal_pill(&state, ui::pill_text().as_deref());
        if consumed {
            t.take_cold_message();
            self.sac.cold_shown += 1;
        }
        match pill {
            ThermalPill::Keep => {}
            ThermalPill::Show(text, seconds, alert) => {
                ui::show_pill(&text, seconds, alert, now_s())
            }
            ThermalPill::Hide => ui::hide_pill(),
        }
    }

    /// US-29: the water pill (after the food one: low reserves first).
    fn sac_water_pill(&mut self, visible: bool) {
        let (near, in_reach) = self.water_near();
        let p = Params::v1();
        let state = self
            .trail_physio_rt()
            .filter(|_| visible && self.trail_realiste_active())
            .and_then(|rt| {
                let h = rt.hydration.as_ref()?;
                let d = h.deficit();
                Some(WaterState {
                    refill_left_s: h.refilling().then_some(h.refill_left_s),
                    dehydrated: (d > p.hydratation.seuil_deshydratation).then(|| (d, h.cap(p))),
                    near: near.as_ref().filter(|_| in_reach).map(|n| n.potable),
                    empty: h.all_empty(),
                    filter: h.has_filter(),
                })
            });
        let shown = ui::pill_text();
        match water_pill(&state.unwrap_or_default(), shown.as_deref()) {
            WaterPill::Keep => {}
            WaterPill::Show(text) => {
                let alert = text.starts_with("Déshydratation");
                ui::show_pill(&text, 1.0, alert, now_s());
                self.sac.water_pill = Some(text);
            }
            WaterPill::Hide => {
                ui::hide_pill();
                self.sac.water_pill = None;
            }
        }
        if ui::pill_text().is_none_or(|t| Some(&t) != self.sac.water_pill.as_ref()) {
            self.sac.water_pill = None;
        }
    }

    fn sac_ctx(&mut self) -> Ctx {
        let now = js_sys::Date::now();
        let z = self.weather.point[2];
        if now >= self.sac.banner_at_ms || self.sac.banner.is_none() {
            self.sac.banner_at_ms = now + BANNER_EVERY_MS;
            let forecast = self
                .weather
                .cell
                .and_then(|c| self.weather.meteo.forecast(c));
            let current = self.weather.resolved.map(|r| (r.values, r.source));
            let banner = forecast_banner(MeteoParams::v1(), forecast, current, z, now);
            self.sac.banner = Some((banner, banner_altitude(z)));
            self.sac.bar = None;
        }
        // US-31: the isolation bar at the planned effort (zone 2, flat),
        // at the banner's altitude, for the layers worn at the start.
        if self.sac.bar.is_none() {
            let forecast = self
                .weather
                .cell
                .and_then(|c| self.weather.meteo.forecast(c));
            let current = self.weather.resolved.map(|r| (r.values, r.source));
            let profile = crate::profil::active_profile();
            let sac = crate::sac::current();
            self.sac.bar = Some(sac_bar(
                Params::v1(),
                MeteoParams::v1(),
                profile.as_ref(),
                &sac.vetements,
                forecast,
                current,
                z,
                now,
            ));
        }
        let (banner, alt) = self
            .sac
            .banner
            .clone()
            .unwrap_or_else(|| (Ctx::default().banner, 0.0));
        let run = self.trail_realiste_ref().map(|rt| RunSnap {
            stock: rt.fuel.stock.clone(),
            paused: rt.paused,
            pending_g: rt.fuel.pending_g(),
            waiting_g: rt.fuel.waiting_g(),
            rate_g_h: rt.fuel.rate_g_h,
            cap_g_h: rt.fuel.cap_g_h,
            eaten_g: rt.fuel.eaten_g,
            absorbed_g: rt.fuel.absorbed_g,
            since_intake_s: rt.fuel.since_intake_s,
            portions: rt.fuel.portions,
            reminder_enabled: rt.fuel.reminder_enabled,
        });
        let start = if run.is_some() {
            Start::Running
        } else if let Some((_, name)) = self.discover_focus() {
            Start::Route(name)
        } else if self.mode == CameraMode::Trail {
            Start::Trail
        } else {
            Start::View
        };
        let route_s = self.sac.route_s.filter(|_| run.is_some());
        // US-29: the run's water, the nearest point, the sweat line.
        let (near, can_refill) = self.water_near();
        let near_index = self
            .water
            .nearest
            .map(|(i, _)| i)
            .filter(|_| near.is_some());
        let water = self.trail_realiste_ref().and_then(|rt| {
            let h = rt.hydration.as_ref()?;
            let hp = &rt.engine.params.hydratation;
            Some(WaterSnap {
                stock: h.stock.clone(),
                paused: rt.paused,
                refill_left_s: h.refill_left_s,
                units_to_fill: h.units_to_fill(),
                water_left_l: h.water_left_l(),
                drunk_l: h.drunk_l,
                lost_l: h.lost_l,
                deficit: h.deficit(),
                max_deficit: h.max_deficit,
                replacement: h.replacement(),
                fluid_factor: h.fluid_factor(hp),
                cap: h.cap(rt.engine.params),
                factors: h.factors,
                carried_kg: rt.mods_now().carried_kg,
                refills: h.refills,
                near: near.clone(),
                near_index,
                can_refill,
            })
        });
        // US-31: the run's layers and thermal state.
        let clothing = self.trail_realiste_ref().and_then(|rt| {
            let t = rt.thermal.as_ref()?;
            let v = &rt.engine.params.vetements;
            Some(ClothingSnap {
                layers: t.layers.clone(),
                paused: rt.paused,
                change_left_s: t.change_left_s,
                refilling: rt.refilling(),
                state: t.state(),
                active: t.active(),
                g_v: t.g_v(v),
                last: t.last,
                changes: t.changes,
                froid_s: t.froid_s,
                confort_s: t.confort_s,
                chaud_s: t.chaud_s,
            })
        });
        let p = Params::v1();
        let profile = crate::profil::active_profile();
        let zones = Zones::new(p, profile.as_ref().and_then(|x| x.threshold_fcr(p)));
        let sweat = SweatProfile::of(p, profile.as_ref(), &zones);
        let apparent = self.weather.at(z).map(|c| c.apparent_c);
        let line = sweat_line(&p.hydratation, &sweat, apparent);
        let route_water = if run.is_some() {
            self.sac.route_water
        } else {
            self.discover_focus_water()
        };
        let band = self.sac_band();
        // US-36: the refuges of the route (counted apart in the Eau
        // column), the departure from a refuge, the Sac's targets.
        let route_refuges = if run.is_some() {
            self.sac.route_refuges.clone().or_else(|| {
                let r = self.trail_run()?;
                let route = r.route.as_ref()?;
                let start = if r.started() {
                    r.setup.start_unix_s
                } else {
                    self.refuge_start_override()
                        .unwrap_or(self.scene_unix_ms() / 1_000.0)
                };
                Some(pyren3d_terrain::ravitaillement::proximite::route_refuges(
                    &route.refuges,
                    &self.ravit.sites,
                    start,
                    self.sac.route_s.unwrap_or(0.0),
                    route.total_m(),
                ))
            })
        } else {
            self.discover_focus_refuges()
        };
        let refuge_depart = self.sac_refuge_depart(route_refuges.as_ref());
        Ctx {
            banner,
            banner_altitude_m: alt,
            reference: self.weather_reference_key(),
            run,
            route_s,
            start,
            reminders_shown: self.sac.reminders_shown,
            reminder_text: self.sac.reminder_text.clone(),
            water,
            sweat_line: line,
            route_water,
            water_pill: self.sac.water_pill.clone(),
            clothing,
            bar: self.sac.bar.clone().unwrap_or(BarView::Loading),
            cold_shown: self.sac.cold_shown,
            gear: self
                .trail_run()
                .filter(|r| r.started() && self.trail_realiste_ref().is_some())
                .and_then(|r| r.rt.gear.clone()),
            gear_route: self.gear_route_hint(),
            meteo_band: band.as_ref().map(|b| b.0.clone()),
            meteo_band_info: band.map(|b| b.1).unwrap_or_default(),
            refuge_targets: self.refuge_targets(),
            route_refuges,
            refuge_depart,
            // US-38: « Prête »: no run, or the run not started yet.
            ready: self
                .trail_run()
                .is_none_or(|r| r.phase == pyren3d_terrain::sortie::sim::Phase::Ready),
        }
    }

    /// US-36 « Départ : refuge gardé · eau disponible »: the Réaliste at
    /// « Prête » within 30 m of a guarded refuge or gîte, else the route
    /// starting at one.
    fn sac_refuge_depart(
        &self,
        route: Option<&pyren3d_terrain::ravitaillement::proximite::RouteRefuges>,
    ) -> Option<String> {
        use pyren3d_terrain::ravitaillement::ui::depart_line;
        let ready = self
            .trail_run()
            .is_some_and(|r| r.phase == pyren3d_terrain::sortie::sim::Phase::Ready);
        if ready && self.trail_realiste_active() {
            let feet = self.trail_feet();
            let p = &Params::v1().refuges;
            let now = self
                .refuge_start_override()
                .unwrap_or(self.scene_unix_ms() / 1_000.0);
            if let Some(s) = self
                .ravit
                .sites
                .iter()
                .find(|s| s.guarded() && s.dist([feet[0], feet[2]]) <= p.rayon_m)
            {
                return depart_line(s, &s.etat(now));
            }
        }
        let (name, etat) = route?.depart.clone()?;
        let site = self.ravit.sites.iter().find(|s| s.name == name)?;
        depart_line(site, &etat)
    }

    /// The Réaliste is running (its engine exists).
    fn trail_realiste_ref(&self) -> Option<&pyren3d_terrain::physio::session::Realiste> {
        (self.mode == CameraMode::Trail && self.trail.sub == SubMode::Realistic)
            .then(|| self.trail_physio_rt())
            .flatten()
    }
}
