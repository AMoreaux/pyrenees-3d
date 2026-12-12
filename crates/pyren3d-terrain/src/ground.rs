//! Ground walking (US-05): terrain following, walking speed, keys, bounds.
//!
//! Everything here is plain arithmetic on local metres (X east, Y north) and
//! `KeyboardEvent.code` strings, so it is unit-tested natively. The viewer
//! feeds it the loaded `u16` tiles and the keys that are down.
//!
//! Heading follows the viewer: 0° is north, 90° is east. Forward is
//! `(sin h, cos h)` in `(east, north)`, right is `(cos h, −sin h)`.

use std::collections::HashMap;

use crate::encoding::u16_to_meters;
use crate::peaks::format_metres;
use crate::projection::LocalProjection;
use crate::quadtree::{QuadtreeLayout, TileId};
use crate::tileindex::Wgs84Bounds;

/// Eye above the heightmap, metres.
pub const EYE_HEIGHT_M: f32 = 1.7;
/// Walking pace, metres per second.
pub const WALK_SPEED_MPS: f32 = 1.4;
/// Shift multiplies the walking pace (1.4 → 4.2 m/s).
pub const RUN_MULTIPLIER: f32 = 3.0;
/// Field of view on foot. Flight keeps 55°.
pub const GROUND_FOV_DEG: f32 = 70.0;
/// Time constant of the eye lowering when the ground drops away (LOD changes,
/// walking downhill). Rising ground lifts the eye at once.
pub const EYE_SMOOTHING_S: f32 = 0.15;
/// Uphill slope at which the pace reaches its floor of [`MIN_SLOPE_FACTOR`].
pub const SLOPE_SLOWDOWN_DEG: f32 = 45.0;
pub const MIN_SLOPE_FACTOR: f32 = 0.3;
/// Steeper uphill steps are refused.
pub const MAX_STEP_SLOPE_DEG: f32 = 50.0;
/// Pitch limits on foot.
pub const GROUND_PITCH_MIN_DEG: f32 = -85.0;
pub const GROUND_PITCH_MAX_DEG: f32 = 85.0;
/// Ground → flight lifts the camera this far above the ground.
pub const FLIGHT_LIFT_M: f32 = 300.0;
/// Pitch after the lift back to flight.
pub const FLIGHT_RETURN_PITCH_DEG: f32 = -20.0;
/// Horizontal distance used for the slope under the feet. Leaf posting is
/// about 18 m, so 10 m either side spans the local cell.
const SLOPE_PROBE_M: f64 = 10.0;

/// Landing is refused on slopes at or above this, degrees.
pub const LANDING_MAX_SLOPE_DEG: f32 = 22.0;
/// Default landing spot: Plan de la Besurta (about 1900 m, nearly flat),
/// the spot used in the Designer spec for the ground screen.
pub const DEFAULT_LANDING_LON: f64 = 0.6499;
pub const DEFAULT_LANDING_LAT: f64 = 42.6788;
/// Summit the default landing faces (Aneto).
pub const DEFAULT_FACING_LON: f64 = 0.65665;
pub const DEFAULT_FACING_LAT: f64 = 42.63115;
/// Search for a gentle cell around the default spot: ring spacing and reach.
const LANDING_SEARCH_STEP_M: f64 = 30.0;
const LANDING_SEARCH_MAX_M: f64 = 3000.0;

/// Where flight → ground puts the walker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub x: f64,
    pub y: f64,
    /// `Some` when the default spot was used: face this heading (degrees).
    pub heading_deg: Option<f32>,
}

/// Heading (0° north, 90° east) from `from` to `to`, local metres.
pub fn heading_towards(from: (f64, f64), to: (f64, f64)) -> f32 {
    let deg = (to.0 - from.0).atan2(to.1 - from.1).to_degrees();
    deg.rem_euclid(360.0) as f32
}

fn is_walkable(x: f64, y: f64, sample: &impl Fn(f64, f64) -> Option<f32>) -> bool {
    slope_at(x, y, 0.0, sample).is_some_and(|reading| reading.slope_deg < LANDING_MAX_SLOPE_DEG)
}

/// Pick the landing spot. The camera's own ground point is used when it is
/// inside `bounds` and gentle; otherwise the nearest gentle cell around
/// `default` (searched in rings), facing `facing`.
pub fn choose_landing(
    camera: (f64, f64),
    default: (f64, f64),
    facing: (f64, f64),
    bounds: &AreaBounds,
    sample: impl Fn(f64, f64) -> Option<f32>,
) -> Landing {
    if camera.0.is_finite()
        && camera.1.is_finite()
        && bounds.contains(camera.0, camera.1)
        && is_walkable(camera.0, camera.1, &sample)
    {
        return Landing {
            x: camera.0,
            y: camera.1,
            heading_deg: None,
        };
    }
    let (dx, dy) = bounds.clamp(default.0, default.1);
    let mut spot = (dx, dy);
    if !is_walkable(dx, dy, &sample) {
        let rings = (LANDING_SEARCH_MAX_M / LANDING_SEARCH_STEP_M) as i32;
        'search: for ring in 1..=rings {
            let mut best: Option<(f64, f64, f64)> = None;
            for j in -ring..=ring {
                for i in -ring..=ring {
                    if i.abs().max(j.abs()) != ring {
                        continue;
                    }
                    let x = dx + f64::from(i) * LANDING_SEARCH_STEP_M;
                    let y = dy + f64::from(j) * LANDING_SEARCH_STEP_M;
                    if !bounds.contains(x, y) || !is_walkable(x, y, &sample) {
                        continue;
                    }
                    let d = (x - dx).hypot(y - dy);
                    if best.is_none_or(|(_, _, bd)| d < bd) {
                        best = Some((x, y, d));
                    }
                }
            }
            if let Some((x, y, _)) = best {
                spot = (x, y);
                break 'search;
            }
        }
    }
    Landing {
        x: spot.0,
        y: spot.1,
        heading_deg: Some(heading_towards(spot, facing)),
    }
}

/// Camera mode. `Map` orbits the terrain (US-16, the default), `Flight` is
/// free flight (US-04), `Ground` walks (US-05), `Trail` follows the runner
/// (US-22, the fourth segment of decision 22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    Map,
    Flight,
    Ground,
    Trail,
}

