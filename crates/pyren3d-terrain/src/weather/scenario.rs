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
//!
//! US-35: every scenario is also a 48 h hourly series
//! (`super::scenario_series`, `scenarios-meteo.v2.json`) that a run replays
//! from its start hour; four dynamic scenarios join (Renclusa cell, 2 342 m).
//! The single hour here stays what the static scene (outside a run) shows:
//! the source hour, as in US-30.

use super::openmeteo::CellValues;

/// Where the archive values hold.
pub const SCENARIO_LAT: f64 = 42.636;
pub const SCENARIO_LON: f64 = 0.664;
pub const SCENARIO_ELEVATION_M: f64 = 2_810.0;
/// US-35: elevation of the Renclusa cell (query `elevation=2342`).
pub const DYNAMIC_ELEVATION_M: f64 = 2_342.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScenarioId {
    BeauFroid,
    Chaud,
    VentFort,
    Pluie,
    Neige,
    /// US-35 « Averse orageuse d'après-midi » (3 juil. 2025).
    AverseOrageuse,
    /// « Crête : vent et neige » (29 janv. 2025).
    CreteVentNeige,
    /// « Éclaircie matinale et dégel » (7 avr. 2025).
    EclaircieDegel,
    /// « Pluie puis regel » (23 oct. 2025).
    PluieRegel,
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
    /// The five US-30 scenarios (static hours of [`SCENARIOS`]).
    pub const ALL: [ScenarioId; 5] = [
        ScenarioId::BeauFroid,
        ScenarioId::Chaud,
        ScenarioId::VentFort,
        ScenarioId::Pluie,
        ScenarioId::Neige,
    ];

    /// US-35: the four dynamic scenarios.
    pub const DYNAMIC: [ScenarioId; 4] = [
        ScenarioId::AverseOrageuse,
        ScenarioId::CreteVentNeige,
        ScenarioId::EclaircieDegel,
        ScenarioId::PluieRegel,
    ];

    /// Every scenario, in the selectors' order.
    pub const EVERY: [ScenarioId; 9] = [
        ScenarioId::BeauFroid,
        ScenarioId::Chaud,
        ScenarioId::VentFort,
        ScenarioId::Pluie,
        ScenarioId::Neige,
        ScenarioId::AverseOrageuse,
        ScenarioId::CreteVentNeige,
        ScenarioId::EclaircieDegel,
        ScenarioId::PluieRegel,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ScenarioId::BeauFroid => "beau-froid",
            ScenarioId::Chaud => "chaud",
            ScenarioId::VentFort => "vent-fort",
            ScenarioId::Pluie => "pluie",
            ScenarioId::Neige => "neige",
            ScenarioId::AverseOrageuse => "averse-orageuse",
            ScenarioId::CreteVentNeige => "crete-vent-neige",
            ScenarioId::EclaircieDegel => "eclaircie-degel",
            ScenarioId::PluieRegel => "pluie-regel",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|s| s.key() == key)
    }

    pub fn scenario(self) -> &'static Scenario {
        let i = self as usize;
        if i < SCENARIOS.len() {
            &SCENARIOS[i]
        } else {
            &DYNAMIC_SCENARIOS[i - SCENARIOS.len()]
        }
    }

    /// US-35: a dynamic scenario (not one of US-30's five).
    pub fn dynamic(self) -> bool {
        self as usize >= SCENARIOS.len()
    }

    /// « 23 oct. 2025 »: the source day, French.
    pub fn day_fr(self) -> &'static str {
        match self {
            ScenarioId::BeauFroid => "24 janv. 2022",
            ScenarioId::Chaud => "23 août 2023",
            ScenarioId::VentFort => "1er févr. 2022",
            ScenarioId::Pluie => "25 août 2022",
            ScenarioId::Neige => "23 févr. 2023",
            ScenarioId::AverseOrageuse => "3 juil. 2025",
            ScenarioId::CreteVentNeige => "29 janv. 2025",
            ScenarioId::EclaircieDegel => "7 avr. 2025",
            ScenarioId::PluieRegel => "23 oct. 2025",
        }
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

