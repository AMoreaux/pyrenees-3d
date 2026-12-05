//! The players: accounts known by Presence (keyed by `sub`, name from the
//! Presence payload), visitors known only by their packets (always
//! « Visiteur », whatever a packet might carry), their states and
//! timeouts, their colours and the order of the list.

use super::interp::{Interpolator, Shown};
use super::packet::{self, Body, PresenceMeta, Refused};
use super::spec::*;
use super::{assign_colour, PlayMode, Role};

pub const VISITOR: &str = "Visiteur";

/// One other player.
#[derive(Clone, Debug)]
pub struct Player {
    pub id: String,
    /// In Presence: an account, with its name.
    pub presence: Option<PresenceMeta>,
    pub interp: Interpolator,
    /// First heard of (Presence or packet), this tab's clock, ms.
    pub arrived_ms: f64,
    pub last_packet_ms: Option<f64>,
    pub paused_since: Option<f64>,
    /// Clean leave (Presence `leave`, leave packet, invisible): fading out.
    pub leaving_since: Option<f64>,
    /// The leave came from Presence (the name is kept during the fade).
    left_presence: bool,
    /// Index in [`PALETTE`].
    pub colour: usize,
    pub packets: u64,
    /// Position packets among them (debug hook).
    pub positions: u64,
}

/// What the list says about a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Moving or standing, in this mode (and replay step).
    Live(PlayMode, u8),
    /// « En pause »: the tab is hidden.
    Paused,
    /// « Signal perdu »: no packet for 5 s.
    SignalLost,
    /// « Position indisponible »: an account without a position.
    Unavailable,
    /// « Position suspendue »: an account waiting for a place among the 8.
    Suspended,
    /// Fading out after a clean leave.
    Leaving,
}

/// This tab.
#[derive(Clone, Debug)]
pub struct Me {
    pub id: String,
    pub role: Role,
    /// Account first name (from the JWT); `None` for a visitor.
    pub prenom: Option<String>,
    pub colour: usize,
}

impl Me {
    /// « Antoine (moi) » or « Visiteur (moi) ».
    pub fn label(&self) -> String {
        let name = match (self.role, &self.prenom) {
            (Role::Account, Some(p)) => p.as_str(),
            _ => VISITOR,
        };
        format!("{name} (moi)")
    }
}

/// What a received packet did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    /// A new player appeared.
    New(String),
    Known,
    /// Our own echo, or an older sequence.
    Ignored,
    Refused(Refused),
}

#[derive(Clone, Debug, Default)]
pub struct Roster {
    pub me: Option<Me>,
    pub players: Vec<Player>,
    /// Local connection lost since (this tab's clock).
    pub offline_since: Option<f64>,
    pub received: u64,
    pub refused: u64,
}

impl Roster {
    pub fn new() -> Self {
        Self::default()
    }

    fn taken(&self, except: Option<&str>) -> Vec<usize> {
        self.players
            .iter()
            .filter(|p| Some(p.id.as_str()) != except)
            .map(|p| p.colour)
            .chain(self.me.as_ref().map(|m| m.colour))
            .collect()
    }

    /// Who this tab is. The colour is the one the others most likely see.
    pub fn set_me(&mut self, id: &str, role: Role, prenom: Option<String>) {
        if self.me.as_ref().is_some_and(|m| m.id == id) {
            let me = self.me.as_mut().expect("me");
            me.role = role;
            me.prenom = prenom;
            return;
        }
        self.me = None;
        self.players.retain(|p| p.id != id);
        let colour = assign_colour(id, &self.taken(None));
        self.me = Some(Me {
            id: id.to_string(),
            role,
            prenom,
            colour,
        });
    }

    /// Leaving the channel: nobody is known any more.
    pub fn clear(&mut self) {
        self.players.clear();
        self.offline_since = None;
    }

    pub fn get(&self, id: &str) -> Option<&Player> {
        self.players.iter().find(|p| p.id == id)
    }

    fn add(&mut self, id: &str, now_ms: f64) -> usize {
        let colour = assign_colour(id, &self.taken(None));
        self.players.push(Player {
            id: id.to_string(),
            presence: None,
            interp: Interpolator::new(),
            arrived_ms: now_ms,
            last_packet_ms: None,
            paused_since: None,
            leaving_since: None,
            left_presence: false,
            colour,
            packets: 0,
            positions: 0,
        });
        self.players.len() - 1
    }

