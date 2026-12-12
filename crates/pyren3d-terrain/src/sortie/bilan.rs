//! The end-of-run bilan (« Grandeur / Définition » of the page): totals
//! from the 1 s recording, the slope classes of the ghost, and the single
//! `localStorage` slot (6.6): aggregates, events and series of at most 500
//! points, written when the run is kept (at least 1 min moving or 100 m).

use serde::{Deserialize, Serialize};

use super::route::Partial;
use super::sim::{AlertKind, EventKind, Phase, Sample, Sortie};
use super::text::{alert_label, event_label};
use crate::physio::params::Params;

/// The figures of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Totals {
    /// Simulated seconds, stops included, game pauses excluded.
    pub total_s: u32,
    /// Seconds at ≥ 0,2 m/s.
    pub moving_s: u32,
    pub distance_m: f64,
    pub ascent_m: f64,
    pub descent_m: f64,
    /// Mean HR over the moving seconds (drift included).
    pub hr_avg: Option<f64>,
    pub hr_max: Option<f64>,
    /// Total time per zone: `[sous Z1, Z1 … Z5]`.
    pub zone_s: [u32; 6],
    /// Moving time per km.
    pub pace_s_per_km: Option<f64>,
}

impl Totals {
    pub fn speed_kmh(&self) -> Option<f64> {
        self.pace_s_per_km.map(|p| 3_600.0 / p)
    }
}

/// Totals of `samples` (D+ / D− from the session's US-11 rule).
pub fn totals(samples: &[Sample], ascent_m: f64, descent_m: f64) -> Totals {
    let mut t = Totals {
        total_s: samples.len() as u32,
        ascent_m,
        descent_m,
        ..Totals::default()
    };
    let mut hr_sum = 0.0;
    for s in samples {
        t.zone_s[usize::from(s.zone.min(5))] += 1;
        if s.moving {
            t.moving_s += 1;
            hr_sum += s.hr;
        }
        t.hr_max = Some(t.hr_max.map_or(s.hr, |m: f64| m.max(s.hr)));
    }
    t.distance_m = samples.last().map_or(0.0, |s| s.d);
    t.hr_avg = (t.moving_s > 0).then(|| hr_sum / f64::from(t.moving_s));
    t.pace_s_per_km = (t.distance_m >= 10.0 && t.moving_s > 0)
        .then(|| f64::from(t.moving_s) / t.distance_m * 1_000.0);
    t
}

/// One slope class of the ghost: moving time and distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SlopeClass {
    pub moving_s: u32,
    pub distance_m: f64,
}

impl SlopeClass {
    /// Moving time / distance (s per km); `None` without distance (« — »).
    pub fn pace_s_per_km(&self) -> Option<f64> {
        (self.distance_m > 0.0 && self.moving_s > 0)
            .then(|| f64::from(self.moving_s) / self.distance_m * 1_000.0)
    }
}

/// Montée (≥ +5 %), replat, descente (≤ −5 %) on the slope smoothed over
/// 25 m (`fantome.seuil_pente`); the sums are the totals by construction.
pub fn slope_classes(p: &Params, samples: &[Sample]) -> [SlopeClass; 3] {
    let th = p.fantome.seuil_pente;
    let mut out = [SlopeClass::default(); 3];
    let mut prev_d = 0.0;
    for s in samples {
        let k = if s.slope >= th {
            0
        } else if s.slope <= -th {
            2
        } else {
            1
        };
        out[k].distance_m += s.d - prev_d;
        prev_d = s.d;
        if s.moving {
            out[k].moving_s += 1;
        }
    }
    out
}

/// A timestamped key event of the bilan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyEvent {
    pub t_s: u32,
    pub key: String,
    pub label: String,
}

/// Nutrition (US-28).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Nutrition {
    pub glycogen_start_g: f64,
    pub glycogen_min_g: f64,
    pub glycogen_end_g: f64,
    pub eaten_g: f64,
    /// Mean intake over the run, g/h.
    pub rate_g_h: f64,
    /// `(article, portions, grams)` in the Sac's order.
    pub per_article: Vec<(String, u32, f64)>,
    /// Time under « réserves basses » (25 % of G₀), s.
    pub low_s: u32,
}

