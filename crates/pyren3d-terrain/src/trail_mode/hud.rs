//! Texts of the Trail dock and pills, in French typography, and the
//! remembered settings.

use serde::{Deserialize, Serialize};

use super::keys::SubMode;
use super::spec::*;
use crate::peaks::format_metres;

/// Chronometer « 1:12:30 » (hours not padded, « 0:28:14 » under an hour).
pub fn format_chrono(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}:{:02}", s / 3_600, (s / 60) % 60, s % 60)
}

/// Same, « ≈ » in front for an estimated pace.
pub fn format_time(seconds: f64, estimated: bool) -> String {
    let base = format_chrono(seconds);
    if estimated {
        format!("≈\u{a0}{base}")
    } else {
        base
    }
}

/// Pace « 9′45″/km »; « —′——″/km » when standing.
pub fn format_pace(seconds_per_km: Option<f64>) -> String {
    match seconds_per_km {
        Some(p) if p.is_finite() && p < 99.0 * 60.0 => {
            let s = p.round() as u64;
            format!("{}′{:02}″/km", s / 60, s % 60)
        }
        _ => "—′——″/km".to_string(),
    }
}

/// Signed slope « +14° », « −3° », « 0° ».
pub fn format_slope(deg: f64) -> String {
    let d = deg.round() as i64;
    match d {
        0 => "0°".to_string(),
        d if d > 0 => format!("+{d}°"),
        d => format!("−{}°", -d),
    }
}

/// « 5,4 km/h ».
pub fn format_speed_kmh(mps: f64) -> String {
    format!("{:.1}\u{202f}km/h", mps.max(0.0) * 3.6).replace('.', ",")
}

/// « 8,4 km », or « 850 m » under a kilometre.
pub fn format_km(metres: f64) -> String {
    if metres < 1_000.0 {
        format!("{:.0}\u{202f}m", metres.max(0.0))
    } else {
        format!("{:.1}\u{202f}km", metres / 1_000.0).replace('.', ",")
    }
}

/// « 8,4 / 17,9 km ».
pub fn format_progress(done_m: f64, total_m: f64) -> String {
    let km = |m: f64| format!("{:.1}", m.max(0.0) / 1_000.0).replace('.', ",");
    format!("{} / {}\u{202f}km", km(done_m), km(total_m))
}

/// Altitude or D+ « 2 874 m ».
pub fn format_alt(metres: f64) -> String {
    format_metres(metres.round())
}

/// Multiplier « 0,5× », « 4× ».
pub fn format_multiplier(m: f64) -> String {
    if m.fract() == 0.0 {
        format!("{m:.0}×")
    } else {
        format!("{m}×").replace('.', ",")
    }
}

/// « Arrêt de 18 min · accéléré ».
pub fn stop_message(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round().max(1.0);
    if minutes >= 60.0 {
        let h = (minutes / 60.0).floor();
        let m = minutes - h * 60.0;
        format!("Arrêt de {h:.0} h {m:02.0} · accéléré")
    } else {
        format!("Arrêt de {minutes:.0} min · accéléré")
    }
}

/// « Signal GPS interrompu (340 m) ».
pub fn gap_message(metres: f64) -> String {
    format!("Signal GPS interrompu ({})", format_km(metres))
}

pub const OUTSIDE_MESSAGE: &str = "Hors de la zone couverte";
pub const ESTIMATED_LABEL: &str = "Allure estimée (sans horodatage)";
pub const NO_TRACK_MESSAGE: &str =
    "Aucune trace affichée : Course libre. Affichez ou importez une trace (T) pour le Rejeu.";
pub const SUN_MESSAGE: &str = "Soleil : heure de la trace";
pub const RUNNER_CREDIT: &str = "Coureur : Quaternius (CC0)";

/// « Arrivée · 4:05:12 ».
pub fn arrival_message(seconds: f64, estimated: bool) -> String {
    format!("Arrivée · {}", format_time(seconds, estimated))
}

/// « Photo · 10 h 42 ».
pub fn photo_message(hour: u32, minute: u32) -> String {
    format!("Photo · {}", crate::sun::format_hour_minute(hour, minute))
}

/// Remembered locally, like the Habillage: sub-mode, multiplier, snapping
/// and camera distance.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrailPrefs {
    #[serde(rename = "sousMode")]
    pub sub_mode: SubModeKey,
    #[serde(rename = "multiplicateur")]
    pub multiplier_index: usize,
    #[serde(rename = "accrochage")]
    pub snap: bool,
    #[serde(rename = "distance")]
    pub camera_distance_m: Option<f64>,
}

