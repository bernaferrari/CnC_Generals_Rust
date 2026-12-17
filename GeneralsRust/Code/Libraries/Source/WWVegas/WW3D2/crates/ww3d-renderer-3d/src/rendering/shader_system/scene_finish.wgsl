// All passes operate in physical attachment pixels before the HUD.
struct Params {
    inverse_projection: mat4x4f,
    previous_clip_from_current: mat4x4f,
    viewport: vec4f, // normalized min and max
    effects: vec4f,  // occlusion, bloom, AA mode, valid history
    occlusion_shape: vec4f, // falloff near and far (view units), disk stride
};
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var depth: texture_depth_2d;
@group(0) @binding(4) var horizontal: texture_2d<f32>;
@group(0) @binding(5) var history: texture_2d<f32>;

@vertex
fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(xy[i],0,1);
}

fn texel() -> vec2f { return 1.0 / vec2f(textureDimensions(scene)); }
fn bounded(uv: vec2f) -> vec2f {
    return clamp(uv,params.viewport.xy+0.5*texel(),params.viewport.zw-0.5*texel());
}
fn inside(uv: vec2f) -> bool {
    return all(uv >= params.viewport.xy) && all(uv < params.viewport.zw);
}
fn read_scene(uv: vec2f) -> vec3f {
    return textureSampleLevel(scene, linear_sampler, bounded(uv), 0.0).rgb;
}
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.299,0.587,0.114)); }

// Separable Gaussian. Pair adjacent weights with bilinear sampling; neither
// axis uses a reduced-resolution target. Keep the apparent width at 4K.
fn bloom_tap(input_tex: texture_2d<f32>, uv: vec2f, extract: bool) -> vec3f {
    let rgb = textureSampleLevel(input_tex,linear_sampler,bounded(uv),0.0).rgb;
    if extract {
        let peak = max(rgb.r,max(rgb.g,rgb.b));
        return rgb * smoothstep(0.62,1.0,peak) * smoothstep(0.24,0.82,luma(rgb));
    }
    return rgb;
}
fn blur(input_tex: texture_2d<f32>, uv: vec2f, axis: vec2f, extract: bool) -> vec3f {
    let d = axis * texel() * clamp(f32(textureDimensions(scene).y)/1080.0,1.0,2.5);
    var sum = bloom_tap(input_tex,uv,extract)*0.19648255;
    let offsets = array<f32,3>(1.4117647,3.2941176,5.1764706);
    let weights = array<f32,3>(0.29690696,0.09447040,0.01038136);
    for(var i=0; i<3; i++) {
        let delta = d*offsets[i];
        sum += weights[i]*(bloom_tap(input_tex,uv+delta,extract)+bloom_tap(input_tex,uv-delta,extract));
    }
    return sum;
}
@fragment
fn bloom_x(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return vec4f(blur(scene,p.xy*texel(),vec2f(1,0),true),1);
}

fn clip_at(uv: vec2f) -> vec4f {
    let local = (uv-params.viewport.xy)/(params.viewport.zw-params.viewport.xy);
    return vec4f(local*vec2f(2,-2)+vec2f(-1,1),textureLoad(depth,vec2i(uv/texel()),0),1);
}
fn view_point(clip: vec4f) -> vec3f {
    let v = params.inverse_projection*clip;
    return v.xyz / max(v.w,0.000001);
}
fn nearer(a: vec3f, b: vec3f) -> vec3f {
    return select(b,a,dot(a,a)<dot(b,b));
}
fn occlusion(uv: vec2f, p: vec3f) -> f32 {
    let dx = vec2f(texel().x,0);
    let dy = vec2f(0,texel().y);
    // Reconstruct a local plane from the shorter differences at silhouettes.
    let x = nearer(view_point(clip_at(bounded(uv+dx)))-p,p-view_point(clip_at(bounded(uv-dx))));
    let y = nearer(view_point(clip_at(bounded(uv+dy)))-p,p-view_point(clip_at(bounded(uv-dy))));
    let n = cross(y,x);
    let normal = n*inverseSqrt(max(dot(n,n),1e-14));
    let shape = params.occlusion_shape;
    let stride = clamp(shape.z/max(length(x),0.001),3.0,48.0);
    let disk = array<vec2f,12>(
        vec2f(0.20,0.0),vec2f(-0.16,0.16),vec2f(0.02,-0.28),vec2f(0.23,0.30),
        vec2f(-0.42,-0.08),vec2f(0.43,-0.27),vec2f(-0.15,0.54),vec2f(-0.29,-0.55),
        vec2f(0.66,0.24),vec2f(-0.72,0.32),vec2f(0.38,-0.80),vec2f(0.30,0.94));
    var sum = 0.0;
    for(var i=0; i<12; i++) {
        let sample_uv = bounded(uv+round(disk[i]*stride)*texel());
        let delta = view_point(clip_at(sample_uv))-p;
        let r = length(delta);
        sum += max(dot(normal,delta)/max(r,0.001)-0.10,0.0)*(1.0-smoothstep(shape.x,shape.y,r));
    }
    return min(0.39,sum*(params.effects.x/12.0));
}
fn spatial(uv: vec2f, center: vec4f) -> vec3f {
    let step = texel();
    let nw = read_scene(uv-step);
    let ne = read_scene(uv+vec2f(step.x,-step.y));
    let sw = read_scene(uv+vec2f(-step.x,step.y));
    let se = read_scene(uv+step);
    let a = luma(nw);
    let b = luma(ne);
    let c = luma(sw);
    let d = luma(se);
    let lo = min(luma(center.rgb),min(min(a,b),min(c,d)));
    let hi = max(luma(center.rgb),max(max(a,b),max(c,d)));
    if hi-lo < max(0.032,hi*0.125) { return center.rgb; }

    // Trace along the edge, rejecting candidates outside local contrast.
    let dir = vec2f(c+d-a-b, a+c-b-d);
    let reduce = max((a+b+c+d)*0.03125, 0.008);
    let span = step * clamp(dir/(min(abs(dir.x),abs(dir.y))+reduce),vec2f(-6),vec2f(6));
    let inner = 0.5*(read_scene(uv-span/6.0)+read_scene(uv+span/6.0));
    let wide = inner*0.5 + 0.25*(read_scene(uv-span*0.5)+read_scene(uv+span*0.5));
    let y = luma(wide);
    let aa = select(wide,inner,y<lo || y>hi);
    return mix(center.rgb,aa,0.78);
}