/// A row of the Renclusa cell (US-35's dynamic scenarios).
#[allow(clippy::too_many_arguments)]
const fn dyn_row(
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
        elevation_m: DYNAMIC_ELEVATION_M,
        ..row(
            time_s,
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
        )
    }
}

/// US-35: the source hour of each dynamic scenario (what the static scene
/// shows outside a run), a row of its series. `when` is the archive's
/// label hour (fixed UTC+1), `utc` that hour in UTC.
pub const DYNAMIC_SCENARIOS: [Scenario; 4] = [
    Scenario {
        id: ScenarioId::AverseOrageuse,
        label: "Averse orageuse d’après-midi",
        when: "3 juil. 2025, 13 h",
        utc: "2025-07-03T12:00Z",
        values: dyn_row(
            1_751_544_000,
            15.0,
            73.0,
            3.6,
            3.6,
            0.0,
            63,
            85.0,
            7.8,
            351.0,
            31.7,
        ),
    },
    Scenario {
        id: ScenarioId::CreteVentNeige,
        label: "Crête : vent et neige",
        when: "29 janv. 2025, 17 h",
        utc: "2025-01-29T16:00Z",
        values: dyn_row(
            1_738_166_400,
            -5.8,
            97.0,
            1.1,
            0.0,
            0.77,
            73,
            100.0,
            13.7,
            183.0,
            72.4,
        ),
    },
    Scenario {
        id: ScenarioId::EclaircieDegel,
        label: "Éclaircie matinale et dégel",
        when: "7 avr. 2025, 7 h",
        utc: "2025-04-07T06:00Z",
        values: dyn_row(
            1_744_005_600,
            -4.5,
            98.0,
            0.0,
            0.0,
            0.0,
            3,
            98.0,
            1.5,
            330.0,
            13.0,
        ),
    },
    Scenario {
        id: ScenarioId::PluieRegel,
        label: "Pluie puis regel",
        when: "23 oct. 2025, 8 h",
        utc: "2025-10-23T07:00Z",
        values: dyn_row(
            1_761_202_800,
            5.1,
            99.0,
            3.1,
            3.1,
            0.0,
            63,
            100.0,
            2.8,
            140.0,
            52.2,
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

    /// US-35: the dynamic source hours are rows of their series, at the
    /// UTC instant of the archive label (UTC+1).
    #[test]
    fn dynamic_source_hours_match_their_series() {
        use super::super::scenario_series::series_of;
        use crate::sun::days_from_civil;
        for s in &DYNAMIC_SCENARIOS {
            assert!(s.id.dynamic() && ScenarioId::from_key(s.id.key()) == Some(s.id));
            assert_eq!(s.id.scenario().id, s.id);
            let (y, m, d, h) = (
                s.utc[0..4].parse::<i32>().unwrap(),
                s.utc[5..7].parse::<u32>().unwrap(),
                s.utc[8..10].parse::<u32>().unwrap(),
                s.utc[11..13].parse::<i64>().unwrap(),
            );
            assert_eq!(
                s.values.time_s,
                days_from_civil(y, m, d) * 86_400 + h * 3_600
            );
            let label_h = (h + 1) as usize;
            assert!(s.when.ends_with(&format!(", {label_h} h")), "{}", s.when);
            let r = series_of(s.id).rows[label_h];
            assert_eq!(
                (r.t_c, r.precip_mm, r.cloud_pct, r.gust_kmh, r.code),
                (
                    s.values.t_c,
                    s.values.precip_mm_h,
                    s.values.cloud_pct,
                    s.values.gust_kmh,
                    s.values.code
                ),
                "{:?}",
                s.id
            );
            assert_eq!(s.values.elevation_m, DYNAMIC_ELEVATION_M);
            assert!(s.when.starts_with(s.id.day_fr()));
        }
        assert_eq!(ScenarioId::EVERY.len(), 9);
        assert!(ScenarioId::ALL.iter().all(|s| !s.dynamic()));
    }
}
