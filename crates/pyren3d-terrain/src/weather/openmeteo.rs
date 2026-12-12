//! Open-Meteo forecast API (data CC BY 4.0, free non-commercial tier,
//! choice 6.9 A): the request URL of a cell and the parsing of its answer,
//! tolerant to missing fields and to `null`s in the hourly arrays.
//!
//! One request per cell (see [`super::cache::CellKey`]): the current values
//! (15 min model step), the last hours (wet ground, fresh snow) and the next
//! hours (forecast for US-28's Sac banner). US-35: 12 past hours and 48
//! hours of forecast, every hourly row kept in [`Reading::hours`] (the
//! series a run freezes at its start, `super::series`). No `elevation` parameter:
//! Open-Meteo downscales to its own 90 m DEM at the cell centre and returns
//! that `elevation`; the altitude correction to the runner (6,5 °C/km) is
//! ours, the same for live data and scenarios, and one cached answer serves
//! every altitude of the cell.

use serde::{Deserialize, Serialize};

/// Base URL. An Edge Function proxy (the page's design) would replace this
/// constant and nothing else: same query, same JSON. US-35 still ships
/// without it (direct client call, no key, same 1 h cache per cell).
pub const FORECAST_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

const CURRENT: &str = "temperature_2m,relative_humidity_2m,precipitation,rain,snowfall,\
weather_code,cloud_cover,wind_speed_10m,wind_direction_10m,wind_gusts_10m";
const HOURLY: &str = "temperature_2m,relative_humidity_2m,precipitation,rain,snowfall,\
weather_code,cloud_cover,wind_speed_10m,wind_direction_10m,wind_gusts_10m,visibility,\
freezing_level_height";
/// Past hours asked (US-35: they initialise the soil humidity and the fresh
/// snow at the start; `meteo.v1.json` `evolution.passe_h`).
pub const PAST_HOURS: u32 = 12;
/// Next hours asked (US-35: a start within 24 h and a run of 24 h at most
/// stay inside; `evolution.prevision_h`).
pub const FORECAST_HOURS: u32 = 48;
/// Hours of [`Reading::forecast`], the US-28 banner's summary (unchanged).
pub const SUMMARY_HOURS: u32 = 12;

/// The request for the cell centred on `lat`, `lon` (two decimals).
pub fn forecast_url(endpoint: &str, lat: f64, lon: f64) -> String {
    format!(
        "{endpoint}?latitude={lat:.2}&longitude={lon:.2}&current={CURRENT}&hourly={HOURLY}\
&past_hours={PAST_HOURS}&forecast_hours={FORECAST_HOURS}&timezone=GMT\
&wind_speed_unit=kmh&timeformat=unixtime"
    )
}

/// The values of one instant at the cell elevation, everything the model
/// and the scene need. `Copy`: read every frame without allocation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellValues {
    /// Unix seconds of the observation.
    pub time_s: i64,
    /// Elevation the values hold at (Open-Meteo's downscaling), m.
    pub elevation_m: f64,
    pub t_c: f64,
    pub rh_pct: f64,
    /// Precipitation of the hour in progress (water equivalent), mm/h.
    pub precip_mm_h: f64,
    pub rain_mm_h: f64,
    pub snowfall_cm_h: f64,
    /// WMO code.
    pub code: u16,
    pub cloud_pct: f64,
    /// Wind at 10 m, km/h, and where it comes from, degrees.
    pub wind_kmh: f64,
    pub wind_dir_deg: f64,
    pub gust_kmh: f64,
    /// Open-Meteo's 0 °C level, m (information only: the model uses the
    /// isotherm of its own gradient, consistent with the shown T).
    pub freezing_level_m: Option<f64>,
    /// Precipitation over the recent window (current hour included), mm.
    pub recent_precip_mm: f64,
    /// Snowfall over the same window, cm.
    pub recent_snow_cm: f64,
}

/// One hour of forecast (US-28: « Prévision 9 h – 15 h » in the Sac).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HourForecast {
    /// End of the hour (Open-Meteo sums precipitation over the preceding
    /// hour), unix seconds.
    pub time_s: i64,
    pub t_c: f64,
    pub precip_mm: f64,
    pub snowfall_cm: f64,
    pub code: u16,
    pub cloud_pct: f64,
    pub wind_kmh: f64,
    pub wind_dir_deg: f64,
}

