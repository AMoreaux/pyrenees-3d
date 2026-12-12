//! French texts of the run: chronometers, alert and event labels (the
//! ghost's alert table, the bilan's key events). Thin no-break spaces
//! before units, decimal comma, « − » for minus.

use super::sim::{AlertKind, EventKind, Sortie};

/// « 1:32:40 ».
pub fn hms(s: u32) -> String {
    format!("{}:{:02}:{:02}", s / 3_600, s / 60 % 60, s % 60)
}

/// « 1:05 » (hours and minutes of simulated time).
pub fn hm(s: u32) -> String {
    format!("{}:{:02}", s / 3_600, s / 60 % 60)
}

/// Decimal comma.
pub fn comma(x: f64, decimals: usize) -> String {
    format!("{x:.decimals$}")
        .replace('.', ",")
        .replace('-', "−")
}

/// « 7,4 km » / « 850 m ».
pub fn km(m: f64) -> String {
    if m >= 1_000.0 {
        format!("{}\u{202f}km", comma(m / 1_000.0, 1))
    } else {
        format!("{:.0}\u{202f}m", m.max(0.0))
    }
}

/// « 25 min » / « 1 h 05 ».
pub fn duration(s: f64) -> String {
    let m = (s.max(0.0) / 60.0).round() as u64;
    if m < 60 {
        format!("{m}\u{202f}min")
    } else {
        format!("{}\u{202f}h\u{202f}{:02}", m / 60, m % 60)
    }
}

/// « 6:45 /km ».
pub fn pace(s_per_km: Option<f64>) -> String {
    match s_per_km {
        Some(p) if p.is_finite() => {
            let s = p.round() as u64;
            format!("{}:{:02}\u{202f}/km", s / 60, s % 60)
        }
        _ => "—".to_string(),
    }
}

/// The label of an alert at second `t`, as the ghost's summary lists it.
pub fn alert_label(k: AlertKind, t: u32, s: &Sortie) -> String {
    let at = hm(t);
    match k {
        AlertKind::SouffleTwice => format!("{at} · Souffle vidé deux fois · zone gardée"),
        AlertKind::NoPlan => format!("{at} · Rappel : aucun apport depuis 45\u{202f}min"),
        AlertKind::SacEmpty => format!("{at} · Sac vide"),
        AlertKind::LowReserves => {
            let min = s
                .samples
                .iter()
                .map(|q| q.glycogen_frac)
                .fold(1.0, f64::min);
            format!(
                "Réserves basses (fringale) dès {at} · {:.0}\u{202f}% au plus bas",
                min * 100.0
            )
        }
        AlertKind::FlasksEmpty => format!("{at} · Flasques vides"),
        AlertKind::Dehydrated => format!("Déshydratation au-delà de −2\u{202f}% dès {at}"),
        AlertKind::NonPotable { .. } => {
            format!("{at} · Source sans tag de potabilité · non utilisée")
        }
        AlertKind::ColdNoLayer => {
            let froid = s.rt.thermal.as_ref().map_or(0.0, |t| t.froid_s);
            format!("Froid sans couche disponible · {}", duration(froid))
        }
        AlertKind::SlopeOutOfModel { deg } => format!("{at} · Terrain hors modèle ({deg}°)"),
        AlertKind::OffDem => {
            let d = s.samples.last().map_or(0.0, |q| q.d);
            format!("Partiel · s’arrête à {} (hors MNT)", km(d))
        }
        AlertKind::Sunset => {
            let set = s
                .setup
                .sunset_unix_s
                .map(|u| {
                    let c = crate::fantome::tz::paris_civil(u as i64);
                    format!("{}:{:02}", c.h, c.mi)
                })
                .unwrap_or_default();
            format!("Arrivée prévue après la lumière du jour (coucher {set})")
        }
        AlertKind::AskEat { .. } => format!("{at} · Manger ?"),
        AlertKind::AskDrink => format!("{at} · Boire ?"),
        AlertKind::AskRefill { .. } => format!("{at} · Remplir ?"),
        AlertKind::AskLayer { worn, .. } => {
            format!(
                "{at} · {} ?",
                if worn {
                    "Mettre une couche"
                } else {
                    "Retirer une couche"
                }
            )
        }
        AlertKind::TrackHidden => format!("{at} · Trace masquée"),
        AlertKind::GearMissing {
            missing,
            class,
            label,
            deg,
            at_m,
            ..
        } => {
            let cause = format!(
                "{} ({} {deg}°)",
                missing.lower(),
                crate::physio::materiel::class_name(class, label)
            );
            if s.setup.ghost {
                format!(
                    "{at} · Bloqué · {cause} · s’arrête à {}",
                    km(f64::from(at_m))
                )
            } else {
                format!("{at} · Bloqué · {cause} · à {}", km(f64::from(at_m)))
            }
        }
        AlertKind::GroundFreezes { .. } => {
            let prec = s.freezes.iter().find(|f| f.0 == t).map_or(0, |f| f.1);
            format!(
                "{at} · Sol gelé sans crampons · {} en progression précaire",
                duration(f64::from(prec))
            )
        }
        // US-35: the ghost continues (default resolution).
        AlertKind::Storm { in_min } => {
            if s.setup.ghost {
                format!("{at} · Orage annoncé · continué")
            } else {
                format!("{at} · {}", storm_text(in_min))
            }
        }
        // US-36: the ghost's default resolution is « non utilisé ».
        AlertKind::RefugeUnverified { at: i } => {
            if s.setup.ghost {
                format!(
                    "{at} · {} · ouverture non vérifiée · non utilisé",
                    s.refuge_name(i)
                )
            } else {
                format!("{at} · {} · ouverture non vérifiée", s.refuge_name(i))
            }
        }
        AlertKind::RefugeClosed { at: i } => {
            format!(
                "{at} · {} fermé · achats prévus non faits",
                s.refuge_name(i)
            )
        }
        AlertKind::AskRefuge { at: i } => {
            format!("{at} · {} · remplir et se ravitailler ?", s.refuge_name(i))
        }
    }
}

