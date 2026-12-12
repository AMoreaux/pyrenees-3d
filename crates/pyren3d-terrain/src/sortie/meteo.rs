//! US-35 « Météo évolutive » inside the run: the state the shared 1 s step
//! carries (soil humidity H and fresh snow at the runner, the conditions of
//! the last second, the storm watch), the aggregates and events of the
//! bilan block « Météo rencontrée », the ghost's « Météo » vigilance line
//! and the French texts (source with its issue time or source day, beyond
//! the horizon).
//!
//! The series is frozen in [`super::sim::SimWeather::Series`] at the start
//! (or at the ghost popover's opening, decision 35.1 A): the step reads it,
//! never the network.

use serde::{Deserialize, Serialize};

use crate::fantome::tz::{date_fr, paris_civil};
use crate::physio::materiel::Wx;
use crate::weather::atmo::temperature_at;
use crate::weather::cache::Source;
use crate::weather::openmeteo::CellValues;
use crate::weather::series::{GroundState, SeriesOrigin, WeatherSeries, WxSample};
use crate::weather::{Conditions, MeteoParams};

/// What the US-34 matrix reads at an altitude: the cell values (US-30's
/// instant rule) or, with a series, the interpolated values and the
/// runner's ground state (wet: H ≥ 0,5; fresh snow: the 6 h rule).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WxAt {
    Cell(CellValues),
    Evolving {
        values: CellValues,
        wet: bool,
        fresh: bool,
    },
}

impl WxAt {
    pub fn wx(&self, z: f64) -> Wx {
        match self {
            WxAt::Cell(v) => crate::physio::materiel::wx_at(v, z),
            WxAt::Evolving { values, wet, fresh } => Wx {
                t_c: temperature_at(MeteoParams::v1(), values.t_c, values.elevation_m, z),
                wet_ground: *wet || *fresh,
                fresh_snow: *fresh,
            },
        }
    }

    pub fn values(&self) -> &CellValues {
        match self {
            WxAt::Cell(v) | WxAt::Evolving { values: v, .. } => v,
        }
    }
}

/// The source of a frozen series as US-30 names it (the pill, the
/// Habillage block).
pub fn source_of(origin: SeriesOrigin) -> Source {
    match origin {
        SeriesOrigin::Live { issued_ms } => Source::Live {
            fetched_at_ms: issued_ms,
            age_s: 0.0,
        },
        SeriesOrigin::Scenario { id, .. } => Source::Scenario(id),
    }
}

/// A weather event of the run (chart marks, key events, ghost line).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeteoEvent {
    /// A precipitation starts at the runner (« début de pluie »).
    RainStart,
    SnowStart,
    /// It stops.
    PrecipEnd,
    /// The frozen state appears under the feet (« gel », US-34 class).
    Frozen,
    /// The last hour of the series is passed (`horizon_s`: its Unix s).
    Beyond {
        horizon_s: i64,
    },
}

impl MeteoEvent {
    pub fn key(self) -> &'static str {
        match self {
            MeteoEvent::RainStart => "debut-pluie",
            MeteoEvent::SnowStart => "debut-neige",
            MeteoEvent::PrecipEnd => "fin-precipitations",
            MeteoEvent::Frozen => "gel-meteo",
            MeteoEvent::Beyond { .. } => "au-dela-prevision",
        }
    }

    pub fn label(self) -> String {
        match self {
            MeteoEvent::RainStart => "Début de pluie".into(),
            MeteoEvent::SnowStart => "Début de neige".into(),
            MeteoEvent::PrecipEnd => "Fin des précipitations".into(),
            MeteoEvent::Frozen => "Gel : sol gelé sous les pieds".into(),
            MeteoEvent::Beyond { horizon_s } => beyond_text(horizon_s),
        }
    }
}

/// « 21 h », « 9 h 30 » (Europe/Paris).
pub fn hour_fr(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    if c.mi == 0 {
        format!("{}\u{202f}h", c.h)
    } else {
        format!("{}\u{202f}h\u{202f}{:02}", c.h, c.mi)
    }
}

/// The single pill: « Au-delà de la prévision · conditions de 21 h
/// maintenues ».
pub fn beyond_text(horizon_s: i64) -> String {
    format!(
        "Au-delà de la prévision · conditions de {} maintenues",
        hour_fr(horizon_s)
    )
}

