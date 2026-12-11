//! The Broadcast packet `p`: compact JSON, versioned, without name, colour
//! or height.
//!
//! ```text
//! position  {"v":1,"id":"<id>","p":[seq,t,x,y,h,m,r]}
//! pause     {"v":1,"id":"<id>","z":[seq,t,x,y,h,m,r]}
//! leave     {"v":1,"id":"<id>","x":[seq,t]}
//! alive     {"v":1,"id":"<id>","a":[seq,t]}
//! ```
//!
//! `alive` is a visitor's liveness while it stands still (no position:
//! receivers keep it where it was). Accounts never need it: Presence says
//! they are there.
//!
//! `seq` grows by one per packet; `t` is the sender's clock in ms; `x` and
//! `y` are decimetres east and north in the massif frame; `h` the heading
//! in 2° steps (0–179); `m` the [`PlayMode`] code; `r` the replay
//! multiplier index (0–7, 0 outside the replay). Anything else is refused:
//! unknown keys, a wrong version, an identifier that is not
//! `[A-Za-z0-9_-]{1,64}`, a non-integer or out-of-range number, more than
//! [`MAX_PACKET_BYTES`] bytes. There is no field a name could be read from.

use serde_json::{Map, Value};

use super::spec::*;
use super::PlayMode;
use crate::trail_mode::spec::MULTIPLIERS;

/// A position (or the frozen position of a pause).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub seq: u64,
    /// Sender's clock, ms.
    pub t_ms: f64,
    /// Metres east and north in the massif frame (decimetre precision).
    pub x: f64,
    pub y: f64,
    /// Degrees, 2° precision, `[0, 360)`.
    pub heading_deg: f64,
    pub mode: PlayMode,
    /// Index in [`MULTIPLIERS`], 0 outside the replay.
    pub replay_step: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Position(Pose),
    Pause(Pose),
    Leave {
        seq: u64,
        t_ms: f64,
    },
    /// A still visitor is still there (no position).
    Alive {
        seq: u64,
        t_ms: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub id: String,
    pub body: Body,
}

impl Packet {
    pub fn seq(&self) -> u64 {
        match &self.body {
            Body::Position(p) | Body::Pause(p) => p.seq,
            Body::Leave { seq, .. } | Body::Alive { seq, .. } => *seq,
        }
    }
}

/// Why a packet was refused (counted by the debug hook).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    TooLong,
    NotJson,
    Shape,
    Version,
    Id,
    Number,
}

/// `[A-Za-z0-9_-]{1,64}`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Heading in degrees → its 2° step, 0..=179.
pub fn heading_step(heading_deg: f64) -> u8 {
    let h = if heading_deg.is_finite() {
        heading_deg.rem_euclid(360.0)
    } else {
        0.0
    };
    ((h / HEADING_STEP_DEG).round() as u32 % 180) as u8
}

/// Metres → decimetres, clamped to the accepted range.
pub fn to_dm(m: f64) -> i64 {
    if !m.is_finite() {
        return 0;
    }
    ((m * 10.0).round() as i64).clamp(-MAX_COORD_DM, MAX_COORD_DM)
}

/// Multiplier of a replay step (1× outside the replay).
pub fn multiplier(step: u8) -> f64 {
    MULTIPLIERS.get(usize::from(step)).copied().unwrap_or(1.0)
}

fn pose_array(p: &Pose) -> Value {
    Value::Array(vec![
        p.seq.into(),
        (p.t_ms.max(0.0).round() as u64).into(),
        to_dm(p.x).into(),
        to_dm(p.y).into(),
        heading_step(p.heading_deg).into(),
        p.mode.code().into(),
        p.replay_step.min((MULTIPLIERS.len() - 1) as u8).into(),
    ])
}

/// The JSON text of a packet (key order fixed: `v`, `id`, then the body).
pub fn encode(packet: &Packet) -> String {
    let (key, array) = match &packet.body {
        Body::Position(p) => ("p", pose_array(p)),
        Body::Pause(p) => ("z", pose_array(p)),
        Body::Leave { seq, t_ms } => (
            "x",
            Value::Array(vec![(*seq).into(), (t_ms.max(0.0).round() as u64).into()]),
        ),
        Body::Alive { seq, t_ms } => (
            "a",
            Value::Array(vec![(*seq).into(), (t_ms.max(0.0).round() as u64).into()]),
        ),
    };
    format!(
        "{{\"v\":{VERSION},\"id\":{},\"{key}\":{}}}",
        Value::String(packet.id.clone()),
        array
    )
}