/// US-35: « Orage annoncé dans 30 min » (« Orage annoncé » when it is
/// already there).
pub fn storm_text(in_min: u32) -> String {
    if in_min == 0 {
        "Orage annoncé".to_string()
    } else {
        format!("Orage annoncé dans {in_min}\u{202f}min")
    }
}

/// The question shown at a pause on alert (the autoplay's pill).
pub fn alert_question(k: AlertKind) -> &'static str {
    match k {
        AlertKind::SouffleTwice => "Souffle vidé deux fois en 10 min · baisser d’une zone ?",
        AlertKind::NoPlan => "Aucun apport depuis 45 min · aucun plan d’apport dans le Sac",
        AlertKind::SacEmpty => "Sac vide · plus d’apport possible",
        AlertKind::LowReserves => "Réserves basses atteintes",
        AlertKind::FlasksEmpty => "Flasques vides",
        AlertKind::Dehydrated => "Bilan hydrique au-delà de −2 %",
        AlertKind::NonPotable { .. } => "Source sans tag de potabilité · Remplir ?",
        AlertKind::ColdNoLayer => "Froid persistant · aucune couche disponible",
        AlertKind::SlopeOutOfModel { .. } => "Pente au-delà de 50° · terrain hors modèle",
        AlertKind::OffDem => "Portion hors MNT · l’itinéraire s’arrête ici",
        AlertKind::Sunset => "Lumière figée, la nuit n’est pas rendue",
        AlertKind::AskEat { .. } => "Manger la portion suivante du Sac ?",
        AlertKind::AskDrink => "Boire ?",
        AlertKind::AskRefill { .. } => "Point d’eau potable · Remplir ?",
        AlertKind::AskLayer { worn: true, .. } => {
            "Même état thermique depuis 5 min · mettre une couche ?"
        }
        AlertKind::AskLayer { .. } => "Même état thermique depuis 5 min · retirer une couche ?",
        AlertKind::TrackHidden => "Trace suivie masquée",
        AlertKind::GearMissing {
            missing: crate::physio::materiel::Missing::Crampons,
            in_sac: true,
            ..
        } => "Crampons requis · chausser les crampons ?",
        AlertKind::GearMissing {
            missing: crate::physio::materiel::Missing::Piolet,
            in_sac: true,
            ..
        } => "Piolet requis · sortir le piolet ?",
        AlertKind::GearMissing { in_sac: true, .. } => {
            "Crampons et piolet requis · chausser et sortir le piolet ?"
        }
        AlertKind::GearMissing { .. } => {
            "Matériel requis absent du Sac · l’autoplay ne peut pas continuer"
        }
        AlertKind::GroundFreezes { .. } => "Le sol gèle · chausser les crampons ?",
        AlertKind::Storm { .. } => {
            "Orage annoncé dans 30 min · la foudre n’est pas simulée, à vous de décider"
        }
        AlertKind::RefugeUnverified { .. } => "Refuge : ouverture non vérifiée · se ravitailler ?",
        AlertKind::RefugeClosed { .. } => "Refuge fermé · achats prévus impossibles",
        AlertKind::AskRefuge { .. } => "Refuge ouvert · remplir et se ravitailler ?",
    }
}

