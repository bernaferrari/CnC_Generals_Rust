// The ground as one continuous quilt. The map says which material lies at
// each corner of its grid; where two meet, the border is worked out here for
// every pixel. It wanders, and the higher grains of one break through the
// other, so no trace of the grid is left.
@group(1) @binding(0) var ground_layers: texture_2d_array<f32>;
@group(1) @binding(1) var ground_sampler: sampler;
// Header (corners wide, corners tall, border, 1 / cell size), then two words
// per material, then one word per corner.
@group(1) @binding(2) var<storage, read> quilt: array<u32>;

const QUILT_MATERIALS: u32 = 64u;
const QUILT_CORNERS: u32 = 4u + 2u * QUILT_MATERIALS;

struct Ground {
    albedo: vec3f,
    // Grain height around 0.5.
    height: f32,
    grass: f32,
    // Sand, snow, stone, concrete.
    kind: vec4f,
}

// First material, second material, share of the second, and how freely the
// border may wander. Paving keeps the line its builders gave it.
fn quilt_word(c: vec2i) -> u32 {
    let size = vec2i(i32(quilt[0]), i32(quilt[1]));
    let q = clamp(c, vec2i(0), size - 1);
    return quilt[QUILT_CORNERS + u32(q.y * size.x + q.x)];
}

fn quilt_corner(c: vec2i) -> vec4f {
    let word = quilt_word(c);
    return vec4f(f32(word & 63u), f32((word >> 8u) & 255u), f32((word >> 16u) & 255u) / 255., f32(word >> 24u) / 255.);
}

fn quilt_kind(id: u32) -> vec4f { return unpack4x8unorm(quilt[4u + 2u * id]); }

// One material at a ground point: its texture laid twice at drifting offsets,
// so nothing repeats, and projected down the sides of cliffs.
fn quilt_layer(id: u32, p: vec3f, dx: vec3f, dy: vec3f, axes: vec3f, paved: f32) -> vec4f {
    let s = bitcast<f32>(quilt[5u + 2u * id]);
    let flip = vec2f(s, -s);
    var out = vec4f(0.);
    if axes.y > 0. {
        let uv = p.xz * flip;
        let ux = dx.xz * flip;
        let uy = dy.xz * flip;
        if paved > 0.5 {
            out = textureSampleGrad(ground_layers, ground_sampler, uv, id, ux, uy);
        } else {
            let turn = 7.5 * (surface_noise(p.xz * 0.0163 + f32(id) * 3.7) + 0.5 * surface_noise(p.zx * 0.041)) + 32.;
            let i = floor(turn);
            let f = turn - i;
            let a = textureSampleGrad(ground_layers, ground_sampler, uv + sin(vec2f(3., 7.) * i), id, ux, uy);
            let b = textureSampleGrad(ground_layers, ground_sampler, uv + sin(vec2f(3., 7.) * (i + 1.)), id, ux, uy);
            out = mix(a, b, smoothstep(0.25, 0.75, f - 0.35 * (a.a - b.a)));
        }
        out *= axes.y;
    }
    if axes.x > 0. {
        out += axes.x * textureSampleGrad(ground_layers, ground_sampler, p.zy * s, id, dx.zy * s, dy.zy * s);
    }
    if axes.z > 0. {
        out += axes.z * textureSampleGrad(ground_layers, ground_sampler, p.xy * s, id, dx.xy * s, dy.xy * s);
    }
    return out;
}

fn quilt_grass(a: vec3f) -> f32 {
    let leaf = (a.g - max(a.r, a.b)) / max(0.14, a.g);
    return smoothstep(-0.072, 0.25, leaf) * smoothstep(0.023, 0.12, a.g - a.b);
}

fn quilt_grain(id: u32, height: f32, weight: f32, paved: f32, p: vec3f, dx: vec3f, dy: vec3f, axes: vec3f, footprint: f32) -> f32 {
    if footprint >= 0.75 || axes.y <= 0.5 { return 1.; }
    let sun = ground_memory_params.light.xz;
    let reach = max(0.55, 1.1 * footprint);
    let ahead = quilt_layer(id, p + vec3f(sun.x, 0., sun.y) * reach, dx, dy, axes, paved).a;
    return 1. + clamp(height - ahead, -0.30, 0.30) * 0.75 * weight * (1. - smoothstep(0.35, 0.75, footprint));
}

// A single material normalizes to weight one. The same texture gradients,
// cliff projections, grass and grain shading still apply.
fn quilt_single(word: u32, p: vec3f, dx: vec3f, dy: vec3f, axes: vec3f, footprint: f32) -> Ground {
    let id = word & 63u;
    let kind = quilt_kind(id);
    let layer = quilt_layer(id, p, dx, dy, axes, kind.w);
    let shade = quilt_grain(id, layer.a, 1., kind.w, p, dx, dy, axes, footprint);
    return Ground(layer.rgb * shade, layer.a, quilt_grass(layer.rgb), kind);
}

