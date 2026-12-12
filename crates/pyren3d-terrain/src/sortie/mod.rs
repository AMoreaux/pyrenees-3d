//! « Sortie enregistrée, autoplay accéléré, bilan de fin de sortie » (US-32):
//! pure, native, tested. The viewer only reads keys, paints and stores.
//!
//! * [`route`]: the shared route profile (1 m, DEM, slope over 25 m,
//!   technicity, water points), computed once before the start (D32-16);
//! * [`sim`]: the lifecycle and the single 1 s step shared by the manual
//!   Réaliste, the autoplay at every multiplier and the ghost, with the
//!   automatic policies, the alerts and the 1 s recording;
//! * [`clock`]: the accumulator loop and the multipliers (D32-4);
//! * [`bilan`]: the figures, the slope classes, the single `localStorage`
//!   slot of at most 500 points;
//! * [`text`]: French labels;
//! * [`ui`]: the control bar, the guard dialog, the bilan screen;
//! * [`meteo`]: US-35, the evolving weather of the run (soil humidity,
//!   fresh snow, « Météo rencontrée », the ghost's « Météo » line).
//!
//! Nothing here is ever broadcast by the multiplayer (US-24).

pub mod bilan;
pub mod clock;
pub mod meteo;
pub mod route;
pub mod sim;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_catalogue;
#[cfg(test)]
mod tests_materiel;
#[cfg(test)]
mod tests_meteo;
#[cfg(test)]
mod tests_refuges;
pub mod text;
pub mod ui;
