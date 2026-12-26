// The one water surface. Seas, lakes and rivers all end here: what the water
// is (its depth, its flow, how it was stirred) comes in, and what light does
// to it goes out. No picture of water is involved.

struct WaterPoint {
    p: vec3f,
    // The sun and sky arriving here, from the mesh.
    light: vec3f,
    // Water above the bed, negative where nobody knows.
    depth: f32,
    // Column the bent view ray reaches.
    bent: f32,
    // Smooth column for wave travel, and how strongly the bank breaks
    // the waves. Meshes with depth alone get a gentler uniform response.
    surf: vec2f,
    // 0..1, water churned by blasts, rotors and hulls.
    stir: f32,
    time: f32,
}

// Clouds drifting far above, as the surface mirrors them.
fn water_sky(p: vec3f, ray: vec3f, time: f32) -> vec3f {
    let up = max(ray.y, 0.25);
    let q = (p.xz + ray.xz / up * 420.0) * 0.0042 + time * vec2f(0.011, 0.006);
    let broad = sea_facets(q);
    let puff = broad.x + 0.5 * sea_facets(q * 2.3 + broad * 0.6).x + 0.25 * sea_facets(q * 5.1 + broad).y;
    let cloud = smoothstep(0.05, 0.75, puff);
    let sky = mix(vec3f(0.62, 0.80, 0.90), vec3f(0.22, 0.48, 0.74), saturate(ray.y));
    return mix(sky, vec3f(0.97, 0.96, 0.93), 0.85 * cloud);
}

// The fallback mesh has depths but no shared incline samples. Derivatives
// of interpolated depth jump at triangle boundaries, so keep a gentle wash.
fn mesh_surf(depth: f32) -> vec2f {
    return vec2f(depth, 0.55);
}

// Let the crests follow depth contours. Local slope can change abruptly
// at a cell edge, so never divide the phase by the slope of a single cell.
fn water_breakers(w: WaterPoint, surface: WindSea) -> f32 {
    if (w.depth <= 0.0 || w.depth >= 5.5 || w.surf.y <= 0.0) { return 0.0; }
    let wander = sea_facets(w.p.xz * 0.021);
    let along = sea_facets(w.p.xz * 0.055 + wander);
    // Positive time carries each crest into shallower water, slowing it
    // on approach. Small swells bend the crest without dragging it sideways.
    let phase = 4.45 * sqrt(w.surf.x + 0.5) + 0.78 * wander.x + 0.36 * along.y
              + 0.16 * surface.crest + 0.68 * w.time;
    let roll = fract(phase / 3.6);
    let front = smoothstep(0.0, 0.11, roll) * (1.0 - smoothstep(0.11, 0.55, roll));
    let train = smoothstep(-0.55, 0.35, along.x + 0.3 * sin(floor(phase / 3.6) * 2.4));
    let reach = (1.0 - smoothstep(1.3, 5.5, w.depth)) * smoothstep(0.0, 0.35, w.depth);
    let near = sea_facets(w.p.xz * 0.34 + wander * 2.0 - surface.slope * 1.5);
    let lace = 0.5 + 0.5 * near.x + 0.3 * surface.detail;
    return w.surf.y * front * train * reach * smoothstep(0.62 - 0.55 * front, 1.0 - 0.35 * front, lace + 0.25);
}

// Keep the map's water diffuse distinct from the warmer terrain grade.
fn water_diffuse(light: vec3f) -> vec3f {
    return mix(light, painted_sun(light), 0.35);
}

fn water_sun_alignment(normal: vec3f, eye: vec3f) -> f32 {
    let halfway = camera.sun_meadow.xyz + eye;
    return saturate(dot(normal, halfway) * inverseSqrt(max(dot(halfway, halfway), 1e-5)));
}

