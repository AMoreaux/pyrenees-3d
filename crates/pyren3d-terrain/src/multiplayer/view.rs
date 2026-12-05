//! How other players are drawn: the body LOD (25 / 80 / 400 m, 2 full
//! meshes at most, ±5 % hysteresis, 300 ms fade), the marker and name
//! rules per local mode, overlapping labels, and the fly-to framing.

use super::spec::*;
use crate::map_camera::{aim, eye_looking_at, goto_duration_s, MapPose, Vec3d, MAP_MIN_DISTANCE_M};

/// The body of another player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BodyLod {
    /// Marker only (in the air, too far, or too fast).
    #[default]
    None,
    /// US-22 LOD0 mesh and its LOD1 shadow (under 25 m).
    Mesh0,
    /// US-22 LOD1 mesh (25–80 m).
    Mesh1,
    /// Tinted impostor and contact blob (80–400 m, or no mesh left).
    Impostor,
}

impl BodyLod {
    pub fn key(self) -> &'static str {
        match self {
            BodyLod::None => "marker",
            BodyLod::Mesh0 => "lod0",
            BodyLod::Mesh1 => "lod1",
            BodyLod::Impostor => "impostor",
        }
    }

    fn rank(self) -> u8 {
        match self {
            BodyLod::Mesh0 => 0,
            BodyLod::Mesh1 => 1,
            BodyLod::Impostor => 2,
            BodyLod::None => 3,
        }
    }
}

/// One candidate for a body.
#[derive(Clone, Copy, Debug)]
pub struct BodyInput {
    /// Camera–player distance, m.
    pub distance: f64,
    /// The player is on the ground (Au sol or Trail): it has a body.
    pub on_ground: bool,
    /// Apparent speed above 12 m/s (a fast replay): no mesh.
    pub fast: bool,
    /// Last frame's choice (hysteresis).
    pub previous: BodyLod,
}

/// Band of a distance with ±5 % hysteresis around each threshold: a body
/// moving away keeps its nearer band until 5 % past the threshold, one
/// coming closer keeps its farther band until 5 % inside it.
fn band(distance: f64, previous: BodyLod) -> BodyLod {
    let thresholds = [
        (LOD0_M, BodyLod::Mesh0),
        (LOD1_M, BodyLod::Mesh1),
        (IMPOSTOR_M, BodyLod::Impostor),
    ];
    for (limit, lod) in thresholds {
        let edge = if previous.rank() <= lod.rank() {
            limit * (1.0 + LOD_HYSTERESIS)
        } else {
            limit * (1.0 - LOD_HYSTERESIS)
        };
        if distance < edge {
            return lod;
        }
    }
    BodyLod::None
}

/// The bodies of this frame: bands by distance, then the 2 full meshes go
/// to the nearest players within 80 m; the others there get an impostor.
pub fn select_bodies(inputs: &[BodyInput]) -> Vec<BodyLod> {
    let mut out: Vec<BodyLod> = inputs
        .iter()
        .map(|i| {
            if !i.on_ground || !i.distance.is_finite() {
                return BodyLod::None;
            }
            let b = band(i.distance, i.previous);
            if i.fast && matches!(b, BodyLod::Mesh0 | BodyLod::Mesh1) {
                BodyLod::Impostor
            } else {
                b
            }
        })
        .collect();
    let mut meshes: Vec<usize> = (0..inputs.len())
        .filter(|&i| matches!(out[i], BodyLod::Mesh0 | BodyLod::Mesh1))
        .collect();
    meshes.sort_by(|&a, &b| inputs[a].distance.total_cmp(&inputs[b].distance));
    for &i in meshes.iter().skip(MAX_MESHES) {
        out[i] = BodyLod::Impostor;
    }
    out
}

/// The 300 ms fade of a body that changed LOD: opacity of the new one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LodFade {
    pub lod: BodyLod,
    /// 0 → 1 over 300 ms after a change.
    pub alpha: f64,
}

impl LodFade {
    pub fn update(&mut self, lod: BodyLod, dt_ms: f64) -> f64 {
        if lod != self.lod {
            self.lod = lod;
            self.alpha = 0.0;
        }
        self.alpha = (self.alpha + dt_ms / LOD_FADE_MS).min(1.0);
        self.alpha
    }
}

