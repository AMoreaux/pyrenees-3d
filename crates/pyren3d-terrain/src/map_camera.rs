//! Map mode camera (US-16): Google Earth style gestures over the heightmap.
//!
//! The camera keeps the viewer's pose (eye, compass heading, pitch); there
//! is no separate orbit state to drift out of sync. Every gesture anchors on
//! a world point picked at press time and solves for the eye so that point
//! stays under the cursor:
//!
//! * **pan** keeps the altitude: `E' = G − t·r`, with `r` the ray through
//!   the cursor and `t = (G.y − E.y) / r.y`. Exact for any terrain, since
//!   the grabbed point `G` is fixed in the world;
//! * **orbit** keeps the eye–pivot distance `d`: after changing heading and
//!   pitch, `E' = P − d·r(cursor, new orientation)`;
//! * **zoom** moves the eye along the line to the point under the cursor:
//!   `E' = P + (E − P)·k`, `k = exp(amount)`.
//!
//! The frame is the viewer's: X east, Y up, Z north, metres. The camera is
//! left-handed (`look_at_lh`, `perspective_lh`, PR #13): right is
//! `(cos h, 0, −sin h)`, so increasing the heading turns the view toward
//! screen right. [`ray_through`] and [`project`] are the closed forms of the
//! viewer's `camera_view_proj` and of its inverse; the viewer's tests check
//! they agree with the GPU matrix.
//!
//! Terrain samplers take local metres `(x east, y north)` and return the
//! ground in metres, or `None` without data, as in `placement`.

/// World vector, X east, Y up, Z north.
pub type Vec3d = [f64; 3];

/// Eye never closer than this to the ground under it, metres.
pub const MAP_MIN_CLEARANCE_M: f64 = 5.0;
/// Closest the wheel brings the eye to the point under the cursor, metres.
pub const MAP_MIN_DISTANCE_M: f64 = 30.0;
/// Farthest the wheel takes the eye from the point under the cursor, metres.
pub const MAP_MAX_DISTANCE_M: f64 = 40_000.0;
/// Top-down limit: 8° off the vertical, a little relief still visible.
pub const MAP_PITCH_MIN_DEG: f64 = -82.0;
/// Grazing limit: 80° off the vertical, 10° below the horizon.
pub const MAP_PITCH_MAX_DEG: f64 = -10.0;
/// Highest eye altitude in Map mode, metres (absolute).
pub const MAP_MAX_ALTITUDE_M: f64 = 8_000.0;
/// Orbit: degrees of heading per pixel of horizontal drag.
pub const ORBIT_YAW_DEG_PER_PX: f64 = 0.25;
/// Orbit: degrees of pitch per pixel of vertical drag.
pub const ORBIT_TILT_DEG_PER_PX: f64 = 0.2;
/// Wheel: natural-log zoom per normalised pixel (a 100 px notch ≈ ×1.22).
pub const WHEEL_ZOOM_PER_PX: f64 = 0.002;
/// Trackpad pinch (ctrl + wheel): its deltas are small, so a larger gain.
pub const PINCH_ZOOM_PER_PX: f64 = 0.01;
/// `deltaMode` 1 (lines): pixels per line.
pub const WHEEL_LINE_PX: f64 = 33.0;
/// Largest wheel delta taken from one event, normalised pixels.
pub const WHEEL_MAX_PX: f64 = 240.0;
/// Inertia time constant, seconds.
pub const INERTIA_TAU_S: f64 = 0.2;
/// Inertia always stops before this age, seconds.
pub const INERTIA_MAX_S: f64 = 0.9;
/// Wheel glide time constant, seconds.
pub const ZOOM_GLIDE_TAU_S: f64 = 0.1;
/// Shortest double-click flight, seconds.
pub const GOTO_MIN_S: f64 = 0.8;
/// Longest double-click flight, seconds.
pub const GOTO_MAX_S: f64 = 1.5;
/// Double-click flight with `prefers-reduced-motion`: a short jump.
pub const GOTO_REDUCED_S: f64 = 0.2;
/// Double-click: the new eye–point distance is this share of the old one.
pub const GOTO_DISTANCE_FACTOR: f64 = 0.5;
/// Compass click: back to north in this time, seconds.
pub const COMPASS_S: f64 = 0.6;
/// Compass with `prefers-reduced-motion`, seconds.
pub const COMPASS_REDUCED_S: f64 = 0.3;
/// Keyboard orbit (Shift + arrows), degrees per second.
pub const KEY_ORBIT_DEG_S: f64 = 60.0;
/// `+` / `−`: natural-log zoom per key press (×1.28).
pub const KEY_ZOOM_STEP: f64 = 0.25;
/// A ray must go at least this much downward (sine) to anchor a gesture.
const MIN_RAY_DOWN: f64 = 0.002;
/// An orbit pivot is never seen along a ray flatter than this (sine, ~1°).
const ORBIT_MIN_RAY_DOWN: f64 = 0.0175;

/// Camera pose in the viewer frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapPose {
    pub eye: Vec3d,
    /// Compass heading, 0° north, 90° east.
    pub heading_deg: f64,
    /// Negative looks down.
    pub pitch_deg: f64,
}

/// Field of view and CSS size of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub fov_y_deg: f64,
    pub width: f64,
    pub height: f64,
}

impl Lens {
    fn aspect(&self) -> f64 {
        self.width / self.height.max(1e-9)
    }

    fn tan_half(&self) -> f64 {
        (self.fov_y_deg.to_radians() * 0.5).tan()
    }
}

fn add(a: Vec3d, b: Vec3d) -> Vec3d {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Vec3d, b: Vec3d) -> Vec3d {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Vec3d, k: f64) -> Vec3d {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: Vec3d, b: Vec3d) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: Vec3d) -> f64 {
    dot(a, a).sqrt()
}

/// Distance between two points, metres.
pub fn distance(a: Vec3d, b: Vec3d) -> f64 {
    length(sub(a, b))
}

/// View direction for a heading and a pitch (same as the viewer's
/// `camera_forward`).
pub fn forward(heading_deg: f64, pitch_deg: f64) -> Vec3d {
    let (h, p) = (heading_deg.to_radians(), pitch_deg.to_radians());
    [h.sin() * p.cos(), p.sin(), h.cos() * p.cos()]
}

/// `(forward, right, up)` of the left-handed camera: right = up × forward,
/// up' = forward × right, as `Mat4::look_at_lh` builds them.
fn basis(heading_deg: f64, pitch_deg: f64) -> (Vec3d, Vec3d, Vec3d) {
    let f = forward(heading_deg, pitch_deg);
    let h = heading_deg.to_radians();
    let s = [h.cos(), 0.0, -h.sin()];
    let u = [f[1] * s[2], f[2] * s[0] - f[0] * s[2], -f[1] * s[0]];
    (f, s, u)
}

/// Unit direction of the ray through the CSS pixel `(x, y)`.
pub fn ray_through(heading_deg: f64, pitch_deg: f64, lens: &Lens, x: f64, y: f64) -> Vec3d {
    let (f, s, u) = basis(heading_deg, pitch_deg);
    let t = lens.tan_half();
    let ndc_x = x / lens.width * 2.0 - 1.0;
    let ndc_y = 1.0 - y / lens.height * 2.0;
    let d = add(
        f,
        add(scale(s, ndc_x * t * lens.aspect()), scale(u, ndc_y * t)),
    );
    scale(d, 1.0 / length(d))
}

