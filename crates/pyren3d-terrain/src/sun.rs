//! « Heure du jour » (US-18): where the sun is, and what colour the sky, the
//! haze and the light take. Pure, tested natively; the viewer only reads the
//! clock and hands the result to the GPU.
//!
//! * Solar position: the NOAA algorithm (Julian century, mean longitude and
//!   anomaly, equation of centre, apparent longitude, obliquity, declination,
//!   equation of time, hour angle). The elevation is **geometric**: no
//!   atmospheric refraction (about +0.5° at the horizon) is added.
//! * Local civil time: Europe/Madrid (= Europe/Paris), CET UTC+1 and CEST
//!   UTC+2, EU rule (summer time from the last Sunday of March 01:00 UTC to
//!   the last Sunday of October 01:00 UTC).
//! * Modes: « Temps réel » (default, the real sun now), four presets from the
//!   design spec, and a continuous hour slider interpolating between them.
//!
//! Colours are design hex values divided by 255, used as they are by the
//! shader (the existing sky and terrain colours follow the same convention:
//! the « Fin d’après-midi » preset reproduces the pre-US-18 image).
//!
//! Real-time palette mapping (sun elevation `el`, azimuth `az`):
//! * `el ≥ 65°`: « Midi solaire ».
//! * the "low" palette is « Matin » (anchor 20°) for a sun in the east,
//!   « Fin d’après-midi » (anchor 25°) in the west, blended between azimuths
//!   160° and 200° so the noon crossing is smooth;
//! * between the low anchor and 65°: low → midi;
//! * between 5° and the low anchor: « Heure dorée » → low;
//! * 0° to 5°: « Heure dorée »;
//! * 0° to −8°: « Heure dorée » → night (the golden-hour palette dimmed and
//!   shifted to blue); below −8°: night. The night keeps a blue sky ambient
//!   light so the terrain stays readable.

/// Aneto summit, used when no scene centre is known (the quadtree centre is
/// a few km away; the sun does not move measurably over that distance).
pub const ANETO_LAT_DEG: f64 = 42.6311;
pub const ANETO_LON_DEG: f64 = 0.6567;

/// Hour slider bounds and step, hours of local time (the first and last
/// presets).
pub const HOUR_MIN: f32 = 8.0;
pub const HOUR_MAX: f32 = 20.5;
pub const HOUR_STEP: f32 = 0.25;

const MS_PER_DAY: f64 = 86_400_000.0;
const MS_PER_HOUR: i64 = 3_600_000;

/// Compass azimuth (degrees clockwise from north) and geometric elevation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunPosition {
    pub azimuth_deg: f64,
    pub elevation_deg: f64,
}

/// NOAA solar position for an instant (milliseconds since the Unix epoch,
/// UTC) at a WGS 84 latitude and longitude (degrees, east positive).
pub fn solar_position(unix_ms: f64, lat_deg: f64, lon_deg: f64) -> SunPosition {
    let jd = unix_ms / MS_PER_DAY + 2_440_587.5;
    let t = (jd - 2_451_545.0) / 36_525.0;
    let l0 = (280.466_46 + t * (36_000.769_83 + t * 0.000_303_2)).rem_euclid(360.0);
    let m = 357.529_11 + t * (35_999.050_29 - 0.000_153_7 * t);
    let e = 0.016_708_634 - t * (0.000_042_037 + 0.000_000_126_7 * t);
    let m_rad = m.to_radians();
    let c = m_rad.sin() * (1.914_602 - t * (0.004_817 + 0.000_014 * t))
        + (2.0 * m_rad).sin() * (0.019_993 - 0.000_101 * t)
        + (3.0 * m_rad).sin() * 0.000_289;
    let true_long = l0 + c;
    let omega = (125.04 - 1_934.136 * t).to_radians();
    let apparent_long = true_long - 0.005_69 - 0.004_78 * omega.sin();
    let eps0 =
        23.0 + (26.0 + (21.448 - t * (46.815 + t * (0.000_59 - t * 0.001_813))) / 60.0) / 60.0;
    let eps = (eps0 + 0.002_56 * omega.cos()).to_radians();
    let declination = (eps.sin() * apparent_long.to_radians().sin()).asin();
    let y = (eps / 2.0).tan().powi(2);
    let l0_rad = l0.to_radians();
    let eq_time_min = 4.0
        * (y * (2.0 * l0_rad).sin() - 2.0 * e * m_rad.sin()
            + 4.0 * e * y * m_rad.sin() * (2.0 * l0_rad).cos()
            - 0.5 * y * y * (4.0 * l0_rad).sin()
            - 1.25 * e * e * (2.0 * m_rad).sin())
        .to_degrees();
    let minutes_utc = (unix_ms / 60_000.0).rem_euclid(1_440.0);
    let true_solar_min = (minutes_utc + eq_time_min + 4.0 * lon_deg).rem_euclid(1_440.0);
    let mut hour_angle = true_solar_min / 4.0 - 180.0;
    if hour_angle < -180.0 {
        hour_angle += 360.0;
    }
    let ha = hour_angle.to_radians();
    let lat = lat_deg.to_radians();
    let cos_zenith =
        (lat.sin() * declination.sin() + lat.cos() * declination.cos() * ha.cos()).clamp(-1.0, 1.0);
    let elevation_deg = 90.0 - cos_zenith.acos().to_degrees();
    // Measured from south toward west, then turned to a compass bearing.
    let azimuth_deg = (ha
        .sin()
        .atan2(ha.cos() * lat.sin() - declination.tan() * lat.cos())
        .to_degrees()
        + 180.0)
        .rem_euclid(360.0);
    SunPosition {
        azimuth_deg,
        elevation_deg,
    }
}

