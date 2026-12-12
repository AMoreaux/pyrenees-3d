//! The run (« sortie ») and its single 1 s step, shared by the manual
//! Réaliste, the autoplay at every multiplier and the ghost (D32-3, D32-15):
//! [`Sortie::step`] is the only place where the physiology, the automatic
//! policies and the alerts advance. The multiplier only changes how many
//! steps a frame plays ([`super::clock::Accumulator`]), so ×1 and ×50 give
//! the same states, samples and events by construction.
//!
//! **Lifecycle (D32-1).** Prête → En cours (manuel / autoplay ×m) → En
//! pause → Terminée. Nothing is recorded before the start; a pause freezes
//! the clock and the physiology (the US-26 rule, `Realiste::paused`).
//!
//! **Recording.** One [`Sample`] at the end of each step; the events
//! (intake, refill, layer, alert, decision, pause, multiplier) are stamped
//! with the step count. Everything stays in memory during the run.
//!
//! **Policies (autoplay, D32-7).** « Automatique » (PO 32.1): the Sac's
//! plan only (g/h, articles in the Sac's order), a drink every 15 min of at
//! most the sweat loss since the last one, a full refill at a potable point
//! within 15 m of the route (20 s per container), a layer after 5 min in the
//! same thermal state (30 s). « Me demander »: no automatic action, each
//! opportunity becomes an alert. Alerts are evaluated inside the step, never
//! grouped, always pause the autoplay; the ghost gives each the default
//! resolution of Space (continue without the proposed action) and lists it.
//! Nothing here reads a clock or a random number.
//!
//! **US-34 « Matériel ».** With the run's gear ([`Realiste::gear`], always
//! set by the app and the ghost), each step evaluates the impact matrix at
//! the runner (class and θ of the profile, or of [`Sortie::manual_ground`]
//! by hand; frozen state from the weather of this second): the malus joins
//! `m_tech`, the caps and the walking gait reach the engine. Along a route
//! the metres this second would enter are checked one by one: a step into
//! a point whose gear is missing stops at the last practicable metre;
//! « Automatique » then puts the gear on there (chausser, sortir le
//! piolet) if the Sac holds it, else (or « Me demander ») it is a pause on
//! alert, and the ghost stops (« Partiel »). The policy also takes the
//! bâtons out at the start, stows the piolet and takes the crampons off
//! after 150 m without need if nothing is required in the next 300 m, and
//! a freeze under the feet without crampons is an alert (précarious
//! progression). Everything is decided inside the step from the frozen
//! profile and weather: ×1, ×50 and the ghost do the same gestures at the
//! same simulated seconds.
//!
//! **US-35 « Météo évolutive ».** With [`SimWeather::Series`] (the hourly
//! series frozen at the start, decision 35.1 A) each step interpolates the
//! weather at the runner at its simulated second (`super::meteo`), advances
//! the soil humidity H and the fresh-snow window, and feeds every existing
//! consumer with it: the progressive grip `+0,05 × H` (or snow), the
//! « ressenti », the IREQ and the wetting of US-31, the sweat of US-29, the
//! frozen state of US-34 (précarious, then crampons). It records the
//! « Météo rencontrée » aggregates and events and raises « Orage annoncé »
//! (live forecast only). Same step, same series: ×1, ×50 and the ghost
//! read the same values.

use super::meteo::{source_of, MeteoEvent, RunMeteo, WxAt};
use super::route::{Partial, RouteProfile};
use crate::physio::hydratation::Hydration;
use crate::physio::materiel::{
    evaluate, gestures_for, step_allowed, Class, Equip, GearRun, Gesture, Ground, Impact, Label,
    MaterielSac, Missing, Need,
};
use crate::physio::model::{Conditions as AtConditions, Modifiers, Surface};
use crate::physio::params::{Params, Sortie as SParams};
use crate::physio::session::{Frame, Realiste, StepInput};
use crate::physio::thermique::{ThermalState, ThermalWeather};
use crate::trails::Difficulty;
use crate::weather::openmeteo::{CellValues, HourForecast};
use crate::weather::series::WeatherSeries;
use crate::weather::{
    conditions_at, conditions_evolving, m_tech_with_grip, m_tech_with_wetness, physio_modifiers,
    Conditions, MeteoParams, Source,
};
pub use refuges::{RefugeNear, RefugeRun};
use std::sync::Arc;

mod refuges;

/// Lifecycle state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Timers at 0, nothing recorded.
    Ready,
    Running,
    Paused,
    Ended,
}

impl Phase {
    pub fn key(self) -> &'static str {
        match self {
            Phase::Ready => "prete",
            Phase::Running => "en-cours",
            Phase::Paused => "pause",
            Phase::Ended => "terminee",
        }
    }
}

/// « Gestion en autoplay ».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gestion {
    /// « Automatique, pause sur alerte » (default, PO 32.1).
    #[default]
    Auto,
    /// « Me demander ».
    Ask,
}

impl Gestion {
    pub fn key(self) -> &'static str {
        match self {
            Gestion::Auto => "auto",
            Gestion::Ask => "demander",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Gestion::Auto),
            "demander" => Some(Gestion::Ask),
            _ => None,
        }
    }
}

/// An alert of the autoplay (pause) or of the ghost (listed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlertKind {
    /// « Souffle vidé deux fois en 10 min » (baisser d'une zone ?).
    SouffleTwice,
    /// No plan: the US-28 45 min reminder.
    NoPlan,
    SacEmpty,
    /// Glycogen at 25 % of G₀ (minimum share reached, when it came).
    LowReserves,
    FlasksEmpty,
    /// Fluid balance beyond −2 % of the body mass.
    Dehydrated,
    /// A source without a potability tag within 15 m (« Remplir ? »).
    NonPotable {
        water: usize,
    },
    /// Froid for 5 min with no packed layer.
    ColdNoLayer,
    /// Smoothed slope above 50° (degrees).
    SlopeOutOfModel {
        deg: u32,
    },
    /// The profile stops: off the DEM, or a gap beyond 500 m.
    OffDem,
    /// The light is frozen 1 h before sunset.
    Sunset,
    /// « Me demander »: eat the next portion?
    AskEat {
        item: usize,
    },
    AskDrink,
    AskRefill {
        water: usize,
    },
    AskLayer {
        index: usize,
        worn: bool,
    },
    /// The followed track was hidden (viewer).
    TrackHidden,
    /// US-34: the next metre asks for gear that is not on. `in_sac`: every
    /// missing item is in the Sac (« Me demander »: the alert proposes the
    /// gesture); else « Reprendre la main » or « Terminer la sortie ».
    /// `at_m`: distance travelled at the last practicable metre.
    GearMissing {
        missing: Missing,
        class: Class,
        label: Label,
        deg: u32,
        at_m: u32,
        in_sac: bool,
    },
    /// US-34: the ground freezes under the feet without crampons on
    /// (« Le sol gèle · chausser les crampons ? »); `in_sac`: crampons in
    /// the Sac.
    GroundFreezes {
        in_sac: bool,
    },
    /// US-35: « Orage annoncé dans 30 min » (live forecast, WMO 95, 96,
    /// 99 on the current cell within 30 simulated minutes).
    Storm {
        in_min: u32,
    },
    /// US-36: a refuge « Ouverture non vérifiée » of the route (passage
    /// `at` of the profile) with water to fill or purchases planned
    /// (« Refuge : ouverture non vérifiée · se ravitailler ? »).
    RefugeUnverified {
        at: usize,
    },
    /// US-36: a closed refuge where the Sac planned purchases.
    RefugeClosed {
        at: usize,
    },
    /// US-36, « Me demander »: an open refuge (« Remplir et se
    /// ravitailler ? »).
    AskRefuge {
        at: usize,
    },
}

impl AlertKind {
    pub fn key(self) -> &'static str {
        match self {
            AlertKind::SouffleTwice => "souffle",
            AlertKind::NoPlan => "sans-plan",
            AlertKind::SacEmpty => "sac-vide",
            AlertKind::LowReserves => "reserves-basses",
            AlertKind::FlasksEmpty => "flasques-vides",
            AlertKind::Dehydrated => "deshydratation",
            AlertKind::NonPotable { .. } => "source-non-garantie",
            AlertKind::ColdNoLayer => "froid-sans-couche",
            AlertKind::SlopeOutOfModel { .. } => "hors-modele",
            AlertKind::OffDem => "hors-mnt",
            AlertKind::Sunset => "coucher",
            AlertKind::AskEat { .. } => "manger",
            AlertKind::AskDrink => "boire",
            AlertKind::AskRefill { .. } => "remplir",
            AlertKind::AskLayer { .. } => "couche",
            AlertKind::TrackHidden => "trace-masquee",
            AlertKind::GearMissing { .. } => "materiel-requis",
            AlertKind::GroundFreezes { .. } => "sol-gele",
            AlertKind::Storm { .. } => "orage",
            AlertKind::RefugeUnverified { .. } => "alerte-refuge-non-verifie",
            AlertKind::RefugeClosed { .. } => "alerte-refuge-ferme",
            AlertKind::AskRefuge { .. } => "alerte-refuge",
        }
    }
}

