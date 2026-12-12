//! The destination and its guidance (§ 1.6 – 1.9, D37-3, D37-12 to D37-16).
//!
//! The guidance is a US-32 autoplay (choice PO 37.2 A): the destination
//! becomes the run's route profile (D32-16) and [`crate::sortie::sim`]
//! follows it unchanged — multipliers, automatic management, alerts, the
//! arrival pause, the US-24 rule 32.2. This module keeps what the run does
//! not: the stops (destination and waypoints), which ones were reached,
//! whether the hand was taken back with the destination kept, and the
//! records of the bilan. Nothing here is broadcast (D37-25).

use serde::{Deserialize, Serialize};

use crate::sortie::text::duration;

pub const CANCELLED_PILL: &str =
    "Destination annulée · cliquez sur le terrain ou Espace pour continuer à la main";
pub const KEPT_LINE: &str = "Destination gardée · Autoplay ou Y pour y retourner";
pub const NOTHING_TO_FOLLOW: &str =
    "Cliquez sur le terrain pour une destination, ou choisissez un itinéraire (Découvrir) ou une trace (T)";
pub const PIN_POSED: &str = "Épingle posée · « Aller ici » pour partir · Échap annule";
pub const MAX_STEPS: &str = "10 étapes au plus";

/// A stop of the destination (the last one is the destination).
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// Local metres.
    pub pos: [f64; 2],
    pub name: String,
}

/// What the autoplay follows (D37-13, D32-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    Destination,
    Itinerary,
    Track,
    /// Nothing: no autoplay, the message, Découvrir is not opened.
    Nothing,
}

/// Destination first, then the US-27 itinerary, then the active track.
pub fn follow(destination: bool, itinerary: bool, track: bool) -> Follow {
    if destination {
        Follow::Destination
    } else if itinerary {
        Follow::Itinerary
    } else if track {
        Follow::Track
    } else {
        Follow::Nothing
    }
}

/// The multiplier index « Aller ici » uses (D37-12): the current one during
/// an autoplay, ×1 (index 0) from the manual or from « Prête ».
pub fn go_multiplier(autoplay_running: bool, current: usize) -> usize {
    if autoplay_running {
        current
    } else {
        0
    }
}

/// What cancelling the destination does (§ 1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    /// The autoplay goes back to the US-27 itinerary or the track
    /// (raccrochage US-32 at 30 m).
    Fallback,
    /// The run pauses with [`CANCELLED_PILL`].
    Pause,
    /// By hand or before the start: nothing else changes.
    Nothing,
}

/// One destination of the run, for the bilan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DestRow {
    pub name: String,
    /// Estimated total time at « Aller ici » (simulated when it was ready,
    /// else « ≈ »), s.
    pub estimated_s: f64,
    pub simulated: bool,
    /// Simulated second of « Aller ici ».
    pub go_s: u32,
    /// Total time realised (arrival − « Aller ici »), s.
    pub realised_s: Option<f64>,
    /// « atteinte », « remplacée », « annulée », « en cours ».
    pub status: String,
}

impl DestRow {
    /// (réalisé − estimé) / estimé, %.
    pub fn gap_pct(&self) -> Option<f64> {
        self.realised_s
            .filter(|_| self.estimated_s > 0.0)
            .map(|r| (r - self.estimated_s) / self.estimated_s * 100.0)
    }
}

/// The destination part of the bilan (`StoredBilan::destination`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DestBilan {
    pub rows: Vec<DestRow>,
    /// `(t s, « Étape 1 atteinte · Lac de Cregüeña »)`.
    pub steps: Vec<(u32, String)>,
    /// `(t s, « Destination annulée · … »)` and replacements.
    pub cancels: Vec<(u32, String)>,
    /// Gestures of the action panel, marked « manuel ».
    pub manual: Vec<(u32, String)>,
}

