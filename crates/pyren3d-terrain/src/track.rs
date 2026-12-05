//! Geometry of an imported track (US-11): projection into the tileset frame,
//! clipping to the Maladeta box, simplification, draping on the heightmap,
//! statistics and the elevation profile.
//!
//! Order of operations, applied once at import:
//!
//! 1. project every GPX point with the tileset's [`LocalProjection`];
//! 2. clip each segment to the box ([`AreaBounds`]); a track that leaves and
//!    re-enters becomes several parts, the length outside is kept;
//! 3. simplify each part with Douglas–Peucker at [`SIMPLIFY_TOLERANCE_M`] in
//!    horizontal local metres.
//!
//! The simplified parts are what is stored. Draping runs at import and again
//! after every reload: each part is densified to at most [`DRAPE_SPACING_M`]
//! between points and every point takes the heightmap's height (Copernicus
//! GLO-30), not the GPX `<ele>`, so the ribbon sits on the relief drawn.
//!
//! Statistics use those draped heights. Distance is horizontal, summed in
//! local metres (the equirectangular frame is true to about 0.2 % over the
//! box). Heights are smoothed with a 5-point median, then D+ and D− are
//! accumulated with a 5 m hysteresis ([`ELEVATION_THRESHOLD_M`]): a climb or a
//! descent only counts once it moves more than 5 m from the last extreme.
//! Minimum and maximum are taken on the smoothed series.

use crate::gpx::{GpxError, GpxPoint};
use crate::ground::AreaBounds;
use crate::projection::LocalProjection;

/// Douglas–Peucker tolerance, horizontal metres.
pub const SIMPLIFY_TOLERANCE_M: f64 = 5.0;
/// Largest gap between two draped points, metres.
pub const DRAPE_SPACING_M: f64 = 20.0;
/// Hysteresis for D+ / D−, metres.
pub const ELEVATION_THRESHOLD_M: f64 = 5.0;
/// Median filter applied to the draped heights before D+ / D−.
pub const MEDIAN_WINDOW: usize = 5;
/// Samples kept for the profile drawn in the card.
pub const PROFILE_MAX_SAMPLES: usize = 400;
/// Height of the ribbon above the draped ground, metres. The vertex shader
/// also pulls it toward the camera, so it wins the depth test on coarse tiles.
pub const RIBBON_LIFT_M: f32 = 0.6;
/// Track colours in import order (Designer: magenta, violet, sulphur, lichen).
pub const TRACK_PALETTE: [&str; 4] = ["#F0509B", "#9B7BFF", "#F2D649", "#B6E04A"];
/// Click tolerance around a projected track, CSS pixels.
pub const PICK_RADIUS_PX: f32 = 8.0;

/// A point in the tileset frame: X east, Y north, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalPoint {
    pub x: f64,
    pub y: f64,
    pub ele: Option<f64>,
    pub time_s: Option<f64>,
}

impl LocalPoint {
    pub fn xy(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            ele: None,
            time_s: None,
        }
    }

    fn lerp(self, other: Self, t: f64) -> Self {
        let mix = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => Some(a + (b - a) * t),
            (a, b) => {
                if t < 0.5 {
                    a
                } else {
                    b
                }
            }
        };
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
            ele: mix(self.ele, other.ele),
            time_s: mix(self.time_s, other.time_s),
        }
    }

    fn distance(self, other: Self) -> f64 {
        (other.x - self.x).hypot(other.y - self.y)
    }
}

/// Parts of a track after clipping and simplification.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackGeometry {
    pub parts: Vec<Vec<LocalPoint>>,
    /// True when some of the track was cut away by the box.
    pub clipped: bool,
    /// Horizontal length left outside the box, metres.
    pub outside_m: f64,
    /// Points read from the GPX for this track.
    pub raw_points: usize,
    /// Points left after simplification.
    pub kept_points: usize,
    /// Number of `<trkseg>` in the GPX track.
    pub segments: usize,
    /// Time between the first and the last time-stamped point kept.
    pub duration_s: Option<f64>,
    /// Whether the GPX carried `<ele>` (informative only: heights come from the DEM).
    pub has_gpx_elevation: bool,
}

pub fn project_segments(
    projection: &LocalProjection,
    segments: &[Vec<GpxPoint>],
) -> Vec<Vec<LocalPoint>> {
    segments
        .iter()
        .map(|segment| {
            segment
                .iter()
                .map(|p| {
                    let (x, y) = projection.to_local(p.lon, p.lat);
                    LocalPoint {
                        x,
                        y,
                        ele: p.ele,
                        time_s: p.time_s,
                    }
                })
                .collect()
        })
        .collect()
}

