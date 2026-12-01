//! Screen-space placement of summit labels.
//!
//! Distance decides the tier's resting state, a ray-occlusion flag turns that
//! into a ghost or hides it, nearby summits stack, and a greedy pass keeps the
//! text off other summits. Nothing here touches the GPU: the viewer projects
//! the anchors and asks for a layout.

use std::collections::HashMap;

use crate::peaks::{format_metres, Tier};
use crate::Peak;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelMode {
    Hidden,
    /// Disc only.
    Dot,
    /// Hollow disc, no name, for a tier-B summit behind a ridge.
    GhostDot,
    Label,
    /// Tier A (or a hovered tier B) behind a ridge: dashed leader, 62 % ink.
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LeaderStyle {
    None,
    Vertical {
        length: f32,
        below: bool,
    },
    /// 45° leader. `side` is negative to the left of the anchor, positive to the right.
    Bent {
        length: f32,
        side: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct LabelMember {
    pub id: u64,
    pub name_es: String,
    pub name_local: Option<String>,
    pub altitude_m: f64,
    pub altitude_text: String,
    pub ele_osm: Option<f64>,
    pub ele_uiaa: Option<f64>,
    pub tier: Tier,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedLabel {
    pub anchor_id: u64,
    pub members: Vec<LabelMember>,
    pub mode: LabelMode,
    pub x: f32,
    pub y: f32,
    pub leader: LeaderStyle,
    pub opacity: f32,
    pub font_px: f32,
    pub alt_px: f32,
    pub local_px: f32,
    pub dot_radius: f32,
    /// Local names of a stack stay hidden until hover or selection.
    pub show_local: bool,
    pub distance_m: f32,
    pub box_x: f32,
    pub box_y: f32,
    pub box_w: f32,
    pub box_h: f32,
}

#[derive(Clone, Debug)]
pub struct LabelInput {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub distance_m: f32,
    pub tier: Tier,
    pub altitude_m: f64,
    pub ele_osm: Option<f64>,
    pub ele_uiaa: Option<f64>,
    pub name_es: String,
    pub name_local: Option<String>,
    pub occluded: bool,
    pub on_screen: bool,
}

impl LabelInput {
    pub fn from_peak(
        peak: &Peak,
        x: f32,
        y: f32,
        distance_m: f32,
        occluded: bool,
        on_screen: bool,
    ) -> Self {
        Self {
            id: peak.id,
            x,
            y,
            distance_m,
            tier: peak.tier,
            altitude_m: peak.display_altitude_m().unwrap_or(0.0),
            ele_osm: peak.ele_osm,
            ele_uiaa: peak.ele_uiaa,
            name_es: peak.name_es.clone(),
            name_local: peak.name_local.clone(),
            occluded,
            on_screen,
        }
    }
}

/// Remembers which labels have been placeable long enough to fade in,
/// and which summit is selected for the next story (the peak card).
#[derive(Clone, Debug, Default)]
pub struct LabelLayout {
    pub selected: Option<u64>,
    visible_since: HashMap<u64, f32>,
    /// CSS rectangles `(x, y, width, height)` covered by open UI: the left
    /// panel, the right card, the placement banner, the search field.
    blocked: Vec<[f32; 4]>,
}

impl LabelLayout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select(&mut self, id: Option<u64>) {
        self.selected = id;
    }

    pub fn selected(&self) -> Option<u64> {
        self.selected
    }

    /// Every rectangle covered by open UI. A label whose text box would
    /// touch one is moved or reduced to its dot, and a summit whose anchor
    /// lies under one is not drawn at all.
    pub fn set_blocked(&mut self, rects: &[[f32; 4]]) {
        self.blocked = rects.to_vec();
    }

    pub fn place(
        &mut self,
        inputs: &[LabelInput],
        viewport: (f32, f32),
        now_ms: f32,
        hovered: Option<u64>,
    ) -> Vec<PlacedLabel> {
        let mut items: Vec<Item> = inputs
            .iter()
            .filter(|p| p.on_screen)
            .filter(|p| !anchor_is_blocked(p.x, p.y, &self.blocked))
            .filter_map(|p| {
                let selected = self.selected == Some(p.id);
                let hovered = hovered == Some(p.id);
                let (mode, opacity) =
                    visibility(p.tier, p.distance_m, p.occluded, hovered, selected);
                if mode == LabelMode::Hidden || opacity <= 0.02 {
                    return None;
                }
                Some(Item {
                    input: p,
                    mode,
                    opacity,
                    selected,
                    hovered,
                    rank: rank(selected, hovered, p.tier, p.altitude_m),
                })
            })
            .collect();
        items.sort_by(|a, b| a.rank.cmp(&b.rank).then(a.input.id.cmp(&b.input.id)));

        let clusters = cluster(&items);
        let mut occupied: Vec<Rect> = Vec::new();
        let mut anchors: Vec<(f32, f32)> = Vec::new();
        let mut out = Vec::new();
        let mut next_since = HashMap::new();

        for members in clusters {
            let anchor = members
                .iter()
                .max_by(|a, b| {
                    a.input
                        .altitude_m
                        .partial_cmp(&b.input.altitude_m)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap();
            let wants_text = members
                .iter()
                .any(|m| matches!(m.mode, LabelMode::Label | LabelMode::Ghost));
            let show_local = members.len() == 1 || members.iter().any(|m| m.hovered || m.selected);
            let text_mode = if members.iter().any(|m| m.mode == LabelMode::Ghost)
                && !members.iter().any(|m| m.selected)
            {
                LabelMode::Ghost
            } else if members
                .iter()
                .any(|m| m.mode == LabelMode::Label || m.selected)
            {
                LabelMode::Label
            } else {
                LabelMode::Ghost
            };
            let opacity = members.iter().map(|m| m.opacity).fold(0.0_f32, f32::max);

            if wants_text {
                if let Some(mut placed) = try_place(
                    &members,
                    anchor,
                    show_local,
                    text_mode,
                    opacity,
                    &occupied,
                    &anchors,
                    viewport,
                    &self.blocked,
                ) {
                    let since = self
                        .visible_since
                        .get(&anchor.input.id)
                        .copied()
                        .unwrap_or(now_ms);
                    next_since.insert(anchor.input.id, since);
                    if now_ms - since < 150.0 {
                        // The slot is already reserved. The text waits out the
                        // hysteresis, then appears on the leader chosen here.
                        placed.mode = if text_mode == LabelMode::Ghost {
                            LabelMode::GhostDot
                        } else {
                            LabelMode::Dot
                        };
                    }
                    occupied.push(Rect {
                        x: placed.box_x,
                        y: placed.box_y,
                        w: placed.box_w,
                        h: placed.box_h,
                    });
                    anchors.push((placed.x, placed.y));
                    out.push(placed);
                    continue;
                }
            }

            let dot_mode = if members.iter().any(|m| m.occluded_ghost()) {
                LabelMode::GhostDot
            } else {
                LabelMode::Dot
            };
            let (font, alt, local) = font_px(anchor.input.tier, anchor.input.distance_m);
            anchors.push((anchor.input.x, anchor.input.y));
            out.push(PlacedLabel {
                anchor_id: anchor.input.id,
                members: member_views(&members),
                mode: dot_mode,
                x: anchor.input.x,
                y: anchor.input.y,
                leader: LeaderStyle::None,
                opacity,
                font_px: font,
                alt_px: alt,
                local_px: local,
                dot_radius: dot_radius(anchor.input.tier),
                show_local: false,
                distance_m: anchor.input.distance_m,
                box_x: anchor.input.x,
                box_y: anchor.input.y,
                box_w: 0.0,
                box_h: 0.0,
            });
        }

        self.visible_since = next_since;
        out
    }
}

struct Item<'a> {
    input: &'a LabelInput,
    mode: LabelMode,
    opacity: f32,
    selected: bool,
    hovered: bool,
    rank: (u8, u8, i64, u64),
}

impl Item<'_> {
    fn occluded_ghost(&self) -> bool {
        matches!(self.mode, LabelMode::Ghost | LabelMode::GhostDot)
    }
}

fn rank(selected: bool, hovered: bool, tier: Tier, altitude_m: f64) -> (u8, u8, i64, u64) {
    let pref = if selected {
        0
    } else if hovered {
        1
    } else {
        2
    };
    let tier_n = match tier {
        Tier::A => 0,
        Tier::B => 1,
        Tier::C => 2,
        Tier::D => 3,
    };
    (pref, tier_n, -altitude_m.round() as i64, 0)
}

/// Distance band, then occlusion. Opacity is the distance fade; ghosts are
/// dimmed again by the caller via the mode.
pub fn visibility(
    tier: Tier,
    distance_m: f32,
    occluded: bool,
    hovered: bool,
    selected: bool,
) -> (LabelMode, f32) {
    let (label_m, dot_m) = match tier {
        Tier::A => (f32::INFINITY, f32::INFINITY),
        Tier::B => (9_000.0, 18_000.0),
        Tier::C => (5_000.0, 10_000.0),
        Tier::D => (0.0, 2_000.0),
    };
    let label_a = band(distance_m, label_m);
    let dot_a = band(distance_m, dot_m);
    let (mut mode, mut opacity) = if tier == Tier::D {
        if hovered || selected {
            if dot_a > 0.02 {
                (LabelMode::Label, dot_a.max(0.85))
            } else {
                (LabelMode::Hidden, 0.0)
            }
        } else if dot_a > 0.02 {
            (LabelMode::Dot, dot_a)
        } else {
            (LabelMode::Hidden, 0.0)
        }
    } else if label_a > 0.02 {
        (LabelMode::Label, label_a)
    } else if dot_a > 0.02 {
        (LabelMode::Dot, dot_a)
    } else {
        (LabelMode::Hidden, 0.0)
    };

    if occluded && mode != LabelMode::Hidden {
        match tier {
            Tier::A => {
                mode = LabelMode::Ghost;
                opacity *= 0.62;
            }
            Tier::B if hovered || selected => {
                mode = LabelMode::Ghost;
                opacity = opacity.max(0.85);
            }
            Tier::B => {
                mode = LabelMode::GhostDot;
                opacity *= 0.62;
            }
            Tier::C | Tier::D => {
                mode = LabelMode::Hidden;
                opacity = 0.0;
            }
        }
    }
    (mode, opacity)
}

fn band(distance_m: f32, limit_m: f32) -> f32 {
    if !limit_m.is_finite() {
        return 1.0;
    }
    if distance_m <= limit_m {
        1.0
    } else if distance_m >= limit_m + 1_000.0 {
        0.0
    } else {
        1.0 - (distance_m - limit_m) / 1_000.0
    }
}

fn cluster<'a>(sorted: &[Item<'a>]) -> Vec<Vec<Item<'a>>> {
    let mut used = vec![false; sorted.len()];
    let mut clusters: Vec<Vec<Item<'a>>> = Vec::new();
    for i in 0..sorted.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut members = vec![clone_item(&sorted[i])];
        let stackable = matches!(sorted[i].mode, LabelMode::Label | LabelMode::Ghost);
        if stackable {
            for j in (i + 1)..sorted.len() {
                if used[j] || members.len() >= 3 {
                    continue;
                }
                if !matches!(sorted[j].mode, LabelMode::Label | LabelMode::Ghost) {
                    continue;
                }
                let near = members.iter().any(|m| {
                    let dx = m.input.x - sorted[j].input.x;
                    let dy = m.input.y - sorted[j].input.y;
                    (dx * dx + dy * dy).sqrt() < 28.0
                });
                if near {
                    used[j] = true;
                    members.push(clone_item(&sorted[j]));
                }
            }
        }
        clusters.push(members);
    }
    clusters.sort_by(|a, b| {
        let ra = a.iter().map(|m| m.rank).min().unwrap();
        let rb = b.iter().map(|m| m.rank).min().unwrap();
        ra.cmp(&rb)
    });
    clusters
}

