// Afternoon light over a stylised Maladeta: altitude and slope colours,
// decorative snow, and a height fog. This is a stand-in until the product UI
// and glacier polygons arrive.

struct Frame {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    params: vec4<f32>,
    // Selected summit: x east, z north, radius in metres, 1 when a summit is selected.
    pad0: vec4<f32>,
    // x: share of the orthophoto (« Habillage », animated), 0..1.
    pad1: vec4<f32>,
    pad2: vec4<f32>,
    pad3: vec4<f32>,
    pad4: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> frame: Frame;

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) clip_xy: vec2<f32>,
}

@vertex
fn vs_sky(@builtin(vertex_index) vertex_index: u32) -> SkyOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var out: SkyOut;
    out.clip_xy = positions[vertex_index];
    out.clip = vec4<f32>(out.clip_xy, 0.999, 1.0);
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let world = frame.inv_view_proj * vec4<f32>(in.clip_xy, 1.0, 1.0);
    let dir = normalize(world.xyz / world.w - frame.camera_pos.xyz);
    let horizon_t = clamp(pow(1.0 - max(dir.y, 0.0), 1.5), 0.0, 1.0);
    let zenith = vec3<f32>(0.227, 0.353, 0.549);
    let horizon = vec3<f32>(0.914, 0.827, 0.722);
    var sky = mix(zenith, horizon, horizon_t);
    let sun = normalize(frame.sun_dir.xyz);
    let alignment = max(dot(dir, sun), 0.0);
    let disc = smoothstep(0.9992, 0.9997, alignment);
    let halo = pow(alignment, 64.0) * 0.45;
    sky = sky + vec3<f32>(1.0, 0.84, 0.64) * (disc + halo);
    return vec4<f32>(sky, 1.0);
}

struct TerrainIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

struct TerrainOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

@vertex
fn vs_terrain(in: TerrainIn) -> TerrainOut {
    var out: TerrainOut;
    out.clip = frame.view_proj * vec4<f32>(in.position, 1.0);
    out.world = in.position;
    out.normal = in.normal;
    return out;
}

// PNOA orthophotos (US-17). Each drawn terrain tile binds a grid of up to
// 6×6 WMTS tiles (layers of one texture array) and the constants that map its
// world position to WMTS pixels. See `pyren3d_terrain::ortho`.

struct OrthoTile {
    // sx (WMTS px per metre east), c1, c2, c3 (cubic in metres north).
    proj: vec4<f32>,
    // Reference world x, z and its WMTS pixel relative to the grid corner.
    origin: vec4<f32>,
    // cols, rows, zoom, 1 when enabled.
    grid: vec4<f32>,
    // layer (-1 none), dz, source origin x, y in grid pixels.
    primary: array<vec4<f32>, 36>,
    fallback: array<vec4<f32>, 36>,
    fade: array<vec4<f32>, 9>,
}

@group(1) @binding(0)
var<uniform> ortho: OrthoTile;
@group(1) @binding(1)
var ortho_tex: texture_2d_array<f32>;
@group(1) @binding(2)
var ortho_sampler: sampler;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

// Linear colour and coverage of one cell source at grid pixel `p`.
fn ortho_source(cell: vec4<f32>, p: vec2<f32>, ddx: vec2<f32>, ddy: vec2<f32>) -> vec4<f32> {
    if (cell.x < 0.0) {
        return vec4<f32>(0.0);
    }
    let span = 256.0 * exp2(cell.y);
    let uv = (p - cell.zw) / span;
    let texel = textureSampleGrad(ortho_tex, ortho_sampler, uv, i32(cell.x + 0.5), ddx / span, ddy / span);
    return vec4<f32>(srgb_to_linear(texel.rgb), texel.a);
}

