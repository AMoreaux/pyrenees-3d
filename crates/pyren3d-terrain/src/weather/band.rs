//! US-35 « bande horaire » of the Sac's Météo banner (D35-7): from the
//! chosen start to the estimated arrival plus 2 h, one column per hour
//! with the weather where the runner should be at that hour (US-27
//! estimate, spread along the route in proportion to the distance): sky
//! icon, temperature and « ressenti », wind and gusts, a precipitation bar
//! (rain or snow by the phase at that altitude), the stop planned there
//! (water point; refuges come with US-36), the crampons pictogram when the
//! frozen state is forecast (US-34 class with the soil humidity H played
//! along the plan; each column is the hour starting at its label), the
//! « au-delà de la prévision » marker, the line « Gel
//! prévu au-dessus de 2 900 m dès 9 h 30 », the draggable start cursor
//! (now → +24 h) and the attribution. Pure: the viewer passes the frozen
//! series, the plan and the time.

use super::atmo::wind_chill;
use super::params::MeteoParams;
use super::series::{snow_fraction, GroundState, WeatherSeries};
use super::ui::{CREDIT_TEXT, CREDIT_URL};
use super::wmo::{describe, Sky};
use crate::fantome::tz::paris_civil;
use crate::physio::materiel::{classify, Class, Ground, Wx};
use crate::physio::params::Params;

/// Without a followed route the band covers this much after the start
/// (then the 2 h margin), at the reference point.
pub const NO_ROUTE_WINDOW_S: f64 = 6.0 * 3_600.0;
/// After the estimated arrival.
pub const MARGIN_S: f64 = 2.0 * 3_600.0;
/// The start cursor: quarter hours over 24 h.
pub const CURSOR_STEP_S: f64 = 900.0;

/// What the band is computed from.
pub struct BandPlan<'a> {
    pub series: &'a WeatherSeries,
    /// Chosen start, Unix s.
    pub start_s: f64,
    /// US-27 estimate of the route, s (`None`: no followed route).
    pub duration_s: Option<f64>,
    /// The planned point `e` seconds after the start: local x, y, altitude
    /// and the ground (US-34 class, θ).
    pub at: &'a dyn Fn(f64) -> (f64, f64, f64, Ground),
    /// Stops on the way `(seconds after the start, label)`.
    pub stops: &'a [(f64, String)],
    /// Highest altitude of the plan, m (the freeze line).
    pub max_alt_m: f64,
}

/// One hour of the band.
#[derive(Clone, Debug, PartialEq)]
pub struct BandColumn {
    /// The full hour, Unix s (the column shows the hour that starts here).
    pub t_s: i64,
    pub alt_m: f64,
    pub t_c: f64,
    pub chill_c: Option<f64>,
    pub wind_kmh: f64,
    pub gust_kmh: f64,
    /// Water of the hour starting here, mm, and its phase there.
    pub precip_mm: f64,
    pub snow: bool,
    pub code: u16,
    /// Frozen state forecast there (crampons pictogram).
    pub frozen: bool,
    /// Past the last hour of the series.
    pub beyond: bool,
    /// Between the start and the estimated arrival.
    pub in_run: bool,
    pub stop: Option<String>,
}

/// The band.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub columns: Vec<BandColumn>,
    pub start_s: f64,
    pub arrival_s: f64,
    pub end_s: f64,
    /// « Gel prévu au-dessus de 2 900 m dès 9 h 30 »: (altitude, Unix s).
    pub freeze: Option<(f64, i64)>,
    /// Crampons expected from … to … (frozen state along the plan).
    pub crampons: Option<(i64, i64)>,
    /// Precipitation within the run: (from, to, snow).
    pub precip: Vec<(i64, i64, bool)>,
    /// The horizon of the series when the band goes past it.
    pub beyond_from_s: Option<i64>,
    pub on_route: bool,
}