/// Hydration (US-29).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Water {
    pub drunk_l: f64,
    pub lost_l: f64,
    /// Fluid balance, share of the body mass (positive deficit).
    pub max_deficit: f64,
    pub end_deficit: f64,
    pub refills: u32,
    pub beyond_s: f64,
    /// Points within 15 m passed without a refill.
    pub unused_points: u32,
}

/// US-36: refills (sources and refuges, apart), resupplies at the
/// refuges, refuges closed or unverified on the way, refuges passed
/// without use. Totals equal the sum of the events.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RefugesBilan {
    /// Every refill in order: `(t s, refuge name, None for a source, stand s)`.
    pub refills: Vec<(u32, Option<String>, f64)>,
    /// `(t s, refuge, g of carbohydrates, stand s)`.
    pub supplies: Vec<(u32, String, f64, f64)>,
    /// « Refuge fermé » and « Ouverture non vérifiée » `(t s, refuge)`.
    pub closed: Vec<(u32, String)>,
    pub unverified: Vec<(u32, String)>,
    /// Usable refuges passed without a stop.
    pub unused: Vec<String>,
}

/// Thermal (US-31).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Thermal {
    /// Below / within / above the IREQ band, s.
    pub band_s: [f64; 3],
    pub froid_s: f64,
    pub changes: u32,
}

/// Against the Découvrir estimate (US-27).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VsEstimate {
    pub estimated_s: f64,
    pub moving_s: f64,
    /// (réalisé − estimé) / estimé, %.
    pub gap_pct: f64,
    /// Computable causes: `(label, value text)`.
    pub causes: Vec<(String, String)>,
}

/// The stored bilan (one `localStorage` slot).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredBilan {
    pub version: u32,
    /// « Terminée » or « Interrompue ».
    pub interrupted: bool,
    /// Followed route or track; `None`: « Sortie libre ».
    pub name: Option<String>,
    /// `itineraire`, `trace` or `libre`.
    pub source: String,
    pub start_unix_s: f64,
    pub real_played_s: f64,
    /// Simulated seconds by hand and per multiplier: `(label, s)`.
    pub modes: Vec<(String, u32)>,
    pub totals: Totals,
    pub target_zone: u8,
    pub nutrition: Nutrition,
    pub water: Option<Water>,
    pub thermal: Option<Thermal>,
    pub souffle_empties: u32,
    /// `[d m, t s, h m, hr, glycogen share]`, at most 500 points.
    pub series: Vec<[f64; 5]>,
    /// `(t s, key)` of the event marks on the chart.
    pub marks: Vec<(u32, String)>,
    pub events: Vec<KeyEvent>,
    pub estimate: Option<VsEstimate>,
    /// Weather label (« du jour », « scénario Beau froid »): the credit.
    pub weather: Option<String>,
    pub partial: bool,
    /// US-34: the « Matériel » grandeur (`None` without the gear model; a
    /// bilan stored before reads `None`).
    #[serde(default)]
    pub materiel: Option<crate::physio::materiel_ui::MaterielBilan>,
    /// US-35: « Météo rencontrée » (`None` without an hourly series; a
    /// bilan stored before reads `None`).
    #[serde(default)]
    pub meteo: Option<super::meteo::MeteoBilan>,
    /// US-36: refuges (`None` when the run knew no refuge and used none; a
    /// bilan stored before reads `None`).
    #[serde(default)]
    pub refuges: Option<RefugesBilan>,
    /// US-37: destinations, waypoints, cancellations and the gestures of
    /// the action panel (`None` without any; a bilan stored before reads
    /// `None`). Set by the viewer after [`build`].
    #[serde(default)]
    pub destination: Option<crate::destination::guide::DestBilan>,
}

pub const STORED_VERSION: u32 = 1;
/// The `localStorage` slot.
pub const STORAGE_KEY: &str = "pyren3d.sortie.bilan.v1";

/// Keep threshold (D32-11): at least 1 min moving or 100 m.
pub fn worth_keeping(p: &Params, t: &Totals) -> bool {
    f64::from(t.moving_s) >= p.sortie.conservation_mouvement_s
        || t.distance_m >= p.sortie.conservation_m
}

