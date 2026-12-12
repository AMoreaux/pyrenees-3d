//! The US-25 engine: for an intensity, a slope, an altitude, a technicity
//! and an elapsed time, a speed, a heart rate, a zone and the state of the
//! glycogen. Pure, SI units, no allocation in [`Engine::step`].
//!
//! Formulas (sources in `modele-physio.v1.json`, `notes`):
//! * cost of transport, J·kg⁻¹·m⁻¹: Minetti et al. 2002,
//!   `Cr(i) = 155,4 i⁵ − 30,4 i⁴ − 43,3 i³ + 46,3 i² + 19,5 i + 3,6`,
//!   `Cw(i) = 280,5 i⁵ − 58,7 i⁴ − 76,8 i³ + 51,9 i² + 19,6 i + 2,5`;
//! * `VO2_cible = VO2_repos + f × (VO2max_alt − VO2_repos)`, VO2_repos 3,5;
//! * `VO2max_alt = VO2max × (1 − 0,063 × h / 1 000)` (Wehrlin and Hallén 2006);
//! * `Ė = VO2_cible × 20,9 / 60` (W/kg), `v = Ė / (C(i) × m_tech)`;
//! * `FC = FC_repos + %VO2R × (FCmax − FC_repos)` (Swain and Leutholtz 1997).

use super::params::{Params, Poly5};
use crate::trails::Difficulty;

/// Walk or run (Minetti's two polynomials).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaitKind {
    Walk,
    Run,
}

impl GaitKind {
    pub fn label(self) -> &'static str {
        match self {
            GaitKind::Walk => "marche",
            GaitKind::Run => "course",
        }
    }
}

/// Horner, coefficients highest degree first.
pub fn poly(c: &Poly5, i: f64) -> f64 {
    c.iter().fold(0.0, |acc, &a| acc * i + a)
}

/// Derivative of [`poly`].
pub fn poly_slope(c: &Poly5, i: f64) -> f64 {
    let mut acc = 0.0;
    for (k, &a) in c.iter().take(5).enumerate() {
        acc = acc * i + a * (5 - k) as f64;
    }
    acc
}

/// A cost of transport and whether the slope left Minetti's domain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    /// J·kg⁻¹·m⁻¹.
    pub c: f64,
    pub out_of_domain: bool,
}

/// Cost at slope `i` (fraction). Out of [−0,45 ; +0,45] (hypothesis):
/// linear extrapolation along the tangent above, `C(−0,45)` below.
pub fn cost(p: &Params, gait: GaitKind, i: f64) -> Cost {
    let c = match gait {
        GaitKind::Run => &p.minetti.run,
        GaitKind::Walk => &p.minetti.walk,
    };
    let [lo, hi] = p.minetti.domain;
    let (value, out) = if i > hi {
        (poly(c, hi) + poly_slope(c, hi) * (i - hi), true)
    } else if i < lo {
        (poly(c, lo), true)
    } else {
        (poly(c, i), false)
    };
    Cost {
        c: value.max(0.1),
        out_of_domain: out,
    }
}

/// VO2max at altitude `h` (m), and whether `h` is beyond the validated
/// range (2 800 m): `VO2max × (1 − 0,063 × h / 1 000)`, no acclimatisation.
pub fn vo2max_at(p: &Params, vo2max: f64, h: f64) -> (f64, bool) {
    let h = h.max(0.0);
    let ratio = (1.0 - p.altitude.decline_per_1000_m * h / 1_000.0).max(0.05);
    (vo2max * ratio, h > p.altitude.validated_max_m)
}

/// `VO2_repos + f × (VO2max_alt − VO2_repos)`, ml·kg⁻¹·min⁻¹.
pub fn vo2_target(p: &Params, f: f64, vo2max_alt: f64) -> f64 {
    p.vo2_rest_ml_kg_min + f * (vo2max_alt - p.vo2_rest_ml_kg_min)
}

/// Metabolic power per kg of body mass, W/kg: `VO2 × 20,9 / 60`.
pub fn power_w_per_kg(p: &Params, vo2: f64) -> f64 {
    vo2 * p.o2_energy_kj_per_l / 60.0
}

/// Inverse of [`power_w_per_kg`] and [`vo2_target`] on the flat at sea
/// level, running: the share of VO2R that holds `v` m/s. Converts a
/// threshold pace into a Z3 / Z4 boundary.
pub fn vo2r_for_flat_speed(p: &Params, vo2max: f64, v: f64) -> f64 {
    let c = cost(p, GaitKind::Run, 0.0).c;
    let vo2 = v * c * 60.0 / p.o2_energy_kj_per_l;
    (vo2 - p.vo2_rest_ml_kg_min) / (vo2max - p.vo2_rest_ml_kg_min).max(1e-6)
}

/// Gait from the walking speed (hypothesis): walk at most 2,0 m/s, else
/// run; with a previous gait, ±0,1 m/s of hysteresis.
pub fn choose_gait(p: &Params, v_walk: f64, previous: Option<GaitKind>) -> GaitKind {
    let (lim, h) = (p.gait.walk_max_mps, p.gait.hysteresis_mps);
    let walk = match previous {
        Some(GaitKind::Walk) => v_walk <= lim + h,
        Some(GaitKind::Run) => v_walk < lim - h,
        None => v_walk <= lim,
    };
    if walk {
        GaitKind::Walk
    } else {
        GaitKind::Run
    }
}

/// Speed for a metabolic power.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub v: f64,
    pub gait: GaitKind,
    pub out_of_domain: bool,
    /// Held by the descent cap `5 m/s / m_tech`.
    pub capped: bool,
}