// Photo colour (linear) and weight: coverage times the fade-in.
fn ortho_photo(world: vec3<f32>) -> vec4<f32> {
    let d = world.xz - ortho.origin.xy;
    let p = vec2<f32>(
        ortho.origin.z + d.x * ortho.proj.x,
        ortho.origin.w + d.y * (ortho.proj.y + d.y * (ortho.proj.z + d.y * ortho.proj.w)),
    );
    // Gradients of the continuous grid position: no seam at cell borders.
    let ddx = dpdx(p);
    let ddy = dpdy(p);
    if (ortho.grid.w < 0.5) {
        return vec4<f32>(0.0);
    }
    let cols = i32(ortho.grid.x);
    let rows = i32(ortho.grid.y);
    let cx = clamp(i32(floor(p.x / 256.0)), 0, cols - 1);
    let cy = clamp(i32(floor(p.y / 256.0)), 0, rows - 1);
    let index = cy * cols + cx;
    let primary = ortho.primary[index];
    if (primary.x < 0.0) {
        return vec4<f32>(0.0);
    }
    let top = ortho_source(primary, p, ddx, ddy);
    let start = ortho.fade[index / 4][index % 4];
    let now = frame.params.x;
    // The frame clock wraps hourly: a start in the future means long ago.
    var t = clamp((now - start) / 0.3, 0.0, 1.0);
    if (now < start) {
        t = 1.0;
    }
    if (t >= 1.0) {
        return top;
    }
    let under = ortho_source(ortho.fallback[index], p, ddx, ddy);
    // Weighted by coverage, so a fade from nothing does not darken.
    let a = mix(under.a, top.a, t);
    let rgb = (under.rgb * under.a * (1.0 - t) + top.rgb * top.a * t) / max(a, 1.0e-4);
    return vec4<f32>(rgb, a);
}

@fragment
fn fs_terrain(in: TerrainOut) -> @location(0) vec4<f32> {
    let photo = ortho_photo(in.world);
    var n = normalize(in.normal);
    let view_dir = normalize(frame.camera_pos.xyz - in.world);
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }
    let slope = acos(clamp(n.y, 0.0, 1.0)) * 57.29578;
    let height = in.world.y;

    let forest = vec3<f32>(0.184, 0.290, 0.227);
    let meadow = vec3<f32>(0.490, 0.541, 0.353);
    let scree = vec3<f32>(0.549, 0.529, 0.490);
    let rock = vec3<f32>(0.639, 0.620, 0.580);
    let snow_lit = vec3<f32>(0.957, 0.969, 0.980);

    let meadow_w = smoothstep(1700.0, 1950.0, height)
        * (1.0 - smoothstep(2400.0, 2650.0, height))
        * (1.0 - smoothstep(28.0, 42.0, slope));
    let forest_w = (1.0 - smoothstep(1850.0, 2200.0, height))
        * (1.0 - smoothstep(26.0, 40.0, slope));
    let rock_w = max(smoothstep(2450.0, 2800.0, height), smoothstep(32.0, 48.0, slope));

    var color = scree;
    color = mix(color, meadow, meadow_w);
    color = mix(color, forest, forest_w * (1.0 - rock_w));
    color = mix(color, rock, rock_w);

    // Decorative snow until glacier polygons exist. North aspects carry snow lower.
    let north = clamp(n.z, 0.0, 1.0);
    let snow_line = mix(2750.0, 2500.0, north);
    let snow = smoothstep(snow_line - 150.0, snow_line + 150.0, height)
        * (1.0 - smoothstep(35.0, 55.0, slope));
    color = mix(color, snow_lit, clamp(snow, 0.0, 1.0));

    let sun = normalize(frame.sun_dir.xyz);
    let wrap = clamp((dot(n, sun) + 0.3) / 1.3, 0.0, 1.0);
    let ambient = vec3<f32>(0.27, 0.31, 0.38) * 0.55
        + vec3<f32>(0.42, 0.39, 0.35) * 0.22 * clamp(n.y, 0.0, 1.0);
    let light = ambient + vec3<f32>(1.0, 0.93, 0.82) * wrap;
    var lit = color * light;

    // Orthophoto over the relief shading. The photo has its own shadows; a
    // light hillshade relative to flat ground keeps the 3D shape readable.
    let flat_wrap = clamp((sun.y + 0.3) / 1.3, 0.0, 1.0);
    let flat_light = vec3<f32>(0.27, 0.31, 0.38) * 0.55 + vec3<f32>(0.42, 0.39, 0.35) * 0.22
        + vec3<f32>(1.0, 0.93, 0.82) * flat_wrap;
    let shade = clamp(dot(light, vec3<f32>(0.333)) / dot(flat_light, vec3<f32>(0.333)), 0.45, 1.5);
    let photo_lit = photo.rgb * mix(1.0, shade, 0.35);
    let k = clamp(frame.pad1.x * photo.a, 0.0, 1.0);
    lit = mix(lit, photo_lit, k);

    let radial = length(vec2<f32>(in.world.x - frame.pad0.x, in.world.z - frame.pad0.y));
    let ring = (1.0 - smoothstep(0.0, 18.0, abs(radial - frame.pad0.z))) * frame.pad0.w;
    lit = mix(lit, vec3<f32>(1.0, 0.478, 0.239), clamp(ring, 0.0, 0.85));

    let sigma = 4.5e-5 * exp(-(height - 1500.0) / 1600.0);
    let fog = clamp(1.0 - exp(-distance(in.world, frame.camera_pos.xyz) * sigma), 0.0, 0.92);
    let horizon = vec3<f32>(0.914, 0.827, 0.722);
    lit = mix(lit, horizon, fog);
    return vec4<f32>(lit, 1.0);
}

