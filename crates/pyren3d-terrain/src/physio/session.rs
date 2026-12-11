//! « Mode jeu réaliste » (US-26): the effort chosen by heart-rate zone
//! (J / K, Maj relance), the pause, and the session accumulator that gives
//! the bilan and the breadcrumb compared with a real track ([`super::compare`]).
//! Pure and native; the viewer only reads keys and paints.
//!
//! **Control law (PO choice 6.4 B, crans de zone de FC).** The player picks a
//! target zone `z` ∈ Z1 … Z5 (Z2 at entry). Maj held asks `z + 1` (capped at
//! Z5) while the Souffle is not emptied. The displayed HR of the model is
//! `HR = (HRrest + f × (HRmax − HRrest)) × (1 + drift)` (US-25), so the
//! intensity that puts the displayed HR at the middle `m_z` of the zone is
//! solved in closed form:
//!
//! `f = clamp(((HRrest + m_z × (HRmax − HRrest)) / (1 + drift) − HRrest) / (HRmax − HRrest), 0, 1)`
//!
//! with `drift` evaluated at the current exercise time (and the US-29 / 30
//! `drift_scale`). Before 15 min `f = m_z` (the middle of Z2 is the US-25
//! reference effort, 0,65 VO2R); then the drift lowers `f` and therefore the
//! speed at a constant zone, « comportement de terrain ». The model has no
//! HR kinetics, so the HR reaches the middle of the zone at once. The US-25
//! limits still apply after the law: low-reserve cap and Souffle emptied →
//! threshold; then the actual zone can differ from the target one.
//!
//! **Pause.** While paused nothing advances: no glycogen use, no drift or
//! recovery clock, no Souffle change, no movement, no session time.

use super::model::{drift, Conditions, Effort, Engine, Modifiers, PhysioState, Readout};
use super::sac::Fuel;
use crate::track::ELEVATION_THRESHOLD_M;

/// Zone at entry.
pub const DEFAULT_ZONE: u8 = 2;
/// A breadcrumb point every this much horizontal distance, metres.
pub const CRUMB_STEP_M: f64 = 10.0;
/// At most this many breadcrumb points; beyond, every other one is dropped
/// and the step doubles (amortised, ~160 km at 10 m).
pub const MAX_CRUMBS: usize = 16_384;
/// D+ / D− noise threshold: the US-11 hysteresis rule of the tracks (a rise
/// or a fall counts once the height moved more than 5 m from the last
/// extreme; the change in progress counts in full), so the bilan and the
/// comparison agree.
pub const ELEVATION_NOISE_M: f64 = ELEVATION_THRESHOLD_M;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trend {
    Flat,
    Up,
    Down,
}

/// [`crate::elevation_gain`] fed one height at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Elevation {
    up: f64,
    down: f64,
    extreme: f64,
    candidate: f64,
    trend: Trend,
}

impl Elevation {
    fn new(h: f64) -> Self {
        Self {
            up: 0.0,
            down: 0.0,
            extreme: h,
            candidate: h,
            trend: Trend::Flat,
        }
    }

    fn push(&mut self, h: f64) {
        let th = ELEVATION_NOISE_M;
        match self.trend {
            Trend::Flat => {
                if h - self.extreme > th {
                    self.trend = Trend::Up;
                    self.candidate = h;
                } else if self.extreme - h > th {
                    self.trend = Trend::Down;
                    self.candidate = h;
                }
            }
            Trend::Up => {
                if h > self.candidate {
                    self.candidate = h;
                } else if self.candidate - h > th {
                    self.up += self.candidate - self.extreme;
                    self.extreme = self.candidate;
                    self.candidate = h;
                    self.trend = Trend::Down;
                }
            }
            Trend::Down => {
                if h < self.candidate {
                    self.candidate = h;
                } else if h - self.candidate > th {
                    self.down += self.extreme - self.candidate;
                    self.extreme = self.candidate;
                    self.candidate = h;
                    self.trend = Trend::Up;
                }
            }
        }
    }