/// `v = Ė / (C(i) × m_tech)`, the gait rule, the descent cap.
/// `e` is the power per kg carried (body + load), W/kg.
pub fn speed_for_power(
    p: &Params,
    e: f64,
    slope: f64,
    m_tech: f64,
    previous: Option<GaitKind>,
) -> Speed {
    speed_for_power_with(p, e, slope, m_tech, previous, false, None)
}

/// [`speed_for_power`] with the US-34 gear limits: `walk_only` forces the
/// walking gait (« pas de course en crampons ») and `v_max` replaces the
/// descent cap `5 m/s / m_tech` (1,2 m/s in crampons, 0,6 m/s without the
/// gear), uphill as downhill. `(false, None)`: exactly [`speed_for_power`].
pub fn speed_for_power_with(
    p: &Params,
    e: f64,
    slope: f64,
    m_tech: f64,
    previous: Option<GaitKind>,
    walk_only: bool,
    v_max: Option<f64>,
) -> Speed {
    let m_tech = m_tech.max(0.5);
    let walk = cost(p, GaitKind::Walk, slope);
    let gait = if walk_only {
        GaitKind::Walk
    } else {
        choose_gait(p, e / (walk.c * m_tech), previous)
    };
    let c = match gait {
        GaitKind::Walk => walk,
        GaitKind::Run => cost(p, GaitKind::Run, slope),
    };
    let v = e / (c.c * m_tech);
    let cap = v_max.unwrap_or(p.descent_cap_mps / m_tech);
    Speed {
        v: v.min(cap),
        gait,
        out_of_domain: c.out_of_domain,
        capped: v > cap,
    }
}

/// Surface under the runner (malus added to `m_tech`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Normal,
    Gravel,
    Rock,
    Scree,
    Snow,
    Glacier,
}

impl Surface {
    pub fn key(self) -> Option<&'static str> {
        match self {
            Surface::Normal => None,
            Surface::Gravel => Some("gravel"),
            Surface::Rock => Some("rock"),
            Surface::Scree => Some("scree"),
            Surface::Snow => Some("snow"),
            Surface::Glacier => Some("glacier"),
        }
    }

    /// French label for the HUD.
    pub fn label(self) -> Option<&'static str> {
        match self {
            Surface::Normal => None,
            Surface::Gravel => Some("gravier"),
            Surface::Rock => Some("rocher"),
            Surface::Scree => Some("éboulis"),
            Surface::Snow => Some("neige"),
            Surface::Glacier => Some("glacier"),
        }
    }
}

/// `m_tech` (hypothesis): the sac_scale factor of the trail (`None` off
/// trail) plus the surface malus.
pub fn m_tech(p: &Params, trail: Option<Difficulty>, surface: Surface) -> f64 {
    let t = &p.technicity;
    let base = match trail {
        None => t.off_trail,
        Some(d) => d
            .grade()
            .and_then(|g| t.sac.get(g).copied())
            .unwrap_or(t.unrated),
    };
    base + surface
        .key()
        .and_then(|k| t.surface.get(k).copied())
        .unwrap_or(0.0)
}

/// The five heart-rate zones, bounds as shares of the HR reserve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zones {
    pub bounds: [f64; 6],
}

impl Zones {
    /// 10 % slices of the reserve (`zones_fcr`); a threshold replaces the
    /// Z3 / Z4 boundary, bounded to keep five zones.
    pub fn new(p: &Params, threshold_fcr: Option<f64>) -> Self {
        let mut bounds = p.zones_fcr;
        if let Some(t) = threshold_fcr.filter(|t| t.is_finite()) {
            let [lo, hi] = p.threshold_bounds_fcr;
            bounds[3] = t.clamp(lo, hi);
        }
        Self { bounds }
    }

    /// 1 … 5, 0 under Z1.
    pub fn zone(&self, fcr: f64) -> u8 {
        if fcr < self.bounds[0] {
            return 0;
        }
        (1..=5)
            .find(|&z| fcr < self.bounds[z])
            .map_or(5, |z| z as u8)
    }

    pub fn middle(&self, zone: usize) -> f64 {
        let z = zone.clamp(1, 5);
        0.5 * (self.bounds[z - 1] + self.bounds[z])
    }
}

/// HR drift factor after `t` s of exercise (hypothesis): 0 before 15 min,
/// then +5 % per 100 min.
pub fn drift(p: &Params, t: f64) -> f64 {
    ((t - p.drift.delay_s).max(0.0) / 6_000.0) * p.drift.per_100_min
}

/// Share of carbohydrates at `x` = VO2 / VO2max_alt (crossover, hypothesis
/// to confirm): linear interpolation between the anchors.
pub fn f_cho(p: &Params, x: f64) -> f64 {
    let a = &p.glycogen.crossover.anchors_vo2max;
    let f = &p.glycogen.crossover.f_cho;
    if x <= a[0] {
        return f[0];
    }
    for k in 1..a.len() {
        if x <= a[k] {
            let t = (x - a[k - 1]) / (a[k] - a[k - 1]);
            return f[k - 1] + t * (f[k] - f[k - 1]);
        }
    }
    f[f.len() - 1]
}

/// Intensity cap from the reserves (hypothesis): none above 25 % of G₀,
/// then linear down to 50 % VO2R at 0 %.
pub fn low_reserve_cap(p: &Params, g_frac: f64) -> f64 {
    let from = p.glycogen.low_reserve_from;
    if g_frac >= from {
        return 1.0;
    }
    let low = p.glycogen.low_reserve_cap_vo2r;
    low + (1.0 - low) * (g_frac.max(0.0) / from)
}

