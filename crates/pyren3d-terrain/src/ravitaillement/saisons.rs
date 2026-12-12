//! `refuges-saisons.v1.json` (D36-2): the guarding seasons of the US-20
//! refuges and gîte, each line sourced and dated, never invented. Embedded
//! verbatim with `include_str!`, parsed once.
//!
//! **Rules.** `toute_annee`: in season every day. `periodes`: in season
//! inside a period (dates inclusive, Europe/Paris), « Fermé » in a covered
//! year outside every period, « Ouverture non vérifiée » in a year the file
//! does not cover. `enveloppe_approx` (imprecise dates « selon
//! conditions »): « Ouverture non vérifiée » inside the envelope (any
//! year) — never « ouvert » —, « Fermé » outside. No line (or a line of
//! `non_verifies`): « Ouverture non vérifiée ».
//!
//! **Hours (D36-3).** In season, open from 7 h to 21 h (parameters
//! `refuges.service_debut_h` / `service_fin_h`; the file carries the same
//! hypothesis): 21:00:00 is already « Hors horaires · ouvre à 7 h ». An
//! unverified refuge has no hours (its opening is unknown).
//!
//! **Types (D36-1).** A refuge non gardé or a cabane has no water nor food
//! by itself, all year: [`Etat::NonGarde`]. The state depends only on the
//! simulated date and time and on this versioned file (an input of the
//! determinism, like the weather scenario version).

use std::sync::OnceLock;

use serde::Deserialize;

use crate::fantome::tz::{date_fr, paris_civil};
use crate::physio::params::Refuges as RParams;
use crate::refuges::RefugeKind;

/// The embedded file, verbatim.
pub const SAISONS_JSON: &str = include_str!("refuges-saisons.v1.json");
/// Its name, shown with the state (« saison : refuges-saisons.v1.json »).
pub const SAISONS_FILE: &str = "refuges-saisons.v1.json";

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Horaires {
    pub debut: String,
    pub fin: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SourceRef {
    pub url: String,
    pub gestionnaire: String,
    pub citation: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Periode {
    pub debut: String,
    pub fin: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Enveloppe {
    pub debut_mm_jj: String,
    pub fin_mm_jj: String,
}

/// One sourced line.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Ligne {
    pub osm_id: String,
    pub nom: String,
    pub regle: String,
    #[serde(default)]
    pub annees_couvertes: Vec<i32>,
    #[serde(default)]
    pub periodes: Vec<Periode>,
    #[serde(default)]
    pub enveloppe: Option<Enveloppe>,
    pub libelle: String,
    pub sources: Vec<SourceRef>,
    pub consulte_le: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct NonVerifieLigne {
    pub osm_id: String,
    pub nom: String,
    pub raison: String,
}

/// The file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Saisons {
    pub version: u32,
    pub consulte_le: String,
    pub horaires_service: Horaires,
    pub refuges: Vec<Ligne>,
    #[serde(default)]
    pub non_verifies: Vec<NonVerifieLigne>,
}

/// The state of a refuge at a simulated instant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Etat {
    /// In season, within the service hours: open until `jusqu_a_h`.
    Ouvert { jusqu_a_h: u32 },
    /// In season, outside the hours: opens at `ouvre_a_h`.
    HorsHoraires { ouvre_a_h: u32 },
    /// Out of season: « Fermé · gardé {libelle} ».
    Ferme { libelle: String },
    /// No line, a year not covered, or imprecise dates.
    NonVerifie,
    /// Refuge non gardé or cabane (D36-1).
    NonGarde,
}

impl Etat {
    pub fn key(&self) -> &'static str {
        match self {
            Etat::Ouvert { .. } => "ouvert",
            Etat::HorsHoraires { .. } => "hors-horaires",
            Etat::Ferme { .. } => "ferme",
            Etat::NonVerifie => "non-verifie",
            Etat::NonGarde => "non-garde",
        }
    }

    /// Water and food may be taken (open, or unverified: at the player's
    /// risk, like a source without a potability tag).
    pub fn usable(&self) -> bool {
        matches!(self, Etat::Ouvert { .. } | Etat::NonVerifie)
    }

    /// A guarded refuge or gîte that is closed now (season or hours).
    pub fn closed(&self) -> bool {
        matches!(self, Etat::HorsHoraires { .. } | Etat::Ferme { .. })
    }

    /// The state pill: « Gardé · ouvert jusqu'à 21 h », « Hors horaires ·
    /// ouvre à 7 h », « Fermé · gardé du 14 mai au 18 octobre 2026 »,
    /// « Ouverture non vérifiée », « Non gardé ».
    pub fn pill(&self, kind: RefugeKind) -> String {
        match self {
            Etat::Ouvert { jusqu_a_h } => {
                let who = if kind == RefugeKind::Gite {
                    "Gîte"
                } else {
                    "Gardé"
                };
                format!("{who} · ouvert jusqu’à {jusqu_a_h}\u{202f}h")
            }
            Etat::HorsHoraires { ouvre_a_h } => {
                format!("Hors horaires · ouvre à {ouvre_a_h}\u{202f}h")
            }
            Etat::Ferme { libelle } => format!("Fermé · gardé {libelle}"),
            Etat::NonVerifie => "Ouverture non vérifiée".to_string(),
            Etat::NonGarde => kind.type_value().to_string(),
        }
    }
}

