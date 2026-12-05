//! Incremental re-drape of the OSM trails and the GPX tracks on the height
//! tiles that arrive or leave (US-23), once per frame.
//!
//! Child module of `app`. The span bookkeeping, the queue and the budget are
//! `pyren3d_terrain::redrape`; this file feeds it the tile changes noted by
//! `app_relief`, and applies the new heights: the lifted points and only the
//! changed ways' segments for the trails, the draped parts and the ribbons
//! for the tracks, and the replay's metre samples for the active track.
//!
//! Statistics: a re-drape moves the geometry only. A track's distance, D+,
//! D−, altitudes and profile stay those computed when it was imported or
//! loaded, and so does the replay's cumulative D+ (built with them). This is
//! the least risky choice: the figures on the card, in the Traces list, in
//! storage and on the server do not jitter while fine tiles stream in and out
//! with the camera, and the replay's D+ still ends on the card's figure.

use pyren3d_terrain::{
    ground_height_and_level, mark_lines, max_line_gap, max_queued_gap, pending_spans, redrape_step,
    RedrapeLine, REDRAPE_GAP_SAMPLES, REDRAPE_POINTS_PER_FRAME, RIBBON_LIFT_M,
};

use super::App;

/// The debug figures are refreshed at most this often while spans drain.
const PUBLISH_EVERY_FRAMES: u64 = 15;

/// Running totals, for `pyren3dTrailsInfo().redrape`.
#[derive(Default)]
pub(super) struct RedrapeCounters {
    frame: u64,
    tile_changes: u64,
    trail_segments: u64,
    track_segments: u64,
    timeline_refreshes: u64,
    /// Largest |line − ground| (heights without lift) and the points checked,
    /// measured when the queue drains or every `PUBLISH_EVERY_FRAMES`.
    trail_gap: (f32, usize),
    track_gap: (f32, usize),
    /// The same over the spans just queued by a tile change, before their
    /// re-drape: the last measure and the largest seen.
    trail_queued_gap: (f32, f32),
    track_queued_gap: (f32, f32),
    last_publish: u64,
}

impl App {
    /// Tile changes → queued spans → a budgeted re-drape → new geometry.
    /// Before `tracks_frame`, so the ribbons rebuilt there carry it.
    pub(super) fn redrape_frame(&mut self) {
        self.redrape.frame += 1;
        let changes = std::mem::take(&mut self.tile_changes);
        let mut queued = 0;
        for change in &changes {
            queued += mark_lines(self.trail_state.lines.iter_mut(), &self.layout, *change);
            queued += mark_lines(
                self.track_state
                    .tracks
                    .iter_mut()
                    .flat_map(|t| t.lines.iter_mut()),
                &self.layout,
                *change,
            );
        }
        self.redrape.tile_changes += changes.len() as u64;
        if queued > 0 {
            self.measure_queued_gaps();
        }
        let due = self.redrape.frame - self.redrape.last_publish >= PUBLISH_EVERY_FRAMES;
        if queued > 0 && due {
            // The gap before this frame's re-drape, for the hook.
            self.publish_redrape();
        }
        if self.pending_redrape() == 0 {
            return;
        }
        // GPX tracks first: few, and the replay follows one of them.
        let used = self.redrape_tracks(REDRAPE_POINTS_PER_FRAME);
        self.redrape_trails(REDRAPE_POINTS_PER_FRAME.saturating_sub(used));
        let drained = self.pending_redrape() == 0;
        if drained || self.redrape.frame - self.redrape.last_publish >= PUBLISH_EVERY_FRAMES {
            self.publish_redrape();
        }
    }

    fn pending_redrape(&self) -> usize {
        pending_spans(&self.trail_state.lines)
            + pending_spans(self.track_state.tracks.iter().flat_map(|t| t.lines.iter()))
    }

