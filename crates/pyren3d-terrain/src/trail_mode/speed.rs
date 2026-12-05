//! Course libre: Tobler × 2 speed model, slope sampling and smoothing, the
//! refusal rules (50° up and down, lakes, edge of the data) and one step of
//! the runner. Au sol (US-05, `crate::ground`) is not touched (decision 26).
//!
//! Heading follows the viewer: 0° is north, 90° is east; forward is
//! `(sin h, cos h)` in local `(east, north)` metres.

use super::spec::*;

/// Tobler's hiking speed, km/h, for a slope `s = tan(angle)` (positive climbs).
pub fn tobler_kmh(s: f64) -> f64 {
    TOBLER_BASE_KMH * (-TOBLER_DECAY * (s + TOBLER_OFFSET).abs()).exp()
}

/// Runner pace on a slope, m/s: Tobler × 2, the 0.84 m/s floor, Shift × 1.5
/// capped at 5 m/s, then × 0.7 on a glacier and × 0.5 backward.
pub fn runner_speed(s: f64, run: bool, glacier: bool, back: bool) -> f64 {
    let mut v = (tobler_kmh(s) * TRAIL_TOBLER_FACTOR / 3.6).max(TRAIL_SPEED_FLOOR_MPS);
    if run {
        v = (v * TRAIL_SHIFT_FACTOR).min(TRAIL_SPEED_CAP_MPS);
    }
    if glacier {
        v *= GLACIER_FACTOR;
    }
    if back {
        v *= BACK_FACTOR;
    }
    v
}

/// Replay of a track without timestamps (decision 24): Tobler × 2 along the
/// track slope, no Shift, with the same floor.
pub fn estimated_track_speed(s: f64) -> f64 {
    runner_speed(s, false, false, false)
}

/// Slope `tan` along `dir_deg` at `(x, y)`, from the DEM at ±1 m.
pub fn slope_along(
    x: f64,
    y: f64,
    dir_deg: f64,
    sample: &impl Fn(f64, f64) -> Option<f32>,
) -> Option<f64> {
    let h = dir_deg.to_radians();
    let (dx, dy) = (h.sin() * SLOPE_PROBE_M, h.cos() * SLOPE_PROBE_M);
    let ahead = sample(x + dx, y + dy)?;
    let behind = sample(x - dx, y - dy)?;
    Some(f64::from(ahead - behind) / (2.0 * SLOPE_PROBE_M))
}

/// Exponential smoothing of the slope (time constant 0.5 s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlopeSmoother {
    value: Option<f64>,
}

impl SlopeSmoother {
    pub fn reset(&mut self) {
        self.value = None;
    }

    pub fn value(&self) -> f64 {
        self.value.unwrap_or(0.0)
    }

    pub fn push(&mut self, s: f64, dt: f64) -> f64 {
        let next = match self.value {
            Some(previous) if dt > 0.0 => {
                let keep = (-dt / SLOPE_SMOOTH_S).exp();
                s + (previous - s) * keep
            }
            Some(previous) => previous,
            None => s,
        };
        self.value = Some(next);
        next
    }
}

/// Why a step is refused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blocked {
    /// Steeper than 50° along the movement; degrees, negative downhill.
    Slope(f64),
    Lake,
    Edge,
}

impl Blocked {
    /// The pill text.
    pub fn message(self) -> String {
        match self {
            Blocked::Slope(deg) if deg < 0.0 => {
                format!("Pente trop raide ({:.0}°, descente)", deg.abs())
            }
            Blocked::Slope(deg) => format!("Pente trop raide ({deg:.0}°)"),
            Blocked::Lake => "Lac : passage impossible".to_string(),
            Blocked::Edge => "Limite de la carte".to_string(),
        }
    }

    /// Short key for `pyren3dTrailInfo`.
    pub fn key(self) -> &'static str {
        match self {
            Blocked::Slope(deg) if deg < 0.0 => "slope-down",
            Blocked::Slope(_) => "slope-up",
            Blocked::Lake => "lake",
            Blocked::Edge => "edge",
        }
    }
}

/// Glacier pill.
pub const GLACIER_MESSAGE: &str = "Glacier · allure × 0,7";

/// What the free run can ask the world.
pub trait Terrain {
    fn height(&self, x: f64, y: f64) -> Option<f32>;
    fn in_bounds(&self, x: f64, y: f64) -> bool;
    fn in_water(&self, x: f64, y: f64) -> bool;
    fn in_glacier(&self, x: f64, y: f64) -> bool;
}