impl DestBilan {
    /// « Vers Lac de Cregüeña → Refuge de la Renclusa » (destinations
    /// reached in order), `None` when none was reached.
    pub fn header(&self) -> Option<String> {
        let names: Vec<&str> = self
            .rows
            .iter()
            .filter(|r| r.status == "atteinte")
            .map(|r| r.name.as_str())
            .collect();
        (!names.is_empty()).then(|| format!("Vers {}", names.join(" → ")))
    }

    /// The timestamped key events `(t s, key, label)`.
    pub fn events(&self) -> Vec<(u32, &'static str, String)> {
        let mut out: Vec<(u32, &'static str, String)> = Vec::new();
        for r in &self.rows {
            out.push((
                r.go_s,
                "destination",
                format!(
                    "Destination fixée · {} · estimé {}",
                    r.name,
                    duration(r.estimated_s)
                ),
            ));
            if let (Some(real), Some(gap)) = (r.realised_s, r.gap_pct()) {
                out.push((
                    r.go_s + real as u32,
                    "destination-arrivee",
                    format!(
                        "Arrivée · {} · réalisé {} · écart {}",
                        r.name,
                        duration(real),
                        gap_text(gap)
                    ),
                ));
            }
        }
        for (t, s) in &self.steps {
            out.push((*t, "etape", s.clone()));
        }
        for (t, s) in &self.cancels {
            out.push((*t, "destination-annulee", s.clone()));
        }
        for (t, s) in &self.manual {
            out.push((*t, "manuel", s.clone()));
        }
        out.sort_by_key(|e| e.0);
        out
    }
}

/// « +11 % », « −4 % ».
pub fn gap_text(pct: f64) -> String {
    let r = pct.round();
    if r < 0.0 {
        format!("\u{2212}{:.0}\u{202f}%", -r)
    } else {
        format!("+{r:.0}\u{202f}%")
    }
}

/// The destination of the run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guide {
    /// Stops not reached yet, in order (the last is the destination).
    pub stops: Vec<Stop>,
    /// End of each remaining stop along the current route profile, m.
    pub ends_d: Vec<f64>,
    /// The hand was taken back: the destination is kept (route at 50 %),
    /// recomputed from the runner on resume.
    pub kept: bool,
    /// The start of the run (« Revenir au départ »).
    pub start: Option<[f64; 2]>,
    /// The arrival was declared at the last stop.
    pub arrived: bool,
    pub bilan: DestBilan,
}

impl Guide {
    pub fn active(&self) -> bool {
        !self.stops.is_empty()
    }

    pub fn destination(&self) -> Option<&Stop> {
        self.stops.last()
    }

    /// « Aller ici » / « Remplacer la destination »: the stops, the
    /// estimate at this second. A destination in progress is recorded as
    /// « remplacée ».
    pub fn go(&mut self, stops: Vec<Stop>, now_s: u32, estimated_s: f64, simulated: bool) {
        if let Some(prev) = self.stops.last().cloned() {
            self.close_row(now_s, "remplacée");
            self.bilan
                .cancels
                .push((now_s, format!("Destination remplacée · {}", prev.name)));
        }
        let name = stops.last().map(|s| s.name.clone()).unwrap_or_default();
        self.stops = stops;
        self.ends_d.clear();
        self.kept = false;
        self.arrived = false;
        self.bilan.rows.push(DestRow {
            name,
            estimated_s,
            simulated,
            go_s: now_s,
            realised_s: None,
            status: "en cours".into(),
        });
    }

    /// The simulated estimate arrived after « Aller ici » (the ≈ one was
    /// recorded): it replaces it, once.
    pub fn refine(&mut self, simulated_s: f64) {
        if let Some(r) = self
            .bilan
            .rows
            .last_mut()
            .filter(|r| r.status == "en cours" && !r.simulated)
        {
            r.estimated_s = simulated_s;
            r.simulated = true;
        }
    }

    fn close_row(&mut self, now_s: u32, status: &str) {
        if let Some(r) = self
            .bilan
            .rows
            .last_mut()
            .filter(|r| r.status == "en cours")
        {
            r.status = status.to_string();
            if status == "atteinte" {
                r.realised_s = Some(f64::from(now_s.saturating_sub(r.go_s)));
            }
        }
    }

