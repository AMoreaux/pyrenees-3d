//! « Heure du jour » (US-18) in the frame loop: the mode asked for, the real
//! sun once per minute, the shadow-map quality guard, and `pyren3dSunInfo`.
//! Reads the camera; never moves it.

use std::cell::RefCell;

use pyren3d_terrain::{
    format_hour_minute, format_hours, lighting, sun_label, utc_to_madrid, FrameGovernor, SunMode,
    DEFAULT_SUN_MODE,
};

use super::App;
use crate::lighting as ui;
use crate::shadow::ShadowQuality;

struct LightingState {
    mode: SunMode,
    /// Minute (since the epoch) of the light last computed; the real sun
    /// moves about 0.25° a minute, so the shadow map follows once a minute.
    minute: Option<i64>,
    /// Lowers the shadow map once « Détail du relief » has nothing left to give.
    governor: FrameGovernor,
    frame_no: u64,
    /// Instant of the Trail replay sun last applied (decision 25).
    trail_sun: Option<f64>,
}

thread_local! {
    static STATE: RefCell<LightingState> = RefCell::new(LightingState {
        mode: DEFAULT_SUN_MODE,
        minute: None,
        governor: FrameGovernor::new(),
        frame_no: 0,
        trail_sun: None,
    });
}

impl App {
    /// Once per frame, before drawing.
    pub(super) fn lighting_frame(&mut self, frame_ms: f64) {
        let now = js_sys::Date::now();
        let minute = (now / 60_000.0).floor() as i64;
        let lat = self.layout.projection.center_lat_deg;
        let lon = self.layout.projection.center_lon_deg;
        let trail_sun = self.trail.sun;
        let (changed, mode, slow) = STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.frame_no += 1;
            let mut changed = false;
            // US-22: the Rejeu lights the scene at the track's time; leaving
            // it restores the mode chosen in the pill (never changed).
            if state.trail_sun != trail_sun {
                state.trail_sun = trail_sun;
                changed = true;
            }
            if let Some(mode) = ui::take_request() {
                state.mode = mode;
                changed = true;
            }
            if state.minute != Some(minute) {
                state.minute = Some(minute);
                changed = true;
            }
            // The relief guard acts first; this one only once it is at its lowest.
            let slow = if self.relief.level == 0 && self.gpu.shadow.quality != ShadowQuality::Off {
                state.governor.push(frame_ms)
            } else {
                state.governor.reset();
                false
            };
            (changed, state.mode, slow)
        });
        if slow {
            let lower = self.gpu.shadow.quality.lower();
            web_sys::console::warn_1(
                &format!("Ombres abaissées à {lower:?} : images trop lentes").into(),
            );
            self.gpu.set_shadow_quality(lower);
        }
        if changed {
            let base = match trail_sun {
                Some(at) => lighting(SunMode::RealTime, at, lat, lon),
                None => lighting(mode, now, lat, lon),
            };
            // US-30: the weather dims and greys it; the hour stays master.
            self.weather.base_light = Some(base);
            self.gpu.lighting =
                pyren3d_terrain::weather::apply_to_lighting(&base, &self.weather.render);
            let local = utc_to_madrid(now);
            let hour = mode.slider_hour(now);
            ui::paint(
                mode,
                &sun_label(mode, now),
                &format_hour_minute(local.hour, local.minute),
                hour,
                &format_hours(hour),
            );
        }
        if changed || STATE.with(|s| s.borrow().frame_no & 15 == 0) {
            self.publish_sun_info(mode, now);
        }
    }

    /// US-32: the scene time (US-18), Unix ms: now in « temps réel »; today
    /// at the slider's hour (Europe/Paris = Europe/Madrid rules) with the
    /// hour slider or a preset.
    pub(super) fn scene_unix_ms(&self) -> f64 {
        let now = js_sys::Date::now();
        match STATE.with(|s| s.borrow().mode) {
            mode @ (SunMode::Hour(_) | SunMode::Preset(_)) => {
                let h = mode.slider_hour(now);
                let c = pyren3d_terrain::fantome::tz::paris_civil((now / 1_000.0) as i64);
                let minutes = (f64::from(h) * 60.0).round() as u32;
                pyren3d_terrain::fantome::tz::paris_to_utc(
                    c.y,
                    c.mo,
                    c.d,
                    minutes / 60,
                    minutes % 60,
                ) as f64
                    * 1_000.0
            }
            _ => now,
        }
    }

    fn publish_sun_info(&self, mode: SunMode, now: f64) {
        let local = utc_to_madrid(now);
        let light = &self.gpu.lighting;
        let shadow = &self.gpu.shadow;
        ui::publish_info(format!(
            "{{\"mode\":\"{}\",\"label\":{},\"localTime\":\"{:04}-{:02}-{:02} {:02}:{:02}\",\"azimuth\":{:.2},\"elevation\":{:.2},\"shadowMap\":{{\"enabled\":{},\"active\":{},\"size\":{}}},\"shadowRecomputes\":{},\"detail\":{},\"gpuClass\":\"{:?}\"}}",
            mode.key(),
            serde_json::Value::String(sun_label(mode, now)),
            local.year,
            local.month,
            local.day,
            local.hour,
            local.minute,
            light.azimuth_deg,
            light.elevation_deg,
            shadow.quality != ShadowQuality::Off,
            shadow.ready(),
            shadow.quality.size(),
            shadow.recomputes,
            shadow.quality != ShadowQuality::Off,
            self.gpu.gpu_class,
        ));
    }
}
