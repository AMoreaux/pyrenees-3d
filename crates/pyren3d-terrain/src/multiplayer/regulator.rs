//! Throughput regulator: `f × n × (n + 1) ≤ 80` events per second, the cap
//! of 8 visible broadcasters, the one-step back-off after a `tenant_events`
//! disconnection, and the Presence call budget.

use std::collections::VecDeque;

use super::spec::*;

/// Index in [`STEPS_HZ`] for `n` visible broadcasters (this tab included
/// when it broadcasts), before any back-off.
pub fn step_for(n: usize) -> usize {
    match n {
        0..=3 => 0,
        4 => 1,
        5 => 2,
        6 => 3,
        _ => 4,
    }
}

/// Frequency for `n` broadcasters with `backoff` extra steps.
pub fn step_hz(n: usize, backoff: usize) -> f64 {
    STEPS_HZ[(step_for(n) + backoff).min(STEPS_HZ.len() - 1)]
}

/// Events per second with `n` broadcasters at `f` Hz and one reserved
/// invisible listener: `f × n × (n + 1)`.
pub fn events_per_s(f: f64, n: usize) -> f64 {
    f * (n * (n + 1)) as f64
}

/// The frequency ceiling and its back-off.
#[derive(Clone, Debug, Default)]
pub struct Regulator {
    backoff_until_ms: Option<f64>,
}

impl Regulator {
    /// A `tenant_events` disconnection or a rate error: one step down for
    /// 60 s (a second error restarts the 60 s, still one step).
    pub fn rate_error(&mut self, now_ms: f64) {
        self.backoff_until_ms = Some(now_ms + BACKOFF_MS);
    }

    pub fn backing_off(&self, now_ms: f64) -> bool {
        self.backoff_until_ms.is_some_and(|until| now_ms < until)
    }

    pub fn hz(&self, n: usize, now_ms: f64) -> f64 {
        step_hz(n, usize::from(self.backing_off(now_ms)))
    }

    /// Period of the ceiling frequency, ms.
    pub fn period_ms(&self, n: usize, now_ms: f64) -> f64 {
        1_000.0 / self.hz(n, now_ms)
    }
}

/// The cap of 8: is this tab admitted as a broadcaster?
///
/// The first 8 arrived broadcast. On joining, a tab that already hears 8
/// other active broadcasters stays suspended (« Position suspendue (8 au
/// maximum) ») and keeps receiving; it is admitted as soon as fewer than 8
/// others are active. Once admitted it keeps its place until it leaves
/// (no flapping when a ninth arrives later: that one is suspended).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admission {
    admitted: bool,
}

impl Admission {
    pub fn update(&mut self, other_active_broadcasters: usize) -> bool {
        if !self.admitted && other_active_broadcasters < MAX_BROADCASTERS {
            self.admitted = true;
        }
        self.admitted
    }

    pub fn admitted(&self) -> bool {
        self.admitted
    }

    /// Leaving the channel (or going invisible) gives the place back.
    pub fn reset(&mut self) {
        self.admitted = false;
    }
}

/// Presence calls (`track`, `untrack`), never more than 5 per 30 s:
/// becoming visible again while fewer than 4 are in the window, the
/// 20 s heartbeat of a still account at most twice per window and only
/// while fewer than 3 are in it, so an Invisible toggle (`untrack`, then
/// `track`) always fits.
#[derive(Clone, Debug, Default)]
pub struct PresenceBudget {
    /// (instant, heartbeat)
    calls: VecDeque<(f64, bool)>,
}

impl PresenceBudget {
    fn prune(&mut self, now_ms: f64) {
        while self
            .calls
            .front()
            .is_some_and(|&(t, _)| now_ms - t >= PRESENCE_WINDOW_MS)
        {
            self.calls.pop_front();
        }
    }

    /// Instant from which a `track` (becoming visible) is allowed (`now_ms`
    /// when it is).
    pub fn next_allowed(&mut self, now_ms: f64) -> f64 {
        self.prune(now_ms);
        if self.calls.len() < PRESENCE_CALLS {
            now_ms
        } else {
            self.calls[self.calls.len() - PRESENCE_CALLS].0 + PRESENCE_WINDOW_MS
        }
    }

    /// Records a call. Going invisible (`untrack`) is always made, even over
    /// the budget: privacy first.
    pub fn record(&mut self, now_ms: f64) {
        self.prune(now_ms);
        self.calls.push_back((now_ms, false));
    }

    /// The Presence heartbeat of a still account: due 20 s after the last
    /// `track`, and allowed by the budget. Records the call when it says yes.
    pub fn heartbeat(&mut self, last_track_ms: f64, now_ms: f64) -> bool {
        if now_ms - last_track_ms < PRESENCE_HEARTBEAT_MS {
            return false;
        }
        self.prune(now_ms);
        let beats = self.calls.iter().filter(|(_, h)| *h).count();
        if beats >= PRESENCE_HEARTBEAT_CALLS || self.calls.len() >= PRESENCE_CALLS_MAX - 2 {
            return false;
        }
        self.calls.push_back((now_ms, true));
        true
    }

    pub fn calls_in_window(&mut self, now_ms: f64) -> usize {
        self.prune(now_ms);
        self.calls.len()
    }
}

/// Events per second actually seen (sent + received), over a sliding
/// window, for the debug hook and the acceptance measure.
#[derive(Clone, Debug, Default)]
pub struct RateMeter {
    events: VecDeque<f64>,
}

