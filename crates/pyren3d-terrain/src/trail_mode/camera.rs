//! Chase camera of the Trail: behind and above the runner, aimed at the
//! torso, critically damped (0.35 s in position, 0.6 s in heading), orbit
//! with the mouse (pitch −10°…60°), distance 3–15 m, recentred behind the
//! runner, kept 1.2 m above the DEM and raised on an arc when the relief
//! hides the torso.
//!
//! Positions are `[east, up, north]` metres; headings follow the viewer
//! (0° north, 90° east).

use super::spec::*;
use super::speed::{delta_deg, wrap_deg};

/// Critically damped approach (`SmoothDamp`): `velocity` is the state.
pub fn smooth_damp(current: f64, target: f64, velocity: &mut f64, smooth_s: f64, dt: f64) -> f64 {
    let omega = 2.0 / smooth_s.max(1e-4);
    let x = omega * dt.max(0.0);
    let decay = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
    let change = current - target;
    let temp = (*velocity + omega * change) * dt;
    *velocity = (*velocity - omega * temp) * decay;
    target + (change + temp) * decay
}

/// Same, on an angle in degrees (shortest way).
pub fn smooth_damp_deg(
    current: f64,
    target: f64,
    velocity: &mut f64,
    smooth_s: f64,
    dt: f64,
) -> f64 {
    let goal = current + delta_deg(current, target);
    wrap_deg(smooth_damp(current, goal, velocity, smooth_s, dt))
}

pub fn clamp_distance(d: f64) -> f64 {
    if d.is_finite() {
        d.clamp(CAMERA_MIN_M, CAMERA_MAX_M)
    } else {
        CAMERA_MIN_M
    }
}

pub fn clamp_pitch(p: f64) -> f64 {
    if p.is_finite() {
        p.clamp(PITCH_MIN_DEG, PITCH_MAX_DEG)
    } else {
        0.0
    }
}

/// Wheel or + / −: `steps` > 0 zooms in (closer).
pub fn zoom(distance: f64, steps: f64) -> f64 {
    clamp_distance(distance / ZOOM_STEP.powf(steps))
}

/// Default orbit of a sub-mode: (pitch deg, distance m) from the spec's
/// « m behind, m above the feet » with the aim at 1.3 m.
pub fn default_orbit(replay: bool) -> (f64, f64) {
    let (back, up) = if replay {
        (CHASE_REPLAY_BACK_M, CHASE_REPLAY_UP_M)
    } else {
        (CHASE_FREE_BACK_M, CHASE_FREE_UP_M)
    };
    let rise = up - AIM_HEIGHT_M;
    (rise.atan2(back).to_degrees(), back.hypot(rise))
}

/// Eye of an orbit around `aim`.
pub fn orbit_eye(aim: [f64; 3], heading_deg: f64, pitch_deg: f64, distance: f64) -> [f64; 3] {
    let h = heading_deg.to_radians();
    let p = pitch_deg.to_radians();
    let back = distance * p.cos();
    [
        aim[0] - h.sin() * back,
        aim[1] + distance * p.sin(),
        aim[2] - h.cos() * back,
    ]
}

/// Heading and pitch (degrees, viewer convention) looking from `eye` at `aim`.
pub fn look_at(eye: [f64; 3], aim: [f64; 3]) -> (f64, f64) {
    let (dx, dy, dz) = (aim[0] - eye[0], aim[1] - eye[1], aim[2] - eye[2]);
    let flat = dx.hypot(dz).max(1e-6);
    (
        wrap_deg(dx.atan2(dz).to_degrees()),
        dy.atan2(flat).to_degrees(),
    )
}

/// Whether the DEM hides `aim` from `eye` (samples every metre).
pub fn hidden(eye: [f64; 3], aim: [f64; 3], sample: &impl Fn(f64, f64) -> Option<f32>) -> bool {
    let run = (aim[0] - eye[0]).hypot(aim[2] - eye[2]);
    let n = (run.ceil() as usize).clamp(2, 64);
    (1..n).any(|i| {
        let u = i as f64 / n as f64;
        let x = eye[0] + (aim[0] - eye[0]) * u;
        let z = eye[2] + (aim[2] - eye[2]) * u;
        let y = eye[1] + (aim[1] - eye[1]) * u;
        sample(x, z).is_some_and(|g| f64::from(g) > y - 0.05)
    })
}

