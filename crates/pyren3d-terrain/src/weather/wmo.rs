//! WMO weather interpretation codes (WW, as returned by Open-Meteo's
//! `weather_code`) → a French label and the kind of sky.

/// What the code says about the sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Storm,
}

impl Sky {
    /// Precipitation falls (whatever its phase at a given altitude).
    pub fn precipitating(self) -> bool {
        matches!(self, Sky::Drizzle | Sky::Rain | Sky::Snow | Sky::Storm)
    }
}

/// French label and sky of a WMO code. Unknown codes: « Conditions
/// inconnues », cloudy.
pub fn describe(code: u16) -> (&'static str, Sky) {
    match code {
        0 => ("Ciel clair", Sky::Clear),
        1 => ("Peu nuageux", Sky::Clear),
        2 => ("Partiellement nuageux", Sky::Cloudy),
        3 => ("Couvert", Sky::Cloudy),
        45 => ("Brouillard", Sky::Fog),
        48 => ("Brouillard givrant", Sky::Fog),
        51 => ("Bruine faible", Sky::Drizzle),
        53 => ("Bruine modérée", Sky::Drizzle),
        55 => ("Bruine dense", Sky::Drizzle),
        56 | 57 => ("Bruine verglaçante", Sky::Drizzle),
        61 => ("Pluie faible", Sky::Rain),
        63 => ("Pluie modérée", Sky::Rain),
        65 => ("Pluie forte", Sky::Rain),
        66 | 67 => ("Pluie verglaçante", Sky::Rain),
        71 => ("Neige faible", Sky::Snow),
        73 => ("Neige modérée", Sky::Snow),
        75 => ("Neige forte", Sky::Snow),
        77 => ("Grains de neige", Sky::Snow),
        80 => ("Averses de pluie faibles", Sky::Rain),
        81 => ("Averses de pluie", Sky::Rain),
        82 => ("Averses de pluie violentes", Sky::Rain),
        85 => ("Averses de neige faibles", Sky::Snow),
        86 => ("Averses de neige fortes", Sky::Snow),
        95 => ("Orage", Sky::Storm),
        96 | 99 => ("Orage avec grêle", Sky::Storm),
        _ => ("Conditions inconnues", Sky::Cloudy),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_codes_to_french_labels_and_skies() {
        assert_eq!(describe(0), ("Ciel clair", Sky::Clear));
        assert_eq!(describe(3), ("Couvert", Sky::Cloudy));
        assert_eq!(describe(45).1, Sky::Fog);
        assert_eq!(describe(63), ("Pluie modérée", Sky::Rain));
        assert_eq!(describe(75), ("Neige forte", Sky::Snow));
        assert_eq!(describe(86).1, Sky::Snow);
        assert_eq!(describe(95).1, Sky::Storm);
        assert_eq!(describe(42), ("Conditions inconnues", Sky::Cloudy));
        for code in [51, 61, 71, 80, 95] {
            assert!(describe(code).1.precipitating(), "{code}");
        }
        for code in [0, 1, 2, 3, 45, 48] {
            assert!(!describe(code).1.precipitating(), "{code}");
        }
    }
}
