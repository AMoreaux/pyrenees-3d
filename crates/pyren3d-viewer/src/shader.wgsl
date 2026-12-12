// Light of the time of day over a stylised Maladeta (US-18): altitude and
// slope colours, decorative snow, the sun's cast shadows, procedural rock
// detail close up, and a height fog that takes the sky's colour.

struct Frame {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    params: vec4<f32>,
    // Selected summit: x east, z north, radius in metres, 1 when a summit is selected.
    pad0: vec4<f32>,
    // x: share of the orthophoto (« Habillage », animated), 0..1.
    // y: 1 when the procedural detail may be drawn. z: 1 for the 9-tap shadow filter.
    // w: wet ground H, 0..1 (US-35).
    pad1: vec4<f32>,
    // Time of day (US-18): sky gradient, haze, sun disc (w visibility).
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    fog: vec4<f32>,
    disc: vec4<f32>,
    // Direct sun (0 under the horizon), sky light, ground bounce.
    sun_light: vec4<f32>,
    ambient: vec4<f32>,
    bounce: vec4<f32>,
    // Multiplier of the orthophoto colour.
    photo_gain: vec4<f32>,
    // x 1 when the shadow map is valid, y texel size (m), z 1 / size, w depth per metre.
    shadow: vec4<f32>,
    light_view_proj: mat4x4<f32>,
    // Understory under the 3D trees (US-21): x strength, y tree range (m),
    // z its fade width.
    veg: vec4<f32>,
    // Weather (US-30): x added to 1 in the fog density, y particle kind
    // (0 none, 1 rain, 2 snow), z particle count, w particle fade.
    weather: vec4<f32>,
    // x, y wind toward east and north (m/s), z fall speed (m/s),
    // w visibility extinction σ beyond the clear reference (Koschmieder, m⁻¹, US-35).
    wind: vec4<f32>,
}

// US-35 wet ground at H = 1 (meteo.v1.json `evolution.scene`): darkening
// of the albedo and gloss of rock, scree and bare ground.
const WET_DARKEN: f32 = 0.35;
const WET_GLOSS: f32 = 0.6;

@group(0) @binding(0)
var<uniform> frame: Frame;
@group(0) @binding(1)
var shadow_map: texture_depth_2d;
@group(0) @binding(2)
var shadow_sampler: sampler_comparison;

// Sky gradient in a direction, without the sun. Below the horizon it turns
// from the horizon colour to the preset's haze colour.
fn sky_gradient(dir: vec3<f32>) -> vec3<f32> {
    let horizon_t = clamp(pow(1.0 - max(dir.y, 0.0), 1.5), 0.0, 1.0);
    let above = mix(frame.zenith.rgb, frame.horizon.rgb, horizon_t);
    return mix(above, frame.fog.rgb, smoothstep(0.0, 0.25, -dir.y));
}

// Haze colour seen in a direction: the sky behind, warmed toward the sun
// (design: horizon colour mixed with the sun's by pow(max(dot(view, sun), 0), 8) · 0.5).
fn haze_color(dir: vec3<f32>) -> vec3<f32> {
    let toward_sun = pow(max(dot(dir, normalize(frame.sun_dir.xyz)), 0.0), 8.0) * 0.5 * frame.disc.w;
    return mix(sky_gradient(dir), frame.disc.rgb, toward_sun);
}

// Height fog: σ0 = 4.5e-5 m⁻¹, scale height 1600 m, base 1500 m; denser
// under cloud, rain, snow or fog (US-30, `frame.weather.x`, 0 when clear).
// US-35: the visibility's extinction (Koschmieder, `frame.wind.w`) by the
// maximum of the two.
fn fog_amount(world: vec3<f32>) -> f32 {
    let sigma_h = 4.5e-5 * exp(-(world.y - 1500.0) / 1600.0) * (1.0 + frame.weather.x);
    let sigma = max(sigma_h, frame.wind.w);
    return clamp(1.0 - exp(-distance(world, frame.camera_pos.xyz) * sigma), 0.0, 0.92);
}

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
    var sky = sky_gradient(dir);
    let sun = normalize(frame.sun_dir.xyz);
    let alignment = max(dot(dir, sun), 0.0);
    let disc = smoothstep(0.9992, 0.9997, alignment);
    let halo = pow(alignment, 64.0) * 0.45;
    sky = sky + frame.disc.rgb * (disc + halo) * frame.disc.w;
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

