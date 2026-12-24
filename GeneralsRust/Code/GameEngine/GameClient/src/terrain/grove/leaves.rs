//! Our own leaf pictures, drawn once at startup. Red is brightness, green is
//! how much light passes through, blue tells one leaf from the next.
use glam::Vec2;

pub const SIDE: usize = 256;
pub const LAYERS: usize = 6;
pub const MIPS: usize = 6;
/// Alpha below this is cut. Mips keep the same share of the picture above it.
const CUT: f32 = 0.45;

struct Sheet {
    px: Vec<[f32; 4]>,
}

fn noise(i: usize, k: u32) -> f32 {
    let x = (i as u32).wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
    let x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
    ((x ^ (x >> 13)) & 0xffff) as f32 / 65535.
}

impl Sheet {
    /// One leaf blade from `foot` along `dir`, widest a third of the way up.
    fn blade(&mut self, foot: Vec2, dir: Vec2, long: f32, wide: f32, light: f32, hue: f32) {
        let tip = foot + dir * long;
        let pad = wide + 0.01;
        let lo = ((foot.min(tip) - pad) * SIDE as f32).max(Vec2::ZERO);
        let hi = ((foot.max(tip) + pad) * SIDE as f32).min(Vec2::splat(SIDE as f32 - 1.));
        for y in lo.y as usize..=hi.y.max(0.) as usize {
            for x in lo.x as usize..=hi.x.max(0.) as usize {
                let p = (Vec2::new(x as f32, y as f32) + 0.5) / SIDE as f32 - foot;
                let along = p.dot(dir) / long;
                if !(0. ..=1.).contains(&along) {
                    continue;
                }
                let across = p.dot(dir.perp());
                let half = wide * (along.powf(0.6) * (1. - along).powf(0.75) * 1.9);
                let cover = ((half - across.abs()) * SIDE as f32 + 0.5).clamp(0., 1.);
                if cover <= 0. {
                    continue;
                }
                // One half of the blade catches the light, the rib is thick.
                let rib = (across.abs() / half.max(1e-4)).min(1.);
                let shade = light * (0.86 + 0.18 * across.signum() * rib + 0.12 * along);
                let pass = 0.35 + 0.65 * rib;
                let old = &mut self.px[y * SIDE + x];
                let a = cover + old[3] * (1. - cover);
                for (c, v) in [shade, pass, hue].into_iter().enumerate() {
                    old[c] = (v * cover + old[c] * old[3] * (1. - cover)) / a;
                }
                old[3] = a;
            }
        }
    }
}