/// « 7 h », « 9 h 30 » (Europe/Paris).
pub fn hour_label(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    if c.mi == 0 {
        format!("{}\u{202f}h", c.h)
    } else {
        format!("{}\u{202f}h\u{202f}{:02}", c.h, c.mi)
    }
}

/// « 07:00 ».
pub fn clock_label(unix_s: i64) -> String {
    let c = paris_civil(unix_s);
    format!("{:02}:{:02}", c.h, c.mi)
}

fn floor_hour(t: f64) -> i64 {
    let s = t.floor() as i64;
    s - s.rem_euclid(3_600)
}

/// The frozen state at a point (US-34 classification).
fn frozen_at(p: &Params, ground: Ground, t_c: f64, wet: bool, fresh: bool) -> bool {
    let wx = Wx {
        t_c,
        wet_ground: wet || fresh,
        fresh_snow: fresh,
    };
    classify(&p.materiel, ground, Some(wx)).0 == Class::Frozen
}

/// Builds the band (the plan's ground state played by minutes from the
/// series' past hours, the same rules as the run's step).
pub fn build(p: &Params, mp: &MeteoParams, plan: &BandPlan<'_>) -> Band {
    let ev = &mp.evolution;
    let ws = plan.series;
    let start = plan.start_s;
    let dur = plan.duration_s.unwrap_or(NO_ROUTE_WINDOW_S).max(0.0);
    let arrival = start + dur;
    let end = arrival + MARGIN_S;
    let pos = |t: f64| (plan.at)((t - start).clamp(0.0, dur));
    // The ground along the plan, minute by minute.
    let (x0, y0, z0, _) = pos(start);
    let mut g = GroundState::spin_up(mp, ws, start, Some((x0, y0)), z0);
    let mut minute_frozen: Vec<(i64, bool)> = Vec::new();
    let mut freeze: Option<(f64, i64)> = None;
    let mut states: Vec<(i64, f64, bool)> = Vec::new();
    let n = ((end - start) / 60.0).ceil().max(0.0) as i64;
    for k in 0..=n {
        let t = start + k as f64 * 60.0;
        let (x, y, z, ground) = pos(t);
        let s = ws.sample(ev, t, Some((x, y)));
        let tz = s.t_at(mp, z);
        if k > 0 {
            g.advance(ev, t - 60.0, 60.0, tz, s.precip_mm_h);
        }
        let (wet, fresh) = (g.wet(ev), g.fresh_snow(ev));
        states.push((t as i64, g.h, fresh));
        if t <= arrival {
            minute_frozen.push((t as i64, frozen_at(p, ground, tz, wet, fresh)));
        }
        // The 0 °C level of the cell by the gradient; a wet or snowy
        // ground below the plan's top freezes above it.
        if freeze.is_none() && k % 10 == 0 && (wet || fresh) {
            let iso = s.elevation_m + s.t_c / mp.lapse_rate_c_per_km * 1_000.0;
            if iso <= plan.max_alt_m {
                let alt = ((iso / 100.0).ceil() * 100.0).max(0.0);
                let t10 = t as i64 - (t as i64).rem_euclid(600);
                freeze = Some((alt, t10));
            }
        }
    }
    let state_at = |t: i64| {
        states
            .iter()
            .rev()
            .find(|(s, _, _)| *s <= t)
            .or(states.first())
            .map_or((0.0, false), |(_, h, f)| (*h, *f))
    };
    // Columns: every full hour from the start's to the end's.
    let mut columns = Vec::new();
    let mut h = floor_hour(start);
    let last = floor_hour(end - 1.0);
    let (_, horizon) = ws.span();
    while h <= last {
        let t = h as f64;
        let (x, y, z, ground) = pos(t);
        let s = ws.sample(ev, t, Some((x, y)));
        let tz = s.t_at(mp, z);
        let cell = ws.cell_at(Some((x, y)));
        // The hour starting here is summed by the row ending an hour later.
        let next = cell.rows.iter().find(|r| r.time_s == h + 3_600);
        let beyond_row = next.is_none() && t + 3_600.0 > cell.last_s();
        let row = next.or(cell.rows.last()).copied();
        let precip_mm = row.map_or(0.0, |r| r.precip_mm);
        let (hh, fresh) = state_at(h);
        let in_run = t >= floor_hour(start) as f64 && t <= arrival;
        let stop = plan
            .stops
            .iter()
            .find(|(e, _)| {
                let at = start + e;
                at >= t && at < t + 3_600.0
            })
            .map(|(_, l)| l.clone());
        columns.push(BandColumn {
            t_s: h,
            alt_m: z,
            t_c: tz,
            chill_c: wind_chill(mp, tz, s.wind_kmh),
            wind_kmh: s.wind_kmh,
            gust_kmh: s.gust_kmh,
            precip_mm,
            snow: snow_fraction(ev, tz) >= 0.5,
            code: row.map_or(s.code, |r| r.code),
            frozen: in_run && frozen_at(p, ground, tz, hh >= ev.sol.mouille_des, fresh),
            beyond: t > horizon || beyond_row,
            in_run,
            stop,
        });
        h += 3_600;
    }
    // Crampons from the first to the last frozen minute of the run.
    let frozen_minutes: Vec<i64> = minute_frozen
        .iter()
        .filter(|(_, f)| *f)
        .map(|(t, _)| *t)
        .collect();
    let crampons = match (frozen_minutes.first(), frozen_minutes.last()) {
        (Some(a), Some(b)) => Some((a - a.rem_euclid(600), b - b.rem_euclid(600))),
        _ => None,
    };
    // Precipitation episodes within the run (hours starting at a column).
    let mut precip: Vec<(i64, i64, bool)> = Vec::new();
    for c in columns.iter().filter(|c| c.in_run) {
        if c.precip_mm >= ev.precipitation_min_mm_h {
            match precip.last_mut() {
                Some(last) if last.1 == c.t_s && last.2 == c.snow => last.1 = c.t_s + 3_600,
                _ => precip.push((c.t_s, c.t_s + 3_600, c.snow)),
            }
        }
    }
    let beyond_from_s = (end > horizon).then_some(horizon as i64);
    Band {
        columns,
        start_s: start,
        arrival_s: arrival,
        end_s: end,
        freeze,
        crampons,
        precip,
        beyond_from_s,
        on_route: plan.duration_s.is_some(),
    }
}