/// Intensity cap from the fluid deficit (US-29, hypothesis): none up to
/// 2 % of body mass (`seuil_deshydratation`), then 3 % of VO2R less per
/// extra point (`plafond_par_point_vo2r`), linear (−3 % → 0,97; −4 % →
/// 0,94). `deficit` is a share of body mass (0,024 = −2,4 %).
pub fn dehydration_cap(p: &Params, deficit: f64) -> f64 {
    let h = &p.hydratation;
    let extra_points = ((deficit - h.seuil_deshydratation) * 100.0).max(0.0);
    (1.0 - h.plafond_par_point_vo2r * extra_points).clamp(0.0, 1.0)
}

/// Time to empty the Souffle at 100 % VO2R at altitude `h`, s.
pub fn souffle_duration_s(p: &Params, h: f64) -> f64 {
    let s = &p.souffle;
    s.full_effort_s * (1.0 - s.reduction_per_1000_m * h.max(0.0) / 1_000.0).max(0.1)
}

/// The profile as the engine needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Athlete {
    pub mass_kg: f64,
    /// Measured on the plain (0 m), ml·kg⁻¹·min⁻¹.
    pub vo2max: f64,
    pub hr_max: f64,
    pub hr_rest: f64,
    /// Z3 / Z4 boundary from the threshold, share of the HR reserve.
    pub threshold_fcr: Option<f64>,
    /// Starting glycogen G₀, g.
    pub glycogen0_g: f64,
}

/// Effort asked (US-26 hook). In US-25 it is always [`Effort::reference`],
/// the middle of Z2; US-26 will drive it with J / K and Maj.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effort {
    /// Share of VO2R.
    pub vo2r: f64,
}

/// External modifiers: extension points for US-28 to US-31. All neutral in
/// US-25; nothing reads `ambient_c` or `wind_mps` yet. US-29 fills
/// `fluid_deficit` (the dehydration cap) and `carried_kg` (the Sac's live
/// mass) from [`super::session::Realiste::mods_now`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modifiers {
    /// US-28: carbohydrates absorbed, g/h, spared 1 for 1 (0 for now).
    pub carb_intake_g_per_h: f64,
    /// US-31: carried mass (sac, clothing), kg; Minetti's cost applies per
    /// kg of body + load (0 for now).
    pub carried_kg: f64,
    /// US-29: fluid deficit, share of body mass (`None`: no hydration
    /// model, no cap; `Some(d)`: [`dehydration_cap`]).
    pub fluid_deficit: Option<f64>,
    /// US-30: ambient temperature, °C (none for now).
    pub ambient_c: Option<f64>,
    /// US-30: wind, m/s (none for now; no aerodynamic effect in v1).
    pub wind_mps: Option<f64>,
    /// US-29 / US-30: multiplies the drift term (none = × 1).
    pub drift_scale: Option<f64>,
    /// US-31: multiplies the Souffle's recharge rate (none = × 1). Set to
    /// `1 − souffle_recharge_froid` (0,70) in the thermal state « Froid »
    /// by [`super::session::Realiste::mods_now`]; HR and the intensity cap
    /// are untouched (page US-31).
    pub souffle_refill_scale: Option<f64>,
    /// US-34: speed cap of the gear matrix, m/s (`None`: the US-25 descent
    /// cap). Replaces the descent cap when set.
    pub v_max_mps: Option<f64>,
    /// US-34: the walking gait is forced (crampons on).
    pub walk_only: bool,
}

/// Where the runner is, this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conditions {
    /// tan of the slope along the movement.
    pub slope: f64,
    pub altitude_m: f64,
    pub m_tech: f64,
    /// Direction keys held (false: the runner stands and recovers).
    pub moving: bool,
}

/// What limits the intensity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    LowReserve,
    /// US-29: fluid deficit beyond −2 % of body mass.
    Dehydration,
    Souffle,
}

/// Physiological state carried from frame to frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysioState {
    pub elapsed_s: f64,
    /// Exercise time (drift).
    pub moving_s: f64,
    pub glycogen_g: f64,
    /// Souffle, 0 … 1.
    pub souffle: f64,
    /// Emptied: intensity at the threshold until `release_at`.
    pub souffle_empty: bool,
    pub gait: Option<GaitKind>,
    /// Intensity of the last step, share of VO2R.
    pub vo2r: f64,
    /// Standing: intensity when it stopped, and seconds since.
    pub stopped: Option<(f64, f64)>,
}

/// One instant of the engine. `Copy`, built without allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readout {
    /// 0 when standing.
    pub speed_mps: f64,
    pub gait: GaitKind,
    /// Effective intensity, share of VO2R.
    pub vo2r: f64,
    pub vo2: f64,
    pub vo2max_alt: f64,
    /// VO2max_alt / VO2max.
    pub vo2max_ratio: f64,
    pub altitude_extrapolated: bool,
    pub slope_out_of_domain: bool,
    pub descent_capped: bool,
    /// HR of the model, without drift.
    pub hr_model: f64,
    /// Displayed HR, with drift, at most HRmax.
    pub hr: f64,
    pub drift: f64,
    pub zone: u8,
    pub glycogen_g: f64,
    pub glycogen_frac: f64,
    pub refuel_needed: bool,
    pub souffle: f64,
    pub limit: Option<Limit>,
    pub m_tech: f64,
    /// Whole-body metabolic power, W.
    pub power_w: f64,
}

/// The engine for one athlete.
#[derive(Clone, Copy, Debug)]
pub struct Engine {
    pub params: &'static Params,
    pub athlete: Athlete,
    pub zones: Zones,
}

