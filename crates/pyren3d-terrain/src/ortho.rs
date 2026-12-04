//! PNOA orthophotos draped on the relief (US-17): the pure part.
//!
//! The viewer fetches 256 px JPEG tiles from the IGN Spain WMTS
//! (`OI.OrthoimageCoverage`, tile matrix set `GoogleMapsCompatible`, EPSG:3857)
//! at run time. Everything here is free of the browser so it is tested
//! natively: Web Mercator, which WMTS tiles cover a terrain tile, the zoom per
//! drawn tile, the reprojection constants handed to the shader, the detection
//! of the French "no data" placeholder, the slot cache, the retry policy, and
//! the « Habillage » setting.

use std::collections::{HashMap, HashSet};

use crate::projection::LocalProjection;
use crate::quadtree::TileId;

/// WGS 84 semi-major axis, the sphere radius of spherical Web Mercator.
pub const EARTH_RADIUS_M: f64 = 6_378_137.0;
/// Half the extent of the Web Mercator square, metres.
pub const ORIGIN_SHIFT_M: f64 = 20_037_508.342_789_244;
/// WMTS tile edge, pixels.
pub const TILE_PX: u32 = 256;
/// Finest zoom requested (about 0.44 m per pixel at 42.6° N).
pub const MAX_ZOOM: u8 = 18;
/// Coarsest zoom requested.
pub const MIN_ZOOM: u8 = 9;
/// A terrain tile never needs more than this many WMTS tiles per side.
pub const MAX_GRID: u32 = 6;
/// Cells in the per-tile uniform (`MAX_GRID²`).
pub const MAX_CELLS: usize = (MAX_GRID * MAX_GRID) as usize;
/// A missing tile may borrow an ancestor up to this many zooms coarser.
pub const MAX_FALLBACK_DZ: u8 = 5;
/// Fade-in of a newly arrived photo, seconds.
pub const FADE_S: f32 = 0.3;
/// Zoom hysteresis, in zoom steps, on each side of the ideal zoom.
pub const ZOOM_HYSTERESIS: f64 = 0.35;
/// Share of the slot cache the wanted set may fill; the rest keeps what is
/// shown while a new zoom loads.
pub const WANTED_SHARE: f64 = 0.7;

pub const WMTS_ENDPOINT: &str = "https://www.ign.es/wmts/pnoa-ma";
pub const WMTS_LAYER: &str = "OI.OrthoimageCoverage";
pub const WMTS_MATRIX_SET: &str = "GoogleMapsCompatible";
/// Credit line shown while a photo is visible (CC BY 4.0 scne.es).
pub const ATTRIBUTION_PNOA: &str = "PNOA cedido por © Instituto Geográfico Nacional de España";
pub const HABILLAGE_STORAGE_KEY: &str = "pyren3d.habillage";

// ---------------------------------------------------------------------------
// Web Mercator and WMTS indices

/// One WMTS tile. Columns grow east, rows grow south.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WmtsKey {
    pub z: u8,
    pub col: u32,
    pub row: u32,
}

impl WmtsKey {
    pub fn new(z: u8, col: u32, row: u32) -> Self {
        Self { z, col, row }
    }

    /// The tile `dz` zooms coarser that contains this one.
    pub fn ancestor(self, dz: u8) -> Option<Self> {
        (dz <= self.z).then(|| Self::new(self.z - dz, self.col >> dz, self.row >> dz))
    }

    /// KVP `GetTile` URL (the RESTful encoding is refused by the server).
    pub fn url(self) -> String {
        format!(
            "{WMTS_ENDPOINT}?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER={WMTS_LAYER}&STYLE=default&FORMAT=image/jpeg&TILEMATRIXSET={WMTS_MATRIX_SET}&TILEMATRIX={}&TILEROW={}&TILECOL={}",
            self.z, self.row, self.col
        )
    }
}

impl std::fmt::Display for WmtsKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.z, self.col, self.row)
    }
}

/// Degrees to spherical Web Mercator metres (EPSG:3857).
pub fn lonlat_to_mercator(lon_deg: f64, lat_deg: f64) -> (f64, f64) {
    let x = EARTH_RADIUS_M * lon_deg.to_radians();
    let phi = lat_deg.to_radians();
    let y = EARTH_RADIUS_M * (std::f64::consts::FRAC_PI_4 + phi * 0.5).tan().ln();
    (x, y)
}

pub fn mercator_to_lonlat(x: f64, y: f64) -> (f64, f64) {
    let lon = (x / EARTH_RADIUS_M).to_degrees();
    let lat = (2.0 * (y / EARTH_RADIUS_M).exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees();
    (lon, lat)
}

fn world_px(z: u8) -> f64 {
    f64::from(TILE_PX) * 2f64.powi(i32::from(z))
}

/// Global pixel position at zoom `z`: x east from the antimeridian, y south
/// from the top of the Mercator square.
pub fn world_pixel(lon_deg: f64, lat_deg: f64, z: u8) -> (f64, f64) {
    let (mx, my) = lonlat_to_mercator(lon_deg, lat_deg);
    let scale = world_px(z) / (2.0 * ORIGIN_SHIFT_M);
    ((mx + ORIGIN_SHIFT_M) * scale, (ORIGIN_SHIFT_M - my) * scale)
}

pub fn tile_for_lonlat(lon_deg: f64, lat_deg: f64, z: u8) -> WmtsKey {
    let (px, py) = world_pixel(lon_deg, lat_deg, z);
    let last = (1u64 << z) - 1;
    let clamp = |v: f64| ((v / f64::from(TILE_PX)).floor().max(0.0) as u64).min(last) as u32;
    WmtsKey::new(z, clamp(px), clamp(py))
}

/// Mercator bounds `[min_x, min_y, max_x, max_y]` of a WMTS tile, metres.
pub fn tile_bounds(key: WmtsKey) -> [f64; 4] {
    let size = 2.0 * ORIGIN_SHIFT_M / 2f64.powi(i32::from(key.z));
    let min_x = -ORIGIN_SHIFT_M + f64::from(key.col) * size;
    let max_y = ORIGIN_SHIFT_M - f64::from(key.row) * size;
    [min_x, max_y - size, min_x + size, max_y]
}

/// Ground metres per WMTS pixel at zoom `z` and latitude `lat_deg`.
pub fn ground_resolution(z: u8, lat_deg: f64) -> f64 {
    2.0 * std::f64::consts::PI * EARTH_RADIUS_M * lat_deg.to_radians().cos() / world_px(z)
}

/// Continuous zoom whose ground resolution equals `target_m`. The smallest
/// integer zoom at least as fine as the target is its ceiling.
pub fn zoom_for_resolution(target_m: f64, lat_deg: f64) -> f64 {
    let equator = 2.0 * std::f64::consts::PI * EARTH_RADIUS_M * lat_deg.to_radians().cos()
        / f64::from(TILE_PX);
    (equator / target_m.max(1e-3)).log2()
}

/// Ground metres covered by one screen pixel at `distance_m`, looking at it.
pub fn screen_metres_per_pixel(distance_m: f64, fov_y_deg: f64, viewport_h_px: f64) -> f64 {
    distance_m.max(1.0) * 2.0 * (fov_y_deg.to_radians() * 0.5).tan() / viewport_h_px.max(1.0)
}

// ---------------------------------------------------------------------------
// Which WMTS tiles cover a terrain tile

/// A block of WMTS tiles at one zoom, `cols × rows` from `(col0, row0)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WmtsRange {
    pub z: u8,
    pub col0: u32,
    pub row0: u32,
    pub cols: u32,
    pub rows: u32,
}

impl WmtsRange {
    pub fn len(&self) -> usize {
        (self.cols * self.rows) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn fits_grid(&self) -> bool {
        self.cols <= MAX_GRID && self.rows <= MAX_GRID
    }

    /// Row-major keys, north-west first.
    pub fn keys(&self) -> impl Iterator<Item = WmtsKey> + '_ {
        (0..self.rows).flat_map(move |j| {
            (0..self.cols).map(move |i| WmtsKey::new(self.z, self.col0 + i, self.row0 + j))
        })
    }
}

/// A square of the local frame: south-west corner `(x0, z0)` (east, north)
/// and edge `size`, metres. Terrain tiles are such squares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalRect {
    pub x0: f64,
    pub z0: f64,
    pub size: f64,
}

/// WMTS tiles at zoom `z` covering `rect`, with a one-texel margin so the
/// bilinear and mipmapped reads never step outside.
pub fn range_for_rect(projection: &LocalProjection, rect: LocalRect, z: u8) -> WmtsRange {
    let corners = [
        (rect.x0, rect.z0),
        (rect.x0 + rect.size, rect.z0),
        (rect.x0, rect.z0 + rect.size),
        (rect.x0 + rect.size, rect.z0 + rect.size),
    ];
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (x, y) in corners {
        let (lon, lat) = projection.to_wgs84(x, y);
        let (px, py) = world_pixel(lon, lat, z);
        min = (min.0.min(px), min.1.min(py));
        max = (max.0.max(px), max.1.max(py));
    }
    let tile = f64::from(TILE_PX);
    let last = ((1u64 << z) - 1) as f64;
    let index = |v: f64| (v / tile).floor().clamp(0.0, last) as u32;
    let col0 = index(min.0 - 1.0);
    let col1 = index(max.0 + 1.0);
    let row0 = index(min.1 - 1.0);
    let row1 = index(max.1 + 1.0);
    WmtsRange {
        z,
        col0,
        row0,
        cols: col1 - col0 + 1,
        rows: row1 - row0 + 1,
    }
}

