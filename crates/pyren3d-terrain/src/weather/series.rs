//! « Météo évolutive en cours de sortie » (US-35): the hourly series a run
//! reads, frozen at its start (manual, autoplay) or at the ghost popover's
//! opening — the « entrée de cache » of the US-32 determinism — and its
//! interpolation inside the 1 s step. Pure f64, no clock, no randomness:
//! identical inputs give identical values at the same simulated second at
//! ×1, ×50 and in the ghost.
//!
//! **Interpolation (table of the page).** Temperature, humidity, cloud
//! cover, visibility, wind and gusts are instant values at the full hour:
//! linear between `h` and `h + 1` (the wind direction by the shortest arc).
//! Precipitation and snowfall are sums of the preceding hour: converted to
//! rates placed at the middle of their hour (`h − 0,5`), then linear between
//! two middles (no step at the full hour). With the raw sums as node
//! values a steep hour would lose or gain up to a quarter of its sum, so
//! the node values are corrected once, when the series is frozen, so that
//! the integral of each hour equals its sum (`¾ aₕ + (aₕ₋₁ + aₕ₊₁) / 8 =
//! rₕ`, projected Jacobi, nodes ≥ 0): every wet hour is kept exactly; a dry
//! hour next to a downpour receives the spill of the linear ramp. The WMO code is not interpolated: the
//! code of the hour containing `t` (only the storm alert reads it).
//!
//! **Space.** With several cached cells, a bilinear interpolation between
//! the centres of the neighbouring cells present (weights renormalised over
//! them; one cell alone when it is the only one). The temperature is then
//! brought to the runner's altitude by the US-30 gradient (6,5 °C / km)
//! from the blended cell elevation.
//!
//! **Beyond the horizon.** Past the last row: the last hour persists, no
//! extrapolation ([`WxSample::beyond`]); same rule for a scenario past its
//! 48 h.
//!
//! **Ground.** [`GroundState`] carries the soil humidity H (0 … 1) and the
//! snow-phase water of the last 6 simulated hours at the runner, advanced
//! by the shared step and initialised from the 12 past hours.

use super::atmo::temperature_at;
use super::cache::{CellKey, CELL_DEG};
use super::openmeteo::{CellValues, HourRow, Reading};
use super::params::{Evolution, MeteoParams};
use super::scenario::ScenarioId;
use super::scenario_series::series_of;

/// Version of the scenario file (determinism input with the scenario id).
pub const SCENARIO_FILE_VERSION: u32 = 2;

/// One cell's hourly rows (hourly, in order), frozen.
#[derive(Clone, Debug, PartialEq)]
pub struct CellSeries {
    pub cell: CellKey,
    /// Centre where the values hold (lat, lon).
    pub lat: f64,
    pub lon: f64,
    pub elevation_m: f64,
    pub rows: Vec<HourRow>,
    /// Rate nodes at the middles of the hours (precipitation mm/h, snowfall
    /// cm/h), corrected to keep each hour's sum.
    precip_nodes: Vec<f64>,
    snow_nodes: Vec<f64>,
}

/// Node values `a` with `¾ aₕ + (aₕ₋₁ + aₕ₊₁) / 8 = rₕ` (ends mirrored),
/// `a ≥ 0`: projected Jacobi, deterministic iteration count.
pub fn conserving_nodes(r: &[f64]) -> Vec<f64> {
    let n = r.len();
    let mut a: Vec<f64> = r.to_vec();
    if n < 2 {
        return a;
    }
    let mut next = a.clone();
    for _ in 0..60 {
        for h in 0..n {
            let l = if h == 0 { a[0] } else { a[h - 1] };
            let rr = if h + 1 == n { a[n - 1] } else { a[h + 1] };
            next[h] = ((r[h] - (l + rr) / 8.0) / 0.75).max(0.0);
            if r[h] <= 0.0 && next[h] > 0.0 {
                next[h] = 0.0;
            }
        }
        std::mem::swap(&mut a, &mut next);
    }
    a
}

impl CellSeries {
    pub fn new(cell: CellKey, lat: f64, lon: f64, elevation_m: f64, rows: Vec<HourRow>) -> Self {
        let p: Vec<f64> = rows.iter().map(|r| r.precip_mm.max(0.0)).collect();
        let s: Vec<f64> = rows.iter().map(|r| r.snowfall_cm.max(0.0)).collect();
        Self {
            cell,
            lat,
            lon,
            elevation_m,
            precip_nodes: conserving_nodes(&p),
            snow_nodes: conserving_nodes(&s),
            rows,
        }
    }

    fn t0(&self) -> f64 {
        self.rows.first().map_or(0.0, |r| r.time_s as f64)
    }

    /// Unix second of the last row (the horizon).
    pub fn last_s(&self) -> f64 {
        self.rows.last().map_or(0.0, |r| r.time_s as f64)
    }
}

/// Where a frozen series comes from (the determinism key, the bilan, the
/// GPX).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeriesOrigin {
    /// « Du jour »: the cached forecast, issued (fetched) at this instant.
    Live { issued_ms: f64 },
    /// A scenario of the v2 file, replayed from the chosen start hour.
    Scenario { id: ScenarioId, version: u32 },
}

impl SeriesOrigin {
    pub fn live(self) -> bool {
        matches!(self, SeriesOrigin::Live { .. })
    }

    /// The determinism input: `live:<issue ms>` or `scenario:<id>:v2`.
    pub fn key(self) -> String {
        match self {
            SeriesOrigin::Live { issued_ms } => format!("live:{}", issued_ms as i64),
            SeriesOrigin::Scenario { id, version } => format!("scenario:{}:v{version}", id.key()),
        }
    }
}

/// Local metres → (lat, lon), linearised once at the start point (cells of
/// 0,1° ≈ 11 × 8 km: the error over a run is far below a cell).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalGeo {
    pub x0: f64,
    pub y0: f64,
    pub lat0: f64,
    pub lon0: f64,
    /// Partial derivatives, degrees per metre.
    pub dlat_dx: f64,
    pub dlat_dy: f64,
    pub dlon_dx: f64,
    pub dlon_dy: f64,
}

