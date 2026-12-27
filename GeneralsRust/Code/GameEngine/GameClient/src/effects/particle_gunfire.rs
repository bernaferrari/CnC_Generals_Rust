//! What a bullet looks like, for every gun: a short jet of flame at the
//! muzzle, a wisp of smoke, one brass shell, the
//! round itself as a thin streak, and whatever it knocks loose where it lands.
//!
//! All of it is a function of the round and its age. Nothing is simulated,
//! kept or drawn at random, so a thousand rifles cost a few sprites each and
//! every display rate shows the same shot.
use super::*;
use generals_sim::environment::EnvSample;
use generals_sim::material::Material;
use glam::Vec2;
use std::f32::consts::TAU;

/// World units per second. Slow enough for the eye to follow.
const SPEED: f32 = 1000.;
/// Seconds until the last dust of a round is gone.
const LIFE: f32 = 1.2;
const FLASH: f32 = 0.075;

/// One round, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GunRound {
    pub from: Vec3,
    pub to: Vec3,
    /// Seconds since it was fired, including the presented sub-frame.
    pub age: f32,
    pub seed: u32,
    /// 1 for a rifle.
    pub calibre: f32,
    /// What it struck. None is the ground.
    pub struck: Option<Material>,
}

/// A rocket motor burning in flight, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motor {
    /// Where the missile is drawn now.
    pub at: Vec3,
    /// World units per second.
    pub velocity: Vec3,
    pub damage: f32,
    /// Colour of the outer flame.
    pub flame: Vec3,
    pub seed: u32,
}

/// The flame belongs to the motor, so it is drawn on it. As sprites left in
/// the world it trailed a missile by half its length and more.
fn flame(motor: &Motor, time: f32, out: &mut Sprites) {
    let Some(way) = motor.velocity.try_normalize() else { return };
    let size = (motor.damage.max(1.).cbrt() / 3.4).clamp(0.7, 2.4);
    let flicker = 0.85 + 0.3 * chance(motor.seed, (time * 40.) as u32);
    let tail = motor.at - way * (3.2 * size);
    let long = (5. + 0.018 * motor.velocity.length().min(400.)) * size * flicker;
    out.streaks.push(streak(tail - way * long, tail, 2.2 * size, Vec3::new(1.9, 1.7, 1.25), motor.flame, 1.));
    out.glows.push(ParticleVertex {
        position: (tail - way * size).into(),
        size: [(9. * size).min(13.) * flicker; 2],
        color: (motor.flame * 0.6 + Vec3::new(0.8, 0.72, 0.4)).extend(1.).into(),
        uv_rect: [chance(motor.seed, 1), 0.5, time.fract(), 1.],
        alpha: 0.8,
        ..Default::default()
    });
}

#[derive(Default)]
struct Sprites {
    streaks: Vec<ParticleVertex>,
    glows: Vec<ParticleVertex>,
    sparks: Vec<ParticleVertex>,
    brass: Vec<ParticleVertex>,
    puffs: Vec<ParticleVertex>,
}

fn chance(seed: u32, lane: u32) -> f32 {
    let mut h = seed ^ lane.wrapping_mul(0x9e37_79b9);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h >> 8) as f32 / 0xFF_FFFF as f32
}

/// A hot line from `tail` to `head`, thin behind and bright in front.
pub(super) fn streak(tail: Vec3, head: Vec3, width: f32, front: Vec3, back: Vec3, alpha: f32) -> ParticleVertex {
    let d = head - tail;
    ParticleVertex {
        position: ((tail + head) * 0.5).into(),
        size: [width, width],
        color: front.extend(1.).to_array(),
        uv_rect: [d.x, d.y, d.z, width * 0.25],
        alpha,
        contact_plane: back.extend(1.).to_array(),
        ..Default::default()
    }
}

fn puff(at: Vec3, size: f32, tint: Vec3, alpha: f32, turn: f32, u: f32) -> ParticleVertex {
    ParticleVertex {
        position: at.into(),
        size: [size, size * 0.86],
        color: tint.extend(1.).to_array(),
        uv_rect: [turn, (turn * 7.).fract(), u, 1.],
        rotation: turn * TAU,
        alpha,
        ..Default::default()
    }
}