/// Projects, clips and simplifies one GPX track. Fails with
/// [`GpxError::OutsideArea`] when nothing is left inside the box.
pub fn prepare_track(
    projection: &LocalProjection,
    bounds: &AreaBounds,
    segments: &[Vec<GpxPoint>],
) -> Result<TrackGeometry, GpxError> {
    let raw_points = segments.iter().map(Vec::len).sum();
    if raw_points == 0 {
        return Err(GpxError::NoPoints);
    }
    let has_gpx_elevation = segments.iter().flatten().any(|p| p.ele.is_some());
    let local = project_segments(projection, segments);
    let clip = clip_to_box(&local, bounds);
    if clip.parts.is_empty() {
        return Err(GpxError::OutsideArea);
    }
    let parts: Vec<Vec<LocalPoint>> = clip
        .parts
        .iter()
        .map(|part| simplify(part, SIMPLIFY_TOLERANCE_M))
        .collect();
    let kept_points = parts.iter().map(Vec::len).sum();
    let times: Vec<f64> = clip
        .parts
        .iter()
        .flatten()
        .filter_map(|p| p.time_s)
        .collect();
    let duration_s = match (times.first(), times.last()) {
        (Some(first), Some(last)) if times.len() >= 2 && last > first => Some(last - first),
        _ => None,
    };
    Ok(TrackGeometry {
        parts,
        clipped: clip.clipped,
        outside_m: clip.outside_m,
        raw_points,
        kept_points,
        segments: segments.len(),
        duration_s,
        has_gpx_elevation,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipResult {
    pub parts: Vec<Vec<LocalPoint>>,
    pub outside_m: f64,
    pub clipped: bool,
}

/// Cuts every segment to the box with Liang–Barsky. A segment that leaves
/// and comes back yields two parts; no line joins them.
pub fn clip_to_box(segments: &[Vec<LocalPoint>], bounds: &AreaBounds) -> ClipResult {
    let mut parts = Vec::new();
    let mut outside_m = 0.0;
    let mut clipped = false;
    for segment in segments {
        if segment.len() == 1 {
            let p = segment[0];
            if bounds.contains(p.x, p.y) {
                parts.push(vec![p]);
            } else {
                clipped = true;
            }
            continue;
        }
        let mut current: Vec<LocalPoint> = Vec::new();
        for pair in segment.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let length = a.distance(b);
            match liang_barsky(a, b, bounds) {
                None => {
                    clipped = true;
                    outside_m += length;
                    if !current.is_empty() {
                        parts.push(std::mem::take(&mut current));
                    }
                }
                Some((t0, t1)) => {
                    if t0 > 0.0 || t1 < 1.0 {
                        clipped = true;
                    }
                    outside_m += length * (t0 + (1.0 - t1));
                    if t0 > 0.0 {
                        if !current.is_empty() {
                            parts.push(std::mem::take(&mut current));
                        }
                        current.push(a.lerp(b, t0));
                    } else if current.is_empty() {
                        current.push(a);
                    }
                    current.push(if t1 < 1.0 { a.lerp(b, t1) } else { b });
                    if t1 < 1.0 {
                        parts.push(std::mem::take(&mut current));
                    }
                }
            }
        }
        if !current.is_empty() {
            parts.push(current);
        }
    }
    // A corner grazed in a single point is not a part worth drawing.
    parts.retain(|part| part.len() == 1 || part.windows(2).any(|w| w[0].distance(w[1]) > 1e-6));
    ClipResult {
        parts,
        outside_m,
        clipped,
    }
}

fn liang_barsky(a: LocalPoint, b: LocalPoint, bounds: &AreaBounds) -> Option<(f64, f64)> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    for (p, q) in [
        (-dx, a.x - bounds.min_x),
        (dx, bounds.max_x - a.x),
        (-dy, a.y - bounds.min_y),
        (dy, bounds.max_y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            if r > t1 {
                return None;
            }
            t0 = t0.max(r);
        } else {
            if r < t0 {
                return None;
            }
            t1 = t1.min(r);
        }
    }
    (t0 <= t1).then_some((t0, t1))
}

/// Douglas–Peucker on horizontal positions. Iterative, so a 100 000-point
/// track does not recurse that deep. First and last points are always kept.
pub fn simplify(points: &[LocalPoint], tolerance_m: f64) -> Vec<LocalPoint> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((first, last)) = stack.pop() {
        if last <= first + 1 {
            continue;
        }
        let (mut worst, mut worst_d) = (first, -1.0);
        for (i, p) in points.iter().enumerate().take(last).skip(first + 1) {
            let d = distance_to_segment(*p, points[first], points[last]);
            if d > worst_d {
                worst = i;
                worst_d = d;
            }
        }
        if worst_d > tolerance_m {
            keep[worst] = true;
            stack.push((first, worst));
            stack.push((worst, last));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

fn distance_to_segment(p: LocalPoint, a: LocalPoint, b: LocalPoint) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    (p.x - (a.x + dx * t)).hypot(p.y - (a.y + dy * t))
}

/// Inserts evenly spaced points so no gap exceeds `spacing_m`. The original
/// vertices are all kept.
pub fn densify(points: &[(f64, f64)], spacing_m: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(points.len());
    for (i, &p) in points.iter().enumerate() {
        if i > 0 {
            let q = points[i - 1];
            let length = (p.0 - q.0).hypot(p.1 - q.1);
            let steps = (length / spacing_m).ceil().max(1.0) as usize;
            for k in 1..steps {
                let t = k as f64 / steps as f64;
                out.push((q.0 + (p.0 - q.0) * t, q.1 + (p.1 - q.1) * t));
            }
        }
        out.push(p);
    }
    out
}

/// A densified point with its heightmap height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrapedPoint {
    pub x: f64,
    pub y: f64,
    /// Height from the DEM, metres (before the ribbon lift).
    pub h: f32,
    /// Horizontal distance from the start of the track, metres. Gaps between
    /// parts are not counted.
    pub d: f64,
}

/// One elevation profile sample, with its place in the frame for the 3D cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileSample {
    pub d: f64,
    pub h: f32,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TrackStats {
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    pub min_ele_m: f64,
    pub max_ele_m: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrapedTrack {
    pub parts: Vec<Vec<DrapedPoint>>,
    pub stats: TrackStats,
    pub profile: Vec<ProfileSample>,
}

/// Densifies, samples the heightmap, and computes the statistics and the
/// profile. `sample` returns the ground height at local `(x, y)`; a point it
/// cannot answer takes its neighbour's height, then `fallback`.
pub fn drape_track(
    parts: &[Vec<(f64, f64)>],
    sample: impl Fn(f64, f64) -> Option<f32>,
    fallback: f32,
) -> DrapedTrack {
    drape_track_with_levels(parts, |x, y| sample(x, y).map(|h| (h, 0)), fallback).0
}

/// [`drape_track`] with, per draped point, the quadtree level of the height
/// tile it was sampled from (`sample` returns height and level, like
/// `ground_height_and_level`). A point the heightmap could not answer gets
/// level 0. The incremental re-drape (US-23) starts from these levels.
pub fn drape_track_with_levels(
    parts: &[Vec<(f64, f64)>],
    sample: impl Fn(f64, f64) -> Option<(f32, u32)>,
    fallback: f32,
) -> (DrapedTrack, Vec<Vec<u32>>) {
    let mut draped = Vec::with_capacity(parts.len());
    let mut levels = Vec::with_capacity(parts.len());
    let mut d = 0.0;
    for part in parts {
        let dense = densify(part, DRAPE_SPACING_M);
        let samples: Vec<Option<(f32, u32)>> = dense.iter().map(|&(x, y)| sample(x, y)).collect();
        let heights: Vec<Option<f32>> = samples.iter().map(|s| s.map(|(h, _)| h)).collect();
        levels.push(samples.iter().map(|s| s.map_or(0, |(_, l)| l)).collect());
        let filled = fill_gaps(&heights, fallback);
        let mut out = Vec::with_capacity(dense.len());
        for (i, (&(x, y), h)) in dense.iter().zip(filled).enumerate() {
            if i > 0 {
                let (px, py) = dense[i - 1];
                d += (x - px).hypot(y - py);
            }
            out.push(DrapedPoint { x, y, h, d });
        }
        draped.push(out);
    }
    let mut stats = TrackStats {
        distance_m: d,
        min_ele_m: f64::INFINITY,
        max_ele_m: f64::NEG_INFINITY,
        ..TrackStats::default()
    };
    let mut smoothed_parts = Vec::with_capacity(draped.len());
    for part in &draped {
        let heights: Vec<f64> = part.iter().map(|p| f64::from(p.h)).collect();
        let smooth = median_filter(&heights, MEDIAN_WINDOW);
        let (up, down) = elevation_gain(&smooth, ELEVATION_THRESHOLD_M);
        stats.ascent_m += up;
        stats.descent_m += down;
        for &h in &smooth {
            stats.min_ele_m = stats.min_ele_m.min(h);
            stats.max_ele_m = stats.max_ele_m.max(h);
        }
        smoothed_parts.push(smooth);
    }
    if !stats.min_ele_m.is_finite() {
        stats.min_ele_m = f64::from(fallback);
        stats.max_ele_m = f64::from(fallback);
    }
    let profile = build_profile(&draped, &smoothed_parts, PROFILE_MAX_SAMPLES);
    let track = DrapedTrack {
        parts: draped,
        stats,
        profile,
    };
    (track, levels)
}

fn fill_gaps(heights: &[Option<f32>], fallback: f32) -> Vec<f32> {
    let first = heights.iter().flatten().copied().next().unwrap_or(fallback);
    let mut last = first;
    heights
        .iter()
        .map(|h| {
            if let Some(h) = h {
                last = *h;
            }
            last
        })
        .collect()
}

/// Centred running median. Near the ends the window shrinks symmetrically,
/// so the first and last heights are kept.
pub fn median_filter(values: &[f64], window: usize) -> Vec<f64> {
    let half = window / 2;
    let mut scratch = Vec::with_capacity(window);
    (0..values.len())
        .map(|i| {
            let reach = half.min(i).min(values.len() - 1 - i);
            let (lo, hi) = (i - reach, i + reach + 1);
            scratch.clear();
            scratch.extend_from_slice(&values[lo..hi]);
            scratch.sort_by(f64::total_cmp);
            let n = scratch.len();
            if n % 2 == 1 {
                scratch[n / 2]
            } else {
                (scratch[n / 2 - 1] + scratch[n / 2]) * 0.5
            }
        })
        .collect()
}

/// D+ and D− with a hysteresis threshold. A rise or a fall is only counted
/// once the height has moved more than `threshold_m` from the last extreme;
/// the climb in progress at the end of the series is counted in full.
pub fn elevation_gain(heights: &[f64], threshold_m: f64) -> (f64, f64) {
    #[derive(Clone, Copy, PartialEq)]
    enum Trend {
        Flat,
        Up,
        Down,
    }
    let Some(&first) = heights.first() else {
        return (0.0, 0.0);
    };
    let (mut up, mut down) = (0.0, 0.0);
    let mut extreme = first;
    let mut candidate = first;
    let mut trend = Trend::Flat;
    for &h in &heights[1..] {
        match trend {
            Trend::Flat => {
                if h - extreme > threshold_m {
                    trend = Trend::Up;
                    candidate = h;
                } else if extreme - h > threshold_m {
                    trend = Trend::Down;
                    candidate = h;
                }
            }
            Trend::Up => {
                if h > candidate {
                    candidate = h;
                } else if candidate - h > threshold_m {
                    up += candidate - extreme;
                    extreme = candidate;
                    candidate = h;
                    trend = Trend::Down;
                }
            }
            Trend::Down => {
                if h < candidate {
                    candidate = h;
                } else if h - candidate > threshold_m {
                    down += extreme - candidate;
                    extreme = candidate;
                    candidate = h;
                    trend = Trend::Up;
                }
            }
        }
    }
    match trend {
        Trend::Up => up += candidate - extreme,
        Trend::Down => down += extreme - candidate,
        Trend::Flat => {}
    }
    (up, down)
}

fn build_profile(
    parts: &[Vec<DrapedPoint>],
    smoothed: &[Vec<f64>],
    max_samples: usize,
) -> Vec<ProfileSample> {
    let all: Vec<ProfileSample> = parts
        .iter()
        .zip(smoothed)
        .flat_map(|(part, smooth)| {
            part.iter().zip(smooth).map(|(p, &h)| ProfileSample {
                d: p.d,
                h: h as f32,
                x: p.x,
                y: p.y,
            })
        })
        .collect();
    if all.len() <= max_samples || max_samples < 2 {
        return all;
    }
    let last = all.len() - 1;
    (0..max_samples)
        .map(|i| all[(i * last + (max_samples - 1) / 2) / (max_samples - 1)])
        .collect()
}

/// Profile sample nearest to distance `d` (metres along the track).
pub fn profile_at(profile: &[ProfileSample], d: f64) -> Option<ProfileSample> {
    let index = profile.partition_point(|s| s.d < d);
    let candidates = [index.checked_sub(1), Some(index)];
    candidates
        .into_iter()
        .flatten()
        .filter_map(|i| profile.get(i))
        .min_by(|a, b| (a.d - d).abs().total_cmp(&(b.d - d).abs()))
        .copied()
}

/// Grade between two profile samples around `d`, percent, over ±100 m.
pub fn grade_at(profile: &[ProfileSample], d: f64) -> Option<f64> {
    let a = profile_at(profile, (d - 100.0).max(0.0))?;
    let b = profile_at(profile, d + 100.0)?;
    let run = b.d - a.d;
    (run > 1.0).then(|| f64::from(b.h - a.h) / run * 100.0)
}

/// Smallest distance from `click` to a projected polyline, CSS pixels, and
/// the index of the nearer end of that segment. `None` marks a point off
/// screen or behind the camera; segments touching it are skipped.
pub fn distance_to_projected(points: &[Option<[f32; 2]>], click: [f32; 2]) -> Option<(f32, usize)> {
    let mut best: Option<(f32, usize)> = None;
    let mut consider = |d: f32, i: usize| {
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, i));
        }
    };
    if points.len() == 1 {
        if let Some(p) = points[0] {
            consider((p[0] - click[0]).hypot(p[1] - click[1]), 0);
        }
    }
    for (i, pair) in points.windows(2).enumerate() {
        let (Some(a), Some(b)) = (pair[0], pair[1]) else {
            continue;
        };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((click[0] - a[0]) * dx + (click[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let d = (click[0] - (a[0] + dx * t)).hypot(click[1] - (a[1] + dy * t));
        consider(d, if t < 0.5 { i } else { i + 1 });
    }
    best
}

/// Camera pose framing a box of the frame: pitch −35°, 15 % margin, looking
/// from the side where the camera already is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramePose {
    /// X east, height, Y north (the viewer's X, Y, Z).
    pub eye: [f64; 3],
    pub heading_deg: f64,
    pub pitch_deg: f64,
}

pub const FRAME_PITCH_DEG: f64 = -35.0;
pub const FRAME_MARGIN: f64 = 0.15;

#[allow(clippy::too_many_arguments)]
pub fn frame_box(
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    min_h: f64,
    max_h: f64,
    camera_xy: (f64, f64),
    camera_heading_deg: f64,
    fov_y_deg: f64,
    aspect: f64,
) -> FramePose {
    let (cx, cy) = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    let ch = (min_h + max_h) * 0.5;
    let radius = ((max_x - min_x).hypot(max_y - min_y) * 0.5)
        .max((max_h - min_h) * 0.5)
        .max(150.0)
        * (1.0 + FRAME_MARGIN);
    let half_y = (fov_y_deg.to_radians() * 0.5).max(0.05);
    let half_x = (half_y.tan() * aspect.max(0.2)).atan();
    let distance = radius / half_y.min(half_x).sin();
    let (dx, dy) = (cx - camera_xy.0, cy - camera_xy.1);
    let heading_deg = if dx.hypot(dy) > 1.0 {
        dx.atan2(dy).to_degrees()
    } else {
        camera_heading_deg
    };
    let heading = heading_deg.to_radians();
    let pitch = FRAME_PITCH_DEG.to_radians();
    let horizontal = distance * pitch.cos();
    FramePose {
        eye: [
            cx - heading.sin() * horizontal,
            ch - pitch.sin() * distance,
            cy - heading.cos() * horizontal,
        ],
        heading_deg,
        pitch_deg: FRAME_PITCH_DEG,
    }
}

/// `#RRGGBB` to linear RGBA (the swap chain is sRGB, so the shader writes
/// linear values).
pub fn hex_to_linear_rgba(hex: &str, alpha: f32) -> [f32; 4] {
    let hex = hex.trim_start_matches('#');
    let channel = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|c| u8::from_str_radix(c, 16).ok())
            .map(|v| {
                let c = f32::from(v) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            })
            .unwrap_or(1.0)
    };
    [channel(0), channel(2), channel(4), alpha]
}