/// The finest zoom not above `z` whose covering grid fits `MAX_GRID²`.
pub fn fit_zoom(projection: &LocalProjection, rect: LocalRect, z: u8) -> WmtsRange {
    let mut z = z.clamp(MIN_ZOOM, MAX_ZOOM);
    loop {
        let range = range_for_rect(projection, rect, z);
        if range.fits_grid() || z == 0 {
            return range;
        }
        z -= 1;
    }
}

/// Integer zoom for a continuous one, keeping `previous` while the
/// continuous zoom stays within `ZOOM_HYSTERESIS` of the band it owns.
pub fn zoom_with_hysteresis(previous: Option<u8>, zoom_f: f64) -> u8 {
    let ideal = zoom_f
        .ceil()
        .clamp(f64::from(MIN_ZOOM), f64::from(MAX_ZOOM)) as u8;
    match previous {
        Some(p) => {
            let p_f = f64::from(p);
            // `ceil(zoom_f) == p` on (p - 1, p]; widen that band both ways.
            let low = if p == MIN_ZOOM {
                f64::NEG_INFINITY
            } else {
                p_f - 1.0 - ZOOM_HYSTERESIS
            };
            let high = if p == MAX_ZOOM {
                f64::INFINITY
            } else {
                p_f + ZOOM_HYSTERESIS
            };
            if zoom_f > low && zoom_f <= high {
                p
            } else {
                ideal
            }
        }
        None => ideal,
    }
}

/// One drawn terrain tile, as the ortho planner sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainTileView {
    pub id: TileId,
    pub rect: LocalRect,
    /// Mesh spacing of the tile's level, metres.
    pub mesh_spacing_m: f64,
    /// Camera to the nearest point of the tile's box, metres.
    pub distance_m: f64,
    /// Inside the view frustum. Hidden tiles keep what is loaded but fetch
    /// nothing.
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanParams {
    pub viewport_h_px: f64,
    pub fov_y_deg: f64,
    /// Slots of the texture cache.
    pub capacity: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TilePlan {
    pub id: TileId,
    /// Zoom before the budget bias and the grid cap, remembered for hysteresis.
    pub zoom: u8,
    pub range: WmtsRange,
    pub visible: bool,
    pub distance_m: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FramePlan {
    pub tiles: Vec<TilePlan>,
    /// Zooms removed from every tile to fit the cache.
    pub bias: u8,
    /// WMTS tiles of the visible terrain tiles, most urgent first.
    pub wanted: Vec<WmtsKey>,
}

/// Distance from `camera` (east, up, north) to the box of a terrain tile.
pub fn distance_to_tile(camera: [f64; 3], rect: LocalRect, elevation: (f64, f64)) -> f64 {
    let gap = |v: f64, lo: f64, hi: f64| {
        if v < lo {
            lo - v
        } else if v > hi {
            v - hi
        } else {
            0.0
        }
    };
    let dx = gap(camera[0], rect.x0, rect.x0 + rect.size);
    let dz = gap(camera[2], rect.z0, rect.z0 + rect.size);
    let dy = gap(camera[1], elevation.0, elevation.1);
    (dx * dx + dy * dy + dz * dz).sqrt().max(1.0)
}

/// The unbiased zoom of one tile: texels no larger than its mesh spacing nor
/// than a screen pixel at its distance.
pub fn desired_zoom_f(tile: &TerrainTileView, lat_deg: f64, params: &PlanParams) -> f64 {
    let screen = screen_metres_per_pixel(tile.distance_m, params.fov_y_deg, params.viewport_h_px);
    zoom_for_resolution(tile.mesh_spacing_m.min(screen), lat_deg)
}

/// Zoom and WMTS grid of every drawn terrain tile, and the fetch list.
pub fn plan_frame(
    projection: &LocalProjection,
    tiles: &[TerrainTileView],
    params: &PlanParams,
    previous: &dyn Fn(TileId) -> Option<u8>,
) -> FramePlan {
    let lat = projection.center_lat_deg;
    let zooms: Vec<u8> = tiles
        .iter()
        .map(|t| zoom_with_hysteresis(previous(t.id), desired_zoom_f(t, lat, params)))
        .collect();
    let budget = ((params.capacity as f64) * WANTED_SHARE).floor().max(1.0) as usize;
    let mut bias = 0u8;
    loop {
        let plans: Vec<TilePlan> = tiles
            .iter()
            .zip(&zooms)
            .map(|(t, &zoom)| {
                let biased = zoom.saturating_sub(bias).max(MIN_ZOOM);
                TilePlan {
                    id: t.id,
                    zoom,
                    range: fit_zoom(projection, t.rect, biased),
                    visible: t.visible,
                    distance_m: t.distance_m,
                }
            })
            .collect();
        let mut order: Vec<&TilePlan> = plans.iter().filter(|p| p.visible).collect();
        order.sort_by(|a, b| a.distance_m.total_cmp(&b.distance_m));
        let mut seen = HashSet::new();
        let mut wanted = Vec::new();
        for plan in order {
            for key in plan.range.keys() {
                if seen.insert(key) {
                    wanted.push(key);
                }
            }
        }
        if wanted.len() <= budget || bias >= MAX_ZOOM - MIN_ZOOM {
            return FramePlan {
                tiles: plans,
                bias,
                wanted,
            };
        }
        bias += 1;
    }
}

/// True unless all eight corners of the box fall outside one clip plane.
/// `view_proj` is column-major (glam `to_cols_array_2d`), depth in `[0, 1]`.
pub fn box_in_frustum(view_proj: &[[f32; 4]; 4], min: [f32; 3], max: [f32; 3]) -> bool {
    let mut outside = [true; 6];
    for i in 0..8 {
        let p = [
            if i & 1 == 0 { min[0] } else { max[0] },
            if i & 2 == 0 { min[1] } else { max[1] },
            if i & 4 == 0 { min[2] } else { max[2] },
        ];
        let mut clip = [0.0f32; 4];
        for (row, value) in clip.iter_mut().enumerate() {
            *value = view_proj[0][row] * p[0]
                + view_proj[1][row] * p[1]
                + view_proj[2][row] * p[2]
                + view_proj[3][row];
        }
        let [x, y, z, w] = clip;
        let tests = [x < -w, x > w, y < -w, y > w, z < 0.0, z > w];
        for (flag, out) in outside.iter_mut().zip(tests) {
            *flag &= out;
        }
    }
    !outside.iter().any(|&o| o)
}

// ---------------------------------------------------------------------------
// Shader constants for one terrain tile

/// Uniform of one drawn terrain tile (`OrthoTile` in `shader.wgsl`).
///
/// The fragment shader maps the world position to a WMTS pixel relative to
/// the grid's north-west corner: `x' = ref.x + dx·sx`, and
/// `y' = ref.y + dz·(c1 + dz·(c2 + dz·c3))`, the Taylor expansion of the
/// Mercator ordinate around the tile's south-west corner. Only small deltas
/// reach f32; the large Mercator numbers stay on the CPU in f64.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct OrthoTileUniform {
    /// sx (pixels per metre east), c1, c2, c3.
    pub proj: [f32; 4],
    /// Reference world x, z (the tile's south-west corner) and its pixel
    /// position relative to the grid's north-west corner.
    pub origin: [f32; 4],
    /// cols, rows, zoom, 1 when enabled.
    pub grid: [f32; 4],
    /// Per cell: texture layer (-1 none), dz, source tile origin x, y in
    /// grid pixels.
    pub primary: [[f32; 4]; MAX_CELLS],
    /// Shown under `primary` while it fades in.
    pub fallback: [[f32; 4]; MAX_CELLS],
    /// Fade start of `primary`, seconds on the frame clock, four per vec4.
    pub fade: [[f32; 4]; MAX_CELLS / 4],
}

impl OrthoTileUniform {
    /// No photo: the shader keeps the relief shading.
    pub fn disabled() -> Self {
        let mut u: Self = bytemuck::Zeroable::zeroed();
        for cell in u.primary.iter_mut().chain(u.fallback.iter_mut()) {
            cell[0] = -1.0;
        }
        u
    }
}

/// `proj` and `origin` of the uniform, computed in f64.
pub fn reprojection(
    projection: &LocalProjection,
    reference: (f64, f64),
    range: WmtsRange,
) -> ([f32; 4], [f32; 4]) {
    let (lon0, lat0) = projection.to_wgs84(reference.0, reference.1);
    let (px0, py0) = world_pixel(lon0, lat0, range.z);
    let w = world_px(range.z);
    let sx = w / (360.0 * projection.meters_per_deg_lon);
    let k = std::f64::consts::PI / 180.0 / projection.meters_per_deg_lat;
    let phi = lat0.to_radians();
    let s = 1.0 / phi.cos();
    let t = phi.tan();
    let a = w / (2.0 * std::f64::consts::PI);
    let c1 = -a * s * k;
    let c2 = -a * 0.5 * s * t * k * k;
    let c3 = -a * s * (1.0 + 2.0 * t * t) / 6.0 * k * k * k;
    let tile = f64::from(TILE_PX);
    (
        [sx as f32, c1 as f32, c2 as f32, c3 as f32],
        [
            reference.0 as f32,
            reference.1 as f32,
            (px0 - f64::from(range.col0) * tile) as f32,
            (py0 - f64::from(range.row0) * tile) as f32,
        ],
    )
}

/// The shader's mapping, in f32, for tests and for picking.
pub fn shader_pixel(uniform: &OrthoTileUniform, x: f32, z: f32) -> (f32, f32) {
    let dx = x - uniform.origin[0];
    let dz = z - uniform.origin[1];
    let [sx, c1, c2, c3] = uniform.proj;
    (
        uniform.origin[2] + dx * sx,
        uniform.origin[3] + dz * (c1 + dz * (c2 + dz * c3)),
    )
}

/// A loaded WMTS tile drawn in a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellSource {
    pub key: WmtsKey,
    pub layer: u32,
    /// Zooms coarser than the grid (0: the cell's own tile).
    pub dz: u8,
    pub arrived_s: f32,
}