/// US-35: one hourly row of the series, as Open-Meteo gives it: instant
/// values at `time_s`; precipitation, rain and snowfall summed over the
/// hour ending at `time_s`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HourRow {
    pub time_s: i64,
    pub t_c: f64,
    pub rh_pct: f64,
    pub precip_mm: f64,
    pub rain_mm: f64,
    pub snowfall_cm: f64,
    pub cloud_pct: f64,
    pub wind_kmh: f64,
    pub wind_dir_deg: f64,
    pub gust_kmh: f64,
    pub code: u16,
    /// `None` when the source has none (the reanalysis, some models).
    #[serde(default)]
    pub visibility_m: Option<f64>,
}

/// A parsed answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub now: CellValues,
    pub forecast: Vec<HourForecast>,
    /// US-35: every hourly row (past and forecast), hourly and in order; an
    /// answer cached before US-35 reads empty.
    #[serde(default)]
    pub hours: Vec<HourRow>,
}

#[derive(Deserialize)]
struct Raw {
    error: Option<bool>,
    reason: Option<String>,
    elevation: Option<f64>,
    current: Option<RawCurrent>,
    hourly: Option<RawHourly>,
}

#[derive(Deserialize)]
struct RawCurrent {
    time: Option<i64>,
    interval: Option<f64>,
    temperature_2m: Option<f64>,
    relative_humidity_2m: Option<f64>,
    precipitation: Option<f64>,
    rain: Option<f64>,
    snowfall: Option<f64>,
    weather_code: Option<f64>,
    cloud_cover: Option<f64>,
    wind_speed_10m: Option<f64>,
    wind_direction_10m: Option<f64>,
    wind_gusts_10m: Option<f64>,
}

type Column = Option<Vec<Option<f64>>>;

#[derive(Deserialize)]
struct RawHourly {
    time: Option<Vec<i64>>,
    temperature_2m: Column,
    relative_humidity_2m: Column,
    precipitation: Column,
    rain: Column,
    snowfall: Column,
    weather_code: Column,
    cloud_cover: Column,
    wind_speed_10m: Column,
    wind_direction_10m: Column,
    wind_gusts_10m: Column,
    visibility: Column,
    freezing_level_height: Column,
}

fn at(col: &Column, i: usize) -> Option<f64> {
    col.as_ref()?
        .get(i)
        .copied()
        .flatten()
        .filter(|v| v.is_finite())
}

fn code_of(v: Option<f64>) -> u16 {
    v.filter(|c| (0.0..=99.0).contains(c))
        .map_or(0, |c| c as u16)
}

