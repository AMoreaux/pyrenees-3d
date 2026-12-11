//! The weather in the scene (page US-30, « Scène »): cloud cover that
//! modulates the US-18 light (the hour stays master: the sun's position
//! never changes), haze, rain or snow particles around the camera, wind in
//! the US-21 vegetation (off at degradation tier 2). Pure parameters; the
//! viewer uploads them. Neutral weather (clear, dry, wind ≤ 10 km/h)
//! gives exactly today's scene: [`apply_to_lighting`] returns the light
//! unchanged and every other parameter is at its neutral value.
//!
//! Coefficients are visual design choices (hypotheses), except the global
//! light ratio under cloud: Kasten and Czeplak 1980 (Solar Energy 24,
//! 177–189), `G / G_clear = 1 − 0,75 (N / 8)^3,4`.

use super::conditions::Conditions;
use super::wmo::Sky;
use crate::sun::{flat_light, refresh_photo_gain, Lighting};

/// Particles drawn around the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParticleKind {
    #[default]
    None,
    Rain,
    Snow,
}

impl ParticleKind {
    pub fn key(self) -> &'static str {
        match self {
            ParticleKind::None => "none",
            ParticleKind::Rain => "rain",
            ParticleKind::Snow => "snow",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderParams {
    /// Cloud cover, 0 … 1.
    pub cloud: f32,
    /// Multiplier of the direct sun.
    pub direct: f32,
    /// Ratio of the total light on flat ground to the clear-sky one.
    pub global: f32,
    /// Added to 1 in the height-fog density.
    pub fog_extra: f32,
    pub particles: ParticleKind,
    /// Share of the particle budget drawn, 0 … 1.
    pub density: f32,
    /// Fall speed, m/s.
    pub fall_mps: f32,
    /// Wind the particles drift with, m/s toward (east, north).
    pub wind: [f32; 2],
    /// Gain of the crowns' sway (1: today's gentle sway).
    pub sway: f32,
}

impl RenderParams {
    pub const NEUTRAL: RenderParams = RenderParams {
        cloud: 0.0,
        direct: 1.0,
        global: 1.0,
        fog_extra: 0.0,
        particles: ParticleKind::None,
        density: 0.0,
        fall_mps: 0.0,
        wind: [0.0, 0.0],
        sway: 1.0,
    };

    /// No change to today's scene.
    pub fn neutral(&self) -> bool {
        self.cloud <= 0.0
            && self.global >= 1.0
            && self.fog_extra <= 0.0
            && self.particles == ParticleKind::None
            && self.sway == 1.0
    }
}

/// Wind up to which the crowns keep today's sway, km/h.
pub const CALM_KMH: f64 = 10.0;
/// Below this precipitation nothing falls on screen, mm/h.
pub const PARTICLE_MIN_MM_H: f64 = 0.05;
/// Maximum sway gain.
pub const MAX_SWAY: f32 = 4.0;

/// Scene parameters for the weather at the reference altitude (`None`:
/// still loading, neutral).
pub fn render_params(c: Option<&Conditions>) -> RenderParams {
    let Some(c) = c else {
        return RenderParams::NEUTRAL;
    };
    let cloud = c.cloud.clamp(0.0, 1.0) as f32;
    let p = c.precip_mm_h.max(0.0);
    let falling = p >= PARTICLE_MIN_MM_H;
    let (particles, density, fall) = match (falling, c.snowing) {
        (false, _) => (ParticleKind::None, 0.0, 0.0),
        (true, true) => (ParticleKind::Snow, (0.2 + 0.4 * p).min(1.0), 1.1),
        (true, false) => (ParticleKind::Rain, (0.15 + 0.2125 * p).min(1.0), 7.0),
    };
    let rain_dim = if falling { (p / 4.0).min(1.0) } else { 0.0 } as f32;
    let mut fog_extra = 0.6 * cloud * cloud;
    match particles {
        ParticleKind::Rain => fog_extra += 1.5 * rain_dim,
        ParticleKind::Snow => fog_extra += 2.0 * ((p / 2.0).min(1.0) as f32),
        ParticleKind::None => {}
    }
    if c.sky == Sky::Fog {
        fog_extra += 4.0;
    }
    let kmh = c.wind_kmh();
    let sway = if kmh <= CALM_KMH {
        1.0
    } else {
        (1.0 + (kmh - CALM_KMH) / 8.0).min(f64::from(MAX_SWAY)) as f32
    };
    let toward = super::atmo::wind_toward(c.wind_dir_deg);
    let drift = c.wind_mps.min(15.0);
    RenderParams {
        cloud,
        // The direct beam fades out under a full overcast.
        direct: (1.0 - cloud.powf(1.5)).max(0.0),
        // Kasten and Czeplak 1980 for cloud, and thick rain clouds darker
        // still (hypothesis: −30 % at 4 mm/h and more).
        global: (1.0 - 0.75 * cloud.powf(3.4)) * (1.0 - 0.3 * rain_dim),
        fog_extra,
        particles,
        density: density as f32,
        fall_mps: fall,
        wind: [(toward[0] * drift) as f32, (toward[1] * drift) as f32],
        sway,
    }
}

/// The sway gain for the vegetation regulator's tier: the wind is off from
/// degradation tier 2 (page US-30), today's sway is kept.
pub fn sway_for_tier(rp: &RenderParams, tier: u8) -> f32 {
    if tier >= 2 {
        1.0
    } else {
        rp.sway
    }
}

/// Particles fade out when the camera is high above the ground (they are
/// drawn in a box of a few tens of metres around it): full up to 300 m,
/// none from 1 500 m.
pub fn particle_fade(height_above_ground_m: f32) -> f32 {
    let t = ((height_above_ground_m - 300.0) / 1_200.0).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

fn lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn toward_grey(c: [f32; 3], grey: f32, t: f32) -> [f32; 3] {
    c.map(|x| x + (grey - x) * t)
}

/// The US-18 light under the weather. Direction, azimuth and elevation are
/// untouched (the hour stays master); the direct sun dims, the sky light
/// fills in grey so that the light on flat ground follows `global`, the
/// sky and haze turn grey, the sun disc fades, the photo gain follows.
pub fn apply_to_lighting(base: &Lighting, rp: &RenderParams) -> Lighting {
    if rp.cloud <= 0.0 && rp.global >= 1.0 {
        return *base;
    }
    let c = rp.cloud;
    let mut l = *base;
    let wrap = ((l.direction[1] + 0.3) / 1.3).clamp(0.0, 1.0);
    let total = lum(flat_light(base));
    l.sun_light = base.sun_light.map(|x| x * rp.direct);
    let direct = lum(l.sun_light) * wrap;
    let diffuse = lum([
        base.ambient[0] + base.bounce[0],
        base.ambient[1] + base.bounce[1],
        base.ambient[2] + base.bounce[2],
    ])
    .max(1.0e-4);
    let s = ((total * rp.global - direct) / diffuse).clamp(0.4, 2.5);
    l.ambient = toward_grey(base.ambient, lum(base.ambient), 0.8 * c).map(|x| x * s);
    l.bounce = base.bounce.map(|x| x * s);
    let dim = rp.global.sqrt();
    let horizon = lum(base.palette.horizon);
    l.palette.zenith = toward_grey(base.palette.zenith, horizon * 0.92, 0.85 * c).map(|x| x * dim);
    l.palette.horizon = toward_grey(base.palette.horizon, horizon, 0.85 * c).map(|x| x * dim);
    let fog = lum(base.palette.fog);
    l.palette.fog = toward_grey(base.palette.fog, fog, 0.85 * c).map(|x| x * dim);
    l.disc_strength = base.disc_strength * (1.0 - c) * (1.0 - c);
    l.casts_shadows = base.casts_shadows && rp.direct > 0.05;
    refresh_photo_gain(&mut l);
    l
}

#[cfg(test)]
mod tests {
    use super::super::conditions::tests::at;
    use super::super::scenario::ScenarioId;
    use super::*;
    use crate::sun::{light_for, SunPreset};

    fn noon() -> Lighting {
        let (az, el) = SunPreset::Midi.sun();
        light_for(az, el, SunPreset::Midi.palette())
    }

    #[test]
    fn neutral_weather_leaves_the_scene_as_today() {
        assert!(RenderParams::NEUTRAL.neutral());
        assert_eq!(render_params(None), RenderParams::NEUTRAL);
        let rp = render_params(Some(&at(ScenarioId::BeauFroid, 2_000.0)));
        assert!(rp.neutral(), "{rp:?}");
        let base = noon();
        assert_eq!(apply_to_lighting(&base, &rp), base);
        assert_eq!(apply_to_lighting(&base, &RenderParams::NEUTRAL), base);
        assert_eq!(rp.particles, ParticleKind::None);
        assert_eq!(rp.sway, 1.0);
        assert_eq!(rp.fog_extra, 0.0);
    }

    #[test]
    fn clouds_dim_and_grey_the_light_but_the_sun_stays() {
        let base = noon();
        let rp = render_params(Some(&at(ScenarioId::Pluie, 2_000.0)));
        assert_eq!(rp.cloud, 1.0);
        assert_eq!(rp.direct, 0.0);
        let l = apply_to_lighting(&base, &rp);
        assert_eq!(
            (l.azimuth_deg, l.elevation_deg, l.direction),
            (base.azimuth_deg, base.elevation_deg, base.direction)
        );
        assert_eq!(l.sun_light, [0.0; 3]);
        assert!(!l.casts_shadows && l.disc_strength == 0.0);
        let ratio = lum(flat_light(&l)) / lum(flat_light(&base));
        assert!((ratio - rp.global).abs() < 0.02, "{ratio} vs {}", rp.global);
        assert!(ratio < 0.3);
        // Greyer sky: less blue than red relative to clear.
        let tint = |c: [f32; 3]| c[2] / c[0].max(1e-4);
        assert!(tint(l.palette.zenith) < tint(base.palette.zenith));
        assert!(l
            .photo_gain
            .iter()
            .zip(base.photo_gain)
            .all(|(a, b)| *a <= b + 1e-6));
        // Partial cloud: in between, shadows kept.
        let vent = render_params(Some(&at(ScenarioId::VentFort, 2_000.0)));
        let lv = apply_to_lighting(&base, &vent);
        let rv = lum(flat_light(&lv)) / lum(flat_light(&base));
        assert!(rv > ratio && rv < 1.0, "{rv}");
        assert!(lv.casts_shadows && lv.disc_strength < base.disc_strength);
        // At night nothing breaks.
        let night = light_for(0.0, -30.0, SunPreset::Midi.palette());
        let n = apply_to_lighting(&night, &rp);
        assert!(n.ambient.iter().all(|c| c.is_finite() && *c >= 0.0));
    }

    #[test]
    fn rain_and_snow_particles_by_phase_and_intensity() {
        let rain = render_params(Some(&at(ScenarioId::Pluie, 2_000.0)));
        assert_eq!(rain.particles, ParticleKind::Rain);
        assert!(rain.density > 0.9 && rain.fall_mps == 7.0);
        assert!(rain.fog_extra > 1.0);
        let snow = render_params(Some(&at(ScenarioId::Neige, 2_500.0)));
        assert_eq!(snow.particles, ParticleKind::Snow);
        assert!(snow.fall_mps < 2.0 && snow.density > 0.9);
        assert!(snow.fog_extra > rain.fog_extra);
        // The same snowfall is rain below the isotherm (≈ 1 900 m).
        let low = render_params(Some(&at(ScenarioId::Neige, 1_500.0)));
        assert_eq!(low.particles, ParticleKind::Rain);
        // Drift with the wind (Neige: 10,3 km/h from 168°, toward the N).
        assert!(
            snow.wind[1] > 2.5 && snow.wind[0].abs() < 1.0,
            "{:?}",
            snow.wind
        );
    }

    #[test]
    fn wind_sways_the_crowns_except_at_tier_2() {
        let vent = render_params(Some(&at(ScenarioId::VentFort, 2_000.0)));
        assert!((vent.sway - (1.0 + (24.4 - 10.0) / 8.0) as f32).abs() < 1e-6);
        assert_eq!(sway_for_tier(&vent, 0), vent.sway);
        assert_eq!(sway_for_tier(&vent, 1), vent.sway);
        assert_eq!(sway_for_tier(&vent, 2), 1.0);
        assert_eq!(sway_for_tier(&vent, 3), 1.0);
        let calm = render_params(Some(&at(ScenarioId::Chaud, 2_000.0)));
        assert_eq!(calm.sway, 1.0);
        assert_eq!(particle_fade(0.0), 1.0);
        assert_eq!(particle_fade(300.0), 1.0);
        assert_eq!(particle_fade(1_500.0), 0.0);
        assert!(particle_fade(900.0) > 0.0 && particle_fade(900.0) < 1.0);
    }
}