/// What a cell shows: the best loaded tile, and while that one fades in,
/// the coarser one it fades over.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct CellBinding {
    pub primary: Option<CellSource>,
    pub fallback: Option<CellSource>,
}

/// Picks the tile drawn in a cell. `loaded` returns the layer and the
/// arrival time of a loaded tile.
pub fn resolve_cell(
    key: WmtsKey,
    loaded: &dyn Fn(WmtsKey) -> Option<(u32, f32)>,
    now_s: f32,
) -> CellBinding {
    let source = |dz: u8| -> Option<CellSource> {
        let k = key.ancestor(dz)?;
        loaded(k).map(|(layer, arrived_s)| CellSource {
            key: k,
            layer,
            dz,
            arrived_s,
        })
    };
    let fading = |s: &CellSource| {
        let age = now_s - s.arrived_s;
        (0.0..FADE_S).contains(&age)
    };
    let Some((primary, from)) = (0..=MAX_FALLBACK_DZ).find_map(|dz| source(dz).map(|s| (s, dz)))
    else {
        return CellBinding::default();
    };
    let fallback = if fading(&primary) {
        (from + 1..=MAX_FALLBACK_DZ).find_map(source)
    } else {
        None
    };
    CellBinding {
        primary: Some(primary),
        fallback,
    }
}

fn encode_source(range: WmtsRange, source: Option<CellSource>) -> [f32; 4] {
    match source {
        Some(s) => {
            let tile = i64::from(TILE_PX);
            let ox = (i64::from(s.key.col) << s.dz) - i64::from(range.col0);
            let oy = (i64::from(s.key.row) << s.dz) - i64::from(range.row0);
            [
                s.layer as f32,
                f32::from(s.dz),
                (ox * tile) as f32,
                (oy * tile) as f32,
            ]
        }
        None => [-1.0, 0.0, 0.0, 0.0],
    }
}

/// The uniform of one terrain tile given its grid and cell bindings
/// (row-major, as `WmtsRange::keys`).
pub fn tile_uniform(
    projection: &LocalProjection,
    reference: (f64, f64),
    range: WmtsRange,
    cells: &[CellBinding],
) -> OrthoTileUniform {
    let mut u = OrthoTileUniform::disabled();
    if !range.fits_grid() {
        return u;
    }
    let (proj, origin) = reprojection(projection, reference, range);
    u.proj = proj;
    u.origin = origin;
    let any = cells.iter().any(|c| c.primary.is_some());
    u.grid = [
        range.cols as f32,
        range.rows as f32,
        f32::from(range.z),
        if any { 1.0 } else { 0.0 },
    ];
    for (index, cell) in cells.iter().take(MAX_CELLS).enumerate() {
        u.primary[index] = encode_source(range, cell.primary);
        u.fallback[index] = encode_source(range, cell.fallback);
        u.fade[index / 4][index % 4] = cell.primary.map_or(0.0, |s| s.arrived_s);
    }
    u
}

// ---------------------------------------------------------------------------
// French "no data" placeholder

/// Detection block edge, pixels.
pub const BLOCK_PX: usize = 4;
/// Photo coverage ramps from 0 to 1 over this many pixels from no-data.
pub const FEATHER_PX: f32 = 16.0;
/// A connected group of placeholder blocks smaller than this is a meadow,
/// a lake or scree, not the placeholder.
pub const MIN_COMPONENT_BLOCKS: usize = 64;
/// Same, for a group touching the tile edge (it may continue next door).
pub const MIN_EDGE_COMPONENT_BLOCKS: usize = 32;
/// The placeholder is flatter than any real surface: the mean per-channel
/// std of a kept group's blocks stays under this (0.0–0.9 on the probes,
/// 1.4–1.5 on the false positives of meadows).
pub const MAX_COMPONENT_STD: f32 = 1.1;
/// Photo islands enclosed by no data and smaller than this are no data too.
pub const MAX_HOLE_BLOCKS: usize = 256;

/// Outcome of the detection on one tile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CoverageReport {
    pub blocks: usize,
    /// Blocks passing the colour rule before the size filter.
    pub candidate_blocks: usize,
    /// Blocks finally treated as no data (after closing and the dark line).
    pub nodata_blocks: usize,
    /// Mean coverage, 0..1.
    pub mean_coverage: f32,
    /// Some pixel carries photo.
    pub has_photo: bool,
}

#[derive(Clone, Copy, Default)]
struct BlockStat {
    mean: [f32; 3],
    std: f32,
    flat: bool,
    dark_share: f32,
}

fn block_stats(rgba: &[u8], width: usize, bw: usize, bh: usize) -> Vec<BlockStat> {
    let mut stats = vec![BlockStat::default(); bw * bh];
    let n = (BLOCK_PX * BLOCK_PX) as f32;
    for by in 0..bh {
        for bx in 0..bw {
            let mut sum = [0f32; 3];
            let mut sq = [0f32; 3];
            let mut dark = 0u32;
            for y in 0..BLOCK_PX {
                let row = (by * BLOCK_PX + y) * width + bx * BLOCK_PX;
                for x in 0..BLOCK_PX {
                    let p = &rgba[(row + x) * 4..(row + x) * 4 + 3];
                    for c in 0..3 {
                        let v = f32::from(p[c]);
                        sum[c] += v;
                        sq[c] += v * v;
                    }
                    if p[0].max(p[1]).max(p[2]) < 32 {
                        dark += 1;
                    }
                }
            }
            let mean = sum.map(|s| s / n);
            let mut std_sum = 0.0;
            for c in 0..3 {
                std_sum += (sq[c] / n - mean[c] * mean[c]).max(0.0).sqrt();
            }
            stats[by * bw + bx] = BlockStat {
                mean,
                std: std_sum / 3.0,
                flat: std_sum / 3.0 < 2.0,
                dark_share: dark as f32 / n,
            };
        }
    }
    stats
}

/// Colour rule of one block: flat olive or khaki, not too bright.
fn placeholder_colour(s: &BlockStat) -> bool {
    let [r, g, b] = s.mean;
    let green_blue = g - b;
    s.flat && (20.0..=60.0).contains(&green_blue) && (r + g + b) / 3.0 < 175.0
}