// A screen-space density estimate keeps overlapping glows from washing out
// the infantry. Bilinear weights avoid popping when the camera crosses a cell.
// The grid lives on the stack and is independent of the number of rounds.
const COLUMNS: usize = 48;
const ROWS: usize = 27;
struct FlashDensity {
    vp: Mat4,
    cells: [f32; COLUMNS * ROWS],
}

impl FlashDensity {
    fn weights(&self, point: Vec3) -> Option<[(usize, f32); 4]> {
        let p = self.vp * point.extend(1.);
        if !p.is_finite() || p.w <= 0. { return None; }
        let uv = p.truncate().truncate() / p.w * 0.5 + Vec2::splat(0.5);
        if uv.min_element() < -0.04 || uv.max_element() > 1.04 { return None; }
        let cell = uv.clamp(Vec2::ZERO, Vec2::ONE)
            * Vec2::new((COLUMNS - 4) as f32, (ROWS - 4) as f32) + Vec2::ONE;
        let start = cell.x as usize + COLUMNS * cell.y as usize;
        let (x, y) = (cell.x.fract(), cell.y.fract());
        Some([(start, (1.-x)*(1.-y)), (start+1, x*(1.-y)),
              (start+COLUMNS, (1.-x)*y), (start+COLUMNS+1, x*y)])
    }

    fn new(vp: Mat4, rounds: &[GunRound]) -> Self {
        let mut density = Self { vp, cells: [0.; COLUMNS * ROWS] };
        for round in rounds {
            if (0. ..FLASH).contains(&round.age)
                && let Some(weights) = density.weights(round.from)
            {
                for (index, weight) in weights {
                    density.cells[index] += weight * (1. - (round.age / FLASH).powi(2));
                }
            }
        }
        density
    }

    fn exposure(&self, point: Vec3) -> f32 {
        let Some(weights) = self.weights(point) else { return 1. };
        let mut light = 0.;
        let mut own = 0.;
        for (index, weight) in weights {
            light += weight * self.cells[index];
            own += weight * weight;
        }
        1. / (1. + 0.48 * (light / own - 1.).max(0.))
    }
}