/// CSS pixel of a world point, or `None` behind the camera.
pub fn project(pose: &MapPose, lens: &Lens, world: Vec3d) -> Option<(f64, f64)> {
    let (f, s, u) = basis(pose.heading_deg, pose.pitch_deg);
    let v = sub(world, pose.eye);
    let z = dot(v, f);
    if z <= 1e-6 {
        return None;
    }
    let t = lens.tan_half();
    let ndc_x = dot(v, s) / (z * t * lens.aspect());
    let ndc_y = dot(v, u) / (z * t);
    Some((
        (ndc_x + 1.0) * 0.5 * lens.width,
        (1.0 - ndc_y) * 0.5 * lens.height,
    ))
}

/// Where a ray meets the horizontal plane `y = plane_y`, ahead of it.
pub fn ray_plane(origin: Vec3d, dir: Vec3d, plane_y: f64) -> Option<Vec3d> {
    if dir[1].abs() < 1e-12 {
        return None;
    }
    let t = (plane_y - origin[1]) / dir[1];
    (t > 0.0 && t.is_finite()).then(|| add(origin, scale(dir, t)))
}

/// Heading into `[0, 360)`.
pub fn wrap_heading(heading_deg: f64) -> f64 {
    heading_deg.rem_euclid(360.0)
}

/// Signed turn from `from` to `to` along the shortest arc, in `(−180, 180]`.
pub fn shortest_arc(from_deg: f64, to_deg: f64) -> f64 {
    let delta = (to_deg - from_deg).rem_euclid(360.0);
    if delta > 180.0 {
        delta - 360.0
    } else {
        delta
    }
}

/// Map pitch limits: top-down to just below the horizon.
pub fn clamp_map_pitch(pitch_deg: f64) -> f64 {
    pitch_deg.clamp(MAP_PITCH_MIN_DEG, MAP_PITCH_MAX_DEG)
}

/// Smoothstep ease in and out on `[0, 1]` (double-click flight).
pub fn ease_in_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Ease-out cubic `1 − (1 − t)³` on `[0, 1]` (compass).
pub fn ease_out_cubic(t: f64) -> f64 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Double-click flight duration for an eye–point distance in metres:
/// `clamp(0.8 + 0.22·√km, 0.8, 1.5)` seconds.
pub fn goto_duration_s(distance_m: f64) -> f64 {
    let km = (distance_m.max(0.0) / 1_000.0).sqrt();
    (GOTO_MIN_S + 0.22 * km).clamp(GOTO_MIN_S, GOTO_MAX_S)
}

/// Clock of an animated camera flight. `cancel` stops it for good: the
/// progress no longer advances and the camera stays where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GotoFlight {
    pub elapsed: f64,
    pub duration: f64,
    pub cancelled: bool,
}

impl GotoFlight {
    pub fn new(duration: f64) -> Self {
        Self {
            elapsed: 0.0,
            duration: duration.max(1e-3),
            cancelled: false,
        }
    }

    /// Linear progress in `[0, 1]`.
    pub fn progress(&self) -> f64 {
        (self.elapsed / self.duration).clamp(0.0, 1.0)
    }