// rgb and coverage of the surface over an already drawn bed.
fn living_water(w: WaterPoint, surface: WindSea) -> vec4f {
    let night = (u32(camera.position.w) & 16u) != 0u;
    let day = select(1.0, 0.24, night);
    let luma = dot(w.light, vec3f(0.30, 0.59, 0.11));
    // The W3D water colour includes the authored tint and terrain lights.
    // Bound the tint of dark water so foam and highlights stay readable.
    let tint = clamp(w.light / max(luma, 0.05), vec3f(0.35), vec3f(1.65));
    let light = mix(vec3f(1.), tint, 0.52) * mix(luma, 1., 0.62) * day;
    let to_eye = camera.position.xyz - w.p;
    let eye = to_eye * inverseSqrt(max(dot(to_eye, to_eye), 1e-4));
    // Far waves average out rather than sparkle.
    let blur = saturate(length(fwidth(w.p.xz)) * 0.16);
    let n = normalize(vec3f(-surface.slope.x, mix(1.0, 1.7, blur), -surface.slope.y));
    let facing = saturate(dot(eye, n));

    // Light lost down to the bed and back. Red goes first.
    let column = select(26.0, w.bent, w.bent >= 0.0);
    let through = exp(-column / max(facing, 0.45) * vec3f(0.42, 0.19, 0.16));
    let broad = 0.5 + 0.5 * surface.shelf_noise;
    let deep = mix(vec3f(0.010, 0.170, 0.250), vec3f(0.020, 0.270, 0.330), broad);
    let shoal = vec3f(0.16, 0.66, 0.60);
    var body = mix(deep, shoal, through.g * through.g);
    // Thin wave tops let the sun shine through.
    let top = smoothstep(0.1, 1.0, surface.crest + 0.3 * surface.detail);
    body += vec3f(0.01, 0.13, 0.12) * top * (0.35 + 0.65 * surface.wind);
    let net = water_caustics(w.p.xz, w.time, w.bent, surface.slope);
    body += vec3f(0.75, 0.95, 0.80) * 0.30 * net * through.g;
    var rgb = body * light;
    // The bed shows wherever light still returns from it.
    var cover = 1.0 - 0.94 * through.g * sqrt(through.g);
    if (w.depth >= 0.0) { cover *= smoothstep(0.0, 0.35, w.depth); }

    let calm = normalize(vec3f(n.x * 0.45, n.y, n.z * 0.45));
    let mirror = 0.10 + 0.72 * pow(1.0 - facing, 3.0);
    rgb = mix(rgb, water_sky(w.p, reflect(-eye, calm), w.time) * light, mirror * smoothstep(0.0, 1.5, column));

    // Sun: a soft sheen and hard little sparks riding on it.
    let align = water_sun_alignment(n, eye);
    let direct = smoothstep(0., 0.22, camera.sun_meadow.y);
    let spark = pow(align, 420.0) * (1.0 - blur) * smoothstep(-0.1, 0.5, surface.detail);
    rgb += vec3f(1.0, 0.95, 0.82) * light * direct * (0.10 * pow(align, 26.0) + 1.15 * spark);

    // White water, in one budget: wind, beach and whatever stirred it.
    let bubbles = sea_facets(w.p.xz * 0.62 + surface.slope * 3.0);
    let caps = smoothstep(0.92, 1.35, surface.crest + 0.45 * surface.detail) * surface.wind;
    // A flat sandbar just under the surface is no beach: it stays clear.
    let edge = w.surf.y * smoothstep(0.0, 0.25, w.depth)
             * water_shore_foam(w.p.xz, w.time, w.surf.x, vec3f(surface.slope, 0.5), w.stir, surface.detail);
    let boiled = smoothstep(0.12, 0.85, w.stir) * (0.55 + 0.45 * bubbles.x);
    let foam = saturate(0.45 * caps + 0.85 * edge + 0.73 * water_breakers(w, surface) + 0.6 * boiled);
    rgb = mix(rgb, vec3f(0.90, 0.96, 0.97) * light, foam);
    cover = max(cover, foam * 0.92);

    rgb = surface_response(rgb, w.p, surface.detail, w.depth);
    return vec4f(rgb, cover);
}
