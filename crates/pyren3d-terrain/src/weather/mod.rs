//! « Météo » (US-30): a credible weather in the scene, and the quantities
//! (temperature, wind, humidity, precipitation, snow) the hydration (US-29)
//! and clothing (US-31) stories will read. On its own it never changes the
//! metabolic power Ḗ.
//!
//! * [`openmeteo`]: the Open-Meteo request of a cell and its parsing;
//! * [`cache`]: grid cells, 1 h cache, throttle, live / cached / scenario /
//!   fallback resolution (pure, time passed in);
//! * [`scenario`]: « Beau froid », « Chaud », « Vent fort », « Pluie »,
//!   « Neige », real archive hours;
//! * [`atmo`]: lapse rate, wind chill, apparent temperature, heat drift;
//! * [`conditions`]: the weather at an altitude, grip, physio modifiers —
//!   the read-only API for US-28, US-29 and US-31;
//! * [`render`]: light, haze, particles, vegetation wind;
//! * [`wmo`]: weather codes; [`ui`]: French texts and the credit;
//! * [`params`], the file `meteo.v1.json`;
//! * US-35 [`series`]: the hourly series a run freezes at its start and
//!   interpolates in the 1 s step (soil humidity H, fresh snow, trend,
//!   storm alert); [`scenario_series`]: the 48 h scenario series of
//!   `scenarios-meteo.v2.json`.
//!
//! Nothing here is broadcast by the multiplayer (US-24): every client reads
//! the same per-cell cache logic, « même cache pour tous, pas de diffusion ».

pub mod atmo;
pub mod band;
pub mod cache;
pub mod conditions;
pub mod openmeteo;
pub mod params;
pub mod render;
pub mod scenario;
pub mod scenario_series;
pub mod series;
pub mod ui;
pub mod wmo;

pub use cache::{CellKey, Choice, Meteo, Resolved, Source};
pub use conditions::{
    conditions_at, conditions_evolving, grip_at, grip_signature, m_tech_with_grip,
    m_tech_with_wetness, physio_modifiers, Conditions, Grip,
};
pub use params::MeteoParams;
pub use render::{apply_to_lighting, render_params, ParticleKind, RenderParams};
pub use scenario::ScenarioId;
pub use series::{GroundState, SeriesOrigin, WeatherSeries, WxSample};

#[cfg(test)]
mod effects_tests;