// Imported tracks (US-11): each segment is widened in screen space, so a
// track keeps its pixel width at any distance. Vertices are pulled toward the
// camera along the view ray: the projection does not move, but the ribbon
// wins the depth test against coarse terrain tiles. A ridge in front still
// hides it.

struct TrackIn {
    @location(0) position: vec3<f32>,
    @location(1) other: vec3<f32>,
    @location(2) side: f32,
    @location(3) width_px: f32,
    @location(4) color: vec4<f32>,
}

struct TrackOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world: vec3<f32>,
    // 1 for the wide halo of the selected track, which pulses.
    @location(2) halo: f32,
}

fn pull_toward_camera(p: vec3<f32>) -> vec3<f32> {
    let to = p - frame.camera_pos.xyz;
    let d = max(length(to), 1.0e-3);
    let k = min((2.0 + 0.004 * d) / d, 0.5);
    return p - to * k;
}

@vertex
fn vs_track(in: TrackIn) -> TrackOut {
    var p = frame.view_proj * vec4<f32>(pull_toward_camera(in.position), 1.0);
    var o = frame.view_proj * vec4<f32>(pull_toward_camera(in.other), 1.0);
    // Clip the segment to the near plane (z = 0 in the wgpu depth range) so
    // the screen direction stays meaningful when one end is behind.
    if (p.z < 0.0 && o.z > 0.0) {
        p = mix(p, o, p.z / (p.z - o.z) + 1.0e-4);
    }
    if (o.z < 0.0 && p.z > 0.0) {
        o = mix(o, p, o.z / (o.z - p.z) + 1.0e-4);
    }
    let half_vp = 0.5 * frame.params.yz;
    let ps = p.xy / p.w * half_vp;
    let os = o.xy / o.w * half_vp;
    var dir = os - ps;
    let len = length(dir);
    if (len > 1.0e-4) {
        dir = dir / len;
    } else {
        dir = vec2<f32>(1.0, 0.0);
    }
    let normal = vec2<f32>(-dir.y, dir.x);
    let half_w = 0.5 * in.width_px * frame.params.w;
    // Sideways by half the width, and outward by as much to close the joins.
    let offset_px = normal * in.side * half_w - dir * half_w;
    var out: TrackOut;
    out.clip = vec4<f32>(p.xy + offset_px / half_vp * p.w, p.z, p.w);
    out.color = in.color;
    out.world = in.position;
    out.halo = select(0.0, 1.0, in.width_px >= 14.0);
    return out;
}

@fragment
fn fs_track(in: TrackOut) -> @location(0) vec4<f32> {
    // A share of the terrain's height fog, so far tracks sit in the haze.
    let sigma = 4.5e-5 * exp(-(in.world.y - 1500.0) / 1600.0);
    let fog = clamp(1.0 - exp(-distance(in.world, frame.camera_pos.xyz) * sigma), 0.0, 0.92) * 0.55;
    let horizon = vec3<f32>(0.914, 0.827, 0.722);
    // Slow, slight pulse on the selected track's halo (period 1.6 s).
    let pulse = 1.0 + in.halo * 0.28 * sin(frame.params.x * 3.9270);
    return vec4<f32>(mix(in.color.rgb, horizon, fog), clamp(in.color.a * pulse, 0.0, 1.0));
}