/// `YYYY-MM-DD` → `(y, m, d)`.
fn ymd(text: &str) -> Option<(i32, u32, u32)> {
    let mut it = text.split('-');
    let y = it.next()?.parse().ok()?;
    let m = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    Some((y, m, d))
}

/// `MM-DD` → `(m, d)`.
fn md(text: &str) -> Option<(u32, u32)> {
    let mut it = text.split('-');
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

/// `HH:MM` → hour.
fn hour(text: &str) -> Option<u32> {
    text.split(':').next()?.parse().ok()
}

impl Saisons {
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("refuges-saisons : {e}"))
    }

    /// The embedded v1 file, parsed once.
    pub fn v1() -> &'static Saisons {
        static S: OnceLock<Saisons> = OnceLock::new();
        S.get_or_init(|| Saisons::parse(SAISONS_JSON).expect("refuges-saisons.v1.json"))
    }

    pub fn line(&self, osm_id: &str) -> Option<&Ligne> {
        self.refuges.iter().find(|l| l.osm_id == osm_id)
    }

    /// Service hours of the file `(début, fin)`, hours.
    pub fn hours(&self) -> Option<(u32, u32)> {
        Some((
            hour(&self.horaires_service.debut)?,
            hour(&self.horaires_service.fin)?,
        ))
    }

    /// The state of refuge `osm_id` of type `kind` at Unix second `unix_s`
    /// (Europe/Paris civil date and time).
    pub fn etat(&self, p: &RParams, osm_id: &str, kind: RefugeKind, unix_s: f64) -> Etat {
        if matches!(kind, RefugeKind::Cabane | RefugeKind::NonGarde) {
            return Etat::NonGarde;
        }
        let Some(line) = self.line(osm_id) else {
            return Etat::NonVerifie;
        };
        let c = paris_civil(unix_s.floor() as i64);
        let today = (c.y, c.mo, c.d);
        let in_season = match line.regle.as_str() {
            "toute_annee" => true,
            "periodes" => {
                if !line.annees_couvertes.contains(&c.y) {
                    return Etat::NonVerifie;
                }
                line.periodes
                    .iter()
                    .any(|pd| match (ymd(&pd.debut), ymd(&pd.fin)) {
                        (Some(a), Some(b)) => a <= today && today <= b,
                        _ => false,
                    })
            }
            "enveloppe_approx" => {
                let inside = line.enveloppe.as_ref().is_some_and(|e| {
                    match (md(&e.debut_mm_jj), md(&e.fin_mm_jj)) {
                        (Some(a), Some(b)) => a <= (c.mo, c.d) && (c.mo, c.d) <= b,
                        _ => false,
                    }
                });
                if inside {
                    return Etat::NonVerifie;
                }
                false
            }
            _ => return Etat::NonVerifie,
        };
        if !in_season {
            return Etat::Ferme {
                libelle: line.libelle.clone(),
            };
        }
        if (p.service_debut_h..p.service_fin_h).contains(&c.h) {
            Etat::Ouvert {
                jusqu_a_h: p.service_fin_h,
            }
        } else {
            Etat::HorsHoraires {
                ouvre_a_h: p.service_debut_h,
            }
        }
    }

    /// « saison : refuges-saisons.v1.json · source : Refugio de la Renclusa
    /// (site officiel), consulté le 12 déc. 2026 » (the card's source line).
    pub fn source_text(&self, osm_id: &str) -> String {
        match self.line(osm_id) {
            Some(l) => {
                let who = l.sources.first().map_or("—", |s| s.gestionnaire.as_str());
                format!(
                    "saison : {SAISONS_FILE} · source : {who}, consulté le {}",
                    consulted_fr(&l.consulte_le)
                )
            }
            None => format!(
                "saison : {SAISONS_FILE} · aucune période de gardiennage publiée (consulté le {})",
                consulted_fr(&self.consulte_le)
            ),
        }
    }
}

/// « 2026-12-12 » → « 12 déc. 2026 ».
pub fn consulted_fr(iso: &str) -> String {
    match ymd(iso) {
        Some((y, m, d)) => {
            let noon = crate::fantome::tz::paris_to_utc(y, m, d, 12, 0);
            date_fr(noon)
        }
        None => iso.to_string(),
    }
}

/// The state with the embedded files.
pub fn etat_v1(osm_id: &str, kind: RefugeKind, unix_s: f64) -> Etat {
    Saisons::v1().etat(
        &crate::physio::params::Params::v1().refuges,
        osm_id,
        kind,
        unix_s,
    )
}