    /// The whole Presence state. Returns the accounts that just joined.
    pub fn presence_sync(
        &mut self,
        entries: &[(String, PresenceMeta)],
        now_ms: f64,
    ) -> Vec<String> {
        let me = self.me.as_ref().map(|m| m.id.clone());
        let mut joined = Vec::new();
        for (id, meta) in entries {
            if Some(id) == me.as_ref() {
                continue;
            }
            let i = match self.players.iter().position(|p| &p.id == id) {
                Some(i) => i,
                None => {
                    joined.push(id.clone());
                    self.add(id, now_ms)
                }
            };
            let p = &mut self.players[i];
            if p.left_presence {
                p.left_presence = false;
                p.leaving_since = None;
            }
            p.presence = Some(meta.clone());
        }
        for p in &mut self.players {
            let present = entries.iter().any(|(id, _)| *id == p.id);
            if p.presence.is_some() && !present && !p.left_presence {
                // The name stays for the 600 ms fade.
                p.left_presence = true;
                p.leaving_since.get_or_insert(now_ms);
            }
        }
        joined
    }

    /// A Broadcast packet `p` (JSON text).
    pub fn packet(&mut self, text: &str, now_ms: f64) -> Received {
        let packet = match packet::decode(text) {
            Ok(packet) => packet,
            Err(why) => {
                self.refused += 1;
                return Received::Refused(why);
            }
        };
        if self.me.as_ref().is_some_and(|m| m.id == packet.id) {
            return Received::Ignored;
        }
        self.received += 1;
        let existing = self.players.iter().position(|p| p.id == packet.id);
        if existing.is_none() && matches!(packet.body, Body::Leave { .. }) {
            return Received::Ignored;
        }
        let (i, new) = match existing {
            Some(i) => (i, false),
            None => (self.add(&packet.id, now_ms), true),
        };
        let p = &mut self.players[i];
        let accepted = match packet.body {
            Body::Position(pose) => {
                let ok = p.interp.push(pose, now_ms);
                if ok {
                    p.paused_since = None;
                    p.leaving_since = None;
                    // Out of Presence but still sending: a « Visiteur ».
                    if p.left_presence {
                        p.left_presence = false;
                        p.presence = None;
                    }
                }
                ok
            }
            Body::Pause(pose) => {
                let ok = p.interp.push(pose, now_ms);
                if ok {
                    p.paused_since.get_or_insert(now_ms);
                }
                ok
            }
            Body::Leave { .. } => {
                p.leaving_since.get_or_insert(now_ms);
                true
            }
            // A still visitor is still there; it stays where it was.
            Body::Alive { .. } => true,
        };
        if !accepted {
            return Received::Ignored;
        }
        p.packets += 1;
        if matches!(packet.body, Body::Position(_)) {
            p.positions += 1;
        }
        p.last_packet_ms = Some(now_ms);
        if new {
            Received::New(packet.id)
        } else {
            Received::Known
        }
    }

    /// The local connection dropped (`Some`) or came back (`None`).
    pub fn set_offline(&mut self, since_ms: Option<f64>) {
        self.offline_since = since_ms;
    }

    /// Removes who must go: faded leavers, paused visitors after 45 s,
    /// visitors without any packet for 60 s (« Signal perdu » from 45 s),
    /// everybody 10 s after a local cut. An account stays as long as it is
    /// in Presence, whether it sends or not.
    pub fn expire(&mut self, now_ms: f64) {
        if self
            .offline_since
            .is_some_and(|t| now_ms - t >= OFFLINE_REMOVED_MS)
        {
            self.players.clear();
            return;
        }
        self.players.retain(|p| {
            if p.leaving_since.is_some_and(|t| now_ms - t >= LEAVE_FADE_MS) {
                return false;
            }
            if p.presence.is_some() {
                return true;
            }
            if p.paused_since
                .is_some_and(|t| now_ms - t >= VISITOR_PAUSE_REMOVED_MS)
            {
                return false;
            }
            let silent = p
                .last_packet_ms
                .is_none_or(|t| now_ms - t >= VISITOR_REMOVED_MS);
            !(silent && p.paused_since.is_none())
        });
    }

    /// Other visible broadcasters (a position known, not paused, not
    /// leaving, not lost; a still player counts: it sends again as soon as
    /// it moves): the `n` of the regulator, this tab excluded.
    pub fn active_broadcasters(&self, now_ms: f64) -> usize {
        self.players
            .iter()
            .filter(|p| {
                p.leaving_since.is_none()
                    && p.paused_since.is_none()
                    && p.has_position()
                    && !matches!(p.state(now_ms, false), State::SignalLost)
            })
            .count()
    }