// Sun visibility from the shadow map, 1 lit .. 0 shadowed. Slope-scaled
// bias and a normal offset keep the lit slopes free of acne; the filter is
// 3×3 (or 2×2) hardware-filtered taps.
fn sun_visibility(world: vec3<f32>, n: vec3<f32>, sun: vec3<f32>) -> f32 {
    if (frame.shadow.x < 0.5) {
        return 1.0;
    }
    let ndl = clamp(dot(n, sun), 0.0, 1.0);
    let texel = frame.shadow.y;
    let offset = world + n * texel * (0.6 + 1.4 * (1.0 - ndl));
    let clip = frame.light_view_proj * vec4<f32>(offset, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0) {
        return 1.0;
    }
    let tan_angle = min(sqrt(max(1.0 - ndl * ndl, 0.0)) / max(ndl, 0.05), 8.0);
    let bias_m = 0.5 + texel * 0.6 * tan_angle;
    let depth = ndc.z - bias_m * frame.shadow.w;
    let step = frame.shadow.z;
    var sum = 0.0;
    if (frame.pad1.z > 0.5) {
        for (var y = -1; y <= 1; y = y + 1) {
            for (var x = -1; x <= 1; x = x + 1) {
                let o = vec2<f32>(f32(x), f32(y)) * step;
                sum = sum + textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, depth);
            }
        }
        return sum / 9.0;
    }
    for (var i = 0; i < 4; i = i + 1) {
        let o = vec2<f32>(f32(i % 2) - 0.5, f32(i / 2) - 0.5) * step;
        sum = sum + textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, depth);
    }
    return sum * 0.25;
}

// Procedural surface detail (US-18): 3D gradient noise with its analytic
// derivatives, from world metres, so it does not swim and needs no texture.
fn hash33(p: vec3<f32>) -> vec3<f32> {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q = q + dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx) * 2.0 - 1.0;
}

// x value (about -1..1), yzw gradient per lattice unit.
fn noise_d(x: vec3<f32>) -> vec4<f32> {
    let i = floor(x);
    let f = x - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let ga = hash33(i);
    let gb = hash33(i + vec3<f32>(1.0, 0.0, 0.0));
    let gc = hash33(i + vec3<f32>(0.0, 1.0, 0.0));
    let gd = hash33(i + vec3<f32>(1.0, 1.0, 0.0));
    let ge = hash33(i + vec3<f32>(0.0, 0.0, 1.0));
    let gf = hash33(i + vec3<f32>(1.0, 0.0, 1.0));
    let gg = hash33(i + vec3<f32>(0.0, 1.0, 1.0));
    let gh = hash33(i + vec3<f32>(1.0, 1.0, 1.0));
    let va = dot(ga, f);
    let vb = dot(gb, f - vec3<f32>(1.0, 0.0, 0.0));
    let vc = dot(gc, f - vec3<f32>(0.0, 1.0, 0.0));
    let vd = dot(gd, f - vec3<f32>(1.0, 1.0, 0.0));
    let ve = dot(ge, f - vec3<f32>(0.0, 0.0, 1.0));
    let vf = dot(gf, f - vec3<f32>(1.0, 0.0, 1.0));
    let vg = dot(gg, f - vec3<f32>(0.0, 1.0, 1.0));
    let vh = dot(gh, f - vec3<f32>(1.0, 1.0, 1.0));
    let k1 = vb - va;
    let k2 = vc - va;
    let k3 = ve - va;
    let k4 = va - vb - vc + vd;
    let k5 = va - vc - ve + vg;
    let k6 = va - vb - ve + vf;
    let k7 = -va + vb + vc - vd + ve - vf - vg + vh;
    let value = va + u.x * k1 + u.y * k2 + u.z * k3 + u.x * u.y * k4 + u.y * u.z * k5
        + u.z * u.x * k6 + u.x * u.y * u.z * k7;
    let grad = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.z * (ge - ga)
        + u.x * u.y * (ga - gb - gc + gd) + u.y * u.z * (ga - gc - ge + gg)
        + u.z * u.x * (ga - gb - ge + gf)
        + u.x * u.y * u.z * (-ga + gb + gc - gd + ge - gf - gg + gh)
        + du * vec3<f32>(
            k1 + u.y * k4 + u.z * k6 + u.y * u.z * k7,
            k2 + u.z * k5 + u.x * k4 + u.z * u.x * k7,
            k3 + u.x * k6 + u.y * k5 + u.x * u.y * k7,
        );
    return vec4<f32>(value, grad);
}