/// An alert at simulated second `t_s`, at distance `d_m` along the route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alert {
    pub t_s: u32,
    pub d_m: f64,
    pub kind: AlertKind,
}

/// What happened, stamped with the simulated second.
#[derive(Clone, Debug, PartialEq)]
pub enum EventKind {
    Eat {
        item: usize,
        name: String,
        g: f64,
        auto: bool,
    },
    Drink {
        l: f64,
        auto: bool,
    },
    Refill {
        water: Option<usize>,
        stand_s: f64,
        auto: bool,
        /// US-38 « Remplir et filtrer » (a source without a potability
        /// tag, a filter in the Sac, decision 38.1 A).
        filtered: bool,
    },
    Layer {
        index: usize,
        name: String,
        worn: bool,
        auto: bool,
    },
    Alert(AlertKind),
    /// The player's answer to the pending alert: the proposed action
    /// applied or not (Space).
    Decision {
        applied: bool,
    },
    LowReserves,
    Dehydrated,
    Cold,
    SouffleEmptied,
    Arrival,
    /// US-34: a gesture of the gear (its start; it stands `duration_s`).
    Gesture {
        gesture: Gesture,
        duration_s: f64,
        auto: bool,
    },
    /// US-34: a step refused for missing gear.
    Blocked(GearBlock),
    /// US-34: the ground froze under the feet without crampons.
    Freeze,
    /// US-35: rain or snow starts or stops, the frozen state appears, the
    /// horizon of the series is passed.
    Meteo(MeteoEvent),
    /// US-36 « Refuge · eau »: `units` containers filled at a refuge
    /// (stamped at the start of the stop).
    RefugeWater {
        refuge: String,
        units: u32,
        stand_s: f64,
        auto: bool,
    },
    /// US-36 « Refuge · ravitaillement »: the « au refuge » articles taken
    /// (`g` of carbohydrates, `carried_g` carried away), the 8 min.
    RefugeSupply {
        refuge: String,
        g: f64,
        carried_g: f64,
        articles: u32,
        stand_s: f64,
        auto: bool,
    },
    /// US-36 « Refuge fermé » (season or hours), with its pill.
    RefugeClosed {
        refuge: String,
        pill: String,
    },
    /// US-36 « Ouverture non vérifiée ».
    RefugeUnverified {
        refuge: String,
    },
    // Game events (not part of the simulation: they depend on how the run
    // was played, not on its states).
    Start {
        autoplay: bool,
    },
    Pause,
    Resume,
    Autoplay {
        multiplier: f64,
    },
    TakeBack,
    Multiplier {
        from: f64,
        to: f64,
    },
    Fallback {
        from: f64,
        to: f64,
    },
}

impl EventKind {
    /// Simulation events are identical at ×1 and ×50; game events record
    /// how it was played.
    pub fn is_simulation(&self) -> bool {
        !matches!(
            self,
            EventKind::Start { .. }
                | EventKind::Decision { .. }
                | EventKind::Pause
                | EventKind::Resume
                | EventKind::Autoplay { .. }
                | EventKind::TakeBack
                | EventKind::Multiplier { .. }
                | EventKind::Fallback { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub t_s: u32,
    pub kind: EventKind,
}

/// US-34: a refused step (the persistent pill, the bilan, the ghost).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GearBlock {
    /// Simulated second and distance travelled at the last practicable
    /// metre, its position and height.
    pub t_s: u32,
    pub d_m: f64,
    pub x: f64,
    pub y: f64,
    pub h: f64,
    pub missing: Missing,
    pub class: Class,
    pub label: Label,
    pub theta_deg: f64,
    /// Every missing item is in the Sac (a gesture is possible).
    pub in_sac: bool,
}

impl GearBlock {
    /// « crampons requis (glacier 14°) ».
    pub fn cause(&self) -> String {
        format!(
            "{} ({} {:.0}°)",
            self.missing.lower(),
            crate::physio::materiel::class_name(self.class, self.label),
            self.theta_deg
        )
    }

    pub fn alert(&self) -> AlertKind {
        AlertKind::GearMissing {
            missing: self.missing,
            class: self.class,
            label: self.label,
            deg: self.theta_deg.round().max(0.0) as u32,
            at_m: self.d_m.round().max(0.0) as u32,
            in_sac: self.in_sac,
        }
    }
}

/// One simulated second, at the end of its step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub x: f64,
    pub y: f64,
    /// DEM height, m.
    pub h: f64,
    /// Distance since the start, m.
    pub d: f64,
    pub hr: f64,
    /// 0 under Z1, 1 … 5.
    pub zone: u8,
    pub glycogen_frac: f64,
    pub speed_mps: f64,
    /// tan of the slope the step ran on (smoothed over 25 m on a route).
    pub slope: f64,
    pub moving: bool,
    /// Played by the autoplay (else by hand).
    pub auto: bool,
}

/// The weather the run reads, fixed at the start (US-30 forecast fetched
/// once, or a scenario): no call during the run.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum SimWeather {
    #[default]
    None,
    /// A scenario (or the values at the start): constant.
    Fixed { values: CellValues, source: Source },
    /// « Du jour »: the current values, replaced hour by hour by the cached
    /// forecast (time, precipitation, cloud, wind).
    Forecast {
        now: CellValues,
        source: Source,
        hours: Vec<HourForecast>,
    },
    /// US-35: the hourly series (forecast of the day or a scenario),
    /// interpolated at each step with the soil humidity H.
    Series(Arc<WeatherSeries>),
}

impl SimWeather {
    /// The cell values at Unix second `t`.
    pub fn values_at(&self, t: f64) -> Option<(CellValues, Source)> {
        match self {
            SimWeather::None => None,
            SimWeather::Series(ws) => Some((
                ws.sample(&MeteoParams::v1().evolution, t, None).values(),
                source_of(ws.origin),
            )),
            SimWeather::Fixed { values, source } => Some((*values, *source)),
            SimWeather::Forecast { now, source, hours } => {
                let hour = hours
                    .iter()
                    .find(|h| t > (h.time_s - 3_600) as f64 && t <= h.time_s as f64);
                let mut v = *now;
                if let Some(h) = hour.filter(|_| t > now.time_s as f64 + 3_600.0) {
                    v.time_s = h.time_s;
                    v.t_c = h.t_c;
                    v.precip_mm_h = h.precip_mm;
                    v.snowfall_cm_h = h.snowfall_cm;
                    v.rain_mm_h = if h.snowfall_cm > 0.0 {
                        0.0
                    } else {
                        h.precip_mm
                    };
                    v.code = h.code;
                    v.cloud_pct = h.cloud_pct;
                    v.wind_kmh = h.wind_kmh;
                    v.wind_dir_deg = h.wind_dir_deg;
                }
                Some((v, *source))
            }
        }
    }

    pub fn at(&self, t: f64, z: f64) -> Option<Conditions> {
        self.values_at(t)
            .map(|(v, s)| conditions_at(MeteoParams::v1(), &v, s, z))
    }

    /// A value is shown somewhere (the Open-Meteo credit).
    pub fn shown(&self) -> bool {
        !matches!(self, SimWeather::None)
    }

    /// US-35: a shared handle on the frozen series.
    pub fn series_arc(&self) -> Option<Arc<WeatherSeries>> {
        match self {
            SimWeather::Series(ws) => Some(Arc::clone(ws)),
            _ => None,
        }
    }

    /// US-35: the frozen series, if any.
    pub fn series(&self) -> Option<&WeatherSeries> {
        match self {
            SimWeather::Series(ws) => Some(ws),
            _ => None,
        }
    }
}

/// Where the runner is when the step is driven by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ManualInput {
    /// Position after the movement `(x, y, ground height)`.
    pub pos: [f64; 3],
    /// Horizontal metres since the last step.
    pub moved_m: f64,
    /// tan of the slope under the runner.
    pub slope: f64,
    pub difficulty: Option<Difficulty>,
    pub surface: Surface,
    /// Maj held for most of the second.
    pub boost: bool,
}

