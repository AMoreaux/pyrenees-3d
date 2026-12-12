//! `modele-physio.v1.json`: every constant of the model, published or
//! designer hypothesis, in one file that can be recalibrated without code.
//! Embedded with `include_str!` and parsed once with serde.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The embedded parameters file, verbatim.
pub const PARAMS_JSON: &str = include_str!("modele-physio.v1.json");

/// Polynomial coefficients, highest degree first (`a5 … a0`).
pub type Poly5 = [f64; 6];

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Minetti {
    /// Running, Cr(i) (Minetti et al. 2002, eq. 1).
    pub run: Poly5,
    /// Walking, Cw(i) (eq. 2).
    pub walk: Poly5,
    /// Published domain of the slope `i`, fraction.
    pub domain: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Altitude {
    /// Relative VO2max loss per 1 000 m (Wehrlin and Hallén 2006).
    pub decline_per_1000_m: f64,
    /// Above this the decline is extrapolated (flagged).
    pub validated_max_m: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Gait {
    /// Walk when the walking speed is at most this, m/s.
    pub walk_max_mps: f64,
    /// ± band around it, m/s.
    pub hysteresis_mps: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Technicity {
    /// `T1` … `T6` → multiplier of the cost.
    pub sac: BTreeMap<String, f64>,
    pub unrated: f64,
    pub off_trail: f64,
    /// `gravel`, `rock`, `scree`, `snow`, `glacier` → added to the multiplier.
    pub surface: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Crossover {
    /// Share of VO2max (at altitude), increasing.
    pub anchors_vo2max: Vec<f64>,
    /// Share of the energy from carbohydrates at each anchor.
    pub f_cho: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Presets {
    pub low: f64,
    pub normal: f64,
    pub high: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Glycogen {
    pub presets_g: Presets,
    pub carb_energy_kj_per_g: f64,
    pub crossover: Crossover,
    /// Below this share of G₀ the intensity cap starts to fall.
    pub low_reserve_from: f64,
    /// The cap at 0 %, share of VO2R.
    pub low_reserve_cap_vo2r: f64,
    /// « Ravitaillement nécessaire » below this share of G₀.
    pub refuel_at: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Drift {
    pub delay_s: f64,
    /// Relative HR increase per 100 min after the delay.
    pub per_100_min: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Souffle {
    pub drain_above_vo2r: f64,
    /// Time to empty at 100 % VO2R at sea level, s.
    pub full_effort_s: f64,
    /// Relative reduction of that time per 1 000 m.
    pub reduction_per_1000_m: f64,
    /// Once empty, the gauge must refill to this share before the
    /// intensity is free again.
    pub release_at: f64,
    /// Empty to full below the drain threshold, s.
    pub refill_s: f64,
}

/// US-28 « Alimentation »: the gut pool, its availability caps and the
/// reminder (sources and status in `notes`, `alimentation_*`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Alimentation {
    /// A portion becomes available this long after it is eaten, s.
    pub delai_absorption_s: f64,
    /// Availability cap, g/h (glucose, or any portion before the threshold).
    pub plafond_glucose_g_h: f64,
    /// Cap with glucose + fructose once the session lasted `seuil_multi_h`.
    pub plafond_multi_g_h: f64,
    pub seuil_multi_h: f64,
    /// Published landmark shown in the Sac, g/h `[min, max]`.
    pub repere_g_h: [f64; 2],
    /// Reminder after this much session time without carbohydrates, s.
    pub rappel_s: f64,
}

/// A piecewise-linear shape: `x` increasing, one `forme` value per anchor,
/// constant beyond the ends.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShapeT {
    pub temperatures_c: Vec<f64>,
    pub forme: Vec<f64>,
    pub plancher: f64,
    pub plafond: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShapeI {
    pub vo2r: Vec<f64>,
    pub forme: Vec<f64>,
    /// Lowest `g_I` (standing: residual sweat).
    pub plancher_repos: f64,
    pub plafond: f64,
}

/// US-29 « Hydratation »: sweat factors, drift interpolation, dehydration
/// cap, game constants (status and sources in `notes`, `hydratation_*`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Hydratation {
    /// Sweat rate without a measured one, L/h (PO 6.10, « à mesurer »).
    pub taux_defaut_l_h: f64,
    /// Measurement conditions assumed without typed ones.
    pub temperature_reference_defaut_c: f64,
    pub zone_reference_defaut: u8,
    pub g_t: ShapeT,
    pub g_i: ShapeI,
    /// US-31 hook (clothing): 1 in v1.
    pub g_v: f64,
    /// Hamilton et al. 1991: drift per 100 min with full replacement…
    pub d_ref_remplacement: f64,
    /// …and with nothing drunk.
    pub d_ref_sans_boisson: f64,
    /// Body-mass loss beyond which the intensity cap falls (share).
    pub seuil_deshydratation: f64,
    /// Cap lost per extra point (1 % of body mass), share of VO2R.
    pub plafond_par_point_vo2r: f64,
    pub gorgee_ml: f64,
    pub remplissage_s_par_contenant: f64,
    /// Water points shown within this distance in the Réaliste, m.
    pub visible_m: f64,
    /// « Remplir » (and the Découvrir filter) within this distance, m.
    pub remplir_m: f64,
}

/// The whole file.
/// US-31 « Vêtements »: the clothing defaults and the thermal-balance
/// hypotheses (see `physio::thermique`). The ISO 11079 constants of the IREQ
/// heat balance are published and live in the code.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Vetements {
    /// Default clo per layer type key (hypothesis, ASHRAE values, to check
    /// against ISO 9920).
    pub clo_defaut: BTreeMap<String, f64>,
    pub taille_hypothese_m: f64,
    pub vent_hauteur_corps: f64,
    pub v_ar_min_mps: f64,
    pub v_ar_max_mps: f64,
    pub marche_max_mps: f64,
    pub domaine_t_max_c: f64,
    pub mouillage_perte: f64,
    pub mouillage_seuil_mm_h: f64,
    pub souffle_recharge_froid: f64,
    pub chaud_plancher_neutre_clo: f64,
    pub g_v_pente_par_clo: f64,
    pub g_v_max: f64,
    pub maintien_s: f64,
    pub changement_s: f64,
    pub rappel_froid_s: f64,
}

/// US-32 « Sortie, autoplay »: the fixed step, the accumulator, the
/// autoplay and its policies, the bilan's keep threshold (designer
/// hypotheses, `notes.sortie_*`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Sortie {
    pub pas_s: f64,
    pub seuil_mouvement_mps: f64,
    pub image_max_s: f64,
    pub pas_max_par_image: u32,
    pub repli_retard_s: f64,
    pub multiplicateurs: Vec<f64>,
    pub multiplicateur_defaut: f64,
    pub raccrochage_m: f64,
    pub reechantillonnage_m: f64,
    pub lissage_pente_m: f64,
    pub pente_hors_modele_deg: f64,
    pub liaison_max_m: f64,
    pub boire_toutes_s: f64,
    pub couches_maintien_s: f64,
    pub souffle_vidanges: u32,
    pub souffle_fenetre_s: f64,
    pub lumiere_figee_avant_coucher_s: f64,
    pub conservation_mouvement_s: f64,
    pub conservation_m: f64,
    pub avertissement_fermeture_s: f64,
    pub serie_max_points: usize,
    pub pastilles_groupees_des: f64,
}

/// US-32 « Fantôme (GPX) »: slope classes and the longest ghost.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Fantome {
    pub seuil_pente: f64,
    pub duree_max_s: f64,
}

/// US-34 « Matériel d'alpinisme »: thresholds on the steepest terrain
/// slope θ, maluses, speed caps, gestures and hysteresis. Every value is a
/// named designer hypothesis (`notes.materiel_*`), recalibrable; no
/// published constant. Bâtons: mass only (PO 34.1 A), `facteur_cout`
/// neutral and unused.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Materiel {
    pub masses_defaut_kg: MaterielMasses,
    pub masse_max_kg: f64,
    pub seuils: MaterielSeuils,
    pub sans: MaterielCap,
    pub crampons: MaterielCrampons,
    pub precaire: MaterielPrecaire,
    pub batons: MaterielBatons,
    pub gestes_s: MaterielGestes,
    pub hysteresis: MaterielHysteresis,
    pub approche_m: f64,
    pub theta_lissage_m: f64,
    pub neve_seuil_probabilite: f64,
    pub gel_t_max_c: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielMasses {
    pub crampons: f64,
    pub piolet: f64,
    pub batons: f64,
}

/// One row of the impact matrix (degrees of θ, malus added to `m_tech`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielRow {
    pub ralenti_deg: f64,
    pub crampons_deg: f64,
    pub piolet_deg: f64,
    pub malus: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielSeuils {
    pub neige: MaterielRow,
    pub gele: MaterielRow,
    pub glacier: MaterielRow,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielCap {
    pub v_max_mps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielCrampons {
    pub v_max_mps: f64,
    pub hors_neige: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielPrecaire {
    pub malus: f64,
    pub v_max_mps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielBatons {
    /// PO 34.1 A: 1,0, neutral, read by nothing.
    pub facteur_cout: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielGestes {
    pub chausser: f64,
    pub dechausser: f64,
    pub piolet: f64,
    pub batons: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MaterielHysteresis {
    pub sans_besoin_m: f64,
    pub sans_exigence_m: f64,
}

/// US-36 « Ravitaillement aux refuges »: radius and hysteresis, markers,
/// stops, the autoplay's water threshold, the source pointer and the
/// service hours. Every value is a named designer hypothesis
/// (`notes.refuges_*`); the 20 s per container is the US-32 value
/// (`hydratation.remplissage_s_par_contenant`), not repeated here.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Refuges {
    pub rayon_m: f64,
    pub hysteresis_m: f64,
    pub visible_m: f64,
    pub acces_eau_s: f64,
    pub ravitaillement_s: f64,
    pub seuil_eau_autoplay: f64,
    pub source_proche_m: f64,
    pub service_debut_h: u32,
    pub service_fin_h: u32,
}

/// US-37 « Destination au clic »: click threshold, off-trail approach,
/// waypoints, ETA refresh and the choice view. Every value is a named
/// designer hypothesis (`notes.destination_*`), recalibrable; the 50° and
/// 50 m of the US-22, the 30 m raccrochage, 15 m and 20 s per flask and the
/// 24 h are read where they are defined, never repeated here.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Destination {
    pub seuil_clic_px: f64,
    pub candidats: usize,
    pub rayon_hors_sentier_m: f64,
    pub m_tech_hors_sentier: f64,
    pub etapes_max: usize,
    pub penalite_deja_parcouru: f64,
    pub recalcul_eta_s: f64,
    pub vue_choix_hauteur_m: f64,
    pub vue_choix_inclinaison_deg: f64,
}

/// US-37 « Panneau d'actions »: game parameters (`notes.actions_*`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Actions {
    pub boire_min_ml: f64,
}

/// US-33 « Passe UX globale »: the discovery's designer hypotheses
/// (`notes.decouverte_*`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Decouverte {
    /// Car parks closer than this are one start, metres (150 to 250).
    pub fusion_parkings_m: f64,
}

impl Decouverte {
    /// The admitted range of `fusion_parkings_m`, metres.
    pub const FUSION_RANGE_M: (f64, f64) = (150.0, 250.0);

    /// `fusion_parkings_m` kept in its admitted range.
    pub fn fusion_m(&self) -> f64 {
        self.fusion_parkings_m
            .clamp(Self::FUSION_RANGE_M.0, Self::FUSION_RANGE_M.1)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Params {
    pub name: String,
    pub version: u32,
    pub minetti: Minetti,
    pub o2_energy_kj_per_l: f64,
    pub vo2_rest_ml_kg_min: f64,
    pub altitude: Altitude,
    pub gait: Gait,
    pub descent_cap_mps: f64,
    /// Lower bounds of Z1 … Z5 and the top of Z5, share of the HR reserve.
    pub zones_fcr: [f64; 6],
    pub threshold_bounds_fcr: [f64; 2],
    /// Reference intensity: the middle of this zone.
    pub reference_zone: usize,
    pub technicity: Technicity,
    pub glycogen: Glycogen,
    pub drift: Drift,
    pub souffle: Souffle,
    pub recovery_s: f64,
    pub alimentation: Alimentation,
    pub hydratation: Hydratation,
    /// US-31: clothing and thermal balance.
    pub vetements: Vetements,
    /// US-32: the run, the autoplay and the bilan.
    pub sortie: Sortie,
    /// US-32: the ghost (GPX).
    pub fantome: Fantome,
    /// US-34: technical gear (crampons, piolet, bâtons).
    pub materiel: Materiel,
    /// US-36: resupply at the refuges (designer hypotheses).
    pub refuges: Refuges,
    /// US-37: destination by click (designer hypotheses).
    pub destination: Destination,
    /// US-37: the action panel (game parameters).
    pub actions: Actions,
    /// US-33: the discovery (car parks merged into one start).
    pub decouverte: Decouverte,
    /// Status and source of each group (published or hypothesis).
    pub notes: BTreeMap<String, String>,
}

impl Params {
    /// Parses a parameters file.
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("modele-physio : {e}"))
    }

    /// Short fingerprint of the embedded file (« rév. » of the ghost's
    /// description): FNV-1a 64 of its bytes, first 7 hex digits.
    pub fn revision() -> &'static str {
        static REV: OnceLock<String> = OnceLock::new();
        REV.get_or_init(|| {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for b in PARAMS_JSON.bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            format!("{h:016x}")[..7].to_string()
        })
    }

    /// The embedded v1 file, parsed once.
    pub fn v1() -> &'static Params {
        static PARAMS: OnceLock<Params> = OnceLock::new();
        PARAMS.get_or_init(|| Params::parse(PARAMS_JSON).expect("modele-physio.v1.json"))
    }

    /// Share of VO2R in the middle of zone `zone` (1 … 5).
    pub fn zone_middle(&self, zone: usize) -> f64 {
        let z = zone.clamp(1, 5);
        0.5 * (self.zones_fcr[z - 1] + self.zones_fcr[z])
    }

    /// The reference intensity (middle of Z2: 0.65 VO2R).
    pub fn reference_intensity(&self) -> f64 {
        self.zone_middle(self.reference_zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_file_parses_and_matches_the_documented_values() {
        let p = Params::v1();
        assert_eq!(p.name, "modele-physio");
        assert_eq!(p.version, 1);
        // US-33 (P0-1): 200 m, inside the admitted 150–250 m.
        assert_eq!(p.decouverte.fusion_parkings_m, 200.0);
        assert_eq!(p.decouverte.fusion_m(), 200.0);
        assert!(p.notes.contains_key("decouverte_parkings"));
        let mut d = p.decouverte;
        d.fusion_parkings_m = 400.0;
        assert_eq!(d.fusion_m(), 250.0);
        d.fusion_parkings_m = 20.0;
        assert_eq!(d.fusion_m(), 150.0);
        assert_eq!(p.minetti.run, [155.4, -30.4, -43.3, 46.3, 19.5, 3.6]);
        assert_eq!(p.minetti.walk, [280.5, -58.7, -76.8, 51.9, 19.6, 2.5]);
        assert_eq!(p.minetti.domain, [-0.45, 0.45]);
        assert_eq!(p.o2_energy_kj_per_l, 20.9);
        assert_eq!(p.vo2_rest_ml_kg_min, 3.5);
        assert_eq!(p.altitude.decline_per_1000_m, 0.063);
        assert_eq!(p.altitude.validated_max_m, 2_800.0);
        assert_eq!(p.gait.walk_max_mps, 2.0);
        assert_eq!(p.gait.hysteresis_mps, 0.1);
        assert_eq!(p.descent_cap_mps, 5.0);
        assert_eq!(p.zones_fcr, [0.5, 0.6, 0.7, 0.8, 0.9, 1.0]);
        let sac = |k: &str| p.technicity.sac[k];
        assert_eq!(
            [
                sac("T1"),
                sac("T2"),
                sac("T3"),
                sac("T4"),
                sac("T5"),
                sac("T6")
            ],
            [1.0, 1.0, 1.1, 1.25, 1.4, 1.4]
        );
        let surf = |k: &str| p.technicity.surface[k];
        assert_eq!(
            [
                surf("gravel"),
                surf("rock"),
                surf("scree"),
                surf("snow"),
                surf("glacier")
            ],
            [0.03, 0.05, 0.1, 0.15, 0.2]
        );
        let g = &p.glycogen;
        assert_eq!(
            (g.presets_g.low, g.presets_g.normal, g.presets_g.high),
            (293.0, 540.0, 639.0)
        );
        assert_eq!(g.carb_energy_kj_per_g, 17.0);
        assert_eq!(g.low_reserve_from, 0.25);
        assert_eq!(g.low_reserve_cap_vo2r, 0.5);
        assert_eq!(
            g.crossover.anchors_vo2max.len(),
            g.crossover.f_cho.len(),
            "one share per anchor"
        );
        assert!(g.crossover.anchors_vo2max.windows(2).all(|w| w[0] < w[1]));
        assert_eq!((p.drift.delay_s, p.drift.per_100_min), (900.0, 0.05));
        assert_eq!(p.souffle.drain_above_vo2r, 0.85);
        assert_eq!(p.souffle.full_effort_s, 360.0);
        assert_eq!(p.souffle.reduction_per_1000_m, 0.145);
        assert_eq!(p.souffle.release_at, 0.3);
        assert_eq!(p.recovery_s, 60.0);
        assert!((p.reference_intensity() - 0.65).abs() < 1e-12);
    }

    #[test]
    fn every_unpublished_group_is_a_named_hypothesis() {
        let notes = &Params::v1().notes;
        for key in [
            "minetti_out_of_domain",
            "gait",
            "descent_cap_mps",
            "threshold_bounds_fcr",
            "reference_zone",
            "technicity",
            "crossover",
            "low_reserve",
            "refuel_at",
            "drift",
            "souffle",
            "recovery_s",
        ] {
            assert!(
                notes.get(key).is_some_and(|n| n.contains("Hypothèse")),
                "{key} must be documented as a hypothesis"
            );
        }
        for key in [
            "minetti",
            "o2_energy_kj_per_l",
            "altitude",
            "carb_energy_kj_per_g",
        ] {
            assert!(
                notes.get(key).is_some_and(|n| n.contains("Publiée")),
                "{key}"
            );
        }
        assert!(notes["crossover"].contains("à confirmer"));
        assert!(notes["crossover"].contains("Brooks et Mercier 1994"));
        assert!(notes["crossover"].contains("Romijn et al. 1993"));
    }

    #[test]
    fn alimentation_parameters_and_their_sources() {
        let a = &Params::v1().alimentation;
        assert_eq!(a.delai_absorption_s, 900.0);
        assert_eq!(a.plafond_glucose_g_h, 60.0);
        assert_eq!(a.plafond_multi_g_h, 90.0);
        assert_eq!(a.seuil_multi_h, 2.5);
        assert_eq!(a.repere_g_h, [30.0, 60.0]);
        assert_eq!(a.rappel_s, 2_700.0);
        let notes = &Params::v1().notes;
        let reperes = &notes["alimentation_reperes"];
        assert!(reperes.contains("Publiée"));
        assert!(reperes.contains("Jeukendrup 2014"));
        assert!(reperes.contains("Thomas, Erdman et Burke 2016"));
        for key in [
            "alimentation_plafonds",
            "alimentation_delai",
            "alimentation_epargne",
            "alimentation_rappel",
        ] {
            assert!(notes[key].contains("Hypothèse"), "{key}");
        }
        assert!(notes["alimentation_epargne"].contains("hépatique"));
    }

    #[test]
    fn hydratation_parameters_and_their_sources() {
        let h = &Params::v1().hydratation;
        assert_eq!(h.taux_defaut_l_h, 1.0, "PO 6.10");
        assert_eq!(h.temperature_reference_defaut_c, 20.0);
        assert_eq!(h.zone_reference_defaut, 2);
        assert_eq!(h.g_v, 1.0);
        assert_eq!((h.d_ref_remplacement, h.d_ref_sans_boisson), (0.05, 0.10));
        assert_eq!(h.seuil_deshydratation, 0.02);
        assert_eq!(h.plafond_par_point_vo2r, 0.03);
        assert_eq!(h.gorgee_ml, 150.0);
        assert_eq!(h.remplissage_s_par_contenant, 20.0);
        assert_eq!((h.visible_m, h.remplir_m), (500.0, 15.0));
        assert_eq!(h.g_t.temperatures_c.len(), h.g_t.forme.len());
        assert_eq!(h.g_i.vo2r.len(), h.g_i.forme.len());
        assert!(h.g_t.temperatures_c.windows(2).all(|w| w[0] < w[1]));
        assert!(h.g_t.forme.windows(2).all(|w| w[0] <= w[1]), "monotone");
        assert!(h.g_i.vo2r.windows(2).all(|w| w[0] < w[1]));
        assert!(h.g_i.forme.windows(2).all(|w| w[0] <= w[1]), "monotone");
        let notes = &Params::v1().notes;
        assert!(notes["hydratation_taux"].contains("Sawka et al. 2007"));
        assert!(notes["hydratation_taux"].contains("6.10"));
        assert!(notes["hydratation_taux"].contains("ISO 7933"));
        assert!(notes["hydratation_derive"].contains("Hamilton et al. 1991"));
        assert!(notes["hydratation_derive"].contains("Montain et Coyle 1992"));
        assert!(notes["hydratation_plafond"].contains("Cheuvront et Kenefick 2014"));
        for key in [
            "hydratation_reference",
            "hydratation_g_t",
            "hydratation_g_i",
            "hydratation_g_v",
            "hydratation_bilan",
            "hydratation_derive",
            "hydratation_plafond",
            "hydratation_gorgee",
            "hydratation_remplissage",
            "hydratation_points",
        ] {
            assert!(notes[key].contains("Hypothèse"), "{key}");
        }
        assert!(notes["hydratation_bilan"].contains("hyponatrémie"));
    }

    /// US-31: the clothing parameters, each a named hypothesis with its
    /// source.
    #[test]
    fn vetements_parameters_and_their_sources() {
        let v = &Params::v1().vetements;
        let clo = |k: &str| v.clo_defaut[k];
        assert_eq!(
            [
                clo("maillot_court"),
                clo("maillot_long"),
                clo("short"),
                clo("collant"),
                clo("pantalon"),
                clo("polaire"),
                clo("veste"),
                clo("veste_isolante"),
            ],
            [0.08, 0.20, 0.06, 0.15, 0.15, 0.25, 0.36, 0.44]
        );
        assert_eq!(v.souffle_recharge_froid, 0.30, "page US-31: 30 % slower");
        assert_eq!(v.changement_s, 30.0, "page US-31: 30 s");
        assert_eq!(v.domaine_t_max_c, 10.0, "ISO 11079 domain");
        assert_eq!(v.taille_hypothese_m, 1.75);
        assert_eq!(v.vent_hauteur_corps, 0.67);
        assert_eq!((v.v_ar_min_mps, v.v_ar_max_mps), (0.4, 10.0));
        assert_eq!(v.mouillage_perte, 0.5);
        assert_eq!((v.g_v_pente_par_clo, v.g_v_max), (0.5, 1.5));
        assert_eq!((v.maintien_s, v.rappel_froid_s), (30.0, 600.0));
        let notes = &Params::v1().notes;
        assert!(notes["vetements_clo"].contains("ASHRAE"));
        assert!(notes["vetements_clo"].contains("à vérifier contre l'ISO 9920"));
        assert!(notes["vetements_ireq"].contains("ISO 11079"));
        assert!(notes["vetements_surface"].contains("Du Bois"));
        for key in [
            "vetements_clo",
            "vetements_somme",
            "vetements_surface",
            "vetements_vent",
            "vetements_mouillage",
            "vetements_etat",
            "vetements_effets",
            "vetements_changement",
        ] {
            assert!(notes[key].contains("Hypothèse"), "{key}");
        }
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(Params::parse("{}").is_err());
        assert!(Params::parse("nope").is_err());
    }
}