impl LocalGeo {
    /// From the projection `to_lonlat(x, y) -> (lon, lat)` around `(x0, y0)`.
    pub fn around(x0: f64, y0: f64, to_lonlat: &dyn Fn(f64, f64) -> (f64, f64)) -> Self {
        const D: f64 = 1_000.0;
        let (lon0, lat0) = to_lonlat(x0, y0);
        let (lon_x, lat_x) = to_lonlat(x0 + D, y0);
        let (lon_y, lat_y) = to_lonlat(x0, y0 + D);
        Self {
            x0,
            y0,
            lat0,
            lon0,
            dlat_dx: (lat_x - lat0) / D,
            dlat_dy: (lat_y - lat0) / D,
            dlon_dx: (lon_x - lon0) / D,
            dlon_dy: (lon_y - lon0) / D,
        }
    }

    pub fn lat_lon(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.x0, y - self.y0);
        (
            self.lat0 + self.dlat_dx * dx + self.dlat_dy * dy,
            self.lon0 + self.dlon_dx * dx + self.dlon_dy * dy,
        )
    }
}

/// The frozen series of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherSeries {
    pub origin: SeriesOrigin,
    /// At least one; `cells[0]` is the cell of the start.
    pub cells: Vec<CellSeries>,
    /// To place the runner among the cells (`None`: `cells[0]` only).
    pub geo: Option<LocalGeo>,
}

/// The interpolated weather of the cell(s) at one instant, before the
/// altitude correction. `Copy`: computed every step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WxSample {
    /// The instant, Unix s.
    pub t_s: f64,
    pub elevation_m: f64,
    pub t_c: f64,
    pub rh_pct: f64,
    pub cloud_pct: f64,
    pub visibility_m: f64,
    pub wind_kmh: f64,
    pub wind_dir_deg: f64,
    pub gust_kmh: f64,
    /// Rates, mm/h of water and cm/h of snow.
    pub precip_mm_h: f64,
    pub snowfall_cm_h: f64,
    /// Code of the hour containing `t` (not interpolated).
    pub code: u16,
    /// Past the last row: its values persist.
    pub beyond: bool,
    /// Unix second of the last row (the « conditions de 21 h »).
    pub horizon_s: f64,
}

impl WxSample {
    /// As US-30 cell values (`recent_*` unused by US-35, set to the rate).
    pub fn values(&self) -> CellValues {
        CellValues {
            time_s: self.t_s.floor() as i64,
            elevation_m: self.elevation_m,
            t_c: self.t_c,
            rh_pct: self.rh_pct,
            precip_mm_h: self.precip_mm_h,
            rain_mm_h: 0.0,
            snowfall_cm_h: self.snowfall_cm_h,
            code: self.code,
            cloud_pct: self.cloud_pct,
            wind_kmh: self.wind_kmh,
            wind_dir_deg: self.wind_dir_deg,
            gust_kmh: self.gust_kmh,
            freezing_level_m: None,
            recent_precip_mm: self.precip_mm_h,
            recent_snow_cm: self.snowfall_cm_h,
        }
    }

    /// Temperature at altitude `z`, °C (US-30 gradient).
    pub fn t_at(&self, p: &MeteoParams, z: f64) -> f64 {
        temperature_at(p, self.t_c, self.elevation_m, z)
    }
}

/// `a + f (b − a)`.
fn lerp(a: f64, b: f64, f: f64) -> f64 {
    a + (b - a) * f
}

/// Direction from `a` to `b` by the shortest arc, degrees in [0, 360).
pub fn lerp_dir(a: f64, b: f64, f: f64) -> f64 {
    let d = (b - a + 540.0).rem_euclid(360.0) - 180.0;
    (a + d * f).rem_euclid(360.0)
}

/// Share of the precipitation that falls as snow at `t_c` (phase at the
/// runner's altitude): 1 at or below 0 °C, 0 at or above 2 °C, linear
/// between.
pub fn snow_fraction(ev: &Evolution, t_c: f64) -> f64 {
    let (lo, hi) = (ev.phase.neige_max_c, ev.phase.pluie_min_c);
    if t_c <= lo {
        1.0
    } else if t_c >= hi {
        0.0
    } else {
        (hi - t_c) / (hi - lo)
    }
}

/// Fallback visibility of an hour without one (named hypothesis), m.
pub fn fallback_visibility(
    ev: &Evolution,
    rh_pct: f64,
    cloud_pct: f64,
    precip_mm_h: f64,
    snow: bool,
) -> f64 {
    let v = &ev.visibilite;
    let mut out = v.degagee_m;
    if rh_pct >= v.dans_nuage_hr_min && cloud_pct >= v.dans_nuage_nebulosite_min {
        out = out.min(v.dans_nuage_m);
    }
    if precip_mm_h >= ev.precipitation_min_mm_h {
        let (at1, exp) = if snow {
            (v.neige_m_a_1mm, v.neige_exposant)
        } else {
            (v.pluie_m_a_1mm, v.pluie_exposant)
        };
        out = out.min(at1 * precip_mm_h.powf(-exp));
    }
    out.max(v.min_m)
}

/// The visibility of a row: the source's, else the fallback (snow when the
/// cell reports snowfall).
fn row_visibility(ev: &Evolution, r: &HourRow) -> f64 {
    r.visibility_m.unwrap_or_else(|| {
        fallback_visibility(ev, r.rh_pct, r.cloud_pct, r.precip_mm, r.snowfall_cm > 0.0)
    })
}

/// One cell at `t`.
fn sample_cell(ev: &Evolution, c: &CellSeries, t: f64) -> WxSample {
    let n = c.rows.len();
    let last = c.rows[n - 1];
    let x = (t - c.t0()) / 3_600.0;
    // Instant values: rows i and i + 1.
    let (i, f) = if x <= 0.0 {
        (0, 0.0)
    } else if x >= (n - 1) as f64 {
        (n - 1, 0.0)
    } else {
        let i = x.floor() as usize;
        (i, x - i as f64)
    };
    let a = c.rows[i];
    let b = c.rows[(i + 1).min(n - 1)];
    // Rates: middles at row − 0,5.
    let y = x + 0.5;
    let (j, g) = if y <= 0.0 {
        (0, 0.0)
    } else if y >= (n - 1) as f64 {
        (n - 1, 0.0)
    } else {
        let j = y.floor() as usize;
        (j, y - j as f64)
    };
    let j1 = (j + 1).min(n - 1);
    // The hour containing t: the row ending at or after it.
    let k = if x <= 0.0 {
        0
    } else {
        (x.ceil() as usize).min(n - 1)
    };
    // Beyond the horizon the last hour persists, its own sums included.
    let beyond = t > last.time_s as f64;
    let (precip, snow) = if beyond {
        (last.precip_mm, last.snowfall_cm)
    } else {
        (
            lerp(c.precip_nodes[j], c.precip_nodes[j1], g).max(0.0),
            lerp(c.snow_nodes[j], c.snow_nodes[j1], g).max(0.0),
        )
    };
    WxSample {
        t_s: t,
        elevation_m: c.elevation_m,
        t_c: lerp(a.t_c, b.t_c, f),
        rh_pct: lerp(a.rh_pct, b.rh_pct, f),
        cloud_pct: lerp(a.cloud_pct, b.cloud_pct, f),
        visibility_m: lerp(row_visibility(ev, &a), row_visibility(ev, &b), f),
        wind_kmh: lerp(a.wind_kmh, b.wind_kmh, f),
        wind_dir_deg: lerp_dir(a.wind_dir_deg, b.wind_dir_deg, f),
        gust_kmh: lerp(a.gust_kmh, b.gust_kmh, f),
        precip_mm_h: precip,
        snowfall_cm_h: snow,
        code: c.rows[k].code,
        beyond,
        horizon_s: last.time_s as f64,
    }
}

