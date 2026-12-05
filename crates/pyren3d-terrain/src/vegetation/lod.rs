//! LOD bands, dithered fades with hysteresis, distance factors per camera
//! mode and visibility by height above ground (US-21).
//!
//! A model has `n` thresholds `T₀ < T₁ < …`: band `b` lies between
//! `T_{b−1}` and `T_b`, past the last threshold nothing is drawn. Around
//! each threshold the two bands cross-fade over `w = max(10 % T, 5 m)` with
//! complementary Bayer 4 × 4 patterns, so no pixel is drawn twice or left
//! empty. Each instance remembers its band; the window of a threshold sits
//! 3 % beyond it on the side the instance comes from (hysteresis), and the
//! band only changes outside both windows, so the change itself shows
//! nothing. The shader evaluates [`band_weight`] the same way.

use super::regulator::Degradation;
use super::smoothstep;
use super::spec::*;
use crate::CameraMode;

/// Distance factor of a camera mode: Au sol 1.0, Vol 0.8, Carte 0.7.
pub fn mode_factor(mode: CameraMode) -> f32 {
    match mode {
        // The Trail camera stays within 15 m of the runner, on the ground.
        CameraMode::Ground | CameraMode::Trail => FACTOR_GROUND,
        CameraMode::Flight => FACTOR_FLIGHT,
        CameraMode::Map => FACTOR_MAP,
    }
}

/// Width of the fade at a threshold: 10 % of it, at least 5 m.
pub fn fade_width(threshold: f32) -> f32 {
    (threshold * FADE_SHARE).max(FADE_MIN_M)
}

/// Band of a distance without history.
pub fn initial_state(d: f32, thresholds: &[f32]) -> u8 {
    thresholds.iter().filter(|&&t| d >= t).count() as u8
}

/// Threshold `k` as seen by an instance in band `state`: 3 % further on
/// the side it comes from.
fn shifted(thresholds: &[f32], k: usize, state: u8) -> f32 {
    let h = if usize::from(state) <= k {
        HYSTERESIS
    } else {
        -HYSTERESIS
    };
    thresholds[k] * (1.0 + h)
}

/// Band after a move to distance `d`, with hysteresis: out of band `b` only
/// past `T_b · 1.03`, back in only under `T_{b−1} · 0.97` minus the fade.
pub fn update_state(d: f32, state: u8, thresholds: &[f32]) -> u8 {
    let n = thresholds.len() as u8;
    let mut s = state.min(n);
    while s < n && d >= thresholds[usize::from(s)] * (1.0 + HYSTERESIS) {
        s += 1;
    }
    while s > 0 {
        let k = usize::from(s - 1);
        let t = thresholds[k] * (1.0 - HYSTERESIS);
        if d <= t - fade_width(thresholds[k]) {
            s -= 1;
        } else {
            break;
        }
    }
    s
}

/// Progress of the fade across threshold `k` (0 near side, 1 far side).
fn crossing(d: f32, thresholds: &[f32], k: usize, state: u8) -> f32 {
    let t = shifted(thresholds, k, state);
    let w = fade_width(thresholds[k]);
    ((d - (t - w)) / w).clamp(0.0, 1.0)
}

/// Weight (0..1) with which band `band` draws an instance in `state` at
/// distance `d`.
pub fn band_weight(d: f32, band: u8, state: u8, thresholds: &[f32]) -> f32 {
    let b = usize::from(band);
    if b > thresholds.len() {
        return 0.0;
    }
    let fade_in = if b == 0 {
        1.0
    } else {
        crossing(d, thresholds, b - 1, state)
    };
    let fade_out = if b < thresholds.len() {
        1.0 - crossing(d, thresholds, b, state)
    } else {
        // Past the last threshold: nothing.
        0.0
    };
    fade_in * fade_out
}

/// Bayer 4 × 4 threshold of a pixel, in (0, 1).
pub fn bayer4(x: u32, y: u32) -> f32 {
    const M: [u32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    (M[((y & 3) * 4 + (x & 3)) as usize] as f32 + 0.5) / 16.0
}

/// Whether a pixel of a fading element is drawn. The band fading out keeps
/// `bayer < a`; the band fading in uses the complementary set
/// `bayer ≥ 1 − a`, so two bands at `a` and `1 − a` share no pixel and
/// leave none empty.
pub fn dither_keep(alpha: f32, bayer: f32, fading_in: bool) -> bool {
    if fading_in {
        bayer >= 1.0 - alpha
    } else {
        bayer < alpha
    }
}

/// Fade near the camera (no collision): gone at 0.8 m, whole from 2.0 m.
pub fn near_fade(d: f32) -> f32 {
    smoothstep(NEAR_FADE_M.0, NEAR_FADE_M.1, d)
}

/// Element families for the visibility by height.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeightGroup {
    Trees,
    Rocks,
    Neves,
}

