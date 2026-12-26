//! A pose in the public movement stream, never an inventory command. Codes
//! describe props by silhouette. Only already visible gear can keep its model.
use super::*;
use serde_json::{json, Value};

const VERBS: [Act; 13] = [
    Act::Drink,
    Act::Eat,
    Act::Mix,
    Act::Battery,
    Act::Light,
    Act::Gps,
    Act::Care,
    Act::Fill,
    Act::Move,
    Act::Sight,
    Act::Cup,
    Act::Cook,
    Act::Blanket,
];
const ZONES: [&str; 19] = [
    "",
    "bag",
    "hand",
    "strap",
    "worn",
    "pocket",
    "hose",
    "jacket",
    "flaskright",
    "waist",
    "sideleft",
    "sideright",
    "rear",
    "coatleft",
    "coatright",
    "shortleft",
    "shortright",
    "shortback",
    "cup",
];

// Keep the indices stable across clients, independently of catalogue order.
// A generic prop stands in for a model hidden from the public look.
const PROPS: [(&str, &str); 32] = [
    ("", ""),
    ("bottle", "salomon-soft-flask-500-42"),
    ("barre", "clif-bar-chocolate-chip"),
    ("food", "maurten-gel-100"),
    ("puree", "baouw-puree-energetique-mangue-passion-gingembre"),
    ("boisson", "maurten-drink-mix-160"),
    ("tablet", "pastille-eau"),
    ("jacket", "kiprun-run-900-pluie-h"),
    ("shorts", "short-trail"),
    ("poles", "kiprun-trail-carbone-120"),
    ("axe", "petzl-ride-45"),
    ("crampons", "petzl-leopard-flexlock"),
    ("gps", "gps-randonnee"),
    ("binoculars", "jumelles-8"),
    ("lamp", "frontale-compacte"),
    ("shoes", "salomon-speedcross-6"),
    ("camp", "ration-soupe"),
    ("blanket", "couverture"),
    ("cream", "creme"),
    ("salt", "electrolytes"),
    ("care", "pansement"),
    ("battery", "piles-aaa"),
    ("bag", "salomon-adv-skin-5"),
    ("top", "kiprun-run-100-t-shirt-h"),
    ("rope", "corde-30"),
    ("helmet", "casque-escalade"),
    ("harness", "baudrier"),
    ("watch", "montre-gps"),
    ("carabiners", "mousquetons-vis"),
    ("quickdraws", "degaines-6"),
    ("descender", "assureur-descendeur"),
    ("lanyard", "longe-ferrata"),
];

fn shape(id: &str) -> &'static str {
    match id {
        "" => "",
        "pastille-eau" => "tablet",
        "couverture" => "blanket",
        "creme" => "cream",
        "electrolytes" => "salt",
        _ => match Pack::public_model(id).map(|p| p.1) {
            Some("food") => {
                let form = pyren3d_terrain::catalogue::bundled()
                    .get(id)
                    .and_then(|e| e.alimentation.as_ref())
                    .map(|f| f.forme.as_str());
                match form {
                    Some("barre") => "barre",
                    Some("puree") => "puree",
                    Some("boisson") => "boisson",
                    _ => "food",
                }
            }
            Some("middle") => "jacket",
            Some("climbingShoes") => "shoes",
            Some("climbingRope") => "rope",
            Some(kind) => kind,
            None => "",
        },
    }
}

impl Appearance {
    fn bottles(self) -> [Article; 4] {
        [
            self.pockets[0],
            self.pockets[1],
            self.hands[0],
            self.hands[1],
        ]
    }

    fn prop(self, code: u16, hand: usize, slot: &str) -> Option<&'static str> {
        let &(kind, fallback) = PROPS.get(code as usize)?;
        // Match the actual side even when two different bottles are visible.
        let visible = match slot {
            "pocket" => self.pockets[0].id,
            "flaskright" => self.pockets[1].id,
            "strap" => match kind {
                "poles" => self.strapped_poles,
                "axe" => self.strapped_axe,
                "crampons" => self.strapped_spikes,
                _ => "",
            },
            "worn" => match kind {
                "lamp" => self.lamp,
                "bag" => self.bag.id,
                "shorts" => self.shorts,
                "shoes" => self.shoes,
                "poles" => self.poles,
                "axe" => self.axe,
                "crampons" => self.spikes,
                _ => self.shirt,
            },
            "hand" => self.hands[hand].id,
            _ => "",
        };
        Some(if !visible.is_empty() && shape(visible) == kind {
            visible
        } else {
            fallback
        })
    }
}

