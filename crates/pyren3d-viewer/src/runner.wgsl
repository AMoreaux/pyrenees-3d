// Trail runner (US-22), appended to shader.wgsl (frame uniforms, sun,
// shadow map, fog, srgb_to_linear). GPU skinning: four joints per vertex,
// joint matrices in the uniform below. One material: the trail outfit baked as vertex colours
// by tools/build_runner_glb.mjs (US-23), whose alpha is the tee-shirt mask:
// there the colour is `runner.tee`. Lit like the vegetation: sun with the
// terrain's cast shadows, sky ambient, bounce, haze.
//
// The shadow pipeline (`vs_runner_shadow`) draws the LOD1 mesh flattened
// along the sun onto the ground plane under the runner, with depth writes,
// so overlapping triangles darken once.

struct RunnerU {
    model: mat4x4<f32>,
    // Linear RGB of the tee-shirt, w: Outfit::detail_mask for the local runner.
    tee: vec4<f32>,
    // x fade-in alpha (dithered), y shadow opacity, z desaturation (other
    // players paused or without signal, US-24; 0 for the local runner).
    params: vec4<f32>,
    // Ground plane under the runner: xyz normal, w = dot(normal, point).
    plane: vec4<f32>,
    // Garment left/right, then pack left/right. Zero outside Aventure.
    snow: vec4<f32>,
    // RGB and trim, sleeve length, lower hem in undeformed coordinates.
    garment: array<vec4<f32>, 3>,
    joints: array<mat4x4<f32>, 64>,
}

@group(2) @binding(0)
var<uniform> runner: RunnerU;

struct RunnerIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) joints: vec4<u32>,
    @location(3) weights: vec4<f32>,
    // Linear RGB. Positive alpha selects the jersey, negative the scalp.
    @location(4) color: vec4<f32>,
}

struct RunnerOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) powder: vec4<f32>,
    @location(4) @interpolate(flat) body: u32,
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

// Apply the same expansion to the jacket and shadow. Keep shoulders,
// hands and poles attached to the original pose.
fn runner_position(in:RunnerIn) -> vec3<f32> {
    let p = in.position;
    if cretes() || runner.params.w<=0. { return p; }
    let chest = smoothstep(1.09,1.36,p.y)*(1.-smoothstep(1.41,1.51,p.y))
        *(1.-smoothstep(0.135,0.229,abs(p.x)))*smoothstep(-0.02,0.085,p.z);
    return p+vec3<f32>(0.,0.002,0.005)*chest*sin(frame.cover.w*2.7);
}

@vertex
fn vs_runner(in: RunnerIn, @builtin(vertex_index) index: u32) -> RunnerOut {
    var out: RunnerOut;
    let m = runner.model * runner_skin(in);
    let p = runner_position(in);
    out.normal = (m * vec4<f32>(in.normal, 0.0)).xyz;
    var depth = 0.;
    if any(runner.snow > vec4<f32>(0.)) {
        // Virtual collar and pack joints from outfit.rs. On the original
        // body mesh only the upper sleeves collect snow.
        let side = smoothstep(-0.035,0.035,p.x);
        var amount = 0.;
        if in.joints.x == 29u {
            amount = mix(runner.snow.w,runner.snow.z,side) * smoothstep(1.38,1.465,p.y);
        } else if in.joints.x == 28u {
            amount = mix(runner.snow.y,runner.snow.x,side);
        } else if p.y > 1.40 && p.y < 1.55 && abs(p.z) < 0.14 {
            let shoulder = smoothstep(0.10,0.16,abs(p.x)) * (1.-smoothstep(0.22,0.30,abs(p.x)));
            amount = mix(runner.snow.y,runner.snow.x,side) * shoulder;
        }
        depth = amount * smoothstep(0.16,0.78,normalize(out.normal).y);
    }
    out.powder = vec4<f32>(p,depth);
    let world = (m * vec4<f32>(p + in.normal * (depth * 0.009), 1.)).xyz;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.clip.z *= 1.-0.995*smoothstep(0.19,0.82,frame.passage.w);
    out.world = world;
    out.color = in.color;
    // The local wardrobe appends separate triangles for hair, tools and packs.
    out.body = select(0u,1u,index < u32(runner.params.w));
    return out;
}

