// Sun shadow map (US-18): depth of the terrain surface seen from the sun.
// Only the depth is written; there is no fragment stage.

struct Light {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0)
var<uniform> light: Light;

@vertex
fn vs_shadow(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return light.view_proj * vec4<f32>(position, 1.0);
}
