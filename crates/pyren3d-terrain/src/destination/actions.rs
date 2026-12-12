//! The action panel (§ 2, D37-18 to D37-23): the effort slider of the dock
//! and the rail of action buttons. Pure: the states and the reasons; the
//! rail calls the same functions as the Sac (O) and keeps no state.

use crate::physio::params::Params;
use crate::sortie::sim::Phase;
use crate::sortie::text::comma;

/// A notch of the effort slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notch {
    Zone(u8),
    Relance,
}

impl Notch {
    /// `1` … `5`, `relance` (`data-v` of the buttons).
    pub fn key(self) -> String {
        match self {
            Notch::Zone(z) => z.to_string(),
            Notch::Relance => "relance".to_string(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "relance" => Some(Notch::Relance),
            t => t
                .parse::<u8>()
                .ok()
                .filter(|z| (1..=5).contains(z))
                .map(Notch::Zone),
        }
    }
}

/// What the slider reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effort {
    /// Target zone (J / K, the notches).
    pub target: u8,
    /// The Relance notch is locked.
    pub relance: bool,
    /// Souffle gauge (0 … 1) and whether it is emptied (recharging).
    pub souffle: f64,
    pub souffle_empty: bool,
}

/// Grey Relance: « Souffle en recharge (18 %) » while the emptied gauge is
/// under the US-25 release share (30 %).
pub fn relance_reason(p: &Params, e: &Effort) -> Option<String> {
    (e.souffle_empty && e.souffle < p.souffle.release_at).then(|| {
        format!(
            "Souffle en recharge ({}\u{202f}%)",
            comma(e.souffle * 100.0, 0)
        )
    })
}

/// A click on a notch: the zone (Relance unlocked), or Relance locked —
/// a second click unlocks it. Err: the grey reason.
pub fn press(p: &Params, e: &mut Effort, n: Notch) -> Result<(), String> {
    match n {
        Notch::Zone(z) => {
            e.target = z.clamp(1, 5);
            e.relance = false;
            Ok(())
        }
        Notch::Relance => {
            if e.relance {
                e.relance = false;
                return Ok(());
            }
            if let Some(r) = relance_reason(p, e) {
                return Err(r);
            }
            e.relance = true;
            Ok(())
        }
    }
}

/// − / + one notch (Z5 + → Relance, Relance − → the target zone).
pub fn step(p: &Params, e: &mut Effort, up: bool) -> Result<(), String> {
    match (up, e.relance) {
        (true, true) => Ok(()),
        (false, true) => {
            e.relance = false;
            Ok(())
        }
        (true, false) if e.target >= 5 => press(p, e, Notch::Relance),
        (true, false) => press(p, e, Notch::Zone(e.target + 1)),
        (false, false) => press(p, e, Notch::Zone(e.target.saturating_sub(1).max(1))),
    }
}

/// « Souffle vide · retour en Z3 ».
pub fn relance_ended_text(target: u8) -> String {
    format!("Souffle vide · retour en Z{target}")
}

/// Which control J / K drive (§ 2.2): the effort by hand, the time in the
/// autoplay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JkDrives {
    Effort,
    Time,
}

pub fn jk_drives(autoplay: bool) -> JkDrives {
    if autoplay {
        JkDrives::Time
    } else {
        JkDrives::Effort
    }
}

/// A button of the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Boire,
    Manger,
    Vetement,
    Crampons,
    Piolet,
    Batons,
    Ravitailler,
}

impl Key {
    pub const ALL: [Key; 7] = [
        Key::Boire,
        Key::Manger,
        Key::Vetement,
        Key::Crampons,
        Key::Piolet,
        Key::Batons,
        Key::Ravitailler,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Key::Boire => "boire",
            Key::Manger => "manger",
            Key::Vetement => "vetement",
            Key::Crampons => "crampons",
            Key::Piolet => "piolet",
            Key::Batons => "batons",
            Key::Ravitailler => "ravitailler",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Key::ALL.into_iter().find(|k| k.key() == text)
    }

    /// The buttons with a standing stop (one at a time).
    pub fn stops(self) -> bool {
        !matches!(self, Key::Boire | Key::Manger)
    }
}

/// The standing stop in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopNow {
    pub key: Key,
    pub total_s: f64,
    pub left_s: f64,
}

/// A gear item of the rail.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GearItem {
    pub carried: bool,
    /// On (crampons aux pieds, piolet / bâtons en main).
    pub on: bool,
    /// Duration of the next gesture (read from the US-34 parameters), s.
    pub gesture_s: f64,
}