// All measurements are in metres in the unposed mesh. Feather the edges
// by the projected pixel footprint so the trim stays stable during a stride.
fn stripe(d: f32, radius: f32, aa: f32) -> f32 {
    return 1.-smoothstep(radius-aa,radius+aa,abs(d));
}

// A triangle can straddle two materials. Interpolate the rest position
// instead of the vertex colours so the hem stays put during deep flexion.
fn shirt_edge(p: vec3<f32>) -> f32 {
    let neck = length(vec2<f32>(p.x,0.92*(p.z+0.042)));
    let collar = max(neck - 0.090,1.478-p.y);
    return min(collar,abs(runner.garment[1].w)-abs(p.x));
}

fn garment_color(p: vec3<f32>, base: vec3<f32>, aa: f32) -> vec3<f32> {
    let skin = runner.garment[0];
    let top = runner.garment[1];
    let bottom = runner.garment[2];
    let x = abs(p.x);
    let y = p.y;
    let ink = vec3<f32>(0.009,0.018,0.038);
    let ice = vec3<f32>(0.76,0.90,0.98);
    if y>=1.55 || x>=0.741 || y<0.17 { return base; }
    if y<1.045 {
        // Preserve the shoes and socks of the original mesh.
        if y<bottom.w - 0.125 { return base; }
        let edge = y-bottom.w;
        let hem = 1.-smoothstep(0.018-aa,0.018+aa,edge);
        let belt = smoothstep(1.017-aa,1.017+aa,y);
        var fabric = mix(bottom.rgb,ink,0.85*max(hem,belt));
        if bottom.w<0.80 {
            let outer = smoothstep(0.12,0.15,x);
            fabric = mix(fabric,ink,0.38*outer*stripe(p.z+0.010,0.031,aa));
            fabric = mix(fabric,ice,0.68*outer*stripe(edge-0.037,0.004,aa));
        }
        let leg = select(skin.rgb,vec3<f32>(0.012,0.34,0.39),bottom.w<0.2);
        return mix(leg,fabric,smoothstep(-aa,aa,edge));
    }
    if top.w==0. {
        // The Adventure starter top uses the avatar's underwear swatch.
        // On a bare torso both colours are identical.
        let band = min(0.195-x,min(y-1.24,1.37-y));
        let strap = min(0.028-abs(x-0.104),min(y-1.36,1.53-y));
        return mix(skin.rgb,top.rgb,smoothstep(-aa,aa,max(band,strap)));
    }
    let edge = shirt_edge(p);
    let trim = mix(ink,ice,skin.w);
    let cuff = 1.-smoothstep(0.016-aa,0.016+aa,edge);
    let hem = 1.-smoothstep(1.068-aa,1.068+aa,y);
    var fabric = select(top.rgb,runner.tee.rgb,top.w<0.);
    fabric = mix(fabric,ink,0.70*max(hem,cuff));
    fabric = mix(fabric,trim,stripe(edge-0.017,0.003,aa));
    if top.w>0.6 && p.z>0. {
        fabric = mix(fabric,trim,stripe(x,0.006,aa));
    }
    return mix(skin.rgb,fabric,smoothstep(-aa,aa,edge));
}

// Only the original scalp uses this mask. Keep the hairline in the same
// bind space as the brows, even on a large triangle across the temple.
fn scalp_color(p: vec3<f32>, hair: vec3<f32>, aa: f32) -> vec3<f32> {
    let temple = smoothstep(0.052,0.115,p.z);
    let hairline = 1.695 + 0.063*temple - 0.046*(1.-smoothstep(-0.09,0.005,p.z))
        + 0.006*smoothstep(0.006,0.052,abs(p.x));
    let sideburn = min(0.011-abs(p.z-0.037),p.y-1.656);
    let edge = max(p.y-hairline,sideburn);
    return mix(runner.garment[0].rgb,hair,smoothstep(-aa,aa,edge));
}

