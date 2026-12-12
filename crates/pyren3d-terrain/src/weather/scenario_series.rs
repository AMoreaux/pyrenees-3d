//! US-35: the scenarios as hourly series of 48 h (the source day and the
//! next one), from the versioned static file `scenarios-meteo.v2.json`
//! (Open-Meteo Historical Weather API, reanalysis, CC BY 4.0, one row per
//! hour, embedded at build). The five US-30 scenarios extended to 48 h and
//! the four dynamic ones of the page (Refuge de la Renclusa cell, 2 342 m).
//!
//! The archive hours are the labels Open-Meteo returned with
//! `timezone=Europe/Paris` (a fixed UTC+1 offset over the file); they are
//! replayed as local hours of the run: a start at 10 h reads the 10 h row,
//! whatever the date chosen (the sun follows the chosen date).

use std::sync::OnceLock;

use serde::Deserialize;

use super::openmeteo::HourRow;
use super::scenario::ScenarioId;

/// The embedded file, verbatim.
pub const SCENARIOS_V2_JSON: &str = include_str!("scenarios-meteo.v2.json");

/// One scenario's series.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioSeries {
    pub id: ScenarioId,
    pub label: String,
    /// ISO date of the source day (`2025-10-23`) and its French form
    /// (« 23 oct. 2025 »).
    pub day: String,
    pub day_fr: String,
    pub lat: f64,
    pub lon: f64,
    pub elevation_m: f64,
    /// 48 rows; `time_s` is the label hour in seconds from the source day's
    /// 00:00 (0, 3 600, …, 169 200).
    pub rows: Vec<HourRow>,
}

/// The parsed file.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioFile {
    pub version: u32,
    pub source: String,
    pub licence: String,
    /// Consultation date, ISO.
    pub consulted: String,
    pub series: Vec<ScenarioSeries>,
}

#[derive(Deserialize)]
struct RawFile {
    name: String,
    version: u32,
    source: String,
    licence: String,
    consulted: String,
    columns: Vec<String>,
    scenarios: Vec<RawScenario>,
}

#[derive(Deserialize)]
struct RawScenario {
    id: String,
    label: String,
    day: String,
    day_fr: String,
    lat: f64,
    lon: f64,
    elevation_m: f64,
    rows: Vec<[f64; 10]>,
}

const COLUMNS: [&str; 10] = [
    "t_c",
    "rh_pct",
    "precip_mm",
    "rain_mm",
    "snowfall_cm",
    "cloud_pct",
    "wind_kmh",
    "wind_dir_deg",
    "gust_kmh",
    "code",
];

impl ScenarioFile {
    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawFile =
            serde_json::from_str(text).map_err(|e| format!("scenarios-meteo : {e}"))?;
        if raw.name != "scenarios-meteo" || raw.columns != COLUMNS {
            return Err("scenarios-meteo : colonnes inattendues".into());
        }
        let mut series = Vec::with_capacity(raw.scenarios.len());
        for s in raw.scenarios {
            let id = ScenarioId::from_key(&s.id).ok_or(format!("scénario inconnu {}", s.id))?;
            let rows = s
                .rows
                .iter()
                .enumerate()
                .map(|(i, r)| HourRow {
                    time_s: i as i64 * 3_600,
                    t_c: r[0],
                    rh_pct: r[1],
                    precip_mm: r[2],
                    rain_mm: r[3],
                    snowfall_cm: r[4],
                    cloud_pct: r[5],
                    wind_kmh: r[6],
                    wind_dir_deg: r[7],
                    gust_kmh: r[8],
                    code: r[9] as u16,
                    visibility_m: None,
                })
                .collect();
            series.push(ScenarioSeries {
                id,
                label: s.label,
                day: s.day,
                day_fr: s.day_fr,
                lat: s.lat,
                lon: s.lon,
                elevation_m: s.elevation_m,
                rows,
            });
        }
        Ok(Self {
            version: raw.version,
            source: raw.source,
            licence: raw.licence,
            consulted: raw.consulted,
            series,
        })
    }

    /// The embedded v2 file, parsed once.
    pub fn v2() -> &'static ScenarioFile {
        static FILE: OnceLock<ScenarioFile> = OnceLock::new();
        FILE.get_or_init(|| ScenarioFile::parse(SCENARIOS_V2_JSON).expect("scenarios-meteo.v2"))
    }

    pub fn get(&self, id: ScenarioId) -> Option<&ScenarioSeries> {
        self.series.iter().find(|s| s.id == id)
    }
}

