//! Scenarios (« Sélecteur Du jour / Scénario », page US-30): one click
//! each, taken from real hours, not invented. Every value below is the
//! hourly row of the Open-Meteo Historical Weather API (archive, reanalysis,
//! CC BY 4.0) for the cell 42,636 N 0,664 E (Maladeta – Aneto massif,
//! downscaled elevation 2 810 m), fetched once on 11 Dec. 2026:
//! `archive-api.open-meteo.com/v1/archive?latitude=42.65&longitude=0.65&
//! start_date=2022-01-01&end_date=2023-12-31&hourly=…` (timezone GMT).
//! Selection: daytime hours (9–14 h UTC) meeting each scenario's criterion
//! (clear and cold, warmest, windiest dry hour, rain above 3 °C, heaviest
//! snowfall). The recent-precipitation window is the hour itself.
//!
//! « Beau froid » is also the offline fallback (page: « En panne : dernier
//! cache, sinon scénario Beau froid et message »).

use super::openmeteo::CellValues;

/// Where the archive values hold.
pub const SCENARIO_LAT: f64 = 42.636;
pub const SCENARIO_LON: f64 = 0.664;
pub const SCENARIO_ELEVATION_M: f64 = 2_810.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScenarioId {
    BeauFroid,
    Chaud,
    VentFort,
    Pluie,
    Neige,
}

/// A scenario and its provenance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scenario {
    pub id: ScenarioId,
    pub label: &'static str,
    /// The real hour, « 24 janv. 2022, 13 h » (Madrid civil time).
    pub when: &'static str,
    /// The same hour in UTC, ISO 8601 (archive row).
    pub utc: &'static str,
    pub values: CellValues,
}

impl ScenarioId {
    pub const ALL: [ScenarioId; 5] = [
        ScenarioId::BeauFroid,
        ScenarioId::Chaud,
        ScenarioId::VentFort,
        ScenarioId::Pluie,
        ScenarioId::Neige,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ScenarioId::BeauFroid => "beau-froid",
            ScenarioId::Chaud => "chaud",
            ScenarioId::VentFort => "vent-fort",
            ScenarioId::Pluie => "pluie",
            ScenarioId::Neige => "neige",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn scenario(self) -> &'static Scenario {
        &SCENARIOS[self as usize]
    }
}

#[allow(clippy::too_many_arguments)]
const fn row(
    time_s: i64,
    t_c: f64,
    rh_pct: f64,
    precip_mm_h: f64,
    rain_mm_h: f64,
    snowfall_cm_h: f64,
    code: u16,
    cloud_pct: f64,
    wind_kmh: f64,
    wind_dir_deg: f64,
    gust_kmh: f64,
) -> CellValues {
    CellValues {
        time_s,
        elevation_m: SCENARIO_ELEVATION_M,
        t_c,
        rh_pct,
        precip_mm_h,
        rain_mm_h,
        snowfall_cm_h,
        code,
        cloud_pct,
        wind_kmh,
        wind_dir_deg,
        gust_kmh,
        freezing_level_m: None,
        recent_precip_mm: precip_mm_h,
        recent_snow_cm: snowfall_cm_h,
    }
}

