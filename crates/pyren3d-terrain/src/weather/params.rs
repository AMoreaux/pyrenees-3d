//! `meteo.v1.json`: the weather constants read by the physiological model,
//! published (cited) or named designer hypothesis, sibling of
//! `modele-physio.v1.json`. Embedded and parsed once.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The embedded parameters file, verbatim.
pub const METEO_JSON: &str = include_str!("meteo.v1.json");

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WindChill {
    /// Shown only at or below this temperature, °C.
    pub max_t_c: f64,
    /// And at or above this wind (10 m), km/h.
    pub min_wind_kmh: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Grip {
    /// Added to `m_tech` on a wet surface listed in `wet_surfaces`.
    pub wet_extra: f64,
    /// Surface keys of the technicity table (`rock`, `scree`).
    pub wet_surfaces: Vec<String>,
    /// Past hours counted, the current one included.
    pub recent_hours: u32,
    /// Precipitation over those hours that wets the ground, mm.
    pub wet_min_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Thermo {
    /// Apparent temperature up to which the drift is unchanged, °C.
    pub neutral_max_apparent_c: f64,
    /// Apparent temperature of the second anchor, °C.
    pub reference_apparent_c: f64,
    /// Drift multiplier at `reference_apparent_c`.
    pub drift_scale_at_reference: f64,
    pub max_drift_scale: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MeteoParams {
    pub name: String,
    pub version: u32,
    /// ICAO / ISO 2533 standard atmosphere, °C per km.
    pub lapse_rate_c_per_km: f64,
    pub wind_chill: WindChill,
    pub grip: Grip,
    pub thermo: Thermo,
    /// Status and source of each group.
    pub notes: BTreeMap<String, String>,
}

impl MeteoParams {
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("meteo : {e}"))
    }

    /// The embedded v1 file, parsed once.
    pub fn v1() -> &'static MeteoParams {
        static PARAMS: OnceLock<MeteoParams> = OnceLock::new();
        PARAMS.get_or_init(|| MeteoParams::parse(METEO_JSON).expect("meteo.v1.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_file_parses_with_the_page_values() {
        let p = MeteoParams::v1();
        assert_eq!((p.name.as_str(), p.version), ("meteo", 1));
        assert_eq!(p.lapse_rate_c_per_km, 6.5);
        assert_eq!(
            (p.wind_chill.max_t_c, p.wind_chill.min_wind_kmh),
            (10.0, 4.8)
        );
        assert_eq!(p.grip.wet_extra, 0.05);
        assert_eq!(p.grip.wet_surfaces, ["rock", "scree"]);
        assert_eq!(p.thermo.neutral_max_apparent_c, 15.0);
    }

    #[test]
    fn every_group_is_published_or_a_named_hypothesis() {
        let notes = &MeteoParams::v1().notes;
        for key in ["lapse_rate", "wind_chill", "apparent_temperature"] {
            assert!(notes[key].contains("Publiée"), "{key}");
        }
        for key in ["grip", "thermo"] {
            assert!(notes[key].starts_with("Hypothèse"), "{key}");
        }
        assert!(notes["lapse_rate"].contains("ISO 2533"));
        assert!(notes["wind_chill"].contains("JAG/TI 2001"));
        assert!(notes["apparent_temperature"].contains("Steadman 1994"));
        assert!(notes["thermo"].contains("González-Alonso et al. 1999"));
        assert!(notes["thermo"].contains("Galloway et Maughan 1997"));
        assert!(notes["thermo"].contains("Ely et al. 2007"));
        assert!(MeteoParams::parse("{}").is_err());
    }
}
