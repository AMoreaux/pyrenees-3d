//! « Multijoueur simple » (US-24): the pure part, tested natively.
//!
//! One private Supabase Realtime channel, `monde-maladeta`. Accounts write
//! `{ v: 1, prenom, t0 }` in Presence (keyed by the JWT `sub`); everybody
//! who is visible broadcasts compact position packets `p` (no name, no
//! colour, no height). The JavaScript transport only moves opaque strings;
//! every decision lives here:
//!
//! * [`spec`]: every number of the design spec, in one place;
//! * [`packet`]: the versioned, size-bounded packet format;
//! * [`regulator`]: frequency steps `f × n × (n + 1) ≤ 80`, the cap of 8
//!   broadcasters, the 60 s back-off, the Presence call budget and the
//!   accounts' 20 s Presence heartbeat;
//! * [`emit`]: what to send at each tick (positions only while moving,
//!   one final position after 1 s still, a visitor's 20 s liveness, hidden
//!   tab, leave);
//! * [`interp`]: clock offset, buffered interpolation, catch-up and
//!   cross-fade re-sync;
//! * [`roster`]: players known by Presence or by packets, names, states and
//!   timeouts, colours, order of the list;
//! * [`view`]: body LOD, label rules, overlapping labels, fly-to framing;
//! * [`ui`]: French texts and the panel markup.

pub mod emit;
pub mod interp;
pub mod packet;
pub mod regulator;
pub mod roster;
pub mod spec;
pub mod ui;
pub mod view;

use serde_json::Value;

/// What a player is doing, as broadcast (one digit in the packet).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayMode {
    /// « Carte »: the orbit point.
    #[default]
    Map,
    /// « Vol »: the ground under the camera.
    Flight,
    /// « Au sol »: the feet.
    Ground,
    /// « Trail · Course libre »: the runner.
    TrailFree,
    /// « Trail · Rejeu ×n »: the replayed runner.
    TrailReplay,
    /// « Trail · Autoplay » (US-32): an autoplay beyond ×1, frozen at the
    /// last position sent (decision PO 32.2).
    TrailAutoplay,
}

impl PlayMode {
    pub const ALL: [PlayMode; 6] = [
        PlayMode::Map,
        PlayMode::Flight,
        PlayMode::Ground,
        PlayMode::TrailFree,
        PlayMode::TrailReplay,
        PlayMode::TrailAutoplay,
    ];

    pub fn code(self) -> u8 {
        match self {
            PlayMode::Map => 0,
            PlayMode::Flight => 1,
            PlayMode::Ground => 2,
            PlayMode::TrailFree => 3,
            PlayMode::TrailReplay => 4,
            PlayMode::TrailAutoplay => 5,
        }
    }

    pub fn from_code(code: u8) -> Option<PlayMode> {
        PlayMode::ALL.get(usize::from(code)).copied()
    }

    /// On the ground (a body, a filled marker); otherwise in the air (a ring).
    pub fn on_ground(self) -> bool {
        matches!(
            self,
            PlayMode::Ground
                | PlayMode::TrailFree
                | PlayMode::TrailReplay
                | PlayMode::TrailAutoplay
        )
    }

    /// `carte`, `vol`, `sol`, `trail-libre`, `trail-rejeu`, `trail-autoplay`
    /// (debug hook).
    pub fn key(self) -> &'static str {
        match self {
            PlayMode::Map => "carte",
            PlayMode::Flight => "vol",
            PlayMode::Ground => "sol",
            PlayMode::TrailFree => "trail-libre",
            PlayMode::TrailReplay => "trail-rejeu",
            PlayMode::TrailAutoplay => "trail-autoplay",
        }
    }
}

/// How this tab takes part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Signed in: name in Presence, joins automatically.
    Account,
    /// Anonymous: no Presence, joins after « Rejoindre », always « Visiteur ».
    Visitor,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Account => "account",
            Role::Visitor => "visitor",
        }
    }
}

/// First name shown for an account, from the JWT `user_metadata` of the
/// local session: `first_name`, `prenom` or `given_name`; else the first
/// word of `name` or `full_name`; else the first part of the e-mail's local
/// part (before `.`, `_`, `-`, `+` or a digit), capitalised. Trimmed, control
/// characters removed, at most [`spec::NAME_MAX_CHARS`] characters. `None`
/// when nothing usable is left (the account then shows « Visiteur »… never:
/// the caller falls back to « Compte »).
pub fn first_name(meta: &Value, email: &str) -> Option<String> {
    for key in ["first_name", "prenom", "given_name"] {
        if let Some(name) = meta.get(key).and_then(Value::as_str).and_then(clean_name) {
            return Some(name);
        }
    }
    for key in ["name", "full_name"] {
        if let Some(name) = meta
            .get(key)
            .and_then(Value::as_str)
            .and_then(|s| s.split_whitespace().next())
            .and_then(clean_name)
        {
            return Some(name);
        }
    }
    let local = email.split('@').next().unwrap_or("");
    let first = local
        .split(|c: char| matches!(c, '.' | '_' | '-' | '+') || c.is_ascii_digit())
        .find(|part| !part.is_empty())?;
    let mut chars = first.chars();
    let head = chars.next()?;
    let capitalised: String = head
        .to_uppercase()
        .chain(chars.flat_map(char::to_lowercase))
        .collect();
    clean_name(&capitalised)
}