fn quilt_at(p: vec3f, dx: vec3f, dy: vec3f, axes: vec3f, footprint: f32) -> Ground {
    let border = bitcast<f32>(quilt[2]);
    let inv = bitcast<f32>(quilt[3]);
    var g = p.xz * inv + border;
    // Noise lies in [-0.5, 0.5]. Even at full strength the displacement
    // is <= 1.855 cells per axis. Rounding plus one neighbor fits radius 3.
    let original = quilt_word(vec2i(floor(g + 0.5)));
    if (original & 128u) != 0u {
        return quilt_single(original, p, dx, dy, axes, footprint);
    }
    // How freely this spot may wander is itself smooth across the grid.
    let base = vec2i(floor(g));
    let t = g - floor(g);
    let loose = mix(mix(quilt_corner(base).w, quilt_corner(base + vec2i(1, 0)).w, t.x),
                    mix(quilt_corner(base + vec2i(0, 1)).w, quilt_corner(base + vec2i(1, 1)).w, t.x), t.y);
    if loose > 0. {
        let q = p.xz;
        let broad = vec2f(surface_noise(q * 0.031 + 11.7), surface_noise(q * 0.031 - 47.3));
        let small = vec2f(surface_noise(q * 0.105 + 5.1), surface_noise(q * 0.105 + 83.9));
        g += loose * (2.6 * broad + 0.85 * small);
        if footprint < 1.6 {
            g += loose * 0.26 * vec2f(surface_noise(q * 0.41 + 2.9), surface_noise(q * 0.41 - 31.));
        }
    }
    // A soft kernel three corners wide: one material thins into the next over
    // a few strides instead of stopping at a line.
    let c = floor(g + 0.5);
    let center = quilt_word(vec2i(c));
    if (center & 64u) != 0u {
        return quilt_single(center, p, dx, dy, axes, footprint);
    }
    let f = g - c;
    let kx = vec3f(0.5 * (0.5 - f.x) * (0.5 - f.x), 0.75 - f.x * f.x, 0.5 * (0.5 + f.x) * (0.5 + f.x));
    let ky = vec3f(0.5 * (0.5 - f.y) * (0.5 - f.y), 0.75 - f.y * f.y, 0.5 * (0.5 + f.y) * (0.5 + f.y));
    var ids = vec4i(-1);
    var w = vec4f(0.);
    for (var k = 0; k < 9; k++) {
        let word = quilt_word(vec2i(c) + vec2i(k % 3 - 1, k / 3 - 1));
        let share = kx[k % 3] * ky[k / 3];
        if share <= 0.002 { continue; }
        let second = f32((word >> 16u) & 255u) / 255.;
        // Keep encounter order and the four-material limit. Most corners
        // contain one material. Use explicit lanes so the compiler can
        // keep these accumulators in registers on divergent borders.
        for (var n = 0; n < 2; n++) {
            let amount = share * select(1. - second, second, n == 1);
            if amount <= 0.002 { continue; }
            let id = i32(select(word & 63u, (word >> 8u) & 255u, n == 1));
            if ids.x == id || ids.x < 0 { ids.x = id; w.x += amount; }
            else if ids.y == id || ids.y < 0 { ids.y = id; w.y += amount; }
            else if ids.z == id || ids.z < 0 { ids.z = id; w.z += amount; }
            else if ids.w == id || ids.w < 0 { ids.w = id; w.w += amount; }
        }
    }
    // Growth comes in clumps, so it retreats clump by clump.
    let clump = 0.62 * surface_noise(p.xz * 0.19 + 40.) + 0.55 * surface_noise(p.xz * 0.47 - 9.);
    var layers = array<vec4f, 4>(vec4f(0.), vec4f(0.), vec4f(0.), vec4f(0.));
    var kinds = array<vec4f, 4>(vec4f(0.), vec4f(0.), vec4f(0.), vec4f(0.));
    var tops = vec4f(-10.);
    for (var s = 0; s < 4; s++) {
        if ids[s] < 0 { break; }
        if w[s] <= 0.02 { continue; }
        kinds[s] = quilt_kind(u32(ids[s]));
        layers[s] = quilt_layer(u32(ids[s]), p, dx, dy, axes, kinds[s].w);
        // Grains only fight over a border, never inside either material.
        let leafy = quilt_grass(layers[s].rgb) - 0.5;
        tops[s] = w[s] + ((layers[s].a - 0.5) * 0.75 + leafy * clump * loose) * smoothstep(0., 0.4, w[s]);
    }
    let top = max(max(tops.x, tops.y), max(tops.z, tops.w));
    // Fine borders melt together once their grains are smaller than a pixel.
    let band = 0.13 + 0.22 * smoothstep(0.5, 2.6, footprint);
    var b = max(tops - (top - band), vec4f(0.));
    b /= max(0.0001, b.x + b.y + b.z + b.w);
    var out = Ground(vec3f(0.), 0., 0., vec4f(0.));
    for (var s = 0; s < 4; s++) {
        if b[s] <= 0. { continue; }
        out.albedo += b[s] * layers[s].rgb;
        out.height += b[s] * layers[s].a;
        out.grass += b[s] * quilt_grass(layers[s].rgb);
        out.kind += b[s] * kinds[s];
    }
    // Dust of each lies on the other well past the visible border.
    let dusted = layers[0].rgb * w.x + layers[1].rgb * w.y + layers[2].rgb * w.z + layers[3].rgb * w.w;
    out.albedo = mix(out.albedo, dusted / max(0.0001, w.x + w.y + w.z + w.w), 0.30 * loose);
    // Low sun picks out every grain. One more look at the leading material, a
    // step toward the light, tells which side of a grain this is.
    if footprint < 0.75 && axes.y > 0.5 {
        var lead = 0;
        for (var s = 1; s < 4; s++) { if b[s] > b[lead] { lead = s; } }
        out.albedo *= quilt_grain(u32(max(ids[lead], 0)), layers[lead].a, b[lead], kinds[lead].w, p, dx, dy, axes, footprint);
    }
    // The higher material casts a thin contact shade on the lower one.
    let meet = 1. - max(max(b.x, b.y), max(b.z, b.w));
    out.albedo *= 1. - 0.22 * meet * (1. - smoothstep(0.4, 1.8, footprint));
    return out;
}
