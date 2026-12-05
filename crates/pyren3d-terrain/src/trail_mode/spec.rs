//! Every number of the « Mode Trail » spec (US-22), in one place. The tests
//! of the sibling modules check the behaviour these produce; `spec_values`
//! below pins the values themselves.

// --- Speed model (Course libre, decision 26) --------------------------------

/// Tobler's hiking function: `W = 6 · exp(−3.5 · |s + 0.05|)` km/h.
pub const TOBLER_BASE_KMH: f64 = 6.0;
pub const TOBLER_DECAY: f64 = 3.5;
pub const TOBLER_OFFSET: f64 = 0.05;
/// A runner goes twice the hiker's pace (`TRAIL_TOBLER_FACTOR = 2`).
pub const TRAIL_TOBLER_FACTOR: f64 = 2.0;
/// Shift runs faster (`TRAIL_SHIFT_FACTOR = 1,5`, designer choice).
pub const TRAIL_SHIFT_FACTOR: f64 = 1.5;
/// Never faster than this, Shift included (18 km/h).
pub const TRAIL_SPEED_CAP_MPS: f64 = 5.0;
/// Floor of the pace (3.0 km/h, twice the US-05 floor of 0.42 m/s).
pub const TRAIL_SPEED_FLOOR_MPS: f64 = 0.84;
/// Slope is sampled on the DEM this far ahead and behind, metres.
pub const SLOPE_PROBE_M: f64 = 1.0;
/// Time constant of the slope smoothing, seconds.
pub const SLOPE_SMOOTH_S: f64 = 0.5;
/// Going backward: half speed.
pub const BACK_FACTOR: f64 = 0.5;
/// Time of a half turn of the runner toward the asked direction, seconds.
pub const TURN_S: f64 = 0.25;
/// Steeper than this along the movement, up or down: the step is refused.
pub const MAX_SLOPE_DEG: f64 = 50.0;
/// Pace on an OSM glacier.
pub const GLACIER_FACTOR: f64 = 0.7;
/// Start point search radius when the asked point is forbidden, metres.
pub const START_SEARCH_M: f64 = 50.0;

// --- Trail snapping (US-19 ways) -------------------------------------------

/// A way this close attracts the runner, metres.
pub const SNAP_RADIUS_M: f64 = 8.0;
/// Time to be pulled onto the way, seconds.
pub const SNAP_PULL_S: f64 = 0.6;
/// Pushing more than this off the tangent…
pub const SNAP_DETACH_DEG: f64 = 35.0;
/// …for this long detaches, seconds.
pub const SNAP_DETACH_S: f64 = 0.5;
/// No new attachment for this long after a detach, seconds.
pub const SNAP_RESNAP_S: f64 = 2.0;

// --- Replay (Rejeu) ---------------------------------------------------------

/// Replay speed multipliers; J and K step through them without wrapping.
pub const MULTIPLIERS: [f64; 8] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
/// Index of 1×, the default.
pub const DEFAULT_MULTIPLIER_INDEX: usize = 1;
/// A track is « horodatée » when at least this share of its points carry an
/// increasing time.
pub const TIMESTAMPED_SHARE: f64 = 0.5;
/// A recorded stop: slower than this…
pub const STOP_SPEED_MPS: f64 = 0.3;
/// …for longer than this, seconds.
pub const STOP_MIN_S: f64 = 60.0;
/// From this multiplier on, a stop is played in…
pub const STOP_COMPRESS_FROM: f64 = 2.0;
/// …this many seconds.
pub const STOP_COMPRESSED_S: f64 = 2.0;
/// Two points further apart than this (metres) or this (seconds) mark a GPS gap.
pub const GAP_M: f64 = 500.0;
pub const GAP_S: f64 = 600.0;
/// The stored points are simplified (US-11, Douglas–Peucker at 5 m): a long
/// straight stretch is one segment. Such a segment is only a gap when its
/// speed is also off the track's median moving speed by this factor.
pub const GAP_SPEED_RATIO: f64 = 2.0;
/// The draped polyline is resampled every metre for the runner.
pub const RESAMPLE_M: f64 = 1.0;
/// The runner's heading is smoothed over this much track time, seconds.
pub const HEADING_SMOOTH_S: f64 = 3.0;
/// ← and → move the playhead by this share of the duration.
pub const SEEK_STEP_SHARE: f64 = 0.01;
/// Pace shown in the dock: smoothed over this much track time, seconds.
pub const PACE_WINDOW_S: f64 = 30.0;
/// Track slope shown in the dock: sampled this far ahead and behind, metres.
pub const TRACK_SLOPE_PROBE_M: f64 = 10.0;
/// Above this recorded speed the animation stays at the run, km/h.
pub const FAST_TRACK_KMH: f64 = 25.0;
/// Auto-pause resumes this long after the cause closes, seconds.
pub const RESUME_DELAY_S: f64 = 0.5;
/// Photo pill when the runner passes this close to a photo, metres.
pub const PHOTO_NEAR_M: f64 = 30.0;