fn int(value: &Value, min: i64, max: i64) -> Result<i64, Refused> {
    let n = value.as_i64().ok_or(Refused::Number)?;
    if n < min || n > max {
        return Err(Refused::Number);
    }
    Ok(n)
}

fn pose(values: &[Value]) -> Result<Pose, Refused> {
    if values.len() != 7 {
        return Err(Refused::Shape);
    }
    let seq = int(&values[0], 0, 1 << 52)? as u64;
    let t = int(&values[1], 0, 1 << 52)? as f64;
    let x = int(&values[2], -MAX_COORD_DM, MAX_COORD_DM)? as f64 / 10.0;
    let y = int(&values[3], -MAX_COORD_DM, MAX_COORD_DM)? as f64 / 10.0;
    let h = int(&values[4], 0, 179)? as f64 * HEADING_STEP_DEG;
    let m = PlayMode::from_code(int(&values[5], 0, 5)? as u8).ok_or(Refused::Number)?;
    let r = int(&values[6], 0, (MULTIPLIERS.len() - 1) as i64)? as u8;
    Ok(Pose {
        seq,
        t_ms: t,
        x,
        y,
        heading_deg: h,
        mode: m,
        replay_step: r,
    })
}

/// Reads a packet; anything unexpected is refused.
pub fn decode(text: &str) -> Result<Packet, Refused> {
    if text.len() > MAX_PACKET_BYTES {
        return Err(Refused::TooLong);
    }
    let value: Value = serde_json::from_str(text).map_err(|_| Refused::NotJson)?;
    let object: &Map<String, Value> = value.as_object().ok_or(Refused::Shape)?;
    if object.len() != 3 {
        return Err(Refused::Shape);
    }
    if object.get("v").and_then(Value::as_u64) != Some(VERSION) {
        return Err(Refused::Version);
    }
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .ok_or(Refused::Id)?;
    let array = |key: &str| object.get(key).map(|v| v.as_array().ok_or(Refused::Shape));
    let body = if let Some(values) = array("p") {
        Body::Position(pose(values?)?)
    } else if let Some(values) = array("z") {
        Body::Pause(pose(values?)?)
    } else if let Some((key, values)) = array("x")
        .map(|v| ("x", v))
        .or_else(|| array("a").map(|v| ("a", v)))
    {
        let values = values?;
        if values.len() != 2 {
            return Err(Refused::Shape);
        }
        let seq = int(&values[0], 0, 1 << 52)? as u64;
        let t_ms = int(&values[1], 0, 1 << 52)? as f64;
        if key == "x" {
            Body::Leave { seq, t_ms }
        } else {
            Body::Alive { seq, t_ms }
        }
    } else {
        return Err(Refused::Shape);
    };
    Ok(Packet {
        id: id.to_string(),
        body,
    })
}

/// A Presence entry `{ v: 1, prenom, t0 }` as written by an account.
#[derive(Clone, Debug, PartialEq)]
pub struct PresenceMeta {
    pub prenom: String,
    /// Join instant, Unix ms.
    pub t0: f64,
}

/// The Presence payload this tab tracks.
pub fn presence_payload(prenom: &str, t0_ms: f64) -> String {
    serde_json::json!({ "v": VERSION, "prenom": prenom, "t0": t0_ms.max(0.0).round() as u64 })
        .to_string()
}

/// Reads one Presence entry. Extra keys added by the server (`phx_ref`,
/// `presence_ref`) are ignored; the name is cleaned.
pub fn read_presence(value: &Value) -> Option<PresenceMeta> {
    if value.get("v").and_then(Value::as_u64) != Some(VERSION) {
        return None;
    }
    let prenom = value
        .get("prenom")
        .and_then(Value::as_str)
        .and_then(super::clean_name)?;
    let t0 = value.get("t0").and_then(Value::as_f64).unwrap_or(0.0);
    Some(PresenceMeta {
        prenom,
        t0: if t0.is_finite() { t0 } else { 0.0 },
    })
}

