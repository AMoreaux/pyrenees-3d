//! The arrival time (§ 1.5, D37-11).
//!
//! * « ≈ »: the sum of the router's weights — the US-25 engine's speed of
//!   each 25 m piece at the current zone from a rested state, moving time
//!   only ([`piece_speed`], the same law as the US-27 estimates).
//! * Simulated: the run itself, cloned from its current state (glycogen,
//!   water, Souffle, layers, gear on, simulated time, frozen weather), made
//!   to follow the destination's route profile with the very same 1 s step
//!   as the autoplay and the ghost (D32-15), « Automatique » management,
//!   each alert given the default of Space (continue without the action).
//!   It includes the drift, the automatic stops (refills, layers, gear,
//!   refuges) and the hourly weather of the US-35. The multiplier has no
//!   effect. Time-sliced like the ghost ([`EtaRun::run`]).

use crate::physio::model::{Conditions, Engine, Modifiers};
use crate::physio::session::effort_for_zone;
use crate::sortie::route::RouteProfile;
use crate::sortie::sim::{Gestion, Motion, Phase, SimWeather, Sortie};

/// The router's piece speed `(slope, altitude, m_tech) → m/s` at `zone`
/// for a rested runner carrying what `mods` says.
pub fn piece_speed(engine: &Engine, zone: u8, mods: &Modifiers) -> impl Fn(f64, f64, f64) -> f64 {
    let engine = *engine;
    let effort = effort_for_zone(&engine, zone, 0.0, mods);
    let state = engine.start();
    let mods = *mods;
    move |slope, altitude_m, m_tech| {
        engine
            .instant(
                &state,
                effort,
                Conditions {
                    slope,
                    altitude_m,
                    m_tech,
                    moving: true,
                },
                &mods,
            )
            .speed_mps
    }
}

/// The instant simulation of a destination from the run's current state.
#[derive(Clone, Debug)]
pub struct EtaRun {
    pub sortie: Sortie,
    /// The run's simulated second when it was cloned.
    pub from_s: u32,
    pub done: bool,
    /// Why the simulation ended without arriving (set when it ends).
    pub stop: Option<EtaStop>,
}

/// Why a simulation ended short of the destination.
#[derive(Clone, Debug, PartialEq)]
pub struct EtaStop {
    /// The alert of the step that stopped it, else the run's last alert.
    pub alert: Option<crate::sortie::sim::Alert>,
    /// The ghost's longest run was reached (`fantome.duree_max_s`).
    pub too_long: bool,
    /// The run left « En cours » (phase key).
    pub phase: &'static str,
    pub clock_s: u32,
    pub cursor_m: f64,
    pub total_m: f64,
    /// Simulated seconds from the clone to the stop.
    pub after_s: u32,
    /// Scene time of the stop, Unix s.
    pub at_unix_s: f64,
    /// The French cause, from the ghost's alert texts (no time prefix).
    pub cause: String,
}

impl EtaStop {
    /// « La simulation s’arrête : Bloqué · crampons … · s’arrête à 2,8 km,
    /// à 11:22 » (Europe/Paris scene time of the stop).
    pub fn text(&self) -> String {
        let c = crate::fantome::tz::paris_civil(self.at_unix_s.round() as i64);
        format!(
            "La simulation s’arrête : {}, à {}:{:02}",
            self.cause, c.h, c.mi
        )
    }
}

/// The cause of a stop in French: the ghost's label of `alert` without
/// its « 0:52 · » prefix, else the longest run, else the phase.
fn stop_cause(s: &Sortie, alert: Option<crate::sortie::sim::Alert>, too_long: bool) -> String {
    use crate::sortie::text::{alert_label, duration, hm};
    if too_long {
        let max = crate::physio::params::Params::v1().fantome.duree_max_s;
        return format!("durée maximale du fantôme atteinte ({})", duration(max));
    }
    match alert {
        Some(a) => {
            let label = alert_label(a.kind, a.t_s, s);
            let prefix = format!("{} · ", hm(a.t_s));
            label
                .strip_prefix(&prefix)
                .map_or(label.clone(), str::to_string)
        }
        None => "arrêt du fantôme".to_string(),
    }
}

impl EtaRun {
    /// `run` cloned at its current state, following `profile` from its
    /// start (`None`: the run's own route from its cursor — the guidance's
    /// recomputation); `pos` the runner `(x, y, h)`, `scene_unix_s` the
    /// scene time and `weather` / `sunset` the values a run in « Prête »
    /// would freeze at its start.
    pub fn new(
        run: &Sortie,
        profile: Option<RouteProfile>,
        pos: [f64; 3],
        scene_unix_s: f64,
        weather: Option<SimWeather>,
        sunset_unix_s: Option<f64>,
    ) -> Self {
        let mut s = run.clone();
        s.setup.ghost = true;
        s.setup.gestion = Gestion::Auto;
        s.pending = None;
        if let Some(p) = profile {
            s.follow_route(Some(p));
        }
        let empty = s.route.as_ref().is_none_or(|r| r.pts.is_empty());
        let mut done = empty;
        match s.phase {
            Phase::Ready => {
                s.setup.start_unix_s = scene_unix_s;
                s.setup.sunset_unix_s = sunset_unix_s;
                if let Some(w) = weather.clone() {
                    s.freeze_weather(w);
                }
                s.start(true, pos);
                if let Some(w) = weather {
                    s.freeze_weather(w);
                }
            }
            Phase::Paused => {
                s.phase = Phase::Running;
                s.rt.paused = false;
                s.auto = true;
            }
            Phase::Running => s.auto = true,
            Phase::Ended => done = true,
        }
        let from_s = s.clock_s;
        Self {
            sortie: s,
            from_s,
            done,
            stop: None,
        }
    }

    /// Plays at most `max_steps` steps; `true` once finished.
    pub fn run(&mut self, max_steps: u32) -> bool {
        for _ in 0..max_steps {
            if self.done {
                break;
            }
            let out = self.sortie.step(Motion::Route);
            if out.arrived || out.stopped || self.sortie.phase != Phase::Running {
                self.done = true;
                if !(out.arrived && !self.sortie.partial) {
                    let s = &self.sortie;
                    let alert = out.alert.or_else(|| s.alerts.last().copied());
                    let too_long = s.setup.ghost
                        && f64::from(s.clock_s)
                            >= crate::physio::params::Params::v1().fantome.duree_max_s;
                    let stop_s = alert.filter(|_| !too_long).map_or(s.clock_s, |a| a.t_s);
                    self.stop = Some(EtaStop {
                        alert,
                        too_long,
                        phase: s.phase.key(),
                        clock_s: s.clock_s,
                        cursor_m: s.cursor_d,
                        total_m: s.route.as_ref().map_or(0.0, |r| r.total_m()),
                        after_s: stop_s.saturating_sub(self.from_s),
                        at_unix_s: s.setup.start_unix_s + f64::from(stop_s),
                        cause: stop_cause(s, alert, too_long),
                    });
                }
            }
        }
        self.done
    }

    pub fn run_all(&mut self) {
        while !self.run(10_000) {}
    }

    /// Simulated seconds from now to the arrival (`None`: not reached —
    /// a stop of the ghost, or not finished yet).
    pub fn total_s(&self) -> Option<u32> {
        (self.done && self.sortie.arrived && !self.sortie.partial)
            .then(|| self.sortie.clock_s - self.from_s)
    }

    /// Moving seconds of the simulated part.
    pub fn moving_s(&self) -> u32 {
        let from = self.from_s as usize;
        self.sortie
            .samples
            .iter()
            .skip(from)
            .filter(|q| q.moving)
            .count() as u32
    }
}
