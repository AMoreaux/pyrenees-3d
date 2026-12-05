//! « Végétation et rochers » (US-21): procedural trees, blocks, scree and
//! névés near the ground. The pure part, tested natively:
//!
//! * [`spec`]: every number of the design spec, in one place;
//! * [`photo`]: classification of the orthophoto in 2 m cells (canopy,
//!   grass, rock, mineral, snow, water, shadow) with a confidence;
//! * [`place`]: deterministic placement per 256 m tile and the exclusion
//!   corridors;
//! * [`lod`]: LOD bands with dithered fades and hysteresis, mode factors,
//!   visibility by height above ground;
//! * [`regulator`]: frame-time p90, the degradation steps and the
//!   1 500 ↔ 3 000 m tree range rule.
//!
//! This file holds the shared helpers: the switch and its density, the V
//! key, smoothstep, the effective altitude and the seeded random numbers.

pub mod lod;
pub mod mesh;
pub mod photo;
pub mod place;
pub mod regulator;
pub mod spec;

use spec::*;

/// Hermite smoothstep, like WGSL's. `edge0 == edge1` is a step.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 == edge0 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Effective altitude: `z + Δ · n · smoothstep(5°, 20°, θ)`, with `n` = +1
/// on a slope facing north and −1 facing south (the north component of the
/// slope's horizontal normal), `θ` the slope in degrees.
pub fn effective_altitude(z: f32, north: f32, slope_deg: f32, delta_m: f32) -> f32 {
    z + delta_m
        * north.clamp(-1.0, 1.0)
        * smoothstep(ZEFF_SLOPE_FROM_DEG, ZEFF_SLOPE_TO_DEG, slope_deg)
}

/// Global density chosen by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    Leger,
    Moyen,
    #[default]
    Complet,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Leger, Density::Moyen, Density::Complet];

    pub fn factor(self) -> f32 {
        match self {
            Density::Leger => DENSITY_LEGER,
            Density::Moyen => DENSITY_MOYEN,
            Density::Complet => DENSITY_COMPLET,
        }
    }

    /// `leger`, `moyen` or `complet` (storage, hook, `data-density`).
    pub fn key(self) -> &'static str {
        match self {
            Density::Leger => "leger",
            Density::Moyen => "moyen",
            Density::Complet => "complet",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Density::Leger => "Léger",
            Density::Moyen => "Moyen",
            Density::Complet => "Complet",
        }
    }

    /// Accepts the key, the French label, with or without accent, any case.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "leger" | "léger" => Some(Density::Leger),
            "moyen" => Some(Density::Moyen),
            "complet" => Some(Density::Complet),
            _ => None,
        }
    }
}

/// The « Végétation et rochers » switch: on by default, density Complet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VegetationSettings {
    pub enabled: bool,
    pub density: Density,
}

impl Default for VegetationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            density: Density::Complet,
        }
    }
}

impl VegetationSettings {
    /// From the two `localStorage` values; anything unreadable is the default.
    pub fn from_stored(enabled: Option<&str>, density: Option<&str>) -> Self {
        let default = Self::default();
        let enabled = match enabled.map(|s| s.trim().to_ascii_lowercase()) {
            Some(v) if matches!(v.as_str(), "0" | "off" | "false") => false,
            Some(v) if matches!(v.as_str(), "1" | "on" | "true") => true,
            _ => default.enabled,
        };
        Self {
            enabled,
            density: density.and_then(Density::parse).unwrap_or(default.density),
        }
    }

    /// Value stored under [`VEGETATION_STORAGE_KEY`].
    pub fn stored_enabled(self) -> &'static str {
        if self.enabled {
            "1"
        } else {
            "0"
        }
    }
}

/// Whether a keydown toggles the layer: KeyV (`KeyboardEvent.code`, so the
/// same physical key on AZERTY and QWERTY), not repeated, not with Ctrl, Alt
/// or Meta (Ctrl+V stays paste), not typed in a text field. Every camera
/// mode.
pub fn key_toggles_vegetation(
    code: &str,
    repeat: bool,
    ctrl: bool,
    meta: bool,
    alt: bool,
    in_text_field: bool,
) -> bool {
    code == "KeyV" && !repeat && !ctrl && !meta && !alt && !in_text_field
}

/// Text of the 2 s announcement shown by V when the panel is closed.
pub fn announcement(enabled: bool) -> &'static str {
    if enabled {
        "Végétation et rochers : affichés"
    } else {
        "Végétation et rochers : masqués"
    }
}

/// Message of the automatic degradation (decision 18).
pub const SIMPLIFIED_MESSAGE: &str = "Simplifié automatiquement pour garder la fluidité";

// ---------------------------------------------------------------------------
// Seeded random numbers

/// SplitMix64 finaliser: a good 64-bit mix of `x`.
pub fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// What a seed is for (part of the tile seed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SeedKind {
    Trees = 1,
    Blocks = 2,
    Clasts = 3,
    Neves = 4,
}

/// Seed of a tile: hash of (column, row, type, generator version).
pub fn tile_seed(col: i32, row: i32, kind: SeedKind, version: u32) -> u64 {
    let mut h = mix64(col as i64 as u64);
    h = mix64(h ^ (row as i64 as u64).rotate_left(21));
    h = mix64(h ^ (kind as u64).rotate_left(42));
    mix64(h ^ u64::from(version).rotate_left(7))
}

/// Deterministic stream of numbers for one candidate.
#[derive(Clone, Copy, Debug)]
pub struct CandidateRng(u64);

