//! « Météo » (US-30) in the frame loop: the reference point (the runner in
//! the Trail, the walker on foot, else the ground at the centre of the
//! view), its cell, the throttled Open-Meteo request, the values in use,
//! the light, haze, particles and wind of the scene, the Habillage block,
//! the Réaliste pill, and `pyren3dMeteoInfo`.
//!
//! US-35: during a run with an hourly series the scene, the pill and the
//! hook follow the run's interpolated weather at the runner (simulated
//! time: ×1 … ×50 alike): the cloud cover dims the light continuously, the
//! visibility thickens the haze (Koschmieder), the particles follow the
//! rate and the phase with at most 10 % of their budget per real second,
//! the wet ground darkens and shines with H, the lightning of the live
//! storm codes flashes (none with `prefers-reduced-motion`), and the pill
//! shows the 60 min trend. No fetch while a run is under way (35.1 A).
//!
//! Never broadcast (US-24): nothing here reaches the multiplayer channel.

use pyren3d_terrain::weather::cache::Source;
use pyren3d_terrain::weather::render::{
    flash_lighting, limit_density, particle_fade, sway_for_tier, Lightning,
};
use pyren3d_terrain::weather::series::{trend, Trend, WeatherSeries};
use pyren3d_terrain::weather::ui::{
    pill_markup, source_line, summary_line, CREDIT_TEXT, FALLBACK_MESSAGE,
};
use pyren3d_terrain::weather::{
    apply_to_lighting, conditions_at, render_params, CellKey, Choice, Conditions, Grip, Meteo,
    MeteoParams, ParticleKind, RenderParams, Resolved,
};
use pyren3d_terrain::{CameraMode, Lighting};

use super::App;
use crate::precip_gpu::{MAX_RAIN, MAX_SNOW};
use crate::weather::{self as page, MeteoAction};

/// How often the centre of the view is looked up (a terrain ray cast).
const REFERENCE_EVERY_MS: f64 = 500.0;
/// How often `pyren3dMeteoInfo` is rebuilt.
const INFO_EVERY_MS: f64 = 500.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reference {
    Runner,
    Walker,
    View,
}

impl Reference {
    fn key(self) -> &'static str {
        match self {
            Reference::Runner => "runner",
            Reference::Walker => "walker",
            Reference::View => "view",
        }
    }
}

/// What the Réaliste took from the weather this frame (for the hook).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RealisteWeather {
    pub m_tech: f64,
    pub m_tech_dry: f64,
    pub grip: Grip,
    pub drift_scale: Option<f64>,
}

/// Everything the painted texts depend on: they are rebuilt only when it
/// changes (no allocation on ordinary frames).
#[derive(Clone, Copy, Debug, PartialEq)]
struct PaintKey {
    choice: Choice,
    source: &'static str,
    age_min: i64,
    other_cell: bool,
    t: i32,
    chill: Option<i32>,
    wind: i32,
    dir: i32,
    code: u16,
    wet: bool,
    snow: bool,
    drift: i32,
    alt: i64,
    pill: bool,
    loading: bool,
}

pub(super) struct WeatherState {
    pub meteo: Meteo,
    forced_offline: bool,
    /// The US-18 light before the weather.
    pub base_light: Option<Lighting>,
    pub render: RenderParams,
    pub resolved: Option<Resolved>,
    /// At the reference altitude.
    pub conditions: Option<Conditions>,
    pub reference: Reference,
    /// x east, y north (local metres), altitude.
    pub point: [f64; 3],
    pub lat_lon: (f64, f64),
    pub cell: Option<CellKey>,
    next_reference_ms: f64,
    next_info_ms: f64,
    painted: Option<PaintKey>,
    pill_html: Option<String>,
    pub realiste: Option<RealisteWeather>,
    particle_count: u32,
    fade: f32,
    /// US-35, tests: a synthetic live series (`pyren3dMeteoSet({ series })`).
    pub injected_series: Option<std::sync::Arc<WeatherSeries>>,
    /// US-35: the particle density and mix on screen (rate-limited), the
    /// last frame's real time.
    shown_density: f32,
    shown_mix: f32,
    last_frame_ms: f64,
    /// Largest density change over one real second seen (the hook).
    max_change_per_s: f32,
    density_log: std::collections::VecDeque<(f64, f32)>,
    lightning: Lightning,
    pub flash: f32,
    forced_reduced: Option<bool>,
    /// The run's weather drives the scene this frame.
    pub from_run: bool,
    pub trend: Trend,
    run_pill_at_ms: f64,
    pub storm_note: Option<String>,
    pub beyond_note: Option<String>,
}