/// The water or refuge context of « Ravitailler ».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Supply {
    /// A guarded refuge in the US-36 radius: its name, whether usable now
    /// (open or « non vérifiée »), the closed pill otherwise, whether a
    /// resupply is planned there, the stop's duration.
    pub refuge: Option<(String, bool, String, bool, f64)>,
    /// The nearest water point within 500 m: name, distance, potable.
    pub water: Option<(String, f64, bool)>,
    /// Containers to fill (0: full), and their refill time (20 s each).
    pub units_to_fill: usize,
    pub refill_s: f64,
}

/// What the rail reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RailInput {
    pub phase: Option<Phase>,
    /// Water carried, L (`None`: no container).
    pub water_l: Option<f64>,
    /// What « Boire » would drink, L.
    pub drink_l: f64,
    /// The next article in the Sac's order and its portions left.
    pub food: Option<(String, u32)>,
    /// Beyond the US-28 availability cap (warning, not a block).
    pub food_capped: bool,
    /// Layers: none in the Sac (`None`), else the suggestion `(name, put
    /// on)` of the thermal rule.
    pub layers: Option<Option<(String, bool)>>,
    /// Layers the ▾ list can put on or take off now (Mettre / Enlever;
    /// none during a change).
    pub layer_choices: usize,
    pub stop: Option<StopNow>,
    pub crampons: GearItem,
    pub piolet: GearItem,
    pub batons: GearItem,
    pub supply: Supply,
    /// The remplir radius (US-29, 15 m).
    pub reach_m: f64,
}

/// A rendered button: two lines, the reason always written.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub key: Key,
    pub label: String,
    pub state: String,
    pub enabled: bool,
    /// Share done of its stop in progress (the fill).
    pub progress: Option<f64>,
    /// « potabilité non garantie »: amber.
    pub amber: bool,
    /// A ▾ list (Manger, Vêtement).
    pub list: bool,
    /// Greyed « Ravitailler » with a known water point: a click pins it.
    pub pins_water: bool,
}

pub const NOT_STARTED: &str = "Sortie pas commencée · préparez le Sac (O)";
pub const PAUSED: &str = "Sortie en pause";
pub const BUSY: &str = "Action en cours";
pub const NOT_IN_SAC: &str = "Pas dans le Sac";
/// Vêtement unavailable: no layer can be put on or taken off (§ 2.3).
pub const NO_LAYER_TO_CHANGE: &str = "Aucune couche à changer";
/// Vêtement without a suggestion: the ▾ list (Mettre / Enlever).
pub const LAYER_CHOOSE: &str = "arrêt 30\u{202f}s · choisir dans la liste";