impl WeatherSeries {
    /// A scenario replayed from the chosen day: its rows are the local hours
    /// of `local_midnight_s` (Unix second of 00:00 local of the start day).
    pub fn scenario(id: ScenarioId, local_midnight_s: i64) -> Self {
        let s = series_of(id);
        let rows = s
            .rows
            .iter()
            .map(|r| HourRow {
                time_s: local_midnight_s + r.time_s,
                ..*r
            })
            .collect();
        Self {
            origin: SeriesOrigin::Scenario {
                id,
                version: SCENARIO_FILE_VERSION,
            },
            cells: vec![CellSeries::new(
                CellKey::of(s.lat, s.lon),
                s.lat,
                s.lon,
                s.elevation_m,
                rows,
            )],
            geo: None,
        }
    }

    /// « Du jour »: the cached readings, the start cell first. A reading
    /// cached before US-35 (no hourly rows) gives the current values then
    /// its summary forecast hours. `None` without any row.
    pub fn live(start: (CellKey, &Reading, f64), others: &[(CellKey, &Reading)]) -> Option<Self> {
        let (cell, reading, issued_ms) = start;
        let mut cells = vec![cell_series(cell, reading)?];
        for (c, r) in others {
            if *c != cell {
                if let Some(s) = cell_series(*c, r) {
                    cells.push(s);
                }
            }
        }
        Some(Self {
            origin: SeriesOrigin::Live { issued_ms },
            cells,
            geo: None,
        })
    }

    /// Single-cell series from rows (tests, injected forecasts).
    pub fn from_rows(origin: SeriesOrigin, elevation_m: f64, rows: Vec<HourRow>) -> Self {
        Self {
            origin,
            cells: vec![CellSeries::new(
                CellKey { lat_i: 0, lon_i: 0 },
                0.0,
                0.0,
                elevation_m,
                rows,
            )],
            geo: None,
        }
    }

    pub fn with_geo(mut self, geo: LocalGeo) -> Self {
        self.geo = Some(geo);
        self
    }

    /// First and last rows of the start cell, Unix s.
    pub fn span(&self) -> (f64, f64) {
        let c = &self.cells[0];
        (c.t0(), c.last_s())
    }

    /// The start cell's rows.
    pub fn rows(&self) -> &[HourRow] {
        &self.cells[0].rows
    }

    /// The cell containing `(x, y)` (or the start cell).
    pub fn cell_at(&self, xy: Option<(f64, f64)>) -> &CellSeries {
        if let (Some(g), Some((x, y))) = (self.geo, xy) {
            let (lat, lon) = g.lat_lon(x, y);
            let k = CellKey::of(lat, lon);
            if let Some(c) = self.cells.iter().find(|c| c.cell == k) {
                return c;
            }
        }
        &self.cells[0]
    }

    /// The weather at Unix second `t` at local `(x, y)` (bilinear between
    /// the cached neighbours), at the cells' elevation.
    pub fn sample(&self, ev: &Evolution, t: f64, xy: Option<(f64, f64)>) -> WxSample {
        let single = || sample_cell(ev, &self.cells[0], t);
        let (Some(g), Some((x, y))) = (self.geo, xy) else {
            return single();
        };
        if self.cells.len() < 2 {
            return single();
        }
        let (lat, lon) = g.lat_lon(x, y);
        // Grid of the centres: (i + 0,5) × CELL_DEG.
        let fy = lat / CELL_DEG - 0.5;
        let fx = lon / CELL_DEG - 0.5;
        let (i0, j0) = (fy.floor(), fx.floor());
        let (wy, wx) = (fy - i0, fx - j0);
        let corners = [
            (i0 as i32, j0 as i32, (1.0 - wy) * (1.0 - wx)),
            (i0 as i32 + 1, j0 as i32, wy * (1.0 - wx)),
            (i0 as i32, j0 as i32 + 1, (1.0 - wy) * wx),
            (i0 as i32 + 1, j0 as i32 + 1, wy * wx),
        ];
        let mut acc: Option<(WxSample, f64)> = None;
        let mut best = (0.0, 0u16);
        let (mut ve, mut vn) = (0.0, 0.0);
        for (li, lj, w) in corners {
            if w <= 0.0 {
                continue;
            }
            let Some(c) = self
                .cells
                .iter()
                .find(|c| c.cell.lat_i == li && c.cell.lon_i == lj)
            else {
                continue;
            };
            let s = sample_cell(ev, c, t);
            let rad = s.wind_dir_deg.to_radians();
            ve += w * rad.sin();
            vn += w * rad.cos();
            if w > best.0 {
                best = (w, s.code);
            }
            acc = Some(match acc {
                None => (scale(&s, w), w),
                Some((a, wa)) => (add(&a, &s, w), wa + w),
            });
        }
        let Some((a, wsum)) = acc.filter(|(_, w)| *w > 1e-12) else {
            return sample_cell(ev, self.cell_at(xy), t);
        };
        let k = 1.0 / wsum;
        WxSample {
            t_s: t,
            elevation_m: a.elevation_m * k,
            t_c: a.t_c * k,
            rh_pct: a.rh_pct * k,
            cloud_pct: a.cloud_pct * k,
            visibility_m: a.visibility_m * k,
            wind_kmh: a.wind_kmh * k,
            wind_dir_deg: ve.atan2(vn).to_degrees().rem_euclid(360.0),
            gust_kmh: a.gust_kmh * k,
            precip_mm_h: a.precip_mm_h * k,
            snowfall_cm_h: a.snowfall_cm_h * k,
            code: best.1,
            beyond: a.beyond,
            horizon_s: a.horizon_s,
        }
    }