    /// Returns the points sampled.
    fn redrape_tracks(&mut self, budget: usize) -> usize {
        let index: Vec<(usize, usize)> = self
            .track_state
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(t, track)| (0..track.lines.len()).map(move |p| (t, p)))
            .collect();
        let report = {
            let layout = &self.layout;
            let heights = &self.heights;
            redrape_step(
                self.track_state
                    .tracks
                    .iter_mut()
                    .flat_map(|t| t.lines.iter_mut()),
                budget,
                |x, y| ground_height_and_level(layout, heights, x, y),
            )
        };
        for (line, range) in report.changed {
            let Some(&(t, p)) = index.get(line) else {
                continue;
            };
            let track = &mut self.track_state.tracks[t];
            let (Some(part), Some(world), Some(redraped)) = (
                track.draped.parts.get_mut(p),
                track.world.get_mut(p),
                track.lines.get(p),
            ) else {
                continue;
            };
            redraped.copy_heights(range.clone(), part);
            for k in range.clone() {
                if let (Some(w), Some(q)) = (world.get_mut(k), part.get(k)) {
                    w[1] = q.h + RIBBON_LIFT_M;
                }
            }
            if self
                .trail
                .refresh_track_heights(&track.stored.id, &track.draped.parts, p, range)
            {
                self.redrape.timeline_refreshes += 1;
            }
            // The ribbons are a few thousand vertices: rebuilt whole, once.
            self.track_state.ribbons_dirty = true;
        }
        self.redrape.track_segments += report.segments as u64;
        report.points
    }

    fn redrape_trails(&mut self, budget: usize) {
        if budget == 0 {
            return;
        }
        let report = {
            let layout = &self.layout;
            let heights = &self.heights;
            redrape_step(self.trail_state.lines.iter_mut(), budget, |x, y| {
                ground_height_and_level(layout, heights, x, y)
            })
        };
        let mut reupload = false;
        for (index, range) in report.changed {
            reupload |= !self.redraped_trail(index, range);
        }
        if reupload {
            self.reupload_trails();
        }
        self.redrape.trail_segments += report.segments as u64;
    }

    /// Measures the line–ground gaps (draped heights against the finest
    /// loaded ground) on an even sample of points.
    pub(super) fn update_redrape_gaps(&mut self) {
        let layout = &self.layout;
        let heights = &self.heights;
        let ground = |x: f64, y: f64| ground_height_and_level(layout, heights, x, y).map(|g| g.0);
        self.redrape.trail_gap = max_line_gap(&self.trail_state.lines, ground, REDRAPE_GAP_SAMPLES);
        let tracks: Vec<&RedrapeLine> = self
            .track_state
            .tracks
            .iter()
            .flat_map(|t| t.lines.iter())
            .collect();
        self.redrape.track_gap = max_line_gap(tracks, ground, REDRAPE_GAP_SAMPLES);
    }

    /// The gap the queued spans are about to close.
    fn measure_queued_gaps(&mut self) {
        let layout = &self.layout;
        let heights = &self.heights;
        let ground = |x: f64, y: f64| ground_height_and_level(layout, heights, x, y).map(|g| g.0);
        let c = &mut self.redrape;
        let trails = max_queued_gap(&self.trail_state.lines, ground);
        let tracks = max_queued_gap(
            self.track_state.tracks.iter().flat_map(|t| t.lines.iter()),
            ground,
        );
        c.trail_queued_gap = (trails, c.trail_queued_gap.1.max(trails));
        c.track_queued_gap = (tracks, c.track_queued_gap.1.max(tracks));
    }

    fn publish_redrape(&mut self) {
        self.redrape.last_publish = self.redrape.frame;
        self.update_redrape_gaps();
        self.publish_trails_info();
    }

    /// The `redrape` object of `pyren3dTrailsInfo()`.
    pub(super) fn redrape_info(&self) -> serde_json::Value {
        let c = &self.redrape;
        let tracks_pending =
            pending_spans(self.track_state.tracks.iter().flat_map(|t| t.lines.iter()));
        let round = |m: f32| (f64::from(m) * 100.0).round() / 100.0;
        serde_json::json!({
            "budgetPoints": REDRAPE_POINTS_PER_FRAME,
            "tileChanges": c.tile_changes,
            "pendingSpans": pending_spans(&self.trail_state.lines) + tracks_pending,
            "timelineRefreshes": c.timeline_refreshes,
            "trails": {
                "redrapedSegments": c.trail_segments,
                "pendingSpans": pending_spans(&self.trail_state.lines),
                "maxGapM": round(c.trail_gap.0),
                "gapSamples": c.trail_gap.1,
                "lastQueuedGapM": round(c.trail_queued_gap.0),
                "maxQueuedGapM": round(c.trail_queued_gap.1),
            },
            "tracks": {
                "redrapedSegments": c.track_segments,
                "pendingSpans": tracks_pending,
                "maxGapM": round(c.track_gap.0),
                "gapSamples": c.track_gap.1,
                "lastQueuedGapM": round(c.track_queued_gap.0),
                "maxQueuedGapM": round(c.track_queued_gap.1),
            },
        })
    }
}
