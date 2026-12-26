struct Camera {
    view_proj: mat4x4f, view: mat4x4f, projection: mat4x4f, position: vec4f, time: f32,
};
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var shadow: texture_2d<f32>;
@group(1) @binding(1) var shadow_sampler: sampler;

struct ShadowPose { left: vec4f, right: vec4f, hip: vec4f, head: vec4f };
@group(3) @binding(0) var<storage, read> poses: array<ShadowPose>;

struct ProjectedVertex {
    @invariant @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) lift: f32,
    @location(2) receiver: vec3f,
    @location(3) @interpolate(flat) left: vec4f,
    @location(4) @interpolate(flat) right: vec4f,
    @location(5) @interpolate(flat) hip: vec4f,
    @location(6) @interpolate(flat) head: vec4f,
    @location(7) @interpolate(flat) opacity: f32,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>,
           @location(2) receiver: vec2f, @location(3) pose: u32, @location(4) opacity: f32) -> ProjectedVertex {
    return project_vertex(position, uv, receiver, pose, opacity);
}

fn project_vertex(position: vec3f, uv: vec2f, receiver: vec2f, pose: u32, opacity: f32) -> ProjectedVertex {
    let joints = poses[pose];
    // Shade the grass standing on the receiver as well. Keep the picture and
    // move only its depth toward the eye, by about the height of a blade.
    // Cached receiver geometry stays valid as ruts deepen. Bridges carry
    // zero scale, so the ground beneath them cannot move their shadows.
    var p = position;
    if receiver.y > 0. { p = ground_vertex(position); }
    let lift = receiver.x + (position.y - p.y) * receiver.y;
    var clip = camera.view_proj * vec4f(p, 1.0);
    let raised = camera.view_proj * vec4f(p + 4.5 * normalize(camera.position.xyz - p), 1.0);
    clip.z = raised.z / raised.w * clip.w;
    return ProjectedVertex(clip, uv, lift,
                           p, joints.left, joints.right, joints.hip, joints.head, opacity);
}

// Projected joints already carry their sun displacement. Evaluate one
// tapered, soft segment in receiver space without normalizing its axis.
fn cast_segment(p: vec3f, a: vec3f, b: vec3f, width: f32, pixel: f32) -> f32 {
    let axis = b.xz - a.xz;
    let t = saturate(dot(p.xz - a.xz, axis) / max(dot(axis, axis), 0.0001));
    let d = p.xz - mix(a.xz, b.xz, t);
    let height = mix(a.y, b.y, t) - p.y;
    let lift = max(height, 0.);
    let blur = min(width * 1.8, 0.35 * pixel + 0.065 * lift + width * 0.16);
    let outer = width + blur;
    let inner = max(0., width - blur);
    let visible = smoothstep(-width, -0.12 * width, height);
    return visible * (1. - smoothstep(inner * inner, outer * outer, dot(d, d)))
         / (1. + lift * 0.046);
}