impl WeatherState {
    pub fn new(choice: Choice) -> Self {
        Self {
            meteo: Meteo::new(choice, page::stored_cache()),
            forced_offline: false,
            base_light: None,
            render: RenderParams::NEUTRAL,
            resolved: None,
            conditions: None,
            reference: Reference::View,
            point: [0.0; 3],
            lat_lon: (0.0, 0.0),
            cell: None,
            next_reference_ms: 0.0,
            next_info_ms: 0.0,
            painted: None,
            pill_html: None,
            realiste: None,
            particle_count: 0,
            fade: 0.0,
            injected_series: None,
            shown_density: 0.0,
            shown_mix: 0.0,
            last_frame_ms: 0.0,
            max_change_per_s: 0.0,
            density_log: std::collections::VecDeque::new(),
            lightning: Lightning::default(),
            flash: 0.0,
            forced_reduced: None,
            from_run: false,
            trend: Trend::default(),
            run_pill_at_ms: 0.0,
            storm_note: None,
            beyond_note: None,
        }
    }

    /// The weather at altitude `z` (m) of the current values, if any.
    pub fn at(&self, z: f64) -> Option<Conditions> {
        self.resolved
            .map(|r| conditions_at(MeteoParams::v1(), &r.values, r.source, z))
    }
}