    /// (D+, D−) with the change in progress counted in full.
    fn totals(&self) -> (f64, f64) {
        match self.trend {
            Trend::Up => (self.up + self.candidate - self.extreme, self.down),
            Trend::Down => (self.up, self.down + self.extreme - self.candidate),
            Trend::Flat => (self.up, self.down),
        }
    }
}
/// A session shorter than this (moving time, s) and this distance (m) gives
/// no bilan.
pub const MIN_SESSION_S: f64 = 1.0;
pub const MIN_SESSION_M: f64 = 1.0;

/// Target HR zone, J / K.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneControl {
    /// 1 … 5.
    pub target: u8,
}

impl Default for ZoneControl {
    fn default() -> Self {
        Self {
            target: DEFAULT_ZONE,
        }
    }
}

impl ZoneControl {
    /// J: one zone down, at least Z1.
    pub fn down(&mut self) {
        self.target = self.target.saturating_sub(1).clamp(1, 5);
    }

    /// K: one zone up, at most Z5.
    pub fn up(&mut self) {
        self.target = (self.target + 1).clamp(1, 5);
    }

    pub fn set(&mut self, zone: u8) {
        self.target = zone.clamp(1, 5);
    }

    /// Zone asked this frame and whether the relance is active: Maj gives
    /// +1 zone (capped at Z5) only while the Souffle is not emptied.
    pub fn effective(self, boost: bool, souffle_empty: bool) -> (u8, bool) {
        let active = boost && !souffle_empty && self.target < 5;
        (if active { self.target + 1 } else { self.target }, active)
    }
}

/// Intensity (share of VO2R) putting the displayed HR at the middle of
/// `zone` after `moving_s` s of exercise (closed-form law, module doc).
pub fn effort_for_zone(engine: &Engine, zone: u8, moving_s: f64, mods: &Modifiers) -> Effort {
    let a = &engine.athlete;
    let hrr = (a.hr_max - a.hr_rest).max(1.0);
    let target_hr = a.hr_rest + engine.zones.middle(usize::from(zone)) * hrr;
    let d = drift(engine.params, moving_s) * mods.drift_scale.unwrap_or(1.0);
    let f = ((target_hr / (1.0 + d) - a.hr_rest) / hrr).clamp(0.0, 1.0);
    Effort { vo2r: f }
}

/// One breadcrumb point of the run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crumb {
    /// Local metres (east, north).
    pub x: f64,
    pub y: f64,
    /// Ground height, m.
    pub h: f64,
    /// Horizontal distance since the start of the session, m.
    pub d: f64,
    /// Moving time since the start of the session, s.
    pub t: f64,
}

/// Running totals of a session (pause excluded).
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Session time, stops included, pauses excluded, s.
    pub total_s: f64,
    /// Moving time, s.
    pub moving_s: f64,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    /// D+ / D− hysteresis.
    elevation: Option<Elevation>,
    /// Moving time per zone of the displayed HR: `[sous Z1, Z1 … Z5]`.
    pub zone_s: [f64; 6],
    pub glycogen_start_g: f64,
    pub glycogen_end_g: f64,
    pub crumbs: Vec<Crumb>,
    crumb_step_m: f64,
    /// Last position seen (for the final crumb).
    last: Option<Crumb>,
}

impl Session {
    pub fn new(glycogen_g: f64) -> Self {
        Self {
            total_s: 0.0,
            moving_s: 0.0,
            distance_m: 0.0,
            ascent_m: 0.0,
            descent_m: 0.0,
            elevation: None,
            zone_s: [0.0; 6],
            glycogen_start_g: glycogen_g,
            glycogen_end_g: glycogen_g,
            crumbs: Vec::new(),
            crumb_step_m: CRUMB_STEP_M,
            last: None,
        }
    }

