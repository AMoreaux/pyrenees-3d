// « Végétation et rochers » (US-21), appended to shader.wgsl (frame
// uniforms, sun, shadow map, fog, srgb_to_linear) after the constants
// written by vegetation_gpu.rs (VEG_FADE_SHARE, VEG_FADE_MIN,
// VEG_HYSTERESIS, VEG_NEAR_FROM, VEG_NEAR_TO, VEG_NEVE_VOLUME).
//
// One instanced draw per model × LOD band. The vertex stage computes the
// band weights of `pyren3d_terrain::vegetation::lod` (cross-fades with 3 %
// hysteresis from the instance's band state), the fade near the camera and
// the thinning by height above ground; the fragment stage dithers with a
// Bayer 4 × 4 pattern (complementary for the band fading in) and lights
// like the terrain: sun, sky, bounce, received cast shadows, haze. No
// hillshade on the elements.

struct VegDraw {
    // x kind (0 tree, 1 snag, 2 block, 3 clast, 4 névé, 5 impostor),
    // y band, z threshold count, w crown sway gain (0 off, 1 calm, more
    // in the wind, US-30).
    info: vec4<f32>,
    thresholds: vec4<f32>,
    // x height visibility, y shadow range, z flatten distance, w small-block range.
    params: vec4<f32>,
    // Trail runner (US-22): torso x, y, z, and w = 1 while it is shown.
    runner: vec4<f32>,
}

@group(2) @binding(0)
var<uniform> veg: VegDraw;

struct VegIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) part: f32,
    @location(3) inst_pos: vec3<f32>,
    // size, yaw, shape, LOD state
    @location(4) inst_a: vec4<f32>,
    // ground gradient east and north, random, model
    @location(5) inst_b: vec4<f32>,
    @location(6) inst_tint: vec4<f32>,
}

struct VegOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    // x fade-in alpha (complementary pattern), y fade-out alpha.
    @location(3) fade: vec2<f32>,
    // Unit-space x, y, the model id, the part (1 foliage).
    @location(4) local: vec4<f32>,
}

fn veg_fade_width(t: f32) -> f32 {
    return max(t * VEG_FADE_SHARE, VEG_FADE_MIN);
}

// Progress across a threshold, as seen by an instance in band `state`.
fn veg_crossing(d: f32, t: f32, k: f32, state: f32) -> f32 {
    let h = select(-VEG_HYSTERESIS, VEG_HYSTERESIS, state <= k + 0.5);
    let w = veg_fade_width(t);
    return clamp((d - (t * (1.0 + h) - w)) / w, 0.0, 1.0);
}

fn veg_threshold(k: i32, size: f32) -> f32 {
    // Small blocks have their own, shorter range.
    if (i32(veg.info.x + 0.5) == 2 && size < 2.0) {
        return veg.params.w;
    }
    return veg.thresholds[k];
}

fn veg_bayer(p: vec2<f32>) -> f32 {
    let x = u32(p.x) & 3u;
    let y = u32(p.y) & 3u;
    let b2_lo = ((x & 1u) ^ (y & 1u)) * 2u + (y & 1u);
    let b2_hi = (((x >> 1u) & 1u) ^ ((y >> 1u) & 1u)) * 2u + ((y >> 1u) & 1u);
    return (f32(4u * b2_lo + b2_hi) + 0.5) / 16.0;
}