// Store pre-bloom RGB and clip W. Reprojection follows the actual jittered
// camera, including viewport offsets. Reject newly exposed surfaces.
fn accumulate(uv: vec2f, clip: vec4f, current: vec3f) -> vec3f {
    if params.effects.w == 0.0 || clip.z >= 1.0 {
        return spatial(uv,vec4f(current,1));
    }
    let prev = params.previous_clip_from_current*clip;
    if prev.w <= 0.00001 { return current; }
    let local = prev.xy/prev.w*vec2f(0.5,-0.5)+0.5;
    let old_uv = mix(params.viewport.xy,params.viewport.zw,local);
    if !inside(old_uv) { return current; }
    let old = textureSampleLevel(history,linear_sampler,bounded(old_uv),0.0);
    let expected = prev.w / max((params.inverse_projection*clip).w,0.000001);
    if abs(expected-old.a)>max(0.08,0.003*expected) {
        // A depth discontinuity rejects history, but still needs coverage.
        return spatial(uv,vec4f(current,1));
    }
    // A hot flash can replace cool smoke without changing luminance.
    // Suppress the old hue and skip neighborhood reads at zero weight.
    let diff = abs(old.rgb - current);
    let change = max(abs(luma(old.rgb)-luma(current)), 0.65 * max(diff.r,max(diff.g,diff.b)));
    let travel = length((old_uv-uv)/texel());
    if change >= 0.48 || travel >= 26.0 { return current; }
    let dx = vec2f(texel().x,0);
    let dy = vec2f(0,texel().y);
    let a = read_scene(uv+dx);
    let b = read_scene(uv-dx);
    let c = read_scene(uv+dy);
    let d = read_scene(uv-dy);
    let low = min(current,min(min(a,b),min(c,d)));
    let high = max(current,max(max(a,b),max(c,d)));
    let clipped = clamp(old.rgb,low,high);
    let weight = 0.82*(1.0-smoothstep(0.06,0.48,change))*(1.0-smoothstep(3.0,26.0,travel));
    // Restore local contrast lost to repeated bilinear reprojection. Limit
    // correction to the current neighborhood to avoid bright outlines.
    let detail = current-0.25*(a+b+c+d);
    let resolved = mix(current,clipped,weight);
    return clamp(resolved + detail*(0.16*weight),low,high);
}
struct Result {
    @location(0) color: vec4f,
    @location(1) saved: vec4f,
};
fn resolve(pos: vec4f) -> Result {
    let uv = pos.xy*texel();
    let center = textureLoad(scene,vec2i(pos.xy),0);
    if !inside(uv) { return Result(center,vec4f(0)); }
    let clip = clip_at(uv);
    var color = center.rgb;
    if params.effects.z == 1.0 { color = spatial(uv,center); }
    if params.effects.z == 2.0 { color = accumulate(uv,clip,color); }
    let saved = vec4f(color, min(65504.0,1.0/max((params.inverse_projection*clip).w,0.000001)));
    let shadow = 1.0-smoothstep(0.58,0.98,luma(color));
    if params.effects.x > 0.0 && clip.z < 1.0 && shadow > 0.0 {
        color *= 1.0-occlusion(uv,view_point(clip))*shadow;
    }
    if params.effects.y > 0.0 {
        let glow = blur(horizontal,uv,vec2f(0,1),false);
        color += glow*params.effects.y*(1.0-saturate(color));
    }
    return Result(vec4f(color,center.a),saved);
}
@fragment
fn temporal(@builtin(position) pos: vec4f) -> Result { return resolve(pos); }
@fragment
fn finish(@builtin(position) pos: vec4f) -> @location(0) vec4f { return resolve(pos).color; }
