// Other players far away (US-24, 80–400 m): a tinted impostor standing on
// a contact blob, appended to shader.wgsl (frame uniforms, fog). One
// instanced draw for all of them: 12 vertices per instance, the first 6 the
// blob flat on the ground, the last 6 a billboard turning about the
// vertical toward the camera. The silhouette is drawn in the fragment
// shader (head, torso in the outfit colour, legs in two poses), not read
// from an 8-direction atlas. Fades are dithered, like the runner's.

struct OtherIn {
    // xyz feet (east, up, north), w height of the figure, m.
    @location(0) feet: vec4<f32>,
    // Linear RGB of the outfit, w opacity.
    @location(1) colour: vec4<f32>,
    // x heading (rad), y desaturation, z pose (0 or 1).
    @location(2) extra: vec4<f32>,
}

struct OtherOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) colour: vec4<f32>,
    @location(3) extra: vec4<f32>,
    @location(4) blob: f32,
}

fn other_bayer(p: vec2<f32>) -> f32 {
    let x = u32(p.x) & 3u;
    let y = u32(p.y) & 3u;
    let b2_lo = ((x & 1u) ^ (y & 1u)) * 2u + (y & 1u);
    let b2_hi = (((x >> 1u) & 1u) ^ ((y >> 1u) & 1u)) * 2u + ((y >> 1u) & 1u);
    return (f32(4u * b2_lo + b2_hi) + 0.5) / 16.0;
}

@vertex
fn vs_other(@builtin(vertex_index) vi: u32, in: OtherIn) -> OtherOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let c = corners[vi % 6u];
    var out: OtherOut;
    let feet = in.feet.xyz;
    let h = in.feet.w;
    var world: vec3<f32>;
    if (vi < 6u) {
        // Blob: an ellipse 0.9 × 0.6 m along the heading, just above ground.
        let f = vec3<f32>(sin(in.extra.x), 0.0, cos(in.extra.x));
        let r = vec3<f32>(f.z, 0.0, -f.x);
        let v = c.y * 2.0 - 1.0;
        world = feet + r * (c.x * 0.32) + f * (v * 0.48) + vec3<f32>(0.0, 0.04, 0.0);
        out.uv = vec2<f32>(c.x, v);
        out.blob = 1.0;
    } else {
        let to_cam = frame.camera_pos.xyz - feet;
        let side = normalize(vec3<f32>(to_cam.z, 0.0, -to_cam.x) + vec3<f32>(1e-4, 0.0, 0.0));
        let half_w = h * 0.24;
        world = feet + side * (c.x * half_w) + vec3<f32>(0.0, c.y * h, 0.0);
        out.uv = vec2<f32>(c.x * half_w, c.y * h);
        out.blob = 0.0;
    }
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.colour = in.colour;
    out.extra = in.extra;
    return out;
}

// Distance to a segment.
fn other_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let t = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * t);
}

@fragment
fn fs_other(in: OtherOut) -> @location(0) vec4<f32> {
    let alpha = in.colour.w;
    if (in.blob > 0.5) {
        let r2 = dot(in.uv, in.uv);
        let a = alpha * 0.45 * clamp(1.0 - r2, 0.0, 1.0);
        if (r2 > 1.0 || other_bayer(in.clip.xy) >= a) {
            discard;
        }
        return vec4<f32>(0.02, 0.03, 0.05, 1.0);
    }
    if (other_bayer(in.clip.xy) >= alpha) {
        discard;
    }
    // Silhouette in metres (a 1.75 m figure).
    let p = in.uv;
    let stride = select(0.04, 0.16, in.extra.z > 0.5);
    let head = length(p - vec2<f32>(0.0, 1.62)) - 0.11;
    let torso = other_seg(p, vec2<f32>(0.0, 1.0), vec2<f32>(0.0, 1.42)) - 0.15;
    let leg_l = other_seg(p, vec2<f32>(-0.06, 0.95), vec2<f32>(-stride, 0.04)) - 0.065;
    let leg_r = other_seg(p, vec2<f32>(0.06, 0.95), vec2<f32>(stride, 0.04)) - 0.065;
    let arm_l = other_seg(p, vec2<f32>(-0.17, 1.38), vec2<f32>(-0.2 - stride * 0.5, 0.98)) - 0.05;
    let arm_r = other_seg(p, vec2<f32>(0.17, 1.38), vec2<f32>(0.2 + stride * 0.5, 0.98)) - 0.05;
    let legs = min(leg_l, leg_r);
    let body = min(min(torso, min(arm_l, arm_r)), min(head, legs));
    if (body > 0.0) {
        discard;
    }
    var colour = in.colour.rgb;
    if (head <= 0.0) {
        colour = vec3<f32>(0.55, 0.36, 0.26);
    } else if (legs <= 0.0 && torso > 0.0) {
        colour = vec3<f32>(0.035, 0.04, 0.05);
    }
    let luma = dot(colour, vec3<f32>(0.2126, 0.7152, 0.0722));
    colour = mix(colour, vec3<f32>(luma), clamp(in.extra.y, 0.0, 1.0));
    let sun = normalize(frame.sun_dir.xyz);
    let view_dir = normalize(frame.camera_pos.xyz - in.world);
    let facing = clamp(dot(normalize(vec3<f32>(view_dir.x, 0.0, view_dir.z)), vec3<f32>(sun.x, 0.0, sun.z)), -1.0, 1.0);
    let direct = max(sun.y, 0.0) * 0.4 + (facing * 0.5 + 0.5) * 0.6;
    var lit = colour * (frame.ambient.rgb + frame.sun_light.rgb * direct);
    lit = mix(lit, haze_color(-view_dir), fog_amount(in.world));
    return vec4<f32>(lit, 1.0);
}