/// Detects the placeholder in a decoded RGBA tile and writes the photo
/// coverage into the alpha channel: 255 photo, 0 no data, feathered between.
///
/// 1. 4×4 blocks that are flat (mean channel std < 2) and olive
///    (20 ≤ G−B ≤ 60, luminance < 175) are candidates.
/// 2. Only large connected groups of candidates are kept: real imagery has
///    small flat olive speckles on meadows, lakes and scree. A kept group
///    must also be flatter on average than any real surface.
/// 3. The kept mask is dilated by one block (the faint grid and the edges
///    between rectangles of the placeholder are not flat) and grown over the
///    black border line drawn along it.
/// 4. Coverage ramps over `FEATHER_PX` from the mask, on the photo side.
pub fn detect_coverage(rgba: &mut [u8], width: usize, height: usize) -> CoverageReport {
    let bw = width / BLOCK_PX;
    let bh = height / BLOCK_PX;
    if bw == 0 || bh == 0 || rgba.len() < width * height * 4 {
        return CoverageReport::default();
    }
    let stats = block_stats(rgba, width, bw, bh);
    let candidate: Vec<bool> = stats.iter().map(placeholder_colour).collect();
    let candidate_blocks = candidate.iter().filter(|&&c| c).count();
    let mut mask = vec![false; bw * bh];
    if candidate_blocks >= MIN_EDGE_COMPONENT_BLOCKS {
        keep_large_components(&candidate, &stats, bw, bh, &mut mask);
    }
    let nodata_seed = mask.iter().any(|&m| m);
    if nodata_seed {
        mask = dilate(&mask, bw, bh);
        fill_small_holes(&mut mask, bw, bh);
        // The black border line next to the placeholder, a few blocks thick.
        for _ in 0..3 {
            let grown = dilate(&mask, bw, bh);
            let mut changed = false;
            for i in 0..mask.len() {
                if grown[i] && !mask[i] && stats[i].dark_share >= 0.25 {
                    mask[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
    let nodata_blocks = mask.iter().filter(|&&m| m).count();
    let mut report = CoverageReport {
        blocks: bw * bh,
        candidate_blocks,
        nodata_blocks,
        mean_coverage: 1.0,
        has_photo: true,
    };
    write_coverage(rgba, width, height, &mask, &mut report);
    report
}

/// Writes the coverage of a block mask (`true`: no data) into the alpha
/// channel: 0 inside the mask, a ramp over `FEATHER_PX` on the photo side,
/// 255 beyond. Fills `mean_coverage` and `has_photo`.
pub(crate) fn write_coverage(
    rgba: &mut [u8],
    width: usize,
    height: usize,
    mask: &[bool],
    report: &mut CoverageReport,
) {
    let bw = width / BLOCK_PX;
    let bh = height / BLOCK_PX;
    report.mean_coverage = 1.0;
    report.has_photo = true;
    if !mask.iter().any(|&m| m) {
        for px in rgba.chunks_exact_mut(4).take(width * height) {
            px[3] = 255;
        }
        return;
    }
    // Block-level coverage: distance from the mask, in pixels, as a ramp.
    let distance = chamfer_distance(mask, bw, bh);
    let coverage: Vec<f32> = distance
        .iter()
        .map(|&d| ((d * BLOCK_PX as f32 - 0.5 * BLOCK_PX as f32) / FEATHER_PX).clamp(0.0, 1.0))
        .collect();
    let mut total = 0.0f64;
    let mut any = false;
    for y in 0..height {
        let fy = ((y as f32 + 0.5) / BLOCK_PX as f32 - 0.5).clamp(0.0, (bh - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(bh - 1);
        let ty = fy - y0 as f32;
        for x in 0..width {
            let fx = ((x as f32 + 0.5) / BLOCK_PX as f32 - 0.5).clamp(0.0, (bw - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(bw - 1);
            let tx = fx - x0 as f32;
            let c = |bx: usize, by: usize| coverage[by * bw + bx];
            let top = c(x0, y0) + (c(x1, y0) - c(x0, y0)) * tx;
            let bottom = c(x0, y1) + (c(x1, y1) - c(x0, y1)) * tx;
            let value = top + (bottom - top) * ty;
            // A pixel inside a no-data block is never photo.
            let inside = mask[(y / BLOCK_PX).min(bh - 1) * bw + (x / BLOCK_PX).min(bw - 1)];
            let alpha = if inside {
                0
            } else {
                (value * 255.0).round() as u8
            };
            any |= alpha > 0;
            total += f64::from(alpha);
            rgba[(y * width + x) * 4 + 3] = alpha;
        }
    }
    report.mean_coverage = (total / (255.0 * (width * height) as f64)) as f32;
    report.has_photo = any;
}

/// Connected groups (4-neighbours) of `set`, with whether each touches the
/// tile edge.
pub(crate) fn components(set: &[bool], bw: usize, bh: usize) -> Vec<(Vec<usize>, bool)> {
    let mut seen = vec![false; set.len()];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for start in 0..set.len() {
        if !set[start] || seen[start] {
            continue;
        }
        let mut members = Vec::new();
        let mut touches_edge = false;
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            members.push(i);
            let (x, y) = (i % bw, i / bw);
            touches_edge |= x == 0 || y == 0 || x == bw - 1 || y == bh - 1;
            let mut visit = |j: usize| {
                if set[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < bw {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - bw);
            }
            if y + 1 < bh {
                visit(i + bw);
            }
        }
        out.push((members, touches_edge));
    }
    out
}

fn keep_large_components(
    candidate: &[bool],
    stats: &[BlockStat],
    bw: usize,
    bh: usize,
    mask: &mut [bool],
) {
    for (members, touches_edge) in components(candidate, bw, bh) {
        let min = if touches_edge {
            MIN_EDGE_COMPONENT_BLOCKS
        } else {
            MIN_COMPONENT_BLOCKS
        };
        if members.len() < min {
            continue;
        }
        let mean_std = members.iter().map(|&i| stats[i].std).sum::<f32>() / members.len() as f32;
        if mean_std < MAX_COMPONENT_STD {
            for &i in &members {
                mask[i] = true;
            }
        }
    }
}

fn fill_small_holes(mask: &mut [bool], bw: usize, bh: usize) {
    let open: Vec<bool> = mask.iter().map(|&m| !m).collect();
    for (members, touches_edge) in components(&open, bw, bh) {
        if !touches_edge && members.len() < MAX_HOLE_BLOCKS {
            for i in members {
                mask[i] = true;
            }
        }
    }
}

pub(crate) fn dilate(mask: &[bool], bw: usize, bh: usize) -> Vec<bool> {
    let mut out = mask.to_vec();
    for y in 0..bh {
        for x in 0..bw {
            if mask[y * bw + x] {
                continue;
            }
            let y_lo = y.saturating_sub(1);
            let y_hi = (y + 1).min(bh - 1);
            let x_lo = x.saturating_sub(1);
            let x_hi = (x + 1).min(bw - 1);
            'scan: for ny in y_lo..=y_hi {
                for nx in x_lo..=x_hi {
                    if mask[ny * bw + nx] {
                        out[y * bw + x] = true;
                        break 'scan;
                    }
                }
            }
        }
    }
    out
}

/// Distance in blocks to the nearest masked block (0 inside), two-pass
/// chamfer with weights 1 and √2.
fn chamfer_distance(mask: &[bool], bw: usize, bh: usize) -> Vec<f32> {
    const DIAG: f32 = std::f32::consts::SQRT_2;
    let big = (bw + bh) as f32 * 2.0;
    let mut d: Vec<f32> = mask.iter().map(|&m| if m { 0.0 } else { big }).collect();
    for y in 0..bh {
        for x in 0..bw {
            let i = y * bw + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + 1.0);
            }
            if y > 0 {
                v = v.min(d[i - bw] + 1.0);
                if x > 0 {
                    v = v.min(d[i - bw - 1] + DIAG);
                }
                if x + 1 < bw {
                    v = v.min(d[i - bw + 1] + DIAG);
                }
            }
            d[i] = v;
        }
    }
    for y in (0..bh).rev() {
        for x in (0..bw).rev() {
            let i = y * bw + x;
            let mut v = d[i];
            if x + 1 < bw {
                v = v.min(d[i + 1] + 1.0);
            }
            if y + 1 < bh {
                v = v.min(d[i + bw] + 1.0);
                if x + 1 < bw {
                    v = v.min(d[i + bw + 1] + DIAG);
                }
                if x > 0 {
                    v = v.min(d[i + bw - 1] + DIAG);
                }
            }
            d[i] = v;
        }
    }
    d
}

/// Half-size mip of an RGBA image. Colours are averaged with their coverage
/// as weight, so the olive of a no-data area never bleeds into the photo.
pub fn downsample_rgba(src: &[u8], width: usize, height: usize) -> (Vec<u8>, usize, usize) {
    let w = (width / 2).max(1);
    let h = (height / 2).max(1);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let mut rgb = [0u32; 3];
            let mut alpha = 0u32;
            let mut plain = [0u32; 3];
            let mut n = 0u32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(width - 1);
                    let sy = (y * 2 + dy).min(height - 1);
                    let p = &src[(sy * width + sx) * 4..(sy * width + sx) * 4 + 4];
                    let a = u32::from(p[3]);
                    for c in 0..3 {
                        rgb[c] += u32::from(p[c]) * a;
                        plain[c] += u32::from(p[c]);
                    }
                    alpha += a;
                    n += 1;
                }
            }
            let o = &mut out[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for c in 0..3 {
                o[c] = (rgb[c] + alpha / 2)
                    .checked_div(alpha)
                    .unwrap_or((plain[c] + n / 2) / n) as u8;
            }
            o[3] = ((alpha + n / 2) / n) as u8;
        }
    }
    (out, w, h)
}

/// Mip levels of a square tile down to 1×1.
pub fn mip_count(size: u32) -> u32 {
    32 - size.max(1).leading_zeros()
}

// ---------------------------------------------------------------------------
// Texture slots

/// One cached WMTS tile in a texture layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotEntry {
    pub layer: u32,
    pub last_used: u64,
    pub arrived_s: f32,
    pub has_photo: bool,
}

/// Least-recently-used texture layers under a byte budget and an entry cap.
#[derive(Clone, Debug)]
pub struct SlotCache {
    capacity: usize,
    bytes_per_slot: usize,
    entries: HashMap<WmtsKey, SlotEntry>,
    free: Vec<u32>,
    pub evictions: u64,
}

impl SlotCache {
    /// `layers` texture layers exist; the cache uses as many as the budget
    /// and the cap allow.
    pub fn new(
        layers: u32,
        bytes_per_slot: usize,
        budget_bytes: usize,
        max_entries: usize,
    ) -> Self {
        let by_budget = budget_bytes / bytes_per_slot.max(1);
        let capacity = (layers as usize).min(by_budget).min(max_entries);
        Self {
            capacity,
            bytes_per_slot,
            entries: HashMap::new(),
            free: (0..capacity as u32).rev().collect(),
            evictions: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.entries.len() * self.bytes_per_slot
    }

    pub fn get(&self, key: WmtsKey) -> Option<&SlotEntry> {
        self.entries.get(&key)
    }

    pub fn contains(&self, key: WmtsKey) -> bool {
        self.entries.contains_key(&key)
    }

    pub fn touch(&mut self, key: WmtsKey, frame: u64) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = entry.last_used.max(frame);
        }
    }

    /// A free layer, else the least recently used unpinned one. Returns the
    /// layer and the evicted key, or `None` when everything is pinned.
    pub fn allocate(
        &mut self,
        key: WmtsKey,
        frame: u64,
        arrived_s: f32,
        has_photo: bool,
        pinned: &dyn Fn(WmtsKey) -> bool,
    ) -> Option<(u32, Option<WmtsKey>)> {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = frame;
            entry.arrived_s = arrived_s;
            entry.has_photo = has_photo;
            return Some((entry.layer, None));
        }
        let (layer, evicted) = match self.free.pop() {
            Some(layer) => (layer, None),
            None => {
                let victim = self.eviction_candidate(pinned)?;
                let entry = self.entries.remove(&victim)?;
                self.evictions += 1;
                (entry.layer, Some(victim))
            }
        };
        self.entries.insert(
            key,
            SlotEntry {
                layer,
                last_used: frame,
                arrived_s,
                has_photo,
            },
        );
        Some((layer, evicted))
    }

    /// Next key to go: oldest `last_used`, then the coarsest-last key order.
    pub fn eviction_candidate(&self, pinned: &dyn Fn(WmtsKey) -> bool) -> Option<WmtsKey> {
        self.entries
            .iter()
            .filter(|(k, _)| !pinned(**k))
            .min_by(|(ka, a), (kb, b)| a.last_used.cmp(&b.last_used).then(ka.cmp(kb)))
            .map(|(k, _)| *k)
    }

    /// True when a new tile could get a layer now.
    pub fn has_room(&self, pinned: &dyn Fn(WmtsKey) -> bool) -> bool {
        !self.free.is_empty() || self.eviction_candidate(pinned).is_some()
    }

    pub fn keys(&self) -> impl Iterator<Item = &WmtsKey> {
        self.entries.keys()
    }
}