impl Engine {
    pub fn new(athlete: Athlete) -> Self {
        Self::with_params(Params::v1(), athlete)
    }

    pub fn with_params(params: &'static Params, athlete: Athlete) -> Self {
        Self {
            params,
            athlete,
            zones: Zones::new(params, athlete.threshold_fcr),
        }
    }

    /// Middle of Z2 (0,65 VO2R).
    pub fn reference_effort(&self) -> Effort {
        Effort {
            vo2r: self.zones.middle(self.params.reference_zone),
        }
    }

    pub fn start(&self) -> PhysioState {
        PhysioState {
            elapsed_s: 0.0,
            moving_s: 0.0,
            glycogen_g: self.athlete.glycogen0_g,
            souffle: 1.0,
            souffle_empty: false,
            gait: None,
            vo2r: 0.0,
            stopped: None,
        }
    }

    /// Speed for an absolute VO2 target (ml·kg⁻¹·min⁻¹), body mass only.
    pub fn speed_for_vo2(
        &self,
        vo2: f64,
        slope: f64,
        m_tech: f64,
        previous: Option<GaitKind>,
    ) -> Speed {
        speed_for_power(
            self.params,
            power_w_per_kg(self.params, vo2),
            slope,
            m_tech,
            previous,
        )
    }

    /// Speed at share `f` of VO2R, at altitude `h`.
    pub fn speed_at(&self, f: f64, slope: f64, h: f64, m_tech: f64) -> Speed {
        let (alt, _) = vo2max_at(self.params, self.athlete.vo2max, h);
        self.speed_for_vo2(vo2_target(self.params, f, alt), slope, m_tech, None)
    }

    /// Displayed HR at share `fcr` of the reserve, with a drift factor.
    pub fn hr(&self, fcr: f64, drift: f64) -> (f64, f64) {
        let a = &self.athlete;
        let model = a.hr_rest + fcr * (a.hr_max - a.hr_rest);
        (model, (model * (1.0 + drift)).min(a.hr_max))
    }

    /// Glycogen used per second at share `f` of VO2R and altitude `h`, g/s.
    pub fn glycogen_rate(&self, f: f64, h: f64) -> f64 {
        let p = self.params;
        let (alt, _) = vo2max_at(p, self.athlete.vo2max, h);
        let vo2 = vo2_target(p, f, alt);
        let watts = power_w_per_kg(p, vo2) * self.athlete.mass_kg;
        watts * f_cho(p, vo2 / alt) / (p.glycogen.carb_energy_kj_per_g * 1_000.0)
    }

    /// Time at constant `f` until « Ravitaillement nécessaire », s.
    pub fn reserve_s(&self, f: f64, h: f64) -> f64 {
        let usable = self.athlete.glycogen0_g * (1.0 - self.params.glycogen.refuel_at);
        usable / self.glycogen_rate(f, h).max(1e-9)
    }

