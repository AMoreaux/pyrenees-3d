//! Estimated time (for US-27): the sum over the segments (US-19 graph, 25 m
//! steps) of `d × C(i) × m_tech / Ė` at the reference intensity (middle of
//! Z2). Moving time only. It runs the same [`Engine`] as the real-time
//! Réaliste (gait hysteresis, descent cap, glycogen and its cap), so a run
//! at constant Z2 without stops matches it.

use super::model::{Conditions, Engine, Modifiers};

/// One piece of route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub length_m: f64,
    /// tan of the slope (rise / horizontal run).
    pub slope: f64,
    /// Mean altitude, m.
    pub altitude_m: f64,
    pub m_tech: f64,
}

/// The estimate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estimate {
    pub moving_s: f64,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    pub glycogen_end_g: f64,
    /// « Ravitaillement nécessaire »: glycogen reached the threshold.
    pub refuel_needed: bool,
    /// Distance where it did, m.
    pub refuel_at_m: Option<f64>,
    pub out_of_domain: bool,
    pub altitude_extrapolated: bool,
}

/// Segments from `(distance, altitude)` samples along a route, all with the
/// same `m_tech`.
pub fn segments_from_profile(samples: &[(f64, f64)], m_tech: f64) -> Vec<Segment> {
    samples
        .windows(2)
        .filter_map(|w| {
            let ((d0, h0), (d1, h1)) = (w[0], w[1]);
            let run = d1 - d0;
            (run > 0.0).then(|| Segment {
                length_m: run,
                slope: (h1 - h0) / run,
                altitude_m: 0.5 * (h0 + h1),
                m_tech,
            })
        })
        .collect()
}

/// Moving time at the reference intensity over `segments`.
pub fn estimate(engine: &Engine, segments: &[Segment], mods: &Modifiers) -> Estimate {
    let effort = engine.reference_effort();
    let mut state = engine.start();
    let mut out = Estimate::default();
    for s in segments.iter().filter(|s| s.length_m > 0.0) {
        let at = Conditions {
            slope: s.slope,
            altitude_m: s.altitude_m,
            m_tech: s.m_tech,
            moving: true,
        };
        let r = engine.instant(&state, effort, at, mods);
        let dt = s.length_m / r.speed_mps.max(1e-3);
        engine.advance(&mut state, &r, at, mods, dt);
        out.moving_s += dt;
        let rise = s.slope * s.length_m;
        if rise > 0.0 {
            out.ascent_m += rise;
        } else {
            out.descent_m -= rise;
        }
        out.distance_m += s.length_m;
        out.out_of_domain |= r.slope_out_of_domain;
        out.altitude_extrapolated |= r.altitude_extrapolated;
        let frac = state.glycogen_g / engine.athlete.glycogen0_g.max(1e-9);
        if frac <= engine.params.glycogen.refuel_at && out.refuel_at_m.is_none() {
            out.refuel_needed = true;
            out.refuel_at_m = Some(out.distance_m);
        }
    }
    out.glycogen_end_g = state.glycogen_g;
    out
}

/// US-28, « badge du 27 »: the same estimate (times, distance, flags
/// identical: the movement runs on the US-25 state), with the glycogen and
/// the « Ravitaillement nécessaire » badge of a runner taking a constant
/// `intake_g_per_h` from `delay_s` of moving time on, spared 1 for 1 and at
/// most up to the use of the moment (same rule as `Engine::advance`). A zero
/// intake is [`estimate`] itself.
pub fn estimate_with_intake(
    engine: &Engine,
    segments: &[Segment],
    mods: &Modifiers,
    intake_g_per_h: f64,
    delay_s: f64,
) -> Estimate {
    if !(intake_g_per_h > 0.0 && intake_g_per_h.is_finite()) {
        return estimate(engine, segments, mods);
    }
    let effort = engine.reference_effort();
    let mut state = engine.start();
    let mut fed_g = state.glycogen_g;
    let mut out = Estimate::default();
    let g0 = engine.athlete.glycogen0_g.max(1e-9);
    for s in segments.iter().filter(|s| s.length_m > 0.0) {
        let at = Conditions {
            slope: s.slope,
            altitude_m: s.altitude_m,
            m_tech: s.m_tech,
            moving: true,
        };
        let r = engine.instant(&state, effort, at, mods);
        let dt = s.length_m / r.speed_mps.max(1e-3);
        let t0 = out.moving_s;
        engine.advance(&mut state, &r, at, mods, dt);
        let used = engine.glycogen_rate(r.vo2r, s.altitude_m) * dt;
        let fed_s = (t0 + dt - t0.max(delay_s)).max(0.0);
        let spared = intake_g_per_h * fed_s / 3_600.0;
        fed_g = (fed_g - (used - spared).max(0.0)).max(0.0);
        out.moving_s += dt;
        let rise = s.slope * s.length_m;
        if rise > 0.0 {
            out.ascent_m += rise;
        } else {
            out.descent_m -= rise;
        }
        out.distance_m += s.length_m;
        out.out_of_domain |= r.slope_out_of_domain;
        out.altitude_extrapolated |= r.altitude_extrapolated;
        if fed_g / g0 <= engine.params.glycogen.refuel_at && out.refuel_at_m.is_none() {
            out.refuel_needed = true;
            out.refuel_at_m = Some(out.distance_m);
        }
    }
    out.glycogen_end_g = fed_g;
    out
}