    /// Advances by `dt` unless cancelled; returns the progress.
    pub fn advance(&mut self, dt: f64) -> f64 {
        if !self.cancelled {
            self.elapsed = (self.elapsed + dt.max(0.0)).min(self.duration);
        }
        self.progress()
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    pub fn done(&self) -> bool {
        self.progress() >= 1.0
    }
}

/// Keys that cancel an animated flight at once (physical codes): moving,
/// turning, zooming, the compass, mode and home keys, and Escape.
pub fn cancels_flight(code: &str) -> bool {
    matches!(
        code,
        "KeyW"
            | "KeyA"
            | "KeyS"
            | "KeyD"
            | "KeyQ"
            | "KeyE"
            | "KeyC"
            | "Space"
            | "ArrowUp"
            | "ArrowDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "Equal"
            | "Minus"
            | "NumpadAdd"
            | "NumpadSubtract"
            | "KeyN"
            | "KeyG"
            | "KeyH"
            | "Digit1"
            | "Digit2"
            | "Digit3"
            | "Numpad1"
            | "Numpad2"
            | "Numpad3"
            | "Escape"
    )
}

/// `+` / `−` keys to a zoom amount (negative zooms in), or `None`.
pub fn key_zoom_amount(code: &str) -> Option<f64> {
    match code {
        "Equal" | "NumpadAdd" => Some(-KEY_ZOOM_STEP),
        "Minus" | "NumpadSubtract" => Some(KEY_ZOOM_STEP),
        _ => None,
    }
}

/// Shift + arrows to orbit angles for this frame, same signs as the mouse:
/// → turns the scene like a drag to the right (heading decreases), ↓ tilts
/// toward top-down like a drag down (pitch decreases).
pub fn key_orbit(left: bool, right: bool, up: bool, down: bool, dt: f64) -> (f64, f64) {
    let axis = |plus: bool, minus: bool| f64::from(u8::from(plus)) - f64::from(u8::from(minus));
    let step = KEY_ORBIT_DEG_S * dt;
    (-axis(right, left) * step, -axis(down, up) * step)
}

/// Eye at `distance` from `target` looking at it with this orientation: the
/// target is at the centre of the screen.
pub fn eye_looking_at(target: Vec3d, distance: f64, heading_deg: f64, pitch_deg: f64) -> Vec3d {
    sub(target, scale(forward(heading_deg, pitch_deg), distance))
}

/// Heading and pitch that look from `eye` toward `point`.
pub fn aim(eye: Vec3d, point: Vec3d) -> (f64, f64) {
    let d = sub(point, eye);
    let horizontal = (d[0] * d[0] + d[2] * d[2]).sqrt();
    (
        wrap_heading(d[0].atan2(d[2]).to_degrees()),
        d[1].atan2(horizontal.max(1e-9)).to_degrees(),
    )
}

/// Left-drag: the grabbed world point `grab` moves under the cursor `(x, y)`.
/// The altitude and the orientation are kept. `None` when the cursor ray
/// does not go down to the grab altitude (near the horizon, or above it).
pub fn pan_to(pose: &MapPose, lens: &Lens, grab: Vec3d, x: f64, y: f64) -> Option<MapPose> {
    let r = ray_through(pose.heading_deg, pose.pitch_deg, lens, x, y);
    if r[1] > -MIN_RAY_DOWN {
        return None;
    }
    let t = (grab[1] - pose.eye[1]) / r[1];
    if !(t > 0.0 && t <= MAP_MAX_DISTANCE_M * 2.0) {
        return None;
    }
    Some(MapPose {
        eye: sub(grab, scale(r, t)),
        ..*pose
    })
}

/// Shift + left-drag or right-drag: turn by `d_heading`, tilt by `d_pitch`
/// around `pivot`, keeping the eye–pivot distance; the pivot ends under the
/// cursor `(x, y)`: `E' = P − d·r(cursor, new orientation)`.
///
/// Near grazing, a cursor high on the screen would need a ray above the
/// horizon. Rather than refuse the tilt there, the pivot slides down its
/// column to the highest row whose ray still goes down ([`pivot_row`]); it
/// is exactly under the cursor whenever that is possible.
pub fn orbit(
    pose: &MapPose,
    lens: &Lens,
    pivot: Vec3d,
    x: f64,
    y: f64,
    d_heading: f64,
    d_pitch: f64,
) -> MapPose {
    let d = distance(pose.eye, pivot);
    let heading = wrap_heading(pose.heading_deg + d_heading);
    let pitch = clamp_map_pitch(pose.pitch_deg + d_pitch);
    let Some(row) = pivot_row(heading, pitch, lens, x, y) else {
        return *pose;
    };
    let r = ray_through(heading, pitch, lens, x, row);
    MapPose {
        eye: sub(pivot, scale(r, d)),
        heading_deg: heading,
        pitch_deg: pitch,
    }
}

/// Screen row where an orbit pivot can sit in column `x`: the cursor row
/// `y` when its ray goes down by at least ~1°, otherwise the highest row
/// below it that does (bisection). Rows only matter through the ray's
/// slope, which the heading does not change.
pub fn pivot_row(heading_deg: f64, pitch_deg: f64, lens: &Lens, x: f64, y: f64) -> Option<f64> {
    let down =
        |row: f64| ray_through(heading_deg, pitch_deg, lens, x, row)[1] <= -ORBIT_MIN_RAY_DOWN;
    if down(y) {
        return Some(y);
    }
    let mut below = y.max(lens.height);
    if !down(below) {
        below = y.max(lens.height) + 3.0 * lens.height;
        if !down(below) {
            return None;
        }
    }
    let mut above = y;
    for _ in 0..48 {
        let mid = 0.5 * (above + below);
        if down(mid) {
            below = mid;
        } else {
            above = mid;
        }
    }
    Some(below)
}

/// Mouse delta to orbit angles. Dragging right swings the scene right around
/// the pivot: the heading decreases (an increasing heading turns the view
/// toward screen right, so the scene slides left). Dragging down tilts
/// toward top-down (pitch decreases), as in the flight look.
pub fn orbit_angles(dx_px: f64, dy_px: f64) -> (f64, f64) {
    (
        -dx_px * ORBIT_YAW_DEG_PER_PX,
        -dy_px * ORBIT_TILT_DEG_PER_PX,
    )
}

/// [`orbit`], then the terrain: while a ridge or the ground comes between
/// the eye and the pivot, tilt one more degree toward top-down (the pivot
/// stays under the cursor); then [`constrain`] as a last resort.
#[allow(clippy::too_many_arguments)]
pub fn orbit_on_terrain(
    pose: &MapPose,
    lens: &Lens,
    pivot: Vec3d,
    x: f64,
    y: f64,
    d_heading: f64,
    d_pitch: f64,
    sample: impl Fn(f64, f64) -> Option<f32> + Copy,
) -> MapPose {
    let mut candidate = orbit(pose, lens, pivot, x, y, d_heading, d_pitch);
    for _ in 0..90 {
        if is_clear(&candidate, Some(pivot), sample)
            || candidate.pitch_deg <= MAP_PITCH_MIN_DEG + 1e-9
        {
            break;
        }
        let steeper = orbit(&candidate, lens, pivot, x, y, 0.0, -1.0);
        if steeper == candidate {
            break;
        }
        candidate = steeper;
    }
    constrain(&candidate, Some(pivot), sample)
}

/// Wheel: move the eye along the line to `focus` (the point under the
/// cursor), multiplying the distance by `exp(amount)`. The distance stays in
/// `[MAP_MIN_DISTANCE_M, MAP_MAX_DISTANCE_M]`; a camera already outside the
/// range is never pushed further out of it by the gesture.
pub fn zoom_about(pose: &MapPose, focus: Vec3d, amount: f64) -> MapPose {
    let d = distance(pose.eye, focus);
    if d < 1e-6 || !amount.is_finite() {
        return *pose;
    }
    let wanted = d * amount.exp();
    let target = if amount < 0.0 {
        wanted.max(MAP_MIN_DISTANCE_M.min(d))
    } else {
        wanted.min(MAP_MAX_DISTANCE_M.max(d))
    };
    MapPose {
        eye: add(focus, scale(sub(pose.eye, focus), target / d)),
        ..*pose
    }
}

/// Wheel event to a natural-log zoom amount (positive zooms out).
///
/// `delta_mode`: 0 pixels, 1 lines, 2 pages (`page_px` is the viewport
/// height). Each event is clamped so a fast wheel or a page jump cannot fly
/// across the massif. `ctrl` is a trackpad pinch in Chrome and Firefox: its
/// small deltas get a larger gain.
pub fn wheel_zoom_amount(delta_y: f64, delta_mode: u32, ctrl: bool, page_px: f64) -> f64 {
    if !delta_y.is_finite() {
        return 0.0;
    }
    let px = match delta_mode {
        0 => delta_y,
        1 => delta_y * WHEEL_LINE_PX,
        _ => delta_y * page_px.max(1.0),
    }
    .clamp(-WHEEL_MAX_PX, WHEEL_MAX_PX);
    px * if ctrl {
        PINCH_ZOOM_PER_PX
    } else {
        WHEEL_ZOOM_PER_PX
    }
}

/// Lowest eye altitude allowed at `eye`: the ground plus the clearance, and
/// high enough that the segment to `focus` passes over every ridge.
pub fn min_eye_altitude(
    eye: Vec3d,
    focus: Option<Vec3d>,
    sample: impl Fn(f64, f64) -> Option<f32>,
) -> f64 {
    let mut floor =
        sample(eye[0], eye[2]).map_or(f64::NEG_INFINITY, |g| f64::from(g) + MAP_MIN_CLEARANCE_M);
    let Some(focus) = focus else {
        return floor;
    };
    let dx = eye[0] - focus[0];
    let dz = eye[2] - focus[2];
    let len = (dx * dx + dz * dz).sqrt();
    // Too short to have a ridge in between; the clearance covers it.
    if len < 40.0 {
        return floor;
    }
    let n = ((len / 15.0).ceil() as usize).clamp(8, 1024);
    // The focus sits on the ground: the terrain right around it (2 % of the
    // way, 20 to 100 m) is its own slope, not a ridge. Stricter, a bump next
    // to the pivot would forbid any grazing tilt; looser, a real crest close
    // to the target could hide it.
    let skip = (len * 0.02).clamp(20.0, 100.0) / len;
    for i in 1..=n {
        let s = i as f64 / n as f64;
        if s < skip {
            continue;
        }
        let Some(ground) = sample(focus[0] + dx * s, focus[2] + dz * s) else {
            continue;
        };
        // The line from the focus to an eye at altitude Y crosses this
        // sample at focus.y + (Y − focus.y)·s; it must stay above ground.
        let needed = focus[1] + (f64::from(ground) - focus[1]) / s;
        floor = floor.max(needed);
    }
    floor
}

/// True when the eye has its clearance and sees `focus` over the terrain.
pub fn is_clear(
    pose: &MapPose,
    focus: Option<Vec3d>,
    sample: impl Fn(f64, f64) -> Option<f32>,
) -> bool {
    pose.eye[1] >= min_eye_altitude(pose.eye, focus, sample) - 1e-6
}

/// Lifts the eye straight up until it is clear of the ground under it and
/// of any ridge between it and `focus` (the target or gesture anchor), then
/// caps it at [`MAP_MAX_ALTITUDE_M`].
pub fn constrain(
    pose: &MapPose,
    focus: Option<Vec3d>,
    sample: impl Fn(f64, f64) -> Option<f32>,
) -> MapPose {
    let floor = min_eye_altitude(pose.eye, focus, sample);
    let mut out = *pose;
    if out.eye[1] < floor {
        out.eye[1] = floor;
    }
    out.eye[1] = out.eye[1].min(MAP_MAX_ALTITUDE_M);
    out
}

/// Double-click: the clicked point becomes the target, at the centre of the
/// screen, `GOTO_DISTANCE_FACTOR` times closer, heading and tilt kept.
pub fn goto_pose(pose: &MapPose, point: Vec3d) -> MapPose {
    let d = (distance(pose.eye, point) * GOTO_DISTANCE_FACTOR)
        .clamp(MAP_MIN_DISTANCE_M, MAP_MAX_DISTANCE_M);
    MapPose {
        eye: eye_looking_at(point, d, pose.heading_deg, pose.pitch_deg),
        ..*pose
    }
}

/// A pose looking at `target` at the centre of the screen, made clear of
/// the terrain: while a ridge hides the target or the eye lacks clearance,
/// look at it from 1° higher (same distance, still centred); then
/// [`constrain`] as a last resort (a plain vertical lift would push the
/// view far past the target at low pitch).
pub fn centred_on_terrain(
    pose: &MapPose,
    target: Vec3d,
    sample: impl Fn(f64, f64) -> Option<f32> + Copy,
) -> MapPose {
    let mut out = *pose;
    let d = distance(out.eye, target);
    while !is_clear(&out, Some(target), sample) && out.pitch_deg > MAP_PITCH_MIN_DEG {
        out.pitch_deg = (out.pitch_deg - 1.0).max(MAP_PITCH_MIN_DEG);
        out.eye = eye_looking_at(target, d, out.heading_deg, out.pitch_deg);
    }
    constrain(&out, Some(target), sample)
}

/// [`goto_pose`] over the terrain ([`centred_on_terrain`]).
pub fn goto_on_terrain(
    pose: &MapPose,
    point: Vec3d,
    sample: impl Fn(f64, f64) -> Option<f32> + Copy,
) -> MapPose {
    centred_on_terrain(&goto_pose(pose, point), point, sample)
}

/// Compass: pose at animation progress `t` (0..1, already eased) of the
/// return to north, rotating around `target` (the centre of the screen) by
/// the shortest arc. `start` is the pose when the compass was clicked.
pub fn north_pose(start: &MapPose, target: Vec3d, t: f64) -> MapPose {
    let d = distance(start.eye, target);
    let heading = wrap_heading(start.heading_deg + shortest_arc(start.heading_deg, 0.0) * t);
    MapPose {
        eye: eye_looking_at(target, d, heading, start.pitch_deg),
        heading_deg: heading,
        pitch_deg: start.pitch_deg,
    }
}

/// Keyboard pan in Map mode: `(dx east, dz north)` for this frame. `right`
/// and `forward` are axes in −1..=1 along the view's ground directions; the
/// speed follows the distance to the target, ×3 with Shift.
pub fn key_pan(
    heading_deg: f64,
    right: f64,
    forward_axis: f64,
    target_distance: f64,
    fast: bool,
    dt: f64,
) -> (f64, f64) {
    let len = (right * right + forward_axis * forward_axis).sqrt();
    if len < 1e-9 {
        return (0.0, 0.0);
    }
    let mut speed = (target_distance * 0.6).clamp(40.0, 6_000.0);
    if fast {
        speed *= 3.0;
    }
    let h = heading_deg.to_radians();
    let (fx, fz) = (h.sin(), h.cos());
    let (rx, rz) = (h.cos(), -h.sin());
    let k = speed * dt / len;
    (
        (rx * right + fx * forward_axis) * k,
        (rz * right + fz * forward_axis) * k,
    )
}

/// Velocity carried after a drag, decaying exponentially. It stops for good
/// before `INERTIA_MAX_S` or when it falls under 1 % of its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inertia {
    velocity: Vec3d,
    start_speed: f64,
    age_s: f64,
}

