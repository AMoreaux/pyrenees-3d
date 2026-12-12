//! US-33 « Passe UX globale »: the pure part of the terrain loading bar
//! (S-5). The page counts the relief and orthophoto tiles in flight each
//! frame; this state turns that into a batch « loaded / requested » and
//! decides when the thin bar at the top of the viewport shows.

/// A batch smaller than this (a few tiles while panning) does not show the
/// bar, except the first one, at startup (designer choice).
pub const MIN_VISIBLE_BATCH: u64 = 8;
/// Nothing settled for this long (a slow or unreachable tile server): the
/// bar steps aside until a tile arrives, seconds (designer choice).
pub const STALL_S: f64 = 12.0;

/// The loading bar's state, fed once per frame with the tiles in flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadProgress {
    /// Tiles settled (loaded, failed or dropped) since the batch began.
    done: u64,
    /// In flight at the last frame.
    last: u64,
    active: bool,
    /// Until the first batch ends: the startup load always shows.
    startup: bool,
    /// When a tile last settled (or the batch began), seconds.
    moved_s: f64,
}

impl Default for LoadProgress {
    fn default() -> Self {
        Self {
            done: 0,
            last: 0,
            active: false,
            startup: true,
            moved_s: 0.0,
        }
    }
}

/// What the bar shows this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadView {
    pub visible: bool,
    /// 0 … 1, loaded / requested in the current batch (1 when idle).
    pub progress: f64,
    pub loaded: u64,
    pub requested: u64,
}

impl LoadProgress {
    /// One frame at `now_s` with `in_flight` tiles requested and not yet
    /// settled. A batch begins when something is in flight and ends when
    /// nothing is; a drop in the count is that many tiles settled, a rise
    /// that many more requested (so requested = loaded + in flight).
    pub fn update(&mut self, in_flight: usize, now_s: f64) -> LoadView {
        let now = in_flight as u64;
        if !self.active {
            if now == 0 {
                return self.idle();
            }
            self.active = true;
            self.done = 0;
            self.last = now;
            self.moved_s = now_s;
        }
        if now < self.last {
            self.done += self.last - now;
            self.moved_s = now_s;
        }
        self.last = now;
        if now == 0 {
            self.active = false;
            self.startup = false;
            return self.idle();
        }
        let requested = self.done + now;
        LoadView {
            visible: (self.startup || requested >= MIN_VISIBLE_BATCH)
                && now_s - self.moved_s < STALL_S,
            progress: self.done as f64 / requested as f64,
            loaded: self.done,
            requested,
        }
    }

    #[cfg(test)]
    fn update_t(&mut self, in_flight: usize) -> LoadView {
        self.update(in_flight, 0.0)
    }

    fn idle(&self) -> LoadView {
        LoadView {
            visible: false,
            progress: 1.0,
            loaded: self.done,
            requested: self.done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_batch_shows_and_reaches_one() {
        let mut p = LoadProgress::default();
        let v = p.update_t(0);
        assert!(!v.visible);
        let v = p.update_t(4);
        // Startup: shown even for a small batch.
        assert!(v.visible);
        assert_eq!((v.loaded, v.requested), (0, 4));
        let v = p.update_t(3);
        assert_eq!((v.loaded, v.requested), (1, 4));
        assert!((v.progress - 0.25).abs() < 1e-9);
        // More requested on the way: the total grows.
        let v = p.update_t(6);
        assert_eq!((v.loaded, v.requested), (1, 7));
        let v = p.update_t(0);
        assert!(!v.visible);
        assert_eq!(v.progress, 1.0);
        assert_eq!(v.loaded, 7);
    }

    #[test]
    fn small_batches_after_startup_stay_hidden_big_ones_show() {
        let mut p = LoadProgress::default();
        p.update_t(2);
        p.update_t(0);
        // Panning: three tiles, no bar.
        assert!(!p.update_t(3).visible);
        assert!(!p.update_t(1).visible);
        p.update_t(0);
        // A detail change: twenty tiles, the bar, its progress growing.
        let v = p.update_t(20);
        assert!(v.visible);
        assert_eq!(v.progress, 0.0);
        let v = p.update_t(10);
        assert!(v.visible);
        assert!((v.progress - 0.5).abs() < 1e-9);
        assert!(!p.update_t(0).visible);
    }

    /// A tile server that never answers: the bar steps aside after
    /// `STALL_S`, and comes back when a tile settles.
    #[test]
    fn a_stalled_batch_hides_the_bar() {
        let mut p = LoadProgress::default();
        assert!(p.update(6, 1.0).visible);
        assert!(p.update(6, 1.0 + STALL_S - 0.5).visible);
        assert!(!p.update(6, 1.0 + STALL_S + 0.5).visible);
        let v = p.update(5, 30.0);
        assert!(v.visible);
        assert_eq!(v.loaded, 1);
    }
}