// --- Runner animation -------------------------------------------------------

/// At rest below this ground speed, m/s.
pub const IDLE_BELOW_MPS: f64 = 0.2;
/// Walk up to here, then a walk → run blend until `RUN_FROM_MPS`.
pub const WALK_UNTIL_MPS: f64 = 2.2;
pub const RUN_FROM_MPS: f64 = 2.6;
/// Climb weight: smoothstep(12°, 25°, slope), applied to the walk.
pub const CLIMB_FROM_DEG: f64 = 12.0;
pub const CLIMB_FULL_DEG: f64 = 25.0;
/// Steeper than this downhill: pelvis lowered, torso straightened.
pub const DESCENT_FROM_DEG: f64 = -15.0;
pub const DESCENT_PELVIS_M: f64 = -0.03;
pub const DESCENT_TORSO_DEG: f64 = 6.0;
/// Time of the animation blends, seconds.
pub const ANIM_BLEND_S: f64 = 0.25;
/// Clip rate `v / v_clip` is kept in this range.
pub const CLIP_RATE_MIN: f64 = 0.6;
pub const CLIP_RATE_MAX: f64 = 1.8;
/// Cadence follows the replay multiplier up to this factor.
pub const CADENCE_MULT_CAP: f64 = 2.0;
/// Foot alignment on the DEM normal, at most this, degrees.
pub const FOOT_TILT_MAX_DEG: f64 = 30.0;
/// Foot IK is off from this multiplier on…
pub const IK_OFF_FROM_MULT: f64 = 4.0;
/// …and at rest seen from further than this, metres.
pub const IK_REST_FAR_M: f64 = 10.0;
/// Fade of the runner when it appears, seconds.
pub const RUNNER_FADE_S: f64 = 0.3;
/// Tee-shirt in Course libre (the accent).
pub const TEE_FREE_RUN: &str = "#FF7A3D";

// --- Cameras ----------------------------------------------------------------

/// Chase camera in Rejeu: behind and above the feet, metres.
pub const CHASE_REPLAY_BACK_M: f64 = 7.0;
pub const CHASE_REPLAY_UP_M: f64 = 2.2;
/// Follow camera in Course libre.
pub const CHASE_FREE_BACK_M: f64 = 5.5;
pub const CHASE_FREE_UP_M: f64 = 2.0;
/// The camera aims at the torso, this high above the feet.
pub const AIM_HEIGHT_M: f64 = 1.3;
pub const TRAIL_FOV_DEG: f64 = 55.0;
/// Camera distance range (wheel, + and −), metres.
pub const CAMERA_MIN_M: f64 = 3.0;
pub const CAMERA_MAX_M: f64 = 15.0;
/// Orbit pitch range, degrees (positive looks down on the runner).
pub const PITCH_MIN_DEG: f64 = -10.0;
pub const PITCH_MAX_DEG: f64 = 60.0;
/// Critical damping times, seconds.
pub const DAMP_POSITION_S: f64 = 0.35;
pub const DAMP_HEADING_S: f64 = 0.6;
/// The camera stays this high above the DEM, metres.
pub const CAMERA_CLEARANCE_M: f64 = 1.2;
/// Recentring behind the runner: after this idle time in Rejeu…
pub const RECENTER_REPLAY_IDLE_S: f64 = 3.0;
/// …and over this time in Course libre once the runner moves, seconds.
pub const RECENTER_FREE_S: f64 = 1.5;
/// Entry transition, and its reduced-motion version, seconds.
pub const ENTER_S: f64 = 1.2;
pub const ENTER_REDUCED_S: f64 = 0.4;
/// Wheel and + / − zoom step (ratio per notch).
pub const ZOOM_STEP: f64 = 1.15;