impl App {
    /// Once per frame, after `lighting_frame` (which keeps the base light).
    pub(super) fn weather_frame(&mut self) {
        let now = js_sys::Date::now();
        self.weather_reference(now);
        let Some(cell) = self.weather.cell else {
            return;
        };
        for action in page::take_actions() {
            match action {
                MeteoAction::Choose(c) => self.weather.meteo.choice = c,
                MeteoAction::Offline(off) => self.weather.forced_offline = off,
                MeteoAction::ClearCache => {
                    self.weather.meteo.cache = Default::default();
                    self.weather.meteo.last_error = None;
                }
                MeteoAction::Inject(text) => {
                    let recent = MeteoParams::v1().grip.recent_hours;
                    let result = pyren3d_terrain::weather::openmeteo::parse(&text, recent);
                    if self.weather.meteo.on_result(now, cell, result) {
                        page::store_cache(&self.weather.meteo.cache);
                    }
                }
                MeteoAction::Series(text) => {
                    self.weather.injected_series = text
                        .and_then(|t| page::series_from_hook(&t, now))
                        .map(std::sync::Arc::new);
                }
                MeteoAction::ReducedMotion(v) => self.weather.forced_reduced = v,
            }
        }
        let running = self.sortie_running();
        let w = &mut self.weather;
        w.meteo.offline = w.forced_offline || !page::browser_online();
        // US-32: no call during the autoplay (the forecast was read once at
        // its start); US-35 (35.1 A): nor during a run by hand.
        if !self.sortie.hold_weather && !running {
            if let Some(c) = w.meteo.poll(now, cell) {
                page::start_fetch(c);
            }
        }
        for (c, result, at) in page::take_results() {
            if w.meteo.on_result(at, c, result) {
                page::store_cache(&w.meteo.cache);
            }
        }
        w.resolved = w.meteo.resolve(now, cell);
        // US-35: the run's interpolated weather at the runner.
        let run_c = self
            .trail_run()
            .filter(|r| r.started() && r.setup.weather.series().is_some())
            .and_then(|r| r.meteo.conditions);
        let w = &mut self.weather;
        w.from_run = run_c.is_some();
        w.conditions = run_c.or_else(|| w.at(w.point[2]));
        let render = render_params(w.conditions.as_ref());
        // Lightning: live storm codes only (D35-8), never with reduced
        // motion.
        let storm = w.conditions.is_some_and(|c| {
            MeteoParams::v1().evolution.orage.codes.contains(&c.code)
                && matches!(c.source, Source::Live { .. } | Source::Cached { .. })
        });
        let reduced = w
            .forced_reduced
            .unwrap_or_else(super::app_map::reduced_motion);
        let flash = w
            .lightning
            .update(&MeteoParams::v1().evolution, now / 1_000.0, storm, reduced);
        if render != w.render || flash != w.flash {
            w.render = render;
            w.flash = flash;
            if let Some(base) = w.base_light {
                self.gpu.lighting = flash_lighting(&apply_to_lighting(&base, &render), flash);
            }
        }
        // Particles: fewer and fainter when the camera is high above ground.
        let cam = self.camera.position;
        let height = cam.y - self.ground_at(cam.x, cam.z);
        let w = &mut self.weather;
        w.fade = particle_fade(height);
        // US-35: at most 10 % of the budget per real second (no jump at
        // ×50), the rain / snow mix by the phase.
        let dt = if w.last_frame_ms > 0.0 {
            ((now - w.last_frame_ms) / 1_000.0).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        w.last_frame_ms = now;
        let rate = MeteoParams::v1().evolution.scene.particules_variation_par_s as f32;
        let target = match w.render.particles {
            ParticleKind::None => 0.0,
            _ => w.render.density,
        };
        w.shown_density = limit_density(w.shown_density, target, dt, rate);
        if w.render.particles != ParticleKind::None {
            w.shown_mix = limit_density(w.shown_mix, w.render.snow_mix, dt, rate * 2.0);
        }
        // The hook's measure: the change over the last real second (the
        // oldest sample within 1 s, or the previous frame when slower,
        // counted per second).
        w.density_log.push_back((now, w.shown_density));
        while w.density_log.len() > 2
            && w.density_log
                .get(1)
                .is_some_and(|(t, _)| now - t >= 1_000.0)
        {
            w.density_log.pop_front();
        }
        if let Some((t0, d0)) = w.density_log.front().copied() {
            let span_s = ((now - t0) / 1_000.0).max(1.0) as f32;
            w.max_change_per_s = w
                .max_change_per_s
                .max((w.shown_density - d0).abs() / span_s);
        }
        let mix = w.shown_mix;
        let (kind, budget) = if w.shown_density <= 0.0 {
            (0.0, 0.0)
        } else {
            (
                1.0 + mix,
                MAX_RAIN as f32 + (MAX_SNOW as f32 - MAX_RAIN as f32) * mix,
            )
        };
        w.particle_count = (w.shown_density * w.fade.min(1.0) * budget).round() as u32;
        self.gpu.precip.count = w.particle_count;
        self.gpu.weather = [w.render.fog_extra, kind, w.particle_count as f32, w.fade];
        self.gpu.wind = [
            w.render.wind[0],
            w.render.wind[1],
            w.render.fall_mps,
            w.render.sigma_vis,
        ];
        // US-35: the wet ground, H (the shader's darkening and gloss are
        // `evolution.scene` of `meteo.v1.json`).
        self.gpu.wet = w.render.wet;
        self.weather_paint(now);
        if now >= self.weather.next_info_ms {
            self.weather.next_info_ms = now + INFO_EVERY_MS;
            self.publish_weather_info(now);
        }
    }

    /// Whose altitude the weather is at (`runner`, `walker`, `view`): the
    /// Sac's forecast banner uses the same point (US-28).
    pub(super) fn weather_reference_key(&self) -> &'static str {
        self.weather.reference.key()
    }

