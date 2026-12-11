//! What this tab sends, decided at each tick of the ceiling frequency.
//!
//! Positions only while moving: a position when the player moved more than
//! 0.2 m, turned more than 4° or changed mode since the last packet; after
//! 1.0 s of stillness, one final position, then nothing until it moves or
//! changes mode again. There is no position heartbeat: an account stays
//! present through its Presence heartbeat (`regulator::PresenceBudget`); a
//! visitor, who cannot write Presence, sends a liveness packet without
//! position (`alive`) every 20 s while still (orchestrator's
//! interpretation). A hidden tab sends one pause packet, then nothing for
//! an account and a pause every 20 s for a visitor. Closing sends a leave
//! packet at best. A newcomer on the channel gets one position at once
//! ([`Emitter::force`]), since a still player sends nothing.

use super::packet::{Body, Packet, Pose};
use super::spec::*;
use super::{heading_delta, PlayMode, Role};

/// The local position as broadcast (no height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalSample {
    /// Metres east and north in the massif frame.
    pub x: f64,
    pub y: f64,
    pub heading_deg: f64,
    pub mode: PlayMode,
    /// Index of the replay multiplier, 0 outside the replay.
    pub replay_step: u8,
}

/// The situation at this frame.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// This tab's clock (`performance.now()`), ms.
    pub now_ms: f64,
    /// Period of the ceiling frequency, ms.
    pub period_ms: f64,
    /// `document.hidden`.
    pub hidden: bool,
    pub role: Role,
}

#[derive(Clone, Debug, Default)]
pub struct Emitter {
    seq: u64,
    /// Last position sent.
    last: Option<LocalSample>,
    /// Last time a movement (or a newcomer) made a position go out.
    moved_ms: f64,
    /// The final position of a stop was sent: nothing until it moves.
    idle: bool,
    /// Last packet of any kind (visitor liveness).
    last_any_ms: f64,
    next_tick_ms: f64,
    pause_sent_ms: Option<f64>,
    forced: bool,
    /// Packets sent (debug hook).
    pub sent: u64,
}