fn draw(round: &GunRound, view: Mat4, density: &FlashDensity, sample: &impl Fn(Vec3) -> EnvSample, out: &mut Sprites) {
    let t = round.age;
    let path = round.to - round.from;
    let far = path.length();
    if !(0. ..LIFE).contains(&t) || !path.is_finite() || far < 1. {
        return;
    }
    let way = path / far;
    let r = |lane| chance(round.seed, lane);
    let big = round.calibre;
    // From far above a streak must still cover a pixel or two.
    let hair = 0.0021 * -(view * round.from.extend(1.)).z.min(0.);
    let hot = Vec3::new(1., 0.80, 0.46);
    if t < FLASH {
        let fade = 1. - (t / FLASH).powi(2);
        let exposure = density.exposure(round.from);
        // Protect the sharp opening spark. The longer, wider halo takes most
        // of the attenuation. Tracers, debris and the hit keep their timing.
        let jet = fade * exposure.sqrt();
        // The jet, two side vents and the glare around them.
        let long = big * (3.2 + 2.6 * r(1)) * (0.55 + 0.45 * fade);
        out.streaks.push(streak(round.from + way * long, round.from - way * 0.4, (2.6 * big).max(2. * hair), Vec3::new(1.8, 1.5, 1.0), Vec3::new(1.6, 0.62, 0.14), jet));
        let side = way.cross(Vec3::Z).normalize_or(Vec3::Y);
        let lift = side.cross(way);
        for s in [-1., 1.] {
            let vent = (side * s + lift * (r(2) - 0.3) + way * 0.5) * (1.5 * big * (0.6 + 0.6 * r(3)));
            out.streaks.push(streak(round.from + way * 0.5 + vent, round.from + way * 0.3, 1.5 * big, hot, Vec3::new(0.8, 0.25, 0.05), 0.8 * fade * exposure));
        }
        out.glows.push(ParticleVertex {
            position: (round.from + way * 0.9 * big).into(),
            size: [6.4 * big; 2],
            color: [1.7, 1.2, 0.62, 1.],
            uv_rect: [r(4), r(5), t, 1.],
            alpha: fade * exposure,
            ..Default::default()
        });
    }
    // Every round leaves a streak. One in three is a bright tracer.
    let head = t * SPEED;
    let tracer = round.seed.is_multiple_of(3);
    let long = if tracer { 26. } else { 15. };
    if head - long < far && head > 0. {
        let (a, b) = ((head - long).max(0.), head.min(far));
        if b - a > 0.5 {
            let (front, back) = if tracer { (Vec3::new(1., 0.90, 0.66), Vec3::new(0.95, 0.36, 0.08)) }
                else { (Vec3::new(0.80, 0.77, 0.70), Vec3::new(0.18, 0.15, 0.12)) };
            out.streaks.push(streak(
                round.from + way * a, round.from + way * b,
                ((if tracer { 1.1 } else { 0.7 }) * big).max(hair), front, back, if tracer { 0.95 } else { 0.5 },
            ));
        }
    }
    // Smoke hangs at the muzzle for a moment.
    let u = t / 0.55;
    if (0.03..1.).contains(&u) {
        let drift = way * (3.4 * (1. - (-t / 0.09).exp())) + Vec3::Z * (3.2 * t);
        out.puffs.push(puff(round.from + drift, big * (1.3 + 3.4 * u.sqrt()), Vec3::new(0.80, 0.78, 0.74), 0.24 * (1. - u) * (1. - u), r(6), u));
    }
    // Brass flips out to the right and drops.
    let side = way.cross(Vec3::Z).normalize_or(Vec3::Y);
    let start = round.from - way * (4.5 * big);
    let v = side * (9. + 6. * r(7)) + Vec3::Z * (10. + 7. * r(8)) - way * 3.;
    let shell = start + v * t - Vec3::Z * (36. * t * t);
    if t < 0.62 && shell.z > start.z - 9.5 {
        let turn = t * (22. + 12. * r(9));
        out.brass.push(ParticleVertex {
            position: shell.into(),
            size: [0.62 * big, 0.26 * big],
            color: (Vec3::new(0.80, 0.58, 0.24) * (0.85 + 0.5 * turn.cos().max(0.))).extend(1.).to_array(),
            uv_rect: [r(10), r(11), t, 1.],
            rotation: turn,
            alpha: 1.,
            ..Default::default()
        });
    }
    // ---- where it lands
    let hit = t - far / SPEED;
    if hit < 0. {
        return;
    }
    let (right, up) = (view.row(0).truncate(), view.row(1).truncate());
    let mut spray = |count: u32, speed: f32, life: f32, size: f32, back: f32| {
        for i in 0..count {
            let life = life * (0.5 + 0.5 * r(20 + i));
            if hit >= life { continue; }
            let turn = (i as f32 + r(30 + i)) / count as f32 * TAU;
            let v = (Vec3::new(turn.cos(), turn.sin(), 0.5 + 1.1 * r(40 + i)) - way * back).normalize() * speed * (0.5 + 0.7 * r(50 + i));
            let at = round.to + v * hit - Vec3::Z * (40. * hit * hit);
            let now = v - Vec3::Z * (80. * hit);
            let trail = Vec2::new(right.dot(now), -up.dot(now));
            let trail = trail.normalize_or_zero() * (trail.length() / 80.).min(0.85);
            let cool = hit / life;
            out.sparks.push(ParticleVertex {
                position: at.into(),
                size: [size; 2],
                color: Vec3::new(1., 0.92, 0.74).lerp(Vec3::new(1., 0.42, 0.1), cool).extend(1.).to_array(),
                uv_rect: [trail.x, trail.y, hit * 9. + i as f32, size * (1. - cool)],
                alpha: 1. - cool * cool,
                ..Default::default()
            });
        }
    };
    let mut cloud = |tint: Vec3, size: f32, life: f32, rise: f32, alpha: f32, back: f32| {
        let u = hit / life;
        if u >= 1. { return; }
        let grown = size * (0.35 + 0.65 * (1. - (-hit / 0.10).exp()) + 0.35 * u);
        for i in 0..2 {
            let kick = 1. - (-hit / 0.14).exp();
            let at = round.to - way * (back * kick) + Vec3::new(r(60 + i) - 0.5, r(62 + i) - 0.5, 0.) * size * 0.7
                + Vec3::Z * (rise * kick * (0.45 + 0.6 * i as f32) + 0.2 * size);
            out.puffs.push(puff(at, grown * (1. - 0.25 * i as f32), tint * (0.92 + 0.16 * r(64 + i)), alpha * (1. - u).powf(1.6), r(66 + i), u));
        }
    };
    // A bullet knocks flakes off a wall, and now and then takes out a window.
    // Flakes are all it takes: nothing here is bigger than a hand.
    if let Some(solid) = round.struck.filter(|m| !matches!(m, Material::Flesh | Material::Metal)) {
        let glass = r(80) < 0.16;
        let tint = if glass { Vec3::new(0.80, 0.93, 1.) } else { Vec3::from(solid.props().albedo).lerp(Vec3::splat(0.66), 0.35) };
        for i in 0..if glass { 5 } else { 3 } {
            let life = 0.45 + 0.35 * r(81 + i);
            if hit >= life { continue; }
            let v = Vec3::new(r(87 + i) - 0.5, r(93 + i) - 0.5, 0.25 + 0.7 * r(99 + i)) * 20. - way * (7. + 9. * r(105 + i));
            let turn = hit * (14. + 16. * r(111 + i));
            let size = (0.35 + 0.55 * r(117 + i)) * big.min(1.5);
            let glint = if glass { 0.7 + 1.5 * turn.sin().max(0.).powi(6) } else { 0.8 + 0.25 * turn.cos() };
            out.brass.push(ParticleVertex {
                position: (round.to + v * hit - Vec3::Z * (37. * hit * hit)).into(),
                size: [size, size * 0.7],
                color: (tint * glint).extend(1.).to_array(),
                uv_rect: [r(123 + i), r(129 + i), hit, 1.],
                rotation: turn,
                alpha: 1. - (hit / life).powi(4),
                ..Default::default()
            });
        }
    }
    match round.struck {
        // A tug at the cloth and a little dust. The body does the acting.
        Some(Material::Flesh) => cloud(Vec3::new(0.50, 0.33, 0.27), 2.6 * big, 0.38, 1.2, 0.5, 1.6),
        Some(Material::Metal) => {
            spray(5, 60., 0.26, 1.3 * big, 0.7);
            cloud(Vec3::splat(0.6), 1.8 * big, 0.3, 1., 0.3, 1.);
        }
        Some(solid) => {
            spray(2, 48., 0.2, 1.1 * big, 0.8);
            cloud(Vec3::from(solid.props().albedo).lerp(Vec3::splat(0.75), 0.3), 4. * big, 0.8, 2., 0.55, 2.4);
        }
        None => {
            let ground = sample(round.to);
            if ground.material == Material::Water {
                cloud(Vec3::new(0.85, 0.90, 0.94), 3. * big, 0.5, 6., 0.6, 0.);
            } else {
                let dry = 1. - 0.5 * ground.wetness;
                cloud(Vec3::from(ground.material.props().albedo).lerp(Vec3::splat(0.72), 0.22), 4.2 * big * dry, 0.85, 4.2, 0.72, 0.6);
                if ground.material.props().hardness >= 0.8 { spray(3, 52., 0.24, 1.2 * big, -0.6); }
            }
        }
    }
}

