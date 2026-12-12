// Rain or snow around the camera (US-30), appended to shader.wgsl (frame
// uniforms: camera, time, light, weather, wind). One instanced draw of
// camera-facing quads, no vertex buffer: each instance hashes its index to
// a point of a world-fixed lattice that falls and drifts with the wind,
// wrapped into a box centred on the camera. Rain: thin streaks along the
// velocity; snow: soft round flakes that wobble. US-35: `frame.weather.y`
// runs from 1 (rain) to 2 (snow); between them each particle is a flake
// with the snow share as probability (the phase 0 / 2 °C).

struct PrecipOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) snow: f32,
}

fn precip_pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn precip_hash3(i: u32) -> vec3<f32> {
    let a = precip_pcg(i);
    let b = precip_pcg(a);
    let c = precip_pcg(b);
    return vec3<f32>(f32(a >> 8u), f32(b >> 8u), f32(c >> 8u)) / 16777216.0;
}

@vertex
fn vs_precip(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> PrecipOut {
    let snow_share = clamp(frame.weather.y - 1.0, 0.0, 1.0);
    let snow = precip_hash3(ii ^ 0x9e3779b9u).y < snow_share;
    let box_m = select(36.0, 26.0, snow);
    let h = precip_hash3(ii);
    let t = frame.params.x;
    let cam = frame.camera_pos.xyz;
    var p = h * box_m + vec3<f32>(frame.wind.x * t, -frame.wind.z * t, frame.wind.y * t);
    if (snow) {
        p.x = p.x + 0.5 * sin(t * 0.9 + h.x * 40.0);
        p.z = p.z + 0.5 * cos(t * 0.7 + h.z * 40.0);
    }
    let local = (fract((p - cam) / box_m + vec3<f32>(0.5)) - vec3<f32>(0.5)) * box_m;
    let centre = cam + local;
    let to_cam = cam - centre;
    let dist = max(length(to_cam), 1.0e-3);
    let view = to_cam / dist;
    var axis: vec3<f32>;
    var half_len: f32;
    var half_w: f32;
    if (snow) {
        var right = cross(vec3<f32>(0.0, 1.0, 0.0), view);
        if (length(right) < 1.0e-3) {
            right = vec3<f32>(1.0, 0.0, 0.0);
        }
        right = normalize(right);
        axis = normalize(cross(view, right));
        half_w = 0.025 + 0.0012 * dist;
        half_len = half_w;
    } else {
        axis = normalize(vec3<f32>(frame.wind.x, -max(frame.wind.z, 0.1), frame.wind.y));
        half_w = 0.004 + 0.0008 * dist;
        half_len = 0.32;
    }
    var side = cross(axis, view);
    if (length(side) < 1.0e-3) {
        side = vec3<f32>(1.0, 0.0, 0.0);
    }
    side = normalize(side);
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let c = corners[vi];
    let world = centre + side * (c.x * half_w) + axis * (c.y * half_len);
    // Fade at the box's faces (no popping when a drop wraps) and very
    // close to the eye; then the fade with the camera's height.
    let edge = max(max(abs(local.x), abs(local.y)), abs(local.z)) / (0.5 * box_m);
    let near = smoothstep(0.4, 1.2, dist);
    var out: PrecipOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.uv = c;
    out.alpha = (1.0 - smoothstep(0.75, 1.0, edge)) * near * frame.weather.w * select(0.30, 0.85, snow);
    out.snow = select(0.0, 1.0, snow);
    return out;
}

@fragment
fn fs_precip(in: PrecipOut) -> @location(0) vec4<f32> {
    let light = frame.ambient.rgb + frame.bounce.rgb + frame.sun_light.rgb * 0.35;
    if (in.snow > 0.5) {
        let d = length(in.uv);
        let a = in.alpha * (1.0 - smoothstep(0.55, 1.0, d));
        return vec4<f32>(min(light * 1.6 + vec3<f32>(0.08), vec3<f32>(1.0)), a);
    }
    let a = in.alpha * (1.0 - abs(in.uv.x)) * (1.0 - smoothstep(0.6, 1.0, abs(in.uv.y)));
    return vec4<f32>(min(light * 1.1 + vec3<f32>(0.06, 0.07, 0.08), vec3<f32>(1.0)), a);
}
