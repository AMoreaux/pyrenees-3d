//! « Destination au clic sur la carte et panneau d'actions de sortie »
//! (US-37): pure, native, tested. The viewer only reads the pointer, paints
//! and stores.
//!
//! * [`click`]: click or drag (5 px, left button only, modifiers, inertia,
//!   HUD hidden), the priority order of a click and the cursors (§ 1.1);
//! * [`router`]: the pin rules (lake → shore within 50 m, cliff, too far),
//!   A* on the US-19 graph weighted by the US-25 oriented time at the
//!   current zone, the off-trail straight draped approach to the 8 nearest
//!   graph points within 1 km (choice PO 37.1 A) with its checks (smoothed
//!   slope 50°, `natural=water`, gear US-34, DEM), the gear avoidance and
//!   « Aller au plus près », the « Autre chemin » penalty (§ 1.4);
//! * [`eta`]: the immediate « ≈ » estimate and the instant simulation from
//!   the current state with the run's own 1 s step (§ 1.5);
//! * [`guide`]: the destination, its waypoints, cancelling, the priority
//!   over the US-27 itinerary and the track, the bilan records (§ 1.6 –
//!   1.9); the guidance itself is a US-32 autoplay (choice PO 37.2 A);
//! * [`actions`]: the effort slider (six notches) and the rail of action
//!   buttons, their states and reasons (§ 2);
//! * [`ui`]: French markup of the preview card, the destination line, the
//!   « Manuel | Autoplay » toggle, the slider and the rail.
//!
//! Nothing here is ever broadcast by the multiplayer (US-24, D37-25).

pub mod actions;
pub mod click;
pub mod eta;
pub mod guide;
pub mod router;
#[cfg(test)]
mod tests;
pub mod ui;