/// What drives the step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// The autoplay (and the ghost): along the route profile.
    Route,
    /// The player's keys.
    Manual(ManualInput),
}

/// What one step did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepOut {
    pub frame: Option<Frame>,
    /// The alert that paused the run (autoplay) — or was listed (ghost).
    pub alert: Option<Alert>,
    /// Automatic actions (3 s pills).
    pub actions: Vec<EventKind>,
    pub arrived: bool,
    /// The ghost stops here (« Partiel »).
    pub stopped: bool,
    /// US-34: the ground froze under the feet this step (the pill
    /// « Chausser (2 min) » by hand).
    pub freeze: bool,
    /// US-35: « Orage annoncé » this step (minutes before it): the pill by
    /// hand, a pause in the autoplay.
    pub storm: Option<u32>,
    /// US-35: the run went past the last hour of its series this step.
    pub beyond: Option<i64>,
    /// US-37: the locked Relance notch ended this step (Souffle emptied):
    /// « Souffle vide · retour en Z3 ».
    pub relance_ended: bool,
}

/// Fixed inputs of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    /// Scene time at the start, Unix s (US-18), and the sunset of that day.
    pub start_unix_s: f64,
    pub sunset_unix_s: Option<f64>,
    pub weather: SimWeather,
    /// The Sac's intake plan, g/h (`None`: no plan).
    pub plan_g_h: Option<f64>,
    pub gestion: Gestion,
    /// Target zone, frozen at the launch.
    pub zone: u8,
    /// The ghost: alerts listed, never paused.
    pub ghost: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            start_unix_s: 0.0,
            sunset_unix_s: None,
            weather: SimWeather::None,
            plan_g_h: None,
            gestion: Gestion::Auto,
            zone: 2,
            ghost: false,
        }
    }
}

/// Watches of the policies and alerts.
#[derive(Clone, Debug, Default, PartialEq)]
struct Watch {
    drink_mark_l: f64,
    layer_last_s: Option<u32>,
    souffle_was_empty: bool,
    souffle_empties: Vec<u32>,
    souffle_alerted_at: Option<u32>,
    low: bool,
    dehydrated: bool,
    flasks_empty: bool,
    cold: bool,
    cold_alerted: bool,
    sac_empty: bool,
    sunset: bool,
    /// Water points of the route already passed.
    water_done: usize,
    steep: bool,
    /// « Me demander »: the next eat / drink / layer opportunity is not
    /// asked again before this second.
    ask_eat_after: u32,
    ask_layer_after: u32,
    /// US-34: precarious at the previous step (freeze detection).
    precarious_was: Option<bool>,
    /// Last distance where the crampons / the piolet were of use.
    crampons_use_d: f64,
    piolet_use_d: f64,
    batons_done: bool,
    /// US-37: a drink by hand restarts the 15 min of the policy: the
    /// policy drinks when `(clock − offset)` is a multiple of 15 min.
    drink_offset_s: u32,
}

/// The run.
#[derive(Clone, Debug)]
pub struct Sortie {
    pub rt: Realiste,
    pub setup: Setup,
    pub phase: Phase,
    /// Autoplay, or the mode to resume after a pause.
    pub auto: bool,
    pub route: Option<RouteProfile>,
    /// Distance reached along the route, m.
    pub cursor_d: f64,
    /// Simulated seconds since the start.
    pub clock_s: u32,
    /// Position before the first step (the ghost's first point).
    pub origin: Option<Sample>,
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
    /// The alert the pause waits on.
    pub pending: Option<Alert>,
    /// All alerts raised (the ghost lists them).
    pub alerts: Vec<Alert>,
    pub arrived: bool,
    pub partial: bool,
    /// Autoplay multiplier index (game state: never read by the step's
    /// physiology).
    pub mult_index: usize,
    /// Simulated seconds by hand (`[0]`) and per autoplay multiplier
    /// (`[1 + index]`).
    pub mode_s: [u32; 7],
    /// Real time played (pauses excluded), s.
    pub real_played_s: f64,
    /// US-34, by hand: the class and θ under the runner (the viewer's
    /// 2 m cache), read by the next step.
    pub manual_ground: Option<Ground>,
    /// US-34: the matrix at the runner during the last step.
    pub gear_impact: Option<Impact>,
    /// US-34: the refusal in force (the persistent pill), and all of them.
    pub gear_block: Option<GearBlock>,
    pub blocks: Vec<GearBlock>,
    /// US-34: the ghost stopped on this refusal.
    pub gear_stop: Option<GearBlock>,
    /// US-34: each freeze alert `(t s, précarious seconds after it)`.
    pub freezes: Vec<(u32, u32)>,
    /// US-35: the weather of the run (H, fresh snow, aggregates).
    pub meteo: RunMeteo,
    /// US-35 (35.1 A): the weather was frozen for this run (by hand, at
    /// its first frame; in the autoplay, at its start): never replaced.
    pub weather_frozen: bool,
    /// US-36: the refuges of the area, the Sac's « au refuge » articles,
    /// the proximity and the passages played.
    pub refuges: RefugeRun,
    /// US-37: the Relance notch of the effort slider, locked until the
    /// Souffle is empty (by hand and, as the player's explicit choice, in
    /// the autoplay; the policies never set it).
    pub relance: bool,
    watch: Watch,
    params: &'static Params,
}

fn sp(p: &Params) -> &SParams {
    &p.sortie
}

impl Sortie {
    /// A run in « Prête » for `rt` (its Sac, water and layers loaded).
    pub fn new(rt: Realiste, route: Option<RouteProfile>, setup: Setup) -> Self {
        let params = rt.engine.params;
        let mut rt = rt;
        rt.control.set(setup.zone);
        rt.paused = false;
        Self {
            rt,
            setup,
            phase: Phase::Ready,
            auto: false,
            route,
            cursor_d: 0.0,
            clock_s: 0,
            origin: None,
            samples: Vec::new(),
            events: Vec::new(),
            pending: None,
            alerts: Vec::new(),
            arrived: false,
            partial: false,
            mult_index: 0,
            mode_s: [0; 7],
            real_played_s: 0.0,
            manual_ground: None,
            gear_impact: None,
            gear_block: None,
            blocks: Vec::new(),
            gear_stop: None,
            freezes: Vec::new(),
            meteo: RunMeteo::default(),
            weather_frozen: false,
            refuges: RefugeRun::default(),
            relance: false,
            watch: Watch::default(),
            params,
        }
    }

    pub fn started(&self) -> bool {
        self.phase != Phase::Ready
    }

    /// Unix second of the scene now (start + simulated time).
    pub fn scene_unix_s(&self) -> f64 {
        self.setup.start_unix_s + f64::from(self.clock_s)
    }

    fn push(&mut self, kind: EventKind) {
        self.events.push(Event {
            t_s: self.clock_s,
            kind,
        });
    }

    /// US-35 (decision 35.1 A): the weather the run reads, frozen once the
    /// run has started (manual, autoplay alike): later calls change
    /// nothing, so no forecast fetched during the run ever reaches it.
    /// Before the start it may still be replaced (preparation).
    pub fn freeze_weather(&mut self, weather: SimWeather) {
        if self.weather_frozen {
            return;
        }
        self.setup.weather = weather;
        if self.started() {
            self.weather_frozen = true;
            if let (Some(ws), Some(o)) = (self.setup.weather.series(), self.origin) {
                if self.clock_s == 0 {
                    self.meteo = RunMeteo::start(ws, self.setup.start_unix_s, [o.x, o.y, o.h]);
                }
            }
        }
    }

    /// Starts the run (first step, Space or Y from Prête). `pos` is where
    /// the runner stands; the first point's HR is the resting HR.
    pub fn start(&mut self, autoplay: bool, pos: [f64; 3]) {
        if self.phase != Phase::Ready {
            return;
        }
        let hr = self.rt.engine.athlete.hr_rest;
        self.phase = Phase::Running;
        self.auto = autoplay;
        self.rt.paused = false;
        self.origin = Some(Sample {
            x: pos[0],
            y: pos[1],
            h: pos[2],
            d: 0.0,
            hr,
            zone: 0,
            glycogen_frac: 1.0,
            speed_mps: 0.0,
            slope: 0.0,
            moving: false,
            auto: autoplay,
        });
        self.push(EventKind::Start { autoplay });
        self.watch.drink_mark_l = 0.0;
        // US-36: started inside a refuge's radius: the departure.
        self.refuge_start_at([pos[0], pos[1]]);
        // US-35: the ground at the start, from the series' past hours.
        if let Some(ws) = self.setup.weather.series() {
            self.meteo = RunMeteo::start(ws, self.setup.start_unix_s, pos);
        }
    }