impl CameraMode {
    /// Value of `body[data-mode]` and of the pill buttons' `data-mode`.
    pub fn as_str(self) -> &'static str {
        match self {
            CameraMode::Map => "carte",
            CameraMode::Flight => "vol",
            CameraMode::Ground => "sol",
            CameraMode::Trail => "trail",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "carte" => Some(CameraMode::Map),
            "vol" => Some(CameraMode::Flight),
            "sol" => Some(CameraMode::Ground),
            "trail" => Some(CameraMode::Trail),
            _ => None,
        }
    }

    /// Next mode for `G`: Carte → Vol → Au sol → Trail → Carte, the order
    /// of the segments in the selector (decision 22).
    pub fn next(self) -> Self {
        match self {
            CameraMode::Map => CameraMode::Flight,
            CameraMode::Flight => CameraMode::Ground,
            CameraMode::Ground => CameraMode::Trail,
            CameraMode::Trail => CameraMode::Map,
        }
    }
}

/// What a mode key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeCommand {
    /// `G`: the next mode in the cycle.
    Cycle,
    Set(CameraMode),
}

/// Physical mode keys: `G` cycles; the digits follow the order of the mode
/// bar (US-33, P1-2): `1` is the map, `2` flight, `3` ground, `4` the Trail.
/// These are positions, so the AZERTY `&` / `é` / `"` / `'` keys (unshifted
/// top row) work too.
pub fn mode_command(code: &str) -> Option<ModeCommand> {
    match code {
        "KeyG" => Some(ModeCommand::Cycle),
        _ => mode_digit_target(code).map(ModeCommand::Set),
    }
}

/// The modes of the bottom bar, in its order (Carte, Vol, Au sol, Trail):
/// the digit of a mode is its position, from 1.
pub const MODE_BAR: [CameraMode; 4] = [
    CameraMode::Map,
    CameraMode::Flight,
    CameraMode::Ground,
    CameraMode::Trail,
];

/// The digit key (1 to 4) of a mode, its position in the mode bar.
pub fn mode_digit(mode: CameraMode) -> u8 {
    MODE_BAR
        .iter()
        .position(|m| *m == mode)
        .map_or(0, |i| i as u8 + 1)
}

/// The mode of `Digit1`…`Digit4` (top row or numeric keypad).
pub fn mode_digit_target(code: &str) -> Option<CameraMode> {
    let digit = code
        .strip_prefix("Digit")
        .or_else(|| code.strip_prefix("Numpad"))?;
    let n: usize = digit.parse().ok()?;
    (1..=MODE_BAR.len()).contains(&n).then(|| MODE_BAR[n - 1])
}

/// Mode after `command` from `current`.
pub fn apply_mode_command(current: CameraMode, command: ModeCommand) -> CameraMode {
    match command {
        ModeCommand::Cycle => current.next(),
        ModeCommand::Set(mode) => mode,
    }
}

/// Walking keys that are down, by physical position (`KeyboardEvent.code`).
///
/// `KeyW` is the key labelled Z on AZERTY and `KeyA` the one labelled Q, so
/// ZQSD walks there without a layout setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WalkKeys {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub run: bool,
}

impl WalkKeys {
    pub fn from_codes<'a>(codes: impl IntoIterator<Item = &'a str>) -> Self {
        let mut keys = WalkKeys::default();
        for code in codes {
            match code {
                "KeyW" | "ArrowUp" => keys.forward = true,
                "KeyS" | "ArrowDown" => keys.back = true,
                "KeyA" | "ArrowLeft" => keys.left = true,
                "KeyD" | "ArrowRight" => keys.right = true,
                "ShiftLeft" | "ShiftRight" => keys.run = true,
                _ => {}
            }
        }
        keys
    }

    /// `(right, forward)` in −1..=1. Opposite keys cancel.
    pub fn axes(self) -> (f32, f32) {
        let axis = |plus: bool, minus: bool| f32::from(u8::from(plus)) - f32::from(u8::from(minus));
        (axis(self.right, self.left), axis(self.forward, self.back))
    }

    pub fn moving(self) -> bool {
        self.axes() != (0.0, 0.0)
    }
}

/// Keys the ground mode reads, for `preventDefault` and flight interruption.
pub fn is_walk_key(code: &str) -> bool {
    matches!(
        code,
        "KeyW" | "KeyA" | "KeyS" | "KeyD" | "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight"
    )
}

/// Nominal pace: 1.4 m/s, or 4.2 m/s with Shift.
pub fn walk_speed(run: bool) -> f32 {
    if run {
        WALK_SPEED_MPS * RUN_MULTIPLIER
    } else {
        WALK_SPEED_MPS
    }
}

/// Horizontal displacement `(east, north)` for one frame on flat ground.
/// Diagonals are normalised, so W+D is not faster than W.
pub fn walk_displacement(keys: WalkKeys, heading_deg: f32, dt: f32) -> (f64, f64) {
    let (side, ahead) = keys.axes();
    let len = side.hypot(ahead);
    if len == 0.0 || dt <= 0.0 || !dt.is_finite() {
        return (0.0, 0.0);
    }
    let (side, ahead) = (side / len, ahead / len);
    let h = heading_deg.to_radians();
    let east = ahead * h.sin() + side * h.cos();
    let north = ahead * h.cos() - side * h.sin();
    let step = walk_speed(keys.run) * dt;
    (f64::from(east * step), f64::from(north * step))
}

/// Pace multiplier for a step that climbs at `uphill_deg` (negative is
/// downhill). `None` means the step is refused: steeper than 50°.
pub fn slope_factor(uphill_deg: f32) -> Option<f32> {
    if uphill_deg > MAX_STEP_SLOPE_DEG {
        return None;
    }
    if uphill_deg <= 0.0 {
        return Some(1.0);
    }
    Some((1.0 - uphill_deg / SLOPE_SLOWDOWN_DEG).clamp(MIN_SLOPE_FACTOR, 1.0))
}

/// Area the walker may stand in, local metres. The WGS 84 box of the
/// tileset, intersected with the quadtree square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaBounds {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