impl CandidateRng {
    pub fn new(seed: u64, i: u32, j: u32) -> Self {
        Self(mix64(seed ^ mix64((u64::from(i) << 32) | u64::from(j))))
    }

    /// Uniform in [0, 1).
    pub fn next_f32(&mut self) -> f32 {
        self.0 = mix64(self.0);
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothstep_has_no_hard_line() {
        // Continuous, monotonic, flat at both ends.
        let mut last = 0.0;
        for i in 0..=1000 {
            let x = i as f32 / 1000.0 * 40.0;
            let v = smoothstep(10.0, 30.0, x);
            assert!(v >= last - 1e-6);
            assert!(v - last < 0.01, "jump at {x}");
            last = v;
        }
        assert_eq!(smoothstep(10.0, 30.0, 10.0), 0.0);
        assert_eq!(smoothstep(10.0, 30.0, 30.0), 1.0);
        assert!((smoothstep(10.0, 30.0, 20.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn effective_altitude_follows_the_spec() {
        // Flat ground: no shift, whatever the aspect.
        assert_eq!(effective_altitude(2000.0, 1.0, 4.0, DELTA_TREES_M), 2000.0);
        // Steep north slope: +Δ; south: −Δ.
        assert_eq!(effective_altitude(2000.0, 1.0, 25.0, DELTA_TREES_M), 2120.0);
        assert_eq!(
            effective_altitude(2000.0, -1.0, 25.0, DELTA_TREES_M),
            1880.0
        );
        assert_eq!(effective_altitude(2000.0, 1.0, 25.0, DELTA_NEVES_M), 2250.0);
        assert_eq!(
            effective_altitude(2000.0, 1.0, 25.0, DELTA_BLOCKS_M),
            2000.0
        );
        // Half way up the slope ramp: half of Δ, east-facing: nothing.
        let mid = effective_altitude(2000.0, 1.0, 12.5, DELTA_TREES_M);
        assert!((mid - 2060.0).abs() < 0.01, "{mid}");
        assert_eq!(effective_altitude(2000.0, 0.0, 30.0, DELTA_TREES_M), 2000.0);
    }

    #[test]
    fn densities_and_storage() {
        assert_eq!(Density::Leger.factor(), 0.35);
        assert_eq!(Density::Moyen.factor(), 0.65);
        assert_eq!(Density::Complet.factor(), 1.0);
        assert_eq!(Density::default(), Density::Complet);
        assert_eq!(Density::parse("Léger"), Some(Density::Leger));
        assert_eq!(Density::parse(" MOYEN "), Some(Density::Moyen));
        assert_eq!(Density::parse("dense"), None);
        let default = VegetationSettings::default();
        assert!(default.enabled);
        assert_eq!(default.density, Density::Complet);
        assert_eq!(VegetationSettings::from_stored(None, None), default);
        let off = VegetationSettings::from_stored(Some("0"), Some("leger"));
        assert!(!off.enabled);
        assert_eq!(off.density, Density::Leger);
        assert_eq!(off.stored_enabled(), "0");
        let garbage = VegetationSettings::from_stored(Some("maybe"), Some("x"));
        assert_eq!(garbage, default);
        assert_eq!(VEGETATION_STORAGE_KEY, "pyrenees3d.vegetation");
        assert_eq!(
            VEGETATION_DENSITY_STORAGE_KEY,
            "pyrenees3d.vegetation.densite"
        );
    }

    #[test]
    fn key_v_toggles_only_plain_presses_outside_text_fields() {
        assert!(key_toggles_vegetation(
            "KeyV", false, false, false, false, false
        ));
        // Ctrl+V pastes, Cmd+V too; Alt is left alone.
        assert!(!key_toggles_vegetation(
            "KeyV", false, true, false, false, false
        ));
        assert!(!key_toggles_vegetation(
            "KeyV", false, false, true, false, false
        ));
        assert!(!key_toggles_vegetation(
            "KeyV", false, false, false, true, false
        ));
        // Held down: one toggle only.
        assert!(!key_toggles_vegetation(
            "KeyV", true, false, false, false, false
        ));
        // Typing a V in the search field.
        assert!(!key_toggles_vegetation(
            "KeyV", false, false, false, false, true
        ));
        // The physical key, not the character: other codes never toggle.
        for code in ["KeyL", "KeyT", "KeyH", "KeyG", "KeyN", "Slash", "KeyB"] {
            assert!(!key_toggles_vegetation(
                code, false, false, false, false, false
            ));
        }
        // The viewer's text-field test, reused by the caller.
        assert!(crate::is_text_entry("INPUT", false));
        assert!(crate::is_text_entry("div", true));
        assert!(!crate::is_text_entry("canvas", false));
    }

    #[test]
    fn seeds_are_stable_and_distinct() {
        let a = tile_seed(3, -7, SeedKind::Trees, GENERATOR_VERSION);
        assert_eq!(a, tile_seed(3, -7, SeedKind::Trees, GENERATOR_VERSION));
        assert_ne!(a, tile_seed(3, -7, SeedKind::Blocks, GENERATOR_VERSION));
        assert_ne!(a, tile_seed(-7, 3, SeedKind::Trees, GENERATOR_VERSION));
        assert_ne!(a, tile_seed(3, -7, SeedKind::Trees, GENERATOR_VERSION + 1));
        let mut rng = CandidateRng::new(a, 1, 2);
        let mut sum = 0.0;
        for _ in 0..10_000 {
            let v = rng.next_f32();
            assert!((0.0..1.0).contains(&v));
            sum += v;
        }
        assert!((sum / 10_000.0 - 0.5).abs() < 0.02);
    }
}