    /// Space: pause, or resume in the mode before (the pending alert is
    /// resolved by default: no action).
    pub fn toggle_pause(&mut self) {
        match self.phase {
            Phase::Running => self.pause(),
            Phase::Paused => self.resume(false),
            _ => {}
        }
    }

    pub fn pause(&mut self) {
        if self.phase == Phase::Running {
            self.phase = Phase::Paused;
            self.rt.paused = true;
            self.push(EventKind::Pause);
        }
    }

    /// Resumes; `apply` takes the action the pending alert proposed.
    pub fn resume(&mut self, apply: bool) {
        if self.phase != Phase::Paused {
            return;
        }
        let mut hand = false;
        if let Some(alert) = self.pending.take() {
            if apply {
                self.rt.paused = false;
                self.apply(alert.kind);
            }
            self.push(EventKind::Decision { applied: apply });
            // US-34: the autoplay cannot go on past missing gear: Space
            // (or « Reprendre la main ») gives the hand back at ×1 here.
            hand = !apply && matches!(alert.kind, AlertKind::GearMissing { .. });
        }
        if hand && self.auto {
            self.auto = false;
            self.push(EventKind::TakeBack);
        }
        self.phase = Phase::Running;
        self.rt.paused = false;
        self.push(EventKind::Resume);
    }

    /// Y: the autoplay (from a pause too), or the hand back at ×1.
    pub fn set_auto(&mut self, auto: bool, multiplier: f64) {
        if self.auto == auto {
            return;
        }
        self.auto = auto;
        self.push(if auto {
            EventKind::Autoplay { multiplier }
        } else {
            EventKind::TakeBack
        });
    }

    pub fn note(&mut self, kind: EventKind) {
        self.push(kind);
    }

    /// X confirmed: the run is over.
    pub fn end(&mut self) {
        if matches!(self.phase, Phase::Running | Phase::Paused) {
            self.phase = Phase::Ended;
            self.rt.paused = true;
        }
    }

    /// US-38: water point `index` of the route is a source without a
    /// potability tag.
    fn unsure_water(&self, index: usize) -> bool {
        self.route
            .as_ref()
            .and_then(|r| r.water.iter().find(|w| w.index == index))
            .is_some_and(|w| !w.potable)
    }

    /// The action an alert proposed (« Remplir ? », « Manger ? »…).
    fn apply(&mut self, kind: AlertKind) {
        match kind {
            AlertKind::AskEat { item } => self.eat(item, false),
            AlertKind::AskDrink => self.drink_policy(false),
            AlertKind::AskRefill { water } | AlertKind::NonPotable { water } => {
                let filtered = self.unsure_water(water) && self.rt.has_filter();
                let r = if filtered {
                    self.rt.refill_filtered()
                } else {
                    self.rt.refill()
                };
                if let Ok(s) = r {
                    self.push(EventKind::Refill {
                        water: Some(water),
                        stand_s: s,
                        auto: false,
                        filtered,
                    });
                }
            }
            AlertKind::AskLayer { index, .. } => self.layer(index, false),
            AlertKind::SouffleTwice => self.rt.control.down(),
            AlertKind::GearMissing {
                missing,
                in_sac: true,
                ..
            } => {
                let gs = self
                    .rt
                    .gear
                    .as_ref()
                    .map(|g| gestures_for(missing, g.equip))
                    .unwrap_or_default();
                let _ = self.gear_gesture(&gs, false);
            }
            AlertKind::GroundFreezes { in_sac: true } => {
                let _ = self.gear_gesture(&[Gesture::Chausser], false);
            }
            AlertKind::RefugeUnverified { at } | AlertKind::AskRefuge { at } => {
                self.refuge_apply(at)
            }
            _ => {}
        }
    }