    /// One unpaused frame of `dt` s: `moved_m` horizontal metres done this
    /// frame, the position after it `(x, y, h)`, the readout of the frame
    /// and the glycogen after it.
    pub fn record(
        &mut self,
        dt: f64,
        moved_m: f64,
        pos: [f64; 3],
        moving: bool,
        zone: u8,
        glycogen_g: f64,
    ) {
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        self.total_s += dt;
        self.glycogen_end_g = glycogen_g;
        let moved = moved_m.max(0.0);
        if moving {
            self.moving_s += dt;
            self.zone_s[usize::from(zone.min(5))] += dt;
        }
        self.distance_m += moved;
        let [x, y, h] = pos;
        if h.is_finite() && (moved > 0.0 || self.elevation.is_none()) {
            let e = self.elevation.get_or_insert(Elevation::new(h));
            e.push(h);
            (self.ascent_m, self.descent_m) = e.totals();
        }
        let crumb = Crumb {
            x,
            y,
            h,
            d: self.distance_m,
            t: self.moving_s,
        };
        self.last = Some(crumb);
        let due = self
            .crumbs
            .last()
            .is_none_or(|c| self.distance_m - c.d >= self.crumb_step_m);
        if due {
            if self.crumbs.len() >= MAX_CRUMBS {
                let mut k = 0;
                self.crumbs.retain(|_| {
                    k += 1;
                    k % 2 == 1
                });
                self.crumb_step_m *= 2.0;
            }
            self.crumbs.push(crumb);
        }
    }

    /// The bilan, or `None` for an empty session.
    pub fn finish(mut self) -> Option<Bilan> {
        if self.moving_s < MIN_SESSION_S && self.distance_m < MIN_SESSION_M {
            return None;
        }
        if let Some(last) = self.last {
            if self.crumbs.last().is_none_or(|c| last.d > c.d) {
                self.crumbs.push(last);
            }
        }
        let pace = (self.distance_m >= 10.0 && self.moving_s > 0.0)
            .then(|| self.moving_s / self.distance_m * 1_000.0);
        Some(Bilan {
            total_s: self.total_s,
            moving_s: self.moving_s,
            distance_m: self.distance_m,
            ascent_m: self.ascent_m,
            descent_m: self.descent_m,
            zone_s: self.zone_s,
            glycogen_start_g: self.glycogen_start_g,
            glycogen_end_g: self.glycogen_end_g,
            glycogen_used_g: (self.glycogen_start_g - self.glycogen_end_g).max(0.0),
            avg_pace_s_per_km: pace,
            carb_intake_g: None,
            water_l: None,
            crumbs: self.crumbs,
        })
    }
}

/// « Bilan » of a finished session (kept in memory, last one only, PO 6.6 A).
#[derive(Clone, Debug, PartialEq)]
pub struct Bilan {
    pub total_s: f64,
    pub moving_s: f64,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    /// `[sous Z1, Z1 … Z5]`, sums to `moving_s`.
    pub zone_s: [f64; 6],
    pub glycogen_start_g: f64,
    pub glycogen_end_g: f64,
    pub glycogen_used_g: f64,
    /// Moving time per km; `None` under 10 m.
    pub avg_pace_s_per_km: Option<f64>,
    /// US-28 extension point: carbohydrates taken (none in US-26).
    pub carb_intake_g: Option<f64>,
    /// US-29 extension point: water drunk, L (none in US-26).
    pub water_l: Option<f64>,
    pub crumbs: Vec<Crumb>,
}

/// What the frame of the Réaliste needs from the viewer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepInput {
    pub at: Conditions,
    /// Maj held.
    pub boost: bool,
    /// Position after the movement `(x, y, ground height)`.
    pub pos: [f64; 3],
    /// Horizontal metres moved this frame.
    pub moved_m: f64,
    pub dt: f64,
}

/// One frame of the Réaliste.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub readout: Readout,
    /// Zone asked after the relance.
    pub zone: u8,
    pub boost_active: bool,
}

/// The Réaliste: engine, physiological state, effort control, pause and
/// the session since it started.
#[derive(Clone, Debug)]
pub struct Realiste {
    pub engine: Engine,
    pub state: PhysioState,
    /// US-28 to US-31 extension points, neutral in US-26. Each unpaused
    /// step sets `carb_intake_g_per_h` from [`Realiste::fuel`] (0 without
    /// food: the US-25 step, bit for bit).
    pub mods: Modifiers,
    pub control: ZoneControl,
    pub paused: bool,
    pub session: Session,
    /// US-28: the run's food, gut pool and reminder (ticks with the session).
    pub fuel: Fuel,
}