impl RateMeter {
    pub const WINDOW_MS: f64 = 5_000.0;

    pub fn record(&mut self, now_ms: f64) {
        self.events.push_back(now_ms);
        self.prune(now_ms);
    }

    fn prune(&mut self, now_ms: f64) {
        while self
            .events
            .front()
            .is_some_and(|&t| now_ms - t > Self::WINDOW_MS)
        {
            self.events.pop_front();
        }
    }

    pub fn per_s(&mut self, now_ms: f64) -> f64 {
        self.prune(now_ms);
        self.events.len() as f64 / (Self::WINDOW_MS / 1_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_steps_follow_the_page() {
        let hz: Vec<f64> = (1..=8).map(|n| step_hz(n, 0)).collect();
        assert_eq!(hz, vec![5.0, 5.0, 5.0, 3.0, 2.0, 1.5, 1.0, 1.0]);
        assert_eq!(events_per_s(5.0, 3), 60.0);
        assert_eq!(events_per_s(3.0, 4), 60.0);
        assert_eq!(events_per_s(2.0, 5), 60.0);
        assert_eq!(events_per_s(1.5, 6), 63.0);
        assert_eq!(events_per_s(1.0, 8), 72.0);
        // Without the regulator, 5 players at 5 Hz would be 125 + listener.
        assert!(events_per_s(5.0, 5) > EVENTS_BUDGET_PER_S);
    }

    #[test]
    fn five_moving_players_run_at_2_hz_under_80_events() {
        let r = Regulator::default();
        assert_eq!(r.hz(5, 0.0), 2.0);
        assert!(events_per_s(r.hz(5, 0.0), 5) <= 80.0);
    }

    #[test]
    fn rate_error_backs_off_one_step_for_60_s() {
        let mut r = Regulator::default();
        r.rate_error(1_000.0);
        assert_eq!(r.hz(2, 1_000.0), 3.0);
        assert_eq!(r.hz(4, 30_000.0), 2.0);
        assert_eq!(r.hz(8, 30_000.0), 1.0, "never below the last step");
        assert_eq!(r.hz(2, 61_000.0), 5.0);
        assert_eq!(r.period_ms(2, 61_000.0), 200.0);
        r.rate_error(61_000.0);
        assert_eq!(r.hz(2, 100_000.0), 3.0);
    }

    #[test]
    fn the_ninth_broadcaster_waits_and_keeps_its_place_once_admitted() {
        let mut ninth = Admission::default();
        assert!(!ninth.update(8));
        assert!(!ninth.admitted());
        assert!(ninth.update(7));
        // A tenth arriving does not push the admitted one out.
        assert!(ninth.update(8));
        ninth.reset();
        assert!(!ninth.update(9));
        let mut first = Admission::default();
        assert!(first.update(0));
    }

    #[test]
    fn presence_budget_allows_4_calls_per_30_s() {
        let mut b = PresenceBudget::default();
        for t in [0.0, 1_000.0, 2_000.0, 3_000.0] {
            assert_eq!(b.next_allowed(t), t);
            b.record(t);
        }
        assert_eq!(b.next_allowed(4_000.0), 30_000.0);
        assert_eq!(b.next_allowed(30_000.0), 30_000.0);
        assert_eq!(b.calls_in_window(30_500.0), 3);
    }

    #[test]
    fn presence_heartbeat_every_20_s_at_most_2_per_30_s() {
        let mut b = PresenceBudget::default();
        b.record(0.0); // the first `track`
        let mut last = 0.0;
        let mut beats = Vec::new();
        let mut t = 0.0;
        while t < 300_000.0 {
            if b.heartbeat(last, t) {
                beats.push(t);
                last = t;
            }
            t += 500.0;
        }
        assert_eq!(beats.first(), Some(&20_000.0));
        for pair in beats.windows(2) {
            assert_eq!(pair[1] - pair[0], 20_000.0);
        }
        for &start in &beats {
            let in_window = beats
                .iter()
                .filter(|&&x| x >= start && x < start + PRESENCE_WINDOW_MS)
                .count();
            assert!(in_window <= PRESENCE_HEARTBEAT_CALLS);
        }
        // Not due before 20 s.
        assert!(!b.heartbeat(last, last + 19_999.0));
    }

    #[test]
    fn heartbeats_leave_room_for_the_invisible_toggle() {
        // Worst case: 2 heartbeats in the window, then the toggle.
        let mut b = PresenceBudget::default();
        assert!(b.heartbeat(-20_000.0, 0.0));
        assert!(b.heartbeat(0.0, 20_000.0));
        assert!(!b.heartbeat(20_000.0, 25_000.0), "not due");
        b.record(25_500.0); // untrack (going invisible)
        assert_eq!(b.next_allowed(26_000.0), 26_000.0, "track allowed at once");
        b.record(26_000.0); // track (visible again)
        assert!(b.calls_in_window(26_000.0) <= PRESENCE_CALLS_MAX);
        // A third heartbeat would not fit: refused while 3+ calls are there.
        assert!(!b.heartbeat(0.0, 29_000.0));
    }

    #[test]
    fn rate_meter_counts_over_5_s() {
        let mut m = RateMeter::default();
        for i in 0..50 {
            m.record(f64::from(i) * 100.0);
        }
        assert_eq!(m.per_s(4_900.0), 10.0);
        assert_eq!(m.per_s(20_000.0), 0.0);
    }
}