/// Visibility (0..1) of a family by the camera's height above ground. On
/// foot everything shows; in Carte and Vol trees fade from 400 to 1 200 m,
/// rocks from 150 to 500 m, névés from 800 to 1 500 m, and nothing at all
/// from 1 500 m.
pub fn height_visibility(group: HeightGroup, mode: CameraMode, height_m: f32) -> f32 {
    if mode == CameraMode::Ground {
        return 1.0;
    }
    if !layer_visible(mode, height_m) {
        return 0.0;
    }
    let (from, to) = match group {
        HeightGroup::Trees => TREES_HEIGHT_M,
        HeightGroup::Rocks => ROCKS_HEIGHT_M,
        HeightGroup::Neves => NEVES_HEIGHT_M,
    };
    1.0 - smoothstep(from, to, height_m)
}

/// False from 1 500 m above ground in Carte and Vol: the layer draws
/// nothing and leaves the terrain untouched (identical images on or off).
pub fn layer_visible(mode: CameraMode, height_m: f32) -> bool {
    mode == CameraMode::Ground || height_m < NOTHING_ABOVE_M
}

/// Every distance of a frame, after the mode factor and the regulator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodDistances {
    /// Trees: full mesh end, simplified end, impostor range.
    pub trees: [f32; 3],
    /// Snags: full mesh end, simplified end.
    pub snags: [f32; 2],
    pub big_blocks: f32,
    pub small_blocks: f32,
    /// Clasts: volume end, draped end.
    pub clasts: [f32; 2],
    /// Névés: volume end, draped end.
    pub neves: [f32; 2],
    /// Received cast shadows.
    pub tree_shadow: f32,
    pub block_shadow: f32,
}

