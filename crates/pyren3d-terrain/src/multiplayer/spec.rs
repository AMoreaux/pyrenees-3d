//! Every number of the US-24 design spec, in one place.

/// The one Realtime channel (private: `config: { private: true }`).
pub const CHANNEL: &str = "monde-maladeta";
/// Broadcast event of every packet.
pub const EVENT: &str = "p";
/// Version of the packet format and of the Presence payload.
pub const VERSION: u64 = 1;

/// Outfits, distinct from the US-11 tracks, the accent and the photo cyan.
pub const PALETTE: [&str; 8] = [
    "#1E74D6", "#D8262E", "#2EB872", "#F2F1EA", "#7A4A28", "#17663F", "#5B2470", "#2F3339",
];

// --- regulator ---------------------------------------------------------

/// `f × n × (n + 1)` stays at or under this many events per second (80 % of
/// the Free plan's 100).
pub const EVENTS_BUDGET_PER_S: f64 = 80.0;
/// Frequency steps, Hz: 5 up to 3 broadcasters, 3 at 4, 2 at 5, 1.5 at 6,
/// 1 at 7 and 8.
pub const STEPS_HZ: [f64; 5] = [5.0, 3.0, 2.0, 1.5, 1.0];
/// At most this many visible broadcasters; the next one only receives.
pub const MAX_BROADCASTERS: usize = 8;
/// After a `tenant_events` disconnection or a rate error: one step down for
/// this long.
pub const BACKOFF_MS: f64 = 60_000.0;
/// Presence calls (`track`, `untrack`) per client in [`PRESENCE_WINDOW_MS`]:
/// the Realtime limit, never exceeded.
pub const PRESENCE_CALLS_MAX: usize = 5;
/// Becoming visible again (`track`) is made while fewer than this many
/// calls are in the window (the page's « 4 appels au plus par 30 s »).
pub const PRESENCE_CALLS: usize = 4;
pub const PRESENCE_WINDOW_MS: f64 = 30_000.0;
/// Accounts re-`track` the same payload this often to stay present while
/// still (no position heartbeat), ms…
pub const PRESENCE_HEARTBEAT_MS: f64 = 20_000.0;
/// … at most this many heartbeat calls per window, and only while the
/// window holds fewer than `PRESENCE_CALLS_MAX − 2` calls: an Invisible
/// toggle (`untrack` then `track`) always fits under the limit of 5.
pub const PRESENCE_HEARTBEAT_CALLS: usize = 2;

// --- emission ----------------------------------------------------------

/// Send when the position moved more than this since the last packet, m.
pub const SEND_MOVE_M: f64 = 0.2;
/// … or the heading turned more than this, degrees.
pub const SEND_TURN_DEG: f64 = 4.0;
/// Positions are sent only while moving: still this long (under 0.2 m and
/// 4°, same mode since the last packet), one final position, then nothing.
/// No position heartbeat.
pub const IDLE_AFTER_MS: f64 = 1_000.0;
/// A visitor (no Presence) sends a liveness packet without position this
/// often while still; hidden, its pause packet repeats as often, ms (an
/// account sends one pause and relies on its Presence heartbeat).
pub const VISITOR_ALIVE_MS: f64 = 20_000.0;

// --- packets -----------------------------------------------------------

/// Longest packet accepted, bytes of JSON text.
pub const MAX_PACKET_BYTES: usize = 200;
/// Longest identifier (a UUID is 36).
pub const MAX_ID_CHARS: usize = 64;
/// Positions within ±100 km of the massif origin, decimetres.
pub const MAX_COORD_DM: i64 = 1_000_000;
/// Heading steps of 2°: 0..=179.
pub const HEADING_STEP_DEG: f64 = 2.0;
/// Longest first name shown.
pub const NAME_MAX_CHARS: usize = 24;

// --- interpolation -----------------------------------------------------