    /// « Ajouter une étape »: the point at the end of the list, at most
    /// `max` stops (`destination.etapes_max`).
    pub fn add_step(&mut self, stop: Stop, max: usize) -> Result<(), &'static str> {
        if self.stops.len() >= max {
            return Err(MAX_STEPS);
        }
        // The destination is now this stop (the bilan's row follows).
        if let Some(r) = self
            .bilan
            .rows
            .last_mut()
            .filter(|r| r.status == "en cours")
        {
            r.name = stop.name.clone();
        }
        self.stops.push(stop);
        self.ends_d.clear();
        Ok(())
    }

    /// « Retirer cette étape » (not the destination itself).
    pub fn remove_step(&mut self, i: usize) -> bool {
        if i + 1 >= self.stops.len() {
            return false;
        }
        self.stops.remove(i);
        self.ends_d.clear();
        true
    }

    /// « Revenir au départ »: the run's start as the last stop.
    pub fn back_to_start(&mut self, max: usize) -> Result<(), &'static str> {
        let start = self.start.ok_or(MAX_STEPS)?;
        self.add_step(
            Stop {
                pos: start,
                name: "Départ de la sortie".into(),
            },
            max,
        )
    }

    /// The route profile was built for the remaining stops: their ends.
    pub fn set_ends(&mut self, ends_d: Vec<f64>) {
        self.ends_d = ends_d;
    }

    /// Progress along the profile: the waypoints passed this step (pills
    /// « Étape 1 atteinte · Lac de Cregüeña », no pause). The last stop is
    /// the run's arrival, declared by the step itself.
    pub fn progress(&mut self, cursor_d: f64, now_s: u32) -> Vec<String> {
        let mut out = Vec::new();
        while self.stops.len() > 1 && self.ends_d.first().is_some_and(|d| cursor_d >= *d - 0.5) {
            let s = self.stops.remove(0);
            self.ends_d.remove(0);
            let n = self.bilan.steps.len() + 1;
            let text = format!("Étape {n} atteinte · {}", s.name);
            self.bilan.steps.push((now_s, text.clone()));
            out.push(text);
        }
        out
    }

    /// The run declared its arrival at the last stop.
    pub fn arrive(&mut self, now_s: u32) -> Option<String> {
        let s = self.stops.pop()?;
        self.stops.clear();
        self.ends_d.clear();
        self.arrived = true;
        self.close_row(now_s, "atteinte");
        Some(s.name)
    }

    /// « × Annuler » (never Échap). `fallback`: a US-27 itinerary or a
    /// track to go back to; `autoplay`: the guidance was running.
    pub fn cancel(&mut self, now_s: u32, fallback: bool, autoplay: bool) -> Cancel {
        let Some(s) = self.stops.last().cloned() else {
            return Cancel::Nothing;
        };
        self.close_row(now_s, "annulée");
        self.bilan
            .cancels
            .push((now_s, format!("Destination annulée · {}", s.name)));
        self.stops.clear();
        self.ends_d.clear();
        self.kept = false;
        match (autoplay, fallback) {
            (true, true) => Cancel::Fallback,
            (true, false) => Cancel::Pause,
            _ => Cancel::Nothing,
        }
    }

    /// A direction key during the guidance (D37-14): the hand at ×1, the
    /// destination kept.
    pub fn take_back(&mut self) {
        if self.active() {
            self.kept = true;
        }
    }

    /// A gesture of the action panel (« manuel »).
    pub fn note_manual(&mut self, now_s: u32, label: String) {
        self.bilan.manual.push((now_s, format!("{label} (manuel)")));
    }

    /// The bilan part (`None` when nothing happened).
    pub fn bilan(&self) -> Option<DestBilan> {
        let b = &self.bilan;
        (!b.rows.is_empty() || !b.manual.is_empty()).then(|| b.clone())
    }
}