// ---------------------------------------------------------------------------
// Retries

/// Back-off after the 1st, 2nd and 3rd failure of a tile, milliseconds.
pub const RETRY_BACKOFF_MS: [f64; 3] = [2_000.0, 8_000.0, 30_000.0];
/// After that many failures a tile is left to the relief for this long.
pub const GIVE_UP_MS: f64 = 15.0 * 60_000.0;
/// So many failures in a row, with no success, pause every fetch.
pub const BREAKER_FAILURES: u32 = 8;
pub const BREAKER_PAUSE_MS: f64 = 60_000.0;

/// Failure bookkeeping: per-tile back-off and a breaker for a service that is
/// down, so a dead WMTS costs a bounded number of requests.
#[derive(Clone, Debug, Default)]
pub struct FetchHealth {
    failures: HashMap<WmtsKey, (u32, f64)>,
    consecutive: u32,
    paused_until_ms: f64,
}

impl FetchHealth {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn can_fetch(&self, key: WmtsKey, now_ms: f64) -> bool {
        if now_ms < self.paused_until_ms {
            return false;
        }
        self.failures
            .get(&key)
            .is_none_or(|&(_, retry_at)| now_ms >= retry_at)
    }

    pub fn paused(&self, now_ms: f64) -> bool {
        now_ms < self.paused_until_ms
    }

    pub fn record_failure(&mut self, key: WmtsKey, now_ms: f64) {
        let entry = self.failures.entry(key).or_insert((0, 0.0));
        entry.0 += 1;
        let wait = RETRY_BACKOFF_MS
            .get(entry.0 as usize - 1)
            .copied()
            .unwrap_or(GIVE_UP_MS);
        entry.1 = now_ms + wait;
        self.consecutive += 1;
        if self.consecutive >= BREAKER_FAILURES {
            self.paused_until_ms = now_ms + BREAKER_PAUSE_MS;
            self.consecutive = 0;
        }
    }

    pub fn record_success(&mut self, key: WmtsKey) {
        self.failures.remove(&key);
        self.consecutive = 0;
    }

    /// Tiles that failed at least once and are not loaded.
    pub fn failed(&self) -> usize {
        self.failures.len()
    }

    /// Tiles left to the relief (all retries spent).
    pub fn given_up(&self) -> usize {
        self.failures
            .values()
            .filter(|(count, _)| *count as usize > RETRY_BACKOFF_MS.len())
            .count()
    }
}

// ---------------------------------------------------------------------------
// « Habillage »

/// What dresses the terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habillage {
    /// Orthophoto wherever it exists.
    Photo,
    /// Share of photo over the relief shading, percent.
    Mix(u8),
    /// Stylised relief shading only.
    Relief,
}

/// Default dressing. The design spec leaves it open; maximum realism asked.
pub const DEFAULT_HABILLAGE: Habillage = Habillage::Photo;
/// Slider position when « Mélange » is picked without a stored share.
pub const DEFAULT_MIX_PERCENT: u8 = 50;

impl Habillage {
    /// Weight of the photo, 0..1.
    pub fn factor(self) -> f32 {
        match self {
            Habillage::Photo => 1.0,
            Habillage::Mix(p) => f32::from(p.min(100)) / 100.0,
            Habillage::Relief => 0.0,
        }
    }

    /// `photo`, `relief` or `mix:NN` for `localStorage`.
    pub fn stored_value(self) -> String {
        match self {
            Habillage::Photo => "photo".into(),
            Habillage::Relief => "relief".into(),
            Habillage::Mix(p) => format!("mix:{}", p.min(100)),
        }
    }

    /// Mode name: `photo`, `mix` or `relief`.
    pub fn mode(self) -> &'static str {
        match self {
            Habillage::Photo => "photo",
            Habillage::Mix(_) => "mix",
            Habillage::Relief => "relief",
        }
    }

    /// Parses a stored value or a hook argument. `mix` alone takes the
    /// default share.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        match value.as_str() {
            "photo" => Some(Habillage::Photo),
            "relief" => Some(Habillage::Relief),
            "mix" | "melange" | "mélange" => Some(Habillage::Mix(DEFAULT_MIX_PERCENT)),
            _ => {
                let share = value.strip_prefix("mix:")?.trim().parse::<f64>().ok()?;
                share
                    .is_finite()
                    .then(|| Habillage::Mix(share.round().clamp(0.0, 100.0) as u8))
            }
        }
    }

    /// From the hook `pyren3dSetHabillage(mode, mix?)`.
    pub fn from_hook(mode: &str, mix: Option<f64>) -> Option<Self> {
        match (Self::parse(mode)?, mix) {
            (Habillage::Mix(_), Some(share)) if share.is_finite() => {
                Some(Habillage::Mix(share.round().clamp(0.0, 100.0) as u8))
            }
            (h, _) => Some(h),
        }
    }
}

/// Stored choice, or the default.
pub fn initial_habillage(stored: Option<&str>) -> Habillage {
    stored
        .and_then(Habillage::parse)
        .unwrap_or(DEFAULT_HABILLAGE)
}

/// Moves `current` toward `target` at full scale per `duration_s`.
pub fn animate_factor(current: f32, target: f32, dt_s: f32, duration_s: f32) -> f32 {
    let step = if duration_s > 0.0 {
        dt_s / duration_s
    } else {
        1.0
    };
    if (target - current).abs() <= step {
        target
    } else {
        current + step * (target - current).signum()
    }
}

/// The credit shows while some photo is on screen.
pub fn pnoa_credit_visible(factor: f32, photo_on_screen: bool) -> bool {
    factor > 0.0 && photo_on_screen
}

/// Photo share from which summit labels take the wider 4 px halo.
pub const ORTHO_HALO_MIN_FACTOR: f32 = 0.25;

