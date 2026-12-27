// All passes operate in physical attachment pixels before the HUD.
struct Params {
    inverse_projection: mat4x4f,
    previous_clip_from_current: mat4x4f,
    viewport: vec4f, // normalized min and max
    effects: vec4f,  // occlusion, bloom, AA mode, valid history
    occlusion_shape: vec4f, // falloff near and far, stride, atmosphere (0 off, 1–3)
    view_to_world: mat4x4f,
    sun: vec4f, // toward the sun, seconds
    sky: vec4f, // mist floor, night, closed cloud, lightning
    fall: vec4f, // rain, snow, blown sand, depth taps
    daylight: vec4f, // colour of the hour, symmetric bloom tap pairs
    bolt: vec4f, // tip of the latest bolt, brightness
};
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(3) var depth: texture_depth_2d;
@group(0) @binding(4) var horizontal: texture_2d<f32>;
@group(0) @binding(5) var history: texture_2d<f32>;
@group(0) @binding(6) var clouds: texture_2d<f32>;
@group(0) @binding(7) var cloud_sampler: sampler;

struct Fullscreen {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}
@vertex
fn triangle(@builtin(vertex_index) i: u32) -> Fullscreen {
    let xy = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return Fullscreen(vec4f(xy[i],0,1),xy[i]*vec2f(0.5,-0.5)+0.5);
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

// Extract to a half-size target, averaging 2x2 source texels with each
// bilinear tap. The final vertical filter also upsamples the glow.
fn bloom_tap(input_tex: texture_2d<f32>, uv: vec2f, extract: bool) -> vec3f {
    let edge = min(0.5 / vec2f(textureDimensions(input_tex)),0.5*(params.viewport.zw-params.viewport.xy));
    let at = clamp(uv,params.viewport.xy+edge,params.viewport.zw-edge);
    let rgb = textureSampleLevel(input_tex,linear_sampler,at,0.0).rgb;
    if extract {
        let peak = max(rgb.r,max(rgb.g,rgb.b));
        // Snow and concrete can be as bright as a flash. Let hot, coloured
        // emitters spread while keeping a much narrower glow on pale ground.
        let chroma = peak - min(rgb.r,min(rgb.g,rgb.b));
        let intensity = smoothstep(0.72,0.99,peak) * smoothstep(0.34,0.74,luma(rgb));
        return rgb * intensity * mix(0.16,1.0,smoothstep(0.04,0.30,chroma));
    }
    return rgb;
}
fn blur(input_tex: texture_2d<f32>, uv: vec2f, axis: vec2f, extract: bool) -> vec3f {
    let d = axis * texel() * clamp(f32(textureDimensions(scene).y)/1080.0,1.0,2.5);
    var norm = 0.19648255;
    var sum = bloom_tap(input_tex,uv,extract)*norm;
    let offsets = array<f32,3>(1.4117647,3.2941176,5.1764706);
    let weights = array<f32,3>(0.29690696,0.09447040,0.01038136);
    let pairs = min(3,i32(params.daylight.w));
    for(var i=0; i<pairs; i++) {
        let delta = d*offsets[i];
        sum += weights[i]*(bloom_tap(input_tex,uv+delta,extract)+bloom_tap(input_tex,uv-delta,extract));
        norm += 2.0*weights[i];
    }
    return sum/norm;
}
@fragment
fn bloom_x(input: Fullscreen) -> @location(0) vec4f {
    return vec4f(blur(scene,input.uv,vec2f(1,0),true),1);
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
    // Every four samples reach all quadrants and both near and far occluders.
    let disk = array<vec2f,12>(
        vec2f(-0.16,0.16),vec2f(0.43,-0.27),vec2f(-0.29,-0.55),vec2f(0.30,0.94),
        vec2f(0.23,0.30),vec2f(-0.42,-0.08),vec2f(-0.15,0.54),vec2f(0.38,-0.80),
        vec2f(0.20,0.0),vec2f(0.02,-0.28),vec2f(0.66,0.24),vec2f(-0.72,0.32));
    var sum = 0.0;
    let samples = clamp(i32(params.fall.w),1,12);
    for(var i=0; i<samples; i++) {
        let sample_uv = bounded(uv+round(disk[i]*stride)*texel());
        let delta = view_point(clip_at(sample_uv))-p;
        let r = length(delta);
        sum += max(dot(normal,delta)/max(r,0.001)-0.10,0.0)*(1.0-smoothstep(shape.x,shape.y,r));
    }
    return min(0.39,sum*(params.effects.x/f32(samples)));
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
    let change = max(abs(luma(old.rgb)-luma(current)), 0.8 * max(diff.r,max(diff.g,diff.b)));
    let travel = length((old_uv-uv)/texel());
    if change >= 0.32 || travel >= 22.0 { return current; }
    let dx = vec2f(texel().x,0);
    let dy = vec2f(0,texel().y);
    let a = read_scene(uv+dx);
    let b = read_scene(uv-dx);
    let c = read_scene(uv+dy);
    let d = read_scene(uv-dy);
    let low = min(current,min(min(a,b),min(c,d)));
    let high = max(current,max(max(a,b),max(c,d)));
    let clipped = clamp(old.rgb,low,high);
    // A rotating turret or a moving soldier can occupy the old depth.
    // Compare with the locally clipped result to avoid dragging the previous
    // silhouette through a high-contrast edge, even with a stationary camera.
    let residual = abs(current-clipped);
    let moving = smoothstep(0.035,0.22,max(residual.r,max(residual.g,residual.b)));
    let weight = mix(0.82,0.12,moving)*(1.0-smoothstep(0.05,0.32,change))*(1.0-smoothstep(3.0,22.0,travel));
    // Restore local contrast lost to repeated bilinear reprojection. Limit
    // correction to the current neighborhood to avoid bright outlines.
    let detail = current-0.25*(a+b+c+d);
    let resolved = mix(current,clipped,weight);
    return clamp(resolved + detail*(0.16*weight),low,high);
}
// ---- Painted light -------------------------------------------------------
// One sky for every receiver. Terrain, units, buildings and water are lit by
// different shaders, so the clouds, mist and grade are resolved once, here,
// from scene depth instead of being repeated in each material.
const CLOUD_HEIGHT: f32 = 420.0;

fn hash21(p: vec2f) -> f32 {
    var q = fract(p.xyx * vec3f(0.1031,0.1030,0.0973));
    q += dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
fn value_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let t = f*f*f*(f*(f*6.0-15.0)+10.0);
    return mix(mix(hash21(i),hash21(i+vec2f(1,0)),t.x),
               mix(hash21(i+vec2f(0,1)),hash21(i+vec2f(1,1)),t.x),t.y);
}
// Bake three periodic octaves once. Each lookup during play is one filtered
// sample, including rays through the air. Weather changes the coverage curve.
fn cloud_octave(uv: vec2f, cells: f32, offset: f32) -> f32 {
    let p = uv*cells+offset;
    let i = floor(p);
    let j = i+1.0;
    let a = i-cells*floor(i/cells);
    let b = j-cells*floor(j/cells);
    let f = fract(p);
    let t = f*f*f*(f*(f*6.0-15.0)+10.0);
    return mix(mix(hash21(a),hash21(vec2f(b.x,a.y)),t.x),
               mix(hash21(vec2f(a.x,b.y)),hash21(b),t.x),t.y);
}
@fragment
fn cloud_density(input: Fullscreen) -> @location(0) f32 {
    return cloud_octave(input.uv,32.0,0.0)*0.62
         + cloud_octave(input.uv,69.0,19.7)*0.27
         + cloud_octave(input.uv,157.0,7.1)*0.11;
}
// Follow the sun ray up to the cloud layer, so a shadow slides over a roof
// and the ground behind it at the offset the sun angle demands.
fn cloud_at(world: vec3f) -> f32 {
    let sun = params.sun.xyz;
    let rise = (CLOUD_HEIGHT-world.y+params.sky.x)/max(sun.y,0.35);
    let p = (world.xz+sun.xz*rise+params.sun.w*vec2f(9.0,5.5))*0.0031;
    let n = textureSampleLevel(clouds,cloud_sampler,p/32.0,0.0).r;
    let lid = params.sky.z;
    return smoothstep(mix(0.55,0.10,lid),mix(0.70,0.46,lid),n);
}
fn painted_grade(c: vec3f) -> vec3f {
    // The 2003 palettes light shade with violet. Move only that small excess
    // of red and blue over green; saturated purple paint exceeds the limit.
    var rgb = c+vec3f(0,0.75,0)*clamp(min(c.r,c.b)-c.g,0.0,0.10);
    // Multiplicative tints and a power curve keep unexplored ground black.
    let y = luma(rgb);
    rgb *= mix(vec3f(0.96,1.00,1.05),vec3f(1.02,1.00,0.97),smoothstep(0.12,0.72,y));
    rgb = pow(max(rgb,vec3f(0)),vec3f(0.84));
    // Vibrance: lift muted colour, leave team paint and fire where they are.
    let grey = luma(rgb);
    let chroma = max(rgb.r,max(rgb.g,rgb.b))-min(rgb.r,min(rgb.g,rgb.b));
    rgb = mix(vec3f(grey),rgb,1.0+0.14*(1.0-smoothstep(0.12,0.62,chroma)));
    // Soft shoulder in place of a hard clip on snow and concrete.
    let over = max(rgb-0.80,vec3f(0));
    return min(rgb,vec3f(0.80))+0.20*(1.0-exp(-over*5.0));
}
// Drops between the eye and what it looks at: two to four sheets at growing
// distance, each hidden by whatever stands nearer. `slant` leans with the wind
// and fans out from the point straight below the camera.
fn falling(dir: vec3f, distance: f32, amount: f32, snow: bool) -> f32 {
    let right = params.view_to_world[0].xyz;
    let up = params.view_to_world[1].xyz;
    let fall = normalize(vec3f(0.17,-1.0,0.10));
    let along = fall-dir*dot(fall,dir);
    let drop = vec2f(dot(along,right),dot(along,up));
    let axis = drop/max(length(drop),0.05);
    let time = params.sun.w;
    var sum = 0.0;
    let layers = clamp(1+i32(params.occlusion_shape.w),2,4);
    let depths = array<f32,4>(130.0,195.0,292.5,438.75);
    for (var i=0; i<layers; i++) {
        let d = depths[i];
        if d > distance { break; }
        let q = vec2f(dot(dir,right),dot(dir,up))*d/max(-dot(dir,params.view_to_world[2].xyz),0.2);
        let across = q.x*axis.y-q.y*axis.x;
        let down = dot(q,axis);
        if snow {
            let size = 5.5;
            var p = vec2f(across+sin(time*0.9+f32(i)*2.0+down*0.05)*2.2,down-time*(13.0+3.0*f32(i)))/size+f32(i)*17.3;
            let cell = floor(p);
            let h = hash21(cell);
            let at = vec2f(0.25)+0.5*vec2f(h,fract(h*57.3));
            let r = length(fract(p)-at)*size;
            let grain = d*0.0011+0.22;
            sum += step(1.0-0.75*amount,fract(h*91.7))*(1.0-smoothstep(grain*0.5,grain*1.7,r));
        } else {
            let wide = 0.62+0.0022*d;
            let lane = floor(across/wide);
            let h = hash21(vec2f(lane,f32(i)*31.7));
            let long = 30.0;
            let y = (down-time*(190.0+60.0*h))/long+h*91.0;
            let k = hash21(vec2f(lane+f32(i)*7.0,floor(y)));
            let f = fract(y);
            let body = smoothstep(0.0,0.30,f)*(1.0-smoothstep(0.32,0.40,f));
            let x = abs(fract(across/wide)-0.5);
            sum += step(1.0-0.42*amount,k)*body*(1.0-smoothstep(0.05,0.26,x))*(0.9-0.10*f32(i));
        }
    }
    return sum;
}
// Drops bursting on whatever they land on, as short-lived rings.
fn splashes(p: vec2f, amount: f32, distance: f32) -> f32 {
    let near = 1.0-smoothstep(260.0,520.0,distance);
    if near <= 0.0 { return 0.0; }
    var sum = 0.0;
    for (var i=0; i<2; i++) {
        let q = p/3.6+f32(i)*13.7;
        let cell = floor(q);
        let h = hash21(cell);
        let beat = params.sun.w*(2.6+h)+h*19.0;
        let k = hash21(cell+floor(beat)*3.1);
        let age = fract(beat);
        let at = vec2f(0.3)+0.4*vec2f(k,fract(k*37.0));
        let r = length(fract(q)-at)*3.6;
        sum += step(1.0-0.65*amount,fract(k*71.0))*(1.0-age)*(1.0-smoothstep(0.10,0.34,abs(r-0.2-0.9*age)));
    }
    return sum*near;
}
// Lightning is drawn where the pixel's ray passes near a jagged line from the
// cloud to the tip it struck.
fn lightning(eye: vec3f, dir: vec3f, distance: f32) -> f32 {
    if params.bolt.w <= 0.0 { return 0.0; }
    let tip = params.bolt.xyz;
    var near = 1e6;
    var a = tip;
    // Keep the endpoints and large bends fixed across quality changes.
    let stride = 4-clamp(i32(params.occlusion_shape.w),1,3);
    for (var i=stride; i<=18; i+=stride) {
        let t = pow(f32(i)/18.0,1.5);
        let sway = vec2f(hash21(tip.xz+f32(i)*3.7),hash21(tip.zx+f32(i)*5.9))-0.5;
        let b = vec3f(tip.x+sway.x*(9.0+60.0*t)*min(f32(i)*0.4,1.0)+t*30.0,tip.y+t*430.0,tip.z+sway.y*(9.0+60.0*t)*min(f32(i)*0.4,1.0));
        // Closest approach of the view ray to this stretch.
        let ab = b-a;
        let w = eye-a;
        let across = ab-dir*dot(ab,dir);
        let s = saturate(dot(w,across)/max(dot(across,across),0.01));
        let c = a+ab*s-eye;
        let along = dot(c,dir);
        if along > 0.0 && along < distance+6.0 { near = min(near,length(c-dir*along)); }
        a = b;
    }
    return params.bolt.w*(1.7*exp(-near*near*3.2)+0.38*exp(-near*0.14));
}
// Fire, beacons and other bright emitters keep their own colour.
fn emits(color: vec3f) -> f32 {
    let peak = max(color.r,max(color.g,color.b));
    return smoothstep(0.82,1.0,peak)*smoothstep(0.25,0.60,peak-min(color.r,min(color.g,color.b)));
}
// The light every receiver shares: clouds overhead, then the hour and storm.
fn under_sky(color: vec3f, coverage: f32, emitter: f32) -> vec3f {
    let night = params.sky.y;
    let cloud = coverage*(1.0-emitter)*mix(1.0,0.35,night);
    let lit = color*mix(vec3f(1.04,1.02,0.98),vec3f(0.66,0.71,0.79),cloud*mix(1.0,0.86,params.sky.z));
    let hour = params.daylight.rgb*mix(vec3f(1),vec3f(0.80,0.88,0.96),params.fall.x)*mix(vec3f(1),vec3f(1.0,0.86,0.66),params.fall.z);
    return lit*mix(hour,vec3f(1),max(emitter,0.7*night)) + color*vec3f(0.75,0.85,1.10)*params.sky.w*(1.0-emitter);
}
fn even_cover() -> f32 { return mix(0.18,0.88,params.sky.z); }
// `bare` is how much of the surface smoke leaves in sight. Smoke hangs far in
// front of it, so the surface's haze and cloud shadow must not fall on smoke:
// a tall column would change colour where the ground behind it meets the sky.
fn painted_light(color: vec3f, view_pos: vec3f, bare: f32) -> vec3f {
    let world = (params.view_to_world*vec4f(view_pos,1)).xyz;
    let eye = params.view_to_world[3].xyz;
    let ray = world-eye;
    let distance = max(length(ray),0.001);
    let dir = ray/distance;
    let night = params.sky.y;
    let y = luma(color);
    let rain = params.fall.x;
    let snow = params.fall.y;
    let sand = params.fall.z;
    // Shroud is painted into the scene. Fade air with it, so mist never
    // outlines terrain the player has not scouted.
    let seen = smoothstep(0.015,0.16,y);

    let emitter = emits(color);
    let atmosphere = params.occlusion_shape.w;
    var coverage = even_cover();
    if atmosphere >= 2.0 && bare > 0.0 { coverage = mix(coverage,cloud_at(world),bare); }
    var lit = under_sky(color,coverage,emitter);
    if rain > 0.0 && atmosphere >= 2.0 {
        lit += vec3f(0.30,0.34,0.38)*luma(params.daylight.rgb)*0.87*splashes(world.xz,rain,distance)*seen*bare;
    }

    // Mist settles on low ground: exponential in height, integrated in closed
    // form from the eye, plus a thin haze that grows with distance.
    let scale = mix(42.0,70.0,max(rain,sand));
    let low = max(world.y-params.sky.x,0.0);
    let high = max(eye.y-params.sky.x,low+1.0);
    // Light uses one midpoint sample with a rational falloff.
    var column: f32;
    if atmosphere >= 2.0 {
        column = scale*(exp(-low/scale)-exp(-high/scale))/(high-low);
    } else {
        let mid = (low+high)/(2.0*scale);
        column = 1.0/(1.0+mid+0.5*mid*mid);
    }
    // Sand comes in streamers, torn along the wind.
    var thick = 1.0+2.2*rain+3.0*snow;
    if sand > 0.0 {
        let drift = world.xz*vec2f(0.006,0.013)-params.sun.w*vec2f(0.55,0.10);
        var streak: f32;
        if atmosphere >= 2.0 {
            streak = value_noise(drift+0.8*value_noise(drift*2.3))*0.65+value_noise(drift*3.7)*0.35;
        } else {
            streak = value_noise(drift);
        }
        thick += sand*(4.0+20.0*streak*streak);
    }
    let depth = 0.0008*column*distance*thick+0.00030*max(distance-420.0,0.0);
    let air = (1.0-exp(-depth))*seen*bare;

    // March the lit fraction of the last stretch of air. Gaps between clouds
    // read as slanted shafts because each step samples along the sun ray.
    if air >= 0.002 {
        var open = 1.0-coverage;
        if atmosphere >= 3.0 {
            open = 0.0;
            let reach = min(distance,150.0/max(-dir.y,0.18));
            for (var i=0; i<6; i++) {
                open += 1.0-cloud_at(world-dir*(reach*(f32(i)+0.5)/6.0));
            }
            open /= 6.0;
        }
        let toward = saturate(dot(dir,params.sun.xyz)*0.5+0.5);
        var day_air = mix(vec3f(0.56,0.71,0.82),vec3f(1.0,0.90,0.70),toward*toward*0.8+0.16*open);
        day_air = mix(day_air,vec3f(0.50,0.56,0.61),max(rain,snow));
        day_air = mix(day_air,vec3f(0.86,0.66,0.42),sand);
        let sky = mix(day_air*params.daylight.rgb,vec3f(0.10,0.16,0.27),night);
        lit = mix(lit,sky+0.25*params.sky.w,air*mix(mix(0.45,1.0,open),1.0,max(sand,rain)));
    }
    if rain > 0.0 { lit += vec3f(0.62,0.70,0.78)*0.19*luma(params.daylight.rgb)*falling(dir,distance,rain,false)*seen; }
    if snow > 0.0 { lit = mix(lit,vec3f(0.95,0.97,1.0)*max(luma(params.daylight.rgb),0.3),saturate(0.85*falling(dir,distance,snow,true))*seen); }
    let bolt = lightning(eye,dir,distance)*seen;
    lit += vec3f(0.72,0.82,1.0)*bolt;
    return painted_grade(lit);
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
    // Alpha is what smoke has left in sight. Corners behind it stay unseen.
    let bare = saturate(center.a);
    let shadow = (1.0-smoothstep(0.58,0.98,luma(color)))*bare*bare;
    if params.effects.x > 0.0 && clip.z < 1.0 && shadow > 0.0 {
        color *= 1.0-occlusion(uv,view_point(clip))*shadow;
    }
    if params.occlusion_shape.w > 0.0 {
        if clip.z < 1.0 { color = painted_light(color,view_point(clip),bare); }
        else { color = painted_grade(mix(under_sky(color,even_cover(),emits(color)),color,bare)); }
    }
    if params.effects.y > 0.0 {
        let glow = blur(horizontal,uv,vec2f(0,1),false);
        // Overlapping bursts should not paint a second white veil over units.
        color += glow*(params.effects.y/(1.0+1.6*luma(glow)))*(1.0-saturate(color));
    }
    return Result(vec4f(color,1.0),saved);
}
@fragment
fn temporal(input: Fullscreen) -> Result { return resolve(input.pos); }
@fragment
fn finish(input: Fullscreen) -> @location(0) vec4f { return resolve(input.pos).color; }