/// « Gel prévu au-dessus de 2 900 m dès 9 h 30 ».
pub fn freeze_line(b: &Band) -> Option<String> {
    b.freeze.map(|(alt, t)| {
        format!(
            "Gel prévu au-dessus de {} dès {}",
            crate::format_metres(alt),
            hour_label(t)
        )
    })
}

/// « Vigilance : pluie de 7 h à 9 h · gel prévu au-dessus de 2 900 m dès
/// 9 h 30 · crampons prévus 9 h 40 – 12 h 20 » (`None`: nothing to say).
pub fn vigilance_line(b: &Band) -> Option<String> {
    let mut parts: Vec<String> = b
        .precip
        .iter()
        .map(|(a, z, snow)| {
            format!(
                "{} de {} à {}",
                if *snow { "neige" } else { "pluie" },
                hour_label(*a),
                hour_label(*z)
            )
        })
        .collect();
    if let Some(f) = freeze_line(b) {
        parts.push(lower_first(&f));
    }
    if let Some((a, z)) = b.crampons {
        parts.push(format!(
            "crampons prévus {} – {}",
            hour_label(a),
            hour_label(z)
        ));
    }
    if let Some(h) = b.beyond_from_s {
        parts.push(format!("au-delà de la prévision dès {}", hour_label(h)));
    }
    (!parts.is_empty()).then(|| format!("Vigilance : {}", parts.join(" · ")))
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// « 6,7 °C », « −2,8 °C ».
fn t1(t: f64) -> String {
    let r = (t * 10.0).round() / 10.0;
    let s = crate::sortie::text::comma(r.abs(), 1);
    if r < 0.0 {
        format!("−{s}\u{202f}°C")
    } else {
        format!("{s}\u{202f}°C")
    }
}

/// « ressenti 5,7 », « ressenti −4,1 ».
fn felt(t: f64) -> String {
    let r = (t * 10.0).round() / 10.0;
    let s = crate::sortie::text::comma(r.abs(), 1);
    if r < 0.0 {
        format!("ressenti −{s}")
    } else {
        format!("ressenti {s}")
    }
}

fn sky_key(code: u16) -> &'static str {
    match describe(code).1 {
        Sky::Clear => "clair",
        Sky::Cloudy => "nuageux",
        Sky::Fog => "brouillard",
        Sky::Drizzle => "bruine",
        Sky::Rain => "pluie",
        Sky::Snow => "neige",
        Sky::Storm => "orage",
    }
}