/// The local camera mode, for the marker rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalView {
    /// Carte or Vol: names at any distance, hidden markers at 50 %.
    Aerial,
    /// Au sol or Trail: names to 150 m, dots to 2 km, hidden by the DEM.
    Ground,
}

/// How a marker is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerRule {
    pub visible: bool,
    pub opacity: f64,
    /// Opacity of the name (0: the 8 px dot alone).
    pub name_opacity: f64,
}

pub fn marker_rule(view: LocalView, distance: f64, occluded: bool) -> MarkerRule {
    let hidden = MarkerRule {
        visible: false,
        opacity: 0.0,
        name_opacity: 0.0,
    };
    match view {
        LocalView::Aerial => MarkerRule {
            visible: true,
            opacity: if occluded { OCCLUDED_OPACITY } else { 1.0 },
            name_opacity: 1.0,
        },
        LocalView::Ground => {
            if occluded || distance.is_nan() || distance >= DOT_MAX_M {
                return hidden;
            }
            let name = if distance <= NAME_FULL_M {
                1.0
            } else if distance < NAME_FADE_M {
                1.0 - (distance - NAME_FULL_M) / (NAME_FADE_M - NAME_FULL_M)
            } else {
                0.0
            };
            MarkerRule {
                visible: true,
                opacity: 1.0,
                name_opacity: name,
            }
        }
    }
}

/// A label to place: anchor (CSS px), size, and its order (nearest first).
#[derive(Clone, Copy, Debug)]
pub struct LabelBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Where a label goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stacked {
    /// Shown `offset` label heights above the label of `leader` (the
    /// nearest of its group; itself when alone), with « +more ».
    Shown {
        leader: usize,
        offset: usize,
        more: usize,
    },
    /// Folded into another label's « +n ».
    Folded,
}

fn overlaps(a: &LabelBox, b: &LabelBox) -> bool {
    (a.x - b.x).abs() < (a.w + b.w) / 2.0 && (a.y - b.y).abs() < (a.h + b.h) / 2.0
}

/// Overlapping labels (given nearest first): a group of up to 3 is stacked
/// upward; a larger group keeps its first label with « +n » (« Julien +2 »)
/// and folds the others.
pub fn stack_labels(boxes: &[LabelBox]) -> Vec<Stacked> {
    let n = boxes.len();
    // Groups of transitively overlapping labels, in order.
    let mut group = vec![usize::MAX; n];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        if group[i] != usize::MAX {
            continue;
        }
        let g = groups.len();
        let mut members = vec![i];
        group[i] = g;
        let mut k = 0;
        while k < members.len() {
            let m = members[k];
            for j in 0..n {
                if group[j] == usize::MAX && overlaps(&boxes[m], &boxes[j]) {
                    group[j] = g;
                    members.push(j);
                }
            }
            k += 1;
        }
        members.sort_unstable();
        groups.push(members);
    }
    let mut out = vec![Stacked::Folded; n];
    for members in groups {
        if members.len() <= MAX_STACKED_LABELS {
            for (offset, &i) in members.iter().enumerate() {
                out[i] = Stacked::Shown {
                    leader: members[0],
                    offset,
                    more: 0,
                };
            }
        } else {
            out[members[0]] = Stacked::Shown {
                leader: members[0],
                offset: 0,
                more: members.len() - 1,
            };
        }
    }
    out
}

/// « Julien » or « Julien +2 ».
pub fn label_text(name: &str, more: usize) -> String {
    if more == 0 {
        name.to_string()
    } else {
        format!("{name} +{more}")
    }
}

/// Where a flight to a player starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyFrom {
    Map,
    Flight,
    /// Switch to Vol first (like Digit1), then the Vol framing.
    Ground,
    /// Unavailable: « Indisponible en mode Trail · R pour quitter le Trail ».
    Trail,
}

pub const TRAIL_UNAVAILABLE: &str = "Indisponible en mode Trail · R pour quitter le Trail";

/// From Carte: an orbit on the player, tilt and heading kept, at the
/// current orbit distance brought down to 120 m (and not closer than the
/// wheel's 30 m, when the view was grazing a slope).
pub fn map_framing(pose: &MapPose, orbit_distance: f64, player: Vec3d) -> MapPose {
    let d = if orbit_distance.is_finite() && orbit_distance > 0.0 {
        orbit_distance.clamp(MAP_MIN_DISTANCE_M, FLY_MAP_DISTANCE_M)
    } else {
        FLY_MAP_DISTANCE_M
    };
    MapPose {
        eye: eye_looking_at(player, d, pose.heading_deg, pose.pitch_deg),
        ..*pose
    }
}