impl Inertia {
    pub fn new(velocity: Vec3d) -> Self {
        Self {
            velocity,
            start_speed: length(velocity),
            age_s: 0.0,
        }
    }

    pub fn velocity(&self) -> Vec3d {
        self.velocity
    }

    pub fn active(&self) -> bool {
        self.start_speed > 0.0
            && self.age_s < INERTIA_MAX_S
            && length(self.velocity) > self.start_speed * 0.01
    }

    /// Displacement over `dt` (the exact integral of the decaying velocity),
    /// or `None` once stopped.
    pub fn step(&mut self, dt: f64) -> Option<Vec3d> {
        if !self.active() || dt <= 0.0 {
            return None;
        }
        let dt = dt.min(INERTIA_MAX_S - self.age_s);
        let decay = (-dt / INERTIA_TAU_S).exp();
        let moved = scale(self.velocity, INERTIA_TAU_S * (1.0 - decay));
        self.velocity = scale(self.velocity, decay);
        self.age_s += dt;
        Some(moved)
    }
}

/// Velocity of a dragged quantity from its recent samples, for inertia.
#[derive(Clone, Debug, Default)]
pub struct VelocityTracker {
    samples: Vec<(f64, Vec3d)>,
}

/// Samples older than this are forgotten, seconds.
const VELOCITY_WINDOW_S: f64 = 0.1;
/// A release this long after the last movement throws nothing, seconds.
const VELOCITY_STALE_S: f64 = 0.08;

impl VelocityTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// Cumulative value at time `t_s`.
    pub fn push(&mut self, t_s: f64, value: Vec3d) {
        self.samples.push((t_s, value));
        self.samples.retain(|(t, _)| t_s - *t <= VELOCITY_WINDOW_S);
    }

    /// Velocity at release time `now_s`; zero when the pointer had stopped.
    pub fn velocity(&self, now_s: f64) -> Vec3d {
        let (Some(first), Some(last)) = (self.samples.first(), self.samples.last()) else {
            return [0.0; 3];
        };
        let span = last.0 - first.0;
        if now_s - last.0 > VELOCITY_STALE_S || span < 0.008 {
            return [0.0; 3];
        }
        scale(sub(last.1, first.1), 1.0 / span)
    }
}

/// Wheel zoom spread over a few frames; what is left glides out
/// exponentially and is gone well within a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoomGlide {
    remaining: f64,
}

impl ZoomGlide {
    pub fn add(&mut self, amount: f64) {
        self.remaining += amount;
    }

    pub fn clear(&mut self) {
        self.remaining = 0.0;
    }

    pub fn active(&self) -> bool {
        self.remaining != 0.0
    }