/// « 0:18 ».
fn mss(s: f64) -> String {
    let s = s.max(0.0).ceil() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// « 30 s », « 2 min ».
fn dur(s: f64) -> String {
    crate::physio::materiel::duration_text(s)
}

fn gear_button(
    key: Key,
    item: GearItem,
    label_on: &str,
    label_off: &str,
) -> (String, String, bool) {
    if !item.carried {
        let name = match key {
            Key::Crampons => "Crampons",
            Key::Piolet => "Piolet",
            _ => "Bâtons",
        };
        return (name.to_string(), NOT_IN_SAC.to_string(), false);
    }
    let label = if item.on { label_off } else { label_on };
    (
        label.to_string(),
        format!("arrêt {}", dur(item.gesture_s)),
        true,
    )
}

/// The seven buttons (§ 2.3, § 2.4).
pub fn rail(input: &RailInput) -> Vec<Button> {
    let mut out = Vec::with_capacity(7);
    for key in Key::ALL {
        let mut b = Button {
            key,
            label: String::new(),
            state: String::new(),
            enabled: true,
            progress: None,
            amber: false,
            list: matches!(key, Key::Manger | Key::Vetement),
            pins_water: false,
        };
        match key {
            Key::Boire => {
                b.label = "Boire".into();
                match input.water_l {
                    None => {
                        b.state = "Aucune flasque dans le Sac".into();
                        b.enabled = false;
                    }
                    Some(l) if l <= 1e-6 => {
                        b.state = "Flasques vides".into();
                        b.enabled = false;
                    }
                    Some(l) => {
                        b.state = format!(
                            "sans arrêt · {}\u{202f}L · {}\u{202f}L",
                            comma(input.drink_l, 2),
                            comma(l, 1)
                        )
                    }
                }
            }
            Key::Manger => {
                b.label = "Manger".into();
                match &input.food {
                    None => {
                        b.state = "Sac vide".into();
                        b.enabled = false;
                    }
                    Some((name, left)) => {
                        b.state = if input.food_capped {
                            "Plafond d’absorption atteint".to_string()
                        } else {
                            format!("sans arrêt · {name} × {left}")
                        };
                    }
                }
            }
            Key::Vetement => {
                b.label = "Vêtement".into();
                match &input.layers {
                    None => {
                        b.state = "Aucune couche dans le Sac".into();
                        b.enabled = false;
                    }
                    // No suggestion: the ▾ list still changes a layer.
                    Some(None) if input.layer_choices > 0 => {
                        b.state = LAYER_CHOOSE.into();
                    }
                    // Nothing can be put on or taken off: unavailable.
                    Some(None) => {
                        b.state = NO_LAYER_TO_CHANGE.into();
                        b.enabled = false;
                    }
                    Some(Some((name, on))) => {
                        b.state = format!(
                            "arrêt 30\u{202f}s · {} {}",
                            if *on { "mettre" } else { "retirer" },
                            name
                        );
                    }
                }
            }
            Key::Crampons => {
                let (l, s, e) = gear_button(
                    key,
                    input.crampons,
                    "Crampons · chausser",
                    "Crampons · déchausser",
                );
                (b.label, b.state, b.enabled) = (l, s, e);
            }
            Key::Piolet => {
                let (l, s, e) =
                    gear_button(key, input.piolet, "Piolet · sortir", "Piolet · ranger");
                (b.label, b.state, b.enabled) = (l, s, e);
            }
            Key::Batons => {
                let (l, s, e) =
                    gear_button(key, input.batons, "Bâtons · sortir", "Bâtons · ranger");
                (b.label, b.state, b.enabled) = (l, s, e);
            }
            Key::Ravitailler => ravitailler(input, &mut b),
        }
        // One stop at a time (§ 2.4).
        if let Some(stop) = input.stop {
            if stop.key == key {
                b.enabled = true;
                b.progress = Some(if stop.total_s > 0.0 {
                    (1.0 - stop.left_s / stop.total_s).clamp(0.0, 1.0)
                } else {
                    1.0
                });
                b.state = format!("arrêt {} · reste {}", dur(stop.total_s), mss(stop.left_s));
                b.amber = false;
                b.pins_water = false;
            } else if key.stops() && b.state != NOT_IN_SAC {
                b.enabled = false;
                b.state = BUSY.into();
                b.pins_water = false;
            }
        }
        // Prête and pause (§ 2.4).
        match input.phase {
            Some(Phase::Running) => {}
            Some(Phase::Paused) => {
                if b.state != NOT_IN_SAC {
                    b.state = PAUSED.into();
                }
                b.enabled = false;
            }
            _ => {
                if b.state != NOT_IN_SAC {
                    b.state = NOT_STARTED.into();
                }
                b.enabled = false;
                b.pins_water = false;
            }
        }
        out.push(b);
    }
    out
}

fn ravitailler(input: &RailInput, b: &mut Button) {
    let s = &input.supply;
    b.label = "Ravitailler".into();
    if let Some((name, usable, pill, planned, stop_s)) = &s.refuge {
        if *usable {
            b.label = format!("Ravitailler · {name}");
            b.state = if *planned {
                format!("eau et réassort · arrêt {}", dur(*stop_s))
            } else if s.units_to_fill == 0 {
                "Flasques pleines".to_string()
            } else {
                format!("eau · arrêt {}", dur(*stop_s))
            };
            b.enabled = *planned || s.units_to_fill > 0;
            return;
        }
        if s.water.as_ref().is_none_or(|w| w.1 > input.reach_m) {
            b.state = pill.clone();
            b.enabled = false;
            return;
        }
    }
    match &s.water {
        Some((name, d, potable)) if *d <= input.reach_m => {
            b.label = format!("Remplir · {name}");
            if s.units_to_fill == 0 {
                b.state = "Flasques pleines".into();
                b.enabled = false;
            } else if *potable {
                b.state = format!("arrêt {}", dur(s.refill_s));
            } else {
                b.state = "potabilité non garantie".into();
                b.amber = true;
            }
        }
        Some((_, d, _)) => {
            b.state = format!("Source à {:.0}\u{202f}m", d);
            b.enabled = false;
            b.pins_water = true;
        }
        None => {
            b.state = "Aucun point d’eau à moins de 500\u{202f}m".into();
            b.enabled = false;
        }
    }
}

/// Opening a ▾ list pauses the autoplay beyond ×1 (like the Sac, D37-23);
/// by hand and at ×1, no.
pub fn list_pauses(autoplay: bool, multiplier_index: usize) -> bool {
    autoplay && multiplier_index > 0
}