fn draw(layer: usize) -> Vec<[f32; 4]> {
    let mut s = Sheet { px: vec![[0.7, 0.6, 0.5, 0.]; SIDE * SIDE] };
    match layer {
        // A clump of broad leaves, dark ones first.
        0 => {
            for i in 0..132 {
                let depth = i as f32 / 132.;
                let a = noise(i, 1) * std::f32::consts::TAU;
                // Sprigs reach out unevenly, so no clump ends in a circle.
                let sprig = (a * 3. + 0.7).sin() * 0.5 + (a * 5. + 2.1).sin() * 0.5;
                let r = (0.335 + 0.10 * sprig) * noise(i, 2).sqrt();
                // Leaves point any way they like, or a clump reads as a flower.
                let dir = Vec2::from_angle(noise(i, 3) * std::f32::consts::TAU);
                let long = 0.13 + 0.07 * noise(i, 4);
                let foot = Vec2::splat(0.5) + Vec2::from_angle(a) * r - dir * (long * 0.5);
                s.blade(foot, dir, long, long * 0.36, 0.52 + 0.38 * depth + 0.14 * noise(i, 6), noise(i, 5));
            }
        }
        // A needled bough. V runs from the trunk to the tip.
        1 => {
            for k in 0..15 {
                let v = 0.03 + k as f32 / 15. * 0.82;
                for side in [-1f32, 1.] {
                    let long = 0.47 * (1.02 - v).powf(0.7) * (0.82 + 0.25 * noise(k, 7));
                    let twig = Vec2::new(side * 0.80, 0.60).normalize();
                    let foot = Vec2::new(0.5, v);
                    for n in 0..26 {
                        let t = n as f32 / 26.;
                        let at = foot + twig * (long * t);
                        for lean in [-0.62f32, 0.62] {
                            let dir = Vec2::from_angle(lean).rotate(twig);
                            let light = 0.52 + 0.42 * t + 0.10 * noise(n * 31 + k, 8);
                            s.blade(at, dir, 0.054 * (1.15 - 0.5 * t), 0.0075, light, noise(k, 9));
                        }
                    }
                }
            }
            s.blade(Vec2::new(0.5, 0.), Vec2::Y, 1., 0.012, 0.42, 0.5);
        }
        // A palm frond: leaflets sweep forward from a pale rib.
        2 => {
            for k in 0..19 {
                let v = 0.07 + k as f32 / 19. * 0.87;
                let swell = (v * 5.).min(1.) * (1.04 - v).powf(0.48);
                for side in [-1f32, 1.] {
                    let dir = Vec2::new(side, 0.30 + 0.75 * v).normalize();
                    let long = 0.50 * swell * (0.88 + 0.16 * noise(k, 11)) / dir.x.abs().max(0.6) * 0.92;
                    let light = 0.66 + 0.30 * noise(k * 2 + (side > 0.) as usize, 12);
                    s.blade(Vec2::new(0.5, v), dir, long, 0.0215, light, noise(k, 13));
                }
            }
            s.blade(Vec2::new(0.5, 0.), Vec2::Y, 1.0, 0.014, 1.15, 0.9);
        }
        // Hanging strands of narrow leaves, or a stand of blades.
        3 => {
            for strand in 0..4 {
                let u = 0.14 + 0.24 * strand as f32;
                for k in 0..16 {
                    let v = k as f32 / 17. + 0.02 * noise(k + strand * 40, 21);
                    let side = if k % 2 == 0 { 1. } else { -1. };
                    let dir = Vec2::new(side * 0.42, 1.).normalize();
                    let light = 0.60 + 0.40 * noise(k + strand * 40, 22);
                    s.blade(Vec2::new(u, v), dir, 0.15, 0.036, light, noise(k + strand * 40, 23));
                }
                s.blade(Vec2::new(u, 0.), Vec2::Y, 0.98, 0.012, 0.6, 0.5);
            }
        }
        // Bare twigs forking outward from the middle.
        5 => {
            for i in 0..13 {
                let a = i as f32 / 13. * std::f32::consts::TAU + 0.4 * noise(i, 41);
                let dir = Vec2::from_angle(a);
                let long = 0.30 + 0.16 * noise(i, 42);
                s.blade(Vec2::splat(0.5), dir, long, 0.017, 0.7, 0.5);
                for k in 0..5 {
                    let foot = Vec2::splat(0.5) + dir * (long * (0.30 + 0.13 * k as f32));
                    let lean = if k % 2 == 0 { 0.75 } else { -0.75 };
                    s.blade(foot, Vec2::from_angle(a + lean), 0.17 - 0.018 * k as f32, 0.012, 0.85, noise(i * 8 + k, 43));
                }
            }
        }
        // A spray of long narrow leaves from one twig.
        _ => {
            for i in 0..34 {
                let v = noise(i, 31) * 0.72;
                let a = (noise(i, 32) - 0.5) * 2.1;
                let dir = Vec2::from_angle(a).rotate(Vec2::Y);
                s.blade(Vec2::new(0.5, v), dir, 0.30, 0.021, 0.55 + 0.45 * i as f32 / 34., noise(i, 33));
            }
        }
    }
    s.px
}

fn share(px: &[[f32; 4]], gain: f32) -> f32 {
    px.iter().filter(|p| p[3] * gain >= CUT).count() as f32 / px.len() as f32
}

/// Every mip of every layer, layer first, as `queue.write_texture` data.
pub fn paint() -> Vec<Vec<Vec<u8>>> {
    (0..LAYERS)
        .map(|layer| {
            let mut px = draw(layer);
            let mut side = SIDE;
            let whole = share(&px, 1.);
            let mut mips = Vec::with_capacity(MIPS);
            for mip in 0..MIPS {
                if mip > 0 {
                    side /= 2;
                    px = (0..side * side)
                        .map(|i| {
                            let (x, y) = (i % side * 2, i / side * 2);
                            let four = [(0, 0), (1, 0), (0, 1), (1, 1)]
                                .map(|(dx, dy)| px[(y + dy) * side * 2 + x + dx]);
                            let a: f32 = four.iter().map(|p| p[3]).sum();
                            let mut out = [0.; 4];
                            for c in 0..3 {
                                // Weight by cover, so gaps never darken an edge.
                                out[c] = four.iter().map(|p| p[c] * (p[3] + 1e-3)).sum::<f32>() / (a + 4e-3);
                            }
                            out[3] = a / 4.;
                            out
                        })
                        .collect();
                }
                // Raise the cover until as much of the picture survives the cut.
                let (mut lo, mut hi) = (0.25, 6.);
                for _ in 0..14 {
                    let mid = (lo + hi) * 0.5;
                    if share(&px, mid) < whole { lo = mid } else { hi = mid }
                }
                let gain = if mip == 0 { 1. } else { hi };
                mips.push(
                    px.iter()
                        .flat_map(|p| [p[0] * 0.8, p[1], p[2], p[3] * gain])
                        .map(|v| (v.clamp(0., 1.) * 255.) as u8)
                        .collect(),
                );
            }
            mips
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_leaves_keep_their_cover() {
        for (layer, mips) in paint().iter().enumerate() {
            let share = |m: &Vec<u8>| {
                m.chunks(4).filter(|p| p[3] as f32 >= CUT * 255.).count() as f32 / (m.len() / 4) as f32
            };
            let whole = share(&mips[0]);
            assert!((0.12..0.8).contains(&whole), "layer {layer} covers {whole}");
            for m in &mips[1..4] {
                assert!((share(m) - whole).abs() < 0.1, "layer {layer}");
            }
        }
    }
}
