//! PNOA orthophotos (US-17) in the frame loop: describe the drawn terrain
//! tiles (box, distance, visibility) and hand them to the ortho manager in
//! `ortho_gpu.rs`. Reads the camera; never moves it.

use glam::Mat4;
use pyren3d_terrain::{
    box_in_frustum, distance_to_tile, u16_to_meters, LocalRect, TerrainTileView, TileId,
};

use super::{now_ms, App};
use crate::ortho_gpu::OrthoFrame;

impl App {
    /// Once per frame, after the selection and before drawing.
    pub(super) fn ortho_frame(&mut self, drawn: &[TileId], view_proj: Mat4, dt: f32) {
        let camera = [
            f64::from(self.camera.position.x),
            f64::from(self.camera.position.y),
            f64::from(self.camera.position.z),
        ];
        let matrix = view_proj.to_cols_array_2d();
        let fallback = (self.elevation_min, self.elevation_min + 2_500.0);
        let mut tiles = Vec::with_capacity(drawn.len());
        for &id in drawn {
            let (x0, z0) = self.layout.tile_origin(id);
            let size = self.layout.tile_size(id.level);
            // Cached only once real heights exist: a tile drawn before its
            // heights arrive must not keep the rough fallback forever.
            let (lo, hi) = match self.heights.get(&id) {
                Some(heights) => self.gpu.ortho.elevation(id, || {
                    heights
                        .iter()
                        .filter_map(|v| u16_to_meters(*v))
                        .fold(None, |acc: Option<(f32, f32)>, m| {
                            let (lo, hi) = acc.unwrap_or((m, m));
                            Some((lo.min(m), hi.max(m)))
                        })
                        .unwrap_or(fallback)
                }),
                None => fallback,
            };
            let rect = LocalRect { x0, z0, size };
            // Skirts hang below the tile: widen the box a little downward.
            let visible = box_in_frustum(
                &matrix,
                [x0 as f32, lo - 50.0, z0 as f32],
                [(x0 + size) as f32, hi + 5.0, (z0 + size) as f32],
            );
            tiles.push(TerrainTileView {
                id,
                rect,
                mesh_spacing_m: size / f64::from(self.layout.segments),
                distance_m: distance_to_tile(camera, rect, (f64::from(lo), f64::from(hi))),
                visible,
            });
        }
        let viewport_h_px = f64::from(self.gpu.height_px());
        let now_s = self.gpu.time_s;
        let projection = self.layout.projection;
        self.gpu.update_ortho(OrthoFrame {
            projection: &projection,
            tiles: &tiles,
            viewport_h_px,
            fov_y_deg: f64::from(self.camera.fov_y_deg),
            now_s,
            now_ms: now_ms(),
            dt_s: dt,
        });
    }
}