@vertex
fn vs_veg(in: VegIn) -> VegOut {
    var out: VegOut;
    let kind = i32(veg.info.x + 0.5);
    let band = i32(veg.info.y + 0.5);
    let count = i32(veg.info.z + 0.5);
    let size = in.inst_a.x;
    let state = in.inst_a.w;
    let base = in.inst_pos;
    let d = distance(frame.camera_pos.xyz, base);

    var fade_in = 1.0;
    if (band > 0) {
        fade_in = veg_crossing(d, veg_threshold(band - 1, size), f32(band - 1), state);
    }
    var fade_out = 0.0;
    if (band < count) {
        fade_out = 1.0 - veg_crossing(d, veg_threshold(band, size), f32(band), state);
    }
    // No collision: whatever is closer than 2 m fades out by 0.8 m.
    fade_out = fade_out * smoothstep(VEG_NEAR_FROM, VEG_NEAR_TO, d);
    // Thinning by height above ground (whole instances, stable).
    let thin = in.inst_b.z >= veg.params.x;
    if (thin || fade_in <= 0.0 || fade_out <= 0.0) {
        out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.fade = vec2<f32>(0.0);
        return out;
    }

    let model = in.inst_b.w;
    let tint = srgb_to_linear(in.inst_tint.rgb);
    var world: vec3<f32>;
    var n = in.normal;
    if (kind == 5) {
        // Impostor: a quad turned toward the camera around the vertical.
        let to_cam = normalize(vec2<f32>(frame.camera_pos.x - base.x, frame.camera_pos.z - base.z) + vec2<f32>(1.0e-4, 0.0));
        let right = vec3<f32>(to_cam.y, 0.0, -to_cam.x);
        let species = floor(model / 3.0 + 0.01);
        var width = 0.5;
        if (species < 1.5) {
            width = 0.5;
        } else if (species < 2.5) {
            width = 0.72;
        } else {
            width = 0.48;
        }
        world = base + right * in.position.x * size * width + vec3<f32>(0.0, in.position.y * size, 0.0);
        n = vec3<f32>(to_cam.x, 0.0, to_cam.y);
        out.color = tint;
    } else {
        var p = in.position;
        if (kind == 2) {
            p = vec3<f32>(p.x, p.y * (0.8 + 0.4 * in.inst_a.z), p.z) * size;
        } else if (kind == 3) {
            p = p * size;
            // Draped beyond the volume distance.
            let keep = 1.0 - smoothstep(veg.params.z, veg.params.z * 1.1, d);
            p.y = p.y * max(keep, 0.08);
        } else if (kind == 4) {
            let keep = 1.0 - smoothstep(veg.params.z, veg.params.z * 1.1, d);
            var y = p.y * in.inst_a.z;
            if (y > 0.0) {
                y = y * max(keep, 0.15);
            }
            p = vec3<f32>(p.x * size, y, p.z * size);
        } else {
            p = p * size;
            // Gentle sway of the crowns, off with prefers-reduced-motion,
            // wider in the wind (US-30: gain `veg.info.w`, 1 when calm).
            if (kind == 0 && veg.info.w > 0.5 && in.part > 0.5) {
                let phase = base.x * 0.13 + base.z * 0.17;
                let amp = 0.012 * size * in.position.y * in.position.y * veg.info.w;
                p.x = p.x + sin(frame.params.x * 1.1 + phase) * amp;
                p.z = p.z + cos(frame.params.x * 0.9 + phase * 1.3) * amp * 0.6;
            }
        }
        let c = cos(in.inst_a.y);
        let s = sin(in.inst_a.y);
        var off = vec3<f32>(c * p.x - s * p.z, p.y, s * p.x + c * p.z);
        // US-30: in the wind the crowns lean downwind, with gusts.
        if (kind == 0 && veg.info.w > 1.0 && in.part > 0.5 && length(frame.wind.xy) > 0.01) {
            let dir = normalize(frame.wind.xy);
            let gust = 0.75 + 0.25 * sin(frame.params.x * 1.7 + base.x * 0.05 + base.z * 0.04);
            let bend = 0.02 * (veg.info.w - 1.0) * size * in.position.y * in.position.y * gust;
            off = off + vec3<f32>(dir.x, 0.0, dir.y) * bend;
        }
        n = vec3<f32>(c * n.x - s * n.z, n.y, s * n.x + c * n.z);
        if (kind >= 2) {
            // Stones and slabs follow the slope.
            off.y = off.y + in.inst_b.x * off.x + in.inst_b.y * off.z;
        }
        world = base + off;
        if (kind == 0 && in.part < 0.5) {
            out.color = vec3<f32>(0.115, 0.075, 0.045);
        } else {
            out.color = tint;
        }
    }
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = n;
    out.fade = vec2<f32>(select(1.0, fade_in, band > 0), fade_out);
    out.local = vec4<f32>(in.position.x, in.position.y, model, in.part);
    return out;
}