impl AreaBounds {
    pub fn new(projection: &LocalProjection, layout: &QuadtreeLayout, box_: Wgs84Bounds) -> Self {
        let (x0, y0) = projection.to_local(box_.west, box_.south);
        let (x1, y1) = projection.to_local(box_.east, box_.north);
        let (sx0, sy0) = (layout.origin_x, layout.origin_y);
        let (sx1, sy1) = (sx0 + layout.root_size_m, sy0 + layout.root_size_m);
        let min_x = x0.min(x1).max(sx0);
        let max_x = x0.max(x1).min(sx1);
        let min_y = y0.min(y1).max(sy0);
        let max_y = y0.max(y1).min(sy1);
        if min_x <= max_x && min_y <= max_y {
            Self {
                min_x,
                max_x,
                min_y,
                max_y,
            }
        } else {
            // Box outside the square: fall back to the tileset extent.
            Self {
                min_x: sx0,
                max_x: sx1,
                min_y: sy0,
                max_y: sy1,
            }
        }
    }

    pub fn for_layout(layout: &QuadtreeLayout, box_: Wgs84Bounds) -> Self {
        Self::new(&layout.projection, layout, box_)
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        (self.min_x..=self.max_x).contains(&x) && (self.min_y..=self.max_y).contains(&y)
    }

    /// Nearest point inside the area. Non-finite input goes to the centre.
    pub fn clamp(&self, x: f64, y: f64) -> (f64, f64) {
        let cx = (self.min_x + self.max_x) * 0.5;
        let cy = (self.min_y + self.max_y) * 0.5;
        let x = if x.is_finite() { x } else { cx };
        let y = if y.is_finite() { y } else { cy };
        (
            x.clamp(self.min_x, self.max_x),
            y.clamp(self.min_y, self.max_y),
        )
    }
}

/// Ground height under `(x, y)`: the finest loaded tile that covers the point,
/// bilinear between its four posts.
///
/// A nodata post is left out and the remaining weights are renormalised. When
/// all four posts of that cell are nodata, the next coarser loaded tile is
/// tried. `None` only when no loaded level has data there or the point is
/// outside the quadtree.
pub fn ground_height(
    layout: &QuadtreeLayout,
    tiles: &HashMap<TileId, Vec<u16>>,
    x: f64,
    y: f64,
) -> Option<f32> {
    ground_height_and_level(layout, tiles, x, y).map(|(height, _)| height)
}

/// [`ground_height`] with the quadtree level of the tile that answered, so a
/// draped line knows which resolution its heights come from (US-23).
pub fn ground_height_and_level(
    layout: &QuadtreeLayout,
    tiles: &HashMap<TileId, Vec<u16>>,
    x: f64,
    y: f64,
) -> Option<(f32, u32)> {
    if !x.is_finite() || !y.is_finite() || layout.root_size_m <= 0.0 {
        return None;
    }
    let (ox, oy) = (layout.origin_x, layout.origin_y);
    let root = layout.root_size_m;
    if x < ox || y < oy || x > ox + root || y > oy + root {
        return None;
    }
    for level in (0..=layout.max_level).rev() {
        let n = layout.tiles_per_side(level);
        let size = layout.tile_size(level);
        let tx = (((x - ox) / size).floor().max(0.0) as u32).min(n - 1);
        let ty = (((y - oy) / size).floor().max(0.0) as u32).min(n - 1);
        let id = TileId {
            level,
            x: tx,
            y: ty,
        };
        let Some(heights) = tiles.get(&id) else {
            continue;
        };
        if let Some(height) = sample_tile_lenient(layout, heights, id, x, y) {
            return Some((height, level));
        }
    }
    None
}

/// Bilinear sample that skips nodata posts. See [`ground_height`].
pub fn sample_tile_lenient(
    layout: &QuadtreeLayout,
    heights: &[u16],
    id: TileId,
    x: f64,
    y: f64,
) -> Option<f32> {
    let n = layout.samples();
    if heights.len() != (n * n) as usize || !layout.contains_tile(id) {
        return None;
    }
    let (ox, oy) = layout.tile_origin(id);
    let size = layout.tile_size(id.level);
    if size <= 0.0 || x < ox || y < oy || x > ox + size || y > oy + size {
        return None;
    }
    let seg = f64::from(layout.segments);
    let fx = ((x - ox) / size * seg).clamp(0.0, seg);
    let fr = ((oy + size - y) / size * seg).clamp(0.0, seg);
    let c0 = (fx.floor() as u32).min(layout.segments);
    let r0 = (fr.floor() as u32).min(layout.segments);
    let c1 = (c0 + 1).min(layout.segments);
    let r1 = (r0 + 1).min(layout.segments);
    let tx = fx - f64::from(c0);
    let ty = fr - f64::from(r0);
    let corners = [
        (c0, r0, (1.0 - tx) * (1.0 - ty)),
        (c1, r0, tx * (1.0 - ty)),
        (c0, r1, (1.0 - tx) * ty),
        (c1, r1, tx * ty),
    ];
    let mut sum = 0.0f64;
    let mut weight = 0.0f64;
    let mut plain_sum = 0.0f64;
    let mut plain_count = 0u32;
    for (col, row, w) in corners {
        if let Some(metres) = u16_to_meters(heights[(row * n + col) as usize]) {
            sum += f64::from(metres) * w;
            weight += w;
            plain_sum += f64::from(metres);
            plain_count += 1;
        }
    }
    if weight > 1e-9 {
        Some((sum / weight) as f32)
    } else if plain_count > 0 {
        // Exactly on a nodata post: its valid neighbours in the cell.
        Some((plain_sum / f64::from(plain_count)) as f32)
    } else {
        None
    }
}

/// Eye height that follows the ground at [`EYE_HEIGHT_M`].
///
/// Rising ground lifts the eye immediately, so it is never below
/// `ground + 1.7 m`. Falling ground lowers it with a 0.15 s time constant.
/// Where the heightmap has no answer, the last known ground is kept; before
/// any sample, `fallback`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeFollower {
    ground: Option<f32>,
    eye: Option<f32>,
}

impl EyeFollower {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget the smoothing, e.g. on entering ground mode.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn ground(&self) -> Option<f32> {
        self.ground
    }

    /// Ground under the walker this frame, after the nodata fallback.
    pub fn resolve_ground(&self, sampled: Option<f32>, fallback: f32) -> f32 {
        sampled
            .filter(|value| value.is_finite())
            .or(self.ground)
            .unwrap_or(fallback)
    }

    /// New eye height (Y) for this frame.
    pub fn update(&mut self, sampled: Option<f32>, fallback: f32, dt: f32) -> f32 {
        let ground = self.resolve_ground(sampled, fallback);
        self.ground = Some(ground);
        let target = ground + EYE_HEIGHT_M;
        let eye = match self.eye {
            Some(previous) if previous > target && dt.is_finite() && dt > 0.0 => {
                let keep = (-dt / EYE_SMOOTHING_S).exp();
                target + (previous - target) * keep
            }
            Some(previous) if previous > target && dt == 0.0 => previous,
            _ => target,
        };
        let eye = eye.max(target);
        self.eye = Some(eye);
        eye
    }
}