/// At most `max` points, evenly spread, first and last kept.
pub fn decimate<T: Copy>(items: &[T], max: usize) -> Vec<T> {
    let n = items.len();
    if n <= max || max < 2 {
        return items.iter().take(max.max(n.min(max))).copied().collect();
    }
    (0..max)
        .map(|k| items[(k * (n - 1) + (max - 1) / 2) / (max - 1)].min_index(k, n, max, items))
        .collect()
}

trait MinIndex<T> {
    fn min_index(self, k: usize, n: usize, max: usize, items: &[T]) -> T;
}

impl<T: Copy> MinIndex<T> for T {
    fn min_index(self, k: usize, n: usize, max: usize, items: &[T]) -> T {
        if k == 0 {
            items[0]
        } else if k == max - 1 {
            items[n - 1]
        } else {
            self
        }
    }
}

/// Everything the bilan needs from outside the run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BilanContext {
    pub name: Option<String>,
    pub source: &'static str,
    /// The Découvrir estimate of the route, s.
    pub estimated_s: Option<f64>,
    pub weather: Option<String>,
    pub interrupted: bool,
}

/// Mode labels: « Manuel », « ×10 »…
fn modes(p: &Params, s: &Sortie) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    if s.mode_s[0] > 0 {
        out.push(("Manuel".to_string(), s.mode_s[0]));
    }
    for (i, m) in p.sortie.multiplicateurs.iter().enumerate() {
        let v = s.mode_s.get(1 + i).copied().unwrap_or(0);
        if v > 0 {
            out.push((super::clock::multiplier_text(*m), v));
        }
    }
    out
}