/// The figures of « Météo rencontrée ».
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeteoAgg {
    pub seconds: u32,
    pub t_min_c: f64,
    pub t_max_c: f64,
    /// Lowest « ressenti » (wind chill in its domain).
    pub chill_min_c: Option<f64>,
    pub wind_max_kmh: f64,
    pub gust_max_kmh: f64,
    /// Water fallen as rain and as snow at the runner (phase 0 / 2 °C), mm.
    pub rain_mm: f64,
    pub snow_mm: f64,
    pub precip_s: u32,
    /// H ≥ 0,5; frozen state (T ≤ 0 °C with snow or wet ground).
    pub wet_s: u32,
    pub frozen_s: u32,
    pub storm_alerts: u32,
    /// Unix s of the last hour of the series, when the run went past it.
    pub beyond_from_s: Option<i64>,
}

/// The run's weather state (the step's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunMeteo {
    pub ground: GroundState,
    /// The last second, at the runner.
    pub sample: Option<WxSample>,
    pub conditions: Option<Conditions>,
    pub wx: Option<WxAt>,
    /// Frozen state under the feet during the last step.
    pub frozen: bool,
    pub agg: MeteoAgg,
    was_precip: bool,
    was_frozen: bool,
    /// Last storm hour seen (row Unix s), for one alert per episode.
    storm_row: Option<i64>,
    /// The storm alert of the last step (minutes before it), by hand.
    pub storm_in_min: Option<u32>,
}

impl RunMeteo {
    /// At the start: the ground from the series' past hours (12 h at most).
    pub fn start(ws: &WeatherSeries, start_unix_s: f64, pos: [f64; 3]) -> Self {
        Self {
            ground: GroundState::spin_up(
                MeteoParams::v1(),
                ws,
                start_unix_s,
                Some((pos[0], pos[1])),
                pos[2],
            ),
            ..Self::default()
        }
    }

    /// Records one second (after the conditions are known): aggregates and
    /// the events to stamp.
    pub fn record(
        &mut self,
        c: &Conditions,
        s: &WxSample,
        frozen: bool,
        dt: f64,
    ) -> Vec<MeteoEvent> {
        let ev = &MeteoParams::v1().evolution;
        let a = &mut self.agg;
        if a.seconds == 0 {
            a.t_min_c = c.t_c;
            a.t_max_c = c.t_c;
        }
        a.seconds += 1;
        a.t_min_c = a.t_min_c.min(c.t_c);
        a.t_max_c = a.t_max_c.max(c.t_c);
        if let Some(w) = c.wind_chill_c {
            a.chill_min_c = Some(a.chill_min_c.map_or(w, |m| m.min(w)));
        }
        a.wind_max_kmh = a.wind_max_kmh.max(c.wind_kmh());
        a.gust_max_kmh = a.gust_max_kmh.max(c.gust_mps * 3.6);
        let water = s.precip_mm_h * dt / 3_600.0;
        a.snow_mm += water * c.snow_share;
        a.rain_mm += water * (1.0 - c.snow_share);
        let precip = s.precip_mm_h >= ev.precipitation_min_mm_h;
        if precip {
            a.precip_s += 1;
        }
        if self.ground.wet(ev) {
            a.wet_s += 1;
        }
        if frozen {
            a.frozen_s += 1;
        }
        let mut out = Vec::new();
        if precip && !self.was_precip {
            out.push(if c.snow_share >= 0.5 {
                MeteoEvent::SnowStart
            } else {
                MeteoEvent::RainStart
            });
        } else if !precip && self.was_precip {
            out.push(MeteoEvent::PrecipEnd);
        }
        if frozen && !self.was_frozen {
            out.push(MeteoEvent::Frozen);
        }
        if s.beyond && a.beyond_from_s.is_none() {
            a.beyond_from_s = Some(s.horizon_s as i64);
            out.push(MeteoEvent::Beyond {
                horizon_s: s.horizon_s as i64,
            });
        }
        self.was_precip = precip;
        self.was_frozen = frozen;
        self.frozen = frozen;
        out
    }

    /// The storm watch: `Some(minutes)` the first second a new storm hour
    /// (live codes 95, 96, 99) comes within 30 simulated minutes; one
    /// alert per contiguous episode.
    pub fn storm(&mut self, ws: &WeatherSeries, t: f64, xy: Option<(f64, f64)>) -> Option<u32> {
        let ev = &MeteoParams::v1().evolution;
        let lead = f64::from(ev.orage.preavis_min) * 60.0;
        let (start, row) = ws.storm_ahead(ev, t, lead, xy)?;
        let new = self.storm_row.is_none_or(|r| row != r && row != r + 3_600);
        self.storm_row = Some(row);
        new.then(|| {
            self.agg.storm_alerts += 1;
            ((start - t) / 60.0).round().max(0.0) as u32
        })
    }
}

/// « Météo : … » source sentence pieces.
pub fn issue_text(issued_ms: f64) -> String {
    let s = (issued_ms / 1_000.0).floor() as i64;
    let hour = s - s.rem_euclid(3_600);
    format!("émise le {} à {}", date_fr(hour), hour_fr(hour))
}