    /// US-34: starts gestures (a Sac or pill button, an alert's action or
    /// the policy) and stamps them; the runner stands their total.
    pub fn gear_gesture(&mut self, gs: &[Gesture], auto: bool) -> Result<f64, &'static str> {
        let total = self.rt.gesture(gs, auto)?;
        let mut at = f64::from(self.clock_s);
        for &g in gs {
            let d = g.duration_s();
            self.events.push(Event {
                t_s: at as u32,
                kind: EventKind::Gesture {
                    gesture: g,
                    duration_s: d,
                    auto,
                },
            });
            at += d;
        }
        self.gear_block = None;
        Ok(total)
    }

    /// US-34, by hand: the viewer refused a step (or the refusal ended).
    /// A new refusal is logged (bilan) once.
    pub fn note_block(&mut self, block: Option<GearBlock>) {
        match block {
            Some(b) => {
                let new = self.gear_block.is_none_or(|o| {
                    o.missing != b.missing || o.class != b.class || (o.d_m - b.d_m).abs() > 5.0
                });
                if new && self.phase == Phase::Running {
                    self.blocks.push(b);
                    self.push(EventKind::Blocked(b));
                }
                self.gear_block = Some(b);
            }
            None => self.gear_block = None,
        }
    }

    /// US-34: the gear on (default when the gear model is off).
    pub fn equip(&self) -> Equip {
        self.rt.gear.as_ref().map(|g| g.equip).unwrap_or_default()
    }

    /// US-34: the matrix at `ground` and altitude `z` now, for the current
    /// equipment (the viewer's per-frame refusal reads it too).
    pub fn gear_eval(&self, ground: Ground, z: f64) -> Impact {
        let wx = self.wx_now().map(|w| w.wx(z));
        evaluate(&self.params.materiel, ground, wx, self.equip())
    }

    /// What the matrix reads now: with a series, the last step's
    /// interpolated values and ground state (before the first step, the
    /// start cell at the scene time, dry); else the cell values.
    pub fn wx_now(&self) -> Option<WxAt> {
        if let Some(ws) = self.setup.weather.series() {
            return self.meteo.wx.or_else(|| {
                let ev = &MeteoParams::v1().evolution;
                let v = ws.sample(ev, self.scene_unix_s(), None).values();
                Some(WxAt::Evolving {
                    values: v,
                    wet: self.meteo.ground.wet(ev),
                    fresh: self.meteo.ground.fresh_snow(ev),
                })
            });
        }
        self.setup
            .weather
            .values_at(self.scene_unix_s())
            .map(|(v, _)| WxAt::Cell(v))
    }

    /// US-34: the first metre ahead along the route (within `max_m` of
    /// distance `from_d`) whose gear is not on: `(distance to it, impact)`.
    /// Reads the profile and the weather of this second.
    pub fn gear_ahead(&self, from_d: f64, max_m: f64) -> Option<(f64, Impact)> {
        let route = self.route.as_ref()?;
        self.rt.gear.as_ref()?;
        let values = self.wx_now();
        let e = self.equip();
        let mp = &self.params.materiel;
        let i0 = route.index_at(from_d);
        route.pts[i0..]
            .iter()
            .take_while(|q| q.d <= from_d + max_m)
            .find_map(|q| {
                let imp = evaluate(mp, q.ground, values.as_ref().map(|v| v.wx(q.h)), e);
                imp.blocked().then_some((q.d - from_d, imp))
            })
    }

    fn eat(&mut self, item: usize, auto: bool) {
        let a = &self.params.alimentation;
        let name = self.rt.fuel.stock.get(item).map(|s| s.nom.clone());
        if let (Ok(g), Some(name)) = (self.rt.fuel.eat(a, item), name) {
            self.push(EventKind::Eat {
                item,
                name,
                g,
                auto,
            });
        }
    }

    fn layer(&mut self, index: usize, auto: bool) {
        let name = self
            .rt
            .thermal
            .as_ref()
            .and_then(|t| t.layers.get(index))
            .map(|l| l.nom.clone());
        if let (Ok(_), Some(name)) = (self.rt.toggle_layer(index), name) {
            let worn = self
                .rt
                .thermal
                .as_ref()
                .is_some_and(|t| t.layers[index].worn);
            self.watch.layer_last_s = Some(self.clock_s);
            self.push(EventKind::Layer {
                index,
                name,
                worn,
                auto,
            });
        }
    }

    /// Drinks at most the loss since the last drink, by whole gorgées.
    fn drink_policy(&mut self, auto: bool) {
        let gorgee = self.params.hydratation.gorgee_ml / 1_000.0;
        let Some(h) = self.rt.hydration.as_ref() else {
            return;
        };
        let mut budget = h.lost_l - self.watch.drink_mark_l;
        let mut drunk = 0.0;
        while budget + 1e-12 >= gorgee {
            match self.rt.drink() {
                Ok(l) if l > 0.0 => {
                    drunk += l;
                    budget -= l;
                }
                _ => break,
            }
        }
        if drunk > 0.0 {
            self.watch.drink_mark_l += drunk;
            self.push(EventKind::Drink { l: drunk, auto });
        }
    }

    /// The next portion of the Sac's plan, if any is due now: `(item, g)`.
    fn eat_due(&self) -> Option<Result<usize, ()>> {
        let plan = self.setup.plan_g_h.filter(|g| *g > 0.0)?;
        let due_g = plan * f64::from(self.clock_s) / 3_600.0;
        let next = self
            .rt
            .fuel
            .stock
            .iter()
            .enumerate()
            .find(|(_, s)| s.left > 0);
        match next {
            Some((i, s)) => (self.rt.fuel.eaten_g + s.glucides_g <= due_g + 1e-9).then_some(Ok(i)),
            None => Some(Err(())),
        }
    }

    /// The layer the policy would change now: `(index, worn after)`.
    fn layer_due(&self, raining: bool) -> Option<(usize, bool)> {
        let t = self.rt.thermal.as_ref()?;
        let hold = sp(self.params).couches_maintien_s;
        if !t.active() || t.changing() || self.rt.refilling() || t.state_s < hold {
            return None;
        }
        if self
            .watch
            .layer_last_s
            .is_some_and(|s| f64::from(self.clock_s - s) < hold)
        {
            return None;
        }
        match t.state() {
            ThermalState::Froid => {
                let i = if raining {
                    t.waterproof_packed().or_else(|| t.most_insulating_packed())
                } else {
                    t.most_insulating_packed()
                }?;
                Some((i, true))
            }
            ThermalState::Chaud => t.outer_worn().map(|i| (i, false)),
            ThermalState::Confort => None,
        }
    }

    /// The one 1 s step (module doc). Not Running: nothing happens.
    pub fn step(&mut self, motion: Motion) -> StepOut {
        let mut out = StepOut::default();
        if self.phase != Phase::Running {
            return out;
        }
        let p = self.params;
        let s = sp(p);
        let dt = s.pas_s;
        let t_unix = self.scene_unix_s();
        // Where the runner is, and the terrain under it.
        let (here, slope, difficulty, surface, boost, ground) = match motion {
            Motion::Route => {
                let Some(route) = self.route.as_ref().filter(|r| !r.pts.is_empty()) else {
                    return out;
                };
                let q = route.at(self.cursor_d);
                (
                    [q.x, q.y, q.h],
                    q.slope,
                    q.difficulty,
                    q.surface,
                    self.relance,
                    q.ground,
                )
            }
            Motion::Manual(m) => (
                m.pos,
                m.slope,
                m.difficulty,
                m.surface,
                m.boost || self.relance,
                self.manual_ground.unwrap_or_default(),
            ),
        };
        let altitude = here[2];
        let mp = MeteoParams::v1();
        // The weather at this simulated instant (fixed at the start). US-35:
        // the series interpolated at the runner, with H and fresh snow.
        let series = self.setup.weather.series().map(|ws| {
            let ev = &mp.evolution;
            let xy = Some((here[0], here[1]));
            let sample = ws.sample(ev, t_unix, xy);
            self.meteo.ground.advance(
                ev,
                t_unix,
                dt,
                sample.t_at(mp, altitude),
                sample.precip_mm_h,
            );
            let c = conditions_evolving(
                mp,
                &sample,
                source_of(ws.origin),
                altitude,
                &self.meteo.ground,
            );
            (sample, c)
        });
        let weather = match series {
            Some((_, c)) => Some(c),
            None => self.setup.weather.at(t_unix, altitude),
        };
        let mut tech = match (series, weather) {
            (Some(_), Some(c)) => {
                m_tech_with_wetness(p, mp, difficulty, surface, c.ground_h, c.fresh_snow)
            }
            _ => {
                let grip = weather.map(|c| c.grip()).unwrap_or_default();
                m_tech_with_grip(p, mp, difficulty, surface, grip)
            }
        };
        // US-37: a destination's approach off trail costs its own m_tech.
        if let (Motion::Route, None) = (motion, difficulty) {
            if let Some(v) = self.route.as_ref().and_then(|r| r.off_trail_m_tech) {
                tech += v - p.technicity.off_trail;
            }
        }
        // US-34: the matrix at the runner (none without the gear model).
        let values: Option<WxAt> = match series {
            Some((sample, _)) => {
                let ev = &mp.evolution;
                Some(WxAt::Evolving {
                    values: sample.values(),
                    wet: self.meteo.ground.wet(ev),
                    fresh: self.meteo.ground.fresh_snow(ev),
                })
            }
            None => self
                .rt
                .gear
                .as_ref()
                .and_then(|_| self.setup.weather.values_at(t_unix))
                .map(|(v, _)| WxAt::Cell(v)),
        };
        self.meteo.wx = values.filter(|_| series.is_some());
        let imp = self.rt.gear.as_ref().map(|g| {
            evaluate(
                &p.materiel,
                ground,
                values.as_ref().map(|v| v.wx(altitude)),
                g.equip,
            )
        });
        if let Some(i) = imp {
            tech += i.extra_m_tech;
        }
        self.gear_impact = imp;
        self.rt.mods = physio_modifiers(Modifiers::default(), weather.as_ref());
        if let Some(i) = imp {
            self.rt.mods.v_max_mps = i.v_max;
            self.rt.mods.walk_only = i.walk_only;
        }
        if let Some(h) = self.rt.hydration.as_mut() {
            h.apparent_c = weather.map(|c| c.apparent_c);
        }
        if let Some(t) = self.rt.thermal.as_mut() {
            t.weather = weather.as_ref().map(ThermalWeather::of);
        }
        // The movement of this second.
        let mut refused: Option<Impact> = None;
        let (pos, moved, speed) = match motion {
            Motion::Route => {
                let route = self.route.as_ref().expect("route");
                let probe = AtConditions {
                    slope,
                    altitude_m: altitude,
                    m_tech: tech,
                    moving: true,
                };
                let (effort, _, _) = self.rt.effort(false);
                let v = self.rt.speed(effort, probe).max(0.0);
                let total = route.total_m();
                let mut d1 = (self.cursor_d + v * dt).min(total);
                // US-34: each metre entered this second, in order; the
                // first one refused stops the runner at the metre before.
                if let (Some(here_imp), Some(g)) = (imp, self.rt.gear.as_ref()) {
                    let i0 = route.index_at(self.cursor_d);
                    let i1 = route.index_at(d1);
                    for k in (i0 + 1)..=i1 {
                        let q = route.pts[k];
                        let wx = values.as_ref().map(|v| v.wx(q.h));
                        let ti = evaluate(&p.materiel, q.ground, wx, g.equip);
                        if !step_allowed(&here_imp, &ti) {
                            d1 = route.pts[k - 1].d.max(self.cursor_d);
                            refused = Some(ti);
                            break;
                        }
                    }
                }
                let moved = (d1 - self.cursor_d).max(0.0);
                self.cursor_d = d1;
                let q = route.at(d1);
                ([q.x, q.y, q.h], moved, moved / dt)
            }
            Motion::Manual(m) => (m.pos, m.moved_m.max(0.0), m.moved_m.max(0.0) / dt),
        };
        let moving = speed >= s.seuil_mouvement_mps && !self.rt.standing_still();
        let frame = self.rt.step(StepInput {
            at: AtConditions {
                slope,
                altitude_m: altitude,
                m_tech: tech,
                moving,
            },
            boost,
            pos,
            moved_m: moved,
            dt,
        });
        self.clock_s += 1;
        if self.relance && self.rt.state.souffle_empty {
            self.relance = false;
            out.relance_ended = true;
        }
        let k = if self.auto {
            1 + self.mult_index.min(5)
        } else {
            0
        };
        self.mode_s[k] += 1;
        let d = self.samples.last().map_or(0.0, |q| q.d) + moved;
        self.samples.push(Sample {
            x: pos[0],
            y: pos[1],
            h: pos[2],
            d,
            hr: frame.readout.hr,
            zone: frame.readout.zone,
            glycogen_frac: frame.readout.glycogen_frac,
            speed_mps: speed,
            slope,
            moving,
            auto: self.auto,
        });
        out.frame = Some(frame);
        // US-36: a stop at a refuge that ended this second; the proximity.
        self.refuge_after_step(&mut out);
        self.refuge_proximity([pos[0], pos[1]], matches!(motion, Motion::Route));
        let raining = weather.is_some_and(|c| c.precipitating);
        // US-35: « Météo rencontrée », the weather events, the storm watch.
        if let (Some((sample, c)), Some(ws)) = (series, self.setup.weather.series_arc()) {
            let frozen = match imp {
                Some(i) => i.class == crate::physio::materiel::Class::Frozen,
                None => {
                    let ev = &mp.evolution;
                    c.t_c <= p.materiel.gel_t_max_c
                        && (self.meteo.ground.wet(ev) || self.meteo.ground.fresh_snow(ev))
                }
            };
            self.meteo.sample = Some(sample);
            self.meteo.conditions = Some(c);
            for e in self.meteo.record(&c, &sample, frozen, dt) {
                if let MeteoEvent::Beyond { horizon_s } = e {
                    out.beyond = Some(horizon_s);
                }
                self.push(EventKind::Meteo(e));
            }
            self.meteo.storm_in_min = None;
            if let Some(m) = self.meteo.storm(&ws, t_unix, Some((pos[0], pos[1]))) {
                self.meteo.storm_in_min = Some(m);
                out.storm = Some(m);
                self.alert(AlertKind::Storm { in_min: m }, &mut out);
            }
        }
        self.watch_state(&frame, &mut out);
        if let Some(i) = imp {
            let on_route = matches!(motion, Motion::Route);
            self.gear_step(i, refused, moved, on_route, values.as_ref(), &mut out);
        }
        if self.auto {
            self.policies(raining, &mut out);
        }
        // The route: water points passed, steep ground, the end.
        let on_route = matches!(motion, Motion::Route);
        if let Some(route) = self.route.as_ref().filter(|_| on_route) {
            let q = route.at(self.cursor_d);
            let deg = q.slope.abs().atan().to_degrees();
            let steep = deg > s.pente_hors_modele_deg;
            let water: Vec<_> = route
                .water
                .iter()
                .skip(self.watch.water_done)
                .take_while(|w| w.d <= self.cursor_d)
                .copied()
                .collect();
            let end = self.cursor_d >= route.total_m() - 1e-9;
            let partial = route.partial.is_some();
            if steep && !self.watch.steep {
                self.alert(
                    AlertKind::SlopeOutOfModel {
                        deg: deg.round() as u32,
                    },
                    &mut out,
                );
            }
            self.watch.steep = steep;
            self.watch.water_done += water.len();
            for w in water {
                // US-38 (decision 38.1 A): with a filter in the Sac a source
                // without a potability tag is filled « filtrée », like a
                // potable point, without a pause (autoplay and ghost); the
                // source keeps « potabilité non garantie ». Without a filter
                // the US-32 alert is unchanged.
                let filtered = !w.potable && self.rt.has_filter();
                if !w.potable && !filtered {
                    self.alert(AlertKind::NonPotable { water: w.index }, &mut out);
                } else if self
                    .rt
                    .hydration
                    .as_ref()
                    .is_some_and(|h| h.units_to_fill() > 0)
                {
                    match self.setup.gestion {
                        Gestion::Auto => {
                            let r = if filtered {
                                self.rt.refill_filtered()
                            } else {
                                self.rt.refill()
                            };
                            if let Ok(stand) = r {
                                let e = EventKind::Refill {
                                    water: Some(w.index),
                                    stand_s: stand,
                                    auto: true,
                                    filtered,
                                };
                                self.push(e.clone());
                                out.actions.push(e);
                            }
                        }
                        Gestion::Ask => {
                            self.alert(AlertKind::AskRefill { water: w.index }, &mut out)
                        }
                    }
                }
            }
            // US-36: the refuges passed (before the arrival: the stops due
            // in this step start first).
            self.refuge_route(&mut out);
            if end && !self.arrived {
                self.arrived = true;
                if partial {
                    self.partial = true;
                    self.alert(AlertKind::OffDem, &mut out);
                    out.stopped = true;
                } else {
                    self.push(EventKind::Arrival);
                    out.arrived = true;
                    if !self.setup.ghost {
                        // Arrival: the autoplay stops, the run pauses.
                        self.auto = false;
                        self.pause();
                    }
                }
            }
        }
        // The ghost's longest run.
        if self.setup.ghost && f64::from(self.clock_s) >= p.fantome.duree_max_s && !out.arrived {
            self.partial = true;
            out.stopped = true;
        }
        out
    }

    /// US-34 after the movement: the refusal (gesture at the last
    /// practicable metre, alert, ghost stop), the freeze under the feet,
    /// the précarious time, the policy « Matériel ».
    fn gear_step(
        &mut self,
        here: Impact,
        refused: Option<Impact>,
        moved: f64,
        on_route: bool,
        values: Option<&WxAt>,
        out: &mut StepOut,
    ) {
        let dt = sp(self.params).pas_s;
        // Précarious progression and the freeze under the feet.
        let prec = here.precarious;
        if let Some(g) = self.rt.gear.as_mut() {
            if prec {
                g.precarious_s += dt;
            }
        }
        if prec && self.watch.precarious_was == Some(false) {
            let in_sac = self
                .rt
                .gear
                .as_ref()
                .is_some_and(|g| g.sac.crampons.emporte);
            self.push(EventKind::Freeze);
            self.freezes.push((self.clock_s, 0));
            out.freeze = true;
            if self.auto {
                self.alert(AlertKind::GroundFreezes { in_sac }, out);
            }
        } else if prec && self.watch.precarious_was == Some(true) {
            if let Some(f) = self.freezes.last_mut() {
                f.1 += dt as u32;
            }
        }
        self.watch.precarious_was = Some(prec);
        // The refusal along the route.
        match refused.and_then(|t| t.missing.map(|m| (t, m))) {
            Some((t, missing)) => {
                let Some(g) = self.rt.gear.as_ref() else {
                    return;
                };
                let gs = gestures_for(missing, g.equip);
                // US-38: gear on but not made for this terrain (crampons
                // without `pente_raide` on a steep slope): no gesture helps,
                // the refusal stands (alert, ghost stop).
                let in_sac = g.absent(missing).is_empty() && !gs.is_empty();
                let busy = g.busy();
                if in_sac && self.auto && self.setup.gestion == Gestion::Auto && !busy {
                    // « Automatique »: the gear goes on at the last
                    // practicable metre.
                    let before = self.events.len();
                    if self.gear_gesture(&gs, true).is_ok() {
                        let acts: Vec<EventKind> = self.events[before..]
                            .iter()
                            .map(|e| e.kind.clone())
                            .collect();
                        out.actions.extend(acts);
                    }
                    return;
                }
                let last = self.samples.last().copied();
                let b = GearBlock {
                    t_s: self.clock_s,
                    d_m: last.map_or(0.0, |q| q.d),
                    x: last.map_or(0.0, |q| q.x),
                    y: last.map_or(0.0, |q| q.y),
                    h: last.map_or(0.0, |q| q.h),
                    missing,
                    class: t.class,
                    label: t.label,
                    theta_deg: t.theta_deg,
                    in_sac,
                };
                let new = self
                    .gear_block
                    .is_none_or(|o| o.missing != b.missing || (o.d_m - b.d_m).abs() > 1.0);
                self.gear_block = Some(b);
                if new {
                    self.blocks.push(b);
                    self.push(EventKind::Blocked(b));
                    self.alert(b.alert(), out);
                    if self.setup.ghost {
                        // The ghost stops at the last practicable point.
                        self.partial = true;
                        self.gear_stop = Some(b);
                        out.stopped = true;
                    }
                }
            }
            // By hand the viewer sets and clears the refusal
            // (`note_block`); along a route it ends once the runner moves.
            None => {
                if on_route && moved > 0.0 {
                    self.gear_block = None;
                }
            }
        }
        if self.auto && self.setup.gestion == Gestion::Auto && !out.stopped {
            self.gear_policy(here, values, out);
        }
    }

    /// Whether a metre within `ahead_m` after the runner asks `pred` of
    /// its need (frozen state of this second).
    fn need_ahead(&self, ahead_m: f64, values: Option<&WxAt>, pred: impl Fn(Need) -> bool) -> bool {
        let Some(route) = self.route.as_ref() else {
            return false;
        };
        let mp = &self.params.materiel;
        let from = self.cursor_d;
        let i0 = route.index_at(from);
        route.pts[i0..]
            .iter()
            .take_while(|q| q.d <= from + ahead_m)
            .any(|q| {
                let wx = values.map(|v| v.wx(q.h));
                pred(evaluate(mp, q.ground, wx, Equip::default()).need)
            })
    }

    /// « Automatique » (autoplay and ghost): bâtons out at the start;
    /// piolet stowed and crampons off after 150 m without need when
    /// nothing is required in the next 300 m (bâtons back out with the
    /// piolet stowed).
    fn gear_policy(&mut self, here: Impact, values: Option<&WxAt>, out: &mut StepOut) {
        let Some(g) = self.rt.gear.as_ref() else {
            return;
        };
        if g.busy() || self.rt.standing_still() {
            return;
        }
        let (sac, e) = (g.sac.clone(), g.equip);
        let h = self.params.materiel.hysteresis;
        let d = self.cursor_d;
        if here.need >= Need::Slowed {
            self.watch.crampons_use_d = d;
        }
        if here.need == Need::Piolet {
            self.watch.piolet_use_d = d;
        }
        let mut todo: Option<Gesture> = None;
        if !self.watch.batons_done {
            self.watch.batons_done = true;
            if sac.batons.emporte && !e.batons && !e.piolet {
                todo = Some(Gesture::SortirBatons);
            }
        }
        if todo.is_none()
            && e.piolet
            && d - self.watch.piolet_use_d >= h.sans_besoin_m
            && !self.need_ahead(h.sans_exigence_m, values, |n| n == Need::Piolet)
        {
            todo = Some(Gesture::RangerPiolet {
                batons: sac.batons.emporte,
            });
        }
        if todo.is_none()
            && e.crampons
            && !e.piolet
            && d - self.watch.crampons_use_d >= h.sans_besoin_m
            && !self.need_ahead(h.sans_exigence_m, values, Need::requires)
        {
            todo = Some(Gesture::Dechausser);
        }
        if let Some(gesture) = todo {
            let before = self.events.len();
            if self.gear_gesture(&[gesture], true).is_ok() {
                let acts: Vec<EventKind> = self.events[before..]
                    .iter()
                    .map(|e| e.kind.clone())
                    .collect();
                out.actions.extend(acts);
            }
        }
    }

    /// Raises an alert: an event, the list, and in the autoplay a pause
    /// (the first one of the step wins; the others are listed too).
    fn alert(&mut self, kind: AlertKind, out: &mut StepOut) {
        let a = Alert {
            t_s: self.clock_s,
            d_m: self.cursor_d,
            kind,
        };
        self.alerts.push(a);
        self.push(EventKind::Alert(kind));
        if out.alert.is_none() {
            out.alert = Some(a);
        }
        if !self.setup.ghost && self.auto && self.phase == Phase::Running {
            self.phase = Phase::Paused;
            self.rt.paused = true;
            self.pending = Some(a);
        }
    }

    /// Events of the state (both modes) and the critical alerts
    /// (autoplay).
    fn watch_state(&mut self, frame: &Frame, out: &mut StepOut) {
        let p = self.params;
        let r = frame.readout;
        // Souffle emptied.
        let empty = self.rt.state.souffle_empty;
        if empty && !self.watch.souffle_was_empty {
            self.push(EventKind::SouffleEmptied);
            self.watch.souffle_empties.push(self.clock_s);
            let window = sp(p).souffle_fenetre_s;
            let n = sp(p).souffle_vidanges as usize;
            let recent: Vec<u32> = self
                .watch
                .souffle_empties
                .iter()
                .copied()
                .filter(|t| f64::from(self.clock_s - t) <= window)
                .filter(|t| self.watch.souffle_alerted_at.is_none_or(|a| *t > a))
                .collect();
            if self.auto && recent.len() >= n {
                self.watch.souffle_alerted_at = Some(self.clock_s);
                self.alert(AlertKind::SouffleTwice, out);
            }
        }
        self.watch.souffle_was_empty = empty;
        // Low reserves (25 % of G₀, US-25).
        let low = r.glycogen_frac <= p.glycogen.low_reserve_from;
        if low && !self.watch.low {
            self.push(EventKind::LowReserves);
            if self.auto {
                self.alert(AlertKind::LowReserves, out);
            }
        }
        self.watch.low = low;
        // Fluid balance and flasks (US-29).
        let (dehydrated, flasks) =
            self.rt
                .hydration
                .as_ref()
                .map_or((false, false), |h: &Hydration| {
                    (
                        h.deficit() > p.hydratation.seuil_deshydratation,
                        h.has_containers() && h.all_empty(),
                    )
                });
        if dehydrated && !self.watch.dehydrated {
            self.push(EventKind::Dehydrated);
            if self.auto {
                self.alert(AlertKind::Dehydrated, out);
            }
        }
        self.watch.dehydrated = dehydrated;
        if flasks && !self.watch.flasks_empty && self.auto {
            self.alert(AlertKind::FlasksEmpty, out);
        }
        self.watch.flasks_empty = flasks;
        // Cold (US-31).
        let (cold, hold, none_packed) = self.rt.thermal.as_ref().map_or((false, 0.0, false), |t| {
            (
                t.state() == ThermalState::Froid,
                t.state_s,
                t.most_insulating_packed().is_none(),
            )
        });
        if cold && !self.watch.cold {
            self.push(EventKind::Cold);
            self.watch.cold_alerted = false;
        }
        self.watch.cold = cold;
        if cold
            && none_packed
            && hold >= sp(p).couches_maintien_s
            && !self.watch.cold_alerted
            && self.auto
        {
            self.watch.cold_alerted = true;
            self.alert(AlertKind::ColdNoLayer, out);
        }
        // Sunset: the light freezes 1 h before.
        if let Some(set) = self.setup.sunset_unix_s {
            let at = set - sp(p).lumiere_figee_avant_coucher_s;
            if self.scene_unix_s() >= at && !self.watch.sunset {
                self.watch.sunset = true;
                if self.auto {
                    self.alert(AlertKind::Sunset, out);
                }
            }
        }
    }

    /// The automatic gestures (« Automatique ») or the questions (« Me
    /// demander »), autoplay only.
    fn policies(&mut self, raining: bool, out: &mut StepOut) {
        let s = sp(self.params);
        let ask = self.setup.gestion == Gestion::Ask;
        // Eat: the Sac's plan, or the 45 min reminder without one.
        let reminder = self.rt.fuel.take_reminder();
        match self.eat_due() {
            None => {
                if reminder && self.setup.plan_g_h.is_none_or(|g| g <= 0.0) {
                    self.alert(AlertKind::NoPlan, out);
                }
            }
            Some(Err(())) => {
                if !self.watch.sac_empty {
                    self.watch.sac_empty = true;
                    self.alert(AlertKind::SacEmpty, out);
                }
            }
            Some(Ok(item)) => {
                if ask {
                    if self.clock_s >= self.watch.ask_eat_after {
                        self.watch.ask_eat_after = self.clock_s + s.boire_toutes_s as u32;
                        self.alert(AlertKind::AskEat { item }, out);
                    }
                } else {
                    let before = self.events.len();
                    self.eat(item, true);
                    if let Some(e) = self.events.get(before) {
                        out.actions.push(e.kind.clone());
                    }
                }
            }
        }
        // Drink every 15 min.
        let every = s.boire_toutes_s.max(1.0) as u32;
        let since = self.clock_s.wrapping_sub(self.watch.drink_offset_s);
        if since.is_multiple_of(every) {
            let loss = self
                .rt
                .hydration
                .as_ref()
                .map_or(0.0, |h| h.lost_l - self.watch.drink_mark_l);
            let can = self
                .rt
                .hydration
                .as_ref()
                .is_some_and(|h| h.has_containers() && !h.all_empty());
            let gorgee = self.params.hydratation.gorgee_ml / 1_000.0;
            if can && loss + 1e-12 >= gorgee {
                if ask {
                    self.alert(AlertKind::AskDrink, out);
                } else {
                    let before = self.events.len();
                    self.drink_policy(true);
                    if let Some(e) = self.events.get(before) {
                        out.actions.push(e.kind.clone());
                    }
                }
            }
        }
        // Layers after 5 min in the same state.
        if let Some((index, worn)) = self.layer_due(raining) {
            if ask {
                if self.clock_s >= self.watch.ask_layer_after {
                    self.watch.ask_layer_after = self.clock_s + s.couches_maintien_s as u32;
                    self.alert(AlertKind::AskLayer { index, worn }, out);
                }
            } else {
                let before = self.events.len();
                self.layer(index, true);
                if let Some(e) = self.events.get(before) {
                    out.actions.push(e.kind.clone());
                }
            }
        }
    }

    /// US-37: follows a new route from its start (a destination, a
    /// waypoint list, a recomputed route after the hand was taken back):
    /// the cursor, the water points and refuges of the route, the steep
    /// watch and the arrival start again; the run's clock, samples and
    /// physiology go on (no teleport: the route starts at the runner).
    pub fn follow_route(&mut self, route: Option<RouteProfile>) {
        self.route = route;
        self.cursor_d = 0.0;
        self.watch.water_done = 0;
        self.watch.steep = false;
        self.arrived = false;
        self.refuges.done = 0;
    }

    /// US-37 « Boire » of the action panel: the sweat loss since the last
    /// drink (the autoplay's rule), at least `min_l`, by whole gorgées, at
    /// most the water carried; restarts the policy's 15 min. Returns the
    /// litres drunk.
    pub fn drink_by_hand(&mut self, min_l: f64) -> Result<f64, &'static str> {
        if self.phase != Phase::Running {
            return Err(crate::physio::hydratation::ERR_PAUSED);
        }
        let h = self
            .rt
            .hydration
            .as_ref()
            .ok_or(crate::physio::hydratation::ERR_NO_CONTAINER)?;
        let target = (h.lost_l - self.watch.drink_mark_l).max(min_l);
        let mut drunk = 0.0;
        let mut err = None;
        while drunk + 1e-9 < target {
            match self.rt.drink() {
                Ok(l) if l > 0.0 => drunk += l,
                Ok(_) => break,
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        if drunk <= 0.0 {
            return Err(err.unwrap_or(crate::physio::hydratation::ERR_NO_CONTAINER));
        }
        self.watch.drink_mark_l = (self.watch.drink_mark_l + drunk).max(0.0);
        let every = sp(self.params).boire_toutes_s.max(1.0) as u32;
        self.watch.drink_offset_s = self.clock_s % every;
        self.push(EventKind::Drink {
            l: drunk,
            auto: false,
        });
        Ok(drunk)
    }

    /// US-37: the sweat loss since the last drink, L (the rail's hint).
    pub fn loss_since_drink_l(&self) -> f64 {
        self.rt
            .hydration
            .as_ref()
            .map_or(0.0, |h| (h.lost_l - self.watch.drink_mark_l).max(0.0))
    }

    /// US-37 « Manger » of the action panel: one portion of `item`.
    pub fn eat_by_hand(&mut self, item: usize) -> Result<f64, &'static str> {
        if self.phase != Phase::Running {
            return Err(crate::physio::hydratation::ERR_PAUSED);
        }
        let (before, n) = (self.rt.fuel.eaten_g, self.rt.fuel.portions);
        self.eat(item, false);
        if self.rt.fuel.portions > n {
            Ok(self.rt.fuel.eaten_g - before)
        } else {
            Err("Plus de portion de cet article.")
        }
    }

    /// US-37 « Vêtement » of the action panel: layer `index` on or off
    /// (30 s standing), restarting the policy's 5 min.
    pub fn layer_by_hand(&mut self, index: usize) -> Result<f64, &'static str> {
        if self.phase != Phase::Running {
            return Err(crate::physio::hydratation::ERR_PAUSED);
        }
        let n = self.events.len();
        self.layer(index, false);
        if self.events.len() == n {
            // Not changed: the reason.
            return Err(self
                .rt
                .clone()
                .toggle_layer(index)
                .err()
                .unwrap_or(crate::physio::thermique::ERR_BUSY));
        }
        Ok(self.rt.thermal.as_ref().map_or(0.0, |t| t.change_left_s))
    }

    /// US-37 « Annuler » of the stop in progress (a rail button, by hand or
    /// over an automatic one): a layer change keeps the layer as it was, a
    /// gesture leaves the gear as it was, a refill stops standing (the water
    /// poured is kept), a stop at a refuge ends like an interruption (US-36).
    /// The time already stood stays counted. Returns what was cancelled.
    pub fn cancel_stop(&mut self) -> Option<&'static str> {
        if self.rt.refuge.is_some() {
            self.refuge_interrupt();
            return Some("refuge");
        }
        if let Some(g) = self.rt.gear.as_mut().filter(|g| g.busy()) {
            g.current = None;
            g.queue.clear();
            return Some("geste");
        }
        if let Some(t) = self.rt.thermal.as_mut().filter(|t| t.changing()) {
            if let Some(i) = t.events.last().map(|e| e.index) {
                if let Some(l) = t.layers.get_mut(i) {
                    l.worn = !l.worn;
                }
            }
            t.change_left_s = 0.0;
            return Some("couche");
        }
        if let Some(h) = self.rt.hydration.as_mut().filter(|h| h.refilling()) {
            h.refill_left_s = 0.0;
            return Some("remplissage");
        }
        None
    }

    /// US-37: the layer the autoplay's rule suggests now (couche la plus
    /// isolante si froid, imperméable sous la pluie, retirer la couche
    /// extérieure si chaud), without its 5 min hold: `(index, worn after)`.
    pub fn suggested_layer(&self) -> Option<(usize, bool)> {
        let t = self.rt.thermal.as_ref()?;
        let raining = self.meteo.conditions.is_some_and(|c| c.precipitating)
            || t.weather.is_some_and(|w| w.precip_mm_h > 0.0);
        match t.state() {
            ThermalState::Froid => {
                let i = if raining {
                    t.waterproof_packed().or_else(|| t.most_insulating_packed())
                } else {
                    t.most_insulating_packed()
                }?;
                Some((i, true))
            }
            ThermalState::Chaud => t.outer_worn().map(|i| (i, false)),
            ThermalState::Confort if raining => t.waterproof_packed().map(|i| (i, true)),
            ThermalState::Confort => None,
        }
    }

    /// The water points of the route the run passed without using them
    /// (« à proximité, non utilisés »).
    pub fn unused_water(&self) -> Vec<usize> {
        let Some(route) = &self.route else {
            return Vec::new();
        };
        let used: Vec<usize> = self
            .events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::Refill { water: Some(w), .. } => Some(w),
                _ => None,
            })
            .collect();
        route
            .water
            .iter()
            .take(self.watch.water_done)
            .filter(|w| !used.contains(&w.index))
            .map(|w| w.index)
            .collect()
    }

    /// The route's state for « Partiel ».
    pub fn partial_reason(&self) -> Option<Partial> {
        self.route.as_ref().and_then(|r| r.partial)
    }
}

