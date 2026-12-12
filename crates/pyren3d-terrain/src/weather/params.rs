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

/// US-35 « Météo évolutive » (all named designer hypotheses except the
/// Koschmieder constant, see `notes.evolution`, `notes.visibilite`,
/// `notes.koschmieder`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Evolution {
    /// Forecast hours asked per cell, and past hours.
    pub prevision_h: u32,
    pub passe_h: u32,
    /// Start window from now, h; longest run, h.
    pub fenetre_depart_h: f64,
    pub sortie_max_h: f64,
    pub phase: Phase,
    pub sol: Sol,
    pub neige_fraiche: NeigeFraiche,
    /// A precipitation « en cours » from this rate, mm/h.
    pub precipitation_min_mm_h: f64,
    pub tendance: Tendance,
    pub orage: Orage,
    pub scene: Scene,
    pub visibilite: Visibilite,
}

/// Snow at or below `neige_max_c`, rain at or above `pluie_min_c`, a
/// linear mix between them.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Phase {
    pub neige_max_c: f64,
    pub pluie_min_c: f64,
}

/// Soil humidity H (0 … 1).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Sol {
    /// Liquid water that saturates the ground, mm (H += mm / this).
    pub mm_saturation: f64,
    /// Drying time constant above `chaud_au_dessus_c`, h.
    pub sechage_chaud_h: f64,
    pub chaud_au_dessus_c: f64,
    /// Between `sans_sechage_max_c` and `chaud_au_dessus_c`, h.
    pub sechage_frais_h: f64,
    /// No drying at or below this temperature (the water freezes).
    pub sans_sechage_max_c: f64,
    /// « Sol mouillé » from this H.
    pub mouille_des: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct NeigeFraiche {
    /// Snow-phase water over the window, mm.
    pub min_mm: f64,
    pub fenetre_h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Tendance {
    pub fenetre_min: u32,
    pub vent_hausse_kmh: f64,
    pub seuil_t_c: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Orage {
    pub codes: Vec<u16>,
    pub preavis_min: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Scene {
    /// Koschmieder: V = koschmieder / σ (2 % contrast).
    pub koschmieder: f64,
    /// Largest change of the particle density per real second (share of
    /// the budget).
    pub particules_variation_par_s: f64,
    pub eclair_periode_min_s: f64,
    pub eclair_duree_ms: f64,
    /// Wet ground at H = 1: albedo × (1 − this), and gloss.
    pub sol_mouille_assombrissement: f64,
    pub sol_mouille_brillance: f64,
}

/// Fallback visibility when the source has none, m.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Visibilite {
    pub degagee_m: f64,
    pub dans_nuage_m: f64,
    pub dans_nuage_hr_min: f64,
    pub dans_nuage_nebulosite_min: f64,
    pub pluie_m_a_1mm: f64,
    pub pluie_exposant: f64,
    pub neige_m_a_1mm: f64,
    pub neige_exposant: f64,
    pub min_m: f64,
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
    /// US-35.
    pub evolution: Evolution,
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

    /// US-35: the evolution group is a named hypothesis, the page's values.
    #[test]
    fn evolution_values_and_status() {
        let p = MeteoParams::v1();
        let e = &p.evolution;
        assert_eq!((e.prevision_h, e.passe_h), (48, 12));
        assert_eq!((e.fenetre_depart_h, e.sortie_max_h), (24.0, 24.0));
        assert_eq!((e.phase.neige_max_c, e.phase.pluie_min_c), (0.0, 2.0));
        assert_eq!(
            (
                e.sol.sechage_chaud_h,
                e.sol.sechage_frais_h,
                e.sol.mouille_des
            ),
            (3.0, 8.0, 0.5)
        );
        assert_eq!(
            (e.neige_fraiche.min_mm, e.neige_fraiche.fenetre_h),
            (1.0, 6.0)
        );
        assert_eq!(e.orage.codes, [95, 96, 99]);
        assert_eq!(e.orage.preavis_min, 30);
        assert_eq!(e.tendance.vent_hausse_kmh, 15.0);
        assert_eq!(e.scene.koschmieder, 3.912);
        assert_eq!(e.scene.particules_variation_par_s, 0.1);
        assert_eq!(e.scene.eclair_periode_min_s, 8.0);
        assert!(p.notes["evolution"].starts_with("Hypothèse"));
        assert!(p.notes["visibilite"].starts_with("Hypothèse"));
        assert!(p.notes["koschmieder"].starts_with("Publiée"));
    }
}