/// Checks a step from `(x, y)` to `(tx, ty)` along `dir_deg`.
pub fn check_step(
    terrain: &impl Terrain,
    x: f64,
    y: f64,
    tx: f64,
    ty: f64,
    dir_deg: f64,
) -> Result<(), Blocked> {
    if !terrain.in_bounds(tx, ty) || terrain.height(tx, ty).is_none() {
        return Err(Blocked::Edge);
    }
    if terrain.in_water(tx, ty) && !terrain.in_water(x, y) {
        return Err(Blocked::Lake);
    }
    let sample = |sx: f64, sy: f64| terrain.height(sx, sy);
    if let Some(s) = slope_along(tx, ty, dir_deg, &sample) {
        let deg = s.atan().to_degrees();
        if deg.abs() > MAX_SLOPE_DEG {
            return Err(Blocked::Slope(deg));
        }
    }
    Ok(())
}

/// Whether a point may hold the runner (start point, sub-mode switch).
pub fn valid_start(terrain: &impl Terrain, x: f64, y: f64) -> bool {
    if !terrain.in_bounds(x, y) || terrain.height(x, y).is_none() || terrain.in_water(x, y) {
        return false;
    }
    let sample = |sx: f64, sy: f64| terrain.height(sx, sy);
    [0.0, 45.0, 90.0, 135.0].iter().all(|&dir| {
        slope_along(x, y, dir, &sample).is_none_or(|s| s.atan().to_degrees().abs() <= MAX_SLOPE_DEG)
    })
}

/// Start point of the free run: `(x, y)` when valid, else the nearest valid
/// point within 50 m (rings of 5 m, 16 directions), else `None` (the caller
/// then tries the nearest trail point).
pub fn find_start(terrain: &impl Terrain, x: f64, y: f64) -> Option<(f64, f64)> {
    if valid_start(terrain, x, y) {
        return Some((x, y));
    }
    let mut r = 5.0;
    while r <= START_SEARCH_M + 1e-9 {
        for k in 0..16 {
            let a = f64::from(k) * std::f64::consts::TAU / 16.0;
            let (px, py) = (x + r * a.sin(), y + r * a.cos());
            if valid_start(terrain, px, py) {
                return Some((px, py));
            }
        }
        r += 5.0;
    }
    None
}

/// Keys of the free run, by physical position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunKeys {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub run: bool,
}

impl RunKeys {
    pub fn from_codes<'a>(codes: impl IntoIterator<Item = &'a str>) -> Self {
        let w = crate::ground::WalkKeys::from_codes(codes);
        Self {
            forward: w.forward,
            back: w.back,
            left: w.left,
            right: w.right,
            run: w.run,
        }
    }

    /// `(right, forward)`, opposite keys cancel.
    pub fn axes(self) -> (f64, f64) {
        let axis = |p: bool, m: bool| f64::from(u8::from(p)) - f64::from(u8::from(m));
        (axis(self.right, self.left), axis(self.forward, self.back))
    }

    /// Direction asked, degrees, relative to the camera heading; `None` at rest.
    pub fn direction(self, camera_heading_deg: f64) -> Option<f64> {
        let (side, ahead) = self.axes();
        if side == 0.0 && ahead == 0.0 {
            return None;
        }
        Some(wrap_deg(
            camera_heading_deg + side.atan2(ahead).to_degrees(),
        ))
    }

    /// Going backward (toward the camera): half speed.
    pub fn backward(self) -> bool {
        self.axes().1 < 0.0
    }
}

/// Wraps to `[0, 360)`.
pub fn wrap_deg(deg: f64) -> f64 {
    deg.rem_euclid(360.0)
}

/// Signed shortest difference `to − from` in `(−180, 180]`.
pub fn delta_deg(from: f64, to: f64) -> f64 {
    let d = (to - from).rem_euclid(360.0);
    if d > 180.0 {
        d - 360.0
    } else {
        d
    }
}

/// Turns `heading` toward `target`: a half turn takes 0.25 s.
pub fn turn_toward(heading: f64, target: f64, dt: f64) -> f64 {
    let rate = 180.0 / TURN_S;
    let d = delta_deg(heading, target);
    let step = (rate * dt.max(0.0)).min(d.abs());
    wrap_deg(heading + step * d.signum())
}