/// The run's food, water and layers from the Sac (US-28 / 29 / 31), as the
/// Réaliste loads them: a snapshot, the Sac itself never changes.
pub fn equip(
    rt: &mut Realiste,
    sweat: crate::physio::hydratation::SweatProfile,
    mass_kg: f64,
    sac: &crate::physio::sac::Sac,
) {
    rt.fuel.load(sac);
    let mut hydration = Hydration::new(sweat, mass_kg);
    hydration.load(&sac.contenants);
    rt.hydration = Some(hydration);
    let v = &rt.engine.params.vetements;
    let mut thermal = crate::physio::thermique::Thermal::new(crate::physio::thermique::du_bois_m2(
        mass_kg,
        v.taille_hypothese_m,
    ));
    thermal.load(v, &sac.vetements);
    rt.thermal = Some(thermal);
}

/// US-34: the run's gear from the Sac's « Matériel technique » (a
/// snapshot; the Sac itself never changes). Without this call the step
/// has no gear model (the US-32 behaviour).
pub fn equip_gear(rt: &mut Realiste, materiel: &MaterielSac) {
    rt.gear = Some(GearRun::new(materiel.clone()));
}

/// [`realiste_for`] with the gear (the app's and the ghost's Réaliste).
pub fn realiste_for_with(
    profile: &crate::physio::profile::Profile,
    sac: &crate::physio::sac::Sac,
    materiel: &MaterielSac,
) -> Realiste {
    let mut rt = realiste_for(profile, sac);
    equip_gear(&mut rt, materiel);
    rt
}

/// A Réaliste for `profile` carrying `sac` (the app's, and the ghost's).
pub fn realiste_for(
    profile: &crate::physio::profile::Profile,
    sac: &crate::physio::sac::Sac,
) -> Realiste {
    use crate::physio::hydratation::SweatProfile;
    use crate::physio::model::Engine;
    let params = Params::v1();
    let engine = Engine::new(profile.athlete(params));
    let mut rt = Realiste::new(engine);
    let sweat = SweatProfile::of(params, Some(profile), &engine.zones);
    equip(&mut rt, sweat, profile.mass_kg, sac);
    rt
}
