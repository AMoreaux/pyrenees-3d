//! « Sac et alimentation » (US-28) in the frame loop: the Sac panel's
//! context (forecast banner at the reference altitude, the run's stock and
//! gut pool, where « Partir en Réaliste » starts), its actions (« Manger »,
//! « Partir en Réaliste »), the Sac's changes reaching the run, and the
//! Réaliste messages (45 min reminder, « Réserves basses (25 %) · Sac : O »).
//!
//! Child module of `app`. The logic is `pyren3d_terrain::physio::{sac,
//! sac_ui}`; the page side is `crate::sac`. Nothing here is broadcast (US-24).

use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::sac_ui::{banner_altitude, forecast_banner, fuel_pill, FuelPill};
use pyren3d_terrain::trail_mode::keys::SubMode;
use pyren3d_terrain::weather::MeteoParams;
use pyren3d_terrain::CameraMode;

use super::App;
use crate::sac::{Ctx, RunSnap, SacAction, Start};
use crate::trail_mode as ui;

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
}

/// The pill's clock (`trail_mode::tick_pill` compares with
/// `performance.now()`, not the wall clock).
fn now_s() -> f64 {
    super::now_ms() / 1_000.0
}

impl App {
    /// Once per frame, after the weather and the Trail.
    pub(super) fn sac_frame(&mut self) {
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
        if let Err(e) = rt.fuel.eat(a, i) {
            ui::show_pill(e, 3.0, false, now_s());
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
        let Some(rt) = self.trail_realiste_mut() else {
            self.sac.low_shown = false;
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
        Ctx {
            banner,
            banner_altitude_m: alt,
            reference: self.weather_reference_key(),
            run,
            route_s,
            start,
            reminders_shown: self.sac.reminders_shown,
            reminder_text: self.sac.reminder_text.clone(),
        }
    }

    /// The Réaliste is running (its engine exists).
    fn trail_realiste_ref(&self) -> Option<&pyren3d_terrain::physio::session::Realiste> {
        (self.mode == CameraMode::Trail && self.trail.sub == SubMode::Realistic)
            .then(|| self.trail_physio_rt())
            .flatten()
    }
}