    /// The first instant in `[t, t + lead_s]` whose hour carries a storm
    /// code of the live forecast (current cell); never for a scenario
    /// (D35-8). Returns `(start of that hour clamped to t, row time)`.
    pub fn storm_ahead(
        &self,
        ev: &Evolution,
        t: f64,
        lead_s: f64,
        xy: Option<(f64, f64)>,
    ) -> Option<(f64, i64)> {
        if !self.origin.live() {
            return None;
        }
        let c = self.cell_at(xy);
        c.rows
            .iter()
            .filter(|r| ev.orage.codes.contains(&r.code))
            .find(|r| {
                let end = r.time_s as f64;
                end > t && end - 3_600.0 <= t + lead_s
            })
            .map(|r| (((r.time_s as f64) - 3_600.0).max(t), r.time_s))
    }
}

fn scale(s: &WxSample, w: f64) -> WxSample {
    WxSample {
        elevation_m: s.elevation_m * w,
        t_c: s.t_c * w,
        rh_pct: s.rh_pct * w,
        cloud_pct: s.cloud_pct * w,
        visibility_m: s.visibility_m * w,
        wind_kmh: s.wind_kmh * w,
        gust_kmh: s.gust_kmh * w,
        precip_mm_h: s.precip_mm_h * w,
        snowfall_cm_h: s.snowfall_cm_h * w,
        ..*s
    }
}

fn add(a: &WxSample, s: &WxSample, w: f64) -> WxSample {
    WxSample {
        elevation_m: a.elevation_m + s.elevation_m * w,
        t_c: a.t_c + s.t_c * w,
        rh_pct: a.rh_pct + s.rh_pct * w,
        cloud_pct: a.cloud_pct + s.cloud_pct * w,
        visibility_m: a.visibility_m + s.visibility_m * w,
        wind_kmh: a.wind_kmh + s.wind_kmh * w,
        gust_kmh: a.gust_kmh + s.gust_kmh * w,
        precip_mm_h: a.precip_mm_h + s.precip_mm_h * w,
        snowfall_cm_h: a.snowfall_cm_h + s.snowfall_cm_h * w,
        beyond: a.beyond || s.beyond,
        horizon_s: a.horizon_s.min(s.horizon_s),
        ..*a
    }
}

/// The rows of a reading: its hourly series, or (cached before US-35) the
/// current values followed by the summary hours.
fn cell_series(cell: CellKey, r: &Reading) -> Option<CellSeries> {
    let (lat, lon) = cell.center();
    let rows = if r.hours.len() >= 2 {
        r.hours.clone()
    } else {
        let n = r.now;
        let mut rows = vec![HourRow {
            time_s: n.time_s - n.time_s.rem_euclid(3_600),
            t_c: n.t_c,
            rh_pct: n.rh_pct,
            precip_mm: n.precip_mm_h,
            rain_mm: n.rain_mm_h,
            snowfall_cm: n.snowfall_cm_h,
            cloud_pct: n.cloud_pct,
            wind_kmh: n.wind_kmh,
            wind_dir_deg: n.wind_dir_deg,
            gust_kmh: n.gust_kmh,
            code: n.code,
            visibility_m: None,
        }];
        for h in &r.forecast {
            let prev = *rows.last()?;
            if h.time_s != prev.time_s + 3_600 {
                continue;
            }
            rows.push(HourRow {
                time_s: h.time_s,
                t_c: h.t_c,
                rh_pct: prev.rh_pct,
                precip_mm: h.precip_mm,
                rain_mm: if h.snowfall_cm > 0.0 {
                    0.0
                } else {
                    h.precip_mm
                },
                snowfall_cm: h.snowfall_cm,
                cloud_pct: h.cloud_pct,
                wind_kmh: h.wind_kmh,
                wind_dir_deg: h.wind_dir_deg,
                gust_kmh: h.wind_kmh.max(prev.gust_kmh.min(h.wind_kmh * 2.0)),
                code: h.code,
                visibility_m: None,
            });
        }
        rows
    };
    (!rows.is_empty()).then(|| CellSeries::new(cell, lat, lon, r.now.elevation_m, rows))
}

// ---------------------------------------------------------------------------
// Ground: soil humidity H and fresh snow

/// Minutes of the fresh-snow window kept (6 h, one bucket per minute).
const SNOW_BUCKETS: usize = 360;

/// The ground at the runner: H and the snow-phase water of the last hours.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundState {
    /// Soil humidity, 0 … 1.
    pub h: f64,
    /// Snow-phase water per simulated minute, ring.
    buckets: Vec<f64>,
    /// Absolute minute (Unix s / 60) of the newest bucket.
    minute: Option<i64>,
    /// Sum of the ring, mm (the last 6 h).
    pub snow_mm: f64,
}

impl Default for GroundState {
    fn default() -> Self {
        Self {
            h: 0.0,
            buckets: vec![0.0; SNOW_BUCKETS],
            minute: None,
            snow_mm: 0.0,
        }
    }
}

impl GroundState {
    /// « Sol mouillé »: H ≥ 0,5.
    pub fn wet(&self, ev: &Evolution) -> bool {
        self.h >= ev.sol.mouille_des
    }

    /// At least 1 mm of snow-phase water over the last 6 simulated hours.
    pub fn fresh_snow(&self, ev: &Evolution) -> bool {
        self.snow_mm >= ev.neige_fraiche.min_mm
    }

    /// Drying time constant at `t_c`, s (`None`: no drying, the water
    /// freezes).
    pub fn drying_tau_s(ev: &Evolution, t_c: f64) -> Option<f64> {
        let s = &ev.sol;
        if t_c <= s.sans_sechage_max_c {
            None
        } else if t_c > s.chaud_au_dessus_c {
            Some(s.sechage_chaud_h * 3_600.0)
        } else {
            Some(s.sechage_frais_h * 3_600.0)
        }
    }