/// Packets kept for the clock offset.
pub const OFFSET_WINDOW: usize = 20;
/// Render delay beyond the period: D = period + this, ms (300 ms at 5 Hz).
pub const DELAY_EXTRA_MS: f64 = 100.0;
/// Past the last sample: extrapolate this long, then freeze, ms.
pub const EXTRAPOLATE_MS: f64 = 200.0;
/// A correction up to this many metres is caught up smoothly…
pub const CATCH_UP_MAX_M: f64 = 15.0;
/// … in this long, ms;
pub const CATCH_UP_MS: f64 = 250.0;
/// beyond, a re-sync with a cross-fade this long, ms.
pub const RESYNC_FADE_MS: f64 = 150.0;
/// Speed for the animation clips, smoothed over this long, ms.
pub const SPEED_SMOOTH_MS: f64 = 500.0;
/// Samples kept per player.
pub const MAX_SAMPLES: usize = 32;

// --- presence and timeouts -----------------------------------------------

/// A clean leave fades out in this long, ms.
pub const LEAVE_FADE_MS: f64 = 600.0;
/// An account in Presence is never « Signal perdu » for sending nothing: a
/// still player stays at its last position. Its leave from Presence (a
/// clean leave or the Presence timeout) fades it out.
///
/// A visitor (orchestrator's interpretation, visitors cannot write
/// Presence): without any packet (position, liveness or pause) for this
/// long, « Signal perdu », ms…
pub const VISITOR_LOST_MS: f64 = 45_000.0;
/// … and removed after this long, ms.
pub const VISITOR_REMOVED_MS: f64 = 60_000.0;
/// A paused visitor is removed after this long, ms.
pub const VISITOR_PAUSE_REMOVED_MS: f64 = 45_000.0;
/// Local connection lost: the others are removed after this long, ms.
pub const OFFLINE_REMOVED_MS: f64 = 10_000.0;
/// First-run information pill, seconds.
pub const FIRST_RUN_PILL_S: f64 = 6.0;

// --- bodies, markers and labels ------------------------------------------

/// Body LOD: full mesh LOD0 under this distance, m…
pub const LOD0_M: f64 = 25.0;
/// … LOD1 under this, m (the 2 full meshes are the nearest under it)…
pub const LOD1_M: f64 = 80.0;
/// … tinted impostor under this, m; beyond, the marker alone.
pub const IMPOSTOR_M: f64 = 400.0;
/// Full meshes of other players at most.
pub const MAX_MESHES: usize = 2;
/// Hysteresis of the LOD thresholds, share.
pub const LOD_HYSTERESIS: f64 = 0.05;
/// Fade between body LODs, ms.
pub const LOD_FADE_MS: f64 = 300.0;
/// Apparent speed above which a replayed runner is an impostor or a marker.
pub const FAST_REPLAY_MPS: f64 = 12.0;

/// On foot and in the Trail: the name above the head up to this distance…
pub const NAME_FULL_M: f64 = 150.0;
/// … fading out until this one…
pub const NAME_FADE_M: f64 = 250.0;
/// … then an 8 px dot without a name until this one; nothing beyond.
pub const DOT_MAX_M: f64 = 2_000.0;
/// In Carte and Vol, a marker hidden by the relief keeps this opacity.
pub const OCCLUDED_OPACITY: f64 = 0.5;
/// Overlapping labels: offset up to this many, then « Julien +2 ».
pub const MAX_STACKED_LABELS: usize = 3;
/// Click area of a marker, CSS px.
pub const HIT_PX: f64 = 24.0;

// --- fly to a player -----------------------------------------------------

/// From Carte: the orbit distance is brought down to this, m.
pub const FLY_MAP_DISTANCE_M: f64 = 120.0;
/// From Vol: arrive this far horizontally…
pub const FLY_FLIGHT_BACK_M: f64 = 30.0;
/// … and this high above the ground, m.
pub const FLY_FLIGHT_UP_M: f64 = 15.0;
/// The point looked at, above the player's ground, m.
pub const FLY_LOOK_UP_M: f64 = 1.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_avoids_tracks_accent_and_cyan() {
        let reserved = [
            "#F0509B", "#9B7BFF", "#F2D649", "#B6E04A", "#FF7A3D", "#5FD4E6",
        ];
        for c in PALETTE {
            assert!(!reserved.contains(&c));
        }
        let mut unique = PALETTE.to_vec();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 8);
    }

    #[test]
    fn steps_keep_the_budget() {
        for n in 1..=MAX_BROADCASTERS {
            let f = crate::multiplayer::regulator::step_hz(n, 0);
            assert!(
                f * (n * (n + 1)) as f64 <= EVENTS_BUDGET_PER_S + 1e-9,
                "n = {n}"
            );
        }
    }
}
