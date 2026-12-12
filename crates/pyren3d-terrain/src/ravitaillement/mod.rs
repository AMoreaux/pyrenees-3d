//! « Ravitaillement aux refuges » (US-36): water and, in an open guarded
//! refuge, carbohydrates, in addition to the 45 OSM sources of US-29.
//! Pure, native, tested; the viewer only paints and reads clicks.
//!
//! * [`saisons`]: `refuges-saisons.v1.json` (sourced guarding seasons,
//!   never invented) and the state of a refuge at the simulated date and
//!   time — Ouvert / Hors horaires / Fermé / Ouverture non vérifiée, and
//!   the D36-1 type rules (non gardé, cabane);
//! * [`proximite`]: the sites, the 30 / 40 m hysteresis by hand, the route
//!   passages of the shared profile (D32-16), the source pointer of a
//!   non-guarded refuge (≤ 100 m) and the counters of the Sac and Découvrir;
//! * [`arret`]: the stop (2 min + 20 s per container, + 8 min), immobile,
//!   paused by Space, interrupted by a direction key;
//! * [`au_refuge`]: the Sac's « Au refuge » articles (choice 36.1 C), the
//!   « Catalogue » presets fed by the US-38 catalogue, local copy and
//!   account column;
//! * [`ui`]: the proposal card, the pills, the progress bar, the Sac's
//!   sub-section and counters, the bilan lines and the Découvrir badge.
//!
//! No new physiological constant: the water follows US-29, the
//! carbohydrates the US-28 absorption. Radius, hysteresis, stops, the 75 %
//! threshold of the autoplay and the service hours are designer hypotheses
//! of `modele-physio.v1.json` (section `refuges`). No key: the proposal is
//! used with the mouse, Tab and Entrée; Échap ignores it. Nothing here is
//! ever broadcast by the multiplayer (US-24).

pub mod arret;
pub mod au_refuge;
pub mod proximite;
pub mod saisons;
#[cfg(test)]
mod tests;
pub mod ui;

/// Another stop is under way.
pub const ERR_BUSY: &str = "Arrêt au refuge en cours.";
/// « Remplir l'eau » with full containers.
pub const ERR_FULL: &str = "Contenants déjà pleins.";
/// The refuge is not usable now (closed, out of hours, non guarded).
pub const ERR_CLOSED: &str = "Refuge fermé : pas d’eau ni de ravitaillement.";
/// Not within a refuge's radius.
pub const ERR_FAR: &str = "Aucun refuge à 30 m.";
/// Nothing « au refuge » in the Sac for this refuge.
pub const ERR_NOTHING: &str = "Aucun article « au refuge » prévu dans le Sac.";