// --- Vegetation fades around the runner (US-21 law) -------------------------

/// Around the torso: hidden within the inner radius, whole beyond the outer.
pub const VEG_TORSO_OUTER_M: f64 = 1.6;
pub const VEG_TORSO_INNER_M: f64 = 0.8;
/// In the camera–bust cylinder.
pub const VEG_CYLINDER_OUTER_M: f64 = 1.2;
pub const VEG_CYLINDER_INNER_M: f64 = 0.6;

// --- Messages ---------------------------------------------------------------

/// Toast durations, seconds.
pub const TOAST_NO_TRACK_S: f64 = 6.0;
pub const TOAST_STOP_S: f64 = 3.0;
pub const TOAST_PHOTO_S: f64 = 4.0;
pub const TOAST_UNAVAILABLE_S: f64 = 2.0;
pub const TOAST_DEFAULT_S: f64 = 4.0;

/// Daylight clamp of the replay sun: one hour after sunrise, one before sunset.
pub const SUN_MARGIN_H: f64 = 1.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_values() {
        assert_eq!(TRAIL_TOBLER_FACTOR, 2.0);
        assert_eq!(TRAIL_SHIFT_FACTOR, 1.5);
        assert_eq!(TRAIL_SPEED_CAP_MPS, 5.0);
        assert_eq!(TRAIL_SPEED_FLOOR_MPS, 0.84);
        assert_eq!(MAX_SLOPE_DEG, 50.0);
        assert_eq!(GLACIER_FACTOR, 0.7);
        assert_eq!(BACK_FACTOR, 0.5);
        assert_eq!((SNAP_RADIUS_M, SNAP_PULL_S), (8.0, 0.6));
        assert_eq!(
            (SNAP_DETACH_DEG, SNAP_DETACH_S, SNAP_RESNAP_S),
            (35.0, 0.5, 2.0)
        );
        assert_eq!(MULTIPLIERS.first(), Some(&0.5));
        assert_eq!(MULTIPLIERS.last(), Some(&64.0));
        assert_eq!(MULTIPLIERS[DEFAULT_MULTIPLIER_INDEX], 1.0);
        assert_eq!(
            (STOP_SPEED_MPS, STOP_MIN_S, STOP_COMPRESSED_S),
            (0.3, 60.0, 2.0)
        );
        assert_eq!((GAP_M, GAP_S), (500.0, 600.0));
        assert_eq!((CHASE_REPLAY_BACK_M, CHASE_REPLAY_UP_M), (7.0, 2.2));
        assert_eq!((CHASE_FREE_BACK_M, CHASE_FREE_UP_M), (5.5, 2.0));
        assert_eq!((AIM_HEIGHT_M, TRAIL_FOV_DEG), (1.3, 55.0));
        assert_eq!((CAMERA_MIN_M, CAMERA_MAX_M), (3.0, 15.0));
        assert_eq!((PITCH_MIN_DEG, PITCH_MAX_DEG), (-10.0, 60.0));
        assert_eq!((DAMP_POSITION_S, DAMP_HEADING_S), (0.35, 0.6));
        assert_eq!((ENTER_S, RUNNER_FADE_S), (1.2, 0.3));
        assert_eq!((VEG_TORSO_OUTER_M, VEG_CYLINDER_OUTER_M), (1.6, 1.2));
        assert_eq!(
            (IDLE_BELOW_MPS, WALK_UNTIL_MPS, RUN_FROM_MPS),
            (0.2, 2.2, 2.6)
        );
        assert_eq!((CLIP_RATE_MIN, CLIP_RATE_MAX), (0.6, 1.8));
        assert_eq!(TEE_FREE_RUN, "#FF7A3D");
    }
}