fn trail_details(p: vec3<f32>, base: vec3<f32>, aa: f32) -> vec3<f32> {
    let kit = u32(runner.tee.w);
    let x = abs(p.x);
    let y = p.y;
    let z = p.z;
    let ink = vec3<f32>(0.016,0.038,0.059);
    let ivory = vec3<f32>(0.99,0.85,0.58);
    let amber = vec3<f32>(1.,0.43,0.046);
    var c = base;
    if y > 1.54 {
        if (kit & 8u) != 0u {
            // The stock cap has its own dark material, independent of hair.
            if y > 1.71 && base.r < 0.035 {
                c = mix(mix(amber,runner.tee.rgb,0.36),ink,1.-smoothstep(1.738-aa,1.738+aa,y));
                if z < -0.07 { c = mix(c,ivory,stripe(x,0.032,aa)*stripe(y-1.742,0.009,aa)); }
            } else if z < -0.018 {
                c = mix(c,vec3<f32>(0.058,0.027,0.022),smoothstep(1.647-aa,1.667+aa,y+0.22*x));
            }
        }
    } else if (kit & 1u)!=0u && y>=1.045 && x<0.44 {
        let shirt = smoothstep(-aa,aa,shirt_edge(p));
        let shoulder = smoothstep(1.372-aa,1.372+aa,y-0.36*min(x,0.18));
        let side = smoothstep(0.113,0.142,x)*(1.-smoothstep(0.174,0.20,x))*(1.-smoothstep(1.21,1.37,y));
        var cloth = mix(c,ink,0.50*shoulder+0.77*side);
        cloth = mix(cloth,ink,stripe(y-1.083,0.022,aa));
        if abs(runner.garment[1].w)<0.6 {
            cloth = mix(cloth,ivory,stripe(x-0.346,0.007,aa));
        }
        if z < -0.045 && x<0.108 {
            // Twin peaks and a short reflective tab at the lower back.
            let ridge = max(1.315-0.85*abs(p.x+0.027),1.295-0.94*abs(p.x-0.046));
            let mark = stripe(y-ridge,0.012,aa)*smoothstep(1.232,1.253,y);
            let tab = stripe(x,0.056,aa)*stripe(y-1.119,0.008,aa);
            cloth = mix(cloth,ivory,max(tab,mark));
        } else if z>0.055 {
            cloth = mix(cloth,ink,stripe(x,0.009,aa)*smoothstep(1.29,1.315,y));
            cloth = mix(cloth,ivory,stripe(p.x-0.082,0.026,aa)*stripe(y-1.36,0.009,aa));
        }
        c = mix(c,cloth,shirt);
    } else if (kit & 4u)!=0u && y>runner.garment[2].w && y<1.045 {
        let edge = y-runner.garment[2].w;
        let panel = mix(ink,vec3<f32>(0.025,0.16,0.17),smoothstep(0.135,0.16,x));
        c = mix(c,mix(ink,panel,smoothstep(0.033,0.045,edge)),smoothstep(0.,aa,edge));
        c = mix(c,amber,stripe(edge-0.063,0.01,aa)*smoothstep(0.116,0.148,x));
    } else if (kit & 2u)!=0u && y<0.113 {
        let heel = 1.-smoothstep(-0.066,-0.032,z);
        let toe = smoothstep(0.128,0.155,z);
        c = mix(c,ink,0.86*max(heel,toe));
        let saddle = stripe(z-0.38*y,0.032,aa);
        c = mix(c,ink,0.82*saddle);
        let laces = stripe(abs(z-0.053)-0.02,0.006,aa)*smoothstep(0.062,0.081,y);
        c = mix(c,ivory,laces);
        c = mix(c,amber,heel*stripe(x-0.096,0.017,aa));
        c = mix(c,ivory,stripe(y-0.033,0.011,aa));
        c = mix(ink,c,smoothstep(0.016-aa,0.016+aa,y));
    } else if (kit & 6u)==6u && y<0.265 {
        c = mix(ink,ivory,stripe(y-0.241,0.009,aa));
        c = mix(c,amber,stripe(y-0.211,0.007,aa));
    }
    return c;
}

