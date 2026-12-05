//! Incremental re-draping of the OSM trails and the GPX tracks (US-23).
//!
//! Lines are draped once, on the height tiles loaded at that moment (often the
//! coarse GLO-30 base). The fine MDT05 tiles stream in later near the camera,
//! and leave on eviction or when « Détail du relief » goes down. Each draped
//! line is cut into spans of [`REDRAPE_SPAN_SEGMENTS`] segments; a span knows
//! its horizontal box and the coarsest and finest quadtree levels its heights
//! were sampled from. A tile change queues the spans whose box meets the tile
//! and whose levels it makes stale (a finer tile arrived, or a tile they used
//! left). Queued spans are sampled again, a bounded number of points per frame
//! ([`REDRAPE_POINTS_PER_FRAME`]), and only those points change.
//!
//! Positions never change, only heights: the number of points, the distances
//! and everything indexed by point (the GPU segments, the replay timing) keep
//! their layout.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use crate::quadtree::{QuadtreeLayout, TileId};
use crate::track::DrapedPoint;

/// Segments per span, the unit of re-draping: about 320 m of path at the
/// 20 m drape spacing.
pub const REDRAPE_SPAN_SEGMENTS: usize = 16;
/// Height samples taken again per frame, all lines together. A span is never
/// split, so a frame may go over by less than one span; at least one span is
/// done per frame while any is queued.
pub const REDRAPE_POINTS_PER_FRAME: usize = 1_024;
/// Debug hook only: points checked against the ground for the line–ground
/// gap, spread evenly along the lines.
pub const REDRAPE_GAP_SAMPLES: usize = 2_000;

/// A height tile that arrived or left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileChange {
    Loaded(TileId),
    Unloaded(TileId),
}

#[derive(Clone, Debug, PartialEq)]
struct Span {
    /// Point indices, inclusive; neighbouring spans share their end point.
    start: usize,
    end: usize,
    min: [f64; 2],
    max: [f64; 2],
    /// Coarsest and finest level behind the span's heights (0 for a point the
    /// heightmap could not answer).
    min_level: u32,
    max_level: u32,
    queued: bool,
}

/// One draped polyline (a trail way, or one part of a GPX track): local
/// positions (X east, Y north), ground heights before any ribbon lift, and
/// the spans.
#[derive(Clone, Debug, PartialEq)]
pub struct RedrapeLine {
    xy: Vec<[f64; 2]>,
    heights: Vec<f32>,
    spans: Vec<Span>,
    queued: usize,
}