/// The action an alert proposes (its button), if any.
pub fn alert_action(k: AlertKind) -> Option<&'static str> {
    match k {
        AlertKind::SouffleTwice => Some("Baisser d’une zone"),
        AlertKind::NonPotable { .. } | AlertKind::AskRefill { .. } => Some("Remplir"),
        AlertKind::AskEat { .. } => Some("Manger"),
        AlertKind::AskDrink => Some("Boire"),
        AlertKind::AskLayer { worn: true, .. } => Some("Mettre"),
        AlertKind::AskLayer { .. } => Some("Retirer"),
        AlertKind::SlopeOutOfModel { .. } => Some("Continuer (hors modèle)"),
        AlertKind::GearMissing {
            missing: crate::physio::materiel::Missing::Crampons,
            in_sac: true,
            ..
        } => Some("Chausser (2 min)"),
        AlertKind::GearMissing {
            missing: crate::physio::materiel::Missing::Piolet,
            in_sac: true,
            ..
        } => Some("Sortir le piolet (15 s)"),
        AlertKind::GearMissing { in_sac: true, .. } => {
            Some("Chausser et sortir le piolet · 2 min 15")
        }
        AlertKind::GroundFreezes { in_sac: true } => Some("Chausser (2 min)"),
        AlertKind::RefugeUnverified { .. } => Some("Se ravitailler"),
        AlertKind::AskRefuge { .. } => Some("Remplir et se ravitailler"),
        _ => None,
    }
}

/// A key event of the bilan; `None` for the ones not listed (start,
/// pauses).
pub fn event_label(k: &EventKind) -> Option<String> {
    Some(match k {
        EventKind::Eat { name, g, auto, .. } => format!(
            "{} · {}\u{202f}g{}",
            name,
            comma(*g, 0),
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::Drink { l, auto } => format!(
            "Boire · {}\u{202f}L{}",
            comma(*l, 2),
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::Refill {
            stand_s,
            auto,
            filtered,
            ..
        } => format!(
            "{} · {}\u{202f}s{}",
            if *filtered {
                "Remplissage filtré"
            } else {
                "Remplissage"
            },
            comma(*stand_s, 0),
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::Layer {
            name, worn, auto, ..
        } => format!(
            "{} {}{}",
            name,
            if *worn { "mis" } else { "retiré" },
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::Decision { applied } => {
            if *applied {
                "Décision : action appliquée".to_string()
            } else {
                "Décision : continuer sans action".to_string()
            }
        }
        EventKind::LowReserves => "Réserves basses".to_string(),
        EventKind::Dehydrated => "Déshydratation au-delà de −2\u{202f}%".to_string(),
        EventKind::Cold => "Vous avez froid".to_string(),
        EventKind::SouffleEmptied => "Souffle vidé".to_string(),
        EventKind::Arrival => "Arrivée".to_string(),
        EventKind::Autoplay { multiplier } => {
            format!("Autoplay {}", super::clock::multiplier_text(*multiplier))
        }
        EventKind::TakeBack => "Reprise de la main".to_string(),
        EventKind::Multiplier { from, to } => format!(
            "Multiplicateur {} → {}",
            super::clock::multiplier_text(*from),
            super::clock::multiplier_text(*to)
        ),
        EventKind::Fallback { from, to } => {
            format!("Repli {}", super::clock::fallback_text(*from, *to))
        }
        EventKind::Gesture {
            gesture,
            duration_s,
            auto,
        } => format!(
            "{} · {}{}",
            gesture.verb(),
            crate::physio::materiel::duration_text(*duration_s),
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::Blocked(b) => format!("Bloqué · {}", b.cause()),
        EventKind::Freeze => "Sol gelé sans crampons".to_string(),
        EventKind::Meteo(m) => m.label(),
        EventKind::RefugeWater {
            refuge,
            stand_s,
            auto,
            ..
        } => format!(
            "Refuge · eau · {} · {}{}",
            refuge,
            crate::ravitaillement::arret::duration_text(*stand_s),
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::RefugeSupply {
            refuge,
            g,
            stand_s,
            auto,
            ..
        } => format!(
            "Refuge · ravitaillement · {} · {}\u{202f}g · {}{}",
            refuge,
            comma(*g, 0),
            crate::ravitaillement::arret::duration_text(*stand_s),
            if *auto { " (auto)" } else { "" }
        ),
        EventKind::RefugeClosed { refuge, pill } => format!("Refuge fermé · {refuge} · {pill}"),
        EventKind::RefugeUnverified { refuge } => {
            format!("Ouverture non vérifiée · {refuge}")
        }
        EventKind::Alert(_) | EventKind::Start { .. } | EventKind::Pause | EventKind::Resume => {
            return None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_formats() {
        assert_eq!(hms(5_560), "1:32:40");
        assert_eq!(hms(0), "0:00:00");
        assert_eq!(hm(3_900), "1:05");
        assert_eq!(km(7_400.0), "7,4\u{202f}km");
        assert_eq!(km(850.0), "850\u{202f}m");
        assert_eq!(duration(1_500.0), "25\u{202f}min");
        assert_eq!(duration(3_900.0), "1\u{202f}h\u{202f}05");
        assert_eq!(pace(Some(405.0)), "6:45\u{202f}/km");
        assert_eq!(pace(None), "—");
        assert_eq!(comma(-1.25, 1), "−1,2");
    }
}