/// A small sky icon (decorative, the label is in the title).
fn sky_icon(code: u16) -> String {
    let (label, sky) = describe(code);
    let cloud = r#"<path d="M4 15a4 4 0 0 1 2.5-7.2A5.5 5.5 0 0 1 17 8.6a3.4 3.4 0 0 1 1 6.4Z" fill="currentColor" opacity=".85"/>"#;
    let body = match sky {
        Sky::Clear => r#"<circle cx="12" cy="11" r="4.5" fill="rgb(255,200,97)"/>"#.to_string(),
        Sky::Cloudy => cloud.to_string(),
        Sky::Fog => format!(
            r#"{cloud}<path d="M4 19h16M6 22h12" stroke="currentColor" stroke-width="1.5"/>"#
        ),
        Sky::Drizzle | Sky::Rain => format!(
            r#"{cloud}<path d="M8 18l-1 3M12 18l-1 3M16 18l-1 3" stroke="rgb(95,212,230)" stroke-width="1.6" stroke-linecap="round"/>"#
        ),
        Sky::Snow => format!(
            r#"{cloud}<circle cx="8" cy="19.5" r="1.1" fill="rgb(243,245,247)"/><circle cx="12" cy="21" r="1.1" fill="rgb(243,245,247)"/><circle cx="16" cy="19.5" r="1.1" fill="rgb(243,245,247)"/>"#
        ),
        Sky::Storm => format!(
            r#"{cloud}<path d="M12 15l-2 4h3l-2 4" stroke="rgb(255,200,97)" stroke-width="1.6" fill="none"/>"#
        ),
    };
    format!(
        r#"<svg class="sb-ico" viewBox="0 0 24 24" width="22" height="22" role="img" aria-label="{label}"><title>{label}</title>{body}</svg>"#
    )
}

/// The crampons pictogram.
const CRAMPONS_SVG: &str = r#"<svg class="sb-cr" viewBox="0 0 24 24" width="18" height="18" role="img" aria-label="Crampons prévus"><title>Crampons prévus (état gelé)</title><path d="M4 9h16v4H4z" fill="none" stroke="rgb(95,212,230)" stroke-width="1.6"/><path d="M5 13l-1 4M9 13l-1 4M13 13l-1 4M17 13l-1 4M20 13l1 4" stroke="rgb(95,212,230)" stroke-width="1.6" stroke-linecap="round"/></svg>"#;

/// What the markup shows besides the band.
pub struct BandView<'a> {
    pub open: bool,
    /// `live` or a scenario key.
    pub choice: &'a str,
    /// The chips `(key, label)`.
    pub chips: &'a [(&'a str, String)],
    /// The cursor: first allowed start (Unix s) and the step index.
    pub cursor_from_s: i64,
    pub cursor_value: u32,
    /// « au point prévu de l'itinéraire » or « à votre position ».
    pub place: &'a str,
}

fn esc(t: &str) -> String {
    crate::sortie::ui::esc(t)
}

