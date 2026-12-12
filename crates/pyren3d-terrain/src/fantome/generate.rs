//! « Générer un fantôme (GPX) » (D32-15): the autoplay ×1 without any
//! rendering — the same [`Sortie::step`], always « Automatique », each
//! alert resolved by the default of Space (continue without the proposed
//! action) and listed with its simulated time. The ghost consumes nothing
//! of the Sac: it runs on its own copy of the Réaliste.
//!
//! **Time slicing.** [`GhostRun::run`] plays at most `n` steps and returns;
//! the viewer calls it with a budget of about 8 ms per animation frame so
//! the main thread is never blocked (a Web Worker can call the same API
//! later: the state is plain data).

use super::gpx_out::GhostPoint;
use crate::physio::session::Realiste;
use crate::sortie::bilan::{slope_classes, totals, SlopeClass, Totals};
use crate::sortie::route::{Partial, RouteProfile};
use crate::sortie::sim::{Alert, AlertKind, EventKind, Gestion, Motion, Phase, Setup, Sortie};
use crate::sortie::text::{alert_label, duration, hm, km};

/// A ghost being computed.
#[derive(Clone, Debug)]
pub struct GhostRun {
    pub sortie: Sortie,
    pub done: bool,
}

impl GhostRun {
    /// From the start of `route`, with a copy of the Réaliste (its Sac
    /// loaded). The setup's gestion is forced to « Automatique ».
    pub fn new(rt: Realiste, route: RouteProfile, setup: Setup) -> Self {
        Self::with_refuges(rt, route, setup, Vec::new(), Vec::new())
    }

    /// US-36: with the refuges of the area and a copy of the Sac's « au
    /// refuge » articles (the ghost never consumes the Sac).
    pub fn with_refuges(
        rt: Realiste,
        route: RouteProfile,
        mut setup: Setup,
        sites: Vec<crate::ravitaillement::proximite::RefugeSite>,
        articles: Vec<crate::ravitaillement::au_refuge::AuRefuge>,
    ) -> Self {
        setup.ghost = true;
        setup.gestion = Gestion::Auto;
        let start = route.pts.first().map(|q| [q.x, q.y, q.h]);
        let mut sortie = Sortie::new(rt, Some(route), setup);
        sortie.set_refuges(sites, articles);
        sortie.mult_index = 0;
        let done = match start {
            Some(pos) => {
                sortie.start(true, pos);
                false
            }
            None => true,
        };
        Self { sortie, done }
    }

    /// Plays at most `max_steps` 1 s steps; `true` once finished.
    pub fn run(&mut self, max_steps: u32) -> bool {
        for _ in 0..max_steps {
            if self.done {
                break;
            }
            let out = self.sortie.step(Motion::Route);
            if out.arrived || out.stopped || self.sortie.phase != Phase::Running {
                self.done = true;
                self.sortie.end();
            }
        }
        self.done
    }

    pub fn run_all(&mut self) {
        while !self.run(10_000) {}
    }
}

/// The trkpts of a run: the start point, then one per simulated second
/// (count = total seconds + 1).
pub fn points(s: &Sortie, to_lonlat: &dyn Fn(f64, f64) -> (f64, f64)) -> Vec<GhostPoint> {
    s.origin
        .iter()
        .chain(s.samples.iter())
        .map(|q| {
            let (lon, lat) = to_lonlat(q.x, q.y);
            GhostPoint {
                lat,
                lon,
                ele: q.h,
                hr: q.hr,
            }
        })
        .collect()
}

/// Colour of a vigilance line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Nothing happened (green).
    Ok,
    /// The model acted (amber): a layer changed.
    Acted,
    /// An alert (accent).
    Alert,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Acted => "acted",
            Status::Alert => "alert",
        }
    }
}