    /// The `n` of the pill: the other players shown (not leaving).
    pub fn visible_count(&self) -> usize {
        self.players
            .iter()
            .filter(|p| p.leaving_since.is_none())
            .count()
    }
}

impl Player {
    /// « Julien » from Presence, otherwise « Visiteur ». Never from a packet.
    pub fn label(&self) -> &str {
        self.presence
            .as_ref()
            .map_or(VISITOR, |m| m.prenom.as_str())
    }

    pub fn is_account(&self) -> bool {
        self.presence.is_some()
    }

    /// Body and marker shown: a position was heard. A still player stays
    /// at its last position (frozen), however long it sends nothing.
    pub fn has_position(&self) -> bool {
        !self.interp.is_empty()
    }

    /// The state of the list. `full`: 8 others already broadcast (an
    /// account that never sent is then « Position suspendue »).
    pub fn state(&self, now_ms: f64, full: bool) -> State {
        if self.leaving_since.is_some() {
            return State::Leaving;
        }
        if self.paused_since.is_some() && !self.interp.is_empty() {
            return State::Paused;
        }
        // « Signal perdu » never comes from silence for an account: only its
        // Presence says it left. A visitor (no Presence) is lost after 45 s
        // without any packet (liveness every 20 s while still).
        let lost = self.presence.is_none()
            && self
                .last_packet_ms
                .is_some_and(|t| now_ms - t >= VISITOR_LOST_MS);
        if lost {
            return State::SignalLost;
        }
        if self.interp.is_empty() {
            return if full {
                State::Suspended
            } else {
                State::Unavailable
            };
        }
        let (mode, step) = self
            .interp
            .shown()
            .map(|s| (s.mode, s.replay_step))
            .or_else(|| self.interp.last().map(|l| (l.mode, l.replay_step)))
            .unwrap_or_default();
        State::Live(mode, step)
    }

    /// Opacity of the body and the marker: the leave fade.
    pub fn fade(&self, now_ms: f64) -> f64 {
        self.leaving_since.map_or(1.0, |t| {
            (1.0 - (now_ms - t) / LEAVE_FADE_MS).clamp(0.0, 1.0)
        })
    }

    /// Drawn desaturated: paused, signal lost, or the local connection cut.
    pub fn desaturated(&self, now_ms: f64, offline: bool) -> bool {
        offline || matches!(self.state(now_ms, false), State::Paused | State::SignalLost)
    }

    pub fn shown(&self) -> Option<Shown> {
        self.interp.shown()
    }
}