/// Labels sit on photos (4 px halo) rather than on the relief shading
/// (3 px halo): some photo is on screen and it weighs enough in the image.
pub fn ortho_label_halo(factor: f32, photo_on_screen: bool) -> bool {
    photo_on_screen && factor >= ORTHO_HALO_MIN_FACTOR
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maladeta() -> LocalProjection {
        LocalProjection::local_equirectangular(0.615, 42.64)
    }

    const ROOT: f64 = 18_863.54;

    fn rect_of(level: u32, x: u32, y: u32) -> LocalRect {
        let size = ROOT / 2f64.powi(level as i32);
        LocalRect {
            x0: -ROOT * 0.5 + f64::from(x) * size,
            z0: -ROOT * 0.5 + f64::from(y) * size,
            size,
        }
    }

    #[test]
    fn mercator_known_values_and_round_trip() {
        let (x, y) = lonlat_to_mercator(0.0, 0.0);
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9);
        // Longitude 0 is x 0 at any latitude; latitude 0 is y 0 at any longitude.
        assert!(lonlat_to_mercator(0.0, 42.64).0.abs() < 1e-9);
        assert!(lonlat_to_mercator(0.6567, 0.0).1.abs() < 1e-9);
        assert!(lonlat_to_mercator(0.6567, 42.6311).1 > 0.0);
        let (x, _) = lonlat_to_mercator(180.0, 0.0);
        assert!((x - ORIGIN_SHIFT_M).abs() < 1e-6);
        let (_, y) = lonlat_to_mercator(0.0, 85.051_128_779_806_59);
        assert!((y - ORIGIN_SHIFT_M).abs() < 1e-3);
        for (lon, lat) in [(0.6567, 42.6311), (-3.7, 40.4), (12.0, -33.0)] {
            let (x, y) = lonlat_to_mercator(lon, lat);
            let (lon2, lat2) = mercator_to_lonlat(x, y);
            assert!((lon - lon2).abs() < 1e-10 && (lat - lat2).abs() < 1e-10);
        }
    }

    #[test]
    fn wmts_indices_of_known_summits() {
        assert_eq!(
            tile_for_lonlat(0.6567, 42.6311, 16),
            WmtsKey::new(16, 32887, 24172)
        );
        assert_eq!(
            tile_for_lonlat(0.6567, 42.6311, 17),
            WmtsKey::new(17, 65775, 48345)
        );
        assert_eq!(
            tile_for_lonlat(0.6567, 42.6311, 18),
            WmtsKey::new(18, 131550, 96690)
        );
        assert_eq!(
            tile_for_lonlat(0.6355, 42.7045, 16),
            WmtsKey::new(16, 32883, 24154)
        );
        assert_eq!(tile_for_lonlat(0.0, 0.0, 0), WmtsKey::new(0, 0, 0));
    }

    #[test]
    fn tile_bounds_contain_the_point_and_rows_grow_south() {
        let key = tile_for_lonlat(0.6567, 42.6311, 17);
        let [min_x, min_y, max_x, max_y] = tile_bounds(key);
        let (x, y) = lonlat_to_mercator(0.6567, 42.6311);
        assert!(min_x <= x && x < max_x && min_y < y && y <= max_y);
        let south = tile_bounds(WmtsKey::new(17, key.col, key.row + 1));
        assert!((south[3] - min_y).abs() < 1e-6);
        let tl = tile_bounds(WmtsKey::new(0, 0, 0));
        assert!((tl[0] + ORIGIN_SHIFT_M).abs() < 1e-6 && (tl[3] - ORIGIN_SHIFT_M).abs() < 1e-6);
    }

    #[test]
    fn ground_resolution_at_the_maladeta() {
        for (z, expected) in [(14, 7.03), (15, 3.51), (16, 1.76), (17, 0.88), (18, 0.44)] {
            let r = ground_resolution(z, 42.64);
            assert!((r - expected).abs() < 0.01 * expected.max(1.0), "z{z}: {r}");
        }
        assert!((zoom_for_resolution(ground_resolution(16, 42.64), 42.64) - 16.0).abs() < 1e-9);
    }

    #[test]
    fn url_uses_kvp_with_row_and_col() {
        let url = WmtsKey::new(16, 32887, 24172).url();
        assert!(url.starts_with("https://www.ign.es/wmts/pnoa-ma?SERVICE=WMTS&REQUEST=GetTile"));
        assert!(url.contains("LAYER=OI.OrthoimageCoverage"));
        assert!(url.contains("FORMAT=image/jpeg"));
        assert!(url.contains("TILEMATRIXSET=GoogleMapsCompatible"));
        assert!(url.ends_with("TILEMATRIX=16&TILEROW=24172&TILECOL=32887"));
    }

    #[test]
    fn range_covers_every_point_of_the_terrain_tile_with_a_margin() {
        let p = maladeta();
        let rect = rect_of(5, 17, 20);
        for z in [14u8, 16, 18] {
            let range = range_for_rect(&p, rect, z);
            for i in 0..=8 {
                for j in 0..=8 {
                    let x = rect.x0 + rect.size * f64::from(i) / 8.0;
                    let y = rect.z0 + rect.size * f64::from(j) / 8.0;
                    let (lon, lat) = p.to_wgs84(x, y);
                    let (px, py) = world_pixel(lon, lat, z);
                    let t = f64::from(TILE_PX);
                    assert!(px - 1.0 >= f64::from(range.col0) * t);
                    assert!(px + 1.0 < f64::from(range.col0 + range.cols) * t);
                    assert!(py - 1.0 >= f64::from(range.row0) * t);
                    assert!(py + 1.0 < f64::from(range.row0 + range.rows) * t);
                }
            }
        }
        // A 589 m tile at z18 (113 m per WMTS tile) needs 6 or 7 per side.
        let r18 = range_for_rect(&p, rect, 18);
        assert!((5..=7).contains(&r18.cols), "{r18:?}");
        assert_eq!(range_for_rect(&p, rect, 18).keys().count(), r18.len());
    }

    #[test]
    fn grid_cap_lowers_the_zoom() {
        let p = maladeta();
        // The root tile (18.9 km) at z18 would need ~170 tiles per side.
        let root = rect_of(0, 0, 0);
        let fitted = fit_zoom(&p, root, 18);
        assert!(fitted.fits_grid());
        assert!(fitted.z <= 13, "{fitted:?}");
        assert!(!range_for_rect(&p, root, fitted.z + 1).fits_grid());
        // A level-6 tile (295 m) fits at z18.
        let fine = fit_zoom(&p, rect_of(6, 30, 30), 18);
        assert_eq!(fine.z, 18);
        assert!(fine.cols <= 4 && fine.rows <= 4);
        // Never above z18.
        assert_eq!(fit_zoom(&p, rect_of(6, 30, 30), 21).z, MAX_ZOOM);
    }

    fn view(level: u32, distance_m: f64) -> TerrainTileView {
        let rect = rect_of(level, 0, 0);
        TerrainTileView {
            id: TileId { level, x: 0, y: 0 },
            rect,
            mesh_spacing_m: rect.size / 64.0,
            distance_m,
            visible: true,
        }
    }

    #[test]
    fn zoom_follows_screen_size_and_mesh_spacing() {
        let params = PlanParams {
            viewport_h_px: 1080.0,
            fov_y_deg: 55.0,
            capacity: 1000,
        };
        let z_at = |level: u32, d: f64| {
            zoom_with_hysteresis(None, desired_zoom_f(&view(level, d), 42.64, &params))
        };
        // 1 km away: ~0.97 m per screen pixel → z17 (0.88 m).
        assert_eq!(z_at(6, 1_000.0), 17);
        // 300 m: finer than z18, capped.
        assert_eq!(z_at(6, 300.0), 18);
        // 15 km: ~14.6 m per pixel → z13 (14 m).
        assert_eq!(z_at(3, 15_000.0), 13);
        // Mesh spacing limits it too: level 0 spacing (295 m) at 400 km,
        // where a screen pixel is ~385 m → z9 (225 m).
        assert_eq!(z_at(0, 400_000.0), 9);
        // A bigger screen asks for a finer zoom.
        let big = PlanParams {
            viewport_h_px: 2160.0,
            ..params
        };
        let z_big = zoom_with_hysteresis(None, desired_zoom_f(&view(6, 2_000.0), 42.64, &big));
        assert_eq!(z_big, z_at(6, 2_000.0) + 1);
    }

    #[test]
    fn hysteresis_keeps_the_zoom_near_band_edges() {
        assert_eq!(zoom_with_hysteresis(None, 15.01), 16);
        assert_eq!(zoom_with_hysteresis(None, 15.0), 15);
        // Holding 16: small moves either side keep it.
        assert_eq!(zoom_with_hysteresis(Some(16), 16.2), 16);
        assert_eq!(zoom_with_hysteresis(Some(16), 14.8), 16);
        // Large moves switch.
        assert_eq!(zoom_with_hysteresis(Some(16), 16.5), 17);
        assert_eq!(zoom_with_hysteresis(Some(16), 14.5), 15);
        // Bounds.
        assert_eq!(zoom_with_hysteresis(Some(18), 25.0), 18);
        assert_eq!(zoom_with_hysteresis(None, 2.0), MIN_ZOOM);
    }

    #[test]
    fn plan_never_needs_hundreds_of_tiles_for_a_far_coarse_tile() {
        let p = maladeta();
        let params = PlanParams {
            viewport_h_px: 1080.0,
            fov_y_deg: 55.0,
            capacity: 200,
        };
        // Camera right above the root tile: wants z18 but the grid caps it.
        let plan = plan_frame(&p, &[view(0, 5.0)], &params, &|_| None);
        assert!(plan.tiles[0].range.fits_grid());
        assert!(plan.wanted.len() <= MAX_CELLS);
        assert_eq!(plan.tiles[0].zoom, 18);
    }

    #[test]
    fn plan_biases_zooms_to_fit_the_cache_and_skips_hidden_tiles() {
        let p = maladeta();
        let params = PlanParams {
            viewport_h_px: 1080.0,
            fov_y_deg: 55.0,
            capacity: 20,
        };
        let mut tiles = Vec::new();
        for x in 0..4 {
            let rect = rect_of(5, x, 0);
            tiles.push(TerrainTileView {
                id: TileId { level: 5, x, y: 0 },
                rect,
                mesh_spacing_m: rect.size / 64.0,
                distance_m: 300.0,
                visible: x != 3,
            });
        }
        let plan = plan_frame(&p, &tiles, &params, &|_| None);
        assert!(plan.bias > 0);
        assert!(plan.wanted.len() <= 14, "{}", plan.wanted.len());
        // The hidden tile still gets a grid but nothing is fetched for it.
        let hidden: HashSet<WmtsKey> = plan.tiles[3].range.keys().collect();
        let visible: HashSet<WmtsKey> = plan.tiles[..3]
            .iter()
            .flat_map(|t| t.range.keys())
            .collect();
        for key in hidden.difference(&visible) {
            assert!(!plan.wanted.contains(key));
        }
        // Nearest first.
        let near = plan_frame(
            &p,
            &[
                TerrainTileView {
                    distance_m: 5_000.0,
                    ..tiles[0]
                },
                TerrainTileView {
                    distance_m: 100.0,
                    ..tiles[1]
                },
            ],
            &PlanParams {
                capacity: 1000,
                ..params
            },
            &|_| None,
        );
        let first_of_1 = near.tiles[1].range.keys().next().unwrap();
        assert_eq!(near.wanted[0], first_of_1);
    }

    #[test]
    fn frustum_test_rejects_boxes_behind() {
        // Orthographic-like identity: clip = (x, y, z, 1) with w = 1.
        let mut m = [[0.0f32; 4]; 4];
        m[0][0] = 1.0;
        m[1][1] = 1.0;
        m[2][2] = 1.0;
        m[3][3] = 1.0;
        assert!(box_in_frustum(&m, [-0.5, -0.5, 0.2], [0.5, 0.5, 0.8]));
        assert!(box_in_frustum(&m, [-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]));
        assert!(!box_in_frustum(&m, [-0.5, -0.5, -2.0], [0.5, 0.5, -1.0]));
        assert!(!box_in_frustum(&m, [2.0, -0.5, 0.2], [3.0, 0.5, 0.8]));
    }

    #[test]
    fn shader_mapping_matches_f64_mercator_to_a_tenth_of_a_pixel() {
        let p = maladeta();
        for (level, x, y, z) in [
            (6u32, 40, 22, 18u8),
            (5, 3, 30, 18),
            (0, 0, 0, 13),
            (3, 7, 0, 16),
        ] {
            let rect = rect_of(level, x, y);
            let range = fit_zoom(&p, rect, z);
            let cells = vec![CellBinding::default(); range.len()];
            let u = tile_uniform(&p, (rect.x0, rect.z0), range, &cells);
            for i in 0..=6 {
                for j in 0..=6 {
                    let wx = rect.x0 + rect.size * f64::from(i) / 6.0;
                    let wz = rect.z0 + rect.size * f64::from(j) / 6.0;
                    let (lon, lat) = p.to_wgs84(wx, wz);
                    let (px, py) = world_pixel(lon, lat, range.z);
                    let ex = px - f64::from(range.col0 * TILE_PX);
                    let ey = py - f64::from(range.row0 * TILE_PX);
                    let (sx, sy) = shader_pixel(&u, wx as f32, wz as f32);
                    let err = (f64::from(sx) - ex).hypot(f64::from(sy) - ey);
                    assert!(err < 0.1, "level {level} z{}: {err} px", range.z);
                }
            }
        }
    }

    #[test]
    fn cells_fall_back_to_loaded_ancestors_and_fade() {
        let key = WmtsKey::new(17, 65775, 48345);
        let parent = key.ancestor(1).unwrap();
        let grand = key.ancestor(2).unwrap();
        assert_eq!(parent, WmtsKey::new(16, 32887, 24172));
        // Nothing loaded.
        assert_eq!(resolve_cell(key, &|_| None, 10.0), CellBinding::default());
        // Only the grandparent.
        let b = resolve_cell(key, &|k| (k == grand).then_some((3, 1.0)), 10.0);
        assert_eq!(b.primary.unwrap().dz, 2);
        assert!(b.fallback.is_none());
        // Own tile just arrived over a loaded parent: fades over it.
        let loaded = |k: WmtsKey| match k {
            k if k == key => Some((5, 9.9)),
            k if k == parent => Some((4, 1.0)),
            _ => None,
        };
        let b = resolve_cell(key, &loaded, 10.0);
        assert_eq!(b.primary.unwrap().layer, 5);
        assert_eq!(b.fallback.unwrap().layer, 4);
        // Faded in: the fallback is dropped.
        let b = resolve_cell(key, &loaded, 11.0);
        assert!(b.fallback.is_none());
        // Encoded offsets of an ancestor are relative to the grid.
        let range = WmtsRange {
            z: 17,
            col0: 65774,
            row0: 48344,
            cols: 3,
            rows: 3,
        };
        let src = CellSource {
            key: parent,
            layer: 4,
            dz: 1,
            arrived_s: 0.0,
        };
        let enc = encode_source(range, Some(src));
        assert_eq!(enc, [4.0, 1.0, 0.0, 0.0]);
        let shifted = WmtsRange {
            col0: 65773,
            row0: 48342,
            ..range
        };
        assert_eq!(encode_source(shifted, Some(src)), [4.0, 1.0, 256.0, 512.0]);
    }

    #[test]
    fn disabled_uniform_has_no_layers() {
        let u = OrthoTileUniform::disabled();
        assert_eq!(u.grid[3], 0.0);
        assert!(u.primary.iter().all(|c| c[0] < 0.0));
        assert_eq!(
            std::mem::size_of::<OrthoTileUniform>(),
            16 * (3 + 36 + 36 + 9)
        );
    }

    // -- placeholder detection --------------------------------------------

    fn noise(seed: &mut u32) -> u8 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed >> 24) as u8
    }

    fn textured(size: usize) -> Vec<u8> {
        let mut seed = 0x1234_5678;
        let mut v = vec![0u8; size * size * 4];
        for px in v.chunks_exact_mut(4) {
            let n = noise(&mut seed) / 3;
            // Olive-ish meadow with texture: the colour alone would match.
            px[0] = 60 + n;
            px[1] = 80 + n;
            px[2] = 40 + n / 2;
            px[3] = 255;
        }
        v
    }

    fn paint(v: &mut [u8], size: usize, x0: usize, y0: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for y in y0..(y0 + h).min(size) {
            for x in x0..(x0 + w).min(size) {
                let i = (y * size + x) * 4;
                v[i..i + 3].copy_from_slice(&rgb);
            }
        }
    }

    fn alpha(v: &[u8], size: usize, x: usize, y: usize) -> u8 {
        v[(y * size + x) * 4 + 3]
    }

    #[test]
    fn uniform_olive_placeholder_has_no_coverage() {
        let mut v = vec![0u8; 256 * 256 * 4];
        paint(&mut v, 256, 0, 0, 256, 256, [62, 73, 33]);
        // A second rectangle of the placeholder with a faint grid line.
        paint(&mut v, 256, 0, 128, 256, 128, [120, 124, 86]);
        paint(&mut v, 256, 0, 127, 256, 2, [110, 115, 80]);
        let report = detect_coverage(&mut v, 256, 256);
        assert!(!report.has_photo);
        assert_eq!(report.mean_coverage, 0.0);
        assert!(v.chunks_exact(4).all(|p| p[3] == 0));
    }

    #[test]
    fn textured_image_keeps_full_coverage() {
        let mut v = textured(256);
        let report = detect_coverage(&mut v, 256, 256);
        assert_eq!(report.nodata_blocks, 0);
        assert!(v.chunks_exact(4).all(|p| p[3] == 255));
    }

    #[test]
    fn small_olive_speckle_stays_photo() {
        let mut v = textured(256);
        // 24×24 px flat olive patch (36 blocks) inside the photo: a meadow.
        paint(&mut v, 256, 100, 100, 24, 24, [62, 73, 33]);
        let report = detect_coverage(&mut v, 256, 256);
        assert!(report.candidate_blocks >= 30);
        assert_eq!(report.nodata_blocks, 0);
        assert_eq!(alpha(&v, 256, 110, 110), 255);
    }

    #[test]
    fn large_olive_region_is_removed_and_feathered() {
        let mut v = textured(256);
        // Northern half is the placeholder, with a black border line.
        paint(&mut v, 256, 0, 0, 256, 120, [53, 66, 23]);
        paint(&mut v, 256, 0, 120, 256, 5, [4, 4, 4]);
        let report = detect_coverage(&mut v, 256, 256);
        assert!(report.nodata_blocks >= 30 * 64);
        assert_eq!(alpha(&v, 256, 128, 20), 0);
        assert_eq!(alpha(&v, 256, 128, 118), 0);
        // The black line is no data too.
        assert_eq!(alpha(&v, 256, 128, 122), 0);
        // A soft ramp below, then full photo.
        let ramp: Vec<u8> = (124..170).map(|y| alpha(&v, 256, 128, y)).collect();
        assert!(ramp.iter().any(|&a| a > 20 && a < 235), "{ramp:?}");
        assert!(ramp.windows(2).all(|w| w[1] >= w[0]));
        assert_eq!(alpha(&v, 256, 128, 200), 255);
        assert!(report.has_photo && report.mean_coverage > 0.3 && report.mean_coverage < 0.6);
    }

    #[test]
    fn mips_do_not_bleed_no_data_colour() {
        let mut v = vec![0u8; 4 * 4 * 4];
        for (i, px) in v.chunks_exact_mut(4).enumerate() {
            if i % 2 == 0 {
                px.copy_from_slice(&[200, 100, 50, 255]);
            } else {
                px.copy_from_slice(&[60, 70, 30, 0]);
            }
        }
        let (m, w, h) = downsample_rgba(&v, 4, 4);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&m[0..4], &[200, 100, 50, 128]);
        assert_eq!(mip_count(256), 9);
        assert_eq!(mip_count(1), 1);
    }

    /// Runs the detector on probe tiles dumped as raw 256×256 RGBA files
    /// (see `docs/pnoa.md`). Set `PYREN3D_ORTHO_SAMPLES` to the directory
    /// holding `fr/` and `es/`, then run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_samples_report() {
        let Ok(dir) = std::env::var("PYREN3D_ORTHO_SAMPLES") else {
            return;
        };
        for set in ["fr", "es"] {
            let mut tiles = 0;
            let mut px_total = 0f64;
            let mut px_nodata = 0f64;
            let mut px_partial = 0f64;
            let mut cand = 0usize;
            let mut cand_removed = 0usize;
            let mut flagged_tiles = 0;
            let path = std::path::Path::new(&dir).join(set);
            let mut entries: Vec<_> = std::fs::read_dir(&path).unwrap().flatten().collect();
            entries.sort_by_key(|e| e.path());
            for entry in entries {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("rgba") {
                    continue;
                }
                let mut v = std::fs::read(&p).unwrap();
                let original = v.clone();
                let report = detect_coverage(&mut v, 256, 256);
                tiles += 1;
                if report.nodata_blocks > 0 {
                    flagged_tiles += 1;
                }
                for a in v.chunks_exact(4).map(|p| p[3]) {
                    px_total += 1.0;
                    if a == 0 {
                        px_nodata += 1.0;
                    } else if a < 255 {
                        px_partial += 1.0;
                    }
                }
                // Candidate blocks (colour rule) that ended as no data.
                let stats = block_stats(&original, 256, 64, 64);
                for (i, s) in stats.iter().enumerate() {
                    if placeholder_colour(s) {
                        cand += 1;
                        let (bx, by) = (i % 64, i / 64);
                        if v[((by * 4 + 2) * 256 + bx * 4 + 2) * 4 + 3] == 0 {
                            cand_removed += 1;
                        }
                    }
                }
                std::fs::write(
                    p.with_extension("alpha"),
                    v.iter().skip(3).step_by(4).copied().collect::<Vec<u8>>(),
                )
                .unwrap();
            }
            println!(
                "{set}: {tiles} tiles, {flagged_tiles} with no-data, pixels no-data {:.2}% partial {:.2}%, colour-rule blocks {cand}, of which no-data {:.1}%",
                100.0 * px_nodata / px_total,
                100.0 * px_partial / px_total,
                100.0 * cand_removed as f64 / cand.max(1) as f64
            );
        }
    }

    // -- slots, retries, habillage ------------------------------------------

    #[test]
    fn slot_cache_evicts_oldest_unpinned() {
        let k = |c: u32| WmtsKey::new(16, c, 0);
        let mut cache = SlotCache::new(8, 1000, 3000, 100);
        assert_eq!(cache.capacity(), 3);
        let none = |_: WmtsKey| false;
        assert_eq!(cache.allocate(k(1), 1, 0.0, true, &none), Some((0, None)));
        assert_eq!(cache.allocate(k(2), 2, 0.0, true, &none), Some((1, None)));
        assert_eq!(cache.allocate(k(3), 3, 0.0, true, &none), Some((2, None)));
        assert_eq!(cache.bytes(), 3000);
        cache.touch(k(1), 4);
        // k(2) is oldest now.
        assert_eq!(
            cache.allocate(k(4), 5, 0.0, true, &none),
            Some((1, Some(k(2))))
        );
        assert_eq!(cache.evictions, 1);
        // k(3) is the oldest but pinned: k(1) goes.
        let pin3 = |key: WmtsKey| key == k(3);
        assert_eq!(
            cache.allocate(k(5), 6, 0.0, true, &pin3),
            Some((0, Some(k(1))))
        );
        // Everything pinned: no room.
        let all = |_: WmtsKey| true;
        assert!(!cache.has_room(&all));
        assert_eq!(cache.allocate(k(6), 7, 0.0, true, &all), None);
        assert!(cache.contains(k(3)) && cache.contains(k(4)) && cache.contains(k(5)));
        // The entry cap applies too.
        assert_eq!(SlotCache::new(8, 1, 1_000_000, 5).capacity(), 5);
        assert_eq!(SlotCache::new(4, 1, 1_000_000, 50).capacity(), 4);
    }

    #[test]
    fn retries_back_off_then_give_up_and_the_breaker_pauses() {
        let key = WmtsKey::new(16, 1, 1);
        let mut h = FetchHealth::new();
        assert!(h.can_fetch(key, 0.0));
        h.record_failure(key, 0.0);
        assert!(!h.can_fetch(key, 1_000.0));
        assert!(h.can_fetch(key, 2_000.0));
        h.record_failure(key, 2_000.0);
        h.record_failure(key, 10_000.0);
        assert_eq!(h.given_up(), 0);
        h.record_failure(key, 40_000.0);
        assert_eq!(h.given_up(), 1);
        assert!(!h.can_fetch(key, 40_000.0 + 10.0 * 60_000.0));
        h.record_success(key);
        assert!(h.can_fetch(key, 0.0));
        let mut h = FetchHealth::new();
        for c in 0..BREAKER_FAILURES {
            h.record_failure(WmtsKey::new(16, c, 0), 100.0);
        }
        assert!(h.paused(200.0));
        assert!(!h.can_fetch(WmtsKey::new(16, 99, 0), 200.0));
        assert!(h.can_fetch(WmtsKey::new(16, 99, 0), 100.0 + BREAKER_PAUSE_MS));
    }

    #[test]
    fn habillage_parses_stores_and_defaults_to_photo() {
        assert_eq!(initial_habillage(None), Habillage::Photo);
        assert_eq!(initial_habillage(Some("garbage")), DEFAULT_HABILLAGE);
        for h in [Habillage::Photo, Habillage::Relief, Habillage::Mix(35)] {
            assert_eq!(Habillage::parse(&h.stored_value()), Some(h));
        }
        assert_eq!(Habillage::parse("mix:140"), Some(Habillage::Mix(100)));
        assert_eq!(Habillage::parse("mix"), Some(Habillage::Mix(50)));
        assert_eq!(Habillage::parse("mix:x"), None);
        assert_eq!(
            Habillage::from_hook("mix", Some(25.4)),
            Some(Habillage::Mix(25))
        );
        assert_eq!(
            Habillage::from_hook("photo", Some(25.0)),
            Some(Habillage::Photo)
        );
        assert_eq!(Habillage::Mix(25).factor(), 0.25);
        assert_eq!(Habillage::Relief.factor(), 0.0);
        assert_eq!(animate_factor(0.0, 1.0, 0.05, 0.2), 0.25);
        assert_eq!(animate_factor(0.9, 1.0, 0.05, 0.2), 1.0);
        assert_eq!(animate_factor(1.0, 0.0, 0.1, 0.2), 0.5);
        assert!(pnoa_credit_visible(0.3, true));
        assert!(!pnoa_credit_visible(0.0, true));
        assert!(!pnoa_credit_visible(1.0, false));
        // The wider label halo follows the photo, not the relief.
        assert!(ortho_label_halo(1.0, true));
        assert!(ortho_label_halo(0.25, true));
        assert!(!ortho_label_halo(0.1, true));
        assert!(!ortho_label_halo(0.0, true));
        assert!(!ortho_label_halo(1.0, false));
    }
}