@fragment
fn fs_main(in: ProjectedVertex) -> @location(0) vec4<f32> {
    // queueDecal covers whole terrain cells. Clamping the slightly gray
    // compressed border of ShadowI/ShadowD across the rest of a cell leaves
    // a moving rectangular seam. Fade only the outer half texel to white,
    // the neutral factor for W3D SC_MULTIPLICATIVE, independent of alpha.
    // Filter the authored silhouette in the existing pass. The larger of
    // the screen pixel and the penumbra determines the mip, so high shadows
    // stay soft when zoomed in. Leave a contact band for small terrain steps.
    let dimensions = textureDimensions(shadow, 0);
    let size = vec2<f32>(dimensions);
    let dx = dpdx(in.uv) * size;
    let dy = dpdy(in.uv) * size;
    let pixel = length(fwidth(in.receiver.xz));
    if in.left.w < -1.5 {
        // Work in the light-aligned receiver plane, with the trunk at zero.
        // The crown spreads around its projected center even at noon.
        let reach = in.left.x;
        let width = in.left.y;
        let p = (in.uv - 0.5) * vec2f(reach + width, width) + vec2f(0.5 * reach, 0.);
        let q = (p - vec2f(0.56 * reach, 0.)) / vec2f(0.39 * reach + 0.31 * width, 0.32 * width);
        let phase = in.left.z + 12.0 * q.x + 3.0 * q.y;
        let edge = length(q) + 0.09 * sin(phase) + 0.055 * cos(phase * 1.7 - 7.0 * q.y);
        let blur = clamp(pixel / width, 0.02, 0.18);
        let crown = 1.0 - smoothstep(0.63 - blur, 1.16 + blur, edge);
        let trunk = length(p - vec2f(clamp(p.x, 0., 0.55 * reach), 0.)) / width;
        let contact_shade = 1.0 - smoothstep(0.015, 0.065 + blur, trunk);
        let root = 1.0 - smoothstep(0.0, 0.21, length(p) / width);
        let shade = max(0.29 * crown, 0.31 * contact_shade) + 0.12 * root;
        return vec4f(vec3f(1.) - shade * vec3f(1., 0.96, 0.83), 1.);
    }
    if in.left.w < 0. {
        // Same receiver triangles and depth bias as the shadow. Split the
        // sole into a broad toe and heel, fading out below pixel resolution.
        let p = (in.uv - 0.5) * 2.8;
        let axis = in.left.xy;
        let q = vec2f(dot(p,vec2f(-axis.y,axis.x)),dot(p,axis));
        let toe = length((q-vec2f(0,0.24))*vec2f(1.5,1.0))-0.41;
        let heel = length((q+vec2f(0,0.39))*vec2f(1.2,1.0))-0.25;
        let coverage = 1.0-smoothstep(-0.08,0.08+pixel*0.45,min(toe,heel));
        // ImpactSurface, shared with ejecta and crater shading. Keep the
        // existing trail lifetime as the upper bound for soft ground.
        var imprint = vec3f(0.25);
        var lifetime = 5.0;
        switch u32(in.right.x) {
            case 1u: { imprint = vec3f(0.14,0.10,0.15); lifetime = 2.5; }
            case 2u: { imprint = vec3f(0.21,0.25,0.29); }
            case 3u: { imprint = vec3f(0.28,0.21,0.13); }
            case 4u: { imprint = vec3f(0.055); lifetime = 1.6; }
            default: {}
        }
        let fade = (1.0-smoothstep(0.2*lifetime,lifetime,camera.time-in.left.z))
            * (1.0-smoothstep(0.32,1.25,pixel)) * (1.0-smoothstep(0.24,0.8,abs(in.lift)));
        return vec4f(vec3f(1.0)-imprint*coverage*fade,1.0);
    }
    if in.left.w > 0. {
        let p = in.receiver;
        let spine = in.head.xyz - in.hip.xyz;
        let shoulders = in.hip.xyz + spine * 0.76;
        // The receiver covers complete terrain cells. Reject their empty
        // margins before evaluating four tapered shadows per pixel. Every
        // limb lies inside the endpoint box, and its penumbra is bounded
        // by both the widest joint and the highest endpoint.
        let crown = in.head.xyz + spine * 0.16;
        let lo = min(min(in.left.xz, in.right.xz), min(in.hip.xz, crown.xz));
        let hi = max(max(in.left.xyz, in.right.xyz), max(in.hip.xyz, crown));
        let width = max(in.left.w, max(in.hip.w, in.head.w));
        let lift = max(0., hi.y - p.y);
        let extent = width + min(width * 1.8, 0.35 * pixel + 0.065 * lift + width * 0.16);
        if any(max(lo - p.xz, p.xz - hi.xz) > vec2f(extent + 0.001)) {
            return vec4f(1.);
        }
        let legs = max(cast_segment(p, in.left.xyz, in.hip.xyz, in.left.w, pixel),
                       cast_segment(p, in.right.xyz, in.hip.xyz, in.left.w, pixel));
        let torso = cast_segment(p, in.hip.xyz, shoulders, in.hip.w, pixel);
        let helmet = cast_segment(p, shoulders, crown, in.head.w, pixel);
        let silhouette = max(max(legs, torso), helmet);
        let strength = (0.49 + 0.055 * in.right.w) * in.opacity;
        return vec4f(vec3f(1.) - vec3f(1., 0.965, 0.87) * silhouette * strength, 1.);
    }
    let lift = max(in.lift - 0.12, 0.0);
    let spread = lift / (lift + 2.0);
    let radius = 1.0 + 0.08 * min(size.x, size.y) * spread;
    // Half a mip of detail bias keeps small authored markings readable.
    let footprint = 0.5 * max(dot(dx, dx), dot(dy, dy));
    let level = min(3.0, 0.5 * log2(max(footprint, radius * radius)));
    var sample_color = textureSampleLevel(shadow, shadow_sampler, in.uv, level);
    if all(dimensions == vec2<u32>(1u)) {
        return sample_color; // WW3D's solid missing-texture diagnostic
    }
    // The long footprint axis blurs first on a grazing receiver. Sample
    // along that axis while retaining detail across the narrow one.
    let axis = select(dy, dx, dot(dx, dx) > dot(dy, dy));
    let offset = axis / size * 0.31;
    let lod = max(0.0, level - 0.45);
    let lo = 0.5 / size;
    let hi = 1. - lo;
    let pair = textureSampleLevel(shadow, shadow_sampler, clamp(in.uv + offset, lo, hi), lod)
             + textureSampleLevel(shadow, shadow_sampler, clamp(in.uv - offset, lo, hi), lod);
    sample_color = sample_color * 0.4 + pair * 0.3;
    // Widen the penumbra in both texture axes as the caster lifts.
    // Clamp the taps inside the projected decal, even with a wrapping sampler.
    if spread > 0.025 {
        // Rotate the quadrature off the texel axes. Match the mip to
        // tap spacing so lifted silhouettes never split into four copies.
        let reach = 0.041 * spread;
        let u = vec2f(0.924, 0.383) * reach;
        let v = vec2f(-u.y, u.x);
        let penumbra = max(level, log2(max(1., reach * min(size.x, size.y) * 1.25)));
        let soft = textureSampleLevel(shadow, shadow_sampler, clamp(in.uv + u, lo, hi), penumbra)
                 + textureSampleLevel(shadow, shadow_sampler, clamp(in.uv - u, lo, hi), penumbra)
                 + textureSampleLevel(shadow, shadow_sampler, clamp(in.uv + v, lo, hi), penumbra)
                 + textureSampleLevel(shadow, shadow_sampler, clamp(in.uv - v, lo, hi), penumbra);
        sample_color = mix(sample_color, 0.25 * soft, 0.71 * spread);
    }
    let grounded = (1.0 - spread) * (1.0 - smoothstep(0.4, 1.8, pixel));
    let strength = sample_color.rgb * (1.0 - sample_color.rgb);
    sample_color = vec4f(sample_color.rgb - strength * (0.32 * grounded), sample_color.a);
    let edge = min(in.uv, vec2<f32>(1.0) - in.uv);
    let texels = edge * size;
    let coverage = smoothstep(0.0, 0.5 * radius, min(texels.x, texels.y))
        * (1.0 - 0.50 * spread);
    return vec4<f32>(mix(vec3<f32>(1.0), sample_color.rgb, coverage * in.opacity), sample_color.a);
}