/// The band's markup (inside the Sac's Météo banner).
pub fn band_markup(b: &Band, v: &BandView<'_>) -> String {
    let chips: String = v
        .chips
        .iter()
        .map(|(k, l)| {
            format!(
                r#"<button type="button" class="sb-chip" role="radio" aria-checked="{}" data-sac="meteo-choix" data-v="{}">{}</button>"#,
                *k == v.choice,
                esc(k),
                esc(l)
            )
        })
        .collect();
    let max_p = b.columns.iter().map(|c| c.precip_mm).fold(2.0f64, f64::max);
    let mut beyond_marked = false;
    let cols: String = b
        .columns
        .iter()
        .map(|c| {
            let mut class = String::from("sb-col");
            if c.in_run {
                class.push_str(" is-run");
            }
            if c.beyond {
                class.push_str(" is-beyond");
            }
            let marker = if c.beyond && !beyond_marked {
                beyond_marked = true;
                r#"<span class="sb-beyond">au-delà de la prévision</span>"#
            } else {
                ""
            };
            let felt_txt = c.chill_c.map(felt).unwrap_or_default();
            let bar = if c.precip_mm >= 0.05 {
                format!(
                    r#"<span class="sb-bar" data-ph="{ph}" style="height:{h:.0}%"></span>"#,
                    ph = if c.snow { "neige" } else { "pluie" },
                    h = (c.precip_mm / max_p * 100.0).clamp(6.0, 100.0)
                )
            } else {
                String::new()
            };
            let mm = if c.precip_mm >= 0.05 {
                format!(
                    "{}\u{202f}mm · {}",
                    crate::sortie::text::comma(c.precip_mm, 1),
                    if c.snow { "neige" } else { "pluie" }
                )
            } else {
                "—".to_string()
            };
            let stop = c
                .stop
                .as_ref()
                .map(|s| format!(r#"<span class="sb-stop">{}</span>"#, esc(s)))
                .unwrap_or_default();
            let gel = if c.frozen { CRAMPONS_SVG } else { "" };
            format!(
                r#"<div class="{class}" data-t="{t}" data-sky="{sky}">{marker}<span class="sb-h">{h}</span><span class="sb-alt">{alt}</span>{icon}<span class="sb-t{cold}">{temp}</span><span class="sb-felt">{felt_txt}</span><span class="sb-wind">{w:.0} · {g:.0}&#8239;km/h</span><span class="sb-pbox">{bar}</span><span class="sb-mm">{mm}</span>{stop}<span class="sb-gel">{gel}</span></div>"#,
                t = c.t_s,
                sky = sky_key(c.code),
                h = hour_label(c.t_s),
                alt = crate::format_metres((c.alt_m / 10.0).round() * 10.0),
                icon = sky_icon(c.code),
                cold = if c.t_c <= 0.0 { " is-cold" } else { "" },
                temp = t1(c.t_c),
                w = c.wind_kmh,
                g = c.gust_kmh,
            )
        })
        .collect();
    let vig = vigilance_line(b)
        .map(|l| format!(r#"<p class="sb-vig">{}</p>"#, esc(&l)))
        .unwrap_or_default();
    let freeze = freeze_line(b)
        .map(|l| format!(r#"<p class="sb-freeze">{}</p>"#, esc(&l)))
        .unwrap_or_default();
    let steps = (24.0 * 3_600.0 / CURSOR_STEP_S) as u32;
    format!(
        r#"<div class="sac-band" id="sac-band" data-open="{open}"><div class="sb-head"><span class="sb-title">Météo · {place}</span><span class="sb-window">{from} – {to}</span><button type="button" class="sb-fold" data-sac="meteo-bande" aria-expanded="{open}">{fold}</button></div><div class="sb-body"><div class="sb-chips" role="radiogroup" aria-label="Météo">{chips}</div><div class="sb-grid" role="list" style="--sb-cols:{n}">{cols}</div><div class="sb-foot"><label class="sb-start">Départ <input type="range" id="sac-depart" min="0" max="{steps}" step="1" value="{val}" data-from="{cfrom}" aria-valuetext="{start}"> <output class="sb-clock" for="sac-depart">{start}</output></label>{vig}{freeze}</div></div><p class="sb-credit"><a href="{CREDIT_URL}" target="_blank" rel="noopener">{CREDIT_TEXT}</a></p></div>"#,
        open = v.open,
        place = esc(v.place),
        from = clock_label(b.start_s as i64),
        to = clock_label(b.end_s as i64),
        fold = if v.open {
            "replier ▴"
        } else {
            "déplier ▾"
        },
        n = b.columns.len(),
        val = v.cursor_value.min(steps),
        cfrom = v.cursor_from_s,
        start = clock_label(b.start_s as i64),
    )
}

/// Inserts the band at the end of the Sac's banner (after its line).
pub fn add_to_panel(panel: &str, band: &str) -> String {
    let marker = r#"<div class="sac-banner">"#;
    let Some(start) = panel.find(marker) else {
        return panel.to_string();
    };
    // The banner's closing tag: its first `</div>` (it holds no div).
    match panel[start + marker.len()..].find("</div>") {
        Some(end) => {
            let at = start + marker.len() + end;
            format!("{}{}{}", &panel[..at], band, &panel[at..])
        }
        None => panel.to_string(),
    }
}

/// The cursor's window: from now (rounded down to the quarter hour) to
/// +24 h; the start clamped into it.
pub fn cursor(now_s: f64, start_s: f64) -> (i64, u32) {
    let from = {
        let s = now_s.floor() as i64;
        s - s.rem_euclid(CURSOR_STEP_S as i64)
    };
    let steps = (24.0 * 3_600.0 / CURSOR_STEP_S) as i64;
    let k = ((start_s - from as f64) / CURSOR_STEP_S)
        .round()
        .clamp(0.0, steps as f64) as u32;
    (from, k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fantome::tz::paris_to_utc;
    use crate::physio::materiel::Winter;
    use crate::weather::ScenarioId;

    fn rock() -> Ground {
        Ground {
            winter: Winter::None,
            theta_deg: 5.0,
        }
    }

    /// AC11: « Pluie puis regel », start 10 h, a 4 h route climbing from
    /// 2 300 to 3 100 m: columns from 10 h to 16 h (arrival 14 h + 2 h), at
    /// the planned point, with the attribution, the crampons pictogram and
    /// the freeze line.
    #[test]
    fn ac11_band_from_the_start_to_the_arrival_plus_2_h() {
        let day = paris_to_utc(2026, 12, 11, 0, 0);
        let ws = WeatherSeries::scenario(ScenarioId::PluieRegel, day);
        let start = paris_to_utc(2026, 12, 11, 10, 0) as f64;
        let dur = 4.0 * 3_600.0;
        let at = |e: f64| (e, 0.0, 2_300.0 + 800.0 * e / dur, rock());
        let stops = vec![(5_400.0, "Point d’eau".to_string())];
        let plan = BandPlan {
            series: &ws,
            start_s: start,
            duration_s: Some(dur),
            at: &at,
            stops: &stops,
            max_alt_m: 3_100.0,
        };
        let b = build(Params::v1(), MeteoParams::v1(), &plan);
        let hours: Vec<String> = b.columns.iter().map(|c| hour_label(c.t_s)).collect();
        // Each column is the hour starting there: 10 h … 15 h covers
        // 10:00 → 16:00.
        assert_eq!(
            hours,
            ["10", "11", "12", "13", "14", "15"]
                .iter()
                .map(|h| format!("{h}\u{202f}h"))
                .collect::<Vec<_>>()
        );
        assert_eq!(b.arrival_s, start + dur);
        assert_eq!(b.end_s, start + dur + 7_200.0);
        // At the planned point: the altitude climbs, T is the cell's
        // brought there (2,5 °C at 2 342 m at 10 h).
        assert!((b.columns[0].alt_m - 2_300.0).abs() < 1e-9);
        assert!((b.columns[0].t_c - (2.5 + 6.5 * 0.042)).abs() < 1e-9);
        assert!(b.columns[2].alt_m > b.columns[1].alt_m);
        assert!(b.columns[4].in_run && !b.columns[5].in_run);
        // The hour 10 h – 11 h: the 11 h row's 0,7 mm.
        assert_eq!(b.columns[0].precip_mm, 0.7);
        assert_eq!(b.columns[1].stop.as_deref(), Some("Point d’eau"));
        // The wet ground freezes high up: crampons and the freeze line.
        assert!(b.columns.iter().any(|c| c.frozen));
        assert!(b.crampons.is_some());
        let f = freeze_line(&b).expect("freeze line");
        assert!(f.starts_with("Gel prévu au-dessus de "), "{f}");
        let (alt, t) = b.freeze.unwrap();
        assert!((2_300.0..=3_100.0).contains(&alt), "{alt}");
        assert!(t >= start as i64 && t <= (start + dur) as i64);
        let chips = vec![("live", "Du jour".to_string())];
        let html = band_markup(
            &b,
            &BandView {
                open: true,
                choice: "pluie-regel",
                chips: &chips,
                cursor_from_s: start as i64,
                cursor_value: 0,
                place: "au point prévu de l’itinéraire",
            },
        );
        assert!(html.contains(CREDIT_TEXT));
        assert!(html.contains("sb-cr"));
        assert!(html.contains("Gel prévu au-dessus de"));
        assert!(html.contains(r#"id="sac-depart""#));
        assert_eq!(html.matches("class=\"sb-col").count(), 6);
        assert!(!html.contains("au-delà de la prévision</span>"));
    }

    /// Past the series: the marker once; without a route, 6 h + 2 h at
    /// the reference point.
    #[test]
    fn beyond_marker_and_no_route_window() {
        let day = paris_to_utc(2026, 12, 11, 0, 0);
        let ws = WeatherSeries::scenario(ScenarioId::BeauFroid, day);
        let start = paris_to_utc(2026, 12, 12, 20, 0) as f64;
        let at = |_: f64| (0.0, 0.0, 2_000.0, rock());
        let plan = BandPlan {
            series: &ws,
            start_s: start,
            duration_s: None,
            at: &at,
            stops: &[],
            max_alt_m: 2_000.0,
        };
        let b = build(Params::v1(), MeteoParams::v1(), &plan);
        assert_eq!(b.columns.len(), 8);
        assert!(!b.on_route);
        assert!(b.columns[3].beyond && !b.columns[2].beyond);
        assert_eq!(b.beyond_from_s, Some(paris_to_utc(2026, 12, 12, 23, 0)));
        let html = band_markup(
            &b,
            &BandView {
                open: false,
                choice: "beau-froid",
                chips: &[],
                cursor_from_s: 0,
                cursor_value: 0,
                place: "à votre position",
            },
        );
        assert_eq!(html.matches("au-delà de la prévision</span>").count(), 1);
        assert!(html.contains(r#"data-open="false""#) && html.contains("déplier"));
        assert!(vigilance_line(&b)
            .unwrap()
            .contains("au-delà de la prévision dès 23\u{202f}h"));
    }

    #[test]
    fn cursor_window_now_to_24_h_and_panel_insertion() {
        let now = paris_to_utc(2026, 12, 11, 9, 7) as f64;
        let (from, k) = cursor(now, now + 3_600.0);
        assert_eq!(from, paris_to_utc(2026, 12, 11, 9, 0));
        assert_eq!(k, 4);
        assert_eq!(cursor(now, now + 40.0 * 3_600.0).1, 96);
        assert_eq!(cursor(now, now - 3_600.0).1, 0);
        let panel = r#"<div class="sac-card"><div class="sac-banner"><p class="sac-fc">x</p></div><div class="sac-cols"></div></div>"#;
        let out = add_to_panel(panel, "<div id=\"sac-band\"></div>");
        assert!(out.contains(
            r#"<p class="sac-fc">x</p><div id="sac-band"></div></div><div class="sac-cols">"#
        ));
    }
}