/// What the mini-summary shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub steps: u32,
    pub totals: Totals,
    pub classes: [SlopeClass; 3],
    pub target_zone: u8,
    /// Listed alerts (one per pause of the autoplay ×1), labels.
    pub alerts: Vec<(AlertKind, String)>,
    /// The four vigilance lines: `(status, text)`.
    pub vigilance: [(Status, String); 4],
    pub partial: Option<String>,
    /// Unresolved alerts for the GPX description.
    pub unresolved: Vec<String>,
    /// Sac summary: « 4 gels · 1,0 L · 2 couches ».
    pub sac: String,
    /// US-35: the « Météo » vigilance line (« Météo : pluie 13 h – 15 h ·
    /// gel dès 17 h · au-delà de la prévision : non »), with an hourly
    /// series.
    pub meteo: Option<(Status, String)>,
    /// US-38: the portions taken, by product name, in the order of the
    /// first intake (« Maurten Gel 100 × 3 »). Shown in the summary,
    /// never written to the GPX.
    pub apports: Vec<(String, u32)>,
}

/// « Apports : Maurten Gel 100 × 3 · Clif Bar × 1 » (empty: nothing eaten).
pub fn apports_line(apports: &[(String, u32)]) -> String {
    if apports.is_empty() {
        return String::new();
    }
    let items: Vec<String> = apports
        .iter()
        .map(|(n, k)| format!("{n} ×\u{a0}{k}"))
        .collect();
    format!("Apports\u{a0}: {}", items.join(" · "))
}

fn short_alert(k: AlertKind) -> &'static str {
    match k {
        AlertKind::SouffleTwice => "Souffle vidé deux fois, zone gardée",
        AlertKind::NoPlan => "aucun plan d’apport",
        AlertKind::SacEmpty => "Sac vide",
        AlertKind::LowReserves => "réserves basses",
        AlertKind::FlasksEmpty => "flasques vides",
        AlertKind::Dehydrated => "déshydratation au-delà de −2 %",
        AlertKind::NonPotable { .. } => "source sans tag de potabilité, non utilisée",
        AlertKind::ColdNoLayer => "froid sans couche disponible",
        AlertKind::SlopeOutOfModel { .. } => "terrain hors modèle",
        AlertKind::OffDem => "portion hors MNT",
        AlertKind::Sunset => "arrivée après la lumière du jour",
        AlertKind::GearMissing { .. } => "matériel requis absent du Sac",
        AlertKind::GroundFreezes { .. } => "sol gelé sans crampons, progression précaire",
        AlertKind::Storm { .. } => "orage annoncé, continué",
        AlertKind::RefugeUnverified { .. } => "refuge à ouverture non vérifiée, non utilisé",
        AlertKind::RefugeClosed { .. } => "refuge fermé, achats prévus non faits",
        _ => "alerte",
    }
}

/// US-35: how the GPX names the weather of a run: with an hourly series,
/// its issue time or its scenario and source day, and the horizon passed;
/// else the US-32 labels.
pub fn ghost_weather(s: &Sortie) -> super::gpx_out::GhostWeather {
    use super::gpx_out::GhostWeather;
    use crate::sortie::sim::SimWeather;
    use crate::weather::series::SeriesOrigin;
    let beyond = s.meteo.agg.beyond_from_s;
    match &s.setup.weather {
        SimWeather::None => GhostWeather::Aucune,
        SimWeather::Fixed {
            source: crate::weather::Source::Scenario(id),
            ..
        } => GhostWeather::Scenario(id.scenario().label.to_string()),
        SimWeather::Series(ws) => match ws.origin {
            SeriesOrigin::Live { issued_ms } => GhostWeather::DuJourEvolutive {
                issued_unix_s: (issued_ms / 1_000.0).floor() as i64,
                beyond_from_s: beyond,
            },
            SeriesOrigin::Scenario { id, .. } => GhostWeather::ScenarioEvolutive {
                key: id.key().to_string(),
                label: id.scenario().label.to_string(),
                day_fr: id.day_fr().to_string(),
                beyond_from_s: beyond,
            },
        },
        _ => GhostWeather::DuJour,
    }
}

/// US-34: the gear of a ghost for its GPX (« Matériel : … », `<p3d:materiel>`,
/// « Bloqué : … à N km »). `None` without the gear model.
pub fn ghost_gear(s: &Sortie) -> Option<super::gpx_out::GhostGear> {
    let g = s.rt.gear.as_ref()?;
    let items = g.sac.carried_items();
    Some(super::gpx_out::GhostGear {
        names: items.iter().map(|i| i.name().to_string()).collect(),
        keys: g.sac.ext_list(),
        mass_g: g.sac.mass_g(),
        blocked: s.gear_stop.map(|b| (b.cause(), b.d_m)),
    })
}

