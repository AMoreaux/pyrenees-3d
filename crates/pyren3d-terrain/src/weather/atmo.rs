//! Atmospheric formulas, pure: the standard-atmosphere lapse rate, the
//! JAG/TI 2001 wind chill, Steadman's apparent temperature, the heat drift
//! multiplier, wind units and compass points. Sources in `meteo.v1.json`.

use super::params::MeteoParams;

/// `T(z) = T_cell − Γ × (z − z_cell)`, Γ = 6,5 °C/km (ICAO / ISO 2533).
/// No valley inversion (hypothesis).
pub fn temperature_at(p: &MeteoParams, t_cell_c: f64, z_cell_m: f64, z_m: f64) -> f64 {
    t_cell_c - p.lapse_rate_c_per_km * (z_m - z_cell_m) / 1_000.0
}

/// Altitude of the 0 °C isotherm under the same gradient, m.
pub fn freezing_altitude(p: &MeteoParams, t_cell_c: f64, z_cell_m: f64) -> f64 {
    z_cell_m + t_cell_c / p.lapse_rate_c_per_km * 1_000.0
}

/// JAG/TI 2001 wind chill index (Environment Canada, NWS), `t` °C, `v_kmh`
/// wind at 10 m. The raw formula, whatever the domain.
pub fn wind_chill_index(t_c: f64, v_kmh: f64) -> f64 {
    let v = v_kmh.max(0.0).powf(0.16);
    13.12 + 0.6215 * t_c - 11.37 * v + 0.3965 * t_c * v
}

/// The « ressenti » shown: only for T ≤ 10 °C and V ≥ 4,8 km/h (the
/// formula's domain). An indicator, never a model input.
pub fn wind_chill(p: &MeteoParams, t_c: f64, v_kmh: f64) -> Option<f64> {
    (t_c <= p.wind_chill.max_t_c && v_kmh >= p.wind_chill.min_wind_kmh)
        .then(|| wind_chill_index(t_c, v_kmh))
}

/// Water vapour pressure, hPa, from the temperature and the relative
/// humidity (the Bureau of Meteorology's form, with Steadman 1994).
pub fn vapour_pressure_hpa(t_c: f64, rh_pct: f64) -> f64 {
    rh_pct.clamp(0.0, 100.0) / 100.0 * 6.105 * (17.27 * t_c / (237.7 + t_c)).exp()
}

/// Apparent temperature without radiation (Steadman 1994, Australian
/// Bureau of Meteorology): `AT = Ta + 0,33 e − 0,70 v − 4,00`, `v` m/s.
pub fn apparent_temperature(t_c: f64, rh_pct: f64, wind_mps: f64) -> f64 {
    t_c + 0.33 * vapour_pressure_hpa(t_c, rh_pct) - 0.70 * wind_mps.max(0.0) - 4.0
}

/// Multiplier of the US-25 drift (hypothesis): exactly 1 up to the neutral
/// apparent temperature, then linear to the reference anchor, capped.
/// Cold leaves it at 1 (US-31 handles the cold through the clothing
/// balance, `physio::thermique`).
pub fn heat_drift_scale(p: &MeteoParams, apparent_c: f64) -> f64 {
    let t = &p.thermo;
    if apparent_c.is_nan() || apparent_c <= t.neutral_max_apparent_c {
        return 1.0;
    }
    let slope =
        (t.drift_scale_at_reference - 1.0) / (t.reference_apparent_c - t.neutral_max_apparent_c);
    (1.0 + slope * (apparent_c - t.neutral_max_apparent_c)).min(t.max_drift_scale)
}

pub fn kmh_to_mps(v: f64) -> f64 {
    v / 3.6
}

/// French compass point of the direction the wind comes FROM (8 points:
/// N, NE, E, SE, S, SO, O, NO).
pub fn compass_fr(from_deg: f64) -> &'static str {
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SO", "O", "NO"];
    let d = from_deg.rem_euclid(360.0);
    POINTS[(((d + 22.5) / 45.0).floor() as usize) % 8]
}

