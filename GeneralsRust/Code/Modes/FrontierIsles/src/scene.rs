//! Cached orthographic miniature scene. Image and picking share one camera.
//! The camera looks down on the W3D XY plane, with Z pointing upwards.
use super::{assets::Models, gpu::Vertex, island::*};
use glam::{Vec2, Vec3};
use gpui_kit::RenderImage;
use std::{f32::consts::TAU, sync::Arc};

pub const THEMES: [&str; 3] = ["Emerald Coast", "Desert Dawn", "Frost Harbor"];
type Face = [Vec3; 3];
fn rgb(hex: u32) -> Vec3 {
    Vec3::new(
        (hex >> 16) as f32,
        ((hex >> 8) & 255) as f32,
        (hex & 255) as f32,
    )
}
fn pixel(c: Vec3) -> [u8; 4] {
    [c.z as u8, c.y as u8, c.x as u8, 255]
}
#[derive(Clone, Copy)]
pub struct Camera {
    pub w: usize,
    pub h: usize,
    pub focus: Vec2,
    pub yaw: f32,
    pub zoom: f32,
    pub radius: i32,
}
impl Camera {
    pub fn scale(self) -> f32 {
        (self.w as f32 / 9.6).min(self.h as f32 / 7.55)
            * self.zoom
            * (2.5 / (self.radius as f32 + 0.5))
    }
    pub fn project(self, p: Vec3) -> Vec3 {
        let q = Vec2::from_angle(self.yaw).rotate(p.truncate() - self.focus);
        Vec3::new(
            self.w as f32 * 0.5 + q.x * self.scale(),
            self.h as f32 * 0.51 + (q.y * 0.78 - p.z * 0.626) * self.scale(),
            0.626 * q.y + 0.78 * p.z,
        )
    }
    pub fn offset(self, delta: Vec2) -> Vec2 {
        Vec2::from_angle(-self.yaw).rotate(delta / Vec2::new(1., 0.78)) / self.scale()
    }
    pub fn screen(self, p: Vec2) -> Vec2 {
        self.project(p.extend(0.08)).truncate()
    }
}
struct Scene<'a> {
    cam: Camera,
    vertices: Vec<Vertex>,
    shadows: Vec<Vertex>,
    depth: Vec<f32>,
    pixels: image::RgbaImage,
    models: &'a Models,
    theme: usize,
}
impl Scene<'_> {
    fn raster(&mut self, face: Face, color: Vec3, shadow: bool) {
        let [a, b, c] = face.map(|p| self.cam.project(p));
        let min = a.min(b).min(c).max(Vec3::ZERO);
        let max = a.max(b).max(c);
        let ab = b - a;
        let ac = c - a;
        let area = ab.truncate().perp_dot(ac.truncate());
        if area.abs() < 0.01 {
            return;
        }
        let dx = Vec2::new(ac.y, -ab.y) / area;
        let dy = Vec2::new(-ac.x, ab.x) / area;
        let rgba = pixel(color);
        let buf: &mut [u8] = self.pixels.as_mut();
        for y in min.y as usize..=(max.y as usize).min(self.cam.h - 1) {
            let mut uv = dy * (y as f32 - a.y) + dx * (min.x.floor() - a.x);
            for x in min.x as usize..=(max.x as usize).min(self.cam.w - 1) {
                if uv.x >= -0.0001 && uv.y >= -0.0001 && uv.x + uv.y <= 1.0001 {
                    let d = a.z + ab.z * uv.x + ac.z * uv.y;
                    let i = y * self.cam.w + x;
                    if d > self.depth[i] + 0.00001 && (!shadow || self.depth[i].is_finite()) {
                        self.depth[i] = d;
                        let dst = &mut buf[i * 4..i * 4 + 4];
                        if shadow {
                            for value in &mut dst[..3] {
                                *value = (*value as f32 * 0.61) as u8;
                            }
                        } else {
                            dst.copy_from_slice(&rgba);
                        }
                    }
                }
                uv += dx;
            }
        }
    }
    fn batch(&mut self, face: Face, color: Vec3, alpha: f32, uv: [Vec2; 3], layer: usize) {
        // Every shadow lands on one plane. Encode its screen-space depth
        // equation so overlapping triangles compare exactly equal.
        let c = if alpha < 1. {
            let slope = -0.04 * 0.626 / (0.78 * self.cam.scale());
            Vec3::new(
                slope,
                0.5 - slope * self.cam.h as f32 * 0.51
                    - 0.04 * 0.006 * (0.78 + 0.626 * 0.626 / 0.78),
                0.,
            )
        } else {
            color / 255.
        };
        let batch = if alpha < 1. {
            &mut self.shadows
        } else {
            &mut self.vertices
        };
        for (point, t) in face.into_iter().zip(uv) {
            let p = self.cam.project(point);
            batch.push([
                p.x * 2. / self.cam.w as f32 - 1.,
                1. - p.y * 2. / self.cam.h as f32,
                0.5 - p.z * 0.04,
                c.x,
                c.y,
                c.z,
                alpha,
                t.x,
                t.y,
                layer as f32,
            ]);
        }
    }
    fn face(&mut self, f: Face, c: Vec3) {
        self.surface(f, c, [Vec2::ZERO; 3], 0)
    }
    fn surface(&mut self, f: Face, c: Vec3, uv: [Vec2; 3], layer: usize) {
        let [a, b, d] = f;
        let n = (b - a).cross(d - a).normalize_or_zero();
        let light = Vec3::new(-0.46, -0.36, 0.81);
        let sun = if n.z < -0.01 { -n } else { n };
        let tint = match self.theme {
            1 => Vec3::new(1.12, 0.94, 0.8),
            2 => Vec3::new(0.9, 1., 1.09),
            _ => Vec3::ONE,
        };
        let shade = c * tint * (0.60 + 0.58 * sun.dot(light).max(0.));
        if self.depth.is_empty() {
            self.batch(f, shade, 1., uv, layer)
        } else {
            self.raster(f, shade, false)
        }
        if a.z.max(b.z).max(d.z) > 0.05 {
            let projected = f.map(|p| (p + Vec3::new(0.42, 0.31, 0.) * p.z).with_z(0.006));
            if self.depth.is_empty() {
                self.batch(projected, Vec3::ZERO, 0.24, uv, layer)
            } else {
                self.raster(projected, Vec3::ZERO, true)
            }
        }
    }
    fn column(
        &mut self,
        center: Vec2,
        [z, top]: [f32; 2],
        [r, r2]: [f32; 2],
        sides: usize,
        c: u32,
    ) {
        let base = center.extend(z);
        let tip = center.extend(top);
        let ring = |k: usize| Vec2::from_angle((k as f32 + 0.5) * TAU / sides as f32).extend(0.);
        for k in 0..sides {
            let a = ring(k);
            let b = ring(k + 1);
            let p = base + r * a;
            let q = base + r * b;
            let u = tip + r2 * a;
            let v = tip + r2 * b;
            let col = rgb(c);
            self.face([p, q, u], col * 0.84);
            self.face([u, q, v], col * 0.84);
            if r2 > 0. {
                self.face([u, v, tip], col);
            }
        }
    }
    fn miniature(&mut self, model: usize, center: Vec2, size: f32, paint: u32) {
        self.oriented(model, center, size, paint, Vec2::X)
    }
    fn oriented(&mut self, model: usize, center: Vec2, size: f32, paint: u32, rotation: Vec2) {
        let faces = &self.models.meshes[model];
        if faces.is_empty() {
            self.column(
                center,
                [0., size * 0.46],
                [size * 0.43, size * 0.43],
                6,
                paint,
            );
            self.column(
                center,
                [size * 0.46, size * 0.8],
                [size * 0.48, 0.],
                6,
                0x754932,
            );
            return;
        }
        for f in faces {
            let color = if f.team || f.layer == 0 || !self.depth.is_empty() {
                rgb(paint)
            } else {
                Vec3::splat(if model == 8 { 405. } else { 257. })
            };
            let angle = if (5..11).contains(&model) {
                Vec2::from_angle(2.55)
            } else {
                Vec2::X
            };
            let pos = f.pos.map(|v| {
                let q = rotation.rotate(angle.rotate(Vec2::new(v.x, -v.y)));
                (center + q * size).extend(
                    if (5..11).contains(&model) {
                        0.115
                    } else {
                        0.012
                    } + v.z * size,
                )
            });
            self.surface(pos, color, f.uv, f.layer);
        }
    }
    fn highlands(&mut self, center: Vec2, seed: u32) {
        let surface = super::relief::build(seed);
        let [soil, rock, top] = [
            [0x92916a, 0x75736d, 0xc4bba3],
            [0xc68e58, 0x9e5936, 0xedb472],
            [0x8595a3, 0x6d7888, 0xe9f7ff],
        ][self.theme]
            .map(rgb);
        let light = Vec3::new(-0.46, -0.36, 0.81);
        let colors: Vec<_> = surface
            .vertices
            .iter()
            .zip(&surface.normals)
            .map(|(p, n)| {
                let exposed = ((1. - n.z) * 2. + p.z * 3.).clamp(0., 1.);
                let high = ((p.z - 0.14) * 3.8).clamp(0., 1.) * n.z;
                soil.lerp(rock, exposed).lerp(top, high) * (0.39 + 0.80 * light.dot(*n).max(0.))
            })
            .collect();
        for ids in surface.faces {
            let face = ids.map(|i| surface.vertices[i] + center.extend(0.));
            if self.depth.is_empty() {
                self.batch(face, Vec3::ONE, 1., face.map(|v| v.truncate()), 3);
                let start = self.vertices.len() - 3;
                for (v, id) in self.vertices[start..].iter_mut().zip(ids) {
                    v[3..6].copy_from_slice(&(colors[id] / 255.).to_array());
                    let q = surface.vertices[id].truncate().abs();
                    v[6] = 1.
                        + self.theme as f32 * 2.
                        + (0.8660254 - q.x.max(q.x * 0.5 + q.y * 0.8660254)).max(0.);
                }
            } else {
                self.raster(
                    face,
                    (colors[ids[0]] + colors[ids[1]] + colors[ids[2]]) / 3.,
                    false,
                );
            }
        }
    }
    fn terrain(&mut self, t: &Tile, seed: u32, depot: bool) {
        let p = t.center;
        let colors = [
            [0x76a34d, 0x909184, 0xb78f5c, 0xe1b348],
            [0x999449, 0xb28765, 0xd9ad70, 0xe0b04c],
            [0x709990, 0xb6cbd1, 0x939eaa, 0xd4b575],
        ];
        let material = [[1, 3, 5, 4], [7, 3, 2, 4], [6, 3, 6, 4]][self.theme][t.kind];
        if t.kind == 1 && !depot {
            self.highlands(p, seed);
            return;
        }
        let col = rgb(colors[self.theme][t.kind]);
        // Match the ridge tessellation along shared edges, even when one side
        // is flat. There is no exposed wall between neighboring cells.
        let edge = |j: usize| Vec2::from_angle((j as f32 + 0.5) * TAU / 6.);
        for i in 0..6 {
            let a = edge(i);
            let b = edge(i + 1);
            let point = |k| (p + a.lerp(b, k as f32 / 32.)).extend(0.);
            for k in 0..32 {
                let tri = [point(k), point(k + 1), p.extend(0.)];
                if self.depth.is_empty() {
                    self.batch(
                        tri,
                        col,
                        1. + self.theme as f32 * 2.,
                        tri.map(|v| v.truncate()),
                        material,
                    );
                    if let Some(tip) = self.vertices.last_mut() {
                        tip[6] += 0.8660254;
                    }
                } else {
                    self.raster(tri, col, false)
                }
            }
        }
        if depot {
            self.miniature(26, p, 0.83, 0xd1a759);
            self.miniature(30, p + Vec2::new(-0.08, -0.12), 0.43, 0xd1a759);
            for q in [
                Vec2::new(-0.20, 0.19),
                Vec2::new(0.02, 0.19),
                Vec2::new(0.25, -0.13),
            ] {
                self.miniature(33, p + q, 0.17, 0xbf9856);
            }
            for j in 0..6 {
                let q = Vec2::from_angle((j as f32 + 0.5) * TAU / 6.);
                self.road(p + q * 0.42, p + q * 0.8, 0.028, 0.005, 0xbfa777);
            }
            return;
        }
        let rand = |i: u32| hash(seed.wrapping_add(i)) as f32 / u32::MAX as f32;
        let turn = Vec2::from_angle((seed % 6) as f32 * TAU / 6.);
        let spot = |i: u32| p + Vec2::from_angle(rand(i) * TAU) * rand(i + 30).sqrt() * 0.68;
        match t.kind {
            0 => {
                for i in 0..26 {
                    let q = spot(i);
                    let s = 0.28 + rand(i + 60) * 0.54;
                    if !self.models.meshes[11 + self.theme].is_empty() {
                        self.miniature(11 + self.theme, q, s * 0.54, 0x327044);
                        continue;
                    }
                    self.column(q, [0., s * 0.45], [0.036, 0.025], 5, 0x6e452d);
                    let green = [0x215742, 0x347044, 0x559445][i as usize % 3];
                    self.column(q, [s * 0.17, s * 0.83], [s * 0.31, 0.], 7, green);
                    self.column(
                        q,
                        [s * 0.43, s],
                        [s * 0.23, 0.],
                        7,
                        if self.theme == 2 { 0xe4f6fa } else { green },
                    );
                }
            }
            2 => {
                let at = |x, y| p + turn.rotate(Vec2::new(x, y));
                let mut path = |a, b, width| {
                    self.road(a, b, width, 0.003, 0x95795c);
                    let off = (b - a).normalize_or_zero().perp() * width * 0.58;
                    for v in [-off, off] {
                        self.road(a + v, b + v, width * 0.14, 0.005, 0xb49b75);
                    }
                };
                path(at(-0.7, 0.04), at(0.70, 0.04), 0.038);
                path(at(-0.03, -0.68), at(-0.03, 0.64), 0.031);
                let spin = turn.rotate(Vec2::from_angle(if seed & 1 == 0 { 0. } else { TAU / 4. }));
                self.oriented(1, at(-0.34, -0.28), 0.42, 0xc2b69b, spin);
                self.oriented(4, at(0.31, 0.34), 0.32, 0x756658, turn);
                self.oriented(4, at(0.33, -0.29), 0.36, 0x756658, -turn);
                for (x, y) in [(-0.46, 0.25), (-0.20, 0.26), (-0.33, 0.47)] {
                    self.oriented(
                        if seed & 1 == 0 { 17 } else { 19 },
                        at(x, y),
                        0.165,
                        0x9e9484,
                        turn,
                    );
                }
                self.oriented(18, at(0.16, 0.16), 0.11, 0x6c5648, turn);
            }
            _ => {
                let at = |x, y| p + turn.rotate(Vec2::new(x, y));
                self.road(at(-0.68, 0.11), at(0.68, 0.11), 0.018, 0.005, 0xa1825c);
                self.oriented(0, at(0.32, 0.34), 0.31, 0xffe5af, turn);
                self.oriented(3, at(-0.15, 0.37), 0.32, 0xc7834c, turn);
                self.oriented(0, at(0.51, 0.32), 0.24, 0xffe5af, turn);
            }
        }
    }
    fn road(&mut self, a: Vec2, b: Vec2, width: f32, z: f32, color: u32) {
        let n = (b - a).normalize_or_zero().perp() * width;
        let [p, q, u, v] = [a + n, a - n, b + n, b - n].map(|x| x.extend(z));
        self.face([p, q, u], rgb(color));
        self.face([q, v, u], rgb(color));
    }
}
pub fn render(game: &Match, models: &Models, camera: Camera, theme: usize) -> Arc<RenderImage> {
    render_with_backend(game, models, camera, theme, models.gpu.is_some())
}
fn render_with_backend(
    game: &Match,
    models: &Models,
    camera: Camera,
    theme: usize,
    hardware: bool,
) -> Arc<RenderImage> {
    // Limit the supersampled depth buffer on large displays.
    let density = (3_600_000. / (camera.w * camera.h) as f32).sqrt().min(2.);
    let w = (camera.w as f32 * density).round() as usize;
    let h = (camera.h as f32 * density).round() as usize;
    let cam = Camera { w, h, ..camera };
    let mut s = Scene {
        cam,
        vertices: Vec::new(),
        shadows: Vec::new(),
        depth: if hardware {
            vec![]
        } else {
            vec![f32::NEG_INFINITY; w * h]
        },
        pixels: image::RgbaImage::new(w as u32, h as u32),
        models,
        theme,
    };
    if hardware {
        let deep = rgb([0x073451, 0x173a52, 0x213d58][theme]) / 255.;
        for (x, y) in [(-1., -1.), (3., -1.), (-1., 3.)] {
            let world = cam.focus
                + cam.offset(Vec2::new(
                    x * w as f32 * 0.5,
                    (-y * 0.5 - 0.01) * h as f32 - 0.12 * cam.scale() * 0.626,
                ));
            s.vertices.push([
                x,
                y,
                0.999,
                deep.x,
                deep.y,
                deep.z,
                1.,
                world.x,
                world.y,
                -(cam.radius as f32),
            ]);
        }
    } else {
        // Distance to the coast at quarter resolution. Hex sides generate
        // shallow shelves and the open sea falls away into deeper blue.
        let stride = w.div_ceil(4);
        let mut coast = vec![4f32; stride * h.div_ceil(4)];
        let radius = cam.scale() * 2.6;
        let unrotate = Vec2::from_angle(-cam.yaw);
        let scale = cam.scale();
        for t in &game.tiles {
            let center = cam.project(t.center.extend(-0.12)).truncate();
            let lo = (center - Vec2::splat(radius)).max(Vec2::ZERO) / 4.;
            let hi = (center + Vec2::splat(radius)) / 4.;
            for y in lo.y as usize..(hi.y as usize).min(h.div_ceil(4)) {
                for x in lo.x as usize..(hi.x as usize).min(stride) {
                    let delta = (Vec2::new(x as f32, y as f32) * 4. - center)
                        / Vec2::new(scale, scale * 0.78);
                    let q = unrotate.rotate(delta).abs();
                    let d = q.x.max(q.x * 0.5 + q.y * 0.866) - 0.86;
                    let v = &mut coast[y * stride + x];
                    *v = v.min(d);
                }
            }
        }
        let deep = rgb([0x073451, 0x173a52, 0x213d58][theme]);
        let reef = rgb([0x46d8bf, 0x30b7b4, 0x8cd6e4][theme]);
        for (x, y, c) in s.pixels.enumerate_pixels_mut() {
            let d = coast[(y / 4) as usize * stride + (x / 4) as usize];
            let u = x as f32 / scale;
            let v = y as f32 / scale;
            let wave = (u * 13. + v * 7.).sin() * 0.022 + (u * 6. - v * 17.).sin() * 0.026;
            let r = (d + wave).max(0.);
            let foam = ((0.11 - r) * 9.).clamp(0., 1.) + ((0.026 - (r - 0.17).abs()) * 11.).max(0.);
            let shimmer = hash((x / 17).wrapping_mul(71) ^ (y / 2).wrapping_mul(3511)) as f32
                / u32::MAX as f32;
            let water = deep.lerp(reef, 1. / (1. + r * r * 4.8));
            *c = image::Rgba(pixel(
                water * (0.93 + shimmer * 0.11)
                    + Vec3::splat(foam * 96. + (shimmer - 0.975).max(0.) * 1550.),
            ));
        }
    }
    for (i, t) in game.tiles.iter().enumerate() {
        for j in 0..6 {
            let dir = Vec2::from_angle(j as f32 * TAU / 6.);
            let neighbor = t.center + dir * 3f32.sqrt();
            if game
                .tiles
                .iter()
                .any(|cell| cell.center.distance_squared(neighbor) < 0.01)
            {
                continue;
            }
            let edge = |side: f32| t.center + dir * 0.8660254 + dir.perp() * side;
            let [a, b] = [edge(-0.5), edge(0.5)];
            let [u, v] = [a, b].map(|q| q.extend(0.));
            let [x, y] = [a, b].map(|q| q.extend(-0.09));
            s.face([x, y, u], rgb(0xa38360));
            s.face([u, y, v], rgb(0xc2a576));
        }
        s.terrain(t, hash(i as u32 + game.seed), i == game.tiles.len() / 2);
    }
    for &(i, j, p) in &game.links {
        let a = game.nodes[i].pos;
        let b = game.nodes[j].pos;
        let shoulder = (b - a).perp() * 0.047;
        s.road(a, b, 0.061, 0.014, 0x84745b);
        s.road(a, b, 0.051, 0.016, 0x45433f);
        for v in [-shoulder, shoulder] {
            s.road(a + v, b + v, 0.009, 0.018, COLORS[p]);
        }
        for k in 1..9 {
            let mid = a.lerp(b, k as f32 / 9.);
            let dash = (b - a) * 0.027;
            s.road(mid - dash, mid + dash, 0.005, 0.019, 0xe3d7ac);
        }
    }
    for (index, n) in game.nodes.iter().enumerate() {
        let Some(p) = n.owner else { continue };
        let faction = game.players[p].seat.faction;
        let radius = if n.level == 0 { 0.074 } else { 0.195 };
        s.column(n.pos, [0., 0.024], [radius, radius], 24, COLORS[p]);
        s.column(
            n.pos,
            [0.024, 0.026],
            [radius - 0.021, radius - 0.021],
            24,
            0x384450,
        );
        if n.level == 0 {
            continue;
        }
        if n.factory {
            s.miniature(20 + faction, n.pos, 0.48, COLORS[p]);
        } else if game.players[p].home == index {
            let unit = faction + if n.level == 2 { 8 } else { 5 };
            s.miniature(unit, n.pos, unit_length(unit), COLORS[p]);
        } else {
            let (base, size) = if n.level == 2 { (30, 0.50) } else { (27, 0.38) };
            s.miniature(base + faction, n.pos, size, COLORS[p]);
        }
        if game.players[p].home != index {
            let f = n.pos + Vec2::new(-0.16, 0.06);
            s.column(f, [0., 0.36], [0.009, 0.009], 5, 0x372e28);
            let d = Vec3::new(0.14, 0., -0.018);
            let a = f.extend(0.36);
            let b = f.extend(0.27);
            s.face([a, b, a + d], rgb(COLORS[p]));
            s.face([b, b + d, a + d], rgb(COLORS[p]));
        }
    }
    // Blend after all tiles, including neighbors underneath overhanging trees.
    s.vertices.append(&mut s.shadows);
    if hardware
        && let Some(gpu) = &models.gpu
        && gpu.render(&s.vertices, &mut s.pixels).is_none()
    {
        eprintln!("Board readback failed, drawing this frame in software");
        return render_with_backend(game, models, camera, theme, false);
    }
    Arc::new(RenderImage::new([image::Frame::new(s.pixels)]))
}

