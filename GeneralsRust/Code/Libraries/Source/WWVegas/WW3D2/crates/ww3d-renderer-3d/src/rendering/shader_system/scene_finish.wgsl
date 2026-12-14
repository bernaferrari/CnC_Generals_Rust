// Scene-only edge filter. Read from a frozen copy before the 2D overlay.
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

@vertex
fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(xy[i],0,1);
}

fn read_scene(uv: vec2f) -> vec3f {
    return textureSampleLevel(scene, linear_sampler, uv, 0.0).rgb;
}

fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299,0.587,0.114));
}

@fragment
fn finish(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let step = 1.0 / vec2f(textureDimensions(scene));
    let uv = pos.xy * step;
    let center = textureLoad(scene, vec2i(pos.xy), 0);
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
    if hi-lo < max(0.032,hi*0.125) { return center; }

    // Trace along the edge, rejecting candidates outside local contrast.
    let dir = vec2f(c+d-a-b, a+c-b-d);
    let reduce = max((a+b+c+d)*0.03125, 0.008);
    let span = step * clamp(dir/(min(abs(dir.x),abs(dir.y))+reduce),vec2f(-6),vec2f(6));
    let inner = 0.5*(read_scene(uv-span/6.0)+read_scene(uv+span/6.0));
    let wide = inner*0.5 + 0.25*(read_scene(uv-span*0.5)+read_scene(uv+span*0.5));
    let y = luma(wide);
    let aa = select(wide,inner,y<lo || y>hi);
    // Keep thin geometry legible. Spill a little light from bright neighbors
    // into the darker side only, without raising the whole scene's exposure.
    let glow = max((nw+ne+sw+se)*0.25-center.rgb,vec3f(0)) * smoothstep(0.72,1.0,hi);
    return vec4f(mix(center.rgb,aa,0.78)+0.09*glow,center.a);
}