@fragment
fn fs_runner(in: RunnerOut) -> @location(0) vec4<f32> {
    if frame.photo_gain.w<0. {return vec4<f32>(0.);}
    if (runner_bayer(in.clip.xy) >= runner.params.x) {
        discard;
    }
    let view_dir = normalize(frame.camera_pos.xyz - in.world);
    var n = normalize(in.normal);
    let face = cross(dpdx(in.world),dpdy(in.world));
    let facet = face * inverseSqrt(max(1.e-20,dot(face,face)));
    if runner.params.w > 0. && diorama()>0. {
        n = normalize(mix(n,select(-facet,facet,dot(facet,n)>0.),0.82*diorama()));
    }
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }
    var color = mix(in.color.rgb, runner.tee.rgb, clamp(in.color.a, 0.0, 1.0));
    let footprint = max(length(dpdx(in.powder.xyz)),length(dpdy(in.powder.xyz)));
    var bind = in.powder.xyz;
    if diorama()>0. && bind.y > 1.54 {
        let neck = vec3<f32>(0.,1.56,0.);
        bind = neck + (bind-neck)/vec3<f32>(1.39,1.25,1.3);
    }
    if in.body != 0u {
        let aa = clamp(0.56*footprint,0.001,0.012);
        if in.color.a < 0. {
            color = scalp_color(bind,in.color.rgb,aa);
        } else {
            color = garment_color(in.powder.xyz,color,aa);
        }
    }
    if in.body != 0u && diorama()>0. && footprint<0.05 {
        let aa = clamp(0.56*footprint,0.001,0.016);
        let detail = trail_details(bind,color,aa);
        color = mix(color,detail,diorama()*(1.-smoothstep(0.02,0.05,footprint)));
    }
    if !cretes() && runner.params.w > 0. && footprint < 0.04 {
        let p = in.powder.xyz;
        let q = p.xz + p.y*vec2<f32>(0.57,0.92);
        let fine = 1.-smoothstep(0.002,0.014,footprint);
        let grain = ridge_noise(q*129.);
        let cloth = ridge_noise(q*vec2<f32>(54.,25.));
        if in.body != 0u {
            let trim = trail_details(p,color,clamp(footprint*0.58,0.001,0.015));
            color = mix(color,trim,0.39*(1.-smoothstep(0.014,0.04,footprint)));
        }
        if runner.garment[1].w!=0. && p.y>1.02 && p.y<1.53 && abs(p.x)<0.31 {
            let sweat = (1.-smoothstep(0.065,0.19,abs(p.x)+0.038*cloth))*smoothstep(1.13,1.42,p.y);
            let creases = sin(144.*p.y+11.*p.x+4.*cloth);
            color *= 1.+(grain-0.5)*0.21*fine+0.068*creases*fine-0.14*sweat-0.13*frame.pad1.w;
        } else if p.y<0.41 && abs(p.x)<0.25 {
            let dirt = smoothstep(0.37,0.78,cloth+grain*0.48-1.6*p.y);
            color = mix(color,vec3<f32>(0.099,0.058,0.025),dirt*(0.39+0.32*frame.pad1.w));
        }
    }
    if frame.photo_gain.w>0. && in.body!=0u && footprint<0.019 {
        let p=in.powder.xyz;
        let fibre=sin(p.x*980.+p.z*563.)*sin(p.y*903.+p.z*120.);
        let fold=ridge_noise(vec2<f32>(p.x+p.z,p.y)*vec2<f32>(13.,82.));
        let cloth=smoothstep(0.32,0.74,p.y)*(1.-smoothstep(1.46,1.54,p.y));
        color*=1.+cloth*(0.14*fold+0.085*fibre*(1.-smoothstep(0.001,0.004,footprint)));
    }
    if in.powder.w > 0. {
        // Bind-space grain stays attached to the fabric during the stride.
        let p = in.powder.xyz;
        let q = p.xz + p.y * vec2<f32>(0.38,0.62);
        let grain = ridge_noise(q * 43.) + 0.42 * ridge_noise(q * 132.);
        let settled = smoothstep(0.03,0.72,in.powder.w * (1. + 0.66 * grain));
        color = mix(color,vec3<f32>(0.84,0.92,1.) + grain * 0.07,settled);
    }
    let luma = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(color, vec3<f32>(luma), clamp(runner.params.z, 0.0, 1.0));
    let sun = normalize(frame.sun_dir.xyz);
    var local_light = vec3<f32>(0.);
    if frame.lantern.w != 0. {
        let delta = frame.lantern.xyz - in.world;
        let towards = delta / max(0.01, length(delta));
        local_light = lantern_light(in.world) * (0.10 + 0.90 * max(0., dot(n, towards)));
    }
    if frame.camp.w > 0. {
        let delta = frame.camp.xyz - in.world;
        let towards = delta / max(0.01, length(delta));
        local_light += hearth_light(in.world) * (0.10 + 0.90 * max(0., dot(n, towards)));
    }
    local_light *= color + vec3<f32>(0.12);
    let beam_light = headlamp_light(in.world,n)*(color+vec3<f32>(0.12));
    let ndl = dot(n, sun);
    let rim_light = 1.-smoothstep(0.08,0.5,abs(dot(n,view_dir)));
    let cave = color*(0.19+0.12*abs(n.y))+vec3<f32>(0.048,0.055,0.069)*rim_light;
    if cretes() {
        let plane = smoothstep(0.10,0.16,ndl);
        let edge = (1.0-smoothstep(0.04,0.29,dot(n,view_dir)))*smoothstep(0.1,0.7,ndl);
        let shade = mix(vec3<f32>(0.21,0.16,0.24),vec3<f32>(0.52),daylight());
        let beam = frame.sun_light.rgb * ridge_visibility(in.world,n,sun);
        let sky = (0.27+0.36*max(n.y,0.0))*frame.atmosphere.x;
        let fill = mix(vec3<f32>(1.),vec3<f32>(0.94,1.02,1.12)*(1.08+0.29*n.y+0.13*n.x),diorama());
        let ink = color * (shade*fill+sky+0.72*beam*plane) + vec3<f32>(0.008,0.011,0.029);
        let rim = edge*beam*0.52 + sky*0.09*smoothstep(0.66,1.0,1.0-dot(n,view_dir));
        return vec4<f32>(mix(ridge_tone(ink + rim + local_light)+beam_light,cave,frame.passage.w),1.0);
    }
    let wrap = clamp((ndl + 0.3) / 1.3, 0.0, 1.0);
    let ambient = frame.ambient.rgb + frame.bounce.rgb * clamp(n.y, 0.0, 1.0);
    let visibility = ridge_visibility(in.world, n, sun);
    let lambert = max(ndl, 0.0) / 1.3;
    let tail = wrap - lambert;
    let direct = lambert * visibility + tail * mix(0.4, 1.0, visibility);
    // A soft rim keeps the silhouette readable against the photo.
    let rim = pow(1.0 - clamp(dot(n, view_dir), 0.0, 1.0), 3.0) * 0.052;
    var lit = color * (ambient + frame.sun_light.rgb * direct) + vec3<f32>(rim) + local_light + beam_light;
    lit = mix(through_valley(mix(lit, haze_color(-view_dir), fog_amount(in.world)),in.world),cave,frame.passage.w);
    return vec4<f32>(lit, 1.0);
}

@vertex
fn vs_runner_shadow(in: RunnerIn) -> @builtin(position) vec4<f32> {
    let m = runner.model * runner_skin(in);
    let world = (m * vec4<f32>(runner_position(in), 1.0)).xyz;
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