    /// The crowns' sway gain for the vegetation's tier (off from tier 2).
    pub(super) fn weather_sway(&self, tier: u8) -> f32 {
        sway_for_tier(&self.weather.render, tier)
    }

    /// The runner, the walker, or the ground at the centre of the view.
    fn weather_reference(&mut self, now: f64) {
        let (reference, point) = match (self.mode, self.walker) {
            (CameraMode::Trail, _) => {
                let f = self.trail_feet();
                (Reference::Runner, Some([f[0], f[2], f[1]]))
            }
            (CameraMode::Ground, Some((x, y))) => {
                let h = self.ground_at(x as f32, y as f32);
                (Reference::Walker, Some([x, y, f64::from(h)]))
            }
            _ if now >= self.weather.next_reference_ms || self.weather.cell.is_none() => {
                self.weather.next_reference_ms = now + REFERENCE_EVERY_MS;
                let p = self
                    .centre_target()
                    .map(|p| [p[0], p[2], p[1]])
                    .unwrap_or_else(|| {
                        let c = self.camera.position;
                        [
                            f64::from(c.x),
                            f64::from(c.z),
                            f64::from(self.ground_at(c.x, c.z)),
                        ]
                    });
                (Reference::View, Some(p))
            }
            _ => (Reference::View, None),
        };
        if let Some(p) = point {
            let (lon, lat) = self.layout.projection.to_wgs84(p[0], p[1]);
            let w = &mut self.weather;
            w.reference = reference;
            w.point = p;
            w.lat_lon = (lat, lon);
            w.cell = Some(CellKey::of(lat, lon));
        }
    }

    fn weather_paint(&mut self, now: f64) {
        // US-33 (P0-4): one canonical weather badge, the pill, in every
        // mode (Carte, Vol, Au sol, Trail); hidden only by U in the Réaliste.
        // The Météo block keeps the scenarios, the source and the credit.
        let pill = !(self.trail_realiste_active() && self.trail_realiste_hidden());
        let run_pill = self.trail_realiste_hud_visible();
        let w = &self.weather;
        let key = match (w.conditions, w.resolved) {
            (Some(c), Some(r)) => {
                let (age, other) = match r.source {
                    Source::Live { age_s, .. } => (age_s, false),
                    Source::Cached {
                        age_s, other_cell, ..
                    } => (age_s, other_cell),
                    _ => (0.0, false),
                };
                PaintKey {
                    choice: w.meteo.choice,
                    source: r.source.key(),
                    age_min: (age / 60.0) as i64,
                    other_cell: other,
                    t: c.t_c.round() as i32,
                    chill: c.wind_chill_c.map(|x| x.round() as i32),
                    wind: c.wind_kmh().round() as i32,
                    dir: (c.wind_dir_deg / 22.5) as i32,
                    code: c.code,
                    wet: c.wet,
                    snow: c.fresh_snow,
                    drift: (c.drift_scale * 10.0).round() as i32,
                    alt: (c.altitude_m / 10.0).round() as i64,
                    pill,
                    loading: false,
                }
            }
            _ => PaintKey {
                choice: w.meteo.choice,
                source: "loading",
                age_min: 0,
                other_cell: false,
                t: 0,
                chill: None,
                wind: 0,
                dir: 0,
                code: 0,
                wet: false,
                snow: false,
                drift: 0,
                alt: 0,
                pill,
                loading: true,
            },
        };
        // US-35: during a run with a series, the pill with the trend, the
        // storm and the horizon notes (rebuilt every 500 ms).
        if self.weather.from_run && run_pill {
            self.weather_run_pill(now);
            return;
        }
        if self.weather.painted == Some(key) {
            return;
        }
        let _ = now;
        let w = &mut self.weather;
        w.painted = Some(key);
        match (w.conditions, w.resolved) {
            (Some(c), Some(r)) => {
                let warn = matches!(r.source, Source::Cached { .. } | Source::Fallback);
                page::paint_block("", &source_line(r.source), warn);
                w.pill_html = pill.then(|| pill_markup(&c, r.source));
                page::show_credit(true);
            }
            _ => {
                let msg = if w.meteo.offline || w.meteo.last_error.is_some() {
                    FALLBACK_MESSAGE
                } else {
                    "Chargement de la météo…"
                };
                page::paint_block("", msg, false);
                w.pill_html = None;
                page::show_credit(false);
            }
        }
        page::paint_pill(w.pill_html.as_deref());
    }

