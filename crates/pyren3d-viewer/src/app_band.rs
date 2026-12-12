//! US-35 in the frame loop: the Sac's hourly weather band (D35-7), built
//! by `pyren3d_terrain::weather::band` every second while the Sac is open:
//! the series (the run's frozen one, or the Habillage choice frozen now for
//! the chosen start), the plan (the route of « Partir en Réaliste », the
//! followed run's, or the route in focus in Découvrir, spread along its
//! US-27 estimate; else the reference point), the chips and the cursor.
//!
//! Child module of `app`.

use pyren3d_terrain::physio::materiel::Ground;
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::sortie::route::RouteProfile;
use pyren3d_terrain::sortie::sim::SimWeather;
use pyren3d_terrain::weather::band::{
    band_markup, build, cursor, freeze_line, vigilance_line, BandPlan, BandView,
};
use pyren3d_terrain::weather::ui::scenario_with_day;
use pyren3d_terrain::weather::{Choice, MeteoParams, ScenarioId};

use super::App;

/// The band is rebuilt this often while the Sac is open.
const BAND_EVERY_MS: f64 = 1_000.0;

impl App {
    /// The band's markup and hook info (`None` while the Sac is closed or
    /// without an hourly series).
    pub(super) fn sac_band(&mut self) -> Option<(String, serde_json::Value)> {
        if !crate::sac::is_open() {
            self.sac.band = None;
            return None;
        }
        let now = js_sys::Date::now();
        if now < self.sac.band_at_ms && self.sac.band.is_some() {
            return self.sac.band.clone();
        }
        self.sac.band_at_ms = now + BAND_EVERY_MS;
        let scene_s = self.scene_unix_ms() / 1_000.0;
        // The run's frozen series and start, else a preview for the start
        // chosen in the band.
        let started = self.trail_run().filter(|r| r.started()).map(|r| {
            (
                r.setup.weather.clone(),
                r.setup.start_unix_s,
                r.route.clone(),
            )
        });
        let (weather, start, run_route) = match started {
            Some((w, s, r)) => (w, s, r),
            None => {
                let start = self.sac.depart_s.unwrap_or(scene_s);
                (self.sim_weather(None, start), start, None)
            }
        };
        let SimWeather::Series(ws) = weather else {
            self.sac.band = None;
            return None;
        };
        // The plan: a route with its US-27 estimate.
        let plan_route: Option<(RouteProfile, f64)> = if let Some(r) = run_route {
            let est = self
                .sortie
                .route
                .as_ref()
                .and_then(|c| c.estimate_s)
                .or(self.sac.route_s);
            est.map(|e| (r, e))
        } else if let Some(choice) = self.sortie.route.clone() {
            let est = choice.estimate_s.or(self.sac.route_s);
            let profile = self.sortie_profile_cached(&choice.key);
            profile.zip(est)
        } else if let Some((rank, _)) = self.discover_focus() {
            let est = self.discover_route_seconds(rank);
            self.discover_route_profile(rank)
                .map(|(_, _, p)| p)
                .zip(est)
        } else {
            None
        };
        let plan_route = plan_route.filter(|(p, e)| !p.pts.is_empty() && *e > 0.0);
        let reference = self.weather.point;
        let (dur, max_alt, stops) = match &plan_route {
            Some((p, e)) => {
                let total = p.total_m().max(1.0);
                let stops: Vec<(f64, String)> = p
                    .water
                    .iter()
                    .map(|w| {
                        (
                            w.d / total * e,
                            if w.potable {
                                "Point d’eau".to_string()
                            } else {
                                "Source (potabilité non garantie)".to_string()
                            },
                        )
                    })
                    .collect();
                // US-36: the guarded refuges and gîtes of the route.
                let mut stops = stops;
                stops.extend(
                    p.refuges
                        .iter()
                        .filter(|r| {
                            !r.departure
                                && matches!(
                                    r.kind,
                                    pyren3d_terrain::RefugeKind::Garde
                                        | pyren3d_terrain::RefugeKind::Gite
                                )
                        })
                        .map(|r| (r.d / total * e, format!("Refuge · {}", r.name))),
                );
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let top = p.pts.iter().map(|q| q.h).fold(f64::MIN, f64::max);
                (Some(*e), top, stops)
            }
            None => (None, reference[2], Vec::new()),
        };
        let at = |e: f64| -> (f64, f64, f64, Ground) {
            match &plan_route {
                Some((p, est)) => {
                    let d = p.total_m() * (e / est).clamp(0.0, 1.0);
                    let q = p.at(d);
                    (q.x, q.y, q.h, q.ground)
                }
                None => (reference[0], reference[1], reference[2], Ground::default()),
            }
        };
        let plan = BandPlan {
            series: &ws,
            start_s: start,
            duration_s: dur,
            at: &at,
            stops: &stops,
            max_alt_m: max_alt,
        };
        let band = build(Params::v1(), MeteoParams::v1(), &plan);
        let choice_key = match self.weather.meteo.choice {
            Choice::Live => "live",
            Choice::Scenario(id) => id.key(),
        };
        let chips: Vec<(&str, String)> = std::iter::once(("live", "Du jour".to_string()))
            .chain(
                ScenarioId::EVERY
                    .iter()
                    .map(|id| (id.key(), scenario_with_day(*id))),
            )
            .collect();
        let (from, k) = cursor(js_sys::Date::now() / 1_000.0, start);
        let on_route = plan_route.is_some();
        let html = band_markup(
            &band,
            &BandView {
                open: crate::sac::band_open(),
                choice: choice_key,
                chips: &chips,
                cursor_from_s: from,
                cursor_value: k,
                place: if on_route {
                    "au point prévu de l’itinéraire"
                } else {
                    "à votre position"
                },
            },
        );
        let info = serde_json::json!({
            "origin": ws.origin.key(),
            "onRoute": on_route,
            "startS": band.start_s,
            "arrivalS": band.arrival_s,
            "endS": band.end_s,
            "columns": band.columns.iter().map(|c| serde_json::json!({
                "t": c.t_s,
                "altM": c.alt_m,
                "tC": c.t_c,
                "ressentiC": c.chill_c,
                "windKmh": c.wind_kmh,
                "gustKmh": c.gust_kmh,
                "precipMm": c.precip_mm,
                "snow": c.snow,
                "code": c.code,
                "frozen": c.frozen,
                "beyond": c.beyond,
                "inRun": c.in_run,
                "stop": c.stop,
            })).collect::<Vec<_>>(),
            "freezeLine": freeze_line(&band),
            "vigilance": vigilance_line(&band),
            "crampons": band.crampons,
            "beyondFromS": band.beyond_from_s,
            "cursorFromS": from,
            "cursorValue": k,
            "credit": html.contains(pyren3d_terrain::weather::ui::CREDIT_TEXT),
        });
        self.sac.band = Some((html, info));
        self.sac.band.clone()
    }
}