impl Emitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Someone new arrived: one position at the next tick, whatever moved.
    pub fn force(&mut self) {
        self.forced = true;
    }

    /// Back to a fresh state (new connection); the sequence keeps growing.
    pub fn reset(&mut self) {
        self.last = None;
        self.moved_ms = 0.0;
        self.idle = false;
        self.last_any_ms = 0.0;
        self.next_tick_ms = 0.0;
        self.pause_sent_ms = None;
        self.forced = false;
    }

    /// Stopped: the final position went out, no position until it moves.
    pub fn idle(&self) -> bool {
        self.idle
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.sent += 1;
        self.seq
    }

    fn pose(&mut self, s: &LocalSample, now_ms: f64) -> Pose {
        Pose {
            seq: self.next_seq(),
            t_ms: now_ms,
            x: s.x,
            y: s.y,
            heading_deg: s.heading_deg,
            mode: s.mode,
            replay_step: if s.mode == PlayMode::TrailReplay {
                s.replay_step
            } else {
                0
            },
        }
    }

    fn changed(&self, s: &LocalSample) -> bool {
        let Some(last) = &self.last else {
            return true;
        };
        (s.x - last.x).hypot(s.y - last.y) > SEND_MOVE_M
            || heading_delta(last.heading_deg, s.heading_deg).abs() > SEND_TURN_DEG
            || s.mode != last.mode
            || s.replay_step != last.replay_step
    }

    fn position(&mut self, id: &str, s: &LocalSample, now: f64) -> Packet {
        let pose = self.pose(s, now);
        self.last = Some(*s);
        self.last_any_ms = now;
        Packet {
            id: id.to_string(),
            body: Body::Position(pose),
        }
    }

    /// The packet to send now, if any.
    pub fn decide(&mut self, id: &str, s: &LocalSample, ctx: &Context) -> Option<Packet> {
        let now = ctx.now_ms;
        if ctx.hidden {
            let due = match (self.pause_sent_ms, ctx.role) {
                (None, _) => true,
                (Some(at), Role::Visitor) => now - at >= VISITOR_ALIVE_MS,
                (Some(_), Role::Account) => false,
            };
            if !due {
                return None;
            }
            self.pause_sent_ms = Some(now);
            let pose = self.pose(s, now);
            self.last = Some(*s);
            self.last_any_ms = now;
            return Some(Packet {
                id: id.to_string(),
                body: Body::Pause(pose),
            });
        }
        if self.pause_sent_ms.take().is_some() {
            // Visible again: where it is, at once.
            self.idle = false;
            self.moved_ms = now;
            return Some(self.position(id, s, now));
        }
        if now < self.next_tick_ms {
            return None;
        }
        // Next tick one period later; a late frame does not bunch packets.
        self.next_tick_ms = if now - self.next_tick_ms > ctx.period_ms {
            now + ctx.period_ms
        } else {
            self.next_tick_ms + ctx.period_ms
        };
        // US-32 (PO 32.2): beyond ×1 the autoplay sends one last position
        // with mode « autoplay », then no position at all until it comes
        // back to ×1, the hand or the end; the Presence (or, for a visitor,
        // the liveness packet) keeps it listed.
        let frozen = s.mode == PlayMode::TrailAutoplay
            && self.last.is_some_and(|l| l.mode == PlayMode::TrailAutoplay);
        if frozen {
            self.forced = false;
            self.idle = true;
            if ctx.role == Role::Visitor && now - self.last_any_ms >= VISITOR_ALIVE_MS {
                self.last_any_ms = now;
                return Some(Packet {
                    id: id.to_string(),
                    body: Body::Alive {
                        seq: self.next_seq(),
                        t_ms: now,
                    },
                });
            }
            return None;
        }
        if self.forced || self.changed(s) {
            self.forced = false;
            self.idle = false;
            self.moved_ms = now;
            return Some(self.position(id, s, now));
        }
        if !self.idle {
            if now - self.moved_ms >= IDLE_AFTER_MS {
                // Still for 1 s: the one final position.
                self.idle = true;
                return Some(self.position(id, s, now));
            }
            return None;
        }
        if ctx.role == Role::Visitor && now - self.last_any_ms >= VISITOR_ALIVE_MS {
            self.last_any_ms = now;
            return Some(Packet {
                id: id.to_string(),
                body: Body::Alive {
                    seq: self.next_seq(),
                    t_ms: now,
                },
            });
        }
        None
    }

    /// The leave packet `pagehide` would send now (next sequence, not
    /// consumed): kept by the transport, which cannot wait for a frame.
    pub fn leave_preview(&self, id: &str, now_ms: f64) -> Packet {
        Packet {
            id: id.to_string(),
            body: Body::Leave {
                seq: self.seq + 1,
                t_ms: now_ms,
            },
        }
    }

    /// The leave packet (closing the tab, going invisible, leaving).
    pub fn leave(&mut self, id: &str, now_ms: f64) -> Packet {
        Packet {
            id: id.to_string(),
            body: Body::Leave {
                seq: self.next_seq(),
                t_ms: now_ms,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, heading: f64) -> LocalSample {
        LocalSample {
            x,
            y: 0.0,
            heading_deg: heading,
            mode: PlayMode::Ground,
            replay_step: 0,
        }
    }

    fn ctx(now: f64) -> Context {
        Context {
            now_ms: now,
            period_ms: 200.0,
            hidden: false,
            role: Role::Account,
        }
    }

    fn visitor(now: f64) -> Context {
        Context {
            role: Role::Visitor,
            ..ctx(now)
        }
    }

    /// Runs 60 fps frames from `from` to `to` ms, returns the packets sent
    /// with their times.
    fn run(
        e: &mut Emitter,
        from: f64,
        to: f64,
        mut sample: impl FnMut(f64) -> LocalSample,
        c: impl Fn(f64) -> Context,
    ) -> Vec<(f64, Body)> {
        let mut out = Vec::new();
        let mut t = from;
        while t < to {
            if let Some(p) = e.decide("me", &sample(t), &c(t)) {
                out.push((t, p.body));
            }
            t += 1000.0 / 60.0;
        }
        out
    }

    fn positions(sent: &[(f64, Body)]) -> usize {
        sent.iter()
            .filter(|(_, b)| matches!(b, Body::Position(_)))
            .count()
    }

    #[test]
    fn moving_sends_at_the_ceiling_frequency() {
        let mut e = Emitter::new();
        // 3 m/s: 0.6 m per 200 ms tick.
        let sent = run(&mut e, 0.0, 2_000.0, |t| at(t * 0.003, 0.0), ctx);
        assert!((9..=11).contains(&sent.len()), "{sent:?}");
        // Frames fall on the 200 ms grid within one frame.
        for pair in sent.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= 200.0 - 1000.0 / 60.0 - 1e-6);
        }
        // At 1 Hz (8 players), one per second.
        let mut e = Emitter::new();
        let slow = |t| Context {
            period_ms: 1_000.0,
            ..ctx(t)
        };
        let sent = run(&mut e, 0.0, 5_000.0, |t| at(t * 0.003, 0.0), slow);
        assert_eq!(sent.len(), 5, "{sent:?}");
    }

    #[test]
    fn still_for_1_s_one_final_packet_then_nothing_for_60_s() {
        let mut e = Emitter::new();
        // Moves for 2 s, then stands still for 60 s.
        let walk = |t: f64| at(t.min(2_000.0) * 0.003, 0.0);
        let sent = run(&mut e, 0.0, 62_000.0, walk, ctx);
        let after_stop: Vec<f64> = sent
            .iter()
            .filter(|(t, _)| *t > 2_100.0)
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(after_stop.len(), 1, "{after_stop:?}");
        assert!(
            (3_000.0..3_300.0).contains(&after_stop[0]),
            "final at {}",
            after_stop[0]
        );
        assert!(e.idle());
        // Exactly one final packet when it never moved at all either.
        let mut e = Emitter::new();
        let sent = run(&mut e, 0.0, 60_000.0, |_| at(5.0, 90.0), ctx);
        assert_eq!(
            sent.len(),
            2,
            "first position, then the final one: {sent:?}"
        );
    }

    #[test]
    fn no_position_heartbeat_below_the_thresholds() {
        // 0.15 m and 3° are below the thresholds: no packet for them.
        let mut e = Emitter::new();
        let sent = run(
            &mut e,
            0.0,
            30_000.0,
            |t| {
                at(
                    if t > 5_000.0 { 0.15 } else { 0.0 },
                    if t > 9_000.0 { 3.0 } else { 0.0 },
                )
            },
            ctx,
        );
        assert_eq!(sent.len(), 2, "{sent:?}");
        // A visitor still: positions stop too, only liveness every 20 s.
        let mut e = Emitter::new();
        let sent = run(&mut e, 0.0, 61_500.0, |_| at(5.0, 90.0), visitor);
        assert_eq!(positions(&sent), 2);
        let alive: Vec<f64> = sent
            .iter()
            .filter(|(_, b)| matches!(b, Body::Alive { .. }))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(alive.len(), 3, "{alive:?}");
        assert!((alive[1] - alive[0] - 20_000.0).abs() < 250.0);
    }

    #[test]
    fn movement_or_mode_change_resumes_at_once() {
        let mut e = Emitter::new();
        run(&mut e, 0.0, 5_000.0, |_| at(0.0, 0.0), ctx);
        assert!(e.idle());
        // A step of 0.3 m: the next tick sends.
        let p = e.decide("me", &at(0.3, 0.0), &ctx(5_200.0)).unwrap();
        assert!(matches!(p.body, Body::Position(_)));
        assert!(!e.idle());
        run(&mut e, 5_400.0, 9_000.0, |_| at(0.3, 0.0), ctx);
        assert!(e.idle());
        let mut s = at(0.3, 0.0);
        s.mode = PlayMode::Map;
        assert!(e.decide("me", &s, &ctx(9_200.0)).is_some());
        // Turning more than 4°.
        run(&mut e, 9_400.0, 12_000.0, |_| s, ctx);
        s.heading_deg = 5.0;
        assert!(e.decide("me", &s, &ctx(12_200.0)).is_some());
    }

    #[test]
    fn turning_or_changing_mode_sends() {
        let mut e = Emitter::new();
        assert!(e.decide("me", &at(0.0, 0.0), &ctx(0.0)).is_some());
        assert!(e.decide("me", &at(0.0, 5.0), &ctx(200.0)).is_some());
        let mut s = at(0.0, 5.0);
        s.mode = PlayMode::Map;
        assert!(e.decide("me", &s, &ctx(400.0)).is_some());
        assert!(e.decide("me", &s, &ctx(600.0)).is_none());
        s.mode = PlayMode::TrailReplay;
        s.replay_step = 4;
        let p = e.decide("me", &s, &ctx(800.0)).unwrap();
        let Body::Position(pose) = p.body else {
            panic!()
        };
        assert_eq!(pose.replay_step, 4);
        assert_eq!(pose.seq, 4);
    }

    #[test]
    fn a_newcomer_gets_one_position_from_a_still_player() {
        let mut e = Emitter::new();
        run(&mut e, 0.0, 10_000.0, |_| at(0.0, 0.0), ctx);
        assert!(e.idle());
        e.force();
        assert!(e.decide("me", &at(0.0, 0.0), &ctx(10_200.0)).is_some());
        let sent = run(&mut e, 10_400.0, 40_000.0, |_| at(0.0, 0.0), ctx);
        assert_eq!(sent.len(), 1, "then the final one only: {sent:?}");
    }

    #[test]
    fn hidden_account_sends_one_pause_then_nothing() {
        let mut e = Emitter::new();
        let hidden = |t| Context {
            hidden: true,
            ..ctx(t)
        };
        let sent = run(&mut e, 0.0, 60_000.0, |_| at(0.0, 0.0), hidden);
        assert_eq!(sent.len(), 1);
        assert!(matches!(sent[0].1, Body::Pause(_)));
        // Visible again: a position at once.
        let p = e.decide("me", &at(0.0, 0.0), &ctx(60_010.0)).unwrap();
        assert!(matches!(p.body, Body::Position(_)));
    }

    #[test]
    fn hidden_visitor_sends_a_pause_every_20_s() {
        let mut e = Emitter::new();
        let hidden = |t| Context {
            hidden: true,
            ..visitor(t)
        };
        let sent = run(&mut e, 0.0, 60_000.0, |_| at(0.0, 0.0), hidden);
        assert_eq!(sent.len(), 3, "{sent:?}");
        assert!(sent.iter().all(|(_, b)| matches!(b, Body::Pause(_))));
    }

    #[test]
    fn leave_takes_the_next_sequence() {
        let mut e = Emitter::new();
        e.decide("me", &at(0.0, 0.0), &ctx(0.0));
        assert_eq!(e.leave_preview("me", 5.0).seq(), 2);
        assert_eq!(e.leave_preview("me", 5.0).seq(), 2);
        let leave = e.leave("me", 10.0);
        assert_eq!(leave.seq(), 2);
        assert_eq!(e.sent, 2);
    }

    /// US-32: beyond ×1, one last position of mode « autoplay », then no
    /// position while the runner keeps moving; back to ×1 the broadcast
    /// resumes at the next tick.
    #[test]
    fn autoplay_beyond_x1_sends_one_packet_then_nothing() {
        let mut e = Emitter::new();
        let trail = |x: f64, mode: PlayMode| LocalSample { mode, ..at(x, 0.0) };
        let sent = run(
            &mut e,
            0.0,
            1_000.0,
            |t| trail(t * 0.003, PlayMode::TrailFree),
            ctx,
        );
        assert!(positions(&sent) > 3);
        // ×20: 50 m/s of simulated running.
        let auto = run(
            &mut e,
            1_000.0,
            31_000.0,
            |t| trail(t * 0.05, PlayMode::TrailAutoplay),
            ctx,
        );
        assert_eq!(positions(&auto), 1, "{auto:?}");
        match &auto[0].1 {
            Body::Position(p) => assert_eq!(p.mode, PlayMode::TrailAutoplay),
            b => panic!("{b:?}"),
        }
        assert!(e.idle());
        // A newcomer does not get a position either.
        e.force();
        let more = run(
            &mut e,
            31_000.0,
            32_000.0,
            |t| trail(t * 0.05, PlayMode::TrailAutoplay),
            ctx,
        );
        assert_eq!(positions(&more), 0);
        // A visitor stays alive without position.
        let mut v = Emitter::new();
        run(
            &mut v,
            0.0,
            500.0,
            |t| trail(t * 0.05, PlayMode::TrailAutoplay),
            visitor,
        );
        let alive = run(
            &mut v,
            500.0,
            45_000.0,
            |t| trail(t * 0.05, PlayMode::TrailAutoplay),
            visitor,
        );
        assert_eq!(positions(&alive), 0);
        assert!(alive.iter().any(|(_, b)| matches!(b, Body::Alive { .. })));
        // Back to ×1 (mode Course libre): a position within 1 s.
        let back = run(
            &mut e,
            32_000.0,
            33_000.0,
            |t| trail(t * 0.003, PlayMode::TrailFree),
            ctx,
        );
        let first = back
            .iter()
            .find(|(_, b)| matches!(b, Body::Position(_)))
            .map(|(t, _)| *t);
        assert!(first.is_some_and(|t| t < 33_000.0), "{back:?}");
    }
}