/// Distances for a camera mode, a tree range (1 500 or 3 000 m) and the
/// regulator's step.
pub fn lod_distances(mode: CameraMode, tree_range_m: f32, deg: &Degradation) -> LodDistances {
    let f = mode_factor(mode) * deg.lod_factor;
    let cap = |d: f32| {
        if deg.floor_range {
            d.min(REGULATOR_FLOOR_RANGE_M)
        } else {
            d
        }
    };
    let full = if deg.full_mesh { TREE_FULL_M * f } else { 0.0 };
    let simplified = cap(TREE_SIMPLIFIED_M * f);
    let mut range = tree_range_m * f;
    if let Some(limit) = deg.impostor_cap_m {
        range = range.min(limit);
    }
    let range = cap(range).max(simplified);
    LodDistances {
        trees: [full.min(simplified), simplified, range],
        snags: [full.min(simplified), simplified],
        big_blocks: cap(BLOCK_BIG_RANGE_M * f),
        small_blocks: cap(BLOCK_SMALL_RANGE_M * f),
        clasts: [CLAST_VOLUME_M * f, cap(SCREE_RADIUS_M as f32)],
        neves: [
            cap(NEVE_VOLUME_M * f),
            cap(NEVE_RANGE_M * f).max(cap(NEVE_VOLUME_M * f)),
        ],
        tree_shadow: TREE_SHADOW_M * f * deg.shadow_factor,
        block_shadow: BLOCK_SHADOW_M * f * deg.shadow_factor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREES: [f32; 3] = [TREE_FULL_M, TREE_SIMPLIFIED_M, TREE_RANGE_DEFAULT_M];

    #[test]
    fn bands_follow_the_spec_on_foot() {
        assert_eq!(initial_state(10.0, &TREES), 0);
        assert_eq!(initial_state(79.0, &TREES), 0);
        assert_eq!(initial_state(80.0, &TREES), 1);
        assert_eq!(initial_state(249.0, &TREES), 1);
        assert_eq!(initial_state(1_000.0, &TREES), 2);
        assert_eq!(initial_state(1_600.0, &TREES), 3);
        assert_eq!(fade_width(80.0), 8.0);
        assert_eq!(fade_width(30.0), 5.0);
        // Away from the windows one band draws fully, the others not at all.
        let w = |d: f32, b: u8| band_weight(d, b, initial_state(d, &TREES), &TREES);
        assert_eq!((w(40.0, 0), w(40.0, 1), w(40.0, 2)), (1.0, 0.0, 0.0));
        assert_eq!((w(150.0, 0), w(150.0, 1), w(150.0, 2)), (0.0, 1.0, 0.0));
        assert_eq!((w(900.0, 1), w(900.0, 2)), (0.0, 1.0));
        assert_eq!(w(2_000.0, 2), 0.0);
        assert_eq!(w(2_000.0, 3), 0.0);
    }

    #[test]
    fn crossfades_always_sum_to_one() {
        for i in 0..4_000 {
            let d = i as f32 * 0.5;
            for state in 0..=3u8 {
                let total: f32 = (0..=3).map(|b| band_weight(d, b, state, &TREES)).sum();
                // Inside the range the bands share the instance; past the
                // range fade it goes out.
                let range_out = crossing(d, &TREES, 2, state);
                assert!(
                    (total - (1.0 - range_out)).abs() < 1e-5,
                    "d {d} state {state}"
                );
            }
        }
    }

    #[test]
    fn hysteresis_holds_three_percent_and_never_jumps() {
        let t = &TREES;
        // Coming from near: still near at 1.02 T, far from 1.03 T.
        assert_eq!(update_state(81.6, 0, t), 0);
        assert_eq!(update_state(82.4, 0, t), 1);
        // Coming back: still far at 0.97 T, near only below 0.97 T − w.
        assert_eq!(update_state(77.0, 1, t), 1);
        assert_eq!(update_state(69.0, 1, t), 0);
        // A walk back and forth across every threshold: the drawn weights
        // never change when the state does (no visible jump).
        let mut state = initial_state(0.0, t);
        let path: Vec<f32> = (0..2_000)
            .map(|i| {
                let s = i as f32 / 2_000.0 * std::f32::consts::TAU * 6.0;
                800.0 + 790.0 * s.sin()
            })
            .collect();
        for d in path {
            let next = update_state(d, state, t);
            for b in 0..=3 {
                let before = band_weight(d, b, state, t);
                let after = band_weight(d, b, next, t);
                assert!((before - after).abs() < 1e-5, "jump at {d}: {state}→{next}");
            }
            state = next;
        }
        // Small moves around a threshold do not flip the state.
        let mut s = initial_state(79.0, t);
        for i in 0..100 {
            let d = 79.0 + 3.0 * ((i as f32) * 0.7).sin();
            s = update_state(d, s, t);
            assert_eq!(s, 0);
        }
    }

    #[test]
    fn dither_patterns_are_complementary() {
        let mut values: Vec<f32> = (0..16).map(|i| bayer4(i % 4, i / 4)).collect();
        values.sort_by(f32::total_cmp);
        for (i, v) in values.iter().enumerate() {
            assert!((v - (i as f32 + 0.5) / 16.0).abs() < 1e-6);
        }
        for step in 0..=16 {
            let a = step as f32 / 16.0;
            let mut both = 0;
            let mut none = 0;
            for y in 0..4 {
                for x in 0..4 {
                    let b = bayer4(x, y);
                    let out = dither_keep(1.0 - a, b, false);
                    let inn = dither_keep(a, b, true);
                    both += usize::from(out && inn);
                    none += usize::from(!out && !inn);
                }
            }
            assert_eq!((both, none), (0, 0), "a = {a}");
        }
        assert_eq!(near_fade(0.5), 0.0);
        assert_eq!(near_fade(2.5), 1.0);
        assert!(near_fade(1.4) > 0.0 && near_fade(1.4) < 1.0);
    }

    #[test]
    fn mode_factors_scale_every_distance() {
        assert_eq!(mode_factor(CameraMode::Ground), 1.0);
        assert_eq!(mode_factor(CameraMode::Flight), 0.8);
        assert_eq!(mode_factor(CameraMode::Map), 0.7);
        let none = Degradation::default();
        let ground = lod_distances(CameraMode::Ground, 1_500.0, &none);
        assert_eq!(ground.trees, [80.0, 250.0, 1_500.0]);
        assert_eq!(ground.big_blocks, 300.0);
        assert_eq!(ground.small_blocks, 150.0);
        assert_eq!(ground.clasts, [70.0, 120.0]);
        assert_eq!(ground.neves[0], 500.0);
        assert_eq!(ground.tree_shadow, 150.0);
        assert_eq!(ground.block_shadow, 60.0);
        let flight = lod_distances(CameraMode::Flight, 3_000.0, &none);
        assert_eq!(flight.trees, [64.0, 200.0, 2_400.0]);
        let map = lod_distances(CameraMode::Map, 1_500.0, &none);
        assert!((map.trees[2] - 1_050.0).abs() < 1e-3);
        assert!((map.big_blocks - 210.0).abs() < 1e-3);
    }

    #[test]
    fn visibility_by_height_and_the_1500_m_cut() {
        use CameraMode::*;
        for group in [HeightGroup::Trees, HeightGroup::Rocks, HeightGroup::Neves] {
            assert_eq!(height_visibility(group, Ground, 3_000.0), 1.0);
            assert_eq!(height_visibility(group, Map, 1_500.0), 0.0);
            assert!(height_visibility(group, Flight, 1_499.0) < 0.05);
        }
        assert_eq!(height_visibility(HeightGroup::Trees, Map, 400.0), 1.0);
        assert_eq!(height_visibility(HeightGroup::Trees, Map, 1_200.0), 0.0);
        assert!((height_visibility(HeightGroup::Trees, Flight, 800.0) - 0.5).abs() < 1e-6);
        assert_eq!(height_visibility(HeightGroup::Rocks, Map, 150.0), 1.0);
        assert_eq!(height_visibility(HeightGroup::Rocks, Map, 500.0), 0.0);
        assert_eq!(height_visibility(HeightGroup::Neves, Map, 800.0), 1.0);
        assert!(height_visibility(HeightGroup::Neves, Map, 1_400.0) > 0.0);
        assert!(layer_visible(Map, 1_499.9));
        assert!(!layer_visible(Map, 1_500.0));
        assert!(!layer_visible(Flight, 5_000.0));
        assert!(layer_visible(Ground, 5_000.0));
    }
}