/// Pitch raised on the orbit arc (2° steps) until the torso is in sight and
/// the eye is 1.2 m above the DEM, up to 60°.
pub fn clear_pitch(
    aim: [f64; 3],
    heading_deg: f64,
    pitch_deg: f64,
    distance: f64,
    sample: &impl Fn(f64, f64) -> Option<f32>,
) -> f64 {
    let mut pitch = clamp_pitch(pitch_deg);
    loop {
        let eye = orbit_eye(aim, heading_deg, pitch, distance);
        let ground = sample(eye[0], eye[2]).map_or(f64::NEG_INFINITY, f64::from);
        let ok = eye[1] >= ground + CAMERA_CLEARANCE_M && !hidden(eye, aim, sample);
        if ok || pitch >= PITCH_MAX_DEG {
            return pitch;
        }
        pitch = (pitch + 2.0).min(PITCH_MAX_DEG);
    }
}

/// The Trail camera state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChaseCamera {
    /// Orbit offset from « behind the runner », degrees.
    pub yaw_offset: f64,
    /// Pitch chosen by the user (the arc may raise the effective one).
    pub pitch: f64,
    pub distance: f64,
    /// Damped heading the camera sits behind.
    pub heading: f64,
    heading_velocity: f64,
    pub eye: [f64; 3],
    offset: [f64; 3],
    velocity: [f64; 3],
    /// Seconds since the last mouse action.
    pub idle_s: f64,
    initialised: bool,
}

impl ChaseCamera {
    pub fn new(replay: bool, distance: Option<f64>) -> Self {
        let (pitch, d) = default_orbit(replay);
        Self {
            yaw_offset: 0.0,
            pitch,
            distance: clamp_distance(distance.unwrap_or(d)),
            heading: 0.0,
            heading_velocity: 0.0,
            eye: [0.0; 3],
            offset: [0.0; 3],
            velocity: [0.0; 3],
            idle_s: f64::INFINITY,
            initialised: false,
        }
    }

    /// Mouse drag: orbit (yaw free, pitch −10°…60°).
    pub fn orbit(&mut self, yaw_deg: f64, pitch_deg: f64) {
        self.yaw_offset = delta_deg(0.0, self.yaw_offset + yaw_deg);
        self.pitch = clamp_pitch(self.pitch + pitch_deg);
        self.idle_s = 0.0;
    }

    pub fn zoom(&mut self, steps: f64) {
        self.distance = zoom(self.distance, steps);
        self.idle_s = 0.0;
    }

    /// N: north-up (the camera looks north), recentring resumes after.
    pub fn north(&mut self, runner_heading: f64) {
        self.yaw_offset = delta_deg(0.0, -runner_heading);
        self.heading = runner_heading;
        self.idle_s = 0.0;
    }

    /// Recentres at once (a click off the track in Rejeu).
    pub fn recentre(&mut self) {
        self.idle_s = RECENTER_REPLAY_IDLE_S;
    }

    /// The eye this camera wants for the runner, without damping.
    pub fn target_eye(
        &self,
        feet: [f64; 3],
        heading: f64,
        sample: &impl Fn(f64, f64) -> Option<f32>,
    ) -> [f64; 3] {
        let aim = [feet[0], feet[1] + AIM_HEIGHT_M, feet[2]];
        let h = heading + self.yaw_offset;
        let pitch = clear_pitch(aim, h, self.pitch, self.distance, sample);
        orbit_eye(aim, h, pitch, self.distance)
    }

