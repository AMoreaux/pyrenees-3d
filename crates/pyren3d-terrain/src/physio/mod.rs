//! « Profil coureur et modèle physiologique » (US-25): one engine, used in
//! real time by the Réaliste Trail sub-mode (US-26) and for estimated
//! times over the trail graph (US-27). Pure, native, tested.
//!
//! * [`params`]: `modele-physio.v1.json`, every constant, published or
//!   named designer hypothesis;
//! * [`model`]: Minetti cost, VO2 at altitude, gait, HR and zones,
//!   technicity, glycogen, drift, Souffle, recovery; the frame step with
//!   its US-26 hook ([`model::Effort`]) and US-28–31 extension points
//!   ([`model::Modifiers`]);
//! * [`session`]: US-26, effort by HR zone (J / K, Maj), pause, session
//!   accumulator, bilan and breadcrumb;
//! * [`compare`]: US-26, the run against a real track of the same segment;
//! * [`estimate`]: moving time at the middle of Z2 over segments;
//! * [`profile`]: fields, validation, « Estimer », local copy, Supabase row;
//! * [`storage`]: local or server, consent, migration at sign-in, revoke;
//! * [`ui`]: the form (MockProfil) and the Réaliste readout;
//! * [`sac`]: US-28, articles, the Sac, the gut pool and the reminder;
//! * [`sac_ui`]: US-28, the Sac panel (MockSac), its forecast banner and
//!   the Réaliste messages;
//! * [`hydratation`]: US-29, containers, sweat `taux × g_T × g_I × g_V`,
//!   fluid balance, drift factor, Boire / Remplir;
//! * [`points_eau`]: US-29, the water-point extract, distances, the
//!   Découvrir filter;
//! * [`hydratation_ui`]: US-29, the Eau column, HUD, pills, bilan rows;
//! * [`thermique`]: US-31, clothing layers, IREQ (ISO 11079), effective
//!   insulation, thermal state, `g_V`, the Souffle in the cold, « Mettre /
//!   Retirer »;
//! * [`thermique_ui`]: US-31, the Vêtements column, the isolation bar, the
//!   HUD, « Vous avez froid », bilan rows;
//! * [`materiel`]: US-34, crampons / piolet / bâtons in the Sac, winter
//!   classes and θ, the impact matrix, the step refusal, the gestures;
//! * [`materiel_ui`]: US-34, the « Matériel technique » section, the HUD
//!   line, the pills, bilan rows.
//!
//! Nothing here is ever broadcast by the multiplayer (US-24).

pub mod compare;
pub mod estimate;
pub mod hydratation;
pub mod hydratation_ui;
pub mod materiel;
pub mod materiel_ui;
pub mod model;
pub mod params;
pub mod points_eau;
pub mod profile;
pub mod realiste_ui;
pub mod sac;
pub mod sac_ui;
pub mod session;
pub mod storage;
pub mod thermique;
pub mod thermique_ui;
pub mod ui;
