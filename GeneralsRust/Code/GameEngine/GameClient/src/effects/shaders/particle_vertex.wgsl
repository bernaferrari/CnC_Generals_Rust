// Particle Vertex Shader
// GPU-accelerated billboard particle rendering for Command & Conquer Generals Zero Hour

struct ParticleInstance {
    @location(0) position: vec3<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv_rect: vec4<f32>,
    @location(4) rotation: f32,
    @location(5) alpha: f32,
    @location(8) billboard: f32,
    @location(9) contact_plane: vec4<f32>,
    @location(10) ceiling_plane: vec4f,
};

struct BillboardVertex {
    @location(6) corner: vec2<f32>,
    @location(7) tex_coord: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(4) clearance: f32,
    @location(6) soft_depth: vec3f,
    @location(5) cap_zw: vec2f,
    @location(7) scatter_pos: vec3f,
    @location(8) overhead: f32,
    @location(9) local_radius: vec4f,
    @location(10) eye_center: vec4f,
    @location(11) planes_axes: vec4f,
};

fn expand_particle(
    vertex: BillboardVertex,
    particle: ParticleInstance,
) -> VertexOutput {
    var output: VertexOutput;

    // C++ PointGroupClass: camera billboard, or the submitted world ground plane.
    var right: vec3<f32>;
    var up: vec3<f32>;
    if particle.billboard > 0.5 {
        let view_inv = transpose(uniforms.view_matrix);
        right = vec3<f32>(view_inv[0].x, view_inv[0].y, view_inv[0].z);
        up = vec3<f32>(view_inv[1].x, view_inv[1].y, view_inv[1].z);
    } else {
        right = vec3<f32>(1.0, 0.0, 0.0);
        if uniforms.source_z_up != 0u {
            up = vec3<f32>(0.0, 1.0, 0.0);
            // A settled deposit supplies its supporting normal. Existing
            // ground decals have a neutral plane and retain their XY axes.
            if particle.contact_plane.z > 0.1 {
                let n = normalize(particle.contact_plane.xyz);
                right = normalize(vec3f(n.z, 0., -n.x));
                up = cross(n, right);
            }
        } else {
            up = vec3<f32>(0.0, 0.0, 1.0);
        }
    }

    // Apply rotation to billboard corners
    let cos_rot = cos(particle.rotation);
    let sin_rot = sin(particle.rotation);
    let rotated_corner = vec2<f32>(
        vertex.corner.x * cos_rot - vertex.corner.y * sin_rot,
        vertex.corner.x * sin_rot + vertex.corner.y * cos_rot
    );

    // Calculate world position with billboarding
    let offset = right * rotated_corner.x * particle.size.x + up * rotated_corner.y * particle.size.y;
    let world_pos = particle.position + offset;

    // Transform to clip space
    let view_pos = uniforms.view_matrix * vec4<f32>(world_pos, 1.0);
    output.position = uniforms.projection_matrix * view_pos;

    // The raster footprint only bounds the ray. Transform the sample back to
    // the moving lobe's world axes so eddies do not turn with the camera.
    let local = 2. * (right * rotated_corner.x + up * rotated_corner.y);
    let eye = transpose(uniforms.view_matrix)[2].xyz * -sign(uniforms.projection_matrix[2].z);
    let radius = select(0., 0.39 * min(particle.size.x, particle.size.y), particle.billboard > 0.5);
    output.local_radius = vec4f(local, radius);
    output.eye_center = vec4f(eye, output.position.z);

    // Calculate texture coordinates with UV rect for atlas support
    output.tex_coord = mix(
        particle.uv_rect.xy,
        particle.uv_rect.zw,
        vertex.tex_coord
    );

    // Pass through color and alpha
    output.color = particle.color;
    output.alpha = particle.alpha;
    output.world_position = world_pos;
    output.scatter_pos = world_pos;
    let band = select(0.0, clamp(0.22 * particle.size.y, 0.1, 42.0), particle.billboard > 0.5);
    output.soft_depth = vec3f(uniforms.projection_matrix[2].zw, band);
    output.overhead = dot(particle.ceiling_plane, vec4f(offset, 1.0));
    output.clearance = dot(particle.contact_plane, vec4f(offset, 1.0));

    return output;
}

@vertex
fn vs_main(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return expand_particle(vertex, particle);
}