    /// The instant for `state` (pure: nothing advances).
    pub fn instant(
        &self,
        state: &PhysioState,
        effort: Effort,
        at: Conditions,
        mods: &Modifiers,
    ) -> Readout {
        let p = self.params;
        let a = &self.athlete;
        let (alt, extrapolated) = vo2max_at(p, a.vo2max, at.altitude_m);
        let g_frac = if a.glycogen0_g > 0.0 {
            (state.glycogen_g / a.glycogen0_g).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut limit = None;
        let f = if at.moving {
            let mut f = effort.vo2r.clamp(0.0, 1.0);
            let cap = low_reserve_cap(p, g_frac);
            if f > cap {
                f = cap;
                limit = Some(Limit::LowReserve);
            }
            if let Some(deficit) = mods.fluid_deficit {
                let cap = dehydration_cap(p, deficit);
                if f > cap {
                    f = cap;
                    limit = Some(Limit::Dehydration);
                }
            }
            let threshold = self.zones.bounds[3];
            if state.souffle_empty && f > threshold {
                f = threshold;
                limit = Some(Limit::Souffle);
            }
            f
        } else {
            match state.stopped {
                Some((f0, t)) => f0 * (1.0 - t / p.recovery_s).max(0.0),
                None => state.vo2r,
            }
        };
        let vo2 = vo2_target(p, f, alt);
        let e = power_w_per_kg(p, vo2);
        let speed = if at.moving {
            let body = a.mass_kg.max(1.0);
            let load = body / (body + mods.carried_kg.max(0.0));
            speed_for_power_with(
                p,
                e * load,
                at.slope,
                at.m_tech,
                state.gait,
                mods.walk_only,
                mods.v_max_mps,
            )
        } else {
            Speed {
                v: 0.0,
                gait: state.gait.unwrap_or(GaitKind::Walk),
                out_of_domain: false,
                capped: false,
            }
        };
        let d = drift(p, state.moving_s) * mods.drift_scale.unwrap_or(1.0);
        let (hr_model, hr) = self.hr(f, d);
        let fcr = (hr - a.hr_rest) / (a.hr_max - a.hr_rest).max(1.0);
        Readout {
            speed_mps: speed.v,
            gait: speed.gait,
            vo2r: f,
            vo2,
            vo2max_alt: alt,
            vo2max_ratio: alt / a.vo2max.max(1e-9),
            altitude_extrapolated: extrapolated,
            slope_out_of_domain: speed.out_of_domain,
            descent_capped: speed.capped,
            hr_model,
            hr,
            drift: d,
            zone: self.zones.zone(fcr + 1e-9),
            glycogen_g: state.glycogen_g,
            glycogen_frac: g_frac,
            refuel_needed: g_frac <= p.glycogen.refuel_at,
            souffle: state.souffle,
            limit,
            m_tech: at.m_tech,
            power_w: e * a.mass_kg,
        }
    }

    /// Advances `state` by `dt` s after `r` (glycogen, Souffle, clocks,
    /// recovery).
    pub fn advance(
        &self,
        state: &mut PhysioState,
        r: &Readout,
        at: Conditions,
        mods: &Modifiers,
        dt: f64,
    ) {
        if !(dt > 0.0 && dt.is_finite()) {
            return;
        }
        let p = self.params;
        state.elapsed_s += dt;
        if at.moving {
            state.moving_s += dt;
            state.stopped = None;
            state.gait = Some(r.gait);
        } else {
            let (f0, t) = state.stopped.unwrap_or((state.vo2r, 0.0));
            state.stopped = Some((f0, t + dt));
        }
        state.vo2r = r.vo2r;
        // Glycogen: P × f_CHO / 17 kJ/g, intake spared 1 for 1; it never
        // goes back up.
        let used = r.power_w * f_cho(p, r.vo2 / r.vo2max_alt.max(1e-9))
            / (p.glycogen.carb_energy_kj_per_g * 1_000.0)
            * dt;
        let spared = mods.carb_intake_g_per_h.max(0.0) * dt / 3_600.0;
        state.glycogen_g = (state.glycogen_g - (used - spared).max(0.0)).max(0.0);
        // Souffle.
        let s = &p.souffle;
        if r.vo2r > s.drain_above_vo2r {
            let excess = (r.vo2r - s.drain_above_vo2r) / (1.0 - s.drain_above_vo2r);
            state.souffle -= excess * dt / souffle_duration_s(p, at.altitude_m);
        } else {
            match mods.souffle_refill_scale {
                None => state.souffle += dt / s.refill_s,
                // US-31 « Vous avez froid »: recharging slower.
                Some(k) => state.souffle += dt / s.refill_s * k.max(0.0),
            }
        }
        state.souffle = state.souffle.clamp(0.0, 1.0);
        if state.souffle <= 0.0 {
            state.souffle_empty = true;
        } else if state.souffle_empty && state.souffle >= s.release_at {
            state.souffle_empty = false;
        }
    }

    /// One frame: the instant, then the state advanced by `dt`.
    pub fn step(
        &self,
        state: &mut PhysioState,
        effort: Effort,
        at: Conditions,
        mods: &Modifiers,
        dt: f64,
    ) -> Readout {
        let r = self.instant(state, effort, at, mods);
        self.advance(state, &r, at, mods, dt);
        r
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn athlete() -> Athlete {
        Athlete {
            mass_kg: 70.0,
            vo2max: 50.0,
            hr_max: 190.0,
            hr_rest: 50.0,
            threshold_fcr: None,
            glycogen0_g: 540.0,
        }
    }

    fn p() -> &'static Params {
        Params::v1()
    }

    fn flat(alt: f64, moving: bool) -> Conditions {
        Conditions {
            slope: 0.0,
            altitude_m: alt,
            m_tech: 1.0,
            moving,
        }
    }

    #[test]
    fn minetti_at_zero_3_6_run_2_5_walk() {
        assert!((cost(p(), GaitKind::Run, 0.0).c - 3.6).abs() < 1e-12);
        assert!((cost(p(), GaitKind::Walk, 0.0).c - 2.5).abs() < 1e-12);
        // Cw(0,2) = 7,877 ; Cr(0,1) = 5,968.
        assert!((cost(p(), GaitKind::Walk, 0.2).c - 7.8774).abs() < 1e-3);
        assert!((cost(p(), GaitKind::Run, 0.1).c - 5.9682).abs() < 1e-3);
    }

    #[test]
    fn minetti_domain_edges_extrapolate_up_and_clamp_down() {
        for gait in [GaitKind::Run, GaitKind::Walk] {
            let edge = cost(p(), gait, 0.45);
            assert!(!edge.out_of_domain);
            let c = match gait {
                GaitKind::Run => &p().minetti.run,
                GaitKind::Walk => &p().minetti.walk,
            };
            let up = cost(p(), gait, 0.55);
            assert!(up.out_of_domain);
            let expected = poly(c, 0.45) + poly_slope(c, 0.45) * 0.10;
            assert!((up.c - expected).abs() < 1e-9, "{gait:?}");
            assert!(up.c > edge.c);
            // Continuous at the edge.
            assert!((cost(p(), gait, 0.450_001).c - edge.c).abs() < 1e-3);
            let down = cost(p(), gait, -0.7);
            assert!(down.out_of_domain);
            assert!((down.c - poly(c, -0.45)).abs() < 1e-12);
            assert!(!cost(p(), gait, -0.45).out_of_domain);
            // Numerical derivative check.
            let h = 1e-6;
            let num = (poly(c, 0.3 + h) - poly(c, 0.3 - h)) / (2.0 * h);
            assert!((num - poly_slope(c, 0.3)).abs() < 1e-4);
        }
        // Cr(−0,45) ≈ 4,03 J/kg/m.
        assert!((cost(p(), GaitKind::Run, -0.9).c - 4.032).abs() < 0.01);
    }

    /// Page control values: VO2max 50 at 2 000 m, VO2_cible = 0,70 ×
    /// VO2max_alt (30,59) → 2,96 m/s running on the flat, 1,35 m/s walking
    /// at +20 %.
    #[test]
    fn control_values_2_96_flat_run_1_35_walk_at_20_percent() {
        let e = Engine::new(athlete());
        let (alt, extrapolated) = vo2max_at(p(), 50.0, 2_000.0);
        assert!((alt - 43.7).abs() < 1e-9 && !extrapolated);
        let vo2 = 0.70 * alt;
        let flat = e.speed_for_vo2(vo2, 0.0, 1.0, None);
        assert_eq!(flat.gait, GaitKind::Run);
        assert!((flat.v - 2.96).abs() < 0.01, "flat {:.3} m/s", flat.v);
        let up = e.speed_for_vo2(vo2, 0.20, 1.0, None);
        assert_eq!(up.gait, GaitKind::Walk);
        assert!((up.v - 1.35).abs() < 0.01, "+20 % {:.3} m/s", up.v);
        // With the VO2R formula, f = 0,70 gives VO2 31,64 → 3,06 m/s.
        let r = e.speed_at(0.70, 0.0, 2_000.0, 1.0);
        assert!((r.v - 3.06).abs() < 0.01, "VO2R {:.3}", r.v);
    }

    /// 3 000 m: VO2max × 0,811, slower at the same f, extrapolation flagged.
    #[test]
    fn altitude_3000_m_ratio_0_811_slower_and_flagged() {
        let e = Engine::new(athlete());
        let (alt, flag) = vo2max_at(p(), 50.0, 3_000.0);
        assert!((alt / 50.0 - 0.811).abs() < 1e-9 && flag);
        assert!(!vo2max_at(p(), 50.0, 2_800.0).1);
        let sea = e.speed_at(0.65, 0.0, 0.0, 1.0).v;
        let high = e.speed_at(0.65, 0.0, 3_000.0, 1.0).v;
        assert!(high < sea * 0.85, "sea {sea:.2} vs 3 000 m {high:.2}");
        let mut s = e.start();
        let r = e.step(
            &mut s,
            e.reference_effort(),
            flat(3_000.0, true),
            &Modifiers::default(),
            0.1,
        );
        assert!(r.altitude_extrapolated);
        assert!((r.vo2max_ratio - 0.811).abs() < 1e-9);
        // Mock-up: 52 → 48,7 / 45,4 / 42,2.
        for (h, v) in [(1_000.0, 48.7), (2_000.0, 45.4), (3_000.0, 42.2)] {
            assert!((vo2max_at(p(), 52.0, h).0 - v).abs() < 0.06, "{h}");
        }
    }

    #[test]
    fn gait_switches_at_2_m_s_with_hysteresis() {
        assert_eq!(choose_gait(p(), 2.0, None), GaitKind::Walk);
        assert_eq!(choose_gait(p(), 2.01, None), GaitKind::Run);
        assert_eq!(choose_gait(p(), 2.08, Some(GaitKind::Walk)), GaitKind::Walk);
        assert_eq!(choose_gait(p(), 2.11, Some(GaitKind::Walk)), GaitKind::Run);
        assert_eq!(choose_gait(p(), 1.92, Some(GaitKind::Run)), GaitKind::Run);
        assert_eq!(choose_gait(p(), 1.89, Some(GaitKind::Run)), GaitKind::Walk);
    }

    #[test]
    fn descent_cap_5_m_s_over_m_tech() {
        // A strong runner downhill would exceed 5 m/s.
        let s = speed_for_power(p(), 25.0, -0.2, 1.0, None);
        assert!(s.capped && (s.v - 5.0).abs() < 1e-12);
        let s = speed_for_power(p(), 25.0, -0.2, 1.25, None);
        assert!(s.capped && (s.v - 4.0).abs() < 1e-12);
        let s = speed_for_power(p(), 10.0, 0.0, 1.0, None);
        assert!(!s.capped);
        // m_tech multiplies the cost.
        let a = speed_for_power(p(), 10.0, 0.0, 1.0, None).v;
        let b = speed_for_power(p(), 10.0, 0.0, 1.1, None).v;
        assert!((a / b - 1.1).abs() < 1e-12, "{a} vs {b}");
    }

    #[test]
    fn technicity_table() {
        let t = |d, s| m_tech(p(), d, s);
        assert_eq!(t(Some(Difficulty::T2), Surface::Normal), 1.0);
        assert_eq!(t(Some(Difficulty::T3), Surface::Normal), 1.1);
        assert_eq!(t(Some(Difficulty::T4), Surface::Normal), 1.25);
        assert_eq!(t(Some(Difficulty::T6), Surface::Normal), 1.4);
        assert_eq!(t(Some(Difficulty::Unrated), Surface::Normal), 1.0);
        assert_eq!(t(None, Surface::Normal), 1.0);
        assert!((t(Some(Difficulty::T3), Surface::Scree) - 1.2).abs() < 1e-12);
        assert!((t(None, Surface::Glacier) - 1.2).abs() < 1e-12);
        assert!((t(Some(Difficulty::T1), Surface::Rock) - 1.05).abs() < 1e-12);
        assert!((t(Some(Difficulty::T1), Surface::Snow) - 1.15).abs() < 1e-12);
        assert!((t(Some(Difficulty::T1), Surface::Gravel) - 1.03).abs() < 1e-12);
    }

    #[test]
    fn zones_by_10_percent_of_reserve_and_threshold() {
        let z = Zones::new(p(), None);
        assert_eq!(z.zone(0.45), 0);
        assert_eq!(z.zone(0.55), 1);
        assert_eq!(z.zone(0.65), 2);
        assert_eq!(z.zone(0.75), 3);
        assert_eq!(z.zone(0.85), 4);
        assert_eq!(z.zone(0.95), 5);
        assert_eq!(z.zone(1.2), 5);
        assert!((z.middle(2) - 0.65).abs() < 1e-12);
        let t = Zones::new(p(), Some(0.84));
        assert_eq!(t.bounds[3], 0.84);
        assert_eq!(t.zone(0.82), 3);
        assert_eq!(Zones::new(p(), Some(0.5)).bounds[3], 0.71);
        assert_eq!(Zones::new(p(), Some(0.99)).bounds[3], 0.89);
        // Threshold pace → share of VO2R: 4:00/km (4,17 m/s) with VO2max 60.
        let f = vo2r_for_flat_speed(p(), 60.0, 1_000.0 / 240.0);
        assert!(f > 0.7 && f < 0.95, "{f}");
    }

    /// HR at mid-Z2: 50 + 0,65 × 140 = 141 bpm, zone 2.
    #[test]
    fn hr_by_reserve_equivalence() {
        let e = Engine::new(athlete());
        let mut s = e.start();
        let r = e.step(
            &mut s,
            e.reference_effort(),
            flat(1_000.0, true),
            &Modifiers::default(),
            0.016,
        );
        assert!((r.hr - 141.0).abs() < 1e-9, "{}", r.hr);
        assert_eq!(r.zone, 2);
    }

    /// Drift: nothing before 15 min, +5 % per 100 min, at most HRmax, on the
    /// displayed HR only (speed unchanged).
    #[test]
    fn cardiac_drift_on_displayed_hr_only() {
        assert_eq!(drift(p(), 600.0), 0.0);
        assert_eq!(drift(p(), 900.0), 0.0);
        assert!((drift(p(), 900.0 + 6_000.0) - 0.05).abs() < 1e-12);
        let e = Engine::new(athlete());
        let m = Modifiers::default();
        let mut s = e.start();
        let r0 = e.step(&mut s, e.reference_effort(), flat(0.0, true), &m, 1.0);
        s.moving_s = 900.0 + 6_000.0;
        let r1 = e.instant(&s, e.reference_effort(), flat(0.0, true), &m);
        assert!((r1.hr / r0.hr - 1.05).abs() < 1e-9, "{} → {}", r0.hr, r1.hr);
        assert_eq!(r1.speed_mps, r0.speed_mps);
        assert_eq!(r1.hr_model, r0.hr_model);
        s.moving_s = 100_000.0;
        let r2 = e.instant(&s, e.reference_effort(), flat(0.0, true), &m);
        assert_eq!(r2.hr, 190.0);
        let scaled = Modifiers {
            drift_scale: Some(2.0),
            ..m
        };
        s.moving_s = 900.0 + 6_000.0;
        let r3 = e.instant(&s, e.reference_effort(), flat(0.0, true), &scaled);
        assert!((r3.drift - 0.10).abs() < 1e-12);
    }

    /// Souffle: 6 min at 100 % at sea level, 14,5 % shorter per 1 000 m;
    /// empty → threshold until 30 %.
    #[test]
    fn souffle_drains_above_85_percent_and_locks_at_threshold() {
        assert_eq!(souffle_duration_s(p(), 0.0), 360.0);
        assert!((souffle_duration_s(p(), 2_000.0) - 360.0 * 0.71).abs() < 1e-9);
        let e = Engine::new(athlete());
        let m = Modifiers::default();
        let full = Effort { vo2r: 1.0 };
        let mut s = e.start();
        let mut t = 0.0_f64;
        while !s.souffle_empty && t < 1_000.0 {
            e.step(&mut s, full, flat(0.0, true), &m, 0.5);
            t += 0.5;
        }
        assert!((t - 360.0).abs() <= 1.0, "emptied after {t} s");
        let r = e.instant(&s, full, flat(0.0, true), &m);
        assert_eq!(r.limit, Some(Limit::Souffle));
        assert!((r.vo2r - 0.8).abs() < 1e-12);
        // Refills (below 85 %): free again at 30 %, after 54 s.
        let mut t = 0.0_f64;
        while s.souffle_empty {
            e.step(&mut s, full, flat(0.0, true), &m, 0.5);
            t += 0.5;
        }
        assert!((t - 54.0).abs() <= 1.0, "released after {t} s");
        // Zone 2 never drains it.
        let mut s = e.start();
        for _ in 0..1_000 {
            e.step(&mut s, e.reference_effort(), flat(0.0, true), &m, 1.0);
        }
        assert_eq!(s.souffle, 1.0);
    }

    /// Glycogen at mid-Z2 (VO2max 50, 70 kg, 1 000 m): ≈ 100 g/h, 540 g
    /// reach 25 % after ≈ 4 h; the cap falls to 50 % VO2R at 0 %.
    #[test]
    fn glycogen_depletion_and_low_reserve_cap() {
        let e = Engine::new(athlete());
        let rate_h = e.glycogen_rate(0.65, 1_000.0) * 3_600.0;
        assert!(rate_h > 70.0 && rate_h < 130.0, "{rate_h:.0} g/h");
        let reserve_h = e.reserve_s(0.65, 1_000.0) / 3_600.0;
        assert!(reserve_h > 3.0 && reserve_h < 6.0, "{reserve_h:.2} h");
        assert_eq!(low_reserve_cap(p(), 0.5), 1.0);
        assert_eq!(low_reserve_cap(p(), 0.25), 1.0);
        assert!((low_reserve_cap(p(), 0.125) - 0.75).abs() < 1e-12);
        assert!((low_reserve_cap(p(), 0.0) - 0.5).abs() < 1e-12);
        // Crossover: more carbohydrates at higher intensity.
        assert!(f_cho(p(), 0.4) < f_cho(p(), 0.7) && f_cho(p(), 0.7) < f_cho(p(), 0.9));
        assert_eq!(f_cho(p(), 2.0), 0.95);
        let m = Modifiers::default();
        let mut s = e.start();
        let mut flagged = None;
        for k in 0..(8 * 3_600) {
            let r = e.step(&mut s, Effort { vo2r: 0.9 }, flat(1_000.0, true), &m, 1.0);
            if r.refuel_needed && flagged.is_none() {
                flagged = Some(k);
            }
        }
        assert!(flagged.is_some());
        assert!(s.glycogen_g < 0.5, "{}", s.glycogen_g);
        let r = e.instant(&s, Effort { vo2r: 0.9 }, flat(1_000.0, true), &m);
        assert_eq!(r.limit, Some(Limit::LowReserve));
        assert!((r.vo2r - 0.5).abs() < 0.01);
        // Intake spares 1 for 1 (US-28 hook).
        let mut a = e.start();
        let mut b = e.start();
        let fed = Modifiers {
            carb_intake_g_per_h: 60.0,
            ..m
        };
        for _ in 0..3_600 {
            e.step(&mut a, e.reference_effort(), flat(0.0, true), &m, 1.0);
            e.step(&mut b, e.reference_effort(), flat(0.0, true), &fed, 1.0);
        }
        assert!((b.glycogen_g - a.glycogen_g - 60.0).abs() < 0.5);
    }

    #[test]
    fn stopped_vo2_back_to_rest_in_60_s_and_glycogen_does_not_rise() {
        let e = Engine::new(athlete());
        let m = Modifiers::default();
        let mut s = e.start();
        for _ in 0..60 {
            e.step(&mut s, e.reference_effort(), flat(0.0, true), &m, 1.0);
        }
        let g = s.glycogen_g;
        let r = e.step(&mut s, e.reference_effort(), flat(0.0, false), &m, 30.0);
        assert_eq!(r.speed_mps, 0.0);
        assert!((r.vo2r - 0.65).abs() < 1e-12);
        let r = e.step(&mut s, e.reference_effort(), flat(0.0, false), &m, 1.0);
        assert!((r.vo2r - 0.325).abs() < 1e-9, "{}", r.vo2r);
        e.step(&mut s, e.reference_effort(), flat(0.0, false), &m, 40.0);
        let r = e.instant(&s, e.reference_effort(), flat(0.0, false), &m);
        assert_eq!(r.vo2r, 0.0);
        assert!((r.hr - 50.0).abs() < 1e-9);
        assert!(s.glycogen_g <= g);
    }

    #[test]
    fn carried_mass_slows_per_kg_of_body_plus_load() {
        let e = Engine::new(athlete());
        let mut s = e.start();
        s.gait = Some(GaitKind::Run);
        let free = e.instant(
            &s,
            e.reference_effort(),
            flat(0.0, true),
            &Modifiers::default(),
        );
        let sac = Modifiers {
            carried_kg: 7.0,
            ..Modifiers::default()
        };
        let loaded = e.instant(&s, e.reference_effort(), flat(0.0, true), &sac);
        assert!((free.speed_mps / loaded.speed_mps - 77.0 / 70.0).abs() < 1e-9);
    }

    /// US-29: no effect before −2 %, then −3 % of VO2R per extra point.
    #[test]
    fn dehydration_cap_none_before_2_percent_then_3_per_point() {
        assert_eq!(dehydration_cap(p(), 0.0), 1.0);
        assert_eq!(dehydration_cap(p(), 0.02), 1.0);
        assert!((dehydration_cap(p(), 0.03) - 0.97).abs() < 1e-12);
        assert!((dehydration_cap(p(), 0.04) - 0.94).abs() < 1e-12);
        assert!((dehydration_cap(p(), 0.024) - 0.988).abs() < 1e-12);
        let e = Engine::new(athlete());
        let s = e.start();
        let full = Effort { vo2r: 1.0 };
        let dry = Modifiers {
            fluid_deficit: Some(0.04),
            ..Modifiers::default()
        };
        let r = e.instant(&s, full, flat(0.0, true), &dry);
        assert_eq!(r.limit, Some(Limit::Dehydration));
        assert!((r.vo2r - 0.94).abs() < 1e-12);
        // Below the cap nothing changes, and −1,9 % is no limit.
        let z2 = e.instant(&s, e.reference_effort(), flat(0.0, true), &dry);
        let plain = e.instant(
            &s,
            e.reference_effort(),
            flat(0.0, true),
            &Modifiers::default(),
        );
        assert_eq!(z2, plain);
        let mild = Modifiers {
            fluid_deficit: Some(0.019),
            ..Modifiers::default()
        };
        assert_eq!(e.instant(&s, full, flat(0.0, true), &mild).limit, None);
        // The lower of the two caps wins.
        let mut low = e.start();
        low.glycogen_g = 0.0;
        let r = e.instant(&low, full, flat(0.0, true), &dry);
        assert_eq!(r.limit, Some(Limit::LowReserve));
        assert!((r.vo2r - 0.5).abs() < 1e-12);
    }

    #[test]
    fn step_is_cheap() {
        let e = Engine::new(athlete());
        let m = Modifiers::default();
        let mut s = e.start();
        let start = std::time::Instant::now();
        let n = 100_000;
        for k in 0..n {
            let at = Conditions {
                slope: (f64::from(k % 90) - 45.0) / 100.0,
                altitude_m: 2_000.0,
                m_tech: 1.1,
                moving: k % 7 != 0,
            };
            std::hint::black_box(e.step(&mut s, e.reference_effort(), at, &m, 0.016));
        }
        let per = start.elapsed().as_secs_f64() / f64::from(n) * 1_000.0;
        // Budget 0,1 ms per frame; debug builds included.
        assert!(per < 0.1, "{per} ms per step");
    }
}