/// Parses an answer. `recent_hours` (the current hour included) sets the
/// wet-ground window. Required: `elevation` and the current temperature;
/// missing values otherwise fall back to neutral ones (no precipitation,
/// no cloud, no wind, 50 % humidity). An error body (`{"error": true,
/// "reason": …}`) or a broken document is an `Err`.
pub fn parse(text: &str, recent_hours: u32) -> Result<Reading, String> {
    let raw: Raw = serde_json::from_str(text).map_err(|e| format!("réponse illisible ({e})"))?;
    if raw.error == Some(true) {
        return Err(raw.reason.unwrap_or_else(|| "erreur Open-Meteo".into()));
    }
    let elevation_m = raw
        .elevation
        .filter(|e| e.is_finite())
        .ok_or("altitude de la cellule absente")?;
    let c = raw.current.ok_or("valeurs actuelles absentes")?;
    let t_c = c
        .temperature_2m
        .filter(|t| t.is_finite())
        .ok_or("température absente")?;
    let time_s = c.time.unwrap_or(0);
    let interval = c.interval.filter(|i| *i > 0.0).unwrap_or(900.0);
    let rate = 3_600.0 / interval;
    let mut now = CellValues {
        time_s,
        elevation_m,
        t_c,
        rh_pct: c.relative_humidity_2m.unwrap_or(50.0).clamp(0.0, 100.0),
        precip_mm_h: c.precipitation.unwrap_or(0.0).max(0.0) * rate,
        rain_mm_h: c.rain.unwrap_or(0.0).max(0.0) * rate,
        snowfall_cm_h: c.snowfall.unwrap_or(0.0).max(0.0) * rate,
        code: code_of(c.weather_code),
        cloud_pct: c.cloud_cover.unwrap_or(0.0).clamp(0.0, 100.0),
        wind_kmh: c.wind_speed_10m.unwrap_or(0.0).max(0.0),
        wind_dir_deg: c.wind_direction_10m.unwrap_or(0.0).rem_euclid(360.0),
        gust_kmh: c
            .wind_gusts_10m
            .or(c.wind_speed_10m)
            .unwrap_or(0.0)
            .max(0.0),
        freezing_level_m: None,
        recent_precip_mm: 0.0,
        recent_snow_cm: 0.0,
    };
    let mut forecast = Vec::new();
    let mut hours: Vec<HourRow> = Vec::new();
    let mut recent_precip = None::<f64>;
    let mut recent_snow = 0.0;
    if let Some(h) = raw.hourly {
        let times = h.time.unwrap_or_default();
        // The hour in progress: the first slot ending at or after now.
        let current_slot = times.iter().position(|&t| t >= time_s);
        if let Some(i) = current_slot {
            if let Some(p) = at(&h.precipitation, i) {
                now.precip_mm_h = p.max(0.0);
            }
            if let Some(r) = at(&h.rain, i) {
                now.rain_mm_h = r.max(0.0);
            }
            if let Some(s) = at(&h.snowfall, i) {
                now.snowfall_cm_h = s.max(0.0);
            }
            now.freezing_level_m = at(&h.freezing_level_height, i);
        }
        let from = time_s - i64::from(recent_hours.max(1) - 1) * 3_600;
        for (i, &t) in times.iter().enumerate() {
            if t > from && t <= time_s + 3_600 {
                *recent_precip.get_or_insert(0.0) +=
                    at(&h.precipitation, i).unwrap_or(0.0).max(0.0);
                recent_snow += at(&h.snowfall, i).unwrap_or(0.0).max(0.0);
            }
            // US-35: every row, a missing value carried from the previous
            // row (neutral for the first); rows without any temperature
            // before the first one are skipped.
            let prev = hours.last().copied();
            if let Some(t_c) = at(&h.temperature_2m, i).or(prev.map(|r| r.t_c)) {
                let keep =
                    |v: Option<f64>, old: Option<f64>, neutral: f64| v.or(old).unwrap_or(neutral);
                let row = HourRow {
                    time_s: t,
                    t_c,
                    rh_pct: keep(at(&h.relative_humidity_2m, i), prev.map(|r| r.rh_pct), 50.0)
                        .clamp(0.0, 100.0),
                    precip_mm: at(&h.precipitation, i).unwrap_or(0.0).max(0.0),
                    rain_mm: at(&h.rain, i).unwrap_or(0.0).max(0.0),
                    snowfall_cm: at(&h.snowfall, i).unwrap_or(0.0).max(0.0),
                    cloud_pct: keep(at(&h.cloud_cover, i), prev.map(|r| r.cloud_pct), 0.0)
                        .clamp(0.0, 100.0),
                    wind_kmh: keep(at(&h.wind_speed_10m, i), prev.map(|r| r.wind_kmh), 0.0)
                        .max(0.0),
                    wind_dir_deg: keep(
                        at(&h.wind_direction_10m, i),
                        prev.map(|r| r.wind_dir_deg),
                        0.0,
                    )
                    .rem_euclid(360.0),
                    gust_kmh: keep(
                        at(&h.wind_gusts_10m, i).or(at(&h.wind_speed_10m, i)),
                        prev.map(|r| r.gust_kmh),
                        0.0,
                    )
                    .max(0.0),
                    code: match at(&h.weather_code, i) {
                        Some(c) => code_of(Some(c)),
                        None => prev.map_or(0, |r| r.code),
                    },
                    visibility_m: at(&h.visibility, i).filter(|v| *v > 0.0),
                };
                // A gap ends the hourly series: the first contiguous run only.
                if prev.is_none_or(|p| t == p.time_s + 3_600) {
                    hours.push(row);
                }
            }
            if t > time_s && forecast.len() < SUMMARY_HOURS as usize {
                if let Some(t_c) = at(&h.temperature_2m, i) {
                    forecast.push(HourForecast {
                        time_s: t,
                        t_c,
                        precip_mm: at(&h.precipitation, i).unwrap_or(0.0).max(0.0),
                        snowfall_cm: at(&h.snowfall, i).unwrap_or(0.0).max(0.0),
                        code: code_of(at(&h.weather_code, i)),
                        cloud_pct: at(&h.cloud_cover, i).unwrap_or(0.0).clamp(0.0, 100.0),
                        wind_kmh: at(&h.wind_speed_10m, i).unwrap_or(0.0).max(0.0),
                        wind_dir_deg: at(&h.wind_direction_10m, i).unwrap_or(0.0),
                    });
                }
            }
        }
    }
    // Without hourly data the window is the hour in progress.
    now.recent_precip_mm = recent_precip.unwrap_or(now.precip_mm_h);
    now.recent_snow_cm = if recent_precip.is_some() {
        recent_snow
    } else {
        now.snowfall_cm_h
    };
    Ok(Reading {
        now,
        forecast,
        hours,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Shape of a real answer (11 Dec. 2026, cell 42,60 N 0,60 E),
    /// trimmed: three past hours, the hour in progress, two ahead.
    pub const SAMPLE: &str = r#"{"latitude":42.6,"longitude":0.5999994,"generationtime_ms":0.56,
"utc_offset_seconds":0,"timezone":"GMT","timezone_abbreviation":"GMT","elevation":2453.0,
"current_units":{"time":"unixtime","interval":"seconds","temperature_2m":"°C"},
"current":{"time":1796998500,"interval":900,"temperature_2m":-2.3,"relative_humidity_2m":94,
"precipitation":0.10,"rain":0.00,"snowfall":0.07,"weather_code":71,"cloud_cover":100,
"wind_speed_10m":24.8,"wind_direction_10m":341,"wind_gusts_10m":51.5},
"hourly":{"time":[1796986800,1796990400,1796994000,1796997600,1797001200,1797004800,1797008400],
"temperature_2m":[-1.8,-1.7,-1.8,-2.1,-2.5,-2.7,null],
"precipitation":[5.0,0.3,0.2,0.0,0.4,0.0,0.0],
"rain":[0,0,0,0,0,0,0],
"snowfall":[3.5,0.21,0.14,0.0,0.28,0.0,0.0],
"weather_code":[73,71,71,3,71,3,3],
"cloud_cover":[100,100,100,100,100,90,null],
"wind_speed_10m":[25.2,23.2,22.0,23.6,26.2,27.3,30.9],
"wind_direction_10m":[350,344,342,339,342,348,353],
"freezing_level_height":[2180,2200,2220,2200,2200,2180,2170]}}"#;

    #[test]
    fn parses_a_full_answer() {
        let r = parse(SAMPLE, 3).unwrap();
        let n = r.now;
        assert_eq!(n.time_s, 1_796_998_500);
        assert_eq!(n.elevation_m, 2_453.0);
        assert_eq!(n.t_c, -2.3);
        assert_eq!(n.rh_pct, 94.0);
        assert_eq!(n.code, 71);
        assert_eq!(n.cloud_pct, 100.0);
        assert_eq!(
            (n.wind_kmh, n.wind_dir_deg, n.gust_kmh),
            (24.8, 341.0, 51.5)
        );
        // The hour in progress is the slot ending at 1797001200.
        assert_eq!(n.precip_mm_h, 0.4);
        assert_eq!(n.snowfall_cm_h, 0.28);
        assert_eq!(n.freezing_level_m, Some(2_200.0));
        // Window: the three slots ending after now − 2 h (0,2 + 0,0 + 0,4).
        assert!(
            (n.recent_precip_mm - 0.6).abs() < 1e-12,
            "{}",
            n.recent_precip_mm
        );
        assert!((n.recent_snow_cm - 0.42).abs() < 1e-12);
        // Forecast: slots after now with a temperature (the null is skipped).
        assert_eq!(r.forecast.len(), 2);
        assert_eq!(r.forecast[0].time_s, 1_797_001_200);
        assert_eq!(r.forecast[1].cloud_pct, 90.0);
    }

    #[test]
    fn partial_answers_fall_back_to_neutral_values() {
        let text = r#"{"elevation":1800,"current":{"time":100,"temperature_2m":12.5}}"#;
        let r = parse(text, 3).unwrap();
        let n = r.now;
        assert_eq!((n.t_c, n.elevation_m, n.rh_pct), (12.5, 1_800.0, 50.0));
        assert_eq!(
            (n.precip_mm_h, n.cloud_pct, n.wind_kmh, n.code),
            (0.0, 0.0, 0.0, 0)
        );
        assert_eq!(n.recent_precip_mm, 0.0);
        assert!(r.forecast.is_empty());
        // Current precipitation over 15 min, without hourly data: × 4.
        let text = r#"{"elevation":1800,"current":{"time":100,"interval":900,
            "temperature_2m":5,"precipitation":0.5,"snowfall":0.1}}"#;
        let n = parse(text, 3).unwrap().now;
        assert_eq!(n.precip_mm_h, 2.0);
        assert_eq!(n.recent_precip_mm, 2.0);
        assert!((n.recent_snow_cm - 0.4).abs() < 1e-12);
    }

    #[test]
    fn error_bodies_and_broken_documents_are_errors() {
        let e = parse(r#"{"error":true,"reason":"Latitude must be in range"}"#, 3);
        assert_eq!(e, Err("Latitude must be in range".into()));
        assert!(parse(r#"{"error":true}"#, 3).is_err());
        assert!(parse("<html>502</html>", 3).is_err());
        assert!(parse(r#"{"current":{"temperature_2m":1}}"#, 3).is_err());
        assert!(parse(r#"{"elevation":1000,"current":{}}"#, 3).is_err());
        assert!(parse(r#"{"elevation":1000}"#, 3).is_err());
    }

    #[test]
    fn url_of_a_cell() {
        let u = forecast_url(FORECAST_ENDPOINT, 42.65, 0.65);
        assert!(
            u.starts_with("https://api.open-meteo.com/v1/forecast?latitude=42.65&longitude=0.65&")
        );
        for v in [
            "temperature_2m",
            "relative_humidity_2m",
            "weather_code",
            "cloud_cover",
            "wind_gusts_10m",
            "freezing_level_height",
            "past_hours=12",
            "forecast_hours=48",
            "wind_speed_unit=kmh",
            "timeformat=unixtime",
        ] {
            assert!(u.contains(v), "{v}");
        }
        assert!(!u.contains("apikey") && !u.contains("elevation="));
    }

    /// US-35 (AC1): 48 h of forecast and 12 past hours per cell, with the
    /// humidity, the gusts and the visibility of every hour.
    #[test]
    fn url_asks_48_h_12_h_and_the_us35_variables() {
        let u = forecast_url(FORECAST_ENDPOINT, 42.65, 0.65);
        let hourly = u
            .split("&hourly=")
            .nth(1)
            .and_then(|h| h.split('&').next())
            .unwrap();
        for v in [
            "temperature_2m",
            "relative_humidity_2m",
            "precipitation",
            "snowfall",
            "cloud_cover",
            "wind_speed_10m",
            "wind_direction_10m",
            "wind_gusts_10m",
            "weather_code",
            "visibility",
        ] {
            assert!(hourly.split(',').any(|x| x == v), "{v}");
        }
        assert!(u.contains("&past_hours=12&forecast_hours=48&"));
        assert_eq!((PAST_HOURS, FORECAST_HOURS), (12, 48));
        let ev = &super::super::params::MeteoParams::v1().evolution;
        assert_eq!((ev.passe_h, ev.prevision_h), (PAST_HOURS, FORECAST_HOURS));
    }

    /// US-35: every hourly row is kept (past and forecast), a missing value
    /// carried from the row before, the summary forecast unchanged.
    #[test]
    fn hourly_rows_are_kept_with_nulls_carried() {
        let r = parse(SAMPLE, 3).unwrap();
        assert_eq!(r.hours.len(), 7);
        assert_eq!(r.hours[0].time_s, 1_796_986_800);
        assert!(r
            .hours
            .windows(2)
            .all(|w| w[1].time_s == w[0].time_s + 3_600));
        // The sample's last temperature and cloud cover are null: carried.
        assert_eq!(r.hours[6].t_c, r.hours[5].t_c);
        assert_eq!(r.hours[6].cloud_pct, 90.0);
        assert_eq!(r.hours[0].precip_mm, 5.0);
        assert_eq!(r.hours[0].code, 73);
        // No humidity, gusts or visibility in the sample: neutral, the
        // wind for the gusts, no visibility.
        assert_eq!(r.hours[0].rh_pct, 50.0);
        assert_eq!(r.hours[0].gust_kmh, 25.2);
        assert_eq!(r.hours[0].visibility_m, None);
        assert_eq!(r.forecast.len(), 2);
        // A reading cached before US-35 (no `hours`) still reads.
        let mut v: serde_json::Value = serde_json::to_value(&r).unwrap();
        v.as_object_mut().unwrap().remove("hours");
        let old: Reading = serde_json::from_value(v).unwrap();
        assert!(old.hours.is_empty());
        let text = r#"{"elevation":2342,"current":{"time":0,"temperature_2m":1},
            "hourly":{"time":[0,3600],"temperature_2m":[1,2],"relative_humidity_2m":[90,95],
            "wind_gusts_10m":[40,50],"visibility":[24000,null],"weather_code":[95,96]}}"#;
        let r = parse(text, 3).unwrap();
        assert_eq!(r.hours[1].rh_pct, 95.0);
        assert_eq!(r.hours[1].gust_kmh, 50.0);
        assert_eq!(r.hours[0].visibility_m, Some(24_000.0));
        assert_eq!(r.hours[1].visibility_m, None);
        assert_eq!((r.hours[0].code, r.hours[1].code), (95, 96));
    }
}