    /// US-35: the pill of a run (trend over 60 simulated min).
    fn weather_run_pill(&mut self, now: f64) {
        if now < self.weather.run_pill_at_ms {
            return;
        }
        self.weather.run_pill_at_ms = now + INFO_EVERY_MS;
        let Some(run) = self.trail_run() else {
            return;
        };
        let (Some(ws), Some(c)) = (run.setup.weather.series(), run.meteo.conditions) else {
            return;
        };
        let mp = MeteoParams::v1();
        let t = run.scene_unix_s();
        let last = run.samples.last().map(|q| (q.x, q.y));
        let tr = trend(mp, ws, t, last, c.altitude_m);
        let storm = ws
            .storm_ahead(
                &mp.evolution,
                t,
                f64::from(mp.evolution.orage.preavis_min) * 60.0,
                last,
            )
            .map(|(at, _)| {
                pyren3d_terrain::sortie::text::storm_text(((at - t) / 60.0).round().max(0.0) as u32)
            });
        let beyond = run
            .meteo
            .agg
            .beyond_from_s
            .map(pyren3d_terrain::sortie::meteo::beyond_text);
        let html = pyren3d_terrain::weather::ui::pill_markup_run(
            &c,
            &tr,
            storm.as_deref(),
            beyond.as_deref(),
        );
        let w = &mut self.weather;
        w.trend = tr;
        w.storm_note = storm;
        w.beyond_note = beyond;
        w.painted = None;
        if w.pill_html.as_deref() != Some(html.as_str()) {
            page::paint_pill(Some(&html));
            w.pill_html = Some(html);
        }
        page::show_credit(true);
    }