/// The bilan of a run (call before the Realiste is reset); `None` before
/// the start.
pub fn build(s: &Sortie, ctx: &BilanContext) -> Option<StoredBilan> {
    if s.phase == Phase::Ready || s.samples.is_empty() {
        return None;
    }
    let p = s.rt.engine.params;
    let totals = totals(&s.samples, s.rt.session.ascent_m, s.rt.session.descent_m);
    let g0 = s.rt.engine.athlete.glycogen0_g;
    let low_from = p.glycogen.low_reserve_from;
    // Portions taken, by hand or by the policy, from the run's stock.
    let mut per_article: Vec<(String, u32, f64)> =
        s.rt.fuel
            .stock
            .iter()
            .map(|i| {
                let n = i.packed.saturating_sub(i.left);
                (i.nom.clone(), n, f64::from(n) * i.glucides_g)
            })
            .collect();
    per_article.retain(|a| a.1 > 0);
    let hours = f64::from(totals.total_s) / 3_600.0;
    let nutrition = Nutrition {
        glycogen_start_g: g0,
        glycogen_min_g: s
            .samples
            .iter()
            .map(|q| q.glycogen_frac)
            .fold(1.0, f64::min)
            * g0,
        glycogen_end_g: s.samples.last().map_or(1.0, |q| q.glycogen_frac) * g0,
        eaten_g: s.rt.fuel.eaten_g,
        rate_g_h: if hours > 0.0 {
            s.rt.fuel.eaten_g / hours
        } else {
            0.0
        },
        per_article,
        low_s: s
            .samples
            .iter()
            .filter(|q| q.glycogen_frac <= low_from)
            .count() as u32,
    };
    let water =
        s.rt.hydration
            .as_ref()
            .filter(|h| h.has_containers() || h.lost_l > 0.0)
            .map(|h| {
                let b = h.bilan();
                Water {
                    drunk_l: b.drunk_l,
                    lost_l: b.lost_l,
                    max_deficit: b.max_deficit,
                    end_deficit: b.end_deficit,
                    refills: b.refills,
                    beyond_s: b.beyond_s,
                    unused_points: s.unused_water().len() as u32,
                }
            });
    let thermal =
        s.rt.thermal
            .as_ref()
            .and_then(|t| t.bilan())
            .map(|b| Thermal {
                band_s: b.band_s,
                froid_s: b.froid_s,
                changes: b.changes,
            });
    let max = p.sortie.serie_max_points;
    let rows: Vec<[f64; 5]> = s
        .samples
        .iter()
        .enumerate()
        .map(|(k, q)| [q.d, (k + 1) as f64, q.h, q.hr, q.glycogen_frac])
        .collect();
    let series = decimate(&rows, max);
    let mut events = Vec::new();
    let mut marks = Vec::new();
    for e in &s.events {
        let label = match &e.kind {
            EventKind::Alert(a) => Some(alert_label(*a, e.t_s, s)),
            k => event_label(k),
        };
        let key = event_key(&e.kind);
        if let Some(label) = label {
            if marks.len() < max {
                marks.push((e.t_s, key.to_string()));
            }
            events.push(KeyEvent {
                t_s: e.t_s,
                key: key.to_string(),
                label,
            });
        }
    }
    events.truncate(max);
    let estimate = ctx.estimated_s.filter(|e| *e > 0.0).map(|est| {
        let moving = f64::from(totals.moving_s);
        let mut causes = Vec::new();
        let stops = totals.total_s.saturating_sub(totals.moving_s);
        if stops > 0 {
            causes.push(("Arrêts".to_string(), super::text::hms(stops)));
        }
        let drift = s.rt.engine.params.drift.per_100_min;
        if moving > p.drift.delay_s {
            causes.push((
                "Dérive cardiaque".to_string(),
                format!(
                    "+{} %",
                    super::text::comma((moving - p.drift.delay_s) / 6_000.0 * drift * 100.0, 1)
                ),
            ));
        }
        if nutrition.low_s > 0 {
            causes.push((
                "Réserves basses".to_string(),
                super::text::hms(nutrition.low_s),
            ));
        }
        if let Some(w) = water.filter(|w| w.beyond_s > 0.0) {
            causes.push((
                "Déshydratation au-delà de −2 %".to_string(),
                super::text::hms(w.beyond_s as u32),
            ));
        }
        VsEstimate {
            estimated_s: est,
            moving_s: moving,
            gap_pct: (moving - est) / est * 100.0,
            causes,
        }
    });
    Some(StoredBilan {
        version: STORED_VERSION,
        interrupted: ctx.interrupted,
        name: ctx.name.clone(),
        source: ctx.source.to_string(),
        start_unix_s: s.setup.start_unix_s,
        real_played_s: s.real_played_s,
        modes: modes(p, s),
        totals,
        target_zone: s.setup.zone,
        nutrition,
        water,
        thermal,
        souffle_empties: s
            .events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::SouffleEmptied))
            .count() as u32,
        series,
        marks,
        events,
        estimate,
        weather: ctx.weather.clone(),
        partial: s.partial
            || matches!(s.partial_reason(), Some(Partial::OffDem { .. })) && s.arrived,
        materiel: materiel(s),
        meteo: meteo(s),
        refuges: refuges(s),
        destination: None,
    })
}

impl StoredBilan {
    /// US-37: the destination part — the header « Vers A → B » when a
    /// destination was reached, its timestamped events among the key
    /// events (in time order).
    pub fn with_destination(mut self, d: Option<crate::destination::guide::DestBilan>) -> Self {
        if let Some(d) = &d {
            if let Some(h) = d.header() {
                self.name = Some(h);
                self.source = "destination".to_string();
            }
            for (t_s, key, label) in d.events() {
                self.events.push(KeyEvent {
                    t_s,
                    key: key.to_string(),
                    label,
                });
            }
            self.events.sort_by_key(|e| e.t_s);
            let max = self.series.len().max(Params::v1().sortie.serie_max_points);
            self.events.truncate(max);
        }
        self.destination = d;
        self
    }
}