    /// One interval of `dt` seconds starting at Unix second `t`, at the
    /// runner's temperature `t_c` under `precip_mm_h` (water): liquid water
    /// (rain, or snow melting above 0 °C) wets the ground, capped at 1, then
    /// the ground dries exponentially; the snow-phase share joins the 6 h
    /// window.
    pub fn advance(&mut self, ev: &Evolution, t: f64, dt: f64, t_c: f64, precip_mm_h: f64) {
        let water = precip_mm_h.max(0.0) * dt / 3_600.0;
        let fs = snow_fraction(ev, t_c);
        if t_c > ev.phase.neige_max_c {
            self.h = (self.h + water / ev.sol.mm_saturation).min(1.0);
        }
        if let Some(tau) = Self::drying_tau_s(ev, t_c) {
            self.h *= (-dt / tau).exp();
        }
        // The fresh-snow window, minute by minute.
        let window = (ev.neige_fraiche.fenetre_h * 60.0)
            .round()
            .clamp(1.0, SNOW_BUCKETS as f64) as i64;
        let m = (t / 60.0).floor() as i64;
        match self.minute {
            Some(old) if m > old => {
                for k in (old + 1)..=m.min(old + window) {
                    self.buckets[k.rem_euclid(window) as usize] = 0.0;
                }
                self.minute = Some(m);
            }
            None => self.minute = Some(m),
            _ => {}
        }
        self.buckets[m.rem_euclid(window) as usize] += water * fs;
        self.snow_mm = self.buckets[..window as usize].iter().sum();
    }

    /// The state at `start` (Unix s) at local `(x, y)`, altitude `z`: the
    /// series' past (12 h at most, from its first hour) played by minutes.
    pub fn spin_up(
        p: &MeteoParams,
        ws: &WeatherSeries,
        start: f64,
        xy: Option<(f64, f64)>,
        z: f64,
    ) -> Self {
        let ev = &p.evolution;
        let mut g = Self::default();
        let first = ws.span().0 - 3_600.0;
        let from = (start - f64::from(ev.passe_h) * 3_600.0).max(first);
        let n = ((start - from) / 60.0).floor().max(0.0) as i64;
        let t0 = start - n as f64 * 60.0;
        for k in 0..n {
            let t = t0 + k as f64 * 60.0;
            let s = ws.sample(ev, t + 30.0, xy);
            g.advance(ev, t, 60.0, s.t_at(p, z), s.precip_mm_h);
        }
        g
    }
}

// ---------------------------------------------------------------------------
// Trend (the pill, 60 min ahead)

/// Arrow of a trend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
}

impl Arrow {
    pub fn glyph(self) -> &'static str {
        match self {
            Arrow::Up => "↗",
            Arrow::Down => "↘",
        }
    }
}

/// A precipitation that starts or stops within the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrecipChange {
    Rain { in_min: u32 },
    Snow { in_min: u32 },
    Stops { in_min: u32 },
}

/// What the pill shows next to the values (page: shown only when, within
/// the coming simulated hour, T crosses 0 °C, the mean wind gains 15 km/h
/// or more, or a precipitation starts or stops).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trend {
    pub temp: Option<Arrow>,
    pub wind_up: bool,
    pub precip: Option<PrecipChange>,
}