    /// Share of the zoom to apply this frame.
    pub fn step(&mut self, dt: f64) -> f64 {
        if self.remaining == 0.0 {
            return 0.0;
        }
        let take = self.remaining * (1.0 - (-dt.max(0.0) / ZOOM_GLIDE_TAU_S).exp());
        if (self.remaining - take).abs() < 1e-4 {
            let all = self.remaining;
            self.remaining = 0.0;
            return all;
        }
        self.remaining -= take;
        take
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::intersect_terrain;

    const LENS: Lens = Lens {
        fov_y_deg: 55.0,
        width: 1440.0,
        height: 900.0,
    };

    fn flat(_x: f64, _y: f64) -> Option<f32> {
        Some(2_000.0)
    }

    fn sloped(x: f64, y: f64) -> Option<f32> {
        Some((2_000.0 + 0.3 * x + 0.1 * y) as f32)
    }

    fn pose() -> MapPose {
        MapPose {
            eye: [1_000.0, 4_100.0, 5_000.0],
            heading_deg: 185.0,
            pitch_deg: -25.0,
        }
    }

    fn hit(pose: &MapPose, x: f64, y: f64, sample: impl Fn(f64, f64) -> Option<f32>) -> Vec3d {
        let r = ray_through(pose.heading_deg, pose.pitch_deg, &LENS, x, y);
        let h = intersect_terrain(pose.eye, r, sample, 60_000.0).expect("terrain under the cursor");
        [h.x, f64::from(h.ground_m), h.y]
    }

    fn assert_under(pose: &MapPose, world: Vec3d, x: f64, y: f64, tol: f64) {
        let (px, py) = project(pose, &LENS, world).expect("in front");
        assert!(
            (px - x).abs() < tol && (py - y).abs() < tol,
            "expected ({x}, {y}), got ({px}, {py})"
        );
    }

    #[test]
    fn projection_and_ray_are_inverse() {
        let p = pose();
        for (x, y) in [(0.0, 0.0), (720.0, 450.0), (1_300.0, 820.0), (100.0, 700.0)] {
            let r = ray_through(p.heading_deg, p.pitch_deg, &LENS, x, y);
            let world = add(p.eye, scale(r, 3_000.0));
            assert_under(&p, world, x, y, 1e-6);
        }
        // The centre ray is the view direction.
        let r = ray_through(p.heading_deg, p.pitch_deg, &LENS, 720.0, 450.0);
        let f = forward(p.heading_deg, p.pitch_deg);
        assert!(distance(r, f) < 1e-12);
    }

    /// PR #13: looking north, east is on the right.
    #[test]
    fn east_is_right_when_looking_north() {
        let p = MapPose {
            eye: [0.0, 100.0, 0.0],
            heading_deg: 0.0,
            pitch_deg: -3.0,
        };
        let (x, _) = project(&p, &LENS, [1_000.0, 0.0, 3_000.0]).unwrap();
        assert!(x > 720.0);
    }

    #[test]
    fn pan_keeps_the_grabbed_point_under_the_cursor_on_a_flat_plane() {
        let p = pose();
        let grab = hit(&p, 500.0, 600.0, flat);
        let mut current = p;
        for (x, y) in [
            (560.0, 620.0),
            (700.0, 520.0),
            (1_100.0, 700.0),
            (300.0, 800.0),
        ] {
            current = pan_to(&current, &LENS, grab, x, y).expect("pan");
            assert_under(&current, grab, x, y, 1e-6);
            assert!((current.eye[1] - p.eye[1]).abs() < 1e-9, "altitude kept");
            assert_eq!(current.heading_deg, p.heading_deg);
            // The cursor still hits the same terrain point.
            let again = hit(&current, x, y, flat);
            assert!(distance(again, grab) < 0.5, "{again:?} vs {grab:?}");
        }
    }

    #[test]
    fn pan_keeps_the_grabbed_point_under_the_cursor_on_a_slope() {
        let p = pose();
        let grab = hit(&p, 500.0, 600.0, sloped);
        let mut current = p;
        for (x, y) in [(700.0, 520.0), (900.0, 640.0)] {
            current = pan_to(&current, &LENS, grab, x, y).expect("pan");
            current = constrain(&current, Some(grab), sloped);
            assert_under(&current, grab, x, y, 2.0);
        }
    }

    #[test]
    fn pan_refuses_a_cursor_above_the_horizon() {
        let p = pose();
        let grab = hit(&p, 500.0, 600.0, flat);
        assert!(pan_to(&p, &LENS, grab, 500.0, 5.0).is_none());
    }

    #[test]
    fn orbit_keeps_the_pivot_under_the_cursor_for_yaw_and_tilt() {
        let p = pose();
        // Off-centre pivot.
        let (x, y) = (1_000.0, 650.0);
        let pivot = hit(&p, x, y, flat);
        let d = distance(p.eye, pivot);
        let yawed = orbit(&p, &LENS, pivot, x, y, 30.0, 0.0);
        assert_under(&yawed, pivot, x, y, 1e-6);
        assert!((distance(yawed.eye, pivot) - d).abs() < 1e-6);
        assert!((shortest_arc(p.heading_deg, yawed.heading_deg) - 30.0).abs() < 1e-9);
        let tilted = orbit(&p, &LENS, pivot, x, y, 0.0, -20.0);
        assert_under(&tilted, pivot, x, y, 1e-6);
        assert!((distance(tilted.eye, pivot) - d).abs() < 1e-6);
        assert!((tilted.pitch_deg - (p.pitch_deg - 20.0)).abs() < 1e-9);
        // The cursor moved meanwhile: the pivot follows it.
        let moved = orbit(&p, &LENS, pivot, 1_050.0, 600.0, 5.0, 5.0);
        assert_under(&moved, pivot, 1_050.0, 600.0, 1e-6);
    }

    /// Dragging right swings the scene right: a point beyond the pivot moves
    /// right on screen. Dragging down tilts toward top-down.
    #[test]
    fn orbit_signs_follow_the_mouse() {
        let p = pose();
        let (x, y) = (720.0, 450.0);
        let pivot = hit(&p, x, y, flat);
        let beyond = add(pivot, scale(forward(p.heading_deg, 0.0), 5_000.0));
        let before = project(&p, &LENS, beyond).unwrap().0;
        let (dh, dp) = orbit_angles(40.0, 0.0);
        let after = project(&orbit(&p, &LENS, pivot, x, y, dh, dp), &LENS, beyond)
            .unwrap()
            .0;
        assert!(after > before, "before {before} after {after}");
        let (_, dp) = orbit_angles(0.0, 30.0);
        assert!(dp < 0.0);
        assert!(orbit(&p, &LENS, pivot, x, y, 0.0, dp).pitch_deg < p.pitch_deg);
    }

    #[test]
    fn tilt_stops_at_top_down_and_grazing() {
        let p = pose();
        let (x, y) = (720.0, 450.0);
        let pivot = hit(&p, x, y, flat);
        let down = orbit(&p, &LENS, pivot, x, y, 0.0, -500.0);
        assert_eq!(down.pitch_deg, MAP_PITCH_MIN_DEG);
        assert_under(&down, pivot, x, y, 1e-6);
        let up = orbit(&p, &LENS, pivot, x, y, 0.0, 500.0);
        assert_eq!(up.pitch_deg, MAP_PITCH_MAX_DEG);
        assert!(up.eye[1] > pivot[1], "never under the pivot");
        // Pivot high on the screen: grazing would put the cursor ray above
        // the horizon. The tilt still goes to grazing; the pivot slides down
        // its column to the highest row seen from above (~1° down).
        let high = (900.0, 120.0);
        let pivot = hit(&p, high.0, high.1, flat);
        let grazing = orbit(&p, &LENS, pivot, high.0, high.1, 0.0, 500.0);
        assert_eq!(grazing.pitch_deg, MAP_PITCH_MAX_DEG);
        let (px, py) = project(&grazing, &LENS, pivot).expect("in front");
        assert!((px - high.0).abs() < 1e-6, "same column: {px}");
        assert!(py > high.1 && py < LENS.height, "slid down: {py}");
        let r = ray_through(grazing.heading_deg, grazing.pitch_deg, &LENS, px, py);
        assert!((r[1] + ORBIT_MIN_RAY_DOWN).abs() < 1e-6, "{r:?}");
        assert!(grazing.eye[1] > pivot[1]);
        // A tilt that is possible keeps the pivot exactly under the cursor.
        let fine = orbit(&p, &LENS, pivot, high.0, high.1, 0.0, -10.0);
        assert_under(&fine, pivot, high.0, high.1, 1e-6);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_and_is_multiplicative() {
        let p = pose();
        let (x, y) = (1_200.0, 700.0);
        let focus = hit(&p, x, y, sloped);
        let d = distance(p.eye, focus);
        let zoomed = zoom_about(&p, focus, (0.5_f64).ln());
        assert!((distance(zoomed.eye, focus) - d * 0.5).abs() < 1e-6);
        assert_under(&zoomed, focus, x, y, 1e-6);
        let twice = zoom_about(&zoomed, focus, (0.5_f64).ln());
        assert!((distance(twice.eye, focus) - d * 0.25).abs() < 1e-6);
        let out = zoom_about(&p, focus, (3.0_f64).ln());
        assert!((distance(out.eye, focus) - d * 3.0).abs() < 1e-6);
        assert_under(&out, focus, x, y, 1e-6);
    }

    #[test]
    fn zoom_clamps_to_min_and_max_distance() {
        let p = pose();
        let focus = hit(&p, 720.0, 450.0, flat);
        let near = zoom_about(&p, focus, -50.0);
        assert!((distance(near.eye, focus) - MAP_MIN_DISTANCE_M).abs() < 1e-6);
        let far = zoom_about(&p, focus, 50.0);
        assert!((distance(far.eye, focus) - MAP_MAX_DISTANCE_M).abs() < 1e-6);
        // Already inside the minimum: zooming in does not push out.
        let close = MapPose {
            eye: eye_looking_at(focus, 10.0, p.heading_deg, p.pitch_deg),
            ..p
        };
        let still = zoom_about(&close, focus, -1.0);
        assert!((distance(still.eye, focus) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn the_eye_stays_five_metres_above_the_ground() {
        let low = MapPose {
            eye: [0.0, 1_990.0, 0.0],
            heading_deg: 0.0,
            pitch_deg: -20.0,
        };
        let fixed = constrain(&low, None, flat);
        assert!((fixed.eye[1] - (2_000.0 + MAP_MIN_CLEARANCE_M)).abs() < 1e-9);
        // Already high: untouched.
        assert_eq!(constrain(&pose(), None, flat), pose());
        // Zooming into a slope ends above it.
        let p = pose();
        let focus = hit(&p, 720.0, 450.0, sloped);
        let zoomed = constrain(&zoom_about(&p, focus, -50.0), Some(focus), sloped);
        let ground = f64::from(sloped(zoomed.eye[0], zoomed.eye[2]).unwrap());
        assert!(zoomed.eye[1] >= ground + MAP_MIN_CLEARANCE_M - 1e-9);
    }

    /// A 3 000 m wall between the eye and the target: the eye is lifted until
    /// the segment clears it.
    #[test]
    fn a_ridge_between_the_eye_and_the_target_lifts_the_camera() {
        let ridge = |x: f64, _y: f64| {
            Some(if (x - 500.0).abs() < 30.0 {
                3_000.0
            } else {
                2_000.0
            })
        };
        let target = [0.0, 2_000.0, 0.0];
        let p = MapPose {
            eye: [1_000.0, 2_500.0, 0.0],
            heading_deg: 270.0,
            pitch_deg: -26.0,
        };
        assert!(!is_clear(&p, Some(target), ridge));
        let fixed = constrain(&p, Some(target), ridge);
        assert!(is_clear(&fixed, Some(target), ridge));
        // The line target → eye passes the crest above 3 000 m (checked at
        // the 15 m sampling step, half the DEM posting).
        for x in [485.0, 500.0, 515.0] {
            let s = x / 1_000.0;
            let line = target[1] + (fixed.eye[1] - target[1]) * s;
            assert!(line >= 3_000.0 - 1e-6, "x {x}: {line}");
        }
        // Without the ridge nothing moves.
        assert_eq!(constrain(&p, Some(target), flat), p);
    }

    #[test]
    fn orbit_on_terrain_tilts_down_instead_of_diving_behind_a_ridge() {
        // A wall north of the pivot; the camera orbits until the wall would
        // come between them.
        let wall = |_x: f64, y: f64| {
            Some(if (y - 600.0).abs() < 40.0 {
                2_600.0
            } else {
                2_000.0
            })
        };
        let pivot = [0.0, 2_000.0, 0.0];
        let start = MapPose {
            eye: eye_looking_at(pivot, 2_000.0, 90.0, -15.0),
            heading_deg: 90.0,
            pitch_deg: -15.0,
        };
        let (x, y) = (720.0, 450.0);
        assert!(is_clear(&start, Some(pivot), wall));
        // Swing to look south: the eye ends up north, behind the wall.
        let turned = orbit_on_terrain(&start, &LENS, pivot, x, y, 90.0, 0.0, wall);
        assert!(is_clear(&turned, Some(pivot), wall));
        assert!(turned.pitch_deg < start.pitch_deg, "tilted toward top-down");
        assert_under(&turned, pivot, x, y, 1e-3);
    }

    #[test]
    fn compass_returns_north_by_the_shortest_arc_around_the_target() {
        assert_eq!(shortest_arc(350.0, 0.0), 10.0);
        assert_eq!(shortest_arc(10.0, 0.0), -10.0);
        assert_eq!(shortest_arc(185.0, 0.0), 175.0);
        assert_eq!(shortest_arc(175.0, 0.0), -175.0);
        let target = [200.0, 2_400.0, -300.0];
        let start = MapPose {
            eye: eye_looking_at(target, 3_000.0, 300.0, -30.0),
            heading_deg: 300.0,
            pitch_deg: -30.0,
        };
        let centre = (LENS.width * 0.5, LENS.height * 0.5);
        let mut previous = start.heading_deg;
        for i in 0..=10 {
            let pose = north_pose(&start, target, ease_in_out(f64::from(i) / 10.0));
            assert_under(&pose, target, centre.0, centre.1, 1e-6);
            assert!((distance(pose.eye, target) - 3_000.0).abs() < 1e-6);
            // 300° → 360°: always increasing, never through 180°.
            let step = shortest_arc(previous, pose.heading_deg);
            assert!(step >= -1e-9, "step {step}");
            previous = pose.heading_deg;
        }
        let end = north_pose(&start, target, 1.0);
        assert!(shortest_arc(end.heading_deg, 0.0).abs() < 1e-9);
    }

    /// A centred view with a ridge in front of the target: the view tilts
    /// down instead of lifting past it (used by the double-click flight).
    #[test]
    fn centred_on_terrain_tilts_down_over_a_ridge() {
        let ridge = |_x: f64, y: f64| {
            Some(if (y + 1_500.0).abs() < 200.0 {
                3_400.0
            } else {
                2_800.0
            })
        };
        let target = [0.0, 2_800.0, 0.0];
        let start = MapPose {
            eye: eye_looking_at(target, 7_000.0, 180.0, -10.0),
            heading_deg: 180.0,
            pitch_deg: -10.0,
        };
        assert!(is_clear(&start, Some(target), ridge));
        let end = north_pose(&start, target, 1.0);
        assert!(
            !is_clear(&end, Some(target), ridge),
            "the ridge is in the way"
        );
        let fixed = centred_on_terrain(&end, target, ridge);
        assert!(is_clear(&fixed, Some(target), ridge));
        assert_under(&fixed, target, 720.0, 450.0, 1e-6);
        assert!(fixed.pitch_deg < -10.0);
        assert!(shortest_arc(fixed.heading_deg, 0.0).abs() < 1e-9);
    }

    #[test]
    fn inertia_decays_and_stops_within_a_second() {
        let mut inertia = Inertia::new([800.0, 0.0, -300.0]);
        let mut travelled = 0.0;
        let mut time = 0.0;
        let mut last_speed = length(inertia.velocity());
        while let Some(step) = inertia.step(1.0 / 60.0) {
            travelled += length(step);
            time += 1.0 / 60.0;
            let speed = length(inertia.velocity());
            assert!(speed < last_speed);
            last_speed = speed;
            assert!(time < 1.0, "still moving at {time}");
        }
        assert!(!inertia.active());
        assert!(time < 1.0);
        // It coasts about v·τ.
        let expected = length([800.0, 0.0, -300.0]) * INERTIA_TAU_S;
        assert!(
            (travelled - expected).abs() / expected < 0.05,
            "{travelled}"
        );
        assert!(Inertia::new([0.0; 3]).step(0.016).is_none());
    }

    #[test]
    fn a_release_after_the_pointer_stopped_throws_nothing() {
        let mut tracker = VelocityTracker::new();
        tracker.push(0.00, [0.0, 0.0, 0.0]);
        tracker.push(0.02, [10.0, 0.0, 0.0]);
        tracker.push(0.04, [20.0, 0.0, 0.0]);
        let v = tracker.velocity(0.05);
        assert!((v[0] - 500.0).abs() < 1e-6, "{v:?}");
        assert_eq!(tracker.velocity(0.30), [0.0; 3]);
        tracker.clear();
        assert_eq!(tracker.velocity(0.0), [0.0; 3]);
    }

    #[test]
    fn wheel_glide_applies_all_of_the_zoom_within_a_second() {
        let mut glide = ZoomGlide::default();
        glide.add(0.4);
        let mut total = 0.0;
        let mut time = 0.0;
        while glide.active() {
            total += glide.step(1.0 / 60.0);
            time += 1.0 / 60.0;
            assert!(time < 1.0);
        }
        assert!((total - 0.4).abs() < 1e-12);
    }

    #[test]
    fn wheel_deltas_are_normalised() {
        // One Chrome notch (100 px) ≈ one Firefox notch (3 lines).
        let pixels = wheel_zoom_amount(100.0, 0, false, 900.0);
        let lines = wheel_zoom_amount(3.0, 1, false, 900.0);
        assert!((pixels - 0.2).abs() < 1e-12);
        assert!((lines / pixels - 0.99).abs() < 0.01);
        // A page is clamped like any large delta.
        let page = wheel_zoom_amount(1.0, 2, false, 900.0);
        assert!((page - WHEEL_MAX_PX * WHEEL_ZOOM_PER_PX).abs() < 1e-12);
        assert!((wheel_zoom_amount(-5_000.0, 0, false, 900.0) + 0.48).abs() < 1e-12);
        // Scrolling down zooms out.
        assert!(pixels > 0.0);
        // Pinch: ctrl + small deltas, a larger gain, same direction.
        let pinch = wheel_zoom_amount(-4.0, 0, true, 900.0);
        assert!((pinch + 0.04).abs() < 1e-12);
        assert_eq!(wheel_zoom_amount(f64::NAN, 0, false, 900.0), 0.0);
    }

    #[test]
    fn double_click_centres_the_point_and_halves_the_distance() {
        let p = pose();
        let point = hit(&p, 1_100.0, 700.0, flat);
        let to = goto_pose(&p, point);
        assert_under(&to, point, 720.0, 450.0, 1e-6);
        assert!((distance(to.eye, point) - distance(p.eye, point) * 0.5).abs() < 1e-6);
        assert_eq!((to.heading_deg, to.pitch_deg), (p.heading_deg, p.pitch_deg));
        let close = MapPose {
            eye: eye_looking_at(point, 40.0, 0.0, -30.0),
            heading_deg: 0.0,
            pitch_deg: -30.0,
        };
        assert!((distance(goto_pose(&close, point).eye, point) - MAP_MIN_DISTANCE_M).abs() < 1e-6);
    }

    #[test]
    fn double_click_behind_a_ridge_tilts_down_and_keeps_the_point_centred() {
        // A wall 300 m in front of the point, between it and the new eye.
        let wall = |_x: f64, y: f64| {
            Some(if (y - 300.0).abs() < 30.0 {
                2_500.0
            } else {
                2_000.0
            })
        };
        let point = [0.0, 2_000.0, 0.0];
        let pose = MapPose {
            eye: eye_looking_at(point, 6_000.0, 180.0, -12.0),
            heading_deg: 180.0,
            pitch_deg: -12.0,
        };
        assert!(!is_clear(&goto_pose(&pose, point), Some(point), wall));
        let to = goto_on_terrain(&pose, point, wall);
        assert!(is_clear(&to, Some(point), wall));
        assert!(to.pitch_deg < pose.pitch_deg);
        assert_under(&to, point, 720.0, 450.0, 1e-6);
        assert!((distance(to.eye, point) - 3_000.0).abs() < 1e-6);
    }

    #[test]
    fn keyboard_pan_follows_the_view_on_the_ground() {
        // Looking east, forward is +X; right is south (−Z).
        let (dx, dz) = key_pan(90.0, 0.0, 1.0, 1_000.0, false, 0.5);
        assert!(dx > 0.0 && dz.abs() < 1e-9);
        let (dx, dz) = key_pan(90.0, 1.0, 0.0, 1_000.0, false, 0.5);
        assert!(dx.abs() < 1e-9 && dz < 0.0);
        let slow = key_pan(0.0, 0.0, 1.0, 1_000.0, false, 0.1).1;
        let fast = key_pan(0.0, 0.0, 1.0, 1_000.0, true, 0.1).1;
        assert!((fast / slow - 3.0).abs() < 1e-9);
        assert_eq!(key_pan(0.0, 0.0, 0.0, 1_000.0, false, 0.1), (0.0, 0.0));
    }

    #[test]
    fn aim_looks_at_the_point() {
        let (h, p) = aim([0.0, 100.0, 0.0], [100.0, 0.0, 0.0]);
        assert!((h - 90.0).abs() < 1e-9 && (p + 45.0).abs() < 1e-9);
    }

    #[test]
    fn ray_plane_only_ahead() {
        assert_eq!(
            ray_plane([0.0, 10.0, 0.0], [0.0, -1.0, 0.0], 0.0),
            Some([0.0, 0.0, 0.0])
        );
        assert_eq!(ray_plane([0.0, 10.0, 0.0], [0.0, 1.0, 0.0], 0.0), None);
    }

    #[test]
    fn tilt_limits_are_8_and_80_degrees_off_the_vertical() {
        assert_eq!(90.0 + MAP_PITCH_MIN_DEG, 8.0);
        assert_eq!(90.0 + MAP_PITCH_MAX_DEG, 80.0);
        assert_eq!(clamp_map_pitch(-90.0), -82.0);
        assert_eq!(clamp_map_pitch(0.0), -10.0);
        assert_eq!(clamp_map_pitch(-45.0), -45.0);
    }

    #[test]
    fn the_eye_never_goes_above_8000_m() {
        let high = MapPose {
            eye: [0.0, 12_000.0, 0.0],
            heading_deg: 0.0,
            pitch_deg: -45.0,
        };
        assert_eq!(constrain(&high, None, flat).eye[1], MAP_MAX_ALTITUDE_M);
        // Zooming far out ends at the ceiling.
        let p = pose();
        let focus = hit(&p, 720.0, 450.0, flat);
        let out = constrain(&zoom_about(&p, focus, 5.0), Some(focus), flat);
        assert!(out.eye[1] <= MAP_MAX_ALTITUDE_M);
        // Below it nothing changes.
        assert_eq!(constrain(&p, None, flat), p);
    }

    #[test]
    fn compass_ease_out_cubic_decelerates() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        let mut previous_value = 0.0;
        let mut previous_slope = f64::INFINITY;
        for i in 1..=100 {
            let t = f64::from(i) / 100.0;
            let value = ease_out_cubic(t);
            assert!(value > previous_value, "monotone at {t}");
            let slope = value - previous_value;
            assert!(slope < previous_slope, "decelerating at {t}");
            previous_value = value;
            previous_slope = slope;
        }
        assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-12);
    }

    #[test]
    fn north_keeps_the_target_tilt_and_altitude() {
        let target = [200.0, 2_400.0, -300.0];
        let start = MapPose {
            eye: eye_looking_at(target, 3_000.0, 120.0, -35.0),
            heading_deg: 120.0,
            pitch_deg: -35.0,
        };
        for i in 0..=10 {
            let pose = north_pose(&start, target, ease_out_cubic(f64::from(i) / 10.0));
            assert_eq!(pose.pitch_deg, start.pitch_deg);
            assert!((pose.eye[1] - start.eye[1]).abs() < 1e-9);
            assert_under(&pose, target, 720.0, 450.0, 1e-6);
        }
    }

    #[test]
    fn double_click_easing_is_symmetric_in_then_out() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-12);
        for i in 0..=50 {
            let t = f64::from(i) / 100.0;
            assert!((ease_in_out(t) + ease_in_out(1.0 - t) - 1.0).abs() < 1e-12);
        }
        let speed = |t: f64| (ease_in_out(t + 1e-4) - ease_in_out(t)) / 1e-4;
        for i in 1..50 {
            let t = f64::from(i) / 100.0;
            assert!(speed(t) > speed(t - 0.01), "accelerating at {t}");
            let u = 0.5 + t;
            assert!(speed(u) < speed(u - 0.01), "decelerating at {u}");
        }
    }

    #[test]
    fn double_click_duration_follows_the_distance() {
        let close = |a: f64, b: f64| (a - b).abs() < 0.03;
        assert!(close(goto_duration_s(0.0), 0.8));
        assert!(close(goto_duration_s(1_000.0), 1.0));
        assert!(close(goto_duration_s(4_000.0), 1.25));
        assert!(close(goto_duration_s(10_100.0), 1.5));
        assert_eq!(goto_duration_s(50_000.0), GOTO_MAX_S);
        assert_eq!(goto_duration_s(-5.0), GOTO_MIN_S);
        let mut previous = 0.0;
        for i in 0..200 {
            let d = goto_duration_s(f64::from(i) * 100.0);
            assert!(d >= previous && (GOTO_MIN_S..=GOTO_MAX_S).contains(&d));
            previous = d;
        }
    }

    /// The double-click path over a ridge, clamped at each step: the eye is
    /// never below the ground + 5 m.
    #[test]
    fn the_flight_path_stays_above_the_ground() {
        let ridge = |x: f64, _y: f64| {
            Some(if (x - 1_500.0).abs() < 100.0 {
                3_200.0
            } else {
                2_000.0
            })
        };
        let point = [3_000.0, 2_000.0, 0.0];
        let from = [0.0, 2_100.0, 0.0];
        let to = eye_looking_at(point, 300.0, 90.0, -20.0);
        let mut clock = GotoFlight::new(goto_duration_s(distance(from, point)));
        while !clock.done() {
            let t = ease_in_out(clock.advance(1.0 / 60.0));
            let eye = [
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
                from[2] + (to[2] - from[2]) * t,
            ];
            let pose = constrain(
                &MapPose {
                    eye,
                    heading_deg: 90.0,
                    pitch_deg: -20.0,
                },
                Some(point),
                ridge,
            );
            let ground = f64::from(ridge(pose.eye[0], pose.eye[2]).unwrap());
            assert!(pose.eye[1] >= ground + MAP_MIN_CLEARANCE_M - 1e-9, "t {t}");
        }
    }

    #[test]
    fn a_cancelled_flight_stops_where_it_is() {
        let mut clock = GotoFlight::new(1.0);
        assert!((clock.advance(0.25) - 0.25).abs() < 1e-12);
        clock.cancel();
        assert!(clock.cancelled);
        assert!((clock.advance(0.5) - 0.25).abs() < 1e-12);
        assert!((clock.progress() - 0.25).abs() < 1e-12);
        assert!(!clock.done());
        for code in [
            "KeyW",
            "KeyA",
            "KeyS",
            "KeyD",
            "ArrowUp",
            "ArrowLeft",
            "Equal",
            "Minus",
            "NumpadAdd",
            "NumpadSubtract",
            "KeyN",
            "KeyG",
            "Digit1",
            "Digit2",
            "Digit3",
            "KeyH",
            "Space",
            "KeyC",
            "Escape",
        ] {
            assert!(cancels_flight(code), "{code}");
        }
        for code in ["KeyT", "KeyL", "ShiftLeft", "Slash"] {
            assert!(!cancels_flight(code), "{code}");
        }
    }

    #[test]
    fn keyboard_orbit_and_zoom_follow_the_mouse_signs() {
        let (dh, dp) = key_orbit(false, true, false, false, 0.5);
        let (mh, _) = orbit_angles(10.0, 0.0);
        assert!(dh < 0.0 && mh < 0.0 && dp == 0.0);
        let (_, dp) = key_orbit(false, false, false, true, 0.5);
        let (_, mp) = orbit_angles(0.0, 10.0);
        assert!(dp < 0.0 && mp < 0.0);
        assert_eq!(key_orbit(true, true, true, true, 0.5), (0.0, 0.0));
        assert!(key_zoom_amount("Equal").unwrap() < 0.0);
        assert!(key_zoom_amount("NumpadAdd").unwrap() < 0.0);
        assert!(key_zoom_amount("Minus").unwrap() > 0.0);
        assert!(key_zoom_amount("NumpadSubtract").unwrap() > 0.0);
        assert_eq!(key_zoom_amount("KeyL"), None);
    }
}