/// The bilan's source line: « Du jour · prévision Open-Meteo émise le
/// 11 déc. 2026 à 8 h » or « Scénario Pluie puis regel (journée du 23 oct.
/// 2025) ».
pub fn source_text(origin: SeriesOrigin) -> String {
    match origin {
        SeriesOrigin::Live { issued_ms } => {
            format!("Du jour · prévision Open-Meteo {}", issue_text(issued_ms))
        }
        SeriesOrigin::Scenario { id, .. } => format!(
            "Scénario {} (journée du {})",
            id.scenario().label,
            id.day_fr()
        ),
    }
}

/// The stored block « Météo rencontrée » of the bilan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeteoBilan {
    pub source: String,
    pub agg: MeteoAgg,
}

/// « −1,9 °C » with a decimal comma.
fn temp1(t: f64) -> String {
    let r = (t * 10.0).round() / 10.0;
    let txt = crate::sortie::text::comma(r.abs(), 1);
    if r < 0.0 {
        format!("−{txt}\u{202f}°C")
    } else {
        format!("{txt}\u{202f}°C")
    }
}

/// The bilan's rows `(label, value)`.
pub fn bilan_rows(b: &MeteoBilan) -> Vec<(String, String)> {
    use crate::sortie::text::{comma, duration};
    let a = &b.agg;
    let mut rows = vec![("Source".to_string(), b.source.clone())];
    let mut t = format!("min {} · max {}", temp1(a.t_min_c), temp1(a.t_max_c));
    if let Some(w) = a.chill_min_c {
        t.push_str(&format!(" · ressenti min {}", temp1(w)));
    }
    rows.push(("Température au point du coureur".into(), t));
    rows.push((
        "Vent".into(),
        format!(
            "jusqu’à {:.0}\u{202f}km/h · rafale max {:.0}\u{202f}km/h",
            a.wind_max_kmh, a.gust_max_kmh
        ),
    ));
    rows.push((
        "Précipitations".into(),
        format!(
            "pluie {}\u{202f}mm · neige {}\u{202f}mm d’eau · {} sous précipitations",
            comma(a.rain_mm, 1),
            comma(a.snow_mm, 1),
            duration(f64::from(a.precip_s))
        ),
    ));
    rows.push((
        "Sol".into(),
        format!(
            "mouillé {} · gelé {}",
            duration(f64::from(a.wet_s)),
            duration(f64::from(a.frozen_s))
        ),
    ));
    rows.push((
        "Alertes d’orage".into(),
        if a.storm_alerts == 0 {
            "aucune".into()
        } else {
            a.storm_alerts.to_string()
        },
    ));
    if let Some(h) = a.beyond_from_s {
        rows.push((
            "Horizon".into(),
            format!("au-delà de la prévision depuis {}", hm_clock(h)),
        ));
    }
    rows
}

/// « 21:00 » (Europe/Paris).
pub fn hm_clock(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    format!("{:02}:{:02}", c.h, c.mi)
}

/// The block's markup (the credit is the bilan's).
pub fn bilan_markup(b: &MeteoBilan) -> String {
    let rows: String = bilan_rows(b)
        .iter()
        .map(|(k, v)| {
            format!(
                "<dt>{}</dt><dd>{}</dd>",
                crate::sortie::ui::esc(k),
                crate::sortie::ui::esc(v)
            )
        })
        .collect();
    format!(
        r#"<section class="so-sec so-meteo"><h3>Météo rencontrée</h3><dl>{rows}</dl></section>"#
    )
}