/// Order of [`ScenarioId`].
pub const SCENARIOS: [Scenario; 5] = [
    Scenario {
        id: ScenarioId::BeauFroid,
        label: "Beau froid",
        when: "24 janv. 2022, 13 h",
        utc: "2022-01-24T12:00Z",
        // Clear, −5,9 °C, 41 %, 8 km/h from the S (gusts 36,4).
        values: row(
            1_643_025_600,
            -5.9,
            41.0,
            0.0,
            0.0,
            0.0,
            0,
            0.0,
            8.0,
            185.0,
            36.4,
        ),
    },
    Scenario {
        id: ScenarioId::Chaud,
        label: "Chaud",
        when: "23 août 2023, 13 h",
        utc: "2023-08-23T11:00Z",
        // Warmest dry hour of 2022–2023 at 2 810 m: 20,5 °C, 23 %.
        values: row(
            1_692_788_400,
            20.5,
            23.0,
            0.0,
            0.0,
            0.0,
            0,
            12.0,
            4.5,
            29.0,
            22.3,
        ),
    },
    Scenario {
        id: ScenarioId::VentFort,
        label: "Vent fort",
        when: "1er févr. 2022, 11 h",
        utc: "2022-02-01T10:00Z",
        // Windiest dry daytime hour: 24,4 km/h from the N, gusts 125,6.
        values: row(
            1_643_709_600,
            -10.8,
            80.0,
            0.0,
            0.0,
            0.0,
            2,
            69.0,
            24.4,
            9.0,
            125.6,
        ),
    },
    Scenario {
        id: ScenarioId::Pluie,
        label: "Pluie",
        when: "25 août 2022, 15 h",
        utc: "2022-08-25T13:00Z",
        // Moderate rain, 4,4 mm/h at 8,5 °C (isotherm about 4 100 m).
        values: row(
            1_661_432_400,
            8.5,
            87.0,
            4.4,
            4.4,
            0.0,
            63,
            100.0,
            9.5,
            53.0,
            40.7,
        ),
    },
    Scenario {
        id: ScenarioId::Neige,
        label: "Neige",
        when: "23 févr. 2023, 12 h",
        utc: "2023-02-23T11:00Z",
        // Heavy snow, 2,8 cm/h (4,0 mm) at −5,9 °C (isotherm about 1 900 m).
        values: row(
            1_677_150_000,
            -5.9,
            96.0,
            4.0,
            0.0,
            2.8,
            75,
            100.0,
            10.3,
            168.0,
            73.4,
        ),
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sun::{days_from_civil, madrid_offset_hours};

    #[test]
    fn keys_round_trip_and_table_order() {
        for (k, id) in ScenarioId::ALL.into_iter().enumerate() {
            assert_eq!(ScenarioId::from_key(id.key()), Some(id));
            assert_eq!(SCENARIOS[k].id, id);
            assert_eq!(id.scenario().id, id);
        }
        assert_eq!(ScenarioId::from_key("tempete"), None);
    }

    /// The unix times are the archive rows' UTC hours, and the labels their
    /// Madrid civil hours.
    #[test]
    fn times_match_their_archive_rows() {
        for s in &SCENARIOS {
            let (y, m, d, h) = (
                s.utc[0..4].parse::<i32>().unwrap(),
                s.utc[5..7].parse::<u32>().unwrap(),
                s.utc[8..10].parse::<u32>().unwrap(),
                s.utc[11..13].parse::<i64>().unwrap(),
            );
            let t = days_from_civil(y, m, d) * 86_400 + h * 3_600;
            assert_eq!(s.values.time_s, t, "{}", s.label);
            let local = h + i64::from(madrid_offset_hours(t as f64 * 1_000.0));
            assert!(s.when.ends_with(&format!(", {local} h")), "{}", s.when);
        }
    }

    /// The set covers the four dimensions: temperature, wind, rain, snow.
    #[test]
    fn scenarios_cover_temperature_wind_rain_and_snow() {
        let v = |id: ScenarioId| id.scenario().values;
        assert!(v(ScenarioId::Chaud).t_c > 20.0);
        assert!(v(ScenarioId::BeauFroid).t_c < 0.0 && v(ScenarioId::BeauFroid).cloud_pct == 0.0);
        assert!(ScenarioId::ALL
            .into_iter()
            .all(|s| v(s).wind_kmh <= v(ScenarioId::VentFort).wind_kmh));
        assert!(v(ScenarioId::Pluie).rain_mm_h > 0.0 && v(ScenarioId::Pluie).t_c > 0.0);
        assert!(v(ScenarioId::Neige).snowfall_cm_h > 0.0 && v(ScenarioId::Neige).t_c < 0.0);
        for s in &SCENARIOS {
            assert_eq!(s.values.elevation_m, SCENARIO_ELEVATION_M);
        }
    }
}