// Join neighboring particle centers in source space. A screen-space angle
// loses altitude and turns a steep descent into a horizontal dash.
fn trail_sprite(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    let delta = particle.uv_rect.xyz;
    let view = transpose(uniforms.view_matrix);
    let side = cross(view[2].xyz, delta);
    let normal = side * inverseSqrt(max(dot(side, side), 1e-10));
    let width = mix(particle.uv_rect.w, particle.size.y, vertex.tex_coord.x);
    let offset = delta * vertex.corner.x + normal * (width * vertex.corner.y);
    let world = particle.position + offset;
    var out: VertexOutput;
    out.position = uniforms.projection_matrix * (uniforms.view_matrix * vec4f(world, 1.0));
    out.tex_coord = vertex.tex_coord;
    out.color = particle.color;
    out.alpha = particle.alpha;
    out.world_position = world;
    out.overhead = 1.;
    out.clearance = dot(particle.contact_plane, vec4f(offset, 1.0));
    return out;
}

@vertex
fn vs_trail(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return trail_sprite(vertex, particle);
}

@vertex
fn vs_hot_trail(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    var out = trail_sprite(vertex, particle);
    out.color = vec4f(
        mix(particle.contact_plane.xyz, particle.color.rgb, vertex.tex_coord.x) * particle.contact_plane.w,
        particle.color.a,
    );
    out.overhead = 1.;
    out.clearance = 1.;
    return out;
}

// One panel of a curtain. Its foot runs along `uv_rect.xyz`, its hem hangs
// upward and leans with the air. Everything that varies along the curtain is
// read from the ground point, so panels meet without a seam.
@vertex
fn vs_aurora(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    let foot = particle.position + particle.uv_rect.xyz * vertex.corner.x;
    let up = vertex.corner.y + 0.5;
    let t = uniforms.time;
    let tall = particle.size.x * (1. + 0.26 * sin(foot.x * 0.061 + foot.y * 0.034 + 0.31 * t + particle.color.z)
                                     + 0.17 * sin(foot.y * 0.097 - foot.x * 0.05 - 0.43 * t));
    let sway = vec2f(sin(foot.y * 0.08 + 0.7 * t), cos(foot.x * 0.075 - 0.6 * t)) * 0.13 + particle.color.xy * 0.022;
    let world = foot + vec3f(sway * up * up * tall, up * tall);
    var out: VertexOutput;
    out.position = uniforms.projection_matrix * (uniforms.view_matrix * vec4f(world, 1.));
    out.tex_coord = vec2f(particle.uv_rect.w, up);
    out.color = vec4f(t, 0., 0., 1.);
    out.alpha = particle.alpha;
    out.world_position = vec3f(foot.xy, particle.color.z);
    out.overhead = 1.;
    out.clearance = 1.;
    return out;
}

fn field_sprite(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return field_geometry(vertex, particle, false);
}

fn field_geometry(vertex: BillboardVertex, particle: ParticleInstance, volume: bool) -> VertexOutput {
    // Impact billboards centered on the surface otherwise lose their hottest
    // half to the depth test. Raise only the drawn core within the fade band.
    // Unaffected fields carry the neutral plane (0, 0, 0, 1).
    var sprite = particle;
    let lift = min(7.0, 0.20 * particle.size.y) * (1.0 - saturate(particle.contact_plane.w));
    sprite.position.z += lift;
    sprite.contact_plane.w += lift * particle.contact_plane.z;
    sprite.ceiling_plane.w += lift * sprite.ceiling_plane.z;
    var output = expand_particle(vertex, sprite);
    output.tex_coord = vertex.tex_coord;
    // The field fragment uses this varying for phase and age instead of XYZ.
    output.world_position = particle.uv_rect.xyz;
    output.color = vec4<f32>(particle.color.rgb * particle.uv_rect.w, particle.color.a);
    if volume { return volume_bounds(output, vertex, sprite); }
    return output;
}

@vertex
fn vs_field(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return field_sprite(vertex, particle);
}

// Bound the hot core before rasterization. Large authored optical sprites
// would otherwise cover a whole squad, many times over during a salvo.
@vertex
fn vs_point(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    var sprite = particle;
    if particle.uv_rect.x < 0.0 {
        sprite.uv_rect.x = -1.0 - particle.uv_rect.x;
        sprite.size *= min(1.0, 28.0 / max(0.01, particle.size.x));
        sprite.color = vec4f(particle.color.rgb * vec3f(0.90, 0.63, 0.32), particle.color.a);
    }
    return field_sprite(vertex, sprite);
}