/// Ribbon vertex: the shader widens each segment in screen space.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RibbonVertex {
    /// This end of the segment, viewer frame (X east, Y up, Z north).
    pub position: [f32; 3],
    /// The other end, for the screen direction.
    pub other: [f32; 3],
    /// −1 or +1: which side of the line, already flipped for the far end.
    pub side: f32,
    /// Full width in CSS pixels.
    pub width_px: f32,
    pub color: [f32; 4],
}

/// Appends two triangles per segment of `points` (viewer frame).
pub fn push_ribbon(
    out: &mut Vec<RibbonVertex>,
    points: &[[f32; 3]],
    width_px: f32,
    color: [f32; 4],
) {
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a == b {
            continue;
        }
        let at_a = |side: f32| RibbonVertex {
            position: a,
            other: b,
            side,
            width_px,
            color,
        };
        // At B the direction to the other end is reversed, so the side is too.
        let at_b = |side: f32| RibbonVertex {
            position: b,
            other: a,
            side: -side,
            width_px,
            color,
        };
        out.extend_from_slice(&[
            at_a(-1.0),
            at_a(1.0),
            at_b(1.0),
            at_a(-1.0),
            at_b(1.0),
            at_b(-1.0),
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> AreaBounds {
        AreaBounds {
            min_x: 0.0,
            max_x: 1000.0,
            min_y: 0.0,
            max_y: 1000.0,
        }
    }

    fn line(points: &[(f64, f64)]) -> Vec<LocalPoint> {
        points.iter().map(|&(x, y)| LocalPoint::xy(x, y)).collect()
    }

    fn maladeta() -> (LocalProjection, AreaBounds) {
        let projection = LocalProjection::local_equirectangular(0.615, 42.64);
        let (x0, y0) = projection.to_local(0.50, 42.57);
        let (x1, y1) = projection.to_local(0.73, 42.71);
        (
            projection,
            AreaBounds {
                min_x: x0,
                max_x: x1,
                min_y: y0,
                max_y: y1,
            },
        )
    }

    fn gpx(lon: f64, lat: f64) -> GpxPoint {
        GpxPoint {
            lon,
            lat,
            ele: None,
            time_s: None,
        }
    }

    #[test]
    fn a_track_inside_the_box_is_not_clipped() {
        let clip = clip_to_box(
            &[line(&[(10.0, 10.0), (500.0, 500.0), (900.0, 100.0)])],
            &bounds(),
        );
        assert!(!clip.clipped);
        assert_eq!(clip.outside_m, 0.0);
        assert_eq!(clip.parts.len(), 1);
        assert_eq!(clip.parts[0].len(), 3);
    }

    #[test]
    fn a_track_crossing_the_edge_is_cut_at_the_edge() {
        let mut a = LocalPoint::xy(500.0, 500.0);
        a.ele = Some(1000.0);
        let mut b = LocalPoint::xy(1500.0, 500.0);
        b.ele = Some(2000.0);
        let clip = clip_to_box(&[vec![a, b]], &bounds());
        assert!(clip.clipped);
        assert!((clip.outside_m - 500.0).abs() < 1e-9);
        let part = &clip.parts[0];
        assert_eq!(part.len(), 2);
        assert_eq!((part[1].x, part[1].y), (1000.0, 500.0));
        assert_eq!(
            part[1].ele,
            Some(1500.0),
            "elevation interpolated at the cut"
        );
    }

    #[test]
    fn leaving_and_coming_back_makes_two_parts() {
        let clip = clip_to_box(
            &[line(&[
                (500.0, 500.0),
                (500.0, 1500.0),
                (600.0, 1500.0),
                (600.0, 500.0),
            ])],
            &bounds(),
        );
        assert_eq!(clip.parts.len(), 2);
        assert_eq!(clip.parts[0].last().map(|p| p.y), Some(1000.0));
        assert_eq!(
            clip.parts[1].first().map(|p| (p.x, p.y)),
            Some((600.0, 1000.0))
        );
        assert!((clip.outside_m - (500.0 + 100.0 + 500.0)).abs() < 1e-9);
    }

    #[test]
    fn a_segment_crossing_the_whole_box_is_kept_between_the_edges() {
        let clip = clip_to_box(&[line(&[(-500.0, 500.0), (1500.0, 500.0)])], &bounds());
        assert_eq!(clip.parts.len(), 1);
        assert_eq!(clip.parts[0][0].x, 0.0);
        assert_eq!(clip.parts[0][1].x, 1000.0);
    }

    #[test]
    fn a_track_entirely_outside_is_refused() {
        let (projection, bounds) = maladeta();
        // Bagnères-de-Luchon, north of the box.
        let luchon = vec![vec![gpx(0.593, 42.790), gpx(0.600, 42.800)]];
        assert_eq!(
            prepare_track(&projection, &bounds, &luchon),
            Err(GpxError::OutsideArea)
        );
    }

    #[test]
    fn a_track_partly_outside_is_flagged_and_measured() {
        let (projection, bounds) = maladeta();
        // From the Besurta north past the 42.71° edge.
        let track = vec![vec![
            gpx(0.650, 42.690),
            gpx(0.650, 42.700),
            gpx(0.650, 42.730),
        ]];
        let geometry = prepare_track(&projection, &bounds, &track).unwrap();
        assert!(geometry.clipped);
        // 0.02° of latitude is about 2.2 km.
        assert!(
            (2_100.0..2_300.0).contains(&geometry.outside_m),
            "{}",
            geometry.outside_m
        );
        let last = geometry.parts[0].last().unwrap();
        let (_, lat) = projection.to_wgs84(last.x, last.y);
        assert!((lat - 42.71).abs() < 1e-9);
    }

    #[test]
    fn simplification_removes_collinear_noise_and_keeps_corners() {
        // An L: 1 km east then 1 km north, every 10 m, with ±2 m jitter.
        let mut points = Vec::new();
        for i in 0..=100 {
            let jitter = if i % 2 == 0 { 2.0 } else { -2.0 };
            points.push(LocalPoint::xy(f64::from(i) * 10.0, jitter));
        }
        for i in 1..=100 {
            let jitter = if i % 2 == 0 { 2.0 } else { -2.0 };
            points.push(LocalPoint::xy(1000.0 + jitter, f64::from(i) * 10.0));
        }
        let simple = simplify(&points, SIMPLIFY_TOLERANCE_M);
        assert!(simple.len() <= 5, "kept {} points", simple.len());
        assert_eq!(simple.first(), points.first());
        assert_eq!(simple.last(), points.last());
        assert!(
            simple
                .iter()
                .any(|p| (p.x - 1000.0).abs() < 3.0 && p.y.abs() < 3.0),
            "the corner survives: {simple:?}"
        );
        // A 6 m detour is above tolerance and stays.
        let bump = line(&[
            (0.0, 0.0),
            (50.0, 0.0),
            (100.0, 6.0),
            (150.0, 0.0),
            (200.0, 0.0),
        ]);
        assert!(simplify(&bump, SIMPLIFY_TOLERANCE_M).contains(&LocalPoint::xy(100.0, 6.0)));
        let small = line(&[
            (0.0, 0.0),
            (50.0, 0.0),
            (100.0, 4.0),
            (150.0, 0.0),
            (200.0, 0.0),
        ]);
        assert_eq!(simplify(&small, SIMPLIFY_TOLERANCE_M).len(), 2);
    }

    #[test]
    fn simplification_handles_a_closed_loop() {
        let square = line(&[
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 100.0),
            (0.0, 100.0),
            (0.0, 0.0),
        ]);
        assert_eq!(simplify(&square, SIMPLIFY_TOLERANCE_M), square);
    }

    #[test]
    fn densify_respects_the_spacing_and_keeps_vertices() {
        let dense = densify(&[(0.0, 0.0), (100.0, 0.0), (100.0, 5.0)], DRAPE_SPACING_M);
        assert_eq!(dense.first(), Some(&(0.0, 0.0)));
        assert!(dense.contains(&(100.0, 0.0)));
        assert_eq!(dense.last(), Some(&(100.0, 5.0)));
        for pair in dense.windows(2) {
            let gap = (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
            assert!(gap <= DRAPE_SPACING_M + 1e-9 && gap > 0.0, "{gap}");
        }
        assert_eq!(dense.len(), 5 + 1 + 1);
    }

    #[test]
    fn draping_follows_a_synthetic_heightmap() {
        // A plane rising 10 % to the east, 1 500 m at x = 0.
        let plane = |x: f64, _y: f64| Some((1500.0 + 0.1 * x) as f32);
        let track = drape_track(&[vec![(0.0, 0.0), (1000.0, 0.0)]], plane, 0.0);
        let part = &track.parts[0];
        assert_eq!(part.len(), 51);
        for p in part {
            assert!((f64::from(p.h) - (1500.0 + 0.1 * p.x)).abs() < 1e-3);
        }
        assert!((track.stats.distance_m - 1000.0).abs() < 1e-9);
        assert!((track.stats.ascent_m - 100.0).abs() < 1e-3);
        assert_eq!(track.stats.descent_m, 0.0);
        assert!((track.stats.min_ele_m - 1500.0).abs() < 1e-3);
        assert!((track.stats.max_ele_m - 1600.0).abs() < 1e-3);
        assert_eq!(track.profile.first().map(|s| s.d), Some(0.0));
        assert_eq!(track.profile.last().map(|s| s.d), Some(1000.0));
    }

    #[test]
    fn draping_fills_holes_in_the_heightmap() {
        let holey = |x: f64, _y: f64| (x > 30.0).then_some(2000.0_f32);
        let track = drape_track(&[vec![(0.0, 0.0), (100.0, 0.0)]], holey, 1.0);
        assert!(track.parts[0].iter().all(|p| p.h == 2000.0));
        let none = drape_track(&[vec![(0.0, 0.0), (10.0, 0.0)]], |_, _| None, 1234.0);
        assert!(none.parts[0].iter().all(|p| p.h == 1234.0));
    }

    #[test]
    fn distance_does_not_bridge_parts() {
        let flat = |_: f64, _: f64| Some(2000.0_f32);
        let track = drape_track(
            &[
                vec![(0.0, 0.0), (100.0, 0.0)],
                vec![(500.0, 0.0), (500.0, 50.0)],
            ],
            flat,
            0.0,
        );
        assert!((track.stats.distance_m - 150.0).abs() < 1e-9);
        assert_eq!(track.parts[1][0].d, 100.0);
    }

    #[test]
    fn hysteresis_ignores_noise_and_counts_real_climbs() {
        let noise: Vec<f64> = (0..200)
            .map(|i| 1000.0 + if i % 2 == 0 { 2.0 } else { -2.0 })
            .collect();
        assert_eq!(elevation_gain(&noise, ELEVATION_THRESHOLD_M), (0.0, 0.0));
        let up_down = [1000.0, 1050.0, 1100.0, 1097.0, 1100.0, 1050.0, 1020.0];
        let (up, down) = elevation_gain(&up_down, ELEVATION_THRESHOLD_M);
        assert_eq!(up, 100.0);
        assert_eq!(down, 80.0);
        // A 4 m step is below the threshold, an 8 m step counts.
        assert_eq!(elevation_gain(&[0.0, 4.0], 5.0), (0.0, 0.0));
        assert_eq!(elevation_gain(&[0.0, 8.0, 0.0], 5.0), (8.0, 8.0));
        assert_eq!(elevation_gain(&[], 5.0), (0.0, 0.0));
    }

    #[test]
    fn median_filter_removes_a_spike() {
        let spiky = [10.0, 10.0, 90.0, 10.0, 10.0, 11.0];
        let smooth = median_filter(&spiky, 5);
        assert!(smooth.iter().all(|&h| h <= 11.0), "{smooth:?}");
        assert_eq!(median_filter(&[], 5), Vec::<f64>::new());
        assert_eq!(median_filter(&[3.0], 5), vec![3.0]);
    }

    #[test]
    fn profile_is_capped_and_keeps_both_ends() {
        let flat = |x: f64, _: f64| Some((x * 0.01) as f32);
        let track = drape_track(&[vec![(0.0, 0.0), (20_000.0, 0.0)]], flat, 0.0);
        assert_eq!(track.profile.len(), PROFILE_MAX_SAMPLES);
        assert_eq!(track.profile[0].d, 0.0);
        assert_eq!(track.profile.last().unwrap().d, 20_000.0);
        assert!(track.profile.windows(2).all(|w| w[1].d >= w[0].d));
        let hit = profile_at(&track.profile, 10_020.0).unwrap();
        assert!((hit.d - 10_020.0).abs() < 60.0, "{}", hit.d);
        let grade = grade_at(&track.profile, 10_000.0).unwrap();
        assert!((grade - 1.0).abs() < 0.2, "{grade}");
    }

    #[test]
    fn prepare_track_counts_points_segments_and_time() {
        let (projection, bounds) = maladeta();
        let mut a = gpx(0.64, 42.69);
        a.time_s = Some(100.0);
        a.ele = Some(1900.0);
        let mut b = gpx(0.645, 42.69);
        b.time_s = Some(160.0);
        let mut c = gpx(0.65, 42.69);
        c.time_s = Some(400.0);
        let geometry =
            prepare_track(&projection, &bounds, &[vec![a, b, c], vec![gpx(0.6, 42.6)]]).unwrap();
        assert_eq!(geometry.raw_points, 4);
        assert_eq!(geometry.segments, 2);
        assert_eq!(
            geometry.kept_points,
            2 + 1,
            "the collinear middle point goes"
        );
        assert_eq!(geometry.duration_s, Some(300.0));
        assert!(geometry.has_gpx_elevation);
        assert!(!geometry.clipped);
    }

    #[test]
    fn the_sample_files_in_docs_import_as_documented() {
        let (projection, bounds) = maladeta();
        let prepare = |text: &str| {
            let file = crate::gpx::parse_gpx(text).unwrap();
            prepare_track(&projection, &bounds, &file.tracks[0].segments)
        };
        let aneto = prepare(include_str!("../../../docs/samples/aneto-normale.gpx")).unwrap();
        assert!(!aneto.clipped);
        assert!(
            aneto.kept_points < aneto.raw_points / 4,
            "{} of {}",
            aneto.kept_points,
            aneto.raw_points
        );
        assert!(aneto.duration_s.is_some());
        let over = prepare(include_str!("../../../docs/samples/debordante.gpx")).unwrap();
        assert!(over.clipped);
        assert_eq!(over.parts.len(), 2, "out past 42.71° N and back in");
        assert_eq!(
            prepare(include_str!("../../../docs/samples/luchon.gpx")),
            Err(GpxError::OutsideArea)
        );
        let route = crate::gpx::parse_gpx(include_str!("../../../docs/samples/itineraire-rte.gpx"))
            .unwrap();
        assert!(route.tracks[0].from_route);
    }

    #[test]
    fn picking_measures_distance_to_projected_segments() {
        let pts = [
            Some([0.0, 0.0]),
            Some([100.0, 0.0]),
            None,
            Some([200.0, 0.0]),
        ];
        let (d, i) = distance_to_projected(&pts, [30.0, 6.0]).unwrap();
        assert!((d - 6.0).abs() < 1e-4);
        assert_eq!(i, 0);
        let (_, i) = distance_to_projected(&pts, [90.0, 3.0]).unwrap();
        assert_eq!(i, 1);
        // The off-screen point breaks the line: nothing between 100 and 200.
        let (d, _) = distance_to_projected(&pts, [150.0, 0.0]).unwrap();
        assert!((d - 50.0).abs() < 1e-4);
        assert_eq!(distance_to_projected(&[None, None], [0.0, 0.0]), None);
    }

    #[test]
    fn framing_looks_at_the_box_from_the_camera_side() {
        let pose = frame_box(
            0.0,
            2000.0,
            0.0,
            2000.0,
            2000.0,
            3000.0,
            (1000.0, -5000.0),
            0.0,
            55.0,
            16.0 / 9.0,
        );
        assert!(
            pose.heading_deg.abs() < 1e-6,
            "camera south of the box looks north"
        );
        assert!(pose.eye[2] < 0.0, "eye stays on the south side");
        assert!(pose.eye[1] > 3000.0);
        assert_eq!(pose.pitch_deg, -35.0);
        // The box centre lies on the view axis.
        let back = ((1000.0 - pose.eye[2]).hypot(0.0), 2500.0 - pose.eye[1]);
        let pitch = back.1.atan2(back.0).to_degrees();
        assert!((pitch + 35.0).abs() < 1e-6, "{pitch}");
    }

    #[test]
    fn palette_colours_are_linearised() {
        let white = hex_to_linear_rgba("#FFFFFF", 1.0);
        assert_eq!(white, [1.0, 1.0, 1.0, 1.0]);
        let magenta = hex_to_linear_rgba(TRACK_PALETTE[0], 0.5);
        assert!((magenta[0] - 0.871).abs() < 0.01, "{magenta:?}");
        assert_eq!(magenta[3], 0.5);
    }

    #[test]
    fn ribbon_has_two_triangles_per_segment() {
        let mut out = Vec::new();
        push_ribbon(
            &mut out,
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
            ],
            3.0,
            [1.0; 4],
        );
        assert_eq!(out.len(), 12, "the repeated point adds nothing");
        assert_eq!(out[0].position, [0.0, 0.0, 0.0]);
        assert_eq!(out[2].position, [1.0, 0.0, 0.0]);
        assert_eq!(out[2].other, [0.0, 0.0, 0.0]);
        assert_eq!(out[2].side, -1.0, "the far end flips the side");
        assert_eq!(std::mem::size_of::<RibbonVertex>(), 48);
    }
}