/// State of the free runner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeRunner {
    pub x: f64,
    pub y: f64,
    /// Body heading, degrees.
    pub heading: f64,
    /// Speed of the last frame, m/s (0 when refused).
    pub speed: f64,
    /// Smoothed slope along the movement, `tan`.
    pub slope: SlopeSmoother,
    pub blocked: Option<Blocked>,
    pub on_glacier: bool,
}

impl FreeRunner {
    pub fn new(x: f64, y: f64, heading: f64) -> Self {
        Self {
            x,
            y,
            heading: wrap_deg(heading),
            speed: 0.0,
            slope: SlopeSmoother::default(),
            blocked: None,
            on_glacier: false,
        }
    }

    /// Signed slope shown in the dock, degrees.
    pub fn slope_deg(&self) -> f64 {
        self.slope.value().atan().to_degrees()
    }
}

/// One frame of the free run. `guide` replaces the asked direction when the
/// runner is snapped to a trail (movement projected on its tangent) and adds
/// a pull toward the way, metres this frame.
pub fn free_step(
    runner: &mut FreeRunner,
    keys: RunKeys,
    camera_heading_deg: f64,
    guide: Option<(f64, [f64; 2])>,
    dt: f64,
    terrain: &impl Terrain,
) -> f64 {
    free_step_with(
        runner,
        keys,
        camera_heading_deg,
        guide,
        dt,
        terrain,
        runner_speed,
    )
}