/// A name read from Presence or the JWT: trimmed, no control characters,
/// at most [`spec::NAME_MAX_CHARS`] characters, not empty.
pub fn clean_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(spec::NAME_MAX_CHARS)
        .collect();
    let cleaned = cleaned.trim().to_string();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Whether this tab connects to the channel, and as whom: never on a
/// touch-only device (decision 35); an account joins automatically; a
/// visitor only after « Rejoindre » in this tab. « Rester invisible » does
/// not prevent joining (it still receives); it prevents sending.
pub fn connection(touch_only: bool, signed_in: bool, visitor_joined: bool) -> Option<Role> {
    if touch_only {
        return None;
    }
    if signed_in {
        Some(Role::Account)
    } else if visitor_joined {
        Some(Role::Visitor)
    } else {
        None
    }
}

/// FNV-1a, 32 bits.
pub fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Preferred palette index of an identifier: FNV-1a 32 bits modulo 8.
pub fn preferred_colour(id: &str) -> usize {
    (fnv1a32(id.as_bytes()) % spec::PALETTE.len() as u32) as usize
}

/// Palette index for a newcomer: its preferred index when free among the
/// players shown, else the next free one (wrapping); the preferred index
/// when all 8 are taken.
pub fn assign_colour(id: &str, taken: &[usize]) -> usize {
    let n = spec::PALETTE.len();
    let start = preferred_colour(id);
    (0..n)
        .map(|k| (start + k) % n)
        .find(|i| !taken.contains(i))
        .unwrap_or(start)
}

/// A random version-4 UUID from 16 random bytes (the visitor's per-tab id).
pub fn uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Heading difference in degrees along the shortest arc, `[-180, 180)`.
pub fn heading_delta(from_deg: f64, to_deg: f64) -> f64 {
    (to_deg - from_deg + 540.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn play_mode_codes_round_trip() {
        for mode in PlayMode::ALL {
            assert_eq!(PlayMode::from_code(mode.code()), Some(mode));
        }
        assert_eq!(PlayMode::from_code(6), None);
        assert!(PlayMode::Ground.on_ground());
        assert!(PlayMode::TrailReplay.on_ground());
        assert!(!PlayMode::Map.on_ground());
        assert!(!PlayMode::Flight.on_ground());
    }

    #[test]
    fn first_name_prefers_metadata_then_email() {
        assert_eq!(
            first_name(&json!({"first_name": " Antoine "}), "x@y.fr").as_deref(),
            Some("Antoine")
        );
        assert_eq!(
            first_name(&json!({"full_name": "Julien Martin"}), "x@y.fr").as_deref(),
            Some("Julien")
        );
        assert_eq!(
            first_name(&json!({}), "antoine.moreaux@exemple.fr").as_deref(),
            Some("Antoine")
        );
        assert_eq!(
            first_name(&json!({}), "JULIEN_M@exemple.fr").as_deref(),
            Some("Julien")
        );
        assert_eq!(
            first_name(&json!({"first_name": ""}), "élodie@x.fr").as_deref(),
            Some("Élodie")
        );
        assert_eq!(first_name(&json!({}), "1234@x.fr"), None);
        assert_eq!(first_name(&json!({}), ""), None);
    }

    #[test]
    fn names_are_cleaned_and_bounded() {
        assert_eq!(clean_name("  \u{7}Ana\n ").as_deref(), Some("Ana"));
        assert_eq!(clean_name("   "), None);
        let long = "x".repeat(100);
        assert_eq!(
            clean_name(&long).map(|s| s.chars().count()),
            Some(spec::NAME_MAX_CHARS)
        );
    }

    #[test]
    fn fnv1a_matches_reference_vectors() {
        assert_eq!(fnv1a32(b""), 0x811c_9dc5);
        assert_eq!(fnv1a32(b"a"), 0xe40c_292c);
        assert_eq!(fnv1a32(b"foobar"), 0xbf9c_f968);
    }

    #[test]
    fn colours_take_the_next_free_index() {
        let id = "8e1f6c4a-0000-4000-8000-000000000001";
        let p = preferred_colour(id);
        assert!(p < 8);
        assert_eq!(assign_colour(id, &[]), p);
        assert_eq!(assign_colour(id, &[p]), (p + 1) % 8);
        assert_eq!(assign_colour(id, &[p, (p + 1) % 8]), (p + 2) % 8);
        let all: Vec<usize> = (0..8).collect();
        assert_eq!(assign_colour(id, &all), p);
    }

    #[test]
    fn uuid_has_version_and_variant() {
        let id = uuid_v4([0xff; 16]);
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert!(packet::valid_id(&id));
    }

    #[test]
    fn who_connects() {
        assert_eq!(connection(true, true, true), None);
        assert_eq!(connection(false, true, false), Some(Role::Account));
        assert_eq!(connection(false, false, false), None);
        assert_eq!(connection(false, false, true), Some(Role::Visitor));
    }

    #[test]
    fn heading_delta_is_the_shortest_arc() {
        assert_eq!(heading_delta(350.0, 10.0), 20.0);
        assert_eq!(heading_delta(10.0, 350.0), -20.0);
        assert_eq!(heading_delta(0.0, 180.0), -180.0);
    }
}