impl RedrapeLine {
    /// From draped points and the level of each (`drape_track_with_levels`).
    /// A missing level counts as 0.
    pub fn new(points: &[DrapedPoint], levels: &[u32]) -> Self {
        let xy: Vec<[f64; 2]> = points.iter().map(|p| [p.x, p.y]).collect();
        let heights = points.iter().map(|p| p.h).collect();
        let level = |i: usize| levels.get(i).copied().unwrap_or(0);
        let mut spans = Vec::new();
        let n = xy.len();
        let mut start = 0;
        while start < n {
            let end = (start + REDRAPE_SPAN_SEGMENTS).min(n - 1);
            let mut span = Span {
                start,
                end,
                min: [f64::INFINITY; 2],
                max: [f64::NEG_INFINITY; 2],
                min_level: u32::MAX,
                max_level: 0,
                queued: false,
            };
            for (i, p) in xy.iter().enumerate().take(end + 1).skip(start) {
                for axis in 0..2 {
                    span.min[axis] = span.min[axis].min(p[axis]);
                    span.max[axis] = span.max[axis].max(p[axis]);
                }
                span.min_level = span.min_level.min(level(i));
                span.max_level = span.max_level.max(level(i));
            }
            spans.push(span);
            if end + 1 >= n {
                break;
            }
            start = end;
        }
        Self {
            xy,
            heights,
            spans,
            queued: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.xy.len()
    }

    pub fn is_empty(&self) -> bool {
        self.xy.is_empty()
    }

    /// Ground heights, metres, without lift.
    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    /// Spans waiting for a re-drape.
    pub fn pending(&self) -> usize {
        self.queued
    }

    /// Queues the spans `change` makes stale: their box meets the tile and,
    /// for an arrival, some of their heights come from a coarser level; for a
    /// departure, some come from that level or finer. Returns how many spans
    /// were newly queued.
    pub fn mark(&mut self, layout: &QuadtreeLayout, change: TileChange) -> usize {
        let (id, loaded) = match change {
            TileChange::Loaded(id) => (id, true),
            TileChange::Unloaded(id) => (id, false),
        };
        let (x0, y0) = layout.tile_origin(id);
        let size = layout.tile_size(id.level);
        let (x1, y1) = (x0 + size, y0 + size);
        let mut newly = 0;
        for span in &mut self.spans {
            if span.queued
                || span.max[0] < x0
                || span.min[0] > x1
                || span.max[1] < y0
                || span.min[1] > y1
            {
                continue;
            }
            let stale = if loaded {
                span.min_level < id.level
            } else {
                span.max_level >= id.level
            };
            if stale {
                span.queued = true;
                newly += 1;
            }
        }
        self.queued += newly;
        newly
    }

    /// Samples the first queued span again. A point the heightmap cannot
    /// answer keeps its height. Returns the re-sampled point range, or
    /// `None` when nothing is queued.
    pub fn redrape_next(
        &mut self,
        sample: &impl Fn(f64, f64) -> Option<(f32, u32)>,
    ) -> Option<RangeInclusive<usize>> {
        let span = self.spans.iter_mut().find(|s| s.queued)?;
        span.queued = false;
        self.queued -= 1;
        span.min_level = u32::MAX;
        span.max_level = 0;
        for i in span.start..=span.end {
            let [x, y] = self.xy[i];
            let level = match sample(x, y) {
                Some((h, level)) => {
                    self.heights[i] = h;
                    level
                }
                None => 0,
            };
            span.min_level = span.min_level.min(level);
            span.max_level = span.max_level.max(level);
        }
        Some(span.start..=span.end)
    }

    /// Writes this line's heights over `range` into draped points of the same
    /// line (positions untouched).
    pub fn copy_heights(&self, range: RangeInclusive<usize>, points: &mut [DrapedPoint]) {
        for i in range {
            if let (Some(p), Some(&h)) = (points.get_mut(i), self.heights.get(i)) {
                p.h = h;
            }
        }
    }
}

/// What one frame of re-draping did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RedrapeReport {
    /// Spans and segments re-draped, points sampled.
    pub spans: usize,
    pub segments: usize,
    pub points: usize,
    /// Per line (its index in the iteration), the union of its re-sampled
    /// point ranges, in line order.
    pub changed: Vec<(usize, RangeInclusive<usize>)>,
}

/// Queues, on every line, the spans `change` makes stale. Returns how many.
pub fn mark_lines<'a>(
    lines: impl IntoIterator<Item = &'a mut RedrapeLine>,
    layout: &QuadtreeLayout,
    change: TileChange,
) -> usize {
    lines.into_iter().map(|l| l.mark(layout, change)).sum()
}

/// Spans still queued over all lines.
pub fn pending_spans<'a>(lines: impl IntoIterator<Item = &'a RedrapeLine>) -> usize {
    lines.into_iter().map(RedrapeLine::pending).sum()
}

/// One frame of re-draping: queued spans, line after line, until
/// `budget_points` samples are taken (a started span is finished).
pub fn redrape_step<'a>(
    lines: impl IntoIterator<Item = &'a mut RedrapeLine>,
    budget_points: usize,
    sample: impl Fn(f64, f64) -> Option<(f32, u32)>,
) -> RedrapeReport {
    let mut report = RedrapeReport::default();
    let mut ranges: HashMap<usize, RangeInclusive<usize>> = HashMap::new();
    for (index, line) in lines.into_iter().enumerate() {
        if report.points >= budget_points {
            break;
        }
        while line.pending() > 0 && report.points < budget_points {
            let Some(range) = line.redrape_next(&sample) else {
                break;
            };
            report.spans += 1;
            report.segments += range.end() - range.start();
            report.points += range.end() - range.start() + 1;
            ranges
                .entry(index)
                .and_modify(|r| *r = *r.start().min(range.start())..=*r.end().max(range.end()))
                .or_insert(range);
        }
    }
    let mut changed: Vec<(usize, RangeInclusive<usize>)> = ranges.into_iter().collect();
    changed.sort_by_key(|(index, _)| *index);
    report.changed = changed;
    report
}