/// From Vol: 30 m from the player horizontally, on the side of the camera,
/// 15 m above the ground there, looking at the player. `ground(x, z)` is
/// the terrain height; `player` is `[east, ground, north]`.
pub fn flight_framing(eye: Vec3d, player: Vec3d, ground: impl Fn(f64, f64) -> f64) -> MapPose {
    let (dx, dz) = (eye[0] - player[0], eye[2] - player[2]);
    let len = dx.hypot(dz);
    let (ux, uz) = if len > 1e-6 {
        (dx / len, dz / len)
    } else {
        (0.0, -1.0)
    };
    let x = player[0] + ux * FLY_FLIGHT_BACK_M;
    let z = player[2] + uz * FLY_FLIGHT_BACK_M;
    let eye = [x, ground(x, z) + FLY_FLIGHT_UP_M, z];
    let look = [player[0], player[1] + FLY_LOOK_UP_M, player[2]];
    let (heading_deg, pitch_deg) = aim(eye, look);
    MapPose {
        eye,
        heading_deg,
        pitch_deg,
    }
}

/// Flight duration (US-16 rule), fixed at the start.
pub fn fly_duration_s(eye: Vec3d, player: Vec3d) -> f64 {
    goto_duration_s(crate::map_camera::distance(eye, player))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_camera::{distance, forward};

    fn input(distance: f64) -> BodyInput {
        BodyInput {
            distance,
            on_ground: true,
            fast: false,
            previous: BodyLod::None,
        }
    }

    #[test]
    fn bands_follow_25_80_400() {
        let lods = select_bodies(&[input(10.0), input(50.0), input(200.0), input(500.0)]);
        assert_eq!(
            lods,
            vec![
                BodyLod::Mesh0,
                BodyLod::Mesh1,
                BodyLod::Impostor,
                BodyLod::None
            ]
        );
        let air = BodyInput {
            on_ground: false,
            ..input(10.0)
        };
        assert_eq!(select_bodies(&[air]), vec![BodyLod::None]);
        let fast = BodyInput {
            fast: true,
            ..input(10.0)
        };
        assert_eq!(select_bodies(&[fast]), vec![BodyLod::Impostor]);
    }

    #[test]
    fn at_most_two_meshes_the_nearest() {
        let lods = select_bodies(&[input(60.0), input(5.0), input(70.0), input(30.0)]);
        assert_eq!(
            lods,
            vec![
                BodyLod::Impostor,
                BodyLod::Mesh0,
                BodyLod::Impostor,
                BodyLod::Mesh1
            ]
        );
        let meshes = lods
            .iter()
            .filter(|l| matches!(l, BodyLod::Mesh0 | BodyLod::Mesh1))
            .count();
        assert_eq!(meshes, MAX_MESHES);
    }

    #[test]
    fn hysteresis_of_5_percent() {
        let from = |d: f64, previous| {
            select_bodies(&[BodyInput {
                previous,
                ..input(d)
            }])[0]
        };
        // Moving away from LOD0: kept until 26.25 m.
        assert_eq!(from(26.0, BodyLod::Mesh0), BodyLod::Mesh0);
        assert_eq!(from(26.3, BodyLod::Mesh0), BodyLod::Mesh1);
        // Coming closer from LOD1: switches under 23.75 m.
        assert_eq!(from(24.0, BodyLod::Mesh1), BodyLod::Mesh1);
        assert_eq!(from(23.7, BodyLod::Mesh1), BodyLod::Mesh0);
        assert_eq!(from(415.0, BodyLod::Impostor), BodyLod::Impostor);
        assert_eq!(from(385.0, BodyLod::None), BodyLod::None);
        assert_eq!(from(379.0, BodyLod::None), BodyLod::Impostor);
    }

    #[test]
    fn lod_change_fades_in_300_ms() {
        let mut f = LodFade::default();
        assert_eq!(f.update(BodyLod::Mesh1, 0.0), 0.0);
        assert!((f.update(BodyLod::Mesh1, 150.0) - 0.5).abs() < 1e-9);
        assert_eq!(f.update(BodyLod::Mesh1, 200.0), 1.0);
        assert_eq!(f.update(BodyLod::Impostor, 30.0), 0.1);
    }

    #[test]
    fn marker_rules_per_mode() {
        let a = marker_rule(LocalView::Aerial, 30_000.0, true);
        assert!(a.visible);
        assert_eq!(a.opacity, 0.5);
        assert_eq!(a.name_opacity, 1.0);
        assert_eq!(marker_rule(LocalView::Aerial, 10.0, false).opacity, 1.0);
        let g = |d| marker_rule(LocalView::Ground, d, false);
        assert_eq!(g(100.0).name_opacity, 1.0);
        assert!((g(200.0).name_opacity - 0.5).abs() < 1e-9);
        assert_eq!(g(300.0).name_opacity, 0.0);
        assert!(g(1_999.0).visible);
        assert!(!g(2_000.0).visible);
        assert!(!marker_rule(LocalView::Ground, 50.0, true).visible);
    }

    #[test]
    fn overlapping_labels_stack_up_to_3_then_fold() {
        let b = |x| LabelBox {
            x,
            y: 100.0,
            w: 60.0,
            h: 16.0,
        };
        let shown = |leader, offset, more| Stacked::Shown {
            leader,
            offset,
            more,
        };
        let s = stack_labels(&[b(0.0), b(10.0), b(500.0), b(20.0)]);
        assert_eq!(s[0], shown(0, 0, 0));
        assert_eq!(s[1], shown(0, 1, 0));
        assert_eq!(s[3], shown(0, 2, 0));
        assert_eq!(s[2], shown(2, 0, 0));
        let s = stack_labels(&[b(0.0), b(5.0), b(10.0), b(15.0)]);
        assert_eq!(s[0], shown(0, 0, 3));
        assert!(s[1..].iter().all(|x| *x == Stacked::Folded));
        assert_eq!(label_text("Julien", 2), "Julien +2");
        assert_eq!(label_text("Julien", 0), "Julien");
    }

    #[test]
    fn map_framing_keeps_tilt_and_heading_at_most_120_m() {
        let pose = MapPose {
            eye: [0.0, 3_000.0, 0.0],
            heading_deg: 30.0,
            pitch_deg: -40.0,
        };
        let player = [1_000.0, 2_000.0, 500.0];
        let to = map_framing(&pose, 2_500.0, player);
        assert_eq!((to.heading_deg, to.pitch_deg), (30.0, -40.0));
        assert!((distance(to.eye, player) - 120.0).abs() < 1e-6);
        let f = forward(to.heading_deg, to.pitch_deg);
        let back = [
            to.eye[0] + f[0] * 120.0,
            to.eye[1] + f[1] * 120.0,
            to.eye[2] + f[2] * 120.0,
        ];
        assert!(distance(back, player) < 1e-6);
        let near = map_framing(&pose, 60.0, player);
        assert!((distance(near.eye, player) - 60.0).abs() < 1e-6);
        let grazing = map_framing(&pose, 12.0, player);
        assert!((distance(grazing.eye, player) - 30.0).abs() < 1e-6);
    }

    #[test]
    fn flight_framing_30_m_back_15_m_up_looking_at_the_player() {
        let player = [100.0, 2_000.0, 100.0];
        let to = flight_framing([100.0, 3_000.0, -900.0], player, |_, _| 2_010.0);
        assert!((to.eye[0] - 100.0).abs() < 1e-9);
        assert!((to.eye[2] - 70.0).abs() < 1e-9);
        assert_eq!(to.eye[1], 2_025.0);
        assert!(to.heading_deg.abs() < 1e-9 || (to.heading_deg - 360.0).abs() < 1e-9);
        assert!(to.pitch_deg < 0.0);
    }

    #[test]
    fn fly_duration_follows_us16() {
        assert_eq!(fly_duration_s([0.0; 3], [0.0; 3]), 0.8);
        let d = fly_duration_s([0.0; 3], [1_000.0, 0.0, 0.0]);
        assert!((d - 1.02).abs() < 1e-9);
        assert_eq!(fly_duration_s([0.0; 3], [100_000.0, 0.0, 0.0]), 1.5);
    }
}
