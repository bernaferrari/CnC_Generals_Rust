//! Cached orthographic miniature scene. Image and picking share one camera.
//! The camera looks down on the W3D XY plane, with Z pointing upwards.
use super::island::*;
use glam::{Vec2, Vec3};
use gpui_kit::RenderImage;
use std::{f32::consts::TAU, path::PathBuf, sync::Arc};

pub const THEMES: [&str; 3] = ["Emerald Coast", "Desert Dawn", "Frost Harbor"];
const MODELS: [&str; 5] = [
    "CBFARMSILO",
    "CBOilRefny",
    "CBTower01",
    "CBGrasHut1_S",
    "ZBODerrick",
];
type Face = [Vec3; 3];
pub struct Models {
    meshes: [Vec<Face>; 5],
}
impl Models {
    pub fn load() -> Self {
        let dir = std::env::var_os("FRONTIER_W3D")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tools/w3d_to_gltf/W3D")
            });
        let meshes = MODELS.map(|name| {
            let file = dir.join(format!(
                "{name}.{}",
                if name == "CBOilRefny" { "w3d" } else { "W3D" }
            ));
            let Ok(chunks) = ww3d_core::load_w3d_file(file) else {
                return vec![];
            };
            // Static miniatures use the principal rigid mesh. Ignore auxiliary
            // particle sockets and meshes that need a separate bone animation.
            let Some(mesh) = chunks
                .into_iter()
                .filter_map(|c| match c {
                    ww3d_core::W3DChunk::Mesh(m) => Some(m),
                    _ => None,
                })
                .max_by_key(|m| m.triangles.len())
            else {
                return vec![];
            };
            let points: Vec<Vec3> = mesh.vertices.into_iter().map(Into::into).collect();
            let min = points
                .iter()
                .copied()
                .fold(Vec3::splat(f32::INFINITY), Vec3::min);
            let max = points
                .iter()
                .copied()
                .fold(Vec3::splat(f32::NEG_INFINITY), Vec3::max);
            let size = (max - min).max_element();
            if size <= 0. || !size.is_finite() {
                return vec![];
            }
            let origin = ((max + min) * 0.5).with_z(min.z);
            mesh.triangles
                .into_iter()
                .filter(|t| t.vindex.iter().all(|&i| (i as usize) < points.len()))
                .map(|t| t.vindex.map(|i| (points[i as usize] - origin) / size))
                .collect()
        });
        eprintln!(
            "Frontier Isles loaded {} local W3D miniatures",
            meshes.iter().filter(|m| !m.is_empty()).count()
        );
        Self { meshes }
    }
}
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
    pub yaw: f32,
    pub zoom: f32,
    pub large: bool,
}
impl Camera {
    fn scale(self) -> f32 {
        (self.w as f32 / 9.6).min(self.h as f32 / 7.55)
            * self.zoom
            * if self.large { 0.72 } else { 1. }
    }
    fn project(self, p: Vec3) -> Vec3 {
        let q = Vec2::from_angle(self.yaw).rotate(p.truncate());
        Vec3::new(
            self.w as f32 * 0.5 + q.x * self.scale(),
            self.h as f32 * 0.51 + (q.y * 0.78 - p.z * 0.626) * self.scale(),
            0.626 * q.y + 0.78 * p.z,
        )
    }
    pub fn screen(self, p: Vec2) -> Vec2 {
        self.project(p.extend(0.08)).truncate()
    }
}
struct Scene<'a> {
    cam: Camera,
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
    fn face(&mut self, f: Face, c: Vec3) {
        let [a, b, d] = f;
        let n = (b - a).cross(d - a).normalize_or_zero();
        let light = Vec3::new(-0.46, -0.36, 0.81);
        let sun = if n.z < -0.01 { -n } else { n };
        let tint = match self.theme {
            1 => Vec3::new(1.12, 0.94, 0.8),
            2 => Vec3::new(0.9, 1., 1.09),
            _ => Vec3::ONE,
        };
        self.raster(f, c * tint * (0.56 + 0.6 * sun.dot(light).max(0.)), false);
        if a.z.max(b.z).max(d.z) > 0.05 {
            self.raster(
                f.map(|p| (p + Vec3::new(0.57, 0.44, 0.) * p.z).with_z(0.006)),
                Vec3::ZERO,
                true,
            );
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
            let h = (f[0].z + f[1].z + f[2].z) / 3.;
            let color = if h > 0.7 {
                0x934736
            } else if h < 0.08 {
                0x746c56
            } else {
                paint
            };
            self.face(f.map(|v| center.extend(0.012) + v * size), rgb(color));
        }
    }
    fn terrain(&mut self, t: &Tile, seed: u32) {
        let p = t.center;
        let colors = [
            [0x76a34d, 0x909184, 0xb78f5c, 0xe1b348],
            [0x999449, 0xb28765, 0xd9ad70, 0xe0b04c],
            [0x709990, 0xb6cbd1, 0x939eaa, 0xd4b575],
        ];
        self.column(p, [-0.32, -0.11], [0.993, 0.991], 6, 0x81563d);
        self.column(p, [-0.11, -0.045], [0.991, 0.985], 6, 0xffda91);
        self.column(
            p,
            [-0.045, 0.],
            [0.985, 0.941],
            6,
            colors[self.theme][t.kind],
        );
        let rand = |i: u32| hash(seed.wrapping_add(i)) as f32 / u32::MAX as f32;
        let turn = Vec2::from_angle((seed % 6) as f32 * TAU / 6.);
        let spot = |i: u32| p + Vec2::from_angle(rand(i) * TAU) * rand(i + 30).sqrt() * 0.68;
        for i in 0..15 {
            self.column(
                spot(i + 80),
                [0., 0.004],
                [0.018 + rand(i + 130) * 0.052, 0.02],
                5,
                colors[self.theme][t.kind],
            );
        }
        match t.kind {
            0 => {
                for i in 0..15 {
                    let q = spot(i);
                    let s = 0.28 + rand(i + 60) * 0.54;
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
            1 => {
                for (delta, h, r) in [
                    (Vec2::new(-0.32, 0.12), 0.67, 0.4),
                    (Vec2::new(0.15, -0.15), 1.12, 0.53),
                    (Vec2::new(0.33, 0.26), 0.5, 0.29),
                ] {
                    let q = p + turn.rotate(delta);
                    let h = h * (0.72 + 0.35 * rand(49));
                    self.column(
                        q,
                        [0., h * 0.68],
                        [r, r * 0.38],
                        7,
                        if self.theme == 1 { 0xba6540 } else { 0x72808c },
                    );
                    self.column(
                        q,
                        [h * 0.68, h],
                        [r * 0.38, 0.],
                        7,
                        if self.theme == 1 { 0xf1b56d } else { 0xe6f4fa },
                    );
                }
            }
            2 => {
                self.miniature(
                    1,
                    p + turn.rotate(Vec2::new(-0.12, 0.12)),
                    0.92 + rand(19) * 0.18,
                    0xc2b69b,
                );
                self.miniature(4, p + turn.rotate(Vec2::new(0.29, -0.24)), 0.61, 0x756658);
                for x in [-0.28, -0.05] {
                    let q = p + turn.rotate(Vec2::new(x, -0.28));
                    self.column(q, [0., 0.56], [0.075, 0.055], 8, 0x393b40);
                    self.column(q, [0.56, 0.62], [0.06, 0.06], 8, 0xe18b4f);
                }
            }
            _ => {
                for j in -4i32..=4 {
                    let a = p + turn.rotate(Vec2::new(j as f32 * 0.134, 0.));
                    self.road(
                        a - turn.perp() * 0.5,
                        a + turn.perp() * 0.5,
                        0.047,
                        0.019,
                        if j % 2 == 0 { 0xf4c655 } else { 0xdaa63c },
                    );
                }
                self.miniature(0, p + turn.rotate(Vec2::new(0.26, -0.23)), 0.78, 0xffe5af);
                self.miniature(3, p + turn.rotate(Vec2::new(-0.24, 0.18)), 0.6, 0xc7834c);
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
    // Limit the supersampled depth buffer on large displays.
    let density = (3_600_000. / (camera.w * camera.h) as f32).sqrt().min(2.);
    let w = (camera.w as f32 * density).round() as usize;
    let h = (camera.h as f32 * density).round() as usize;
    let cam = Camera { w, h, ..camera };
    let mut s = Scene {
        cam,
        depth: vec![f32::NEG_INFINITY; w * h],
        pixels: image::RgbaImage::new(w as u32, h as u32),
        models,
        theme,
    };
    // Distance to the coast at quarter resolution. Hex sides generate
    // shallow shelves and the open sea falls away into deeper blue.
    let stride = w.div_ceil(4);
    let mut coast = vec![4f32; stride * h.div_ceil(4)];
    let radius = cam.scale() * 2.6;
    let unrotate = Vec2::from_angle(-cam.yaw);
    let scale = cam.scale();
    for t in &game.tiles {
        let center = cam.project(t.center.extend(-0.30)).truncate();
        let lo = (center - Vec2::splat(radius)).max(Vec2::ZERO) / 4.;
        let hi = (center + Vec2::splat(radius)) / 4.;
        for y in lo.y as usize..(hi.y as usize).min(h.div_ceil(4)) {
            for x in lo.x as usize..(hi.x as usize).min(stride) {
                let delta =
                    (Vec2::new(x as f32, y as f32) * 4. - center) / Vec2::new(scale, scale * 0.78);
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
        let shimmer =
            hash((x / 17).wrapping_mul(71) ^ (y / 2).wrapping_mul(3511)) as f32 / u32::MAX as f32;
        let water = deep.lerp(reef, 1. / (1. + r * r * 4.8));
        *c = image::Rgba(pixel(
            water * (0.93 + shimmer * 0.11)
                + Vec3::splat(foam * 96. + (shimmer - 0.975).max(0.) * 1550.),
        ));
    }
    for (i, t) in game.tiles.iter().enumerate() {
        s.terrain(t, hash(i as u32 + game.seed));
    }
    for &(i, j, p) in &game.links {
        let a = game.nodes[i].pos;
        let b = game.nodes[j].pos;
        s.road(a, b, 0.103, 0.038, 0x30251f);
        s.road(a, b, 0.067, 0.046, COLORS[p]);
    }
    for n in &game.nodes {
        let Some(p) = n.owner else { continue };
        s.column(n.pos, [0., 0.1], [0.165, 0.15], 10, COLORS[p]);
        if n.level == 0 {
            continue;
        }
        if n.level == 2 {
            s.miniature(2, n.pos, 0.91, COLORS[p]);
        } else {
            s.column(n.pos, [0.1, 0.32], [0.21, 0.21], 4, 0xffeed0);
            s.column(n.pos, [0.32, 0.51], [0.26, 0.04], 4, COLORS[p]);
        }
        let f = n.pos + Vec2::new(-0.15, -0.08);
        s.column(f, [0., 0.8], [0.016, 0.016], 5, 0x372e28);
        let d = Vec3::new(0.29, 0., -0.08);
        s.face(
            [f.extend(0.8), f.extend(0.59), f.extend(0.8) + d],
            rgb(COLORS[p]),
        );
    }
    Arc::new(RenderImage::new([image::Frame::new(s.pixels)]))
}