// Bump (x, about -1..1) and the slope of the bumped surface (yzw, world
// gradient of the height in metres per metre) over three octaves of 6, 2.2
// and 0.8 m, each turned so their lattices do not line up. An octave fades
// out before it gets smaller than a few pixels, so nothing shimmers.
fn rock_bump(p: vec3<f32>, footprint: f32) -> vec4<f32> {
    let turn = mat3x3<f32>(
        vec3<f32>(0.00, 0.80, 0.60),
        vec3<f32>(-0.80, 0.36, -0.48),
        vec3<f32>(-0.60, -0.48, 0.64),
    );
    var rot = turn;
    var sum = vec4<f32>(0.0);
    let wavelengths = vec3<f32>(6.0, 2.2, 0.8);
    for (var i = 0; i < 3; i = i + 1) {
        let lambda = wavelengths[i];
        let weight = 1.0 - smoothstep(lambda * 0.2, lambda * 0.45, footprint);
        if (weight > 0.0) {
            let nd = noise_d(rot * p / lambda);
            // Height amplitude 0.12 λ: the slope does not depend on λ.
            let slope = transpose(rot) * nd.yzw * (0.12 * weight);
            sum = sum + vec4<f32>(nd.x * weight * (0.6 - 0.15 * f32(i)), slope);
        }
        rot = turn * rot;
    }
    return sum;
}

// Canopy-likeness of a photo colour (linear), with the PNOA starting
// thresholds of `pyren3d_terrain::vegetation::photo` (excess green, luma).
fn canopy_weight(linear: vec3<f32>) -> f32 {
    let c = pow(max(linear, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)) * 255.0;
    let excess = 2.0 * c.g - c.r - c.b;
    let luma = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
    return smoothstep(CANOPY_MIN_EXCESS_GREEN - 6.0, CANOPY_MIN_EXCESS_GREEN + 6.0, excess)
        * (1.0 - smoothstep(CANOPY_MAX_LUMA - 10.0, CANOPY_MAX_LUMA + 10.0, luma))
        * smoothstep(CANOPY_MIN_LUMA - 8.0, CANOPY_MIN_LUMA + 8.0, luma);
}