/// The trend at `t` for altitude `z` (minute by minute over the window).
pub fn trend(p: &MeteoParams, ws: &WeatherSeries, t: f64, xy: Option<(f64, f64)>, z: f64) -> Trend {
    let ev = &p.evolution;
    let tr = &ev.tendance;
    let now = ws.sample(ev, t, xy);
    let t_now = now.t_at(p, z);
    let wet = |s: &WxSample| s.precip_mm_h >= ev.precipitation_min_mm_h;
    let raining = wet(&now);
    let mut out = Trend::default();
    let side = |x: f64| x <= tr.seuil_t_c;
    for m in 1..=tr.fenetre_min {
        let s = ws.sample(ev, t + f64::from(m) * 60.0, xy);
        let tz = s.t_at(p, z);
        if out.temp.is_none() && side(tz) != side(t_now) {
            out.temp = Some(if tz < t_now { Arrow::Down } else { Arrow::Up });
        }
        if s.wind_kmh - now.wind_kmh >= tr.vent_hausse_kmh {
            out.wind_up = true;
        }
        if out.precip.is_none() && wet(&s) != raining {
            out.precip = Some(if raining {
                PrecipChange::Stops { in_min: m }
            } else if snow_fraction(ev, tz) >= 0.5 {
                PrecipChange::Snow { in_min: m }
            } else {
                PrecipChange::Rain { in_min: m }
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> &'static MeteoParams {
        MeteoParams::v1()
    }

    fn ev() -> &'static Evolution {
        &p().evolution
    }

    /// A row at hour `h` (Unix s = h × 3 600) with `t_c`, other values
    /// neutral.
    pub fn hr(h: i64, t_c: f64) -> HourRow {
        HourRow {
            time_s: h * 3_600,
            t_c,
            rh_pct: 50.0,
            precip_mm: 0.0,
            rain_mm: 0.0,
            snowfall_cm: 0.0,
            cloud_pct: 0.0,
            wind_kmh: 10.0,
            wind_dir_deg: 0.0,
            gust_kmh: 20.0,
            code: 0,
            visibility_m: None,
        }
    }

    fn series(rows: Vec<HourRow>) -> WeatherSeries {
        WeatherSeries::from_rows(SeriesOrigin::Live { issued_ms: 0.0 }, 2_000.0, rows)
    }

    /// AC2: 0 → 6 °C between 9 h and 10 h reads 3,0 °C at 9 h 30 min 00 s,
    /// and nothing steps at the full hour (T, wind, cloud, precipitation
    /// rate).
    #[test]
    fn ac2_linear_at_half_past_and_no_step_at_the_hour() {
        let mut rows: Vec<HourRow> = (8..=11).map(|h| hr(h, 0.0)).collect();
        rows[1].t_c = 0.0; // 9 h
        rows[2].t_c = 6.0; // 10 h
        rows[3].t_c = 6.0;
        rows[1].wind_kmh = 10.0;
        rows[2].wind_kmh = 30.0;
        rows[1].cloud_pct = 20.0;
        rows[2].cloud_pct = 80.0;
        rows[2].precip_mm = 2.0;
        rows[3].precip_mm = 4.0;
        let ws = series(rows);
        let s = ws.sample(ev(), 9.5 * 3_600.0, None);
        assert_eq!(s.t_c, 3.0);
        assert_eq!(s.wind_kmh, 20.0);
        assert_eq!(s.cloud_pct, 50.0);
        // Continuity at 10 h: one second either side.
        let t = 10.0 * 3_600.0;
        let (a, b) = (
            ws.sample(ev(), t - 1.0, None),
            ws.sample(ev(), t + 1.0, None),
        );
        for (x, y, tol) in [
            (a.t_c, b.t_c, 0.01),
            (a.wind_kmh, b.wind_kmh, 0.02),
            (a.cloud_pct, b.cloud_pct, 0.05),
            (a.precip_mm_h, b.precip_mm_h, 0.002),
        ] {
            assert!((x - y).abs() < tol, "{x} {y}");
        }
        // A steady 2 mm/h reads 2 mm/h at any instant.
        let steady = series(
            (8..=12)
                .map(|h| HourRow {
                    precip_mm: 2.0,
                    ..hr(h, 1.0)
                })
                .collect(),
        );
        for t in [8.2, 9.0, 9.5, 10.0, 11.9] {
            let r = steady.sample(ev(), t * 3_600.0, None).precip_mm_h;
            assert!((r - 2.0).abs() < 1e-9, "{t} {r}");
        }
    }

    /// AC3: 350° at 9 h and 10° at 10 h give 0° at 9 h 30.
    #[test]
    fn ac3_wind_direction_by_the_shortest_arc() {
        let mut rows = vec![hr(9, 0.0), hr(10, 0.0)];
        rows[0].wind_dir_deg = 350.0;
        rows[1].wind_dir_deg = 10.0;
        let s = series(rows).sample(ev(), 9.5 * 3_600.0, None);
        assert!(
            s.wind_dir_deg.abs() < 1e-9 || (s.wind_dir_deg - 360.0).abs() < 1e-9,
            "{}",
            s.wind_dir_deg
        );
        assert_eq!(lerp_dir(10.0, 350.0, 0.25), 5.0);
        assert_eq!(lerp_dir(90.0, 260.0, 0.5), 175.0);
    }

    /// Integral of the rate over `[a, b]` by 1 s steps, mm.
    fn integral(ws: &WeatherSeries, a: f64, b: f64) -> f64 {
        let mut t = a;
        let mut sum = 0.0;
        while t < b {
            sum += ws.sample(ev(), t + 0.5, None).precip_mm_h / 3_600.0;
            t += 1.0;
        }
        sum
    }

    /// The hourly sums are kept within 5 % (every wet hour; the real
    /// series too), with no step at the full hour.
    #[test]
    fn precipitation_hourly_sums_within_5_percent() {
        let mm = [0.0, 0.0, 2.0, 2.2, 4.4, 3.0, 2.1, 2.0, 0.0, 0.0];
        let rows: Vec<HourRow> = mm
            .iter()
            .enumerate()
            .map(|(i, &m)| HourRow {
                precip_mm: m,
                ..hr(i as i64, 5.0)
            })
            .collect();
        let ws = series(rows);
        for (h, want) in mm.iter().enumerate().take(8).skip(2) {
            let got = integral(&ws, (h - 1) as f64 * 3_600.0, h as f64 * 3_600.0);
            assert!((got / want - 1.0).abs() < 0.05, "{h}: {got}");
        }
        // The real series: « Pluie puis regel » and « Averse orageuse ».
        for id in [
            ScenarioId::PluieRegel,
            ScenarioId::AverseOrageuse,
            ScenarioId::CreteVentNeige,
        ] {
            let ws = WeatherSeries::scenario(id, 0);
            let rows = ws.rows().to_vec();
            for (h, row) in rows.iter().enumerate().skip(1) {
                if row.precip_mm >= 0.3 {
                    let got = integral(&ws, (h - 1) as f64 * 3_600.0, h as f64 * 3_600.0);
                    assert!(
                        (got / row.precip_mm - 1.0).abs() < 0.05,
                        "{id:?} {h}: {got}"
                    );
                }
            }
            // No step at any full hour (the horizon aside: the last hour's
            // own sum persists beyond it).
            for h in 1..rows.len() - 1 {
                let t = h as f64 * 3_600.0;
                let a = ws.sample(ev(), t - 0.5, None).precip_mm_h;
                let b = ws.sample(ev(), t + 0.5, None).precip_mm_h;
                assert!((a - b).abs() < 0.01, "{id:?} {h}");
            }
        }
        // An isolated downpour keeps its hour exactly.
        let mut rows: Vec<HourRow> = (0..6).map(|h| hr(h, 5.0)).collect();
        rows[3].precip_mm = 4.7;
        let ws = series(rows);
        let got = integral(&ws, 2.0 * 3_600.0, 3.0 * 3_600.0);
        assert!((got - 4.7).abs() < 0.01, "{got}");
    }

    /// AC4: past the last row its values persist, flagged.
    #[test]
    fn beyond_the_horizon_the_last_hour_persists() {
        let mut rows = vec![hr(20, 4.0), hr(21, 2.0)];
        rows[1].precip_mm = 1.5;
        rows[1].wind_dir_deg = 300.0;
        let ws = series(rows);
        let at = ws.sample(ev(), 21.0 * 3_600.0, None);
        assert!(!at.beyond);
        for t in [21.0 * 3_600.0 + 1.0, 23.0 * 3_600.0, 40.0 * 3_600.0] {
            let s = ws.sample(ev(), t, None);
            assert!(s.beyond);
            assert_eq!((s.t_c, s.wind_dir_deg, s.precip_mm_h), (2.0, 300.0, 1.5));
            assert_eq!(s.snowfall_cm_h, 0.0);
            assert_eq!(s.horizon_s, 21.0 * 3_600.0);
        }
    }

    #[test]
    fn phase_snow_at_0_rain_at_2_mixed_between() {
        assert_eq!(snow_fraction(ev(), -3.0), 1.0);
        assert_eq!(snow_fraction(ev(), 0.0), 1.0);
        assert_eq!(snow_fraction(ev(), 1.0), 0.5);
        assert_eq!(snow_fraction(ev(), 1.5), 0.25);
        assert_eq!(snow_fraction(ev(), 2.0), 0.0);
        assert_eq!(snow_fraction(ev(), 12.0), 0.0);
    }

    #[test]
    fn soil_humidity_wets_by_the_mm_and_dries_3h_8h_never_below_0() {
        let e = ev();
        let mut g = GroundState::default();
        // 0,3 mm of rain in one go: H = 0,3.
        g.advance(e, 0.0, 1.0, 10.0, 0.3 * 3_600.0);
        assert!((g.h - 0.3 * (-1.0f64 / 10_800.0).exp()).abs() < 1e-12);
        // Capped at 1.
        g.advance(e, 1.0, 1.0, 10.0, 5.0 * 3_600.0);
        assert!(g.h <= 1.0 && g.h > 0.999);
        // One hour of drying at 10 °C (τ 3 h), 3 °C (τ 8 h), −1 °C (none).
        for (t, tau) in [(10.0, Some(3.0)), (3.0, Some(8.0)), (-1.0, None)] {
            let mut g = GroundState {
                h: 1.0,
                ..GroundState::default()
            };
            for k in 0..3_600 {
                g.advance(e, f64::from(k), 1.0, t, 0.0);
            }
            let want = tau.map_or(1.0, |h: f64| (-1.0 / h).exp());
            assert!((g.h - want).abs() < 1e-9, "{t}: {} {want}", g.h);
        }
        // Wet from 0,5.
        assert!(GroundState {
            h: 0.5,
            ..GroundState::default()
        }
        .wet(e));
        assert!(!GroundState {
            h: 0.49,
            ..GroundState::default()
        }
        .wet(e));
        // Snow at −2 °C does not wet the ground; sleet at 1 °C does.
        let mut g = GroundState::default();
        g.advance(e, 0.0, 60.0, -2.0, 6.0);
        assert_eq!(g.h, 0.0);
        g.advance(e, 60.0, 60.0, 1.0, 6.0);
        assert!(g.h > 0.09);
    }

    #[test]
    fn fresh_snow_is_1mm_of_snow_phase_water_over_the_last_6_hours() {
        let e = ev();
        let mut g = GroundState::default();
        // 0,9 mm of snow in the first hour: not yet.
        for k in 0..3_600 {
            g.advance(e, f64::from(k), 1.0, -3.0, 0.9);
        }
        assert!((g.snow_mm - 0.9).abs() < 1e-9 && !g.fresh_snow(e));
        // 0,2 mm more at 1 °C (half snow): 1,0 mm.
        for k in 3_600..7_200 {
            g.advance(e, f64::from(k), 1.0, 1.0, 0.2);
        }
        assert!(
            (g.snow_mm - 1.0).abs() < 1e-9 && g.fresh_snow(e),
            "{}",
            g.snow_mm
        );
        // Dry at 4 °C: 6 h after the first minutes they leave the window.
        for k in 7_200..(6 * 3_600 + 60) {
            g.advance(e, f64::from(k), 1.0, 4.0, 0.0);
        }
        assert!(
            (g.snow_mm - 0.985).abs() < 1e-9 && !g.fresh_snow(e),
            "{}",
            g.snow_mm
        );
        for k in (6 * 3_600 + 60)..(7 * 3_600) {
            g.advance(e, f64::from(k), 1.0, 4.0, 0.0);
        }
        assert!((g.snow_mm - 0.1).abs() < 1e-9, "{}", g.snow_mm);
        for k in (6 * 3_600 + 60)..(8 * 3_600) {
            g.advance(e, f64::from(k), 1.0, 4.0, 0.0);
        }
        assert_eq!(g.snow_mm, 0.0);
    }

    /// The 12 past hours set H at the start: « Pluie puis regel » at 10 h
    /// starts on a soaked ground.
    #[test]
    fn spin_up_from_the_past_hours() {
        let ws = WeatherSeries::scenario(ScenarioId::PluieRegel, 0);
        let g = GroundState::spin_up(p(), &ws, 10.0 * 3_600.0, None, 2_400.0);
        assert!(g.h > 0.9, "{}", g.h);
        let dry = WeatherSeries::scenario(ScenarioId::BeauFroid, 0);
        let g = GroundState::spin_up(p(), &dry, 10.0 * 3_600.0, None, 2_400.0);
        assert_eq!((g.h, g.snow_mm), (0.0, 0.0));
        // Crête: no snow before 14 h, fresh snow at 17 h at the cell.
        let crete = WeatherSeries::scenario(ScenarioId::CreteVentNeige, 0);
        assert!(!GroundState::spin_up(p(), &crete, 13.0 * 3_600.0, None, 2_342.0).fresh_snow(ev()));
        assert!(GroundState::spin_up(p(), &crete, 17.0 * 3_600.0, None, 2_342.0).fresh_snow(ev()));
    }

    #[test]
    fn storm_only_for_live_codes_95_96_99_within_30_min() {
        let mut rows: Vec<HourRow> = (8..=16).map(|h| hr(h, 15.0)).collect();
        rows[5].code = 95; // the hour 12 h – 13 h
        let ws = series(rows.clone());
        let e = ev();
        let lead = 1_800.0;
        assert_eq!(ws.storm_ahead(e, 11.0 * 3_600.0, lead, None), None);
        let t = 11.5 * 3_600.0;
        assert_eq!(
            ws.storm_ahead(e, t, lead, None),
            Some((12.0 * 3_600.0, 13 * 3_600))
        );
        assert!(ws.storm_ahead(e, t - 1.0, lead, None).is_none());
        // During the storm hour, and not after.
        assert!(ws.storm_ahead(e, 12.5 * 3_600.0, lead, None).is_some());
        assert!(ws.storm_ahead(e, 13.0 * 3_600.0, lead, None).is_none());
        for code in [96, 99] {
            let mut r = rows.clone();
            r[5].code = code;
            assert!(series(r).storm_ahead(e, t, lead, None).is_some());
        }
        let mut r = rows.clone();
        r[5].code = 63;
        assert!(series(r).storm_ahead(e, t, lead, None).is_none());
        // Never for a scenario, whatever its codes.
        let sc = WeatherSeries::from_rows(
            SeriesOrigin::Scenario {
                id: ScenarioId::AverseOrageuse,
                version: 2,
            },
            2_342.0,
            rows,
        );
        assert!(sc.storm_ahead(e, t, lead, None).is_none());
    }

    #[test]
    fn trend_thresholds() {
        let mut rows: Vec<HourRow> = (8..=12).map(|h| hr(h, 3.0)).collect();
        // T crosses 0 °C between 9 h and 10 h; the wind gains 20 km/h.
        rows[2].t_c = -1.0;
        rows[2].wind_kmh = 30.0;
        // Snow from 10 h – 11 h.
        rows[3].precip_mm = 1.0;
        rows[2].cloud_pct = 100.0;
        let ws = series(rows);
        let tr = trend(p(), &ws, 9.0 * 3_600.0, None, 2_000.0);
        assert_eq!(tr.temp, Some(Arrow::Down));
        assert!(tr.wind_up);
        // The rate reaches 0,1 mm/h shortly after 9 h 30 (ramp between the
        // middles 9 h 30 → 10 h 30), as snow at 2 000 m.
        match tr.precip {
            Some(PrecipChange::Snow { in_min }) => assert!((30..=40).contains(&in_min), "{in_min}"),
            other => panic!("{other:?}"),
        }
        // Nothing to show when stable.
        let calm = series((8..=12).map(|h| hr(h, 3.0)).collect());
        assert_eq!(
            trend(p(), &calm, 9.0 * 3_600.0, None, 2_000.0),
            Trend::default()
        );
        // A wind gain of 14 km/h: no arrow.
        let mut rows: Vec<HourRow> = (8..=12).map(|h| hr(h, 3.0)).collect();
        rows[2].wind_kmh = 24.0;
        assert!(!trend(p(), &series(rows), 9.0 * 3_600.0, None, 2_000.0).wind_up);
    }

    #[test]
    fn fallback_visibility_hypothesis() {
        let e = ev();
        assert_eq!(fallback_visibility(e, 50.0, 20.0, 0.0, false), 30_000.0);
        assert_eq!(fallback_visibility(e, 99.0, 100.0, 0.0, false), 300.0);
        let rain = fallback_visibility(e, 80.0, 100.0, 4.0, false);
        assert!(rain > 3_000.0 && rain < 4_000.0, "{rain}");
        let snow = fallback_visibility(e, 80.0, 100.0, 4.0, true);
        assert!((100.0..600.0).contains(&snow), "{snow}");
    }

    /// Two cells side by side: halfway between their centres the values
    /// are the mean; at a centre, that cell's.
    #[test]
    fn bilinear_between_cached_cells() {
        let a = CellKey::of(42.65, 0.65);
        let b = CellKey::of(42.65, 0.75);
        let mk = |cell: CellKey, t: f64, elev: f64| {
            let (lat, lon) = cell.center();
            CellSeries::new(cell, lat, lon, elev, vec![hr(0, t), hr(1, t)])
        };
        let geo = LocalGeo {
            x0: 0.0,
            y0: 0.0,
            lat0: 42.65,
            lon0: 0.65,
            dlat_dx: 0.0,
            dlat_dy: 1e-5,
            dlon_dx: 1e-5,
            dlon_dy: 0.0,
        };
        let ws = WeatherSeries {
            origin: SeriesOrigin::Live { issued_ms: 0.0 },
            cells: vec![mk(a, 0.0, 2_000.0), mk(b, 4.0, 3_000.0)],
            geo: Some(geo),
        };
        let at_a = ws.sample(ev(), 1_800.0, Some((0.0, 0.0)));
        assert!((at_a.t_c - 0.0).abs() < 1e-9 && (at_a.elevation_m - 2_000.0).abs() < 1e-6);
        let mid = ws.sample(ev(), 1_800.0, Some((5_000.0, 0.0)));
        assert!((mid.t_c - 2.0).abs() < 1e-9, "{}", mid.t_c);
        assert!((mid.elevation_m - 2_500.0).abs() < 1e-6);
        // Continuous as the runner walks across.
        let mut prev = ws.sample(ev(), 1_800.0, Some((0.0, 0.0))).t_c;
        for k in 1..=100 {
            let t = ws
                .sample(ev(), 1_800.0, Some((f64::from(k) * 100.0, 0.0)))
                .t_c;
            assert!((t - prev).abs() < 0.05);
            prev = t;
        }
        // No geo: the start cell.
        let mut single = ws.clone();
        single.geo = None;
        assert_eq!(single.sample(ev(), 1_800.0, Some((5_000.0, 0.0))).t_c, 0.0);
    }

    /// Per-step cost (D35 budget: < 0,002 ms): measured over 100 000 samples
    /// on the two-cell bilinear case and the ground update.
    #[test]
    fn per_step_cost_is_measured() {
        let ws = WeatherSeries::scenario(ScenarioId::AverseOrageuse, 0);
        let mut g = GroundState::default();
        let n = 100_000;
        let t0 = std::time::Instant::now();
        let mut acc = 0.0;
        for k in 0..n {
            let t = 10.0 * 3_600.0 + f64::from(k);
            let s = ws.sample(ev(), t, None);
            g.advance(ev(), t, 1.0, s.t_at(p(), 2_500.0), s.precip_mm_h);
            acc += s.t_c;
        }
        let per_ms = t0.elapsed().as_secs_f64() * 1_000.0 / f64::from(n);
        assert!(acc.is_finite());
        println!("US-35 interpolation + ground per step: {per_ms:.6} ms");
        // Generous bound for debug builds on shared CI machines.
        assert!(per_ms < 0.05, "{per_ms}");
    }

    /// The determinism input: the issue instant of the forecast, or the
    /// scenario id and its file version; a live series from the cache.
    #[test]
    fn determinism_keys_and_live_series_from_the_cache() {
        assert_eq!(
            SeriesOrigin::Live {
                issued_ms: 1_797_000_000_123.0
            }
            .key(),
            "live:1797000000123"
        );
        assert_eq!(
            SeriesOrigin::Scenario {
                id: ScenarioId::PluieRegel,
                version: SCENARIO_FILE_VERSION
            }
            .key(),
            "scenario:pluie-regel:v2"
        );
        let r = super::super::openmeteo::parse(super::super::openmeteo::tests::SAMPLE, 3).unwrap();
        let cell = CellKey::of(42.66, 0.64);
        let other = CellKey::of(42.66, 0.74);
        let ws = WeatherSeries::live((cell, &r, 5.0), &[(cell, &r), (other, &r)]).unwrap();
        assert_eq!(ws.cells.len(), 2);
        assert_eq!(ws.cells[0].cell, cell);
        assert_eq!(ws.rows().len(), 7);
        assert_eq!(ws.cells[0].elevation_m, 2_453.0);
        assert!(ws.origin.live());
        // A reading cached before US-35: the current values then the
        // summary hours.
        let mut old = r.clone();
        old.hours.clear();
        let ws = WeatherSeries::live((cell, &old, 5.0), &[]).unwrap();
        assert!(ws.rows().len() >= 2);
        assert!(ws
            .rows()
            .windows(2)
            .all(|w| w[1].time_s == w[0].time_s + 3_600));
    }
}