    fn publish_weather_info(&self, now: f64) {
        let w = &self.weather;
        let m = &w.meteo;
        let (scenario, mode) = match m.choice {
            Choice::Live => (None, "live"),
            Choice::Scenario(id) => (Some(id.key()), "scenario"),
        };
        let source = w.resolved.map(|r| r.source);
        let (age, fetched, other) = match source {
            Some(Source::Live {
                age_s,
                fetched_at_ms,
            }) => (Some(age_s), Some(fetched_at_ms), false),
            Some(Source::Cached {
                age_s,
                fetched_at_ms,
                other_cell,
            }) => (Some(age_s), Some(fetched_at_ms), other_cell),
            _ => (None, None, false),
        };
        let raw = w.resolved.map(|r| {
            let v = r.values;
            serde_json::json!({
                "time": v.time_s,
                "elevationM": v.elevation_m,
                "tC": v.t_c,
                "rhPct": v.rh_pct,
                "precipMmH": v.precip_mm_h,
                "rainMmH": v.rain_mm_h,
                "snowfallCmH": v.snowfall_cm_h,
                "code": v.code,
                "cloudPct": v.cloud_pct,
                "windKmh": v.wind_kmh,
                "windDirDeg": v.wind_dir_deg,
                "gustKmh": v.gust_kmh,
                "freezingLevelM": v.freezing_level_m,
                "recentPrecipMm": v.recent_precip_mm,
                "recentSnowCm": v.recent_snow_cm,
            })
        });
        let conditions = w.conditions.map(|c| {
            serde_json::json!({
                "altitudeM": c.altitude_m,
                "tC": c.t_c,
                "ressentiC": c.wind_chill_c,
                "apparentC": c.apparent_c,
                "rhPct": c.rh_pct,
                "windKmh": c.wind_kmh(),
                "windFrom": pyren3d_terrain::weather::atmo::compass_fr(c.wind_dir_deg),
                "gustKmh": c.gust_mps * 3.6,
                "label": c.label(),
                "cloud": c.cloud,
                "precipitating": c.precipitating,
                "snowing": c.snowing,
                "wet": c.wet,
                "freshSnow": c.fresh_snow,
                "driftScale": c.drift_scale,
                "summary": summary_line(&c),
                "pillLine": pyren3d_terrain::weather::ui::pill_line(&c),
                "notes": pyren3d_terrain::weather::ui::notes(&c),
            })
        });
        let r = &w.render;
        let tier = self.vegetation_tier();
        let realiste = w
            .realiste
            .filter(|_| self.trail_realiste_active())
            .map(|x| {
                serde_json::json!({
                    "mTech": x.m_tech,
                    "mTechDry": x.m_tech_dry,
                    "wet": x.grip.wet,
                    "freshSnow": x.grip.fresh_snow,
                    "driftScale": x.drift_scale,
                })
            });
        let cell = w.cell.map(|c| {
            let (lat, lon) = c.center();
            serde_json::json!({ "latI": c.lat_i, "lonI": c.lon_i, "lat": lat, "lon": lon })
        });
        let scenario_info = match m.choice {
            Choice::Scenario(id) => {
                let s = id.scenario();
                serde_json::json!({ "label": s.label, "when": s.when, "utc": s.utc })
            }
            Choice::Live => serde_json::Value::Null,
        };
        let render_info = serde_json::json!({
            "neutral": r.neutral(),
            "cloud": r.cloud,
            "direct": r.direct,
            "global": r.global,
            "fogExtra": r.fog_extra,
            "particles": r.particles.key(),
            "density": r.density,
            "particleCount": w.particle_count,
            "particleFade": w.fade,
            "fallMps": r.fall_mps,
            "wind": r.wind,
            "sway": r.sway,
            "snowMix": r.snow_mix,
            "wet": r.wet,
            "sigmaVis": r.sigma_vis,
            "shownDensity": w.shown_density,
            "shownMix": w.shown_mix,
            "maxDensityChangePerS": w.max_change_per_s,
            "flash": w.flash,
            "flashes": w.lightning.flashes,
            "reducedMotion": w.forced_reduced.unwrap_or_else(super::app_map::reduced_motion),
            "vegetationTier": tier,
            "swayApplied": sway_for_tier(r, tier),
        });
        let json = serde_json::json!({
            "mode": mode,
            "scenario": scenario,
            "scenarioInfo": scenario_info,
            "source": source.map_or("loading", Source::key),
            "ageS": age,
            "fetchedAtMs": fetched,
            "otherCell": other,
            "sourceLine": source.map(source_line),
            "offline": m.offline,
            "forcedOffline": w.forced_offline,
            "lastError": m.last_error,
            "fetches": m.fetches,
            "failures": m.failures,
            "inFlight": m.throttle.in_flight().is_some(),
            "startedLastMinute": m.throttle.started_last_minute(now),
            "cacheCells": m.cache.entries.len(),
            "forecastHours": w.cell.and_then(|c| m.forecast(c)).map_or(0, |f| f.forecast.len()),
            "cell": cell,
            "reference": {
                "kind": w.reference.key(),
                "x": w.point[0],
                "y": w.point[1],
                "altitudeM": w.point[2],
                "lat": w.lat_lon.0,
                "lon": w.lat_lon.1,
            },
            "raw": raw,
            "conditions": conditions,
            "render": render_info,
            "realiste": realiste,
            "evolution": self.weather_evolution_info(),
            "pill": w.pill_html.is_some(),
            "pillHtml": w.pill_html,
            "credit": CREDIT_TEXT,
            "creditShown": w.resolved.is_some(),
        });
        page::publish_info(json.to_string());
    }
}

