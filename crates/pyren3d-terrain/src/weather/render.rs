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
//!
//! US-35 (uniforms only, no new pass): the visibility's extinction by
//! Koschmieder (`σ = 3,912 / V`, combined with the US-18 height fog by the
//! maximum in the shader), the rain / snow mix of the particles by the
//! phase, the wet ground ∝ H, a particle density that changes by at most
//! 10 % of the budget per real second ([`limit_density`]), and the
//! lightning of the live storm codes ([`Lightning`]: a 120 ms ambient
//! flash, at most one every 8 s, none with `prefers-reduced-motion`).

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
    /// US-35: share of snow among the particles (phase), 0 … 1.
    pub snow_mix: f32,
    /// US-35: wet ground, H (0 … 1).
    pub wet: f32,
    /// US-35: extinction of the visibility beyond the clear reference,
    /// m⁻¹ (0: US-18's haze alone).
    pub sigma_vis: f32,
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
        snow_mix: 0.0,
        wet: 0.0,
        sigma_vis: 0.0,
    };

    /// No change to today's scene.
    pub fn neutral(&self) -> bool {
        self.cloud <= 0.0
            && self.global >= 1.0
            && self.fog_extra <= 0.0
            && self.particles == ParticleKind::None
            && self.sway == 1.0
            && self.wet <= 0.0
            && self.sigma_vis <= 0.0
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
    let ev = &super::params::MeteoParams::v1().evolution;
    // A mixed phase: the fall speed between rain and snow.
    let snow_mix = if particles == ParticleKind::None {
        0.0
    } else {
        c.snow_share.clamp(0.0, 1.0) as f32
    };
    let fall = if particles == ParticleKind::None {
        fall
    } else {
        7.0 + (1.1 - 7.0) * snow_mix
    };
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
        snow_mix,
        wet: c.ground_h.clamp(0.0, 1.0) as f32,
        sigma_vis: koschmieder_sigma(ev, c.visibility_m) as f32,
    }
}

/// Koschmieder (2 % contrast): `σ = 3,912 / V`, counted beyond the clear
/// reference visibility (`evolution.visibilite.degagee_m`) so that a clear
/// day keeps the US-18 haze exactly; `V` bounded below by `min_m`. The
/// shader takes the maximum with the height fog, whose distance of 50 %
/// haze already stays within the coarsest LOD's range (US-03).
pub fn koschmieder_sigma(ev: &super::params::Evolution, visibility_m: f64) -> f64 {
    let k = ev.scene.koschmieder;
    let v = visibility_m.max(ev.visibilite.min_m);
    (k / v - k / ev.visibilite.degagee_m).max(0.0)
}

/// The particle density moves toward `target` by at most `rate` of the
/// budget per real second (`dt_s` real seconds since the last frame).
pub fn limit_density(prev: f32, target: f32, dt_s: f32, rate: f32) -> f32 {
    let step = (rate * dt_s.max(0.0)).max(0.0);
    prev + (target - prev).clamp(-step, step)
}

/// Lightning (WMO 95, 96, 99 of the live forecast): an ambient flash of
/// 120 ms, at most one every 8 s (WCAG 2.3.1: under 3 flashes per second),
/// none with `prefers-reduced-motion`; no sound. Pure: real time passed in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lightning {
    /// Real second of the last flash.
    pub last_s: Option<f64>,
    pub flashes: u32,
}

impl Lightning {
    /// The flash intensity now (0 … 1).
    pub fn update(
        &mut self,
        ev: &super::params::Evolution,
        now_s: f64,
        storm: bool,
        reduced_motion: bool,
    ) -> f32 {
        let period = ev.scene.eclair_periode_min_s;
        let dur = ev.scene.eclair_duree_ms / 1_000.0;
        if reduced_motion || !storm {
            return 0.0;
        }
        if let Some(t) = self.last_s {
            if now_s - t < dur {
                return (1.0 - (now_s - t) / dur) as f32;
            }
            // A natural irregularity: 0 to 6 s more, from the last instant.
            let jitter = ((t * 12.9898).sin() * 43_758.545).fract().abs() * 6.0;
            if now_s - t < period + jitter {
                return 0.0;
            }
        }
        self.last_s = Some(now_s);
        self.flashes += 1;
        1.0
    }
}