/// Reads a Presence state `{ key: [meta, …], … }`: one entry per valid key
/// (the first valid meta), keys that are not identifiers skipped.
pub fn read_presence_state(text: &str) -> Vec<(String, PresenceMeta)> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PresenceMeta)> = map
        .iter()
        .filter(|(key, _)| valid_id(key))
        .filter_map(|(key, metas)| {
            let meta = metas.as_array()?.iter().find_map(read_presence)?;
            Some((key.clone(), meta))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose_at(seq: u64, x: f64, y: f64, h: f64) -> Pose {
        Pose {
            seq,
            t_ms: 1234.0,
            x,
            y,
            heading_deg: h,
            mode: PlayMode::TrailReplay,
            replay_step: 3,
        }
    }

    #[test]
    fn position_round_trips_with_decimetre_and_2_degree_precision() {
        let packet = Packet {
            id: "0f8c2b1e-3c4d-4e5f-8a9b-0c1d2e3f4a5b".into(),
            body: Body::Position(pose_at(7, 1234.56, -987.65, 91.2)),
        };
        let text = encode(&packet);
        assert!(text.len() < 100, "{} bytes: {text}", text.len());
        assert!(!text.contains("prenom") && !text.contains("name"));
        let back = decode(&text).unwrap();
        assert_eq!(back.id, packet.id);
        let Body::Position(p) = back.body else {
            panic!()
        };
        assert_eq!(p.seq, 7);
        assert!((p.x - 1234.6).abs() < 1e-9);
        assert!((p.y + 987.7).abs() < 1e-9);
        assert_eq!(p.heading_deg, 92.0);
        assert_eq!(p.mode, PlayMode::TrailReplay);
        assert_eq!(p.replay_step, 3);
        assert_eq!(multiplier(p.replay_step), 4.0);
    }

    #[test]
    fn pause_and_leave_round_trip() {
        let pause = Packet {
            id: "abc".into(),
            body: Body::Pause(pose_at(2, 0.0, 0.0, 359.9)),
        };
        let back = decode(&encode(&pause)).unwrap();
        let Body::Pause(p) = back.body else { panic!() };
        assert_eq!(p.heading_deg, 0.0);
        let leave = Packet {
            id: "abc".into(),
            body: Body::Leave { seq: 9, t_ms: 5.0 },
        };
        assert_eq!(encode(&leave), r#"{"v":1,"id":"abc","x":[9,5]}"#);
        assert_eq!(decode(&encode(&leave)).unwrap(), leave);
        let alive = Packet {
            id: "abc".into(),
            body: Body::Alive { seq: 10, t_ms: 6.0 },
        };
        assert_eq!(encode(&alive), r#"{"v":1,"id":"abc","a":[10,6]}"#);
        assert_eq!(decode(&encode(&alive)).unwrap(), alive);
        assert_eq!(
            decode(r#"{"v":1,"id":"abc","a":[1,2,3]}"#),
            Err(Refused::Shape)
        );
    }

    #[test]
    fn malformed_packets_are_refused() {
        let ok = r#"{"v":1,"id":"a","p":[1,2,3,4,5,2,0]}"#;
        assert!(decode(ok).is_ok());
        let cases = [
            ("", Refused::NotJson),
            ("[]", Refused::Shape),
            (r#"{"v":2,"id":"a","p":[1,2,3,4,5,2,0]}"#, Refused::Version),
            (r#"{"v":1,"id":"a b","p":[1,2,3,4,5,2,0]}"#, Refused::Id),
            (r#"{"v":1,"id":"","p":[1,2,3,4,5,2,0]}"#, Refused::Id),
            (r#"{"v":1,"id":"a","p":[1,2,3,4,5,2]}"#, Refused::Shape),
            (r#"{"v":1,"id":"a","p":[1,2,3,4,180,2,0]}"#, Refused::Number),
            (r#"{"v":1,"id":"a","p":[1,2,3,4,5,9,0]}"#, Refused::Number),
            (r#"{"v":1,"id":"a","p":[1,2,3,4,5,2,8]}"#, Refused::Number),
            (r#"{"v":1,"id":"a","p":[1,2.5,3,4,5,2,0]}"#, Refused::Number),
            (r#"{"v":1,"id":"a","p":[1,2,"3",4,5,2,0]}"#, Refused::Number),
            (r#"{"v":1,"id":"a","p":[-1,2,3,4,5,2,0]}"#, Refused::Number),
            (
                r#"{"v":1,"id":"a","p":[1,2,99999999,4,5,2,0]}"#,
                Refused::Number,
            ),
            (r#"{"v":1,"id":"a","q":[1,2,3,4,5,2,0]}"#, Refused::Shape),
            (r#"{"v":1,"id":"a","x":[1]}"#, Refused::Shape),
        ];
        for (text, why) in cases {
            assert_eq!(decode(text), Err(why), "{text}");
        }
    }

    #[test]
    fn a_name_field_is_never_accepted() {
        // Unknown keys (a name, a colour, a height) make the packet invalid.
        for extra in [r#""prenom":"Antoine""#, r#""name":"X""#, r##""c":"#fff""##] {
            let text = format!(r#"{{"v":1,"id":"a",{extra},"p":[1,2,3,4,5,2,0]}}"#);
            assert_eq!(decode(&text), Err(Refused::Shape), "{text}");
        }
        let text = r#"{"v":1,"id":"a","p":[1,2,3,4,5,2,0],"x":[1,2]}"#;
        assert_eq!(decode(text), Err(Refused::Shape));
    }

    #[test]
    fn oversized_packets_are_refused_before_parsing() {
        let id = "a".repeat(300);
        let text = format!(r#"{{"v":1,"id":"{id}","p":[1,2,3,4,5,2,0]}}"#);
        assert_eq!(decode(&text), Err(Refused::TooLong));
        let id = "a".repeat(65);
        let text = format!(r#"{{"v":1,"id":"{id}","x":[1,2]}}"#);
        assert_eq!(decode(&text), Err(Refused::Id));
    }

    #[test]
    fn encoding_clamps_and_rounds() {
        assert_eq!(heading_step(-2.0), 179);
        assert_eq!(heading_step(f64::NAN), 0);
        assert_eq!(to_dm(1e9), MAX_COORD_DM);
        assert_eq!(to_dm(f64::INFINITY), 0);
        assert_eq!(multiplier(0), 0.5);
        assert_eq!(multiplier(200), 1.0);
    }

    #[test]
    fn presence_payload_and_state() {
        let text = presence_payload("Antoine", 1_733_400_000_000.4);
        assert_eq!(text, r#"{"prenom":"Antoine","t0":1733400000000,"v":1}"#);
        let state = format!(
            r#"{{"u1":[{text}],"u 2":[{text}],"u3":[{{"v":2,"prenom":"X"}}],"u4":[{{"v":1,"prenom":"  ","t0":1}},{{"v":1,"prenom":"Julien","t0":2,"presence_ref":"r"}}]}}"#
        );
        let read = read_presence_state(&state);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].0, "u1");
        assert_eq!(read[0].1.prenom, "Antoine");
        assert_eq!(read[1].0, "u4");
        assert_eq!(read[1].1.prenom, "Julien");
        assert!(read_presence_state("nope").is_empty());
    }

    /// US-32: the one new mode value round-trips; the format is unchanged.
    #[test]
    fn autoplay_mode_round_trips() {
        let p = Packet {
            id: "a".into(),
            body: Body::Position(Pose {
                mode: PlayMode::TrailAutoplay,
                replay_step: 0,
                ..pose_at(3, 10.0, 20.0, 90.0)
            }),
        };
        let text = encode(&p);
        assert!(text.contains(",5,0]"), "{text}");
        let back = decode(&text).unwrap();
        match back.body {
            Body::Position(q) => assert_eq!(q.mode, PlayMode::TrailAutoplay),
            b => panic!("{b:?}"),
        }
        assert_eq!(PlayMode::from_code(5), Some(PlayMode::TrailAutoplay));
        assert_eq!(PlayMode::from_code(6), None);
        assert!(PlayMode::TrailAutoplay.on_ground());
        assert_eq!(PlayMode::TrailAutoplay.key(), "trail-autoplay");
        assert_eq!(
            super::super::ui::mode_label(PlayMode::TrailAutoplay, 0),
            "Trail · Autoplay"
        );
        assert_eq!(
            decode(r#"{"v":1,"id":"a","p":[1,2,3,4,5,6,0]}"#),
            Err(Refused::Number)
        );
    }
}