// Reserve room for ejecta outside the dense core. The extra area falls
// away for large explosions and for flat decals. Leave simulation bounds alone.
@vertex
fn vs_burst(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    var sprite = particle;
    let small = smoothstep(2.0, 5.0, particle.size.y) * (1.0 - smoothstep(12.0, 46.0, particle.size.y));
    if particle.billboard > 0.5 && uniforms.source_z_up != 0u {
        sprite.size *= 1.0 + 0.78 * small;
    }
    var output = field_geometry(vertex, sprite, true);
    output.cap_zw.x = 0.62 * particle.size.y / max(0.001, sprite.size.y);
    // Fully cooled lobes still belong to the particle simulation. Cull
    // their quads here instead of shading invisible, ever-growing sprites.
    if particle.uv_rect.z >= 1.0 {
        output.position = vec4f(2.0, 2.0, 2.0, 1.0);
    }
    return output;
}

// Straight-alpha sprites scale coverage instead of tint.
fn expand_soft(base: VertexOutput, vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    var output = base;
    output.tex_coord = vertex.tex_coord;
    output.world_position = particle.uv_rect.xyz;
    // Preserve source coordinates separately from phase and age. Sample
    // toward the dense core of each puff while retaining local falloff.
    output.scatter_pos = mix(particle.position, base.world_position, 0.82);
    output.alpha = particle.alpha * particle.uv_rect.w;
    return output;
}

// Fire follows the emitter's upward axis even when seen almost from above.
@vertex
fn vs_flame(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    var out = field_geometry(vertex, particle, true);
    if uniforms.source_z_up == 0u {
        out.local_radius = out.local_radius.xzyw;
        out.eye_center = out.eye_center.xzyw;
    }
    out.world_position = vec3f(particle.uv_rect.x, particle.rotation,
        particle.uv_rect.x * 6.283185 + particle.uv_rect.z * 5.);
    return out;
}

@vertex
fn vs_soft(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return expand_soft(expand_particle(vertex, particle), vertex, particle);
}

// Ground films straddle ruts, crater lips and broken pavement. Give their
// existing contact fade a shallow interval on the near side of the film.
// Only depth changes. XY and clip W stay fixed, so the deposit remains
// pinned to the ground as the camera moves. The one-texel binding means
// no readable scene depth (reflections and direct draws).
@group(0) @binding(1) var scene_depth: texture_depth_2d;

fn deposit_contact(base: VertexOutput, particle: ParticleInstance) -> VertexOutput {
    if particle.billboard > 0.5 || textureDimensions(scene_depth).x == 1u || base.position.w <= 0. {
        return base;
    }
    var out = base;
    let rate = abs(base.soft_depth.x - base.position.z / base.position.w * base.soft_depth.y);
    let band = min(3., 0.16 * particle.size.y);
    out.position.z -= rate * band;
    out.soft_depth.z = band;
    return out;
}

@vertex
fn vs_puff(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    let world = expand_particle(vertex, particle);
    var base = expand_soft(world, vertex, particle);
    // Narrow puffs may fit entirely in one trough of the terrain grain.
    // Resolve those in local coordinates as for suspended dust.
    let width = min(particle.size.x, particle.size.y);
    let film = select(0., smoothstep(3., 10., width), particle.billboard < 0.5);
    base.scatter_pos = vec3f(world.world_position.xy, film);
    return deposit_contact(base, particle);
}

@vertex
fn vs_radiance(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return deposit_contact(field_sprite(vertex, particle), particle);
}

fn scatter_sprite(vertex: BillboardVertex, particle: ParticleInstance, volume: bool) -> VertexOutput {
    // Keep part of the dense middle above the fade band on large
    // ground-hugging puffs. Neutral planes and airborne smoke stay put.
    var puff = particle;
    let lift = smoothstep(28.0, 75.0, particle.size.y) * min(15.0, particle.size.y * 0.12)
        * (1.0 - saturate(particle.contact_plane.w));
    puff.position.z += lift;
    puff.contact_plane.w += lift * particle.contact_plane.z;
    puff.ceiling_plane.w += lift * particle.ceiling_plane.z;
    let base = expand_particle(vertex, puff);
    var output = expand_soft(base, vertex, puff);
    // Store the skylight direction in sprite coordinates. A rolling
    // billboard must not rotate its own light source.
    let cs = cos(particle.rotation);
    let sn = sin(particle.rotation);
    if volume { return volume_bounds(output, vertex, puff); }
    output.cap_zw = vec2f(-0.52 * cs + 0.85 * sn, -0.52 * sn - 0.85 * cs);
    return output;
}