/// Unit vector the wind blows TOWARD, local frame `(east, north)`.
pub fn wind_toward(from_deg: f64) -> [f64; 2] {
    let to = (from_deg + 180.0).to_radians();
    [to.sin(), to.cos()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> &'static MeteoParams {
        MeteoParams::v1()
    }

    #[test]
    fn lapse_rate_6_5_per_km_both_directions() {
        assert!((temperature_at(p(), 2.0, 2_000.0, 3_000.0) - (-4.5)).abs() < 1e-12);
        assert!((temperature_at(p(), 2.0, 2_000.0, 1_000.0) - 8.5).abs() < 1e-12);
        assert_eq!(temperature_at(p(), 2.0, 2_000.0, 2_000.0), 2.0);
        assert!((temperature_at(p(), -5.9, 2_810.0, 1_510.0) - 2.55).abs() < 1e-9);
        assert!((freezing_altitude(p(), -5.9, 2_810.0) - 1_902.3).abs() < 0.1);
        assert!((freezing_altitude(p(), 8.5, 2_810.0) - 4_117.7).abs() < 0.1);
    }

    /// Environment Canada's wind chill table (rounded to the degree).
    #[test]
    fn wind_chill_matches_the_jag_ti_table() {
        for (t, v, table) in [
            (-10.0, 20.0, -18.0),
            (-20.0, 30.0, -33.0),
            (0.0, 10.0, -3.0),
            (5.0, 40.0, -1.0),
            (-30.0, 50.0, -49.0),
            (-15.0, 5.0, -19.0),
        ] {
            let w = wind_chill_index(t, v);
            assert!(
                (w - table).abs() <= 0.5,
                "{t} °C, {v} km/h: {w:.2} vs {table}"
            );
        }
        // Mock-up: 2 °C, 25 km/h → about −3 °C.
        assert!((wind_chill_index(2.0, 25.0) - (-3.3)).abs() < 0.1);
    }

    #[test]
    fn wind_chill_shown_only_in_its_domain() {
        assert!(wind_chill(p(), 10.0, 4.8).is_some());
        assert!(wind_chill(p(), 10.1, 30.0).is_none());
        assert!(wind_chill(p(), -5.0, 4.7).is_none());
        assert!(wind_chill(p(), 25.0, 50.0).is_none());
        assert_eq!(
            wind_chill(p(), -10.0, 20.0),
            Some(wind_chill_index(-10.0, 20.0))
        );
    }

    #[test]
    fn apparent_temperature_steadman() {
        // 30 °C, 50 %, still air: e = 21,2 hPa → AT ≈ 33,0 °C.
        let e = vapour_pressure_hpa(30.0, 50.0);
        assert!((e - 21.2).abs() < 0.1, "{e}");
        assert!((apparent_temperature(30.0, 50.0, 0.0) - 33.0).abs() < 0.05);
        // Wind lowers it by 0,70 °C per m/s.
        let calm = apparent_temperature(25.0, 40.0, 0.0);
        let windy = apparent_temperature(25.0, 40.0, 5.0);
        assert!((calm - windy - 3.5).abs() < 1e-9);
        // Humidity raises it.
        assert!(apparent_temperature(25.0, 80.0, 1.0) > apparent_temperature(25.0, 20.0, 1.0));
    }

    #[test]
    fn heat_drift_neutral_band_then_monotonic() {
        for at in [-30.0, 0.0, 10.0, 14.9, 15.0] {
            assert_eq!(heat_drift_scale(p(), at), 1.0, "{at}");
        }
        assert!((heat_drift_scale(p(), 22.5) - 1.5).abs() < 1e-12);
        assert!((heat_drift_scale(p(), 30.0) - 2.0).abs() < 1e-12);
        assert_eq!(heat_drift_scale(p(), 60.0), 3.0);
        assert_eq!(heat_drift_scale(p(), f64::NAN), 1.0);
        let mut last = 1.0;
        for k in 0..200 {
            let s = heat_drift_scale(p(), 10.0 + f64::from(k) * 0.2);
            assert!(s >= last);
            last = s;
        }
        // Wind lowers it through AT.
        let calm = heat_drift_scale(p(), apparent_temperature(28.0, 40.0, 0.5));
        let windy = heat_drift_scale(p(), apparent_temperature(28.0, 40.0, 6.0));
        assert!(windy < calm && windy >= 1.0, "{calm} vs {windy}");
    }

    #[test]
    fn compass_points_and_wind_vector() {
        assert_eq!(compass_fr(0.0), "N");
        assert_eq!(compass_fr(359.0), "N");
        assert_eq!(compass_fr(22.4), "N");
        assert_eq!(compass_fr(22.5), "NE");
        assert_eq!(compass_fr(90.0), "E");
        assert_eq!(compass_fr(185.0), "S");
        assert_eq!(compass_fr(225.0), "SO");
        assert_eq!(compass_fr(270.0), "O");
        assert_eq!(compass_fr(315.0), "NO");
        assert_eq!(compass_fr(-90.0), "O");
        // A north wind blows toward the south.
        let v = wind_toward(0.0);
        assert!(v[0].abs() < 1e-12 && (v[1] + 1.0).abs() < 1e-12);
        // A west wind (270°) blows toward the east.
        let v = wind_toward(270.0);
        assert!((v[0] - 1.0).abs() < 1e-12 && v[1].abs() < 1e-12);
        assert!((kmh_to_mps(36.0) - 10.0).abs() < 1e-12);
    }
}