/// The series of a scenario (every [`ScenarioId`] has one).
pub fn series_of(id: ScenarioId) -> &'static ScenarioSeries {
    ScenarioFile::v2().get(id).expect("scenario series")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: ScenarioId, h: usize) -> HourRow {
        series_of(id).rows[h]
    }

    #[test]
    fn nine_series_of_48_hours_with_their_provenance() {
        let f = ScenarioFile::v2();
        assert_eq!(f.version, 2);
        assert!(f.source.contains("archive-api.open-meteo.com"));
        assert!(f.licence.contains("CC BY 4.0"));
        assert_eq!(f.consulted, "2026-12-12");
        assert_eq!(f.series.len(), 9);
        for id in ScenarioId::EVERY {
            let s = series_of(id);
            assert_eq!(s.rows.len(), 48, "{id:?}");
            assert_eq!(s.rows[47].time_s, 47 * 3_600);
            assert!((s.lat - 42.636).abs() < 1e-9 && (s.lon - 0.664).abs() < 1e-9);
        }
        for id in ScenarioId::DYNAMIC {
            assert_eq!(series_of(id).elevation_m, 2_342.0, "{id:?}");
        }
        for id in ScenarioId::ALL {
            assert_eq!(series_of(id).elevation_m, 2_810.0, "{id:?}");
        }
        assert_eq!(series_of(ScenarioId::PluieRegel).day_fr, "23 oct. 2025");
        assert_eq!(series_of(ScenarioId::AverseOrageuse).day, "2025-07-03");
    }

    /// AC5: the cell values equal the archive, the designer's quoted values
    /// included.
    #[test]
    fn designer_values_equal_the_archive() {
        use ScenarioId::*;
        // 3 juil. 2025.
        assert_eq!(row(AverseOrageuse, 9).t_c, 15.9);
        assert_eq!(row(AverseOrageuse, 12).t_c, 18.7);
        assert_eq!(row(AverseOrageuse, 12).cloud_pct, 62.0);
        assert_eq!(row(AverseOrageuse, 13).precip_mm, 3.6);
        assert_eq!(row(AverseOrageuse, 14).precip_mm, 4.7);
        assert_eq!(row(AverseOrageuse, 13).gust_kmh, 31.7);
        assert_eq!(row(AverseOrageuse, 14).t_c, 12.5);
        assert_eq!(row(AverseOrageuse, 13).code, 63);
        for h in 6..=10 {
            assert!(row(AverseOrageuse, h).cloud_pct <= 10.0, "{h}");
        }
        // 29 janv. 2025.
        assert_eq!(row(CreteVentNeige, 9).cloud_pct, 31.0);
        assert_eq!(row(CreteVentNeige, 9).t_c, -12.1);
        assert_eq!(row(CreteVentNeige, 17).snowfall_cm, 0.77);
        assert_eq!(row(CreteVentNeige, 17).gust_kmh, 72.4);
        // 7 avr. 2025.
        assert_eq!(row(EclaircieDegel, 7).t_c, -4.5);
        assert_eq!(row(EclaircieDegel, 14).t_c, 5.2);
        // « Nuages bas 98–100 % de 6 h à 8 h »: 100 % at 6 h, 98 % at 7 h;
        // the archive reads 90 % at 8 h (noted), 0 % at 10 h.
        assert_eq!(row(EclaircieDegel, 6).cloud_pct, 100.0);
        assert_eq!(row(EclaircieDegel, 7).cloud_pct, 98.0);
        assert_eq!(row(EclaircieDegel, 8).cloud_pct, 90.0);
        assert_eq!(row(EclaircieDegel, 10).cloud_pct, 0.0);
        // Crête: mean wind 4,9 → 16,6 km/h, −5,5 °C at 14 h, snow from 14 h.
        assert_eq!(row(CreteVentNeige, 9).wind_kmh, 4.9);
        assert_eq!(row(CreteVentNeige, 14).wind_kmh, 16.6);
        assert_eq!(row(CreteVentNeige, 14).t_c, -5.5);
        assert_eq!(row(CreteVentNeige, 9).gust_kmh, 37.4);
        assert!(
            row(CreteVentNeige, 13).snowfall_cm == 0.0 && row(CreteVentNeige, 14).snowfall_cm > 0.0
        );
        // Pluie puis regel: gusts 45 to 62 km/h.
        assert_eq!(row(PluieRegel, 10).gust_kmh, 45.4);
        assert_eq!(row(PluieRegel, 16).gust_kmh, 62.6);
        // 23 oct. 2025.
        assert_eq!(row(PluieRegel, 8).precip_mm, 3.1);
        assert_eq!(row(PluieRegel, 9).precip_mm, 3.1);
        assert_eq!(row(PluieRegel, 7).t_c, 5.4);
        assert_eq!(row(PluieRegel, 17).t_c, -0.5);
        assert_eq!(row(PluieRegel, 20).t_c, -1.9);
        // No thunderstorm code in the reanalysis (D35-8).
        for id in ScenarioId::EVERY {
            assert!(series_of(id)
                .rows
                .iter()
                .all(|r| ![95, 96, 99].contains(&r.code)));
        }
    }

    /// The US-30 single hours are rows of their 48 h series (same cell, the
    /// archive's UTC+1 label one hour before the Madrid summer hour).
    #[test]
    fn the_us30_hours_are_rows_of_their_series() {
        for id in ScenarioId::ALL {
            let v = id.scenario().values;
            let s = series_of(id);
            let hit = s.rows.iter().any(|r| {
                r.t_c == v.t_c
                    && r.rh_pct == v.rh_pct
                    && r.wind_kmh == v.wind_kmh
                    && r.gust_kmh == v.gust_kmh
                    && r.precip_mm == v.precip_mm_h
            });
            assert!(hit, "{id:?}");
        }
    }
}
