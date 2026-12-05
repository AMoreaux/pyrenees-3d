// Trail runner (US-22), appended to shader.wgsl (frame uniforms, sun,
// shadow map, fog, srgb_to_linear). GPU skinning: four joints per vertex,
// joint matrices in the uniform below (WebGL2: no storage buffer in the
// vertex stage). One material: the trail outfit baked as vertex colours
// by tools/build_runner_glb.mjs (US-23), whose alpha is the tee-shirt mask:
// there the colour is `runner.tee`. Lit like the vegetation: sun with the
// terrain's cast shadows, sky ambient, bounce, haze.
//
// The shadow pipeline (`vs_runner_shadow`) draws the LOD1 mesh flattened
// along the sun onto the ground plane under the runner, with depth writes,
// so overlapping triangles darken once.

struct RunnerU {
    model: mat4x4<f32>,
    // Linear RGB of the tee-shirt.
    tee: vec4<f32>,
    // x fade-in alpha (dithered), y shadow opacity, z desaturation (other
    // players paused or without signal, US-24; 0 for the local runner).
    params: vec4<f32>,
    // Ground plane under the runner: xyz normal, w = dot(normal, point).
    plane: vec4<f32>,
    joints: array<mat4x4<f32>, 32>,
}

@group(2) @binding(0)
var<uniform> runner: RunnerU;

struct RunnerIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) joints: vec4<u32>,
    @location(3) weights: vec4<f32>,
    // Linear RGB of the outfit, alpha the tee-shirt mask.
    @location(4) color: vec4<f32>,
}

struct RunnerOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
}

fn runner_skin(in: RunnerIn) -> mat4x4<f32> {
    return runner.joints[in.joints.x] * in.weights.x
        + runner.joints[in.joints.y] * in.weights.y
        + runner.joints[in.joints.z] * in.weights.z
        + runner.joints[in.joints.w] * in.weights.w;
}

fn runner_bayer(p: vec2<f32>) -> f32 {
    let x = u32(p.x) & 3u;
    let y = u32(p.y) & 3u;
    let b2_lo = ((x & 1u) ^ (y & 1u)) * 2u + (y & 1u);
    let b2_hi = (((x >> 1u) & 1u) ^ ((y >> 1u) & 1u)) * 2u + ((y >> 1u) & 1u);
    return (f32(4u * b2_lo + b2_hi) + 0.5) / 16.0;
}

@vertex
fn vs_runner(in: RunnerIn) -> RunnerOut {
    var out: RunnerOut;
    let m = runner.model * runner_skin(in);
    let world = (m * vec4<f32>(in.position, 1.0)).xyz;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = (m * vec4<f32>(in.normal, 0.0)).xyz;
    out.color = in.color;
    return out;
}

@fragment
fn fs_runner(in: RunnerOut) -> @location(0) vec4<f32> {
    if (runner_bayer(in.clip.xy) >= runner.params.x) {
        discard;
    }
    let view_dir = normalize(frame.camera_pos.xyz - in.world);
    var n = normalize(in.normal);
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }
    var color = mix(in.color.rgb, runner.tee.rgb, clamp(in.color.a, 0.0, 1.0));
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(color, vec3<f32>(luma), clamp(runner.params.z, 0.0, 1.0));
    let sun = normalize(frame.sun_dir.xyz);
    let ndl = dot(n, sun);
    let wrap = clamp((ndl + 0.3) / 1.3, 0.0, 1.0);
    let ambient = frame.ambient.rgb + frame.bounce.rgb * clamp(n.y, 0.0, 1.0);
    let visibility = sun_visibility(in.world, n, sun);
    let lambert = max(ndl, 0.0) / 1.3;
    let tail = wrap - lambert;
    let direct = lambert * visibility + tail * mix(0.4, 1.0, visibility);
    // A soft rim keeps the silhouette readable against the photo.
    let rim = pow(1.0 - clamp(dot(n, view_dir), 0.0, 1.0), 3.0) * 0.12;
    var lit = color * (ambient + frame.sun_light.rgb * direct) + vec3<f32>(rim);
    lit = mix(lit, haze_color(-view_dir), fog_amount(in.world));
    return vec4<f32>(lit, 1.0);
}

@vertex
fn vs_runner_shadow(in: RunnerIn) -> @builtin(position) vec4<f32> {
    let m = runner.model * runner_skin(in);
    let world = (m * vec4<f32>(in.position, 1.0)).xyz;
    let sun = normalize(frame.sun_dir.xyz);
    let n = runner.plane.xyz;
    let along = max(dot(n, sun), 0.08);
    let t = (dot(n, world) - runner.plane.w) / along;
    let flat = world - sun * t + n * 0.03;
    return frame.view_proj * vec4<f32>(flat, 1.0);
}

@fragment
fn fs_runner_shadow() -> @location(0) vec4<f32> {
    return vec4<f32>(0.02, 0.03, 0.05, runner.params.y);
}
