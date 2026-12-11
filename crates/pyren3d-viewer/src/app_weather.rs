//! « Météo » (US-30) in the frame loop: the reference point (the runner in
//! the Trail, the walker on foot, else the ground at the centre of the
//! view), its cell, the throttled Open-Meteo request, the values in use,
//! the light, haze, particles and wind of the scene, the Habillage block,
//! the Réaliste pill, and `pyren3dMeteoInfo`.
//!
//! Never broadcast (US-24): nothing here reaches the multiplayer channel.

use pyren3d_terrain::weather::cache::Source;
use pyren3d_terrain::weather::render::{particle_fade, sway_for_tier};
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
            }
        }
        let w = &mut self.weather;
        w.meteo.offline = w.forced_offline || !page::browser_online();
        // US-32: no call during the autoplay (the forecast was read once at
        // its start).
        if !self.sortie.hold_weather {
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
        w.conditions = w.at(w.point[2]);
        let render = render_params(w.conditions.as_ref());
        if render != w.render {
            w.render = render;
            if let Some(base) = w.base_light {
                self.gpu.lighting = apply_to_lighting(&base, &render);
            }
        }
        // Particles: fewer and fainter when the camera is high above ground.
        let cam = self.camera.position;
        let height = cam.y - self.ground_at(cam.x, cam.z);
        let w = &mut self.weather;
        w.fade = particle_fade(height);
        let (kind, budget) = match w.render.particles {
            ParticleKind::None => (0.0, 0),
            ParticleKind::Rain => (1.0, MAX_RAIN),
            ParticleKind::Snow => (2.0, MAX_SNOW),
        };
        w.particle_count = (w.render.density * w.fade.min(1.0) * budget as f32).round() as u32;
        self.gpu.precip.count = w.particle_count;
        self.gpu.weather = [w.render.fog_extra, kind, w.particle_count as f32, w.fade];
        self.gpu.wind = [w.render.wind[0], w.render.wind[1], w.render.fall_mps, 0.0];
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
        let pill = self.trail_realiste_hud_visible();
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
        if self.weather.painted == Some(key) {
            return;
        }
        let _ = now;
        let w = &mut self.weather;
        w.painted = Some(key);
        match (w.conditions, w.resolved) {
            (Some(c), Some(r)) => {
                let warn = matches!(r.source, Source::Cached { .. } | Source::Fallback);
                page::paint_block(&summary_line(&c), &source_line(r.source), warn);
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
            "render": {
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
                "vegetationTier": tier,
                "swayApplied": sway_for_tier(r, tier),
            },
            "realiste": realiste,
            "pill": w.pill_html.is_some(),
            "pillHtml": w.pill_html,
            "credit": CREDIT_TEXT,
            "creditShown": w.resolved.is_some(),
        });
        page::publish_info(json.to_string());
    }
}