/// Largest |line − ground| (heights without lift) over at most
/// `max_samples` points spread evenly along all lines, and the number of
/// points checked. For the debug hook: it reaches 0 once every span near the
/// loaded tiles is re-draped.
pub fn max_line_gap<'a>(
    lines: impl IntoIterator<Item = &'a RedrapeLine> + Clone,
    ground: impl Fn(f64, f64) -> Option<f32>,
    max_samples: usize,
) -> (f32, usize) {
    let total: usize = lines.clone().into_iter().map(RedrapeLine::len).sum();
    let stride = total.div_ceil(max_samples.max(1)).max(1);
    let mut k = 0usize;
    let mut worst = 0.0f32;
    let mut checked = 0;
    for line in lines {
        for (p, &h) in line.xy.iter().zip(&line.heights) {
            if k.is_multiple_of(stride) {
                if let Some(g) = ground(p[0], p[1]) {
                    worst = worst.max((h - g).abs());
                    checked += 1;
                }
            }
            k += 1;
        }
    }
    (worst, checked)
}

/// Largest |line − ground| over the points of the spans still queued, the
/// gap a re-drape is about to close (debug hook: measured right after a
/// tile change, before the re-drape). 0 when nothing is queued.
pub fn max_queued_gap<'a>(
    lines: impl IntoIterator<Item = &'a RedrapeLine>,
    ground: impl Fn(f64, f64) -> Option<f32>,
) -> f32 {
    let mut worst = 0.0f32;
    for line in lines {
        for span in line.spans.iter().filter(|s| s.queued) {
            for i in span.start..=span.end {
                let [x, y] = line.xy[i];
                if let Some(g) = ground(x, y) {
                    worst = worst.max((line.heights[i] - g).abs());
                }
            }
        }
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::meters_to_u16;
    use crate::ground::ground_height_and_level;
    use crate::track::{drape_track_with_levels, RIBBON_LIFT_M};
    use crate::LocalProjection;

    /// A 4 km root, 2 levels: level 0 is a 1 000 m flat plateau, level 2
    /// tiles (1 km) carry a ridge 8 m higher, a slope eastwards.
    fn layout() -> QuadtreeLayout {
        QuadtreeLayout {
            projection: LocalProjection::local_equirectangular(0.65, 42.6),
            origin_x: 0.0,
            origin_y: 0.0,
            root_size_m: 4_000.0,
            max_level: 2,
            segments: 4,
        }
    }

    fn coarse_value(_x: f64, _y: f64) -> f32 {
        1_000.0
    }

    fn fine_value(x: f64, _y: f64) -> f32 {
        1_008.0 + (x / 100.0) as f32
    }

    fn tile(layout: &QuadtreeLayout, id: TileId, value: fn(f64, f64) -> f32) -> Vec<u16> {
        let n = layout.samples() as usize;
        let (ox, oy) = layout.tile_origin(id);
        let step = layout.tile_size(id.level) / f64::from(layout.segments);
        let mut out = Vec::with_capacity(n * n);
        // Rows from north to south, as the tile format stores them.
        for row in 0..n {
            for col in 0..n {
                let x = ox + col as f64 * step;
                let y = oy + (n - 1 - row) as f64 * step;
                out.push(meters_to_u16(value(x, y)));
            }
        }
        out
    }

    fn coarse_tiles(layout: &QuadtreeLayout) -> HashMap<TileId, Vec<u16>> {
        let root = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        HashMap::from([(root, tile(layout, root, coarse_value))])
    }

    fn fine_id(x: u32, y: u32) -> TileId {
        TileId { level: 2, x, y }
    }

    /// Two lines: one east–west across the south-west fine tile and beyond,
    /// one far north-east that never meets it.
    fn lines(tiles: &HashMap<TileId, Vec<u16>>, layout: &QuadtreeLayout) -> Vec<RedrapeLine> {
        let parts = [
            vec![(100.0, 500.0), (2_900.0, 500.0)],
            vec![(2_500.0, 3_500.0), (3_900.0, 3_600.0)],
        ];
        parts
            .iter()
            .map(|part| {
                let (draped, levels) = drape_track_with_levels(
                    std::slice::from_ref(part),
                    |x, y| ground_height_and_level(layout, tiles, x, y),
                    0.0,
                );
                RedrapeLine::new(&draped.parts[0], &levels[0])
            })
            .collect()
    }

    fn gap(line: &RedrapeLine, layout: &QuadtreeLayout, tiles: &HashMap<TileId, Vec<u16>>) -> f32 {
        max_line_gap(
            std::slice::from_ref(line),
            |x, y| ground_height_and_level(layout, tiles, x, y).map(|(h, _)| h),
            usize::MAX,
        )
        .0
    }

    #[test]
    fn spans_cover_the_line_and_share_their_ends() {
        let layout = layout();
        let tiles = coarse_tiles(&layout);
        let line = &lines(&tiles, &layout)[0];
        // 2 800 m at 20 m: 141 points, 140 segments, 9 spans of ≤ 16.
        assert_eq!(line.len(), 141);
        assert_eq!(line.spans.len(), 9);
        assert_eq!(line.spans[0].start, 0);
        assert_eq!(line.spans.last().unwrap().end, 140);
        for pair in line.spans.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        assert!(line
            .spans
            .iter()
            .all(|s| s.end - s.start <= REDRAPE_SPAN_SEGMENTS));
        assert!(line
            .spans
            .iter()
            .all(|s| s.min_level == 0 && s.max_level == 0));
    }

    #[test]
    fn a_fine_tile_queues_only_the_spans_over_it() {
        let layout = layout();
        let tiles = coarse_tiles(&layout);
        let mut lines = lines(&tiles, &layout);
        // Fine tile 2/0/0 covers x, y in [0, 1 000].
        let queued = mark_lines(&mut lines, &layout, TileChange::Loaded(fine_id(0, 0)));
        // Points 0..=45 (x 100 to 1 000) lie in spans 0, 1 and 2 (0..=48).
        assert_eq!(queued, 3);
        assert_eq!(lines[0].pending(), 3);
        assert_eq!(lines[1].pending(), 0);
        // Marking again does not queue twice.
        assert_eq!(
            mark_lines(&mut lines, &layout, TileChange::Loaded(fine_id(0, 0))),
            0
        );
        // An arrival no finer than the spans' heights queues nothing.
        let root = TileId {
            level: 0,
            x: 0,
            y: 0,
        };
        let mut fresh = self::lines(&tiles, &layout);
        assert_eq!(mark_lines(&mut fresh, &layout, TileChange::Loaded(root)), 0);
    }

    #[test]
    fn re_draping_brings_the_line_onto_the_fine_ground() {
        let layout = layout();
        let mut tiles = coarse_tiles(&layout);
        let mut lines = lines(&tiles, &layout);
        let before: Vec<Vec<f32>> = lines.iter().map(|l| l.heights().to_vec()).collect();
        let id = fine_id(0, 0);
        tiles.insert(id, tile(&layout, id, fine_value));
        // Before: the line sits on the plateau, 8 m and more under the fine ground.
        assert!(gap(&lines[0], &layout, &tiles) > 8.0);
        mark_lines(&mut lines, &layout, TileChange::Loaded(id));
        let ground = |x: f64, y: f64| ground_height_and_level(&layout, &tiles, x, y).map(|g| g.0);
        assert!(max_queued_gap(&lines, ground) > 8.0);
        let report = redrape_step(&mut lines, usize::MAX, |x, y| {
            ground_height_and_level(&layout, &tiles, x, y)
        });
        assert_eq!(report.spans, 3);
        assert_eq!(report.segments, 48);
        assert_eq!(report.changed, vec![(0, 0..=48)]);
        assert_eq!(pending_spans(&lines), 0);
        assert_eq!(max_queued_gap(&lines, ground), 0.0);
        // After: on the ground within a centimetre (u16 quantisation).
        assert!(gap(&lines[0], &layout, &tiles) < 0.05);
        // Points outside the re-draped spans are bit for bit the same.
        assert_eq!(lines[0].heights()[49..], before[0][49..]);
        assert_eq!(lines[1].heights(), &before[1][..]);
        // The spans over the tile now know they use level 2.
        assert!(lines[0].spans[..2].iter().all(|s| s.min_level == 2));
        // The same tile again only queues span 2, which straddles the tile
        // edge and keeps coarse heights beyond it.
        assert_eq!(mark_lines(&mut lines, &layout, TileChange::Loaded(id)), 1);
    }

    #[test]
    fn the_frame_budget_is_respected_and_the_queue_drains() {
        let layout = layout();
        let mut tiles = coarse_tiles(&layout);
        let mut lines = lines(&tiles, &layout);
        for (x, y) in [(0, 0), (1, 0), (2, 0)] {
            let id = fine_id(x, y);
            tiles.insert(id, tile(&layout, id, fine_value));
            mark_lines(&mut lines, &layout, TileChange::Loaded(id));
        }
        assert_eq!(pending_spans(&lines), 9);
        let sample = |x: f64, y: f64| ground_height_and_level(&layout, &tiles, x, y);
        let budget = 40;
        let mut frames = 0;
        let mut segments = 0;
        while pending_spans(&lines) > 0 {
            let report = redrape_step(&mut lines, budget, sample);
            // Never more than the budget plus one span.
            assert!(report.points < budget + REDRAPE_SPAN_SEGMENTS + 1);
            assert!(report.spans >= 1, "progress every frame");
            segments += report.segments;
            frames += 1;
            assert!(frames < 100);
        }
        assert_eq!(segments, 140);
        // 9 spans of 17 points, 3 per frame under a 40-point budget.
        assert_eq!(frames, 3);
        assert!(gap(&lines[0], &layout, &tiles) < 0.05);
        // A zero budget does nothing.
        mark_lines(&mut lines, &layout, TileChange::Unloaded(fine_id(0, 0)));
        assert_eq!(redrape_step(&mut lines, 0, sample).spans, 0);
    }

    #[test]
    fn an_evicted_tile_sends_the_line_back_to_the_coarse_ground() {
        let layout = layout();
        let mut tiles = coarse_tiles(&layout);
        let id = fine_id(0, 0);
        tiles.insert(id, tile(&layout, id, fine_value));
        let mut lines = lines(&tiles, &layout);
        assert!(gap(&lines[0], &layout, &tiles) < 0.05);
        tiles.remove(&id);
        let unrelated = mark_lines(&mut lines, &layout, TileChange::Unloaded(fine_id(3, 3)));
        assert_eq!(unrelated, 0);
        assert_eq!(mark_lines(&mut lines, &layout, TileChange::Unloaded(id)), 3);
        redrape_step(&mut lines, usize::MAX, |x, y| {
            ground_height_and_level(&layout, &tiles, x, y)
        });
        assert!(gap(&lines[0], &layout, &tiles) < 0.05);
        assert!((lines[0].heights()[0] - 1_000.0).abs() < 0.05);
    }

    #[test]
    fn heights_copy_into_draped_points_and_keep_the_lift_contract() {
        let layout = layout();
        let mut tiles = coarse_tiles(&layout);
        let (mut draped, levels) = drape_track_with_levels(
            &[vec![(100.0, 500.0), (900.0, 500.0)]],
            |x, y| ground_height_and_level(&layout, &tiles, x, y),
            0.0,
        );
        let mut line = RedrapeLine::new(&draped.parts[0], &levels[0]);
        let id = fine_id(0, 0);
        tiles.insert(id, tile(&layout, id, fine_value));
        line.mark(&layout, TileChange::Loaded(id));
        let report = redrape_step(std::iter::once(&mut line), usize::MAX, |x, y| {
            ground_height_and_level(&layout, &tiles, x, y)
        });
        let (_, range) = report.changed[0].clone();
        let distances: Vec<f64> = draped.parts[0].iter().map(|p| p.d).collect();
        line.copy_heights(range, &mut draped.parts[0]);
        for (p, d) in draped.parts[0].iter().zip(distances) {
            assert_eq!(p.d, d);
            let ground = ground_height_and_level(&layout, &tiles, p.x, p.y)
                .unwrap()
                .0;
            // The ribbon is the draped height plus the lift, as before.
            assert!(((p.h + RIBBON_LIFT_M) - (ground + RIBBON_LIFT_M)).abs() < 0.05);
        }
    }
}