/// The ghost's « Météo » vigilance line: « pluie 13 h – 15 h · gel dès 17 h
/// · au-delà de la prévision : non ». `(alert, text)`.
pub fn ghost_line(start_unix_s: f64, events: &[(u32, MeteoEvent)], storms: u32) -> (bool, String) {
    let at = |t: u32| (start_unix_s + f64::from(t)) as i64;
    let clock = |t: u32| {
        let c = paris_civil(at(t));
        format!("{}\u{202f}h", c.h)
    };
    let mut parts: Vec<String> = Vec::new();
    let mut open: Option<(u32, &str)> = None;
    let mut end_t = 0;
    for &(t, e) in events {
        end_t = t;
        match e {
            MeteoEvent::RainStart | MeteoEvent::SnowStart if open.is_none() => {
                open = Some((
                    t,
                    if e == MeteoEvent::RainStart {
                        "pluie"
                    } else {
                        "neige"
                    },
                ));
            }
            MeteoEvent::PrecipEnd => {
                if let Some((from, what)) = open.take() {
                    parts.push(format!("{what} {} – {}", clock(from), clock(t)));
                }
            }
            _ => {}
        }
    }
    if let Some((from, what)) = open {
        parts.push(format!("{what} dès {}", clock(from)));
    }
    let _ = end_t;
    if parts.is_empty() {
        parts.push("sans précipitations".into());
    }
    let gel = events.iter().find(|(_, e)| *e == MeteoEvent::Frozen);
    if let Some((t, _)) = gel {
        parts.push(format!("gel dès {}", clock(*t)));
    }
    if storms > 0 {
        parts.push(format!(
            "orage annoncé ({} alerte{})",
            storms,
            if storms > 1 { "s" } else { "" }
        ));
    }
    let beyond = events.iter().find_map(|(_, e)| match e {
        MeteoEvent::Beyond { horizon_s } => Some(*horizon_s),
        _ => None,
    });
    parts.push(match beyond {
        Some(h) => format!("au-delà de la prévision : dès {}", hour_fr(h)),
        None => "au-delà de la prévision : non".into(),
    });
    (
        gel.is_some() || storms > 0 || beyond.is_some(),
        format!("Météo : {}", parts.join(" · ")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fantome::tz::paris_to_utc;
    use crate::weather::ScenarioId;

    #[test]
    fn texts_of_the_source_and_the_horizon() {
        let issued = paris_to_utc(2026, 12, 11, 8, 17) as f64 * 1_000.0;
        assert_eq!(
            source_text(SeriesOrigin::Live { issued_ms: issued }),
            "Du jour · prévision Open-Meteo émise le 11 déc. 2026 à 8\u{202f}h"
        );
        assert_eq!(
            source_text(SeriesOrigin::Scenario {
                id: ScenarioId::PluieRegel,
                version: 2
            }),
            "Scénario Pluie puis regel (journée du 23 oct. 2025)"
        );
        let h21 = paris_to_utc(2026, 12, 11, 21, 0);
        assert_eq!(
            beyond_text(h21),
            "Au-delà de la prévision · conditions de 21\u{202f}h maintenues"
        );
        assert_eq!(hm_clock(h21), "21:00");
    }

    #[test]
    fn ghost_line_like_the_page() {
        let start = paris_to_utc(2026, 12, 11, 10, 0) as f64;
        let ev = [
            (3 * 3_600, MeteoEvent::RainStart),
            (5 * 3_600, MeteoEvent::PrecipEnd),
            (7 * 3_600, MeteoEvent::Frozen),
        ];
        let (alert, text) = ghost_line(start, &ev, 0);
        assert_eq!(
            text,
            "Météo : pluie 13\u{202f}h – 15\u{202f}h · gel dès 17\u{202f}h · au-delà de la prévision : non"
        );
        assert!(alert);
        let (alert, text) = ghost_line(start, &[], 0);
        assert!(!alert);
        assert_eq!(
            text,
            "Météo : sans précipitations · au-delà de la prévision : non"
        );
        let h21 = paris_to_utc(2026, 12, 11, 21, 0);
        let (_, text) = ghost_line(
            start,
            &[(11 * 3_600, MeteoEvent::Beyond { horizon_s: h21 })],
            0,
        );
        assert!(
            text.ends_with("au-delà de la prévision : dès 21\u{202f}h"),
            "{text}"
        );
    }

    #[test]
    fn bilan_rows_have_every_figure() {
        let b = MeteoBilan {
            source: "Scénario Pluie puis regel (journée du 23 oct. 2025)".into(),
            agg: MeteoAgg {
                seconds: 3_600,
                t_min_c: -1.9,
                t_max_c: 5.4,
                chill_min_c: Some(-6.2),
                wind_max_kmh: 14.1,
                gust_max_kmh: 62.6,
                rain_mm: 8.4,
                snow_mm: 0.3,
                precip_s: 7_200,
                wet_s: 9_000,
                frozen_s: 1_800,
                storm_alerts: 0,
                beyond_from_s: Some(paris_to_utc(2026, 12, 12, 23, 0)),
            },
        };
        let html = bilan_markup(&b);
        for want in [
            "Météo rencontrée",
            "Scénario Pluie puis regel (journée du 23 oct. 2025)",
            "min −1,9\u{202f}°C · max 5,4\u{202f}°C · ressenti min −6,2\u{202f}°C",
            "rafale max 63\u{202f}km/h",
            "pluie 8,4\u{202f}mm",
            "neige 0,3\u{202f}mm",
            "sous précipitations",
            "mouillé",
            "gelé",
            "Alertes d’orage",
            "au-delà de la prévision depuis 23:00",
        ] {
            assert!(html.contains(want), "{want}: {html}");
        }
    }
}