impl App {
    /// US-35: `pyren3dMeteoInfo().evolution`: the run's series and the
    /// interpolated weather at the runner (H, phase, fresh snow, trend,
    /// storm, horizon), `null` outside a run with a series.
    fn weather_evolution_info(&self) -> serde_json::Value {
        let Some(run) = self.trail_run() else {
            return serde_json::Value::Null;
        };
        let Some(ws) = run.setup.weather.series() else {
            return serde_json::json!({ "series": false, "weatherFrozen": run.weather_frozen });
        };
        let mp = MeteoParams::v1();
        let ev = &mp.evolution;
        let (from, to) = ws.span();
        let s = run.meteo.sample;
        let c = run.meteo.conditions;
        let w = &self.weather;
        serde_json::json!({
            "series": true,
            "origin": ws.origin.key(),
            "live": ws.origin.live(),
            "cells": ws.cells.len(),
            "rows": ws.rows().len(),
            "firstRowS": from,
            "lastRowS": to,
            "weatherFrozen": run.weather_frozen,
            "sceneUnixS": run.scene_unix_s(),
            "clockS": run.clock_s,
            "sample": s.map(|s| serde_json::json!({
                "tCellC": s.t_c,
                "elevationM": s.elevation_m,
                "rhPct": s.rh_pct,
                "cloudPct": s.cloud_pct,
                "visibilityM": s.visibility_m,
                "windKmh": s.wind_kmh,
                "windDirDeg": s.wind_dir_deg,
                "gustKmh": s.gust_kmh,
                "precipMmH": s.precip_mm_h,
                "snowfallCmH": s.snowfall_cm_h,
                "code": s.code,
                "beyond": s.beyond,
                "horizonS": s.horizon_s,
            })),
            "runner": c.map(|c| serde_json::json!({
                "altitudeM": c.altitude_m,
                "tC": c.t_c,
                "ressentiC": c.wind_chill_c,
                "snowShare": c.snow_share,
                "precipitating": c.precipitating,
                "snowing": c.snowing,
                "wet": c.wet,
                "freshSnow": c.fresh_snow,
                "visibilityM": c.visibility_m,
            })),
            "groundH": run.meteo.ground.h,
            "snow6hMm": run.meteo.ground.snow_mm,
            "wetGround": run.meteo.ground.wet(ev),
            "freshSnow": run.meteo.ground.fresh_snow(ev),
            "frozen": run.meteo.frozen,
            "gearClass": run.gear_impact.map(|i| i.class.key()),
            "precarious": run.gear_impact.is_some_and(|i| i.precarious),
            "agg": serde_json::to_value(run.meteo.agg).unwrap_or_default(),
            "trend": {
                "temp": w.trend.temp.map(|a| a.glyph()),
                "windUp": w.trend.wind_up,
                "precip": w.trend.precip.map(|p| format!("{p:?}")),
            },
            "pillLine": c.map(|c| pyren3d_terrain::weather::ui::trend_line(&c, &w.trend)),
            "stormNote": w.storm_note,
            "beyondNote": w.beyond_note,
            "beyondPills": run.events.iter().filter(|e| matches!(e.kind, pyren3d_terrain::sortie::sim::EventKind::Meteo(pyren3d_terrain::sortie::meteo::MeteoEvent::Beyond { .. }))).count(),
            "stormAlerts": run.meteo.agg.storm_alerts,
            "events": run.events.iter().filter_map(|e| match e.kind {
                pyren3d_terrain::sortie::sim::EventKind::Meteo(m) => Some(serde_json::json!({ "t": e.t_s, "key": m.key() })),
                _ => None,
            }).collect::<Vec<_>>(),
        })
    }
}