@fragment
fn fs_terrain(in: TerrainOut) -> @location(0) vec4<f32> {
    let photo = ortho_photo(in.world);
    // Size of one pixel on the ground, for the detail's antialiasing.
    let footprint = length(fwidth(in.world));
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
    let geo_n = n;

    // Procedural detail: « Relief » habillage only, close up (full under
    // 300 m, none past 1.5 km), on rock and scree, not under snow.
    let dist = distance(in.world, frame.camera_pos.xyz);
    let mineral = max(rock_w, (1.0 - meadow_w) * (1.0 - forest_w)) * (1.0 - clamp(snow, 0.0, 1.0));
    let detail = frame.pad1.y * (1.0 - smoothstep(0.0, 0.05, frame.pad1.x))
        * (1.0 - smoothstep(300.0, 1500.0, dist)) * mineral;
    if (detail > 0.001) {
        let bump = rock_bump(in.world, footprint);
        // Gradient along the surface tilts the normal (bump mapping).
        let g = bump.yzw - dot(bump.yzw, n) * n;
        n = normalize(n - g * 1.4 * detail);
        // Slight tint and brightness variation: warmer and cooler patches,
        // darker hollows.
        let patchy = noise_d(in.world / 23.0).x;
        let tint = vec3<f32>(1.0 + 0.04 * patchy, 1.0, 1.0 - 0.04 * patchy);
        color = color * mix(vec3<f32>(1.0), tint * (1.0 + 0.08 * patchy + 0.10 * bump.x), detail);
    }

    let ndl = dot(n, sun);
    let wrap = clamp((ndl + 0.3) / 1.3, 0.0, 1.0);
    let ambient = frame.ambient.rgb + frame.bounce.rgb * clamp(n.y, 0.0, 1.0);
    // Cast shadows darken the direct sun only. The wrap's soft tail (light
    // past the terminator) keeps 40 % in shadow so the terminator and the
    // shadow edges meet without a step.
    let visibility = sun_visibility(in.world, geo_n, sun);
    let lambert = max(ndl, 0.0) / 1.3;
    let tail = wrap - lambert;
    let direct_lit = lambert * visibility + tail * mix(0.4, 1.0, visibility);
    let light_open = ambient + frame.sun_light.rgb * wrap;
    let light = ambient + frame.sun_light.rgb * direct_lit;
    var lit = color * light;

    // Orthophoto over the relief shading. The photo has its own shadows; a
    // slight hillshade from the drawn mesh (MDT05 at levels 5–6 when loaded)
    // relative to flat ground keeps the 3D shape readable, and the cast
    // shadow is attenuated so it does not double the photo's own.
    let flat_wrap = clamp((sun.y + 0.3) / 1.3, 0.0, 1.0);
    let flat_light = frame.ambient.rgb + frame.bounce.rgb + frame.sun_light.rgb * flat_wrap;
    let shade = clamp(dot(light_open, vec3<f32>(0.333)) / max(dot(flat_light, vec3<f32>(0.333)), 1.0e-3), 0.45, 1.5);
    let cast_ratio = dot(light, vec3<f32>(0.333)) / max(dot(light_open, vec3<f32>(0.333)), 1.0e-3);
    // US-21: under the 3D trees the photographed canopy is darkened and
    // desaturated, weighted by the trees' opacity, out to their range. Off
    // (strength 0) the photo is untouched.
    var photo_rgb = photo.rgb;
    if (frame.veg.x > 0.0 && photo.a > 0.0) {
        let reach = 1.0 - clamp((dist - (frame.veg.y - frame.veg.z)) / max(frame.veg.z, 1.0), 0.0, 1.0);
        let w = frame.veg.x * reach * canopy_weight(photo.rgb);
        if (w > 0.0) {
            let l = dot(photo_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
            let under = mix(vec3<f32>(l), photo_rgb, UNDERSTORY_SATURATION) * UNDERSTORY_DARKEN;
            photo_rgb = mix(photo_rgb, under, w);
        }
    }
    let photo_lit = photo_rgb * frame.photo_gain.rgb * mix(1.0, shade, 0.3) * mix(1.0, cast_ratio, 0.4);
    let k = clamp(frame.pad1.x * photo.a, 0.0, 1.0);
    lit = mix(lit, photo_lit, k);

    // US-35: wet ground ∝ H, darker and glossy where mineral (not under the
    // decorative snow, not on meadows and forests).
    if (frame.pad1.w > 0.0) {
        let wet = frame.pad1.w * mineral;
        lit = lit * (1.0 - WET_DARKEN * wet);
        let half_v = normalize(sun + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 48.0) * WET_GLOSS * wet * visibility;
        lit = lit + frame.sun_light.rgb * spec;
    }

    let radial = length(vec2<f32>(in.world.x - frame.pad0.x, in.world.z - frame.pad0.y));
    let ring = (1.0 - smoothstep(0.0, 18.0, abs(radial - frame.pad0.z))) * frame.pad0.w;
    lit = mix(lit, vec3<f32>(1.0, 0.478, 0.239), clamp(ring, 0.0, 0.85));

    // Haze in the colour of the sky behind the point.
    let fog = fog_amount(in.world);
    lit = mix(lit, haze_color(-view_dir), fog);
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
    let fog = fog_amount(in.world) * 0.55;
    let haze = haze_color(normalize(in.world - frame.camera_pos.xyz));
    // Slow, slight pulse on the selected track's halo (period 1.6 s).
    let pulse = 1.0 + in.halo * 0.28 * sin(frame.params.x * 3.9270);
    return vec4<f32>(mix(in.color.rgb, haze, fog), clamp(in.color.a * pulse, 0.0, 1.0));
}