@vertex
fn vs_scatter(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return scatter_sprite(vertex, particle, false);
}

// Factor the projected ellipse into a 2D basis for the existing
// circumscribed octagon. The off-diagonal term keeps a rolled camera
// from cutting the tips off an elongated cloud. No angle or eigenvectors.
fn tangent_offset(right: vec3f, up: vec3f, n: vec3f, center: vec2f, corner: vec2f) -> vec2f {
    let inv = 1. / max(0.001, 1. - dot(n, n));
    let x = right - center.x * n;
    let y = up - center.y * n;
    let shift = -vec2f(dot(x, n), dot(y, n)) * inv;
    let xx = sqrt(max(1e-12, dot(x, x) * inv + shift.x * shift.x));
    let xy = (dot(x, y) * inv + shift.x * shift.y) / xx;
    let yy = sqrt(max(0., dot(y, y) * inv + shift.y * shift.y - xy * xy));
    return shift + vec2f(xx * corner.x, xy * corner.x + yy * corner.y);
}

// Geometry only bounds the tangent rays. Width is the diameter on
// both ground axes, height follows world up, independent of camera pitch.
fn volume_bounds(base: VertexOutput, vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    if particle.billboard < 0.5 || base.position.w <= 0. { return base; }
    var out = base;
    let half = max(abs(particle.size) * 0.5, vec2f(0.001));
    let axes = select(half.xyx, half.xxy, uniforms.source_z_up != 0u);
    let view = transpose(uniforms.view_matrix);
    let center = (uniforms.view_matrix * vec4f(particle.position, 1.)).xyz;
    let depth_axis = view[2].xyz * axes;
    let n = depth_axis * (base.soft_depth.y / base.position.w);
    let xy = tangent_offset(view[0].xyz * axes, view[1].xyz * axes, n, center.xy, 2. * vertex.corner);
    let offset = view[0].xyz * xy.x + view[1].xyz * xy.y;
    let pos = center + vec3f(xy, 0.);
    let clip = uniforms.projection_matrix * vec4f(pos, 1.);
    out.position = clip;
    // Parameterize each ray by signed view depth. All interpolants are
    // affine on the proxy, including for asymmetric tactical viewports.
    let dir = -sign(base.soft_depth.x) *
        (view[2].xyz + (view[0].xyz * pos.x + view[1].xyz * pos.y) * (base.soft_depth.y / clip.w));
    let extent = length(depth_axis);
    out.local_radius = vec4f(offset / axes, extent);
    out.eye_center = vec4f(dir / axes, clip.z);
    out.scatter_pos = particle.position;
    out.clearance = dot(particle.contact_plane, vec4f(offset, 1.));
    out.overhead = dot(particle.ceiling_plane, vec4f(offset, 1.));
    out.planes_axes = vec4f(dot(particle.contact_plane.xyz, dir),
                           dot(particle.ceiling_plane.xyz, dir), half);
    if textureDimensions(scene_depth).x > 1u {
        let rate = abs(base.soft_depth.x - clip.z / clip.w * base.soft_depth.y);
        let near_w = max(0.001, clip.w - extent * abs(base.soft_depth.y));
        out.position.z = max(0., clip.z - rate * extent * clip.w / near_w);
    }
    return out;
}

@vertex
fn vs_cloud(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return scatter_sprite(vertex, particle, true);
}

@vertex
fn vs_fireball(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    return field_geometry(vertex, particle, true);
}

@vertex
fn vs_plume(vertex: BillboardVertex, particle: ParticleInstance) -> VertexOutput {
    // Give the outer curls room to overlap. Concentrated black smoke
    // needs the most diffusion. Conserve mass as the footprint spreads.
    var puff = particle;
    let soot = 1. - smoothstep(0.02, 0.48, max(particle.color.r, max(particle.color.g, particle.color.b)));
    let age = saturate(particle.uv_rect.z);
    let spread = 1. + (0.16 + 0.38 * soot + 0.19 * age) * saturate(particle.billboard);
    puff.size *= spread;
    // Authored alpha and spreading already thin the cloud. Only feather
    // the final frames here to avoid fading the same smoke three times.
    puff.alpha *= (1. - smoothstep(0.70, 0.98, age)) / (spread * spread);
    return scatter_sprite(vertex, puff, true);
}