/// US-36: the refuges of the bilan, from the events (see
/// [`RefugesBilan`]); `None` when the run had no refuge site nor event.
pub fn refuges(s: &Sortie) -> Option<RefugesBilan> {
    let mut b = RefugesBilan::default();
    let mut any = false;
    for e in &s.events {
        match &e.kind {
            EventKind::Refill { stand_s, .. } => b.refills.push((e.t_s, None, *stand_s)),
            EventKind::RefugeWater {
                refuge, stand_s, ..
            } => {
                any = true;
                b.refills.push((e.t_s, Some(refuge.clone()), *stand_s));
            }
            EventKind::RefugeSupply {
                refuge, g, stand_s, ..
            } => {
                any = true;
                b.supplies.push((e.t_s, refuge.clone(), *g, *stand_s));
            }
            EventKind::RefugeClosed { refuge, .. } => {
                any = true;
                b.closed.push((e.t_s, refuge.clone()));
            }
            EventKind::RefugeUnverified { refuge } => {
                any = true;
                b.unverified.push((e.t_s, refuge.clone()));
            }
            _ => {}
        }
    }
    b.unused = s.unused_refuges();
    let known =
        !s.refuges.sites.is_empty() || s.route.as_ref().is_some_and(|r| !r.refuges.is_empty());
    (any || known || !b.unused.is_empty()).then_some(b)
}

/// US-35: « Météo rencontrée » — source (issue time or scenario and source
/// day), extremes at the runner, totals, wet and frozen time, storm
/// alerts, horizon passed.
pub fn meteo(s: &Sortie) -> Option<super::meteo::MeteoBilan> {
    let ws = s.setup.weather.series()?;
    Some(super::meteo::MeteoBilan {
        source: super::meteo::source_text(ws.origin),
        agg: s.meteo.agg,
    })
}

/// US-34: the « Matériel » grandeur — carried gear and its mass, time in
/// crampons, gestures (time, duration), précarious time, refusals (time,
/// place, cause).
pub fn materiel(s: &Sortie) -> Option<crate::physio::materiel_ui::MaterielBilan> {
    use crate::physio::materiel_ui::{place_text, MaterielBilan};
    let g = s.rt.gear.as_ref()?;
    let gestures = s
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Gesture {
                gesture,
                duration_s,
                auto,
            } => Some((
                e.t_s,
                format!("{}{}", gesture.verb(), if *auto { " (auto)" } else { "" }),
                *duration_s,
            )),
            _ => None,
        })
        .collect();
    let blocks = s
        .blocks
        .iter()
        .map(|b| (b.t_s, place_text(b.d_m, b.h), b.cause()))
        .collect();
    Some(MaterielBilan {
        items: g
            .sac
            .carried_items()
            .iter()
            .map(|i| i.name().to_string())
            .collect(),
        mass_g: g.sac.mass_g(),
        crampons_s: g.crampons_s,
        gestures,
        precarious_s: g.precarious_s,
        blocks,
    })
}

/// Key of an event (chart marks, debug hook).
pub fn event_key(k: &EventKind) -> &'static str {
    match k {
        EventKind::Eat { .. } => "manger",
        EventKind::Drink { .. } => "boire",
        EventKind::Refill { .. } => "remplir",
        EventKind::Layer { .. } => "couche",
        EventKind::Alert(a) => a.key(),
        EventKind::Decision { .. } => "decision",
        EventKind::LowReserves => "reserves-basses",
        EventKind::Dehydrated => "deshydratation",
        EventKind::Cold => "froid",
        EventKind::SouffleEmptied => "souffle-vide",
        EventKind::Arrival => "arrivee",
        EventKind::Gesture { .. } => "geste",
        EventKind::Blocked(_) => "blocage",
        EventKind::Freeze => "gel",
        EventKind::Meteo(m) => m.key(),
        EventKind::RefugeWater { .. } => "refuge-eau",
        EventKind::RefugeSupply { .. } => "refuge-ravitaillement",
        EventKind::RefugeClosed { .. } => "refuge-ferme",
        EventKind::RefugeUnverified { .. } => "refuge-non-verifie",
        EventKind::Start { .. } => "depart",
        EventKind::Pause => "pause",
        EventKind::Resume => "reprise",
        EventKind::Autoplay { .. } => "autoplay",
        EventKind::TakeBack => "reprise-main",
        EventKind::Multiplier { .. } => "multiplicateur",
        EventKind::Fallback { .. } => "repli",
    }
}

impl StoredBilan {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// `None` for anything unreadable or of another version.
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text)
            .ok()
            .filter(|b| b.version == STORED_VERSION && b.series.len() <= 500)
    }
}

/// Whether an alert kind lists in the ghost's summary (all of them).
pub fn listed(_k: AlertKind) -> bool {
    true
}