/// US-34: what the Sac lacks for the ghost to pass (« Ajouter au Sac :
/// crampons, piolet »): every item missing at its refusals.
pub fn gear_to_add(s: &Sortie) -> Vec<crate::physio::materiel::Item> {
    let Some(g) = s.rt.gear.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for b in &s.blocks {
        for i in g.absent(b.missing) {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    // Crampons and piolet are asked together beyond the piolet threshold.
    out.sort_by_key(|i| {
        crate::physio::materiel::Item::ALL
            .iter()
            .position(|x| x == i)
    });
    out
}

/// The summary of a finished ghost.
pub fn summary(run: &GhostRun) -> Summary {
    let s = &run.sortie;
    let p = s.rt.engine.params;
    let t = totals(&s.samples, s.rt.session.ascent_m, s.rt.session.descent_m);
    let classes = slope_classes(p, &s.samples);
    // Alerts: one line each, the 45 min reminders grouped (« Aucun plan
    // d'apport · 0 g ingéré · 3 rappels »), counted one per pause.
    let mut alerts = Vec::new();
    let reminders = s
        .alerts
        .iter()
        .filter(|a| a.kind == AlertKind::NoPlan)
        .count();
    let mut grouped = false;
    for a in &s.alerts {
        let label = if a.kind == AlertKind::NoPlan {
            if grouped {
                continue;
            }
            grouped = true;
            format!(
                "Aucun plan d’apport · {}\u{202f}g ingéré · {} rappel{}",
                s.rt.fuel.eaten_g.round(),
                reminders,
                if reminders > 1 { "s" } else { "" }
            )
        } else {
            alert_label(a.kind, a.t_s, s)
        };
        alerts.push((a.kind, label));
    }
    let first = |k: fn(&Alert) -> bool| s.alerts.iter().find(|a| k(a)).map(|a| a.t_s);
    // Vigilance.
    let g_min = s
        .samples
        .iter()
        .map(|q| q.glycogen_frac)
        .fold(1.0, f64::min);
    let low = first(|a| a.kind == AlertKind::LowReserves);
    let reserves = match low {
        Some(at) => (
            Status::Alert,
            format!(
                "Réserves basses dès {} · {:.0}\u{202f}% au plus bas",
                hm(at),
                g_min * 100.0
            ),
        ),
        None => (
            Status::Ok,
            format!(
                "Réserves : seuil de 25\u{202f}% non atteint · {:.0}\u{202f}% au plus bas",
                g_min * 100.0
            ),
        ),
    };
    let max_def = s.rt.hydration.as_ref().map_or(0.0, |h| h.max_deficit);
    let flasks = first(|a| a.kind == AlertKind::FlasksEmpty);
    let dehyd = first(|a| a.kind == AlertKind::Dehydrated);
    let mut water_text = match dehyd {
        Some(at) => format!("Déshydratation au-delà de −2\u{202f}% dès {}", hm(at)),
        None => format!(
            "Bilan hydrique : −{}\u{202f}% au plus bas (seuil −2\u{202f}%)",
            crate::sortie::text::comma(max_def * 100.0, 1)
        ),
    };
    if let Some(at) = flasks {
        water_text.push_str(&format!(" · flasques vides à {}", hm(at)));
    }
    // US-36: the refills at a refuge.
    let refuge_refills: Vec<(u32, String)> = s
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::RefugeWater { refuge, .. } => Some((e.t_s, refuge.clone())),
            _ => None,
        })
        .collect();
    water_text.push_str(&crate::ravitaillement::ui::ghost_water_suffix(
        &refuge_refills,
    ));
    let water = (
        if dehyd.is_some() || flasks.is_some() {
            Status::Alert
        } else {
            Status::Ok
        },
        water_text,
    );
    let (froid_s, above_s) =
        s.rt.thermal
            .as_ref()
            .map_or((0.0, 0.0), |t| (t.froid_s, t.band_s[2]));
    let (added, removed) = s.events.iter().fold((0, 0), |(a, r), e| match e.kind {
        EventKind::Layer { worn: true, .. } => (a + 1, r),
        EventKind::Layer { worn: false, .. } => (a, r + 1),
        _ => (a, r),
    });
    let cold_alert = s.alerts.iter().any(|a| a.kind == AlertKind::ColdNoLayer);
    let thermal = (
        if cold_alert {
            Status::Alert
        } else if added + removed > 0 {
            Status::Acted
        } else {
            Status::Ok
        },
        format!(
            "Froid « Vous avez froid » {} · au-dessus de la plage {} · couches : {} ajoutée{}, {} retirée{}",
            duration(froid_s),
            duration(above_s),
            added,
            if added > 1 { "s" } else { "" },
            removed,
            if removed > 1 { "s" } else { "" },
        ),
    );
    let end_unix = s.scene_unix_s() as i64;
    let arrival = {
        let c = super::tz::paris_civil(end_unix);
        format!("{}:{:02}", c.h, c.mi)
    };
    let sun = match s.setup.sunset_unix_s {
        Some(set) => {
            let c = super::tz::paris_civil(set as i64);
            let late = s.alerts.iter().any(|a| a.kind == AlertKind::Sunset);
            (
                if late { Status::Alert } else { Status::Ok },
                format!(
                    "Coucher du soleil {}:{:02} · arrivée prévue {}",
                    c.h, c.mi, arrival
                ),
            )
        }
        None => (Status::Ok, format!("Arrivée prévue {arrival}")),
    };
    // The route ends early (gap or off the DEM) once its end is reached;
    // else the 24 h cap stopped it.
    let partial = s.partial.then(|| match (s.arrived, s.partial_reason()) {
        // US-34: stopped at the last practicable point.
        _ if s.gear_stop.is_some() => {
            let b = s.gear_stop.expect("gear stop");
            format!("Bloqué · {} · s’arrête à {}", b.cause(), km(b.d_m))
        }
        (true, Some(Partial::Gap { gap_m, .. })) => format!(
            "Partiel · s’arrête à {} (écart de {} entre segments)",
            km(t.distance_m),
            km(gap_m)
        ),
        (true, Some(Partial::OffDem { .. })) => {
            format!("Partiel · s’arrête à {} (hors MNT)", km(t.distance_m))
        }
        _ => format!(
            "Partiel · s’arrête après 24\u{202f}h simulées ({})",
            km(t.distance_m)
        ),
    });
    let mut unresolved: Vec<String> = Vec::new();
    for (k, _) in &alerts {
        let text = short_alert(*k).to_string();
        if !unresolved.contains(&text) {
            unresolved.push(text);
        }
    }
    let portions: u32 = s.rt.fuel.stock.iter().map(|i| i.packed).sum();
    let water_l =
        s.rt.hydration
            .as_ref()
            .map_or(0.0, |h| h.stock.iter().map(|c| c.capacity_l()).sum::<f64>());
    let layers = s.rt.thermal.as_ref().map_or(0, |t| t.layers.len());
    let sac = format!(
        "{} portion{} · {}\u{202f}L · {} couche{}",
        portions,
        if portions > 1 { "s" } else { "" },
        crate::sortie::text::comma(water_l, 1),
        layers,
        if layers > 1 { "s" } else { "" }
    );
    // US-35: the weather line.
    let meteo = s.setup.weather.series().map(|_| {
        let events: Vec<(u32, crate::sortie::meteo::MeteoEvent)> = s
            .events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::Meteo(m) => Some((e.t_s, m)),
                _ => None,
            })
            .collect();
        let (alert, text) = crate::sortie::meteo::ghost_line(
            s.setup.start_unix_s,
            &events,
            s.meteo.agg.storm_alerts,
        );
        (if alert { Status::Alert } else { Status::Ok }, text)
    });
    // US-38: the names of the copies eaten (the Sac's names, catalogue
    // products included).
    let mut apports: Vec<(String, u32)> = Vec::new();
    for e in &s.events {
        if let EventKind::Eat { name, .. } = &e.kind {
            match apports.iter_mut().find(|(n, _)| n == name) {
                Some((_, k)) => *k += 1,
                None => apports.push((name.clone(), 1)),
            }
        }
    }
    Summary {
        steps: s.clock_s,
        totals: t,
        classes,
        target_zone: s.setup.zone,
        alerts,
        vigilance: [reserves, water, thermal, sun],
        partial,
        unresolved,
        sac,
        meteo,
        apports,
    }
}