impl Realiste {
    pub fn new(engine: Engine) -> Self {
        let state = engine.start();
        Self {
            engine,
            session: Session::new(state.glycogen_g),
            state,
            mods: Modifiers::default(),
            control: ZoneControl::default(),
            paused: false,
            fuel: Fuel::default(),
        }
    }

    /// Effort of this frame, the zone asked and whether the relance is on.
    pub fn effort(&self, boost: bool) -> (Effort, u8, bool) {
        let (zone, active) = self.control.effective(boost, self.state.souffle_empty);
        let effort = effort_for_zone(&self.engine, zone, self.state.moving_s, &self.mods);
        (effort, zone, active)
    }

    /// Speed of the model for a slope (the movement probe of the frame).
    pub fn speed(&self, effort: Effort, at: Conditions) -> f64 {
        self.engine
            .instant(&self.state, effort, at, &self.mods)
            .speed_mps
    }

    /// One frame. Paused: the instant only, nothing advances.
    pub fn step(&mut self, input: StepInput) -> Frame {
        let (effort, zone, boost_active) = self.effort(input.boost);
        if self.paused {
            let at = Conditions {
                moving: false,
                ..input.at
            };
            let mut readout = self.engine.instant(&self.state, effort, at, &self.mods);
            readout.speed_mps = 0.0;
            return Frame {
                readout,
                zone,
                boost_active: false,
            };
        }
        // US-28: what the gut absorbs this frame, spared 1 for 1 (capped at
        // the use of the moment by the engine, so the glycogen never rises).
        self.mods.carb_intake_g_per_h = self.fuel.tick(&self.engine.params.alimentation, input.dt);
        let readout = self
            .engine
            .step(&mut self.state, effort, input.at, &self.mods, input.dt);
        self.session.record(
            input.dt,
            input.moved_m,
            input.pos,
            input.at.moving,
            readout.zone,
            self.state.glycogen_g,
        );
        Frame {
            readout,
            zone,
            boost_active,
        }
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    /// Ends the session: its bilan (if not empty); a new session starts
    /// from a rested state (no saved session to resume, PO 6.5).
    pub fn finish(&mut self) -> Option<Bilan> {
        let fresh = self.engine.start();
        let session = std::mem::replace(&mut self.session, Session::new(fresh.glycogen_g));
        self.state = fresh;
        self.paused = false;
        // US-28: « Glucides pris » when food was packed or eaten.
        let eaten = self.fuel.eaten_g;
        let packed = !self.fuel.stock.is_empty();
        self.fuel.reset();
        self.mods.carb_intake_g_per_h = 0.0;
        session.finish().map(|mut b| {
            if packed || eaten > 0.0 {
                b.carb_intake_g = Some(eaten);
            }
            b
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::tests::athlete;
    use super::*;

    fn flat(moving: bool) -> Conditions {
        Conditions {
            slope: 0.0,
            altitude_m: 0.0,
            m_tech: 1.0,
            moving,
        }
    }

    fn input(moving: bool, boost: bool, dt: f64) -> StepInput {
        StepInput {
            at: flat(moving),
            boost,
            pos: [0.0, 0.0, 0.0],
            moved_m: 0.0,
            dt,
        }
    }

    #[test]
    fn j_k_clamp_between_z1_and_z5_default_z2() {
        let mut c = ZoneControl::default();
        assert_eq!(c.target, 2);
        c.down();
        assert_eq!(c.target, 1);
        c.down();
        assert_eq!(c.target, 1);
        for _ in 0..10 {
            c.up();
        }
        assert_eq!(c.target, 5);
        c.set(0);
        assert_eq!(c.target, 1);
        c.set(9);
        assert_eq!(c.target, 5);
        assert_eq!(Realiste::new(Engine::new(athlete())).control.target, 2);
    }

    #[test]
    fn boost_is_one_zone_up_capped_and_only_with_souffle() {
        let c = ZoneControl { target: 3 };
        assert_eq!(c.effective(true, false), (4, true));
        assert_eq!(c.effective(false, false), (3, false));
        assert_eq!(c.effective(true, true), (3, false));
        assert_eq!(ZoneControl { target: 5 }.effective(true, false), (5, false));
    }

    /// Before the drift, Z2 is the US-25 reference effort.
    #[test]
    fn z2_without_drift_is_the_reference_effort() {
        let e = Engine::new(athlete());
        let f = effort_for_zone(&e, 2, 0.0, &Modifiers::default());
        assert!((f.vo2r - e.reference_effort().vo2r).abs() < 1e-12);
        assert!((f.vo2r - 0.65).abs() < 1e-12);
    }

    /// The displayed HR sits at the middle of the target zone, whatever the
    /// drift, and the actual zone is the target.
    #[test]
    fn hr_control_law_puts_displayed_hr_at_zone_middle() {
        let e = Engine::new(athlete());
        let mods = Modifiers::default();
        for zone in 1..=4u8 {
            for &t in &[0.0, 1_200.0, 3_600.0, 7_200.0] {
                let state = PhysioState {
                    moving_s: t,
                    ..e.start()
                };
                let f = effort_for_zone(&e, zone, t, &mods);
                let r = e.instant(&state, f, flat(true), &mods);
                let mid = 50.0 + e.zones.middle(usize::from(zone)) * 140.0;
                assert!(
                    (r.hr - mid).abs() < 1e-6,
                    "Z{zone} t {t}: {} vs {mid}",
                    r.hr
                );
                assert_eq!(r.zone, zone, "Z{zone} t {t}");
            }
        }
    }

    /// Converges over a run: stepping the Réaliste for 2 h at Z2, every
    /// frame's displayed HR stays at the middle of Z2.
    #[test]
    fn hr_stays_at_target_over_a_long_run() {
        let mut r = Realiste::new(Engine::new(athlete()));
        let mid = 50.0 + 0.65 * 140.0;
        for k in 0..7_200 {
            let f = r.step(input(true, false, 1.0));
            if k > 0 {
                assert!((f.readout.hr - mid).abs() < 1e-6, "{k}");
            }
            assert_eq!(f.zone, 2);
        }
    }

    #[test]
    fn drift_lowers_speed_at_constant_zone() {
        let e = Engine::new(athlete());
        let mods = Modifiers::default();
        let speed_at = |t: f64| {
            let state = PhysioState {
                moving_s: t,
                ..e.start()
            };
            let f = effort_for_zone(&e, 2, t, &mods);
            (f.vo2r, e.instant(&state, f, flat(true), &mods).speed_mps)
        };
        let (f0, v0) = speed_at(0.0);
        let (f1, v1) = speed_at(900.0);
        let (f2, v2) = speed_at(7_200.0);
        assert_eq!((f0, v0), (f1, v1), "no drift before 15 min");
        assert!(f2 < f0 - 0.05, "{f2} vs {f0}");
        assert!(v2 < v0 * 0.95, "{v2} vs {v0}");
        // A drift scale (US-29 / 30) makes it stronger.
        let strong = Modifiers {
            drift_scale: Some(2.0),
            ..mods
        };
        assert!(effort_for_zone(&e, 2, 7_200.0, &strong).vo2r < f2);
    }

    #[test]
    fn boost_drains_souffle_then_stops_when_empty() {
        let mut r = Realiste::new(Engine::new(athlete()));
        r.control.set(4);
        let first = r.step(input(true, true, 0.1));
        assert!(first.boost_active);
        assert_eq!(first.zone, 5);
        assert!(first.readout.vo2r > 0.9);
        let mut emptied = None;
        for k in 0..20_000 {
            let f = r.step(input(true, true, 0.1));
            if r.state.souffle_empty {
                emptied = Some(k);
                break;
            }
            assert!(f.boost_active);
        }
        assert!(emptied.is_some(), "the Souffle empties under Z5");
        // Emptied: the relance does nothing, the intensity is back to the
        // threshold (Z3 / Z4 boundary).
        let f = r.step(input(true, true, 0.1));
        assert!(!f.boost_active);
        assert_eq!(f.zone, 4);
        assert!(f.readout.vo2r <= r.engine.zones.bounds[3] + 1e-12);
        // Without relance at Z3, nothing drains, it refills.
        let mut r = Realiste::new(Engine::new(athlete()));
        r.control.set(3);
        r.step(input(true, false, 60.0));
        assert_eq!(r.state.souffle, 1.0);
        // Relance from Z3 is Z4 (0,85 at most): it does not drain either.
        r.step(input(true, true, 60.0));
        assert_eq!(r.state.souffle, 1.0);
    }

    #[test]
    fn pause_freezes_everything() {
        let mut r = Realiste::new(Engine::new(athlete()));
        r.control.set(5);
        for _ in 0..1_200 {
            let mut i = input(true, false, 1.0);
            i.moved_m = 3.0;
            r.step(i);
        }
        let state = r.state;
        let session = r.session.clone();
        r.toggle_pause();
        for _ in 0..600 {
            let mut i = input(true, true, 1.0);
            i.moved_m = 3.0;
            i.pos = [100.0, 100.0, 50.0];
            let f = r.step(i);
            assert_eq!(f.readout.speed_mps, 0.0);
            assert!(!f.boost_active);
        }
        assert_eq!(r.state, state, "glycogen, drift clock, Souffle, recovery");
        assert_eq!(r.session, session, "time, distance, crumbs");
        r.toggle_pause();
        r.step(input(true, false, 1.0));
        assert!(r.state.elapsed_s > state.elapsed_s);
    }

    #[test]
    fn standing_recovers_and_glycogen_never_rises() {
        let mut r = Realiste::new(Engine::new(athlete()));
        r.control.set(4);
        r.step(input(true, false, 600.0));
        let g = r.state.glycogen_g;
        let mut last = None;
        for _ in 0..61 {
            last = Some(r.step(input(false, false, 1.0)));
        }
        let f = last.unwrap();
        assert!(f.readout.vo2r < 1e-9);
        assert!(r.state.glycogen_g <= g);
        assert_eq!(r.session.moving_s, 600.0);
        assert!((r.session.total_s - 661.0).abs() < 1e-9);
    }

    #[test]
    fn bilan_distance_elevation_zones_and_glycogen() {
        let mut r = Realiste::new(Engine::new(athlete()));
        // 100 s up a 20 m climb at 2 m/s, a 30 s stop, then 100 s down 30 m (a pause in between).
        let mut x = 0.0;
        let mut h = 1_000.0;
        for k in 0..100 {
            x += 2.0;
            h += 0.2;
            r.control.set(if k < 50 { 2 } else { 3 });
            r.step(StepInput {
                at: flat(true),
                boost: false,
                pos: [x, 0.0, h],
                moved_m: 2.0,
                dt: 1.0,
            });
        }
        for _ in 0..30 {
            r.step(StepInput {
                at: flat(false),
                boost: false,
                pos: [x, 0.0, h],
                moved_m: 0.0,
                dt: 1.0,
            });
        }
        r.toggle_pause();
        for _ in 0..50 {
            r.step(input(true, false, 1.0));
        }
        r.toggle_pause();
        for _ in 0..100 {
            x += 2.0;
            h -= 0.3;
            r.step(StepInput {
                at: flat(true),
                boost: false,
                pos: [x, 0.0, h],
                moved_m: 2.0,
                dt: 1.0,
            });
        }
        let g_end = r.state.glycogen_g;
        let bilan = r.finish().expect("bilan");
        assert!((bilan.moving_s - 200.0).abs() < 1e-9);
        assert!((bilan.total_s - 230.0).abs() < 1e-9, "pause excluded");
        assert!((bilan.distance_m - 400.0).abs() < 1e-9);
        // +19,8 m up (from the first height), −30 m down: the US-11 rule.
        assert!((bilan.ascent_m - 19.8).abs() < 1e-6, "{}", bilan.ascent_m);
        assert!((bilan.descent_m - 30.0).abs() < 1e-6, "{}", bilan.descent_m);
        let sum: f64 = bilan.zone_s.iter().sum();
        assert!((sum - bilan.moving_s).abs() < 1e-9);
        assert!(bilan.zone_s[2] > 40.0 && bilan.zone_s[3] > 40.0);
        assert!((bilan.glycogen_end_g - g_end).abs() < 1e-12);
        assert!((bilan.glycogen_used_g - (540.0 - g_end)).abs() < 1e-9);
        assert!(bilan.glycogen_used_g > 0.0);
        assert!((bilan.avg_pace_s_per_km.unwrap() - 500.0).abs() < 1e-9);
        // Breadcrumb every 10 m, the last point included.
        assert!(bilan.crumbs.len() >= 40 && bilan.crumbs.len() <= 42);
        assert!((bilan.crumbs.last().unwrap().d - 400.0).abs() < 1e-9);
        assert!(bilan
            .crumbs
            .windows(2)
            .all(|w| w[1].d > w[0].d && w[1].t >= w[0].t));
        assert!(bilan.carb_intake_g.is_none() && bilan.water_l.is_none());
        // The next session starts rested.
        assert_eq!(r.state.glycogen_g, 540.0);
        assert_eq!(r.session.moving_s, 0.0);
        assert!(r.finish().is_none(), "empty session, no bilan");
    }

    #[test]
    fn small_height_noise_is_not_counted() {
        let mut s = Session::new(540.0);
        for k in 0..1_000 {
            let h = 1_000.0 + if k % 2 == 0 { 2.0 } else { -2.0 };
            s.record(1.0, 1.0, [k as f64, 0.0, h], true, 2, 540.0);
        }
        assert_eq!(s.ascent_m, 0.0);
        assert_eq!(s.descent_m, 0.0);
    }

    /// The streaming D+ / D− equals the US-11 `elevation_gain` of the same
    /// heights after every point.
    #[test]
    fn elevation_matches_the_track_rule() {
        let heights: Vec<f64> = (0..400)
            .map(|k| {
                let k = f64::from(k);
                1_000.0 + 30.0 * (k / 37.0).sin() + 4.0 * (k * 1.7).sin() + 0.05 * k
            })
            .collect();
        let mut s = Session::new(540.0);
        for (k, &h) in heights.iter().enumerate() {
            s.record(1.0, 1.0, [k as f64, 0.0, h], true, 2, 540.0);
            let (up, down) = crate::elevation_gain(&heights[..=k], ELEVATION_NOISE_M);
            assert!((s.ascent_m - up).abs() < 1e-9, "{k}");
            assert!((s.descent_m - down).abs() < 1e-9, "{k}");
        }
    }

    #[test]
    fn breadcrumb_is_capped_by_decimation() {
        let mut s = Session::new(540.0);
        let n = MAX_CRUMBS * 3;
        for k in 0..n {
            s.record(1.0, 10.0, [k as f64 * 10.0, 0.0, 0.0], true, 2, 540.0);
        }
        assert!(s.crumbs.len() <= MAX_CRUMBS);
        assert!(s.crumbs.len() > MAX_CRUMBS / 4);
        assert!(s.crumbs.windows(2).all(|w| w[1].d > w[0].d));
        assert_eq!(s.crumbs[0].d, 10.0);
    }

    fn z2_run(r: &mut Realiste, seconds: u32, moving: bool) {
        for _ in 0..seconds {
            r.step(input(moving, false, 1.0));
        }
    }

    /// US-28: without food, the glycogen curve is the US-26 one bit for
    /// bit (same state as a Realiste whose fuel never existed).
    #[test]
    fn empty_sac_is_bit_for_bit_neutral() {
        let mut fed = Realiste::new(Engine::new(athlete()));
        fed.fuel.load(&super::super::sac::Sac::default());
        let e = Engine::new(athlete());
        let mut state = e.start();
        let mods = Modifiers::default();
        for k in 0..7_200 {
            let f = fed.step(input(k % 600 < 500, false, 1.0));
            let effort = effort_for_zone(&e, 2, state.moving_s, &mods);
            let r = e.step(&mut state, effort, flat(k % 600 < 500), &mods, 1.0);
            assert_eq!(f.readout, r, "{k}");
        }
        assert_eq!(fed.state, state);
        assert_eq!(fed.mods.carb_intake_g_per_h, 0.0);
    }

    #[test]
    fn food_keeps_more_glycogen_never_above_g0_never_rising() {
        use super::super::sac::{CarbKind, Sac};
        let mut plain = Realiste::new(Engine::new(athlete()));
        let mut fed = Realiste::new(Engine::new(athlete()));
        fed.fuel.load(&Sac::default());
        let a = &fed.engine.params.alimentation;
        for _ in 0..5 {
            fed.fuel.eat_grams(a, 25.0, CarbKind::GlucoseFructose);
        }
        // Rising check: never above the previous value, never above G₀.
        let mut last = fed.state.glycogen_g;
        for _ in 0..7_200 {
            plain.step(input(true, false, 1.0));
            fed.step(input(true, false, 1.0));
            assert!(fed.state.glycogen_g <= last + 1e-12);
            assert!(fed.state.glycogen_g <= 540.0);
            last = fed.state.glycogen_g;
        }
        let gain = fed.state.glycogen_g - plain.state.glycogen_g;
        assert!(gain > 100.0, "2 h at Z2 with 125 g eaten: {gain}");
        assert!(
            gain <= fed.fuel.absorbed_g + 1e-6,
            "spared at most absorbed"
        );
        // Standing with food still in the pool: no climb.
        let mut stand = Realiste::new(Engine::new(athlete()));
        z2_run(&mut stand, 600, true);
        let a = &stand.engine.params.alimentation;
        for _ in 0..4 {
            stand.fuel.eat_grams(a, 40.0, CarbKind::Glucose);
        }
        let g = stand.state.glycogen_g;
        z2_run(&mut stand, 3_600, false);
        assert!(stand.fuel.absorbed_g > 30.0);
        assert!(stand.state.glycogen_g <= g);
    }

    #[test]
    fn bilan_reports_carbs_taken() {
        use super::super::sac::{Article, CarbKind, Sac};
        let mut r = Realiste::new(Engine::new(athlete()));
        r.fuel.load(&Sac {
            articles: vec![Article {
                nom: "Gel".into(),
                glucides_g_par_portion: 25.0,
                kind: CarbKind::GlucoseFructose,
                masse_g_par_portion: 32.0,
                quantite: 4,
            }],
            ..Sac::default()
        });
        let a = r.engine.params.alimentation.clone();
        for _ in 0..3 {
            r.fuel.eat(&a, 0).unwrap();
        }
        z2_run(&mut r, 1_200, true);
        // Paused: the pool does not move.
        r.toggle_pause();
        let pending = r.fuel.pending_g();
        z2_run(&mut r, 600, true);
        assert_eq!(r.fuel.pending_g(), pending);
        r.toggle_pause();
        let b = r.finish().unwrap();
        assert_eq!(b.carb_intake_g, Some(75.0));
        // The next session: full stock, nothing taken yet.
        assert_eq!(r.fuel.stock[0].left, 4);
        assert_eq!(r.fuel.eaten_g, 0.0);
        z2_run(&mut r, 60, true);
        assert_eq!(r.finish().unwrap().carb_intake_g, Some(0.0));
    }

    /// The per-frame step stays well under 0,1 ms and does not allocate
    /// beyond the amortised breadcrumb pushes.
    #[test]
    fn step_is_cheap() {
        let mut r = Realiste::new(Engine::new(athlete()));
        let n = 100_000;
        let start = std::time::Instant::now();
        for k in 0..n {
            let mut i = input(true, k % 7 == 0, 1.0 / 60.0);
            i.moved_m = 0.05;
            i.pos = [k as f64 * 0.05, 0.0, 1_000.0];
            std::hint::black_box(r.step(i));
        }
        let per = start.elapsed().as_secs_f64() / f64::from(n);
        assert!(per < 1e-4, "{per} s per step");
    }
}