// Use the same bind pose and materials as the piece on the board.
pub fn unit_length(model: usize) -> f32 {
    // World units. A hex measures sqrt(3) between opposite sides.
    match model {
        8 => 0.46,
        14 | 15 => 0.50,
        16 => 0.61,
        _ => 0.28,
    }
}
pub const VIEW_SCALE: f32 = 7.1;
pub fn portrait(models: &Models, unit: usize) -> Option<Arc<RenderImage>> {
    miniature_view(models, 5 + unit, 0.22, true).map(|v| v.0)
}
pub fn miniature_view(
    models: &Models,
    index: usize,
    yaw: f32,
    portrait: bool,
) -> Option<(Arc<RenderImage>, Arc<RenderImage>)> {
    let gpu = models.gpu.as_ref()?;
    if models.meshes[index].is_empty() {
        return None;
    }
    let cam = Camera {
        w: if portrait { 144 } else { 256 },
        h: if portrait { 100 } else { 256 },
        focus: Vec2::new(0., if portrait { -0.22 } else { -0.11 }),
        yaw,
        zoom: if portrait { 8.15 } else { VIEW_SCALE },
        radius: 2,
    };
    let mut scene = Scene {
        cam,
        models,
        theme: 0,
        vertices: vec![],
        shadows: vec![],
        depth: vec![],
        pixels: image::RgbaImage::new(cam.w as u32, cam.h as u32),
    };
    scene.miniature(index, Vec2::ZERO, 1., 0xd2e2ee);
    gpu.render(&scene.vertices, &mut scene.pixels)?;
    let render = |pixels| Arc::new(RenderImage::new([image::Frame::new(pixels)]));
    let model = render(scene.pixels);
    if portrait {
        return Some((model.clone(), model));
    }
    let mut shadow = image::RgbaImage::new(cam.w as u32, cam.h as u32);
    gpu.render(&scene.shadows, &mut shadow)?;
    Some((model, render(shadow)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_controls_follow_panning_and_rotation() {
        for radius in 2..=5 {
            for i in 0..12 {
                let cam = Camera {
                    w: 817,
                    h: 629,
                    zoom: 2.5,
                    focus: Vec2::new(1.3, -0.91),
                    yaw: i as f32 * TAU / 12.,
                    radius,
                };
                let point = Vec2::new(-0.61, 1.5);
                let delta = cam.screen(point) - cam.screen(cam.focus);
                assert!((cam.focus + cam.offset(delta)).distance(point) < 0.0001);
            }
        }
    }
    #[test]
    #[ignore = "requires installed Generals and Zero Hour archives plus a GPU"]
    fn installed_models_render_on_gpu() {
        let models = Models::load();
        assert!(models.gpu.is_some());
        for (mesh, name) in models.meshes.iter().zip(super::super::assets::NAMES) {
            assert!(
                mesh.iter().any(|f| f.layer > 0 && f.uv[0] != f.uv[1]),
                "{name}"
            );
        }
        for unit in 0..6 {
            let picture = portrait(&models, unit).unwrap();
            assert!(
                picture
                    .as_bytes(0)
                    .unwrap()
                    .chunks_exact(4)
                    .filter(|p| p[3] > 200)
                    .count()
                    > 400
            );
        }
    }
}

pub fn valley(models: &Models, camera: Camera) -> Option<Arc<RenderImage>> {
    use crate::convoy::{POSTS, bank, route};
    use glam::vec2;
    let gpu = models.gpu.as_ref()?;
    let density = (3_800_000. / (camera.w * camera.h) as f32).sqrt().min(2.);
    let cam = Camera {
        w: (camera.w as f32 * density) as usize,
        h: (camera.h as f32 * density) as usize,
        ..camera
    };
    let mut s = Scene {
        cam,
        models,
        theme: 0,
        vertices: vec![],
        shadows: vec![],
        depth: vec![],
        pixels: image::RgbaImage::new(cam.w as u32, cam.h as u32),
    };
    for (x, y) in [(-1., -1.), (3., -1.), (-1., 3.)] {
        let q = cam.focus
            + cam.offset(vec2(
                x * cam.w as f32 * 0.5,
                (-y * 0.5 - 0.01) * cam.h as f32,
            ));
        s.vertices
            .push([x, y, 0.999, 1., 1., 1., 1., q.x, q.y, -10.]);
    }
    // A single height field follows each bank. Match the flat layer below
    // at the tree line and displace only the upper and lower ridges.
    let ridge = |x: f32, y: f32| {
        let p = vec2(x, y);
        let edge = (y.abs() - 2.23 + (x * 3.3).sin() * 0.13).clamp(0., 1.);
        let shore = ((x - bank(y)).abs() - 0.47).clamp(0., 1.);
        let rough = |k: f32| 1. - (2. * crate::relief::noise(p * k, 73) - 1.).abs();
        p.extend(shore * edge * (0.14 + 0.55 * rough(1.2) + 0.18 * rough(3.8) + 0.07 * rough(10.)))
    };
    for side in [-1., 1.] {
        for j in 0..64 {
            let y = side * (2. + j as f32 * 0.04);
            let mut a = ridge(-7., y);
            let mut b = ridge(-7., y + side * 0.04);
            for i in 1..=350 {
                let x = -7. + i as f32 * 0.04;
                let c = ridge(x, y);
                let d = ridge(x, y + side * 0.04);
                for tri in [[a, c, b], [b, c, d]] {
                    let n = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero() * side;
                    let sun = 0.52 + 0.66 * n.dot(Vec3::new(-0.6, -0.28, 0.75)).max(0.);
                    let start = s.vertices.len();
                    s.batch(
                        tri,
                        Vec3::splat(255. * sun),
                        1.,
                        tri.map(|v| v.truncate()),
                        0,
                    );
                    for (v, p) in s.vertices[start..].iter_mut().zip(tri) {
                        v[9] = -10.;
                        v[6] = 1. + p.z;
                    }
                }
                a = c;
                b = d;
            }
        }
    }
    let rand = |i: u32| hash(i + 163) as f32 / u32::MAX as f32;
    for i in 0..1360 {
        let x = rand(i) * 13. - 6.5;
        let y = rand(i + 1500) * 9. - 4.5;
        let p = vec2(x, y);
        if (x - bank(y)).abs() < 0.44
            || (y - route(x).y).abs() < 0.77
            || POSTS.iter().any(|a| a.distance(p) < 0.8)
            || (x.abs() > 3.4 && y.abs() < 1.65)
        {
            continue;
        }
        let r = rand(i + 3000);
        let ridge = y.abs() + 0.32 * (x * 3.2 + y).sin();
        if ridge > 2.60 {
            continue;
        } else if (x - bank(y)).abs() < 0.56 && y.abs() > 0.58 {
            s.oriented(35, p, 0.08 + r * 0.22, 0x817761, Vec2::from_angle(r * 15.));
        } else if ridge > 2.01 || (ridge > 1.18 && (x * 4. + y * 1.5).cos() > 0.6 && x.abs() > 0.88)
        {
            s.oriented(
                if i % 3 == 0 { 13 } else { 11 },
                p,
                0.28 + r * 0.42,
                0x447440,
                Vec2::from_angle(r * 8.),
            );
        }
    }
    for p in POSTS {
        let sign = p.y.signum();
        s.miniature(36, p + vec2(-0.29, 0.32 * sign), 0.53, 0xc0a477);
        s.miniature(33, p + vec2(0.22, 0.25 * sign), 0.32, 0xc0a477);
        s.miniature(18, p + vec2(0.43, 0.15 * sign), 0.18, 0xc0a477);
        s.miniature(37, p + vec2(0.03, 0.56 * sign), 0.58, 0xc0a477);
    }
    for (id, x, y, size) in [
        (20, -4.12, -1.06, 0.85),
        (27, -3.26, -1.42, 0.67),
        (30, 4.09, 1.1, 0.95),
        (17, 3.49, 1.28, 0.37),
        (17, 3.46, 1.68, 0.37),
        (2, 4.15, -1.39, 0.68),
        (33, 3.68, 0.90, 0.24),
    ] {
        s.miniature(id, vec2(x, y), size, 0x4d9eaa);
    }
    for sign in [-1., 1.] {
        s.road(
            vec2(-0.66, 0.246 * sign),
            vec2(0.66, 0.246 * sign),
            0.017,
            0.09,
            0xb4b0a7,
        );
        for i in -4..=4 {
            s.column(
                vec2(i as f32 * 0.16, 0.246 * sign),
                [0., 0.12],
                [0.026, 0.022],
                4,
                0x838281,
            );
        }
    }
    s.vertices.append(&mut s.shadows);
    gpu.render(&s.vertices, &mut s.pixels)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(s.pixels)])))
}