    /// One frame: recentring, damping, ground guard. Returns the eye and its
    /// (heading, pitch) toward the torso.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        feet: [f64; 3],
        runner_heading: f64,
        recentre: Recentre,
        reduced_motion: bool,
        dt: f64,
        sample: &impl Fn(f64, f64) -> Option<f32>,
    ) -> ([f64; 3], f64, f64) {
        let slow = if reduced_motion { 2.0 } else { 1.0 };
        self.idle_s += dt;
        match recentre {
            Recentre::Replay if self.idle_s >= RECENTER_REPLAY_IDLE_S => {
                self.yaw_offset *= (-dt * 3.0 / (RECENTER_FREE_S * slow)).exp();
            }
            Recentre::FreeRun => {
                self.yaw_offset *= (-dt * 3.0 / (RECENTER_FREE_S * slow)).exp();
            }
            _ => {}
        }
        if !self.initialised {
            self.heading = runner_heading;
        } else {
            self.heading = smooth_damp_deg(
                self.heading,
                runner_heading,
                &mut self.heading_velocity,
                DAMP_HEADING_S * slow,
                dt,
            );
        }
        // The position is damped in the runner's frame (the offset from the
        // feet), so a fast replay does not leave the runner behind.
        let target = self.target_eye(feet, self.heading, sample);
        if !self.initialised {
            self.eye = target;
            self.offset = [0, 1, 2].map(|i| target[i] - feet[i]);
            self.initialised = true;
        } else {
            for axis in 0..3 {
                self.offset[axis] = smooth_damp(
                    self.offset[axis],
                    target[axis] - feet[axis],
                    &mut self.velocity[axis],
                    DAMP_POSITION_S * slow,
                    dt,
                );
                self.eye[axis] = feet[axis] + self.offset[axis];
            }
        }
        if let Some(g) = sample(self.eye[0], self.eye[2]) {
            self.eye[1] = self.eye[1].max(f64::from(g) + CAMERA_CLEARANCE_M);
        }
        let aim = [feet[0], feet[1] + AIM_HEIGHT_M, feet[2]];
        let (h, p) = look_at(self.eye, aim);
        (self.eye, h, p)
    }

    /// Jumps to the target (after a seek): no damping lag.
    pub fn snap(&mut self) {
        self.initialised = false;
    }
}