/// A sub-mode key held by value (« rejeu », « libre » or « realiste »).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubModeKey {
    Rejeu,
    Libre,
    Realiste,
}

pub const PREFS_STORAGE_KEY: &str = "pyrenees3d.trail";

impl Default for TrailPrefs {
    fn default() -> Self {
        Self {
            sub_mode: SubModeKey::Rejeu,
            multiplier_index: DEFAULT_MULTIPLIER_INDEX,
            snap: true,
            camera_distance_m: None,
        }
    }
}

impl TrailPrefs {
    pub fn sub_mode(&self) -> SubMode {
        match self.sub_mode {
            SubModeKey::Rejeu => SubMode::Replay,
            SubModeKey::Libre => SubMode::FreeRun,
            SubModeKey::Realiste => SubMode::Realistic,
        }
    }

    pub fn set_sub_mode(&mut self, sub: SubMode) {
        self.sub_mode = match sub {
            SubMode::Replay => SubModeKey::Rejeu,
            SubMode::FreeRun => SubModeKey::Libre,
            SubMode::Realistic => SubModeKey::Realiste,
        };
    }

    /// Reads the stored JSON; anything odd falls back to the defaults.
    pub fn parse(text: Option<&str>) -> Self {
        let mut prefs: TrailPrefs = text
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        prefs.multiplier_index = prefs.multiplier_index.min(MULTIPLIERS.len() - 1);
        prefs.camera_distance_m = prefs
            .camera_distance_m
            .filter(|d| d.is_finite())
            .map(super::camera::clamp_distance);
        prefs
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format_chrono(4_350.0), "1:12:30");
        assert_eq!(format_chrono(1_694.0), "0:28:14");
        assert_eq!(format_time(14_712.0, true), "≈\u{a0}4:05:12");
        assert_eq!(format_pace(Some(585.0)), "9′45″/km");
        assert_eq!(format_pace(None), "—′——″/km");
        assert_eq!(format_slope(14.2), "+14°");
        assert_eq!(format_slope(-3.4), "−3°");
        assert_eq!(format_slope(0.3), "0°");
        assert_eq!(format_speed_kmh(1.51), "5,4\u{202f}km/h");
        assert_eq!(format_speed_kmh(0.0), "0,0\u{202f}km/h");
        assert_eq!(format_progress(8_400.0, 17_900.0), "8,4 / 17,9\u{202f}km");
        assert_eq!(format_km(2_350.0), "2,4\u{202f}km");
        assert_eq!(format_multiplier(0.5), "0,5×");
        assert_eq!(format_multiplier(64.0), "64×");
        assert_eq!(stop_message(18.0 * 60.0), "Arrêt de 18 min · accéléré");
        assert_eq!(gap_message(340.0), "Signal GPS interrompu (340\u{202f}m)");
        assert_eq!(arrival_message(14_712.0, false), "Arrivée · 4:05:12");
        assert_eq!(photo_message(10, 42), "Photo · 10 h 42");
    }

    #[test]
    fn prefs_round_trip_and_defaults() {
        let mut p = TrailPrefs::default();
        assert_eq!(p.sub_mode(), SubMode::Replay);
        p.set_sub_mode(SubMode::FreeRun);
        p.multiplier_index = 5;
        p.snap = false;
        p.camera_distance_m = Some(9.5);
        let back = TrailPrefs::parse(Some(&p.to_json()));
        assert_eq!(back, p);
        assert_eq!(TrailPrefs::parse(None), TrailPrefs::default());
        assert_eq!(TrailPrefs::parse(Some("garbage")), TrailPrefs::default());
        let odd = TrailPrefs::parse(Some(
            r#"{"sousMode":"libre","multiplicateur":99,"accrochage":true,"distance":40}"#,
        ));
        assert_eq!(odd.multiplier_index, MULTIPLIERS.len() - 1);
        assert_eq!(odd.camera_distance_m, Some(15.0));
        p.set_sub_mode(SubMode::Realistic);
        assert!(p.to_json().contains(r#""sousMode":"realiste""#));
        assert_eq!(
            TrailPrefs::parse(Some(&p.to_json())).sub_mode(),
            SubMode::Realistic
        );
    }
}