impl ParticleRenderFrame {
    /// Every round still in the air or in the dust, and every burning motor.
    pub fn add_gunfire(&mut self, mirror: Option<&mut Self>, rounds: &[GunRound], motors: &[Motor], time: f32, sample: impl Fn(Vec3) -> EnvSample) {
        if self.uniforms.source_z_up == 0 || rounds.is_empty() && motors.is_empty() {
            return;
        }
        let view = Mat4::from_cols_array_2d(&self.uniforms.view_matrix);
        let mut out = Sprites::default();
        let projection = Mat4::from_cols_array_2d(&self.uniforms.projection_matrix);
        let density = FlashDensity::new(projection * view, rounds);
        for round in rounds {
            draw(round, view, &density, &sample, &mut out);
        }
        for motor in motors { flame(motor, time, &mut out); }
        use ParticleShaderType::{Additive, Alpha};
        let mut mirror = mirror.filter(|frame| frame.uniforms.source_z_up != 0);
        // Those flames replace the authored flares, which mark a motor light
        // with a negative phase.
        for frame in std::iter::once(&mut *self).chain(mirror.as_deref_mut()) {
            for batch in &mut frame.batches {
                if matches!(batch.field, FieldShader::Glow { .. }) { batch.vertices.retain(|v| v.uv_rect[0] > -1.); }
            }
            frame.batches.retain(|batch| !batch.vertices.is_empty());
        }
        for (vertices, shader_type, field, texture) in [
            (out.puffs, Alpha, FieldShader::Plume { motion: 1., density: 1. }, "EXSmokePuff.tga"),
            (out.brass, Alpha, FieldShader::Fragment { motion: 1., density: 1. }, "EXGenBit02.tga"),
            (out.glows, Additive, FieldShader::Glow { motion: 1., density: 1. }, "EXLnzFlar2.tga"),
            (out.sparks, Additive, FieldShader::Spark { motion: 1., density: 1. }, "EXSpark01.tga"),
            (out.streaks, Additive, FieldShader::Trail, "EXContrail.tga"),
        ] {
            if vertices.is_empty() { continue; }
            let batch = PreparedParticleBatch {
                heat: None, impact: None, plume_base: None, burst: false, exhaust: None, taint: None, emits_heat: false,
                shader_type, field, verify_artwork: false, texture_name: texture.into(), vertices,
            };
            if let Some(reflection) = mirror.as_deref_mut() {
                reflection.particles_rendered += batch.vertices.len();
                reflection.batches.push(batch.clone());
            }
            self.particles_rendered += batch.vertices.len();
            self.batches.push(batch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprites(age: f32, struck: Option<Material>) -> Sprites {
        let round = GunRound { from: Vec3::Z * 10., to: Vec3::X * 100., age, seed: 3, calibre: 1., struck };
        let mut out = Sprites::default();
        draw(&round, Mat4::IDENTITY, &FlashDensity::new(Mat4::IDENTITY, &[round]), &|_| EnvSample { material: Material::Sand, ..Default::default() }, &mut out);
        out
    }

    #[test]
    fn a_volley_bounds_local_glare_without_dimming_distant_shots() {
        let round = GunRound { from: Vec3::ZERO, to: Vec3::X * 10., age: 0., seed: 1, calibre: 1., struck: None };
        let one = FlashDensity::new(Mat4::IDENTITY, &[round]);
        assert_eq!(one.exposure(round.from), 1.);
        let volley = FlashDensity::new(Mat4::IDENTITY, &[round; 100]);
        assert!(volley.exposure(round.from) * 100. < 2.1);
        assert_eq!(volley.exposure(Vec3::X * 0.7), 1.);
        let spent = FlashDensity::new(Mat4::IDENTITY, &[GunRound {age: FLASH, ..round}; 100]);
        assert_eq!(spent.exposure(round.from), 1.);
    }

    #[test]
    fn a_round_flashes_flies_lands_and_is_gone() {
        assert!(sprites(0., None).glows.len() == 1);
        assert!(sprites(0.08, None).glows.is_empty());
        let flying = sprites(0.09, None);
        let head = flying.streaks[0].position[0] + 0.5 * flying.streaks[0].uv_rect[0];
        assert!((80. ..100.).contains(&head), "{head}");
        assert!(sprites(0.2, None).streaks.is_empty(), "the streak stops where it lands");
        assert!(sprites(0.2, None).puffs.iter().any(|p| p.position[0] > 90.));
        let late = sprites(LIFE, None);
        assert!(late.puffs.is_empty() && late.brass.is_empty() && late.sparks.is_empty());
    }

    #[test]
    fn only_hard_things_throw_sparks() {
        assert!(!sprites(0.15, Some(Material::Metal)).sparks.is_empty());
        assert!(sprites(0.15, Some(Material::Flesh)).sparks.is_empty());
        assert!(sprites(0.15, None).sparks.is_empty());
    }
}