fn clone_item<'a>(item: &Item<'a>) -> Item<'a> {
    Item {
        input: item.input,
        mode: item.mode,
        opacity: item.opacity,
        selected: item.selected,
        hovered: item.hovered,
        rank: item.rank,
    }
}

#[allow(clippy::too_many_arguments)]
fn try_place(
    members: &[Item<'_>],
    anchor: &Item<'_>,
    show_local: bool,
    mode: LabelMode,
    opacity: f32,
    occupied: &[Rect],
    anchors: &[(f32, f32)],
    viewport: (f32, f32),
    blocked: &[[f32; 4]],
) -> Option<PlacedLabel> {
    let (font, alt_px, local_px) = font_px(anchor.input.tier, anchor.input.distance_m);
    let (tw, th) = measure(members, font, alt_px, local_px, show_local);
    let base = leader_len(anchor.input.tier, anchor.input.distance_m);
    let attempts = [
        Attempt::Above(1.0),
        Attempt::Below(1.0),
        Attempt::Left(1.0),
        Attempt::Right(1.0),
        Attempt::Above(1.6),
        Attempt::Left(1.6),
        Attempt::Right(1.6),
        Attempt::Above(2.0),
        Attempt::Left(2.0),
        Attempt::Right(2.0),
    ];
    for attempt in attempts {
        let length = base * attempt.scale();
        let (box_x, box_y, leader) = attempt.place(
            anchor.input.x,
            anchor.input.y,
            tw,
            th,
            length,
            dot_radius(anchor.input.tier),
        );
        if box_y < 4.0 && !matches!(attempt, Attempt::Below(_)) {
            continue;
        }
        let rect = Rect {
            x: box_x,
            y: box_y,
            w: tw,
            h: th,
        };
        if !inside(rect, viewport) {
            continue;
        }
        if overlaps_blocked(rect, blocked) {
            continue;
        }
        if collides(rect, occupied, anchors, anchor.input.x, anchor.input.y) {
            continue;
        }
        return Some(PlacedLabel {
            anchor_id: anchor.input.id,
            members: member_views(members),
            mode,
            x: anchor.input.x,
            y: anchor.input.y,
            leader,
            opacity,
            font_px: font,
            alt_px,
            local_px,
            dot_radius: dot_radius(anchor.input.tier),
            show_local,
            distance_m: anchor.input.distance_m,
            box_x,
            box_y,
            box_w: tw,
            box_h: th,
        });
    }
    None
}

enum Attempt {
    Above(f32),
    Below(f32),
    Left(f32),
    Right(f32),
}

impl Attempt {
    fn scale(&self) -> f32 {
        match *self {
            Attempt::Above(s) | Attempt::Below(s) | Attempt::Left(s) | Attempt::Right(s) => s,
        }
    }

    fn place(
        &self,
        ax: f32,
        ay: f32,
        tw: f32,
        th: f32,
        length: f32,
        dot: f32,
    ) -> (f32, f32, LeaderStyle) {
        match *self {
            Attempt::Above(_) => (
                ax - tw * 0.5,
                ay - dot - length - th,
                LeaderStyle::Vertical {
                    length,
                    below: false,
                },
            ),
            Attempt::Below(_) => (
                ax - tw * 0.5,
                ay + dot + length,
                LeaderStyle::Vertical {
                    length,
                    below: true,
                },
            ),
            Attempt::Left(_) => (
                ax - length - tw,
                ay - length - th,
                LeaderStyle::Bent {
                    length,
                    side: -length,
                },
            ),
            Attempt::Right(_) => (
                ax + length,
                ay - length - th,
                LeaderStyle::Bent {
                    length,
                    side: length,
                },
            ),
        }
    }
}

/// Breathing room kept around open UI, CSS pixels.
const BLOCKED_MARGIN: f32 = 6.0;

fn overlaps_blocked(rect: Rect, blocked: &[[f32; 4]]) -> bool {
    blocked
        .iter()
        .any(|&[x, y, w, h]| rect.intersects(Rect { x, y, w, h }.inflate(BLOCKED_MARGIN)))
}

/// The summit's own anchor point is under open UI.
fn anchor_is_blocked(x: f32, y: f32, blocked: &[[f32; 4]]) -> bool {
    blocked.iter().any(|&[bx, by, bw, bh]| {
        Rect {
            x: bx,
            y: by,
            w: bw,
            h: bh,
        }
        .contains(x, y)
    })
}

fn inside(rect: Rect, viewport: (f32, f32)) -> bool {
    let (w, h) = viewport;
    rect.x >= 4.0 && rect.y >= 4.0 && rect.x + rect.w <= w - 4.0 && rect.y + rect.h <= h - 4.0
}

fn collides(rect: Rect, occupied: &[Rect], anchors: &[(f32, f32)], own_x: f32, own_y: f32) -> bool {
    let padded = rect.inflate(4.0);
    if occupied.iter().any(|o| padded.intersects(*o)) {
        return true;
    }
    for &(x, y) in anchors {
        if (x - own_x).abs() < 0.5 && (y - own_y).abs() < 0.5 {
            continue;
        }
        if rect.contains(x, y) {
            return true;
        }
    }
    false
}

fn member_views(members: &[Item<'_>]) -> Vec<LabelMember> {
    let mut views: Vec<LabelMember> = members
        .iter()
        .map(|m| LabelMember {
            id: m.input.id,
            name_es: m.input.name_es.clone(),
            name_local: m.input.name_local.clone(),
            altitude_m: m.input.altitude_m,
            altitude_text: format_metres(m.input.altitude_m),
            ele_osm: m.input.ele_osm,
            ele_uiaa: m.input.ele_uiaa,
            tier: m.input.tier,
        })
        .collect();
    views.sort_by(|a, b| {
        b.altitude_m
            .partial_cmp(&a.altitude_m)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    views
}

fn font_px(tier: Tier, distance_m: f32) -> (f32, f32, f32) {
    let base = match tier {
        Tier::A => 17.0,
        Tier::B => 14.0,
        Tier::C | Tier::D => 12.0,
    };
    let km = distance_m / 1000.0;
    let scale = (1.1 - 0.02 * km).clamp(0.85, 1.1);
    let line1 = (base * scale).max(12.0);
    let alt = (line1 - 3.0).max(9.0);
    let local = (line1 - 3.0).max(10.0);
    (line1, alt, local)
}

fn leader_len(tier: Tier, distance_m: f32) -> f32 {
    if distance_m < 600.0 {
        64.0
    } else {
        match tier {
            Tier::A => 48.0,
            Tier::B => 36.0,
            Tier::C | Tier::D => 26.0,
        }
    }
}

fn dot_radius(tier: Tier) -> f32 {
    match tier {
        Tier::A => 4.5,
        Tier::B => 3.6,
        Tier::C => 3.0,
        Tier::D => 2.6,
    }
}

fn measure(members: &[Item<'_>], font: f32, alt: f32, local: f32, show_local: bool) -> (f32, f32) {
    let mut w = 24.0_f32;
    let mut h = 0.0_f32;
    for m in members {
        let name = if m.input.name_es.is_empty() {
            4.0
        } else {
            m.input.name_es.chars().count() as f32 * font * 0.50
        };
        let alt_w = format_metres(m.input.altitude_m).chars().count() as f32 * alt * 0.48;
        w = w.max(name + alt_w + 8.0);
        h += font + 5.0;
        if show_local {
            if let Some(loc) = &m.input.name_local {
                w = w.max(loc.chars().count() as f32 * local * 0.50);
                h += local + 4.0;
            }
        }
    }
    (w + 18.0, h + 8.0)
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn inflate(self, m: f32) -> Self {
        Self {
            x: self.x - m,
            y: self.y - m,
            w: self.w + m * 2.0,
            h: self.h + m * 2.0,
        }
    }

    fn intersects(self, o: Self) -> bool {
        self.x < o.x + o.w && self.x + self.w > o.x && self.y < o.y + o.h && self.y + self.h > o.y
    }

    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.w && y <= self.y + self.h
    }
}

pub fn format_distance_km(metres: f32) -> String {
    let tenths = (metres / 100.0).round() as i32;
    let whole = tenths / 10;
    let frac = tenths.abs() % 10;
    format!("{whole},{frac} km")
}

pub fn altitude_tooltip(uiaa: Option<f64>, osm: Option<f64>, distance_m: f32) -> String {
    let dist = format_distance_km(distance_m);
    match (uiaa, osm) {
        (Some(u), Some(o)) => format!(
            "UIAA {} · OSM {} · {dist}",
            format_metres(u),
            format_metres(o)
        ),
        (Some(u), None) => format!("UIAA {} · {dist}", format_metres(u)),
        (None, Some(o)) => format!("OSM {} · {dist}", format_metres(o)),
        (None, None) => dist,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(id: u64, x: f32, y: f32, tier: Tier, alt: f64, dist: f32) -> LabelInput {
        LabelInput {
            id,
            x,
            y,
            distance_m: dist,
            tier,
            altitude_m: alt,
            ele_osm: Some(alt),
            ele_uiaa: Some(alt),
            name_es: format!("Pico {id}"),
            name_local: Some(format!("Tuca {id}")),
            occluded: false,
            on_screen: true,
        }
    }

    #[test]
    fn distance_and_occlusion_follow_the_tiers() {
        assert_eq!(
            visibility(Tier::A, 20_000.0, false, false, false).0,
            LabelMode::Label
        );
        assert_eq!(
            visibility(Tier::B, 8_000.0, false, false, false).0,
            LabelMode::Label
        );
        assert_eq!(
            visibility(Tier::B, 12_000.0, false, false, false).0,
            LabelMode::Dot
        );
        assert_eq!(
            visibility(Tier::B, 19_500.0, false, false, false).0,
            LabelMode::Hidden
        );
        assert_eq!(
            visibility(Tier::C, 4_000.0, false, false, false).0,
            LabelMode::Label
        );
        assert_eq!(
            visibility(Tier::C, 7_000.0, false, false, false).0,
            LabelMode::Dot
        );
        assert_eq!(
            visibility(Tier::D, 1_000.0, false, false, false).0,
            LabelMode::Dot
        );
        assert_eq!(
            visibility(Tier::D, 1_000.0, false, true, false).0,
            LabelMode::Label
        );
        assert_eq!(
            visibility(Tier::D, 4_000.0, false, false, false).0,
            LabelMode::Hidden
        );

        assert_eq!(
            visibility(Tier::A, 5_000.0, true, false, false).0,
            LabelMode::Ghost
        );
        assert!((visibility(Tier::A, 5_000.0, true, false, false).1 - 0.62).abs() < 0.01);
        assert_eq!(
            visibility(Tier::B, 5_000.0, true, false, false).0,
            LabelMode::GhostDot
        );
        assert_eq!(
            visibility(Tier::B, 5_000.0, true, true, false).0,
            LabelMode::Ghost
        );
        assert_eq!(
            visibility(Tier::C, 3_000.0, true, false, false).0,
            LabelMode::Hidden
        );
    }

    #[test]
    fn nearby_summits_stack_by_altitude_and_hide_local_names() {
        let mut layout = LabelLayout::new();
        let inputs = vec![
            peak(1, 200.0, 200.0, Tier::B, 3350.0, 4000.0),
            peak(2, 210.0, 206.0, Tier::B, 3355.0, 4000.0),
        ];
        let _ = layout.place(&inputs, (800.0, 600.0), 0.0, None);
        let placed = layout.place(&inputs, (800.0, 600.0), 200.0, None);
        let stack = placed
            .iter()
            .find(|p| p.members.len() == 2)
            .expect("one stack");
        assert_eq!(stack.members[0].altitude_m, 3355.0);
        assert_eq!(stack.members[1].id, 1);
        assert!(!stack.show_local);
        assert_eq!(stack.mode, LabelMode::Label);
        assert!(placed.iter().filter(|p| p.mode == LabelMode::Label).count() == 1);
    }

    #[test]
    fn a_hovered_stack_shows_local_names() {
        let mut layout = LabelLayout::new();
        let inputs = vec![
            peak(1, 200.0, 200.0, Tier::B, 3350.0, 4000.0),
            peak(2, 212.0, 200.0, Tier::B, 3355.0, 4000.0),
        ];
        let placed = layout.place(&inputs, (800.0, 600.0), 500.0, Some(1));
        let stack = placed.iter().find(|p| p.members.len() == 2).unwrap();
        assert!(stack.show_local);
    }

    #[test]
    fn a_label_waits_150ms_before_it_appears() {
        let mut layout = LabelLayout::new();
        let inputs = vec![peak(1, 400.0, 300.0, Tier::A, 3404.0, 5000.0)];
        let first = layout.place(&inputs, (800.0, 600.0), 0.0, None);
        assert_eq!(first[0].mode, LabelMode::Dot);
        let later = layout.place(&inputs, (800.0, 600.0), 160.0, None);
        assert_eq!(later[0].mode, LabelMode::Label);
        assert!(matches!(
            later[0].leader,
            LeaderStyle::Vertical { below: false, .. }
        ));
    }

    #[test]
    fn a_label_that_would_leave_the_top_flips_below() {
        let mut layout = LabelLayout::new();
        let inputs = vec![peak(7, 200.0, 30.0, Tier::A, 3404.0, 2000.0)];
        let placed = layout.place(&inputs, (800.0, 600.0), 500.0, None);
        assert!(
            matches!(placed[0].leader, LeaderStyle::Vertical { below: true, .. }),
            "{:?}",
            placed[0].leader
        );
    }

    #[test]
    fn an_unplaceable_label_falls_back_to_a_dot() {
        let mut layout = LabelLayout::new();
        let inputs = vec![peak(3, 20.0, 20.0, Tier::A, 3404.0, 2000.0)];
        let placed = layout.place(&inputs, (50.0, 50.0), 500.0, None);
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].mode, LabelMode::Dot);
    }

    #[test]
    fn selecting_a_summit_is_exposed_for_the_peak_card() {
        let mut layout = LabelLayout::new();
        assert_eq!(layout.selected(), None);
        layout.select(Some(4_252_339_778));
        assert_eq!(layout.selected(), Some(4_252_339_778));
        layout.select(None);
        assert_eq!(layout.selected(), None);
    }

    #[test]
    fn a_summit_under_the_open_card_is_not_drawn() {
        let mut layout = LabelLayout::new();
        layout.set_blocked(&[[588.0, 16.0, 356.0, 280.0]]);
        let covered = vec![peak(1, 760.0, 140.0, Tier::A, 3404.0, 2000.0)];
        let _ = layout.place(&covered, (960.0, 540.0), 0.0, None);
        let placed = layout.place(&covered, (960.0, 540.0), 200.0, None);
        // The anchor itself is under the card: nothing is drawn for it.
        assert!(placed.is_empty(), "{placed:?}");

        let mut open = LabelLayout::new();
        let clear = vec![peak(2, 200.0, 240.0, Tier::A, 3404.0, 2000.0)];
        let _ = open.place(&clear, (960.0, 540.0), 0.0, None);
        let placed = open.place(&clear, (960.0, 540.0), 200.0, None);
        assert_eq!(placed[0].mode, LabelMode::Label);
    }

    #[test]
    fn every_open_panel_keeps_labels_clear() {
        let viewport = (960.0, 540.0);
        let left_panel = [16.0, 72.0, 290.0, 320.0];
        let banner = [262.0, 14.0, 436.0, 50.0];
        let card = [560.0, 16.0, 384.0, 400.0];
        let mut layout = LabelLayout::new();
        layout.set_blocked(&[left_panel, banner, card]);
        let inputs = vec![
            // Anchor under the left panel: not drawn at all.
            peak(1, 120.0, 200.0, Tier::A, 3404.0, 2000.0),
            // Anchor under the banner.
            peak(2, 400.0, 30.0, Tier::A, 3300.0, 2000.0),
            // Anchor under the right card.
            peak(3, 800.0, 200.0, Tier::A, 3200.0, 2000.0),
            // Anchor just right of the left panel: its text would run into
            // the panel on the left, so it must go right or above.
            peak(4, 330.0, 300.0, Tier::A, 3100.0, 2000.0),
            // Free space.
            peak(5, 440.0, 470.0, Tier::A, 3000.0, 2000.0),
        ];
        let _ = layout.place(&inputs, viewport, 0.0, None);
        let placed = layout.place(&inputs, viewport, 200.0, None);
        let ids: Vec<u64> = placed.iter().map(|p| p.anchor_id).collect();
        assert!(
            !ids.contains(&1) && !ids.contains(&2) && !ids.contains(&3),
            "{ids:?}"
        );
        for label in placed.iter().filter(|p| p.box_w > 0.0) {
            let rect = Rect {
                x: label.box_x,
                y: label.box_y,
                w: label.box_w,
                h: label.box_h,
            };
            for &[x, y, w, h] in &[left_panel, banner, card] {
                assert!(
                    !rect.intersects(Rect { x, y, w, h }),
                    "label {} overlaps a panel: {rect:?}",
                    label.anchor_id
                );
            }
        }
        assert!(ids.contains(&4) && ids.contains(&5));
        // Closing everything brings the hidden summits back.
        layout.set_blocked(&[]);
        let placed = layout.place(&inputs, viewport, 400.0, None);
        assert_eq!(placed.len(), 5);
    }

    #[test]
    fn tooltip_quotes_both_altitudes() {
        let tip = altitude_tooltip(Some(3404.0), Some(3404.0), 9000.0);
        assert_eq!(
            tip,
            "UIAA 3\u{202f}404\u{202f}m · OSM 3\u{202f}404\u{202f}m · 9,0 km"
        );
    }
}