/// Unit vector toward the sun in the local frame (X east, Y up, Z north).
pub fn sun_direction(azimuth_deg: f32, elevation_deg: f32) -> [f32; 3] {
    let az = azimuth_deg.to_radians();
    let el = elevation_deg.to_radians();
    [az.sin() * el.cos(), el.sin(), az.cos() * el.cos()]
}

/// A local civil time in Europe/Madrid, to the minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl CivilTime {
    pub fn new(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
        }
    }

    /// Hours since local midnight.
    pub fn hours(&self) -> f32 {
        self.hour as f32 + self.minute as f32 / 60.0
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`]: (year, month, day).
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

/// Day of the last Sunday of a month with 31 days (March, October).
fn last_sunday(year: i32, month: u32) -> i64 {
    let last = days_from_civil(year, month, 31);
    // 1970-01-01 was a Thursday: (days + 4) mod 7 is 0 on Sundays.
    last - (last + 4).rem_euclid(7)
}

/// Start of summer time (last Sunday of March, 01:00 UTC), ms since epoch.
pub fn dst_start_utc_ms(year: i32) -> i64 {
    last_sunday(year, 3) * 86_400_000 + MS_PER_HOUR
}

/// End of summer time (last Sunday of October, 01:00 UTC), ms since epoch.
pub fn dst_end_utc_ms(year: i32) -> i64 {
    last_sunday(year, 10) * 86_400_000 + MS_PER_HOUR
}

/// UTC offset of Europe/Madrid at an instant: 1 (CET) or 2 (CEST) hours.
pub fn madrid_offset_hours(unix_ms: f64) -> i32 {
    let ms = unix_ms.floor() as i64;
    let (year, _, _) = civil_from_days(ms.div_euclid(86_400_000));
    if ms >= dst_start_utc_ms(year) && ms < dst_end_utc_ms(year) {
        2
    } else {
        1
    }
}

/// Local civil time in Europe/Madrid of an instant.
pub fn utc_to_madrid(unix_ms: f64) -> CivilTime {
    let local_ms = unix_ms.floor() as i64 + i64::from(madrid_offset_hours(unix_ms)) * MS_PER_HOUR;
    let days = local_ms.div_euclid(86_400_000);
    let minutes = local_ms.rem_euclid(86_400_000) / 60_000;
    let (year, month, day) = civil_from_days(days);
    CivilTime::new(
        year,
        month,
        day,
        (minutes / 60) as u32,
        (minutes % 60) as u32,
    )
}

/// Instant of a Europe/Madrid civil time. In the repeated autumn hour the
/// summer reading wins; a time skipped in spring is read as winter time.
pub fn madrid_to_utc_ms(local: CivilTime) -> f64 {
    let local_ms = days_from_civil(local.year, local.month, local.day) * 86_400_000
        + i64::from(local.hour) * MS_PER_HOUR
        + i64::from(local.minute) * 60_000;
    let summer = (local_ms - 2 * MS_PER_HOUR) as f64;
    if madrid_offset_hours(summer) == 2 {
        summer
    } else {
        (local_ms - MS_PER_HOUR) as f64
    }
}

/// Sky, haze and sun-disc colours (design hex / 255).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub zenith: [f32; 3],
    pub horizon: [f32; 3],
    pub fog: [f32; 3],
    pub disc: [f32; 3],
}

const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

impl Palette {
    pub fn lerp(&self, other: &Palette, t: f32) -> Palette {
        let t = t.clamp(0.0, 1.0);
        Palette {
            zenith: lerp3(self.zenith, other.zenith, t),
            horizon: lerp3(self.horizon, other.horizon, t),
            fog: lerp3(self.fog, other.fog, t),
            disc: lerp3(self.disc, other.disc, t),
        }
    }
}

/// The four presets of the design spec « Ciel et soleil selon l’heure ».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SunPreset {
    Matin,
    Midi,
    ApresMidi,
    Doree,
}

pub const SUN_PRESETS: [SunPreset; 4] = [
    SunPreset::Matin,
    SunPreset::Midi,
    SunPreset::ApresMidi,
    SunPreset::Doree,
];

impl SunPreset {
    /// Local hour of the preset, its place on the hour slider.
    pub fn hour(self) -> f32 {
        match self {
            SunPreset::Matin => 8.0,
            SunPreset::Midi => 14.0,
            SunPreset::ApresMidi => 18.0,
            SunPreset::Doree => 20.5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SunPreset::Matin => "Matin",
            SunPreset::Midi => "Midi solaire",
            SunPreset::ApresMidi => "Fin d’après-midi",
            SunPreset::Doree => "Heure dorée",
        }
    }

    /// Name used by `pyren3dSetSun`, `?sun=` and the popover buttons.
    pub fn key(self) -> &'static str {
        match self {
            SunPreset::Matin => "matin",
            SunPreset::Midi => "midi",
            SunPreset::ApresMidi => "apresmidi",
            SunPreset::Doree => "doree",
        }
    }

    pub fn from_key(key: &str) -> Option<SunPreset> {
        SUN_PRESETS.into_iter().find(|p| p.key() == key)
    }

    /// Compass azimuth and elevation, degrees.
    pub fn sun(self) -> (f32, f32) {
        match self {
            SunPreset::Matin => (85.0, 20.0),
            SunPreset::Midi => (180.0, 65.0),
            SunPreset::ApresMidi => (265.0, 25.0),
            SunPreset::Doree => (290.0, 5.0),
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            SunPreset::Matin => Palette {
                zenith: hex(0x4F7DB3),
                horizon: hex(0xDCE6EE),
                fog: hex(0xC3D3E2),
                disc: hex(0xFFE6C2),
            },
            SunPreset::Midi => Palette {
                zenith: hex(0x2F64A3),
                horizon: hex(0xBFD6EC),
                fog: hex(0xA8C1D8),
                disc: hex(0xFFF6E8),
            },
            SunPreset::ApresMidi => Palette {
                zenith: hex(0x3A5A8C),
                horizon: hex(0xE9D3B8),
                fog: hex(0xC7BFB8),
                disc: hex(0xFFD7A3),
            },
            SunPreset::Doree => Palette {
                zenith: hex(0x34466B),
                horizon: hex(0xF2C79A),
                fog: hex(0xC9B3A6),
                disc: hex(0xFFB070),
            },
        }
    }
}

/// Night: the golden-hour palette dimmed and shifted toward blue.
pub fn night_palette() -> Palette {
    let dim = |c: [f32; 3]| [c[0] * 0.22, c[1] * 0.26, c[2] * 0.38];
    let d = SunPreset::Doree.palette();
    Palette {
        zenith: dim(d.zenith),
        horizon: dim(d.horizon),
        fog: dim(d.fog),
        disc: d.disc,
    }
}

/// What the « Heure du jour » control asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SunMode {
    /// The real sun at the current date and time (default).
    RealTime,
    Preset(SunPreset),
    /// Hour slider, local hours in [`HOUR_MIN`, `HOUR_MAX`].
    Hour(f32),
}

pub const DEFAULT_SUN_MODE: SunMode = SunMode::RealTime;

impl Default for SunMode {
    fn default() -> Self {
        DEFAULT_SUN_MODE
    }
}

impl SunMode {
    /// Name reported by `pyren3dSunInfo`.
    pub fn key(self) -> &'static str {
        match self {
            SunMode::RealTime => "realtime",
            SunMode::Preset(p) => p.key(),
            SunMode::Hour(_) => "heure",
        }
    }

    /// Where the hour slider sits: the preset's hour, the chosen hour, or the
    /// current local hour clamped to the slider in real time.
    pub fn slider_hour(self, unix_ms: f64) -> f32 {
        match self {
            SunMode::RealTime => utc_to_madrid(unix_ms).hours().clamp(HOUR_MIN, HOUR_MAX),
            SunMode::Preset(p) => p.hour(),
            SunMode::Hour(h) => h.clamp(HOUR_MIN, HOUR_MAX),
        }
    }
}

/// `pyren3dSetSun(mode, hour?)`: "realtime", a preset key, or "heure" with
/// an hour (clamped to the slider).
pub fn parse_sun_hook(mode: &str, hour: Option<f64>) -> Option<SunMode> {
    let mode = mode.trim().to_ascii_lowercase();
    match mode.as_str() {
        "realtime" => Some(SunMode::RealTime),
        "heure" | "hour" => hour
            .filter(|h| h.is_finite())
            .map(|h| SunMode::Hour((h as f32).clamp(HOUR_MIN, HOUR_MAX))),
        other => SunPreset::from_key(other).map(SunMode::Preset),
    }
}

/// `?sun=matin`, `?sun=realtime` or `?sun=15.5` in the page query string.
pub fn parse_sun_query(search: &str) -> Option<SunMode> {
    let value = search
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("sun="))?;
    match value.parse::<f64>() {
        Ok(hour) => parse_sun_hook("heure", Some(hour)),
        Err(_) => parse_sun_hook(value, None),
    }
}

/// « 18 h », « 8 h 15 », « 19 h 05 ».
pub fn format_hour_minute(hour: u32, minute: u32) -> String {
    if minute == 0 {
        format!("{hour} h")
    } else {
        format!("{hour} h {minute:02}")
    }
}

/// Fractional hours to « 15 h 45 » (rounded to the minute).
pub fn format_hours(hours: f32) -> String {
    let total = (hours * 60.0).round().max(0.0) as u32;
    format_hour_minute((total / 60) % 24, total % 60)
}

/// Text of the pill: « Temps réel · 19 h 31 », « Matin », « 15 h 45 ».
pub fn sun_label(mode: SunMode, unix_ms: f64) -> String {
    match mode {
        SunMode::RealTime => {
            let local = utc_to_madrid(unix_ms);
            format!(
                "Temps réel · {}",
                format_hour_minute(local.hour, local.minute)
            )
        }
        SunMode::Preset(p) => p.label().to_string(),
        SunMode::Hour(h) => format_hours(h),
    }
}

/// Sun and palette of the hour slider: anchored on the presets, linear in
/// between (azimuth along the shorter arc), clamped at both ends.
pub fn hour_sun(hour: f32) -> (f32, f32, Palette) {
    let h = hour.clamp(HOUR_MIN, HOUR_MAX);
    let mut a = SUN_PRESETS[0];
    let mut b = SUN_PRESETS[0];
    for pair in SUN_PRESETS.windows(2) {
        a = pair[0];
        b = pair[1];
        if h <= pair[1].hour() {
            break;
        }
    }
    let t = if b.hour() > a.hour() {
        ((h - a.hour()) / (b.hour() - a.hour())).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (az_a, el_a) = a.sun();
    let (az_b, el_b) = b.sun();
    let arc = (az_b - az_a + 540.0).rem_euclid(360.0) - 180.0;
    let azimuth = (az_a + arc * t).rem_euclid(360.0);
    let elevation = el_a + (el_b - el_a) * t;
    (azimuth, elevation, a.palette().lerp(&b.palette(), t))
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Palette of the real sun, from its elevation and azimuth (see the module
/// documentation for the mapping).
pub fn realtime_palette(elevation_deg: f32, azimuth_deg: f32) -> Palette {
    let morning = 1.0 - smoothstep(160.0, 200.0, azimuth_deg.rem_euclid(360.0));
    let low = SunPreset::ApresMidi
        .palette()
        .lerp(&SunPreset::Matin.palette(), morning);
    let low_el = 25.0 + (20.0 - 25.0) * morning;
    let midi = SunPreset::Midi.palette();
    let doree = SunPreset::Doree.palette();
    let el = elevation_deg;
    if el >= 65.0 {
        midi
    } else if el >= low_el {
        low.lerp(&midi, (el - low_el) / (65.0 - low_el))
    } else if el >= 5.0 {
        doree.lerp(&low, (el - 5.0) / (low_el - 5.0))
    } else if el >= 0.0 {
        doree
    } else if el <= -8.0 {
        night_palette()
    } else {
        doree.lerp(&night_palette(), -el / 8.0)
    }
}

/// Everything the renderer needs about the light, for one sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    /// Toward the sun, local frame (X east, Y up, Z north).
    pub direction: [f32; 3],
    pub palette: Palette,
    /// Direct sun colour times intensity (0 below the horizon).
    pub sun_light: [f32; 3],
    /// Sky light from above.
    pub ambient: [f32; 3],
    /// Light bounced by the ground, weighted by the normal's up component.
    pub bounce: [f32; 3],
    /// Multiplier of the orthophoto colour (it carries its own midday light).
    pub photo_gain: [f32; 3],
    /// Visibility of the sun disc and halo in the sky, 0..1.
    pub disc_strength: f32,
    /// A cast-shadow map is worth drawing: the sun is above the horizon.
    pub casts_shadows: bool,
}

const BASE_SKY: [f32; 3] = [0.27 * 0.55, 0.31 * 0.55, 0.38 * 0.55];
const BASE_BOUNCE: [f32; 3] = [0.42 * 0.22, 0.39 * 0.22, 0.35 * 0.22];
const NIGHT_SKY: [f32; 3] = [0.11, 0.13, 0.19];

/// Light for a sun position and palette. At the « Fin d’après-midi » preset
/// this gives the pre-US-18 constants (sun 1.0 / 0.92 / 0.82, same ambient).
pub fn light_for(azimuth_deg: f32, elevation_deg: f32, palette: Palette) -> Lighting {
    let mut light = raw_light(azimuth_deg, elevation_deg, palette);
    let reference = raw_light(265.0, 25.0, SunPreset::ApresMidi.palette());
    light.photo_gain = photo_gain(&light, &reference);
    light
}

fn raw_light(azimuth_deg: f32, elevation_deg: f32, palette: Palette) -> Lighting {
    let el = elevation_deg;
    let intensity = smoothstep(-1.0, 4.0, el) * (1.0 - 0.12 * smoothstep(30.0, 65.0, el));
    let warm = 0.5 + 0.35 * (1.0 - smoothstep(0.0, 10.0, el));
    let sun = lerp3([1.0; 3], palette.disc, warm);
    let day = smoothstep(-10.0, 5.0, el);
    let reference = SunPreset::ApresMidi.palette().zenith;
    let mut sky = BASE_SKY;
    for i in 0..3 {
        let tint = (palette.zenith[i] / reference[i]).sqrt().clamp(0.75, 1.3);
        sky[i] *= tint;
    }
    let bounce_k = day * (0.25 + 0.75 * intensity);
    Lighting {
        azimuth_deg: azimuth_deg.rem_euclid(360.0),
        elevation_deg: el,
        direction: sun_direction(azimuth_deg, el),
        palette,
        sun_light: sun.map(|c| c * intensity),
        ambient: lerp3(NIGHT_SKY, sky, day),
        bounce: BASE_BOUNCE.map(|c| c * bounce_k),
        photo_gain: [1.0; 3],
        disc_strength: smoothstep(-2.0, 0.5, el),
        casts_shadows: el > 0.5,
    }
}

/// Recomputes the orthophoto gain of a light changed after [`light_for`]
/// (US-30: cloud cover), against the same late-afternoon reference.
pub fn refresh_photo_gain(light: &mut Lighting) {
    let reference = raw_light(265.0, 25.0, SunPreset::ApresMidi.palette());
    light.photo_gain = photo_gain(light, &reference);
}

/// Light on flat ground, the same wrap formula as the shader.
pub fn flat_light(light: &Lighting) -> [f32; 3] {
    let wrap = ((light.direction[1] + 0.3) / 1.3).clamp(0.0, 1.0);
    let mut out = [0.0; 3];
    for (i, value) in out.iter_mut().enumerate() {
        *value = light.ambient[i] + light.bounce[i] + light.sun_light[i] * wrap;
    }
    out
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The photo keeps its own brightness in daylight (never brighter than at
/// the reference late-afternoon light), darkens with the light at dusk and
/// night, and takes 60 % of the light's colour shift.
fn photo_gain(light: &Lighting, reference: &Lighting) -> [f32; 3] {
    let now = flat_light(light);
    let refl = flat_light(reference);
    let lum_now = luminance(now).max(1.0e-4);
    let lum_ref = luminance(refl).max(1.0e-4);
    let brightness = (lum_now / lum_ref).min(1.0);
    let mut gain = [0.0; 3];
    for i in 0..3 {
        let chroma = (now[i] / lum_now) / (refl[i] / lum_ref).max(1.0e-4);
        gain[i] = brightness * (1.0 + 0.6 * (chroma - 1.0));
    }
    gain
}

/// Lighting for a mode at an instant, at a scene latitude and longitude.
pub fn lighting(mode: SunMode, unix_ms: f64, lat_deg: f64, lon_deg: f64) -> Lighting {
    match mode {
        SunMode::RealTime => {
            let sun = solar_position(unix_ms, lat_deg, lon_deg);
            let az = sun.azimuth_deg as f32;
            let el = sun.elevation_deg as f32;
            light_for(az, el, realtime_palette(el, az))
        }
        SunMode::Preset(p) => {
            let (az, el) = p.sun();
            light_for(az, el, p.palette())
        }
        SunMode::Hour(h) => {
            let (az, el, palette) = hour_sun(h);
            light_for(az, el, palette)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn close3(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
    }

    #[test]
    fn noaa_reference_positions_at_the_aneto() {
        // (local Madrid civil time, expected UTC hour, azimuth, elevation)
        let cases = [
            (CivilTime::new(2026, 6, 21, 10, 0), 8, 91.45, 37.52),
            (CivilTime::new(2026, 6, 21, 14, 0), 12, 180.56, 70.81),
            (CivilTime::new(2026, 12, 21, 10, 0), 9, 139.37, 12.56),
            (CivilTime::new(2026, 12, 21, 16, 0), 15, 222.44, 11.45),
            (CivilTime::new(2026, 3, 20, 12, 0), 11, 156.80, 44.89),
            (CivilTime::new(2026, 7, 15, 20, 30), 18, 290.29, 9.68),
            (CivilTime::new(2026, 12, 4, 8, 0), 7, 118.30, -2.55),
        ];
        for (local, utc_hour, az, el) in cases {
            let ms = madrid_to_utc_ms(local);
            let utc = days_from_civil(local.year, local.month, local.day) * 86_400_000
                + i64::from(utc_hour) * 3_600_000
                + i64::from(local.minute) * 60_000;
            assert_eq!(ms, utc as f64, "{local:?}");
            let sun = solar_position(ms, ANETO_LAT_DEG, ANETO_LON_DEG);
            assert!(close(sun.azimuth_deg, az, 0.3), "{local:?} az {sun:?}");
            assert!(close(sun.elevation_deg, el, 0.3), "{local:?} el {sun:?}");
        }
    }

    #[test]
    fn civil_days_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        for days in [-1_000, 0, 11_017, 20_000, 20_454, 21_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 4)), (2026, 12, 4));
    }

    #[test]
    fn eu_summer_time_switches() {
        // 2026: 29 March and 25 October; 2027: 28 March and 31 October.
        assert_eq!(
            dst_start_utc_ms(2026),
            days_from_civil(2026, 3, 29) * 86_400_000 + 3_600_000
        );
        assert_eq!(
            dst_end_utc_ms(2026),
            days_from_civil(2026, 10, 25) * 86_400_000 + 3_600_000
        );
        assert_eq!(
            dst_start_utc_ms(2027),
            days_from_civil(2027, 3, 28) * 86_400_000 + 3_600_000
        );
        assert_eq!(
            dst_end_utc_ms(2027),
            days_from_civil(2027, 10, 31) * 86_400_000 + 3_600_000
        );
        let start = dst_start_utc_ms(2026) as f64;
        assert_eq!(madrid_offset_hours(start - 1.0), 1);
        assert_eq!(madrid_offset_hours(start), 2);
        let end = dst_end_utc_ms(2026) as f64;
        assert_eq!(madrid_offset_hours(end - 1.0), 2);
        assert_eq!(madrid_offset_hours(end), 1);
        // 01:59 CET is followed by 03:00 CEST.
        assert_eq!(
            utc_to_madrid(start - 60_000.0),
            CivilTime::new(2026, 3, 29, 1, 59)
        );
        assert_eq!(utc_to_madrid(start), CivilTime::new(2026, 3, 29, 3, 0));
        // 02:59 CEST is followed by 02:00 CET.
        assert_eq!(
            utc_to_madrid(end - 60_000.0),
            CivilTime::new(2026, 10, 25, 2, 59)
        );
        assert_eq!(utc_to_madrid(end), CivilTime::new(2026, 10, 25, 2, 0));
    }

    #[test]
    fn local_time_conversions_winter_and_summer() {
        let winter = CivilTime::new(2026, 12, 4, 19, 31);
        let ms = madrid_to_utc_ms(winter);
        assert_eq!(utc_to_madrid(ms), winter);
        assert_eq!(madrid_offset_hours(ms), 1);
        assert_eq!(
            ms,
            (days_from_civil(2026, 12, 4) * 86_400_000 + 18 * 3_600_000 + 31 * 60_000) as f64
        );
        let summer = CivilTime::new(2026, 7, 15, 20, 30);
        let ms = madrid_to_utc_ms(summer);
        assert_eq!(madrid_offset_hours(ms), 2);
        assert_eq!(utc_to_madrid(ms), summer);
        // New year's eve across the date line of UTC.
        let late = CivilTime::new(2027, 1, 1, 0, 30);
        let ms = madrid_to_utc_ms(late);
        assert_eq!(utc_to_madrid(ms), late);
        assert_eq!(
            civil_from_days((ms as i64).div_euclid(86_400_000)),
            (2026, 12, 31)
        );
    }

    #[test]
    fn sun_direction_in_the_local_frame() {
        let east = sun_direction(90.0, 0.0);
        assert!(close3(east, [1.0, 0.0, 0.0], 1e-6));
        let south = sun_direction(180.0, 0.0);
        assert!(close3(south, [0.0, 0.0, -1.0], 1e-6));
        let west = sun_direction(270.0, 0.0);
        assert!(close3(west, [-1.0, 0.0, 0.0], 1e-6));
        let north = sun_direction(0.0, 0.0);
        assert!(close3(north, [0.0, 0.0, 1.0], 1e-6));
        let up = sun_direction(123.0, 90.0);
        assert!(close3(up, [0.0, 1.0, 0.0], 1e-6));
        let d = sun_direction(265.0, 25.0);
        assert!((d[0] * d[0] + d[1] * d[1] + d[2] * d[2] - 1.0).abs() < 1e-6);
        assert!(d[0] < -0.9 && d[1] > 0.4);
    }

    #[test]
    fn default_mode_is_real_time() {
        assert_eq!(DEFAULT_SUN_MODE, SunMode::RealTime);
        assert_eq!(SunMode::default(), SunMode::RealTime);
        assert_eq!(SunMode::default().key(), "realtime");
    }

    #[test]
    fn presets_map_to_their_anchor_sun_and_colours() {
        let table = [
            (
                SunPreset::Matin,
                8.0,
                85.0,
                20.0,
                [0x4F7DB3, 0xDCE6EE, 0xC3D3E2, 0xFFE6C2],
            ),
            (
                SunPreset::Midi,
                14.0,
                180.0,
                65.0,
                [0x2F64A3, 0xBFD6EC, 0xA8C1D8, 0xFFF6E8],
            ),
            (
                SunPreset::ApresMidi,
                18.0,
                265.0,
                25.0,
                [0x3A5A8C, 0xE9D3B8, 0xC7BFB8, 0xFFD7A3],
            ),
            (
                SunPreset::Doree,
                20.5,
                290.0,
                5.0,
                [0x34466B, 0xF2C79A, 0xC9B3A6, 0xFFB070],
            ),
        ];
        for (preset, hour, az, el, colours) in table {
            assert_eq!(preset.hour(), hour);
            let light = lighting(SunMode::Preset(preset), 0.0, ANETO_LAT_DEG, ANETO_LON_DEG);
            assert_eq!((light.azimuth_deg, light.elevation_deg), (az, el));
            let p = light.palette;
            assert_eq!(p.zenith, hex(colours[0]));
            assert_eq!(p.horizon, hex(colours[1]));
            assert_eq!(p.fog, hex(colours[2]));
            assert_eq!(p.disc, hex(colours[3]));
            // The slider at the preset's hour gives the same light.
            let slider = lighting(SunMode::Hour(hour), 0.0, ANETO_LAT_DEG, ANETO_LON_DEG);
            assert_eq!(slider, light);
            assert_eq!(SunPreset::from_key(preset.key()), Some(preset));
        }
        assert_eq!(hex(0x3A5A8C), [58.0 / 255.0, 90.0 / 255.0, 140.0 / 255.0]);
    }

    #[test]
    fn hour_slider_interpolates_between_anchors() {
        // Halfway from Matin (8 h) to Midi (14 h).
        let (az, el, p) = hour_sun(11.0);
        assert!((az - 132.5).abs() < 1e-4);
        assert!((el - 42.5).abs() < 1e-4);
        let expected = SunPreset::Matin
            .palette()
            .lerp(&SunPreset::Midi.palette(), 0.5);
        assert_eq!(p, expected);
        // Midi → fin d'après-midi, a quarter of the way.
        let (az, el, _) = hour_sun(15.0);
        assert!((az - 201.25).abs() < 1e-4);
        assert!((el - 55.0).abs() < 1e-4);
        // Fin d'après-midi → heure dorée, at 19 h 15.
        let (az, el, _) = hour_sun(19.25);
        assert!((az - 277.5).abs() < 1e-4);
        assert!((el - 15.0).abs() < 1e-4);
        // Clamped at both ends.
        assert_eq!(hour_sun(5.0).0, 85.0);
        assert_eq!(hour_sun(23.0).1, 5.0);
        // Monotonic azimuth across the day: no wrap through north.
        let mut last = 0.0;
        let mut h = HOUR_MIN;
        while h <= HOUR_MAX {
            let (az, _, _) = hour_sun(h);
            assert!(az >= last, "{h}: {az} < {last}");
            last = az;
            h += HOUR_STEP;
        }
    }

    #[test]
    fn azimuth_interpolation_takes_the_short_arc() {
        let arc = |a: f32, b: f32| (b - a + 540.0f32).rem_euclid(360.0) - 180.0;
        assert_eq!(arc(350.0, 10.0), 20.0);
        assert_eq!(arc(10.0, 350.0), -20.0);
        assert_eq!(arc(85.0, 180.0), 95.0);
    }

    #[test]
    fn late_afternoon_reproduces_the_previous_constants() {
        let light = lighting(
            SunMode::Preset(SunPreset::ApresMidi),
            0.0,
            ANETO_LAT_DEG,
            ANETO_LON_DEG,
        );
        assert!(close3(light.sun_light, [1.0, 0.92, 0.82], 0.01));
        assert!(close3(light.ambient, BASE_SKY, 1e-6));
        assert!(close3(light.bounce, BASE_BOUNCE, 1e-6));
        assert!(close3(light.photo_gain, [1.0, 1.0, 1.0], 1e-4));
        assert!(light.casts_shadows);
    }

    #[test]
    fn real_time_palette_follows_the_elevation() {
        assert_eq!(realtime_palette(70.0, 180.0), SunPreset::Midi.palette());
        assert_eq!(realtime_palette(3.0, 290.0), SunPreset::Doree.palette());
        assert_eq!(realtime_palette(20.0, 90.0), SunPreset::Matin.palette());
        assert_eq!(
            realtime_palette(25.0, 260.0),
            SunPreset::ApresMidi.palette()
        );
        assert_eq!(realtime_palette(-20.0, 300.0), night_palette());
        // Continuous across noon and across the horizon.
        let a = realtime_palette(24.0, 179.9);
        let b = realtime_palette(24.0, 180.1);
        assert!(close3(a.horizon, b.horizon, 0.01));
        let a = realtime_palette(0.01, 250.0);
        let b = realtime_palette(-0.01, 250.0);
        assert!(close3(a.zenith, b.zenith, 0.01));
    }

    #[test]
    fn night_has_no_sun_but_stays_readable() {
        let night = light_for(330.0, -25.0, realtime_palette(-25.0, 330.0));
        assert_eq!(night.sun_light, [0.0; 3]);
        assert!(!night.casts_shadows);
        assert_eq!(night.disc_strength, 0.0);
        let flat = flat_light(&night);
        assert!(flat.iter().all(|c| *c > 0.08), "{flat:?}");
        assert!(night.photo_gain.iter().all(|g| *g > 0.05 && *g < 0.5));
        // Low sun: warm, softer than at noon.
        let low = light_for(290.0, 2.0, realtime_palette(2.0, 290.0));
        assert!(low.sun_light[0] > low.sun_light[2] * 1.4);
        let noon = light_for(180.0, 65.0, SunPreset::Midi.palette());
        assert!(luminance(flat_light(&low)) < luminance(flat_light(&noon)));
        // Photo never brighter than its own exposure.
        assert!(noon.photo_gain.iter().all(|g| *g < 1.15));
    }

    #[test]
    fn real_time_lighting_uses_the_solar_position() {
        let ms = madrid_to_utc_ms(CivilTime::new(2026, 6, 21, 14, 0));
        let light = lighting(SunMode::RealTime, ms, ANETO_LAT_DEG, ANETO_LON_DEG);
        assert!((light.azimuth_deg - 180.56).abs() < 0.3);
        assert!((light.elevation_deg - 70.81).abs() < 0.3);
        assert_eq!(light.palette, SunPreset::Midi.palette());
    }

    #[test]
    fn labels_and_hooks() {
        let ms = madrid_to_utc_ms(CivilTime::new(2026, 12, 4, 19, 31));
        assert_eq!(sun_label(SunMode::RealTime, ms), "Temps réel · 19 h 31");
        let ms = madrid_to_utc_ms(CivilTime::new(2026, 12, 4, 9, 5));
        assert_eq!(sun_label(SunMode::RealTime, ms), "Temps réel · 9 h 05");
        assert_eq!(sun_label(SunMode::Preset(SunPreset::Matin), ms), "Matin");
        assert_eq!(sun_label(SunMode::Hour(15.75), ms), "15 h 45");
        assert_eq!(sun_label(SunMode::Hour(18.0), ms), "18 h");
        assert!((SunMode::RealTime.slider_hour(ms) - (9.0 + 5.0 / 60.0)).abs() < 1e-5);
        assert_eq!(SunMode::Preset(SunPreset::Doree).slider_hour(ms), 20.5);
        assert_eq!(parse_sun_hook("realtime", None), Some(SunMode::RealTime));
        assert_eq!(
            parse_sun_hook("apresmidi", None),
            Some(SunMode::Preset(SunPreset::ApresMidi))
        );
        assert_eq!(
            parse_sun_hook("heure", Some(12.5)),
            Some(SunMode::Hour(12.5))
        );
        assert_eq!(
            parse_sun_hook("heure", Some(3.0)),
            Some(SunMode::Hour(HOUR_MIN))
        );
        assert_eq!(parse_sun_hook("heure", None), None);
        assert_eq!(parse_sun_hook("nuit", None), None);
        assert_eq!(
            parse_sun_query("?a=1&sun=doree"),
            Some(SunMode::Preset(SunPreset::Doree))
        );
        assert_eq!(parse_sun_query("?sun=16.25"), Some(SunMode::Hour(16.25)));
        assert_eq!(parse_sun_query("?x=1"), None);
    }
}