/// The light during a flash of intensity `k`: the ambient and the bounce
/// brighten (the sun and the hour untouched).
pub fn flash_lighting(base: &Lighting, k: f32) -> Lighting {
    if k <= 0.0 {
        return *base;
    }
    let mut l = *base;
    let boost = 1.0 + 2.5 * k.clamp(0.0, 1.0);
    l.ambient = base.ambient.map(|x| (x + 0.15 * k) * boost);
    l.bounce = base.bounce.map(|x| x * boost);
    l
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

    /// US-35: Koschmieder beyond the clear reference; the mix and the wet
    /// ground follow the conditions.
    #[test]
    fn visibility_fog_mix_and_wet_ground() {
        let ev = &super::super::params::MeteoParams::v1().evolution;
        assert_eq!(koschmieder_sigma(ev, 30_000.0), 0.0);
        assert_eq!(koschmieder_sigma(ev, 60_000.0), 0.0);
        let fog = koschmieder_sigma(ev, 300.0);
        assert!((fog - (3.912 / 300.0 - 3.912 / 30_000.0)).abs() < 1e-12);
        assert_eq!(koschmieder_sigma(ev, 10.0), koschmieder_sigma(ev, 100.0));
        // Pluie (US-30): wet ground saturated, rain only.
        let rain = render_params(Some(&at(ScenarioId::Pluie, 2_000.0)));
        assert_eq!((rain.wet, rain.snow_mix), (1.0, 0.0));
        assert!(rain.sigma_vis > 0.0);
        let mut c = at(ScenarioId::Pluie, 2_000.0);
        c.snow_share = 0.5;
        c.ground_h = 0.3;
        let mixed = render_params(Some(&c));
        assert_eq!((mixed.snow_mix, mixed.wet), (0.5, 0.3));
        assert!(mixed.fall_mps < 7.0 && mixed.fall_mps > 1.1);
    }

    /// AC8 (logic): never more than 10 % of the density per real second,
    /// whatever the frame rate or the multiplier behind the target.
    #[test]
    fn particle_density_moves_at_most_10_percent_per_real_second() {
        let rate = 0.1;
        let mut d = 0.0f32;
        let mut history = vec![(0.0f32, d)];
        let mut t = 0.0f32;
        // 60 frames per second, the target jumping (×50: an hour in 72 s).
        for k in 0..1_200 {
            let target = if (k / 90) % 2 == 0 { 1.0 } else { 0.0 };
            d = limit_density(d, target, 1.0 / 60.0, rate);
            t += 1.0 / 60.0;
            history.push((t, d));
        }
        for w in history.windows(61) {
            let (t0, a) = w[0];
            let (t1, b) = w[60];
            assert!((t1 - t0 - 1.0).abs() < 1e-3);
            assert!((b - a).abs() <= rate + 1e-5, "{a} → {b}");
        }
        // A long frame does not jump either.
        assert!((limit_density(0.0, 1.0, 0.5, rate) - 0.05).abs() < 1e-7);
    }

    /// AC9 (logic): with a storm, at most one flash every 8 s; none with
    /// `prefers-reduced-motion`, none without a storm.
    #[test]
    fn lightning_at_most_every_8_s_and_never_with_reduced_motion() {
        let ev = &super::super::params::MeteoParams::v1().evolution;
        let mut l = Lightning::default();
        let mut starts = Vec::new();
        let mut was = false;
        for k in 0..(120 * 60) {
            let now = f64::from(k) / 60.0;
            let f = l.update(ev, now, true, false);
            if f > 0.0 && !was {
                starts.push(now);
            }
            was = f > 0.0;
            if f > 0.0 {
                // Each flash lasts 120 ms at most.
                assert!(now - l.last_s.unwrap() < 0.121);
            }
        }
        assert!(starts.len() >= 8, "{}", starts.len());
        for w in starts.windows(2) {
            assert!(w[1] - w[0] >= 8.0, "{w:?}");
        }
        let mut quiet = Lightning::default();
        for k in 0..(120 * 60) {
            assert_eq!(quiet.update(ev, f64::from(k) / 60.0, true, true), 0.0);
            assert_eq!(quiet.update(ev, f64::from(k) / 60.0, false, false), 0.0);
        }
        assert_eq!(quiet.flashes, 0);
        // The flash brightens the ambient only.
        let base = noon();
        let f = flash_lighting(&base, 1.0);
        assert!(f.ambient[0] > base.ambient[0] && f.sun_light == base.sun_light);
        assert_eq!(flash_lighting(&base, 0.0), base);
    }

    /// US-35: the shader's wet-ground constants are `evolution.scene`, the
    /// Koschmieder σ goes in `wind.w` and H in `pad1.w` (uniforms only).
    #[test]
    fn shader_reads_the_us35_uniforms_with_the_json_constants() {
        let sc = &super::super::params::MeteoParams::v1().evolution.scene;
        let wgsl = include_str!("../../../pyren3d-viewer/src/shader.wgsl");
        assert!(wgsl.contains(&format!(
            "const WET_DARKEN: f32 = {:?};",
            sc.sol_mouille_assombrissement
        )));
        assert!(wgsl.contains(&format!(
            "const WET_GLOSS: f32 = {:?};",
            sc.sol_mouille_brillance
        )));
        assert!(wgsl.contains("let sigma = max(sigma_h, frame.wind.w);"));
        assert!(wgsl.contains("frame.pad1.w * mineral"));
        let precip = include_str!("../../../pyren3d-viewer/src/precip.wgsl");
        assert!(precip.contains("let snow_share = clamp(frame.weather.y - 1.0, 0.0, 1.0);"));
    }
}