impl Motion {
    fn length(self) -> f32 {
        if self.quick() {
            duration(self.action)
        } else {
            self.action.total as f32
        }
    }
}

impl StorageClock {
    pub(crate) fn public_handling(
        &self,
        pack: &Pack,
        run: &pyren3d_terrain::sortie::sim::Sortie,
        look: Outfit,
        paused: bool,
    ) -> Option<Value> {
        let mut motion = self.sample(pack)?;
        motion.resolve_mix(pack, run);
        let a = motion.action;
        let zone = |s: &str| ZONES.iter().position(|&z| z == s);
        let verb = VERBS.iter().position(|&g| g == a.gesture)? + 1;
        let kind = shape(a.id);
        let prop = PROPS.iter().position(|p| p.0 == kind).unwrap_or_default();
        let phase = ((motion.time / motion.length()).min(1.) * 1000.).round() as u16;
        let (to, second) = match a.gesture {
            Act::Move => (zone(a.target)?, 0),
            Act::Mix if !a.target.is_empty() => {
                let pos = look
                    .adventure?
                    .bottles()
                    .iter()
                    .position(|b| b.id == a.target);
                (0, pos.map_or(1, |i| 2 + i))
            }
            _ => (0, 0),
        };
        let mut pose = json!([
            self.serial,
            verb,
            prop,
            a.hand.unwrap_or(2),
            zone(a.source)?,
            to,
            zone(a.slot)?,
            u8::from(a.stowing),
            a.total,
            a.handling,
            phase,
            u8::from(paused),
            second
        ]);
        if motion.transition.code() != 0 {
            pose.as_array_mut()?.push(json!(motion.transition.code()));
        }
        Some(pose)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RemoteHandling {
    serial: u16,
    seq: u64,
    motion: Motion,
    at: f64,
    paused: bool,
}

impl RemoteHandling {
    pub(crate) fn update(
        previous: Option<Self>,
        packet: &Value,
        look: Outfit,
        seq: u64,
        now: f64,
    ) -> Option<Self> {
        // A short clip can outlast the next walking packet by up to 450 ms.
        if packet.is_null() {
            return previous.filter(|p| p.motion.quick() && !p.paused && p.sample(now).is_some());
        }
        let values = packet.as_array()?;
        if !matches!(values.len(), 13 | 14) {
            return None;
        }
        let code = match values.get(13) {
            None => 0,
            Some(n) => u16::try_from(n.as_u64().filter(|n| *n > 0)?).ok()?,
        };
        let transition = Transition::decode(code)?;
        let [serial, verb, prop, hand, from, to, slot, stow, total, grip, phase, paused, second]: [u16; 13] =
            serde_json::from_value(Value::Array(values[..13].to_vec())).ok()?;
        let gesture = *VERBS.get(verb.checked_sub(1)? as usize)?;
        let slot = *ZONES.get(slot as usize)?;
        let source = *ZONES.get(from as usize)?;
        let dest = *ZONES.get(to as usize)?;
        let appearance = look.adventure?;
        let compatible = match gesture {
            Act::Drink | Act::Fill => prop == 1,
            Act::Eat => matches!(prop, 2..=4),
            Act::Mix => matches!(prop, 3 | 5 | 6),
            Act::Battery => prop == 21,
            Act::Light => prop == 14,
            Act::Gps => prop == 12,
            Act::Care => matches!(prop, 17..=20),
            Act::Move => prop != 0,
            Act::Sight => prop == 13,
            Act::Cup => prop == 0 && slot == "cup",
            Act::Cook => prop == 16,
            Act::Blanket => prop == 17,
        };
        if !compatible
            || source.is_empty()
            || slot.is_empty()
            || hand > 2
            || (hand == 2) != (gesture == Act::Drink && slot == "hose")
            || (to != 0) != (gesture == Act::Move)
            || (stow != 0 && gesture != Act::Move)
            || (second != 0 && gesture != Act::Mix)
            || stow > 1
            || phase > 1000
            || paused > 1
            || total > 600
            || if total == 0 {
                grip != 0 || code != 0
            } else {
                !matches!(grip, 4 | 5 | 7 | 9 | 12)
                    || total < 2 * grip + 4
                    || appearance.bag.kind != "bag"
            }
        {
            return None;
        }
        let target = match second {
            0 => dest,
            1 => PROPS[1].1,
            2..=5 => {
                let b = appearance.bottles()[second as usize - 2];
                if b.kind != "bottle" {
                    return None;
                }
                b.id
            }
            _ => return None,
        };
        // Quick changes already have the new look. Timed moves still show
        // the original compartment until the simulation commits the change.
        let visible = if total == 0 && gesture == Act::Move {
            dest
        } else {
            source
        };
        let id = appearance.prop(prop, usize::from(hand.min(1)), visible)?;
        let action = StorageAction {
            gesture,
            id,
            hand: (hand < 2).then_some(hand as usize),
            slot,
            source,
            target,
            consuming: matches!(gesture, Act::Drink | Act::Eat | Act::Cup),
            stowing: stow != 0,
            total: total.into(),
            handling: grip.into(),
        };
        let mut motion = Motion {
            action,
            time: 0.,
            transition,
        };
        motion.time = motion.length() * phase as f32 / 1000.;
        let paused = paused != 0;
        if let Some(old) = previous.filter(|p| p.serial == serial) {
            // Refreshes of the roster are not new observations. In particular
            // they must never relaunch a sip or keep a lost peer frozen.
            if old.seq == seq {
                return Some(old);
            }
            if !paused && !old.paused {
                motion.time = motion.time.max(old.elapsed(now));
            }
        }
        Some(Self {
            serial,
            seq,
            motion,
            at: now,
            paused,
        })
    }

    fn elapsed(self, now: f64) -> f32 {
        let rate = if self.paused {
            0.
        } else if self.motion.quick() {
            1.
        } else {
            SPEED
        };
        self.motion.time + ((now - self.at).max(0.) * rate) as f32
    }

    pub(crate) fn sample(self, now: f64) -> Option<Motion> {
        let time = self.elapsed(now);
        if now - self.at >= 6. {
            return None;
        }
        let mut motion = self.motion;
        if time < motion.length() {
            motion.time = time;
        } else if motion.transition.end != Edge::Back {
            // The next public sample can trail the command by a walking slot.
            motion.time = (time - 2. * SPEED as f32).max(motion.length());
            if motion.release() >= 1. {
                return None;
            }
        } else {
            return None;
        }
        Some(motion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Outfit {
        let (id, kind, capacity) = Pack::public_model("salomon-adv-skin-5").unwrap();
        Outfit {
            adventure: Some(Appearance {
                bag: Article { id, kind, capacity },
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn fallback_models_resolve_to_their_own_shape() {
        for (kind, id) in PROPS {
            assert_eq!(shape(id), kind, "{id}");
        }
    }

    #[test]
    fn every_gesture_round_trips_including_stowing_and_mixing() {
        let run = pyren3d_terrain::aventure::start(
            [0., 0., 1800.],
            1_798_675_200.,
            pyren3d_terrain::sortie::sim::SimWeather::None,
        );
        let pack = Pack::default();
        let mut look = look();
        let (id, kind, capacity) = Pack::public_model("kiprun-flasque-running-500").unwrap();
        look.adventure.as_mut().unwrap().pockets[1] = Article { id, kind, capacity };
        let remote = Outfit::remote_look(&look.public_look()).unwrap();
        for (gesture, prop) in VERBS
            .into_iter()
            .zip([1, 4, 6, 21, 14, 12, 19, 1, 7, 13, 0, 16, 17])
        {
            let (source, slot, target) = match gesture {
                Act::Move => ("worn", "jacket", "jacket"),
                Act::Mix => ("waist", "waist", id),
                Act::Cup => ("cup", "cup", ""),
                _ => ("hand", "hand", ""),
            };
            let action = StorageAction {
                gesture,
                id: PROPS[prop].1,
                source,
                slot,
                target,
                hand: Some(0),
                consuming: matches!(gesture, Act::Drink | Act::Eat | Act::Cup),
                stowing: gesture == Act::Move,
                total: 0,
                handling: 0,
            };
            let mut clock = StorageClock::default();
            clock.start(Some(action));
            let packet = clock.public_handling(&pack, &run, look, false).unwrap();
            let received = RemoteHandling::update(None, &packet, remote, 1, 0.).unwrap();
            assert_eq!(received.motion.action, action);
        }
    }

    #[test]
    fn a_sip_runs_once_and_a_second_sip_has_a_new_serial() {
        let look = look();
        let packet = json!([65535, 1, 1, 0, 5, 0, 5, 0, 0, 0, 0, 0, 0]);
        let first = RemoteHandling::update(None, &packet, look, 1, 3.).unwrap();
        let again = RemoteHandling::update(Some(first), &packet, look, 1, 4.).unwrap();
        let sip = again.sample(4.).unwrap();
        assert_eq!(sip.time, 1.);
        assert_eq!(sip.action.hand, Some(0));
        assert!(again.sample(5.).is_none());
        let next = json!([0, 1, 1, 2, 6, 0, 6, 0, 0, 0, 0, 0, 0]);
        let new = RemoteHandling::update(Some(again), &next, look, 2, 5.).unwrap();
        let hose = new.sample(5.).unwrap();
        assert_eq!(hose.action.hand, None);
        assert_eq!(hose.time, 0.);
        let fill = json!([1, 8, 1, 1, 8, 0, 8, 0, 0, 0, 0, 0, 0]);
        let filling = RemoteHandling::update(None, &fill, look, 3, 6.);
        let tail = RemoteHandling::update(filling, &Value::Null, look, 0, 8.).unwrap();
        assert!(tail.sample(8.1).is_some());
        assert!(tail.sample(8.5).is_none());
    }

    #[test]
    fn freezes_at_the_received_phase_and_only_new_heartbeats_extend_a_pause() {
        let look = look();
        let mut packet = json!([2, 2, 2, 1, 1, 0, 1, 0, 12, 4, 375, 0, 0]);
        let live = RemoteHandling::update(None, &packet, look, 11, 0.).unwrap();
        assert_eq!(live.sample(0.).unwrap().time, 4.5);
        let fresh = RemoteHandling::update(Some(live), &packet, look, 12, 0.2).unwrap();
        assert_eq!(fresh.sample(0.2).unwrap().time, 4.5 + 0.2 * SPEED as f32);
        packet[10] = json!(500);
        packet[11] = json!(1);
        let paused = RemoteHandling::update(Some(fresh), &packet, look, 13, 1.).unwrap();
        let duplicate = RemoteHandling::update(Some(paused), &packet, look, 13, 5.).unwrap();
        assert_eq!(duplicate.sample(6.99).unwrap().time, 6.);
        assert!(duplicate.sample(7.).is_none());
        let confirmed = RemoteHandling::update(Some(paused), &packet, look, 14, 5.).unwrap();
        assert_eq!(confirmed.sample(8.).unwrap().time, 6.);
        packet[11] = json!(0);
        let next = RemoteHandling::update(Some(confirmed), &packet, look, 15, 8.).unwrap();
        assert_eq!(next.sample(9.).unwrap().time, 6. + SPEED as f32);
        assert!(next.sample(10.).is_none());
        assert!(RemoteHandling::update(Some(next), &Value::Null, look, 0, 8.5).is_none());
    }

    #[test]
    fn invalid_or_old_packets_cannot_construct_a_pose() {
        let look = look();
        let valid = json!([2, 2, 2, 1, 1, 0, 1, 0, 12, 4, 375, 0, 0]);
        for (i, n) in [
            (0, 65536),
            (1, 0),
            (1, 14),
            (2, 32),
            (3, 2),
            (4, 0),
            (4, 19),
            (5, 1),
            (6, 0),
            (7, 1),
            (8, 11),
            (8, 601),
            (9, 3),
            (10, 1001),
            (11, 2),
            (12, 1),
        ] {
            let mut bad = valid.clone();
            bad[i] = json!(n);
            assert!(
                RemoteHandling::update(None, &bad, look, 1, 0.).is_none(),
                "{bad}"
            );
        }
        for bad in [
            json!({"id":"creme"}),
            Value::Null,
            json!([1]),
            json!([2, 2, 2, 0.5, 1, 0, 1, 0, 12, 4, 375, 0, 0]),
        ] {
            assert!(RemoteHandling::update(None, &bad, look, 1, 0.).is_none());
        }
    }
}