/// Which recentring rule applies this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recentre {
    /// Rejeu playing: after 3 s without mouse action.
    Replay,
    /// Course libre moving forward: progressively, over 1.5 s.
    FreeRun,
    /// Paused, standing, or going backward: never.
    None,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(_x: f64, _y: f64) -> Option<f32> {
        Some(1_000.0)
    }

    #[test]
    fn default_orbits_match_the_spec() {
        let (p, d) = default_orbit(true);
        let eye = orbit_eye([0.0, 1_001.3, 0.0], 0.0, p, d);
        assert!((eye[2] + 7.0).abs() < 1e-9 && (eye[1] - 1_002.2).abs() < 1e-9);
        let (p, d) = default_orbit(false);
        let eye = orbit_eye([0.0, 1.3, 0.0], 90.0, p, d);
        assert!((eye[0] + 5.5).abs() < 1e-9 && (eye[1] - 2.0).abs() < 1e-9);
        let (h, pitch) = look_at(eye, [0.0, 1.3, 0.0]);
        assert!((h - 90.0).abs() < 1e-9 && pitch < 0.0);
    }

    #[test]
    fn distance_and_pitch_are_clamped() {
        assert_eq!(clamp_distance(1.0), 3.0);
        assert_eq!(clamp_distance(40.0), 15.0);
        assert_eq!(zoom(15.0, -3.0), 15.0);
        assert!(zoom(7.0, 1.0) < 7.0);
        assert_eq!(clamp_pitch(-30.0), -10.0);
        assert_eq!(clamp_pitch(80.0), 60.0);
        let mut c = ChaseCamera::new(true, Some(50.0));
        assert_eq!(c.distance, 15.0);
        c.orbit(400.0, 100.0);
        assert!((c.yaw_offset - 40.0).abs() < 1e-9);
        assert_eq!(c.pitch, 60.0);
    }

    #[test]
    fn damping_is_critical_and_settles() {
        // A step of 1: no overshoot, ~reached after 4 smooth times.
        let mut v = 0.0;
        let mut x = 0.0;
        let mut max = 0.0f64;
        for _ in 0..(60.0 * 0.35 * 4.0) as usize {
            x = smooth_damp(x, 1.0, &mut v, 0.35, 1.0 / 60.0);
            max = max.max(x);
        }
        assert!(max <= 1.0 + 1e-9);
        assert!(x > 0.95, "{x}");
        // Half way well before one smooth time is over.
        let (mut v, mut y) = (0.0, 0.0);
        for _ in 0..(60.0 * 0.35) as usize {
            y = smooth_damp(y, 1.0, &mut v, 0.35, 1.0 / 60.0);
        }
        assert!(y > 0.5 && y < 0.9, "{y}");
        let mut hv = 0.0;
        let h = smooth_damp_deg(350.0, 10.0, &mut hv, 0.6, 10.0);
        assert!((delta_deg(h, 10.0)).abs() < 0.1, "{h}");
    }

    #[test]
    fn camera_stays_above_ground_and_rises_to_see_the_torso() {
        // A wall 3 m behind the runner, 6 m high.
        let wall = |_x: f64, y: f64| Some(if y < -3.0 { 1_006.0f32 } else { 1_000.0 });
        let aim = [0.0, 1_001.3, 0.0];
        let p = clear_pitch(aim, 0.0, 7.0, 7.0, &wall);
        let eye = orbit_eye(aim, 0.0, p, 7.0);
        assert!(p > 7.0);
        assert!(!hidden(eye, aim, &wall));
        assert!(eye[1] >= 1_006.0 + 1.2);
        let mut c = ChaseCamera::new(false, None);
        let (eye, _, _) = c.update(
            [0.0, 1_000.0, 0.0],
            0.0,
            Recentre::None,
            false,
            0.016,
            &flat,
        );
        assert!(eye[1] >= 1_001.2);
    }

    #[test]
    fn a_fast_runner_is_not_left_behind() {
        let mut c = ChaseCamera::new(true, None);
        let mut feet = [0.0, 1_000.0, 0.0];
        c.update(feet, 0.0, Recentre::None, false, 0.016, &flat);
        // 70 m/s northward (a 64× replay).
        for _ in 0..120 {
            feet[2] += 70.0 / 60.0;
            c.update(feet, 0.0, Recentre::None, false, 1.0 / 60.0, &flat);
        }
        let d = (c.eye[2] - feet[2]).hypot(c.eye[0] - feet[0]);
        assert!((d - 7.0).abs() < 0.1, "{d}");
    }

    #[test]
    fn recentring_rules() {
        let mut c = ChaseCamera::new(true, None);
        c.update(
            [0.0, 1_000.0, 0.0],
            0.0,
            Recentre::None,
            false,
            0.016,
            &flat,
        );
        c.orbit(90.0, 0.0);
        // Rejeu: nothing during the 3 s after the mouse, then back.
        for _ in 0..170 {
            c.update(
                [0.0, 1_000.0, 0.0],
                0.0,
                Recentre::Replay,
                false,
                1.0 / 60.0,
                &flat,
            );
        }
        assert!((c.yaw_offset - 90.0).abs() < 1e-9);
        for _ in 0..240 {
            c.update(
                [0.0, 1_000.0, 0.0],
                0.0,
                Recentre::Replay,
                false,
                1.0 / 60.0,
                &flat,
            );
        }
        assert!(c.yaw_offset.abs() < 5.0);
        // Paused: never.
        c.orbit(90.0, 0.0);
        let held = c.yaw_offset;
        for _ in 0..600 {
            c.update(
                [0.0, 1_000.0, 0.0],
                0.0,
                Recentre::None,
                false,
                1.0 / 60.0,
                &flat,
            );
        }
        assert!((c.yaw_offset - held).abs() < 1e-9);
        // Course libre: progressive over 1.5 s.
        for _ in 0..90 {
            c.update(
                [0.0, 1_000.0, 0.0],
                0.0,
                Recentre::FreeRun,
                false,
                1.0 / 60.0,
                &flat,
            );
        }
        assert!(c.yaw_offset.abs() < 5.0, "{}", c.yaw_offset);
        // N: the camera looks north.
        c.north(120.0);
        assert!((wrap_deg(120.0 + c.yaw_offset)).abs() < 1e-9);
    }
}