/// [`free_step`] with another speed law `speed(slope, shift, glacier,
/// backward)`, m/s: the Réaliste sub-mode (US-25) moves with the same keys,
/// guide and refusals, at the speed of the physiological model.
pub fn free_step_with(
    runner: &mut FreeRunner,
    keys: RunKeys,
    camera_heading_deg: f64,
    guide: Option<(f64, [f64; 2])>,
    dt: f64,
    terrain: &impl Terrain,
    mut speed: impl FnMut(f64, bool, bool, bool) -> f64,
) -> f64 {
    runner.on_glacier = terrain.in_glacier(runner.x, runner.y);
    let Some(asked) = keys.direction(camera_heading_deg) else {
        runner.speed = 0.0;
        runner.blocked = None;
        return 0.0;
    };
    if dt <= 0.0 || !dt.is_finite() {
        return 0.0;
    }
    let dir = guide.map_or(asked, |(tangent, _)| tangent);
    runner.heading = turn_toward(runner.heading, dir, dt);
    let sample = |sx: f64, sy: f64| terrain.height(sx, sy);
    let raw = slope_along(runner.x, runner.y, dir, &sample).unwrap_or(0.0);
    let s = runner.slope.push(raw, dt);
    let back = keys.backward() && guide.is_none();
    let v = speed(s, keys.run, runner.on_glacier, back);
    let h = dir.to_radians();
    let step = v * dt;
    let pull = guide.map_or([0.0, 0.0], |(_, pull)| pull);
    let tx = runner.x + h.sin() * step + pull[0];
    let ty = runner.y + h.cos() * step + pull[1];
    match check_step(terrain, runner.x, runner.y, tx, ty, dir) {
        Ok(()) => {
            runner.x = tx;
            runner.y = ty;
            runner.speed = v;
            runner.blocked = None;
            step
        }
        Err(blocked) => {
            runner.speed = 0.0;
            runner.blocked = Some(blocked);
            0.0
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A plane tilted `deg` toward the north, a lake east of x = 100, a
    /// glacier south of y = −100, data inside ±1 000 m.
    pub struct Plane {
        pub deg: f64,
    }

    impl Terrain for Plane {
        fn height(&self, x: f64, y: f64) -> Option<f32> {
            (x.abs() <= 1_000.0 && y.abs() <= 1_000.0)
                .then(|| (2_000.0 + y * self.deg.to_radians().tan()) as f32)
        }
        fn in_bounds(&self, x: f64, y: f64) -> bool {
            x.abs() <= 1_000.0 && y.abs() <= 1_000.0
        }
        fn in_water(&self, x: f64, _y: f64) -> bool {
            x > 100.0
        }
        fn in_glacier(&self, _x: f64, y: f64) -> bool {
            y < -100.0
        }
    }

    fn speed_at(deg: f64) -> f64 {
        runner_speed(deg.to_radians().tan(), false, false, false)
    }

    #[test]
    fn tobler_times_two() {
        assert!((speed_at(0.0) - 2.80).abs() < 0.05, "{}", speed_at(0.0));
        assert!((speed_at(10.0) - 1.51).abs() < 0.05, "{}", speed_at(10.0));
        assert!((speed_at(-10.0) - 2.14).abs() < 0.05, "{}", speed_at(-10.0));
        let peak = speed_at(-(0.05f64.atan().to_degrees()));
        assert!((peak - 3.333).abs() < 0.01, "{peak}");
        assert!((speed_at(-3.0) - 3.33).abs() < 0.03);
        // Floor: 0.84 m/s from about +19° and −24°.
        assert!((speed_at(19.5) - 0.84).abs() < 1e-9);
        assert!((speed_at(-25.0) - 0.84).abs() < 1e-9);
        assert!(speed_at(18.0) > 0.84 && speed_at(-22.0) > 0.84);
        for deg in -60..=60 {
            assert!(speed_at(f64::from(deg)) >= 0.84);
        }
        // km/h of the spec: 10.1 flat, 12.0 max, 5.4 at +10°, 7.7 at −10°.
        assert!((tobler_kmh(0.0) * 2.0 - 10.1).abs() < 0.05);
        assert!((tobler_kmh(10f64.to_radians().tan()) * 2.0 - 5.4).abs() < 0.05);
        assert!((tobler_kmh(-(10f64.to_radians().tan())) * 2.0 - 7.7).abs() < 0.05);
    }

    #[test]
    fn shift_glacier_back() {
        let run = runner_speed(0.0, true, false, false);
        assert!((run - 4.2).abs() < 0.1, "{run}");
        for deg in -60..=60 {
            let s = f64::from(deg).to_radians().tan();
            assert!(runner_speed(s, true, false, false) <= 5.0 + 1e-12);
        }
        assert!((runner_speed(-0.05, true, false, false) - 5.0).abs() < 1e-9);
        assert!((runner_speed(0.6, true, false, false) - 1.26).abs() < 1e-9);
        let ratio = runner_speed(0.0, false, true, false) / runner_speed(0.0, false, false, false);
        assert!((ratio - 0.7).abs() < 0.02);
        let back = runner_speed(0.0, false, false, true) / runner_speed(0.0, false, false, false);
        assert!((back - 0.5).abs() < 1e-12);
        assert_eq!(
            estimated_track_speed(0.0),
            runner_speed(0.0, false, false, false)
        );
    }

    #[test]
    fn au_sol_law_is_unchanged() {
        use crate::ground::{slope_factor, walk_speed};
        assert!((walk_speed(false) - 1.4).abs() < 1e-6);
        assert!((walk_speed(true) - 4.2).abs() < 1e-5);
        let up10 = walk_speed(false) * slope_factor(10.0).unwrap();
        assert!((up10 - 1.09).abs() < 0.005, "{up10}");
    }

    #[test]
    fn slope_smoothing_takes_half_a_second() {
        let mut s = SlopeSmoother::default();
        assert_eq!(s.push(0.0, 0.016), 0.0);
        let mut t = 0.0;
        let mut v = 0.0;
        while t < 0.5 - 1e-9 {
            v = s.push(1.0, 0.01);
            t += 0.01;
        }
        assert!((v - (1.0 - (-1.0f64).exp())).abs() < 0.01, "{v}");
    }

    #[test]
    fn refusals_up_and_down() {
        let steep = Plane { deg: 58.0 };
        // Northward climbs 58°.
        let up = check_step(&steep, 0.0, 0.0, 0.0, 0.1, 0.0).unwrap_err();
        assert!(matches!(up, Blocked::Slope(d) if (d - 58.0).abs() < 0.5));
        assert_eq!(up.message(), "Pente trop raide (58°)");
        let down = check_step(&steep, 0.0, 0.0, 0.0, -0.1, 180.0).unwrap_err();
        assert_eq!(down.message(), "Pente trop raide (58°, descente)");
        assert_eq!(down.key(), "slope-down");
        // Across the slope it is flat: allowed.
        assert!(check_step(&steep, 0.0, 0.0, 0.1, 0.0, 90.0).is_ok());
        let gentle = Plane { deg: 45.0 };
        assert!(check_step(&gentle, 0.0, 0.0, 0.0, 0.1, 0.0).is_ok());
        assert!(check_step(&gentle, 0.0, 0.0, 0.0, -0.1, 180.0).is_ok());
    }

    #[test]
    fn lake_and_edge_stop() {
        let flat = Plane { deg: 0.0 };
        let lake = check_step(&flat, 99.9, 0.0, 100.1, 0.0, 90.0).unwrap_err();
        assert_eq!(lake, Blocked::Lake);
        assert_eq!(lake.message(), "Lac : passage impossible");
        let edge = check_step(&flat, 999.9, 0.0, 1_000.1, 0.0, 90.0);
        // The lake starts first in this world: test the edge northward.
        assert!(edge.is_err());
        let edge = check_step(&flat, 0.0, 999.9, 0.0, 1_000.1, 0.0).unwrap_err();
        assert_eq!(edge, Blocked::Edge);
        assert_eq!(edge.message(), "Limite de la carte");
        // A runner held at the shore does not move and shows 0 km/h.
        let mut r = FreeRunner::new(99.95, 0.0, 90.0);
        let keys = RunKeys {
            forward: true,
            ..RunKeys::default()
        };
        for _ in 0..30 {
            free_step(&mut r, keys, 90.0, None, 1.0 / 30.0, &flat);
        }
        assert!(r.x <= 100.0);
        assert_eq!(r.speed, 0.0);
        assert_eq!(r.blocked, Some(Blocked::Lake));
    }

    #[test]
    fn free_run_speeds_and_glacier() {
        let flat = Plane { deg: 0.0 };
        let keys = RunKeys {
            forward: true,
            ..RunKeys::default()
        };
        let mut r = FreeRunner::new(0.0, 0.0, 0.0);
        let mut d = 0.0;
        for _ in 0..60 {
            d += free_step(&mut r, keys, 0.0, None, 1.0 / 60.0, &flat);
        }
        assert!((d - 2.80).abs() < 0.05, "{d}");
        assert!((r.y - d).abs() < 1e-9 && r.x.abs() < 1e-9);
        let mut g = FreeRunner::new(0.0, -200.0, 0.0);
        free_step(&mut g, keys, 0.0, None, 0.1, &flat);
        assert!(g.on_glacier);
        assert!((g.speed / r.speed - 0.7).abs() < 0.02);
        let up = Plane { deg: 10.0 };
        let mut u = FreeRunner::new(0.0, 0.0, 0.0);
        for _ in 0..120 {
            free_step(&mut u, keys, 0.0, None, 1.0 / 60.0, &up);
        }
        assert!((u.speed - 1.51).abs() < 0.05, "{}", u.speed);
        assert!((u.slope_deg() - 10.0).abs() < 0.2);
        // Back: toward the camera at half speed.
        let back = RunKeys {
            back: true,
            ..RunKeys::default()
        };
        let mut b = FreeRunner::new(0.0, 0.0, 0.0);
        let moved = free_step(&mut b, back, 0.0, None, 1.0, &flat);
        assert!((moved - 1.40).abs() < 0.03);
        assert!(b.y < 0.0);
    }

    #[test]
    fn keys_are_camera_relative_and_turn_in_a_quarter_second() {
        let right = RunKeys {
            right: true,
            ..RunKeys::default()
        };
        assert_eq!(right.direction(0.0), Some(90.0));
        assert_eq!(right.direction(90.0), Some(180.0));
        assert_eq!(RunKeys::default().direction(0.0), None);
        let codes = RunKeys::from_codes(["KeyW", "ShiftLeft"]);
        assert!(codes.forward && codes.run);
        let mut h = 0.0;
        for _ in 0..15 {
            h = turn_toward(h, 180.0, 1.0 / 60.0);
        }
        assert!((h - 180.0).abs() < 1e-6, "{h}");
        assert!((turn_toward(0.0, 180.0, 0.125) - 90.0).abs() < 1e-9);
        assert!((delta_deg(350.0, 10.0) - 20.0).abs() < 1e-9);
    }

    #[test]
    fn start_point_avoids_forbidden_places() {
        let flat = Plane { deg: 0.0 };
        assert_eq!(find_start(&flat, 0.0, 0.0), Some((0.0, 0.0)));
        let (x, _) = find_start(&flat, 120.0, 0.0).unwrap();
        assert!(x <= 100.0);
        assert_eq!(find_start(&flat, 300.0, 0.0), None);
        assert!(!valid_start(&Plane { deg: 60.0 }, 0.0, 0.0));
    }
}