/// Result of one walking step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkStep {
    /// New position, local metres, inside the bounds.
    pub x: f64,
    pub y: f64,
    /// Uphill angle of the step when it was refused (steeper than 50°).
    pub refused_deg: Option<f32>,
}

/// Move the walker one frame: flat pace from the keys, slowed uphill,
/// refused on a wall, clamped to `bounds`.
pub fn walk_step(
    x: f64,
    y: f64,
    keys: WalkKeys,
    heading_deg: f32,
    dt: f32,
    bounds: &AreaBounds,
    sample: impl Fn(f64, f64) -> Option<f32>,
) -> WalkStep {
    let (x, y) = bounds.clamp(x, y);
    let stay = WalkStep {
        x,
        y,
        refused_deg: None,
    };
    let (dx, dy) = walk_displacement(keys, heading_deg, dt);
    if dx == 0.0 && dy == 0.0 {
        return stay;
    }
    let (tx, ty) = bounds.clamp(x + dx, y + dy);
    let run = (tx - x).hypot(ty - y);
    if run < 1e-9 {
        return stay;
    }
    let factor = match (sample(x, y), sample(tx, ty)) {
        (Some(h0), Some(h1)) => {
            let uphill = ((f64::from(h1 - h0)).atan2(run)).to_degrees() as f32;
            match slope_factor(uphill) {
                Some(factor) => factor,
                None => {
                    return WalkStep {
                        refused_deg: Some(uphill),
                        ..stay
                    }
                }
            }
        }
        _ => 1.0,
    };
    let f = f64::from(factor);
    let (nx, ny) = bounds.clamp(x + (tx - x) * f, y + (ty - y) * f);
    WalkStep {
        x: nx,
        y: ny,
        refused_deg: None,
    }
}

/// Slope under the feet and along the heading, degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlopeReading {
    /// Steepest slope, 0..90.
    pub slope_deg: f32,
    /// Signed slope along the heading: positive climbs.
    pub ahead_deg: f32,
}

pub fn slope_at(
    x: f64,
    y: f64,
    heading_deg: f32,
    sample: impl Fn(f64, f64) -> Option<f32>,
) -> Option<SlopeReading> {
    let d = SLOPE_PROBE_M;
    let east = sample(x + d, y)?;
    let west = sample(x - d, y)?;
    let north = sample(x, y + d)?;
    let south = sample(x, y - d)?;
    let gx = f64::from(east - west) / (2.0 * d);
    let gy = f64::from(north - south) / (2.0 * d);
    let h = f64::from(heading_deg).to_radians();
    let along = gx * h.sin() + gy * h.cos();
    Some(SlopeReading {
        slope_deg: gx.hypot(gy).atan().to_degrees() as f32,
        ahead_deg: along.atan().to_degrees() as f32,
    })
}

/// Pitch on foot, clamped to ±85°.
pub fn clamp_ground_pitch(pitch_deg: f32) -> f32 {
    if pitch_deg.is_finite() {
        pitch_deg.clamp(GROUND_PITCH_MIN_DEG, GROUND_PITCH_MAX_DEG)
    } else {
        0.0
    }
}

/// True when a key event comes from a field the user types into. Shortcuts
/// must not act there. `tag_name` is `Element.tagName` (any case).
pub fn is_text_entry(tag_name: &str, content_editable: bool) -> bool {
    content_editable
        || tag_name.eq_ignore_ascii_case("input")
        || tag_name.eq_ignore_ascii_case("textarea")
        || tag_name.eq_ignore_ascii_case("select")
}

/// The three lines of the ground HUD, in French.
///
/// ```text
/// Au sol · 42,6788° N 0,6499° E
/// Alt. 1 900 m · pente 8° ↗
/// Marche 1,4 m/s · Maj ×3 (4,2 m/s)
/// ```
pub fn ground_hud_lines(
    lon: f64,
    lat: f64,
    ground_m: f32,
    slope: Option<SlopeReading>,
    run: bool,
    refused_deg: Option<f32>,
) -> [String; 3] {
    let ns = if lat < 0.0 { "S" } else { "N" };
    let ew = if lon < 0.0 { "O" } else { "E" };
    let position = format!(
        "Au sol · {}° {ns} {}° {ew}",
        decimal_fr(lat.abs(), 4),
        decimal_fr(lon.abs(), 4)
    );
    let mut altitude = format!("Alt. {}", format_metres(f64::from(ground_m).round()));
    if let Some(slope) = slope {
        altitude.push_str(&format!(" · pente {:.0}°", slope.slope_deg));
        if slope.ahead_deg >= 2.0 {
            altitude.push_str(" ↗");
        } else if slope.ahead_deg <= -2.0 {
            altitude.push_str(" ↘");
        }
    }
    let pace = match refused_deg {
        Some(deg) => format!("Pente trop raide ({deg:.0}°)"),
        None if run => format!(
            "Course {} m/s · Maj ×{}",
            decimal_fr(f64::from(walk_speed(true)), 1),
            RUN_MULTIPLIER as u32
        ),
        None => format!(
            "Marche {} m/s · Maj ×{} ({} m/s)",
            decimal_fr(f64::from(walk_speed(false)), 1),
            RUN_MULTIPLIER as u32,
            decimal_fr(f64::from(walk_speed(true)), 1)
        ),
    };
    [position, altitude, pace]
}