/// Order of the list: this tab first (the caller puts it there), then the
/// others by distance, unknown distances last, then by name and id.
pub fn order(players: &[(&Player, Option<f64>)]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..players.len()).collect();
    idx.sort_by(|&a, &b| {
        let (pa, da) = players[a];
        let (pb, db) = players[b];
        match (da, db) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| pa.label().cmp(pb.label()))
        .then_with(|| pa.id.cmp(&pb.id))
    });
    idx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiplayer::packet::{encode, Packet, Pose};

    fn pos(id: &str, seq: u64, t: f64, x: f64) -> String {
        encode(&Packet {
            id: id.into(),
            body: Body::Position(Pose {
                seq,
                t_ms: t,
                x,
                y: 0.0,
                heading_deg: 0.0,
                mode: PlayMode::Ground,
                replay_step: 0,
            }),
        })
    }

    fn meta(name: &str) -> PresenceMeta {
        PresenceMeta {
            prenom: name.into(),
            t0: 0.0,
        }
    }

    fn roster() -> Roster {
        let mut r = Roster::new();
        r.set_me("me", Role::Account, Some("Antoine".into()));
        r
    }

    #[test]
    fn local_labels() {
        let r = roster();
        assert_eq!(r.me.as_ref().unwrap().label(), "Antoine (moi)");
        let mut v = Roster::new();
        v.set_me("v", Role::Visitor, Some("Ignored".into()));
        assert_eq!(v.me.unwrap().label(), "Visiteur (moi)");
    }

    #[test]
    fn accounts_are_named_by_presence_visitors_are_visiteur() {
        let mut r = roster();
        let joined = r.presence_sync(&[("julien".into(), meta("Julien"))], 0.0);
        assert_eq!(joined, vec!["julien".to_string()]);
        assert_eq!(r.packet(&pos("julien", 1, 0.0, 1.0), 10.0), Received::Known);
        assert_eq!(
            r.packet(&pos("v1", 1, 0.0, 1.0), 10.0),
            Received::New("v1".into())
        );
        assert_eq!(
            r.packet(&pos("v2", 1, 0.0, 1.0), 10.0),
            Received::New("v2".into())
        );
        assert_eq!(r.get("julien").unwrap().label(), "Julien");
        assert_eq!(r.get("v1").unwrap().label(), "Visiteur");
        assert_eq!(r.get("v2").unwrap().label(), "Visiteur");
        // A packet claiming a name is refused outright.
        let forged = r#"{"v":1,"id":"v3","prenom":"Julien","p":[1,0,0,0,0,2,0]}"#;
        assert!(matches!(r.packet(forged, 20.0), Received::Refused(_)));
        assert!(r.get("v3").is_none());
        // Our own echo is ignored.
        assert_eq!(r.packet(&pos("me", 1, 0.0, 0.0), 10.0), Received::Ignored);
        assert_eq!(r.visible_count(), 3);
    }

    #[test]
    fn colours_are_distinct_by_arrival() {
        let mut r = roster();
        for i in 0..7 {
            r.packet(&pos(&format!("p{i}"), 1, 0.0, 0.0), f64::from(i));
        }
        let mut colours: Vec<usize> = r.players.iter().map(|p| p.colour).collect();
        colours.push(r.me.as_ref().unwrap().colour);
        colours.sort();
        colours.dedup();
        assert_eq!(colours.len(), 8);
        // A player keeps its colour when an earlier one leaves.
        let kept = r.players[3].colour;
        r.players.remove(0);
        assert_eq!(r.players[2].colour, kept);
    }

    #[test]
    fn leave_fades_in_600_ms() {
        let mut r = roster();
        r.presence_sync(&[("julien".into(), meta("Julien"))], 0.0);
        r.packet(&pos("julien", 1, 0.0, 1.0), 0.0);
        r.presence_sync(&[], 1_000.0);
        let p = r.get("julien").unwrap();
        assert_eq!(p.state(1_000.0, false), State::Leaving);
        assert_eq!(p.label(), "Julien");
        assert!((p.fade(1_300.0) - 0.5).abs() < 1e-9);
        r.expire(1_599.0);
        assert!(r.get("julien").is_some());
        r.expire(1_600.0);
        assert!(r.get("julien").is_none());
        // A visitor's leave packet does the same.
        r.packet(&pos("v", 1, 0.0, 1.0), 2_000.0);
        r.packet(r#"{"v":1,"id":"v","x":[2,10]}"#, 2_100.0);
        assert_eq!(r.get("v").unwrap().state(2_100.0, false), State::Leaving);
        r.expire(2_700.0);
        assert!(r.get("v").is_none());
    }

    #[test]
    fn a_still_account_stays_shown_for_10_minutes_without_signal_lost() {
        let mut r = roster();
        r.presence_sync(&[("julien".into(), meta("Julien"))], 0.0);
        r.packet(&pos("julien", 1, 0.0, 1.0), 0.0);
        // Nothing more for 10 minutes: still in Presence, still there.
        let ten_minutes = 600_000.0;
        r.expire(ten_minutes);
        let j = r.get("julien").unwrap();
        assert!(j.has_position());
        assert!(matches!(
            j.state(ten_minutes, false),
            State::Live(PlayMode::Ground, 0)
        ));
        assert!(!j.desaturated(ten_minutes, false));
        assert_eq!(r.active_broadcasters(ten_minutes), 1);
        // Its Presence leave fades it out.
        r.presence_sync(&[], ten_minutes);
        assert_eq!(
            r.get("julien").unwrap().state(ten_minutes, false),
            State::Leaving
        );
        r.expire(ten_minutes + 600.0);
        assert!(r.get("julien").is_none());
    }

    #[test]
    fn visitor_liveness_keeps_it_45_s_of_silence_is_signal_lost_then_removed() {
        let mut r = roster();
        r.packet(&pos("v", 1, 0.0, 1.0), 0.0);
        // Still: a liveness packet every 20 s, no position.
        for k in 1..=10u64 {
            let t = k as f64 * 20_000.0;
            let alive = format!(r#"{{"v":1,"id":"v","a":[{},{}]}}"#, k + 1, t);
            assert_eq!(r.packet(&alive, t), Received::Known);
            r.expire(t + 19_000.0);
            let v = r.get("v").unwrap();
            assert!(matches!(
                v.state(t + 19_000.0, false),
                State::Live(PlayMode::Ground, 0)
            ));
            assert!(!v.desaturated(t + 19_000.0, false));
        }
        // The tab crashed: last packet at 200 s.
        let last = 200_000.0;
        let v = r.get("v").unwrap();
        assert!(matches!(v.state(last + 44_999.0, false), State::Live(..)));
        assert_eq!(v.state(last + 45_000.0, false), State::SignalLost);
        assert!(v.desaturated(last + 45_000.0, false));
        r.expire(last + 59_999.0);
        assert!(r.get("v").is_some());
        r.expire(last + 60_000.0);
        assert!(r.get("v").is_none());
        // An unknown still visitor's liveness makes a row, without position.
        assert_eq!(
            r.packet(r#"{"v":1,"id":"w","a":[3,1]}"#, 300_000.0),
            Received::New("w".into())
        );
        assert!(!r.get("w").unwrap().has_position());
    }

    #[test]
    fn paused_accounts_stay_paused_visitors_go_after_45_s() {
        let mut r = roster();
        r.presence_sync(&[("julien".into(), meta("Julien"))], 0.0);
        let pause = |id: &str| format!(r#"{{"v":1,"id":"{id}","z":[2,100,10,0,0,2,0]}}"#);
        r.packet(&pos("julien", 1, 0.0, 1.0), 0.0);
        r.packet(&pos("v", 1, 0.0, 1.0), 0.0);
        r.packet(&pause("julien"), 1_000.0);
        r.packet(&pause("v"), 1_000.0);
        assert_eq!(
            r.get("julien").unwrap().state(40_000.0, false),
            State::Paused
        );
        assert!(r.get("julien").unwrap().has_position());
        r.expire(45_999.0);
        assert!(r.get("v").is_some());
        r.expire(46_000.0);
        assert!(r.get("v").is_none());
        assert!(r.get("julien").is_some());
        assert_eq!(r.active_broadcasters(2_000.0), 0);
    }

    #[test]
    fn account_without_position_is_unavailable_or_suspended() {
        let mut r = roster();
        r.presence_sync(&[("ana".into(), meta("Ana"))], 0.0);
        let ana = r.get("ana").unwrap();
        assert_eq!(ana.state(10.0, false), State::Unavailable);
        assert_eq!(ana.state(10.0, true), State::Suspended);
        assert!(!ana.has_position());
    }

    #[test]
    fn local_cut_removes_the_others_after_10_s() {
        let mut r = roster();
        r.packet(&pos("v", 1, 0.0, 1.0), 0.0);
        r.set_offline(Some(1_000.0));
        assert!(r.get("v").unwrap().desaturated(1_000.0, true));
        r.expire(10_999.0);
        assert_eq!(r.players.len(), 1);
        r.expire(11_000.0);
        assert!(r.players.is_empty());
    }

    #[test]
    fn active_broadcasters_count_still_players_but_not_lost_ones() {
        let mut r = roster();
        for i in 0..9u64 {
            r.packet(&pos(&format!("p{i}"), 1, 0.0, 0.0), i as f64 * 10_000.0);
        }
        // Visitors silent for 45 s or more are lost (p0 at 0 s, p1 at 10 s).
        assert_eq!(r.active_broadcasters(55_000.0), 7);
        assert_eq!(r.visible_count(), 9);
    }

    #[test]
    fn list_order_by_distance() {
        let mut r = roster();
        r.presence_sync(&[("a".into(), meta("Zoé")), ("b".into(), meta("Bea"))], 0.0);
        r.packet(&pos("c", 1, 0.0, 0.0), 0.0);
        let rows: Vec<(&Player, Option<f64>)> = vec![
            (r.get("a").unwrap(), Some(3_200.0)),
            (r.get("b").unwrap(), None),
            (r.get("c").unwrap(), Some(620.0)),
        ];
        assert_eq!(order(&rows), vec![2, 0, 1]);
    }

    #[test]
    fn packets_after_leaving_presence_show_a_visitor() {
        let mut r = roster();
        r.presence_sync(&[("a".into(), meta("Ana"))], 0.0);
        r.packet(&pos("a", 1, 0.0, 0.0), 0.0);
        r.presence_sync(&[], 100.0);
        r.packet(&pos("a", 2, 200.0, 0.0), 300.0);
        let a = r.get("a").unwrap();
        assert_eq!(a.label(), "Visiteur");
        assert!(!a.is_account());
    }

    #[test]
    fn rejoining_presence_cancels_the_fade() {
        let mut r = roster();
        r.presence_sync(&[("a".into(), meta("Ana"))], 0.0);
        r.presence_sync(&[], 100.0);
        r.presence_sync(&[("a".into(), meta("Ana"))], 200.0);
        assert_ne!(r.get("a").unwrap().state(200.0, false), State::Leaving);
    }
}