@fragment
fn fs_veg(in: VegOut) -> @location(0) vec4<f32> {
    let b = veg_bayer(in.clip.xy);
    // Band fading in: the complementary pixels of the one fading out.
    if (in.fade.x < 0.999 && b < 1.0 - in.fade.x) {
        discard;
    }
    if (b >= in.fade.y) {
        discard;
    }
    let kind = i32(veg.info.x + 0.5);
    // US-22: no collision with the runner, so trees and blocks fade around
    // its torso and in the cylinder between the camera and its bust, with
    // the same dithered law as the fade near the camera. Scree and névés
    // (kinds 3 and 4) keep their place.
    if (veg.runner.w > 0.5 && kind != 3 && kind != 4) {
        let torso = veg.runner.xyz;
        var keep = smoothstep(VEG_TORSO_INNER, VEG_TORSO_OUTER, distance(in.world, torso));
        let eye = frame.camera_pos.xyz;
        let axis = torso - eye;
        let u = clamp(dot(in.world - eye, axis) / max(dot(axis, axis), 1.0e-4), 0.0, 1.0);
        let off = distance(in.world, eye + axis * u);
        keep = min(keep, smoothstep(VEG_CYLINDER_INNER, VEG_CYLINDER_OUTER, off));
        if (b >= keep) {
            discard;
        }
    }
    let view_dir = normalize(frame.camera_pos.xyz - in.world);
    var n = normalize(in.normal);
    var color = in.color;
    if (kind == 5) {
        // Silhouette of the species, lit with a rounded fake normal.
        let x = in.local.x;
        let y = in.local.y;
        let species = floor(in.local.z / 3.0 + 0.01);
        var inside = false;
        var nx = 0.0;
        var trunk = false;
        if (species < 1.5) {
            let start = 0.14;
            let half = 0.5 * clamp((1.0 - y) / (1.0 - start), 0.0, 1.0);
            let ragged = 0.06 * sin(y * 47.0 + in.local.z) * (1.0 - y);
            inside = y > start && abs(x) < half + ragged;
            nx = x / max(half, 0.02);
        } else {
            var cy = 0.66;
            var ry = 0.32;
            if (species > 2.5) {
                cy = 0.84;
                ry = 0.15;
            }
            let e = vec2<f32>(x / 0.5, (y - cy) / ry);
            let r = length(e) + 0.05 * sin(atan2(e.y, e.x) * 7.0 + in.local.z);
            inside = r < 1.0;
            nx = e.x;
        }
        if (!inside) {
            trunk = y < 0.6 && abs(x) < 0.035;
            if (!trunk) {
                discard;
            }
            color = vec3<f32>(0.115, 0.075, 0.045);
            nx = x / 0.035;
        }
        let right = vec3<f32>(n.z, 0.0, -n.x);
        let k = clamp(nx, -1.0, 1.0);
        n = normalize(right * k * 0.8 + vec3<f32>(0.0, 0.35, 0.0) + n * sqrt(max(1.0 - k * k, 0.05)));
        if (!trunk) {
            color = color * mix(0.65, 1.0, clamp(y * 1.2, 0.0, 1.0));
        }
    } else {
        if (dot(n, view_dir) < 0.0) {
            n = -n;
        }
        if (kind == 4) {
            // A névé is lit like the snow it lies on: no dark rim.
            n = normalize(mix(n, vec3<f32>(0.0, 1.0, 0.0), 0.65));
        }
        if (kind == 0 && in.local.w > 0.5) {
            // Inner crown darker toward the bottom.
            color = color * mix(0.6, 1.0, clamp(in.local.y * 1.25, 0.0, 1.0));
        }
    }
    let sun = normalize(frame.sun_dir.xyz);
    let ndl = dot(n, sun);
    let wrap = clamp((ndl + 0.3) / 1.3, 0.0, 1.0);
    let ambient = frame.ambient.rgb + frame.bounce.rgb * clamp(n.y, 0.0, 1.0);
    let dist = distance(in.world, frame.camera_pos.xyz);
    var visibility = 1.0;
    if (dist < veg.params.y) {
        visibility = sun_visibility(in.world, n, sun);
    }
    let lambert = max(ndl, 0.0) / 1.3;
    let tail = wrap - lambert;
    let direct = lambert * visibility + tail * mix(0.4, 1.0, visibility);
    var lit = color * (ambient + frame.sun_light.rgb * direct);
    let fog = fog_amount(in.world);
    lit = mix(lit, haze_color(-view_dir), fog);
    return vec4<f32>(lit, 1.0);
}