#[cfg(test)]
mod tests {
    use super::super::model::tests::athlete;
    use super::*;

    fn straight(km: f64, grade: f64, start_alt: f64) -> Vec<Segment> {
        let n = (km * 1_000.0 / 25.0).round() as usize;
        let samples: Vec<(f64, f64)> = (0..=n)
            .map(|k| {
                let d = k as f64 * 25.0;
                (d, start_alt + grade * d)
            })
            .collect();
        segments_from_profile(&samples, 1.0)
    }

    /// Same profile (VO2max 50, 70 kg, FC 190 / 50, Normal 540 g):
    /// flat 10 km at 1 500 m ≈ 56 min (Z2 running); 10 km at +10 % (1 000 m
    /// D+, 1 500 → 2 500 m) ≈ 1 h 36: clearly slower, both within human
    /// ranges.
    #[test]
    fn flat_10_km_vs_1000_m_climb() {
        let e = Engine::new(athlete());
        let m = Modifiers::default();
        let flat = estimate(&e, &straight(10.0, 0.0, 1_500.0), &m);
        let climb = estimate(&e, &straight(10.0, 0.10, 1_500.0), &m);
        let fm = flat.moving_s / 60.0;
        let cm = climb.moving_s / 60.0;
        println!("flat 10 km: {fm:.1} min, 10 km +10 %: {cm:.1} min");
        assert!((flat.distance_m - 10_000.0).abs() < 1e-6);
        assert!((climb.ascent_m - 1_000.0).abs() < 1e-6);
        assert!(fm > 40.0 && fm < 75.0, "flat {fm:.1} min");
        assert!(cm > 70.0 && cm < 150.0, "climb {cm:.1} min");
        assert!(cm > fm * 1.4);
        // Vertical speed of the climb, m/h: a trained runner's Z2.
        let vam = 1_000.0 / (climb.moving_s / 3_600.0);
        assert!(vam > 400.0 && vam < 900.0, "{vam:.0} m/h");
        assert!(!flat.refuel_needed && !climb.refuel_needed);
        assert!(!flat.out_of_domain && !climb.out_of_domain);
        assert!(!climb.altitude_extrapolated);
    }

    #[test]
    fn long_route_needs_refuelling() {
        let e = Engine::new(athlete());
        let est = estimate(&e, &straight(60.0, 0.0, 500.0), &Modifiers::default());
        assert!(est.refuel_needed);
        let at = est.refuel_at_m.unwrap();
        assert!(at > 20_000.0 && at < 60_000.0, "{at}");
        assert!(est.glycogen_end_g < 0.25 * 540.0);
    }

    #[test]
    fn steep_descent_is_capped_and_high_route_flagged() {
        let e = Engine::new(athlete());
        let down = estimate(&e, &straight(1.0, -0.6, 3_400.0), &Modifiers::default());
        assert!(down.out_of_domain && down.altitude_extrapolated);
        assert!(down.moving_s >= 1_000.0 / 5.0 - 1e-6);
    }

    /// US-28: packed carbohydrates push the badge back or remove it; the
    /// times never change; no intake is the US-25 estimate exactly.
    #[test]
    fn intake_moves_the_badge_not_the_time() {
        let e = Engine::new(athlete());
        let m = Modifiers::default();
        let route = straight(60.0, 0.0, 500.0);
        let plain = estimate(&e, &route, &m);
        assert_eq!(estimate_with_intake(&e, &route, &m, 0.0, 900.0), plain);
        let fed = estimate_with_intake(&e, &route, &m, 30.0, 900.0);
        assert_eq!(fed.moving_s, plain.moving_s);
        assert_eq!(fed.distance_m, plain.distance_m);
        assert!(fed.glycogen_end_g > plain.glycogen_end_g);
        assert!(fed.glycogen_end_g <= 540.0);
        match fed.refuel_at_m {
            Some(at) => assert!(at > plain.refuel_at_m.unwrap()),
            None => assert!(!fed.refuel_needed),
        }
        let lots = estimate_with_intake(&e, &route, &m, 60.0, 900.0);
        assert!(!lots.refuel_needed, "60 g/h keeps a Z2 runner fed");
        assert_eq!(lots.moving_s, plain.moving_s);
    }

    #[test]
    fn profile_segments() {
        let s = segments_from_profile(&[(0.0, 100.0), (50.0, 110.0), (50.0, 110.0)], 1.1);
        assert_eq!(s.len(), 1);
        assert!((s[0].slope - 0.2).abs() < 1e-12);
        assert_eq!(s[0].altitude_m, 105.0);
        assert_eq!(s[0].m_tech, 1.1);
    }
}