fn decimal_fr(value: f64, places: usize) -> String {
    format!("{value:.places$}").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{meters_to_u16, NODATA_U16};

    fn landing_bounds() -> AreaBounds {
        AreaBounds {
            min_x: -5000.0,
            max_x: 5000.0,
            min_y: -5000.0,
            max_y: 5000.0,
        }
    }

    #[test]
    fn landing_keeps_a_gentle_spot_inside_the_area() {
        let l = choose_landing(
            (100.0, 200.0),
            (0.0, 0.0),
            (0.0, 1000.0),
            &landing_bounds(),
            |_, _| Some(1500.0),
        );
        assert_eq!((l.x, l.y, l.heading_deg), (100.0, 200.0, None));
    }

    #[test]
    fn landing_leaves_a_steep_or_outside_spot_for_the_default() {
        // 45° slope towards the north for y > 1000, flat otherwise.
        let sample = |_: f64, y: f64| Some(if y > 1000.0 { y as f32 } else { 1000.0 });
        let steep = choose_landing(
            (0.0, 3000.0),
            (0.0, 0.0),
            (1000.0, 0.0),
            &landing_bounds(),
            sample,
        );
        assert_eq!((steep.x, steep.y), (0.0, 0.0));
        assert!((steep.heading_deg.unwrap() - 90.0).abs() < 1e-3);
        let outside = choose_landing(
            (9000.0, 0.0),
            (0.0, 0.0),
            (0.0, 1000.0),
            &landing_bounds(),
            |_, _| Some(1000.0),
        );
        assert_eq!((outside.x, outside.y), (0.0, 0.0));
        assert!(outside.heading_deg.unwrap().abs() < 1e-3);
    }

    #[test]
    fn landing_searches_for_the_nearest_gentle_cell_around_the_default() {
        // Steep everywhere with |x| < 100 (45°), flat beyond.
        let sample = |x: f64, _: f64| Some(if x.abs() < 100.0 { x as f32 } else { 1000.0 });
        let l = choose_landing(
            (50.0, 50.0),
            (0.0, 0.0),
            (0.0, 1000.0),
            &landing_bounds(),
            sample,
        );
        assert!(l.x.abs() >= 90.0 && l.x.abs() <= 150.0, "x {}", l.x);
        assert!(l.heading_deg.is_some());
    }

    #[test]
    fn heading_towards_uses_north_zero_east_ninety() {
        assert!(heading_towards((0.0, 0.0), (0.0, 10.0)).abs() < 1e-4);
        assert!((heading_towards((0.0, 0.0), (10.0, 0.0)) - 90.0).abs() < 1e-4);
        assert!((heading_towards((0.0, 0.0), (0.0, -10.0)) - 180.0).abs() < 1e-4);
        assert!((heading_towards((0.0, 0.0), (-10.0, 0.0)) - 270.0).abs() < 1e-4);
    }

    fn flat(_: f64, _: f64) -> Option<f32> {
        Some(2_000.0)
    }

    fn square_layout(max_level: u32, segments: u32) -> QuadtreeLayout {
        QuadtreeLayout {
            projection: LocalProjection::local_equirectangular(0.615, 42.64),
            origin_x: 0.0,
            origin_y: 0.0,
            root_size_m: 1_000.0,
            max_level,
            segments,
        }
    }

    fn root() -> TileId {
        TileId {
            level: 0,
            x: 0,
            y: 0,
        }
    }

    /// Heights rise 100 m per column eastward from 1 000 m. Row 0 is north.
    fn ramp(layout: &QuadtreeLayout) -> Vec<u16> {
        let n = layout.samples();
        let mut heights = Vec::new();
        for _row in 0..n {
            for col in 0..n {
                heights.push(meters_to_u16(1_000.0 + col as f32 * 100.0));
            }
        }
        heights
    }

    fn big_bounds() -> AreaBounds {
        AreaBounds {
            min_x: -1e6,
            max_x: 1e6,
            min_y: -1e6,
            max_y: 1e6,
        }
    }

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn eye_sits_1_7_m_above_the_ground() {
        let mut eye = EyeFollower::new();
        assert!((eye.update(Some(2_000.0), 0.0, 0.016) - 2_001.7).abs() < 1e-3);
        assert!((eye.update(Some(2_000.0), 0.0, 0.016) - 2_001.7).abs() < 1e-3);
    }

    #[test]
    fn rising_ground_lifts_the_eye_at_once() {
        let mut eye = EyeFollower::new();
        eye.update(Some(2_000.0), 0.0, 0.016);
        let y = eye.update(Some(2_050.0), 0.0, 0.016);
        assert!((y - 2_051.7).abs() < 1e-3, "{y}");
    }

    #[test]
    fn falling_ground_is_smoothed_but_never_below_eye_height() {
        let mut eye = EyeFollower::new();
        eye.update(Some(2_000.0), 0.0, 0.016);
        let y = eye.update(Some(1_990.0), 0.0, 0.016);
        assert!(y > 1_991.7 && y < 2_001.7, "{y}");
        let mut last = y;
        for _ in 0..120 {
            last = eye.update(Some(1_990.0), 0.0, 0.016);
            assert!(last >= 1_991.7 - 1e-3);
        }
        assert!((last - 1_991.7).abs() < 0.01, "{last}");
    }

    #[test]
    fn eye_never_goes_below_the_ground_for_any_dt() {
        let mut eye = EyeFollower::new();
        let grounds = [1_000.0, 1_300.0, 900.0, 3_000.0, 3_000.5, 1.0];
        for (i, &g) in grounds.iter().enumerate() {
            for dt in [0.0, 0.001, 0.1, 5.0, f32::NAN] {
                let y = eye.update(Some(g), 0.0, dt);
                assert!(y >= g + EYE_HEIGHT_M - 1e-3, "step {i} dt {dt}: {y} vs {g}");
            }
        }
    }

    #[test]
    fn nodata_keeps_the_last_ground_then_the_fallback() {
        let mut fresh = EyeFollower::new();
        assert!((fresh.update(None, 941.7, 0.016) - 943.4).abs() < 1e-3);
        let mut eye = EyeFollower::new();
        eye.update(Some(2_500.0), 941.7, 0.016);
        let y = eye.update(None, 941.7, 0.016);
        assert!((y - 2_501.7).abs() < 1e-3, "{y}");
        assert_eq!(eye.ground(), Some(2_500.0));
        let y = eye.update(Some(f32::NAN), 941.7, 0.016);
        assert!((y - 2_501.7).abs() < 1e-3, "{y}");
    }

    #[test]
    fn ground_height_is_bilinear_between_posts() {
        let layout = square_layout(0, 4);
        let mut tiles = HashMap::new();
        tiles.insert(root(), ramp(&layout));
        // Posts every 250 m: column 1 is at x = 250 m, 1 100 m high.
        let on_post = ground_height(&layout, &tiles, 250.0, 500.0).unwrap();
        assert!((on_post - 1_100.0).abs() < 1e-3, "{on_post}");
        let between = ground_height(&layout, &tiles, 125.0, 100.0).unwrap();
        assert!((between - 1_050.0).abs() < 1e-3, "{between}");
        let quarter = ground_height(&layout, &tiles, 312.5, 731.0).unwrap();
        assert!((quarter - 1_125.0).abs() < 1e-3, "{quarter}");
        assert!(ground_height(&layout, &tiles, -1.0, 500.0).is_none());
        assert!(ground_height(&layout, &tiles, 500.0, 1_000.5).is_none());
        assert!(ground_height(&layout, &tiles, f64::NAN, 500.0).is_none());
    }

    #[test]
    fn bilinear_mixes_both_axes() {
        let layout = square_layout(0, 1);
        // 2 × 2 posts. Row 0 is north: NW 1000, NE 1100, SW 1200, SE 1500.
        let heights = vec![
            meters_to_u16(1_000.0),
            meters_to_u16(1_100.0),
            meters_to_u16(1_200.0),
            meters_to_u16(1_500.0),
        ];
        let mut tiles = HashMap::new();
        tiles.insert(root(), heights);
        let centre = ground_height(&layout, &tiles, 500.0, 500.0).unwrap();
        assert!((centre - 1_200.0).abs() < 1e-3, "{centre}");
        let sw = ground_height(&layout, &tiles, 0.0, 0.0).unwrap();
        assert!((sw - 1_200.0).abs() < 1e-3, "{sw}");
        let ne = ground_height(&layout, &tiles, 1_000.0, 1_000.0).unwrap();
        assert!((ne - 1_100.0).abs() < 1e-3, "{ne}");
    }

    #[test]
    fn the_finest_loaded_tile_wins() {
        let layout = square_layout(1, 2);
        let n = layout.samples() as usize;
        let mut tiles = HashMap::new();
        tiles.insert(root(), vec![meters_to_u16(1_000.0); n * n]);
        let sw = TileId {
            level: 1,
            x: 0,
            y: 0,
        };
        tiles.insert(sw, vec![meters_to_u16(1_234.0); n * n]);
        let fine = ground_height(&layout, &tiles, 100.0, 100.0).unwrap();
        assert!((fine - 1_234.0).abs() < 1e-3, "{fine}");
        // North-east quarter is only covered by the root.
        let coarse = ground_height(&layout, &tiles, 900.0, 900.0).unwrap();
        assert!((coarse - 1_000.0).abs() < 1e-3, "{coarse}");
    }

    #[test]
    fn nodata_posts_are_skipped_and_coarser_tiles_fill_holes() {
        let layout = square_layout(1, 2);
        let n = layout.samples() as usize;
        let mut tiles = HashMap::new();
        tiles.insert(root(), vec![meters_to_u16(1_000.0); n * n]);
        let sw = TileId {
            level: 1,
            x: 0,
            y: 0,
        };
        // Fine tile 2 000 m everywhere except its centre post (col 1, row 1,
        // at x = 250, y = 250), which is nodata.
        let mut fine = vec![meters_to_u16(2_000.0); n * n];
        fine[n + 1] = NODATA_U16;
        tiles.insert(sw, fine);
        let near_hole = ground_height(&layout, &tiles, 240.0, 260.0).unwrap();
        assert!((near_hole - 2_000.0).abs() < 1e-3, "{near_hole}");
        let on_hole = ground_height(&layout, &tiles, 250.0, 250.0).unwrap();
        assert!((on_hole - 2_000.0).abs() < 1e-3, "{on_hole}");
        // A fully nodata fine tile falls back to the root.
        tiles.insert(sw, vec![NODATA_U16; n * n]);
        let coarse = ground_height(&layout, &tiles, 100.0, 100.0).unwrap();
        assert!((coarse - 1_000.0).abs() < 1e-3, "{coarse}");
        // Nothing anywhere: None, and the follower keeps its fallback.
        tiles.insert(root(), vec![NODATA_U16; n * n]);
        assert!(ground_height(&layout, &tiles, 100.0, 100.0).is_none());
    }

    #[test]
    fn walking_pace_is_1_4_m_s_and_shift_triples_it() {
        assert!((walk_speed(false) - 1.4).abs() < 1e-6);
        assert!((walk_speed(true) - 4.2).abs() < 1e-5);
        let walk = WalkKeys::from_codes(["KeyW"]);
        let (dx, dy) = walk_displacement(walk, 0.0, 1.0);
        assert!(close(dx, 0.0, 1e-6) && close(dy, 1.4, 1e-5), "{dx} {dy}");
        let run = WalkKeys::from_codes(["KeyW", "ShiftLeft"]);
        let (dx, dy) = walk_displacement(run, 90.0, 1.0);
        assert!(close(dx, 4.2, 1e-5) && close(dy, 0.0, 1e-5), "{dx} {dy}");
        let run = WalkKeys::from_codes(["KeyW", "ShiftRight"]);
        assert!(run.run);
    }

    #[test]
    fn diagonals_are_not_faster() {
        let straight = WalkKeys::from_codes(["KeyW"]);
        let diagonal = WalkKeys::from_codes(["KeyW", "KeyD"]);
        let (sx, sy) = walk_displacement(straight, 37.0, 0.5);
        let (dx, dy) = walk_displacement(diagonal, 37.0, 0.5);
        assert!(close(sx.hypot(sy), 0.7, 1e-5));
        assert!(close(dx.hypot(dy), 0.7, 1e-5), "{}", dx.hypot(dy));
        // W+D at heading 0 heads north-east.
        let (dx, dy) = walk_displacement(diagonal, 0.0, 1.0);
        assert!(dx > 0.0 && dy > 0.0 && close(dx, dy, 1e-6));
    }

    #[test]
    fn displacement_scales_with_dt() {
        let keys = WalkKeys::from_codes(["KeyW"]);
        let mut total = 0.0;
        for _ in 0..60 {
            total += walk_displacement(keys, 0.0, 1.0 / 60.0).1;
        }
        let (_, one) = walk_displacement(keys, 0.0, 1.0);
        assert!(close(total, one, 1e-4), "{total} vs {one}");
        let mut slow = 0.0;
        for _ in 0..20 {
            slow += walk_displacement(keys, 0.0, 1.0 / 20.0).1;
        }
        assert!(close(slow, 1.4, 1e-4), "{slow}");
        assert_eq!(walk_displacement(keys, 0.0, 0.0), (0.0, 0.0));
        assert_eq!(walk_displacement(keys, 0.0, f32::NAN), (0.0, 0.0));
    }

    #[test]
    fn strafing_and_backing_follow_the_heading() {
        let right = WalkKeys::from_codes(["KeyD"]);
        let (dx, dy) = walk_displacement(right, 0.0, 1.0);
        assert!(close(dx, 1.4, 1e-5) && close(dy, 0.0, 1e-5));
        let left = WalkKeys::from_codes(["ArrowLeft"]);
        let (dx, dy) = walk_displacement(left, 90.0, 1.0);
        assert!(close(dx, 0.0, 1e-5) && close(dy, 1.4, 1e-5), "{dx} {dy}");
        let back = WalkKeys::from_codes(["KeyS"]);
        let (_, dy) = walk_displacement(back, 0.0, 1.0);
        assert!(close(dy, -1.4, 1e-5));
        let cancel = WalkKeys::from_codes(["KeyW", "KeyS"]);
        assert!(!cancel.moving());
        assert_eq!(walk_displacement(cancel, 0.0, 1.0), (0.0, 0.0));
    }

    #[test]
    fn physical_codes_cover_azerty_zqsd() {
        // AZERTY Z, Q, S, D send KeyW, KeyA, KeyS, KeyD.
        let zqsd = WalkKeys::from_codes(["KeyW", "KeyA", "KeyS", "KeyD"]);
        assert!(zqsd.forward && zqsd.left && zqsd.back && zqsd.right);
        // The letters as typed on AZERTY map to other codes; they do not walk.
        let typed = WalkKeys::from_codes(["KeyZ", "KeyQ"]);
        assert!(!typed.moving());
        assert!(!WalkKeys::from_codes(["w", "z", "Shift"]).moving());
        assert!(!WalkKeys::from_codes(["Shift"]).run);
        let arrows = WalkKeys::from_codes(["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);
        assert_eq!(arrows.axes(), (0.0, 0.0));
        for code in ["KeyW", "KeyA", "KeyS", "KeyD", "ArrowUp", "ArrowLeft"] {
            assert!(is_walk_key(code), "{code}");
        }
        for code in ["KeyZ", "KeyQ", "KeyE", "Space", "ShiftLeft"] {
            assert!(!is_walk_key(code), "{code}");
        }
    }

    /// US-33 (P1-2): the digit of each mode is its place in the bar, and
    /// the bar order is the G cycle.
    #[test]
    fn mode_digits_follow_the_bar() {
        let digits: Vec<u8> = MODE_BAR.iter().map(|m| mode_digit(*m)).collect();
        assert_eq!(digits, vec![1, 2, 3, 4]);
        for (i, mode) in MODE_BAR.iter().enumerate() {
            let code = format!("Digit{}", i + 1);
            assert_eq!(mode_digit_target(&code), Some(*mode));
            assert_eq!(mode.next(), MODE_BAR[(i + 1) % MODE_BAR.len()]);
        }
    }

    /// US-16 replaced the two-way toggle by a three-way cycle (Carte → Vol →
    /// Au sol → Carte), US-22 added the Trail; US-33 (P1-2) aligned the
    /// digits with the mode bar: 1 Carte, 2 Vol, 3 Au sol, 4 Trail.
    #[test]
    fn mode_keys_are_physical() {
        assert_eq!(mode_command("KeyG"), Some(ModeCommand::Cycle));
        assert_eq!(
            mode_command("Digit1"),
            Some(ModeCommand::Set(CameraMode::Map))
        );
        assert_eq!(
            mode_command("Numpad2"),
            Some(ModeCommand::Set(CameraMode::Flight))
        );
        assert_eq!(
            mode_command("Digit3"),
            Some(ModeCommand::Set(CameraMode::Ground))
        );
        assert_eq!(
            mode_command("Digit4"),
            Some(ModeCommand::Set(CameraMode::Trail))
        );
        assert_eq!(mode_command("g"), None);
        assert_eq!(mode_command("KeyW"), None);
        assert_eq!(mode_command("Digit5"), None);
        assert_eq!(mode_command("Digit0"), None);
        assert_eq!(mode_command("Numpad5"), None);
        assert_eq!(mode_command("NumpadAdd"), None);
        let flight = apply_mode_command(CameraMode::Map, ModeCommand::Cycle);
        assert_eq!(flight, CameraMode::Flight);
        let ground = apply_mode_command(flight, ModeCommand::Cycle);
        assert_eq!(ground, CameraMode::Ground);
        // US-22 (decision 22): the cycle has four modes, Trail after Au sol.
        let trail = apply_mode_command(ground, ModeCommand::Cycle);
        assert_eq!(trail, CameraMode::Trail);
        assert_eq!(
            apply_mode_command(trail, ModeCommand::Cycle),
            CameraMode::Map
        );
        assert_eq!(
            apply_mode_command(ground, ModeCommand::Set(CameraMode::Ground)),
            CameraMode::Ground
        );
        for mode in [
            CameraMode::Map,
            CameraMode::Flight,
            CameraMode::Ground,
            CameraMode::Trail,
        ] {
            assert_eq!(CameraMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(CameraMode::parse("air"), None);
    }

    #[test]
    fn uphill_slows_and_walls_are_refused() {
        assert_eq!(slope_factor(-30.0), Some(1.0));
        assert_eq!(slope_factor(0.0), Some(1.0));
        let at_9 = slope_factor(9.0).unwrap();
        assert!((at_9 - 0.8).abs() < 1e-5, "{at_9}");
        assert_eq!(slope_factor(40.0), Some(MIN_SLOPE_FACTOR));
        assert_eq!(slope_factor(50.0), Some(MIN_SLOPE_FACTOR));
        assert_eq!(slope_factor(52.0), None);
    }

    #[test]
    fn walk_step_moves_on_flat_ground_and_respects_slopes() {
        let keys = WalkKeys::from_codes(["KeyW"]);
        let step = walk_step(0.0, 0.0, keys, 0.0, 1.0, &big_bounds(), flat);
        assert!(close(step.y, 1.4, 1e-5) && step.refused_deg.is_none());
        // 1:1 ramp northward is 45°: the pace drops to its floor.
        let ramp = |_x: f64, y: f64| Some(y as f32 + 1_000.0);
        let step = walk_step(0.0, 0.0, keys, 0.0, 1.0, &big_bounds(), ramp);
        assert!(close(step.y, 1.4 * 0.3, 1e-4), "{}", step.y);
        // Going down the same ramp keeps the full pace.
        let step = walk_step(0.0, 0.0, keys, 180.0, 1.0, &big_bounds(), ramp);
        assert!(close(step.y, -1.4, 1e-4), "{}", step.y);
        // A cliff (60°) refuses the step.
        let cliff = |_x: f64, y: f64| Some((y * 3f64.sqrt()) as f32 + 1_000.0);
        let step = walk_step(0.0, 0.0, keys, 0.0, 1.0, &big_bounds(), cliff);
        assert_eq!((step.x, step.y), (0.0, 0.0));
        let refused = step.refused_deg.unwrap();
        assert!((refused - 60.0).abs() < 0.5, "{refused}");
        // Without data the step is taken at the flat pace.
        let none = |_x: f64, _y: f64| None;
        let step = walk_step(0.0, 0.0, keys, 0.0, 1.0, &big_bounds(), none);
        assert!(close(step.y, 1.4, 1e-5));
    }

    #[test]
    fn walk_step_stays_inside_the_bounds() {
        let bounds = AreaBounds {
            min_x: -10.0,
            max_x: 10.0,
            min_y: -5.0,
            max_y: 5.0,
        };
        let keys = WalkKeys::from_codes(["KeyW", "ShiftLeft"]);
        let mut x = 0.0;
        let mut y = 0.0;
        for _ in 0..100 {
            let step = walk_step(x, y, keys, 30.0, 0.1, &bounds, flat);
            x = step.x;
            y = step.y;
            assert!(bounds.contains(x, y), "{x} {y}");
        }
        assert!(close(y, 5.0, 1e-9), "{y}");
        assert!(x > 0.0 && x <= 10.0);
        // A start outside is pulled in even without input.
        let idle = walk_step(50.0, -50.0, WalkKeys::default(), 0.0, 0.1, &bounds, flat);
        assert_eq!((idle.x, idle.y), (10.0, -5.0));
    }

    #[test]
    fn bounds_follow_the_maladeta_box() {
        let box_ = Wgs84Bounds {
            west: 0.50,
            south: 42.57,
            east: 0.73,
            north: 42.71,
        };
        let layout = QuadtreeLayout::for_bounds(box_, 64, Some(4), 30.0).unwrap();
        let bounds = AreaBounds::for_layout(&layout, box_);
        let (w, s) = layout.projection.to_local(0.50, 42.57);
        let (e, n) = layout.projection.to_local(0.73, 42.71);
        assert!(close(bounds.min_x, w.max(layout.origin_x), 1e-6));
        assert!(close(
            bounds.max_x,
            e.min(layout.origin_x + layout.root_size_m),
            1e-6
        ));
        assert!(close(bounds.min_y, s, 1e-6));
        assert!(close(bounds.max_y, n, 1e-6));
        // The opening view (42.712° N) is just north of the box.
        let (x, y) = layout.projection.to_local(0.660, 42.712);
        assert!(!bounds.contains(x, y));
        let (cx, cy) = bounds.clamp(x, y);
        assert!(bounds.contains(cx, cy));
        let (lon, lat) = layout.projection.to_wgs84(cx, cy);
        assert!((lon - 0.660).abs() < 1e-9 && (lat - 42.71).abs() < 1e-9);
        let (nx, ny) = bounds.clamp(f64::NAN, f64::INFINITY);
        assert!(bounds.contains(nx, ny));
        // A box outside the square falls back to the square.
        let far = Wgs84Bounds {
            west: 5.0,
            south: 50.0,
            east: 6.0,
            north: 51.0,
        };
        let fallback = AreaBounds::for_layout(&layout, far);
        assert!(close(fallback.min_x, layout.origin_x, 1e-9));
    }

    #[test]
    fn slope_reads_the_steepest_gradient_and_the_heading() {
        // Rises 1 m per 10 m northward: 5.7°.
        let ramp = |_x: f64, y: f64| Some((y * 0.1) as f32 + 1_000.0);
        let reading = slope_at(0.0, 0.0, 0.0, ramp).unwrap();
        assert!((reading.slope_deg - 5.71).abs() < 0.05, "{reading:?}");
        assert!((reading.ahead_deg - 5.71).abs() < 0.05);
        let facing_south = slope_at(0.0, 0.0, 180.0, ramp).unwrap();
        assert!((facing_south.ahead_deg + 5.71).abs() < 0.05);
        let facing_east = slope_at(0.0, 0.0, 90.0, ramp).unwrap();
        assert!(facing_east.ahead_deg.abs() < 0.01);
        let level = slope_at(0.0, 0.0, 0.0, flat).unwrap();
        assert_eq!(level.slope_deg, 0.0);
        assert!(slope_at(0.0, 0.0, 0.0, |_, _| None).is_none());
    }

    #[test]
    fn pitch_is_clamped_on_foot() {
        assert_eq!(clamp_ground_pitch(120.0), 85.0);
        assert_eq!(clamp_ground_pitch(-120.0), -85.0);
        assert_eq!(clamp_ground_pitch(12.5), 12.5);
        assert_eq!(clamp_ground_pitch(f32::NAN), 0.0);
    }

    #[test]
    fn text_fields_swallow_shortcuts() {
        assert!(is_text_entry("INPUT", false));
        assert!(is_text_entry("textarea", false));
        assert!(is_text_entry("SELECT", false));
        assert!(is_text_entry("DIV", true));
        assert!(!is_text_entry("CANVAS", false));
        assert!(!is_text_entry("BUTTON", false));
        assert!(!is_text_entry("BODY", false));
    }

    #[test]
    fn hud_lines_match_the_designer_copy() {
        let slope = SlopeReading {
            slope_deg: 8.2,
            ahead_deg: 4.0,
        };
        let [a, b, c] = ground_hud_lines(0.6499, 42.6788, 1_900.2, Some(slope), false, None);
        assert_eq!(a, "Au sol · 42,6788° N 0,6499° E");
        assert_eq!(b, "Alt. 1\u{202f}900\u{202f}m · pente 8° ↗");
        assert_eq!(c, "Marche 1,4 m/s · Maj ×3 (4,2 m/s)");
        let [_, b, c] = ground_hud_lines(0.6499, 42.6788, 1_900.0, None, true, None);
        assert_eq!(b, "Alt. 1\u{202f}900\u{202f}m");
        assert_eq!(c, "Course 4,2 m/s · Maj ×3");
        let [_, _, c] = ground_hud_lines(0.6, 42.6, 2_000.0, None, false, Some(52.4));
        assert_eq!(c, "Pente trop raide (52°)");
    }
}
