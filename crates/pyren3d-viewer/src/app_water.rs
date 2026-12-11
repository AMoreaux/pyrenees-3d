//! Water points inside the app (US-29): the extract in local metres, the
//! markers of the Trail Réaliste within 500 m of the runner (nothing in the
//! other modes or sub-modes), the nearest point (« Remplir » within 15 m)
//! and `pyren3dWaterInfo()`.
//!
//! Child module of `app`. Parsing and distances are
//! `pyren3d_terrain::physio::points_eau`; the DOM is `crate::water`.

use glam::{Mat4, Vec3};
use pyren3d_terrain::physio::hydratation_ui::NearPoint;
use pyren3d_terrain::physio::params::Params;
use pyren3d_terrain::physio::points_eau::{nearest, within, WaterPoint};
use pyren3d_terrain::{ground_height, MARKER_LIFT_M};

use super::App;
use crate::project::project_css;

#[derive(Default)]
pub(super) struct WaterState {
    pub points: Vec<WaterPoint>,
    /// Local metres (east, north) of each point.
    pub local: Vec<[f64; 2]>,
    pub potable: Vec<bool>,
    nodes: Vec<web_sys::Element>,
    pub loaded: bool,
    pub failed: bool,
    /// Bumped when the extract arrives (Découvrir recomputes).
    pub version: u64,
    /// In the Réaliste: the nearest point and its distance, m.
    pub nearest: Option<(usize, f64)>,
    /// Markers shown this frame.
    shown: Vec<usize>,
    started: bool,
}

impl App {
    /// Once per frame, after the Trail moved the runner.
    pub(super) fn water_frame(&mut self, view_proj: Mat4) {
        if !self.water.started {
            self.water.started = true;
            crate::water::load();
            crate::water::expose_hooks();
        }
        if let Some(result) = crate::water::take_loaded() {
            match result {
                Ok(list) => {
                    let projection = self.layout.projection;
                    self.water.local = list
                        .iter()
                        .map(|p| {
                            let (x, y) = projection.to_local(p.lon, p.lat);
                            [x, y]
                        })
                        .collect();
                    self.water.potable = list.iter().map(|p| p.potable).collect();
                    self.water.nodes = crate::water::create_markers(&list);
                    self.water.points = list;
                    self.water.loaded = true;
                }
                Err(_) => self.water.failed = true,
            }
            self.water.version += 1;
        }
        let h = &Params::v1().hydratation;
        let active = self.trail_realiste_active();
        let feet = self.trail_feet();
        let runner = [feet[0], feet[2]];
        self.water.nearest = active.then(|| nearest(&self.water.local, runner)).flatten();
        let visible: Vec<usize> = if active && !self.trail_realiste_hidden() {
            within(&self.water.local, runner, h.visible_m)
                .into_iter()
                .map(|(i, _)| i)
                .collect()
        } else {
            Vec::new()
        };
        let css_w = self.canvas.client_width().max(1) as f32;
        let css_h = self.canvas.client_height().max(1) as f32;
        for (i, node) in self.water.nodes.iter().enumerate() {
            let at = visible.contains(&i).then(|| {
                let [x, y] = self.water.local[i];
                let g = ground_height(&self.layout, &self.heights, x, y).unwrap_or(feet[1] as f32);
                project_css(
                    view_proj,
                    Vec3::new(x as f32, g + MARKER_LIFT_M, y as f32),
                    css_w,
                    css_h,
                )
            });
            crate::water::paint_marker(node, at.flatten());
        }
        let on_screen = visible.len();
        self.water.shown = visible;
        let near = self.water.nearest.map(|(i, d)| {
            let p = &self.water.points[i];
            serde_json::json!({
                "index": i,
                "id": p.id,
                "name": p.title(),
                "kind": p.kind.key(),
                "potable": p.potable,
                "distanceM": d,
                "within500m": d <= h.visible_m,
                "remplir": d <= h.remplir_m,
            })
        });
        crate::water::set_info_json(
            serde_json::json!({
                "loaded": self.water.loaded,
                "failed": self.water.failed,
                "count": self.water.points.len(),
                "potable": self.water.potable.iter().filter(|p| **p).count(),
                "nonGuaranteed": self.water.potable.iter().filter(|p| !**p).count(),
                "realiste": active,
                "visibleMarkers": on_screen,
                "visible": self.water.shown.iter().map(|&i| self.water.points[i].id.clone()).collect::<Vec<_>>(),
                "nearest": near,
                "visibleM": h.visible_m,
                "remplirM": h.remplir_m,
            })
            .to_string(),
        );
    }

    /// The nearest point within 500 m (Réaliste), and whether « Remplir »
    /// is in reach (15 m).
    pub(super) fn water_near(&self) -> (Option<NearPoint>, bool) {
        let h = &Params::v1().hydratation;
        match self.water.nearest.filter(|(_, d)| *d <= h.visible_m) {
            Some((i, d)) => {
                let p = &self.water.points[i];
                (
                    Some(NearPoint {
                        title: p.title(),
                        distance_m: d,
                        potable: p.potable,
                    }),
                    d <= h.remplir_m,
                )
            }
            None => (None, false),
        }
    }
}
