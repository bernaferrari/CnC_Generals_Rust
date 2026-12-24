//! Enhanced crash breakup fragments: the spray a wreck throws when it hits
//! the ground at speed. Hot sparks streak ahead of a metal hull and skitter
//! along the ground, torn skin flakes tumble and glint as they arc away,
//! and the ground itself is thrown forward in clods tinted by what it is.
//!
//! Every fragment is a closed form of its age and a fixed per-wreck phase:
//! no emitter, random draw or saved state, so every display rate and a
//! restored game show the same breakup. Only the Enhanced particle path
//! calls into this module; the authored debris models are thrown by the
//! simulation (`crash_skid::fling_crash_breakup`).
use super::*;
use generals_sim::environment::EnvSample;
use generals_sim::material::Material;
use glam::Vec2;

/// Seconds the longest-lived fragment stays visible after ground contact.
pub const CRASH_BREAKUP_SECONDS: f32 = 2.6;

/// Fall acceleration of thrown fragments, world units per second squared.
const GRAVITY: f32 = 150.;

/// One wreck striking the ground (Z-up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrashBreakup {
    pub at: Vec3,
    /// Unit ground direction of travel at contact.
    pub heading: Vec2,
    /// Ground speed at contact, world units per second.
    pub speed: f32,
    /// Seconds since contact, including the presented sub-frame.
    pub age: f32,
    /// Stable per-wreck phase so neighbouring crashes do not repeat.
    pub seed: u32,
    /// What the hull is made of: metal throws sparks and bright flakes.
    pub material: Material,
    /// Hull bounding radius.
    pub radius: f32,
}

/// One ballistic fragment: where it is `t` seconds after launch from `from`
/// with velocity `v`, sliding on once it reaches the ground at `floor`
/// (losing `grip` of its speed per second there). Returns `(position,
/// velocity, landed)`.
fn ballistic(from: Vec3, v: Vec3, floor: f32, grip: f32, t: f32) -> (Vec3, Vec3, bool) {
    // Time to fall back to the floor: z(t) = z0 + vz t - g t^2 / 2.
    let rise = from.z - floor;
    let land = (v.z + (v.z * v.z + 2. * GRAVITY * rise.max(0.)).sqrt()) / GRAVITY;
    if t <= land {
        let p = from + v * t - Vec3::Z * (0.5 * GRAVITY * t * t);
        return (p, v - Vec3::Z * (GRAVITY * t), false);
    }
    let touch = from + v * land - Vec3::Z * (0.5 * GRAVITY * land * land);
    // Skid on along the ground, slowing exponentially to rest.
    let k = grip.max(0.01);
    let after = t - land;
    let slide = Vec2::new(v.x, v.y) * ((1. - (-k * after).exp()) / k);
    let rest = Vec2::new(v.x, v.y) * (-k * after).exp();
    (Vec3::new(touch.x + slide.x, touch.y + slide.y, floor), rest.extend(0.), true)
}

/// Golden-ratio lane phase in `[0, 1)`.
fn lane(n: u32, phase: f32) -> f32 {
    (n as f32 * 0.618_034 + phase).rem_euclid(1.)
}

/// Launch velocity for lane `n`: along the slide, fanned sideways by
/// `spread` and thrown up by `lift`, all scaled by the impact speed.
fn launch(source: &CrashBreakup, n: u32, phase: f32, forward: f32, spread: f32, lift: f32) -> Vec3 {
    let a = lane(n, phase);
    let b = lane(n * 7 + 3, phase * 1.7);
    let side = source.heading.perp();
    let ground = source.heading * (source.speed * forward * (0.55 + 0.6 * b))
        + side * (source.speed * spread * (a * 2. - 1.));
    ground.extend((25. + 0.45 * source.speed) * lift * (0.45 + 0.75 * (1. - a)))
}

/// Sparks: struck metal sheds a fan of white-hot beads ahead of the slide.
/// Each carries a short tail along its projected motion and cools from
/// white through orange to a dull red before it winks out.
pub fn crash_sparks(source: &CrashBreakup, view: Mat4) -> Vec<ParticleVertex> {
    if source.material != Material::Metal {
        return Vec::new();
    }
    let phase = (source.seed % 1024) as f32 * 0.381_966;
    let right = view.row(0).truncate();
    let up = view.row(1).truncate();
    let count = (12. + source.speed / 6.).min(36.) as u32;
    let mut out = Vec::new();
    for n in 0..count {
        let life = 0.35 + 0.55 * lane(n * 5 + 1, phase);
        let t = source.age - 0.04 * lane(n * 3 + 2, phase);
        if !(0. ..life).contains(&t) {
            continue;
        }
        let v = launch(source, n, phase, 1.05, 0.7, 0.8);
        let (p, now, landed) = ballistic(source.at + Vec3::Z * 1.5, v, source.at.z, 5., t);
        let cool = t / life;
        let hot = Vec3::new(1., 0.95, 0.82).lerp(Vec3::new(1., 0.42, 0.1), cool.min(1.));
        let screen = Vec2::new(right.dot(now), -up.dot(now));
        let trail = screen.normalize_or_zero() * (screen.length() / 160.).min(0.85);
        out.push(ParticleVertex {
            position: p.into(),
            size: [1.6, 1.6],
            color: hot.extend(1.).to_array(),
            uv_rect: [trail.x, trail.y, t * 9. + lane(n, phase) * 6., 1.6 * (1. - cool).powf(0.7)],
            alpha: 1. - cool * cool,
            billboard: 1.,
            contact_plane: if landed { [0., 0., 1., 0.4] } else { [0., 0., 0., 1.] },
            ..Default::default()
        });
    }
    out
}

/// Torn skin and panel flakes: they tumble as they arc away, flashing as
/// a face turns toward the camera, then lie where they land.
pub fn crash_flakes(source: &CrashBreakup) -> Vec<ParticleVertex> {
    let phase = (source.seed % 1024) as f32 * 0.618_034 + 0.29;
    let metal = source.material == Material::Metal;
    let tint = if metal {
        Vec3::new(0.56, 0.58, 0.62)
    } else {
        Vec3::from(source.material.props().albedo)
    };
    let count = (8. + source.radius * 0.6).clamp(10., 22.) as u32;
    let size = (source.radius * 0.11).clamp(0.9, 2.6);
    let mut out = Vec::new();
    for n in 0..count {
        let t = source.age;
        let life = CRASH_BREAKUP_SECONDS * (0.7 + 0.3 * lane(n * 11 + 4, phase));
        if !(0. ..life).contains(&t) {
            continue;
        }
        let v = launch(source, n, phase, 0.75, 0.95, 1.3);
        let (p, _, landed) = ballistic(source.at + Vec3::Z * 2., v, source.at.z, 3.5, t);
        let spin = 9. + 14. * lane(n * 3, phase);
        // Tumbling settles the moment the flake lies flat.
        let turn = if landed { 0.8 } else { spin * t };
        let glint = if metal { (turn * 2.).cos().max(0.).powi(6) } else { 0. };
        let shade = tint * (0.8 + 0.35 * lane(n * 13, phase)) + Vec3::splat(0.6 * glint);
        let fade = 1. - ((t / life - 0.7) / 0.3).clamp(0., 1.);
        let s = size * (0.6 + 0.8 * lane(n * 17 + 5, phase));
        out.push(ParticleVertex {
            position: p.into(),
            // Edge-on flakes thin out as they turn.
            size: [s, s * (0.25 + 0.75 * turn.sin().abs())],
            color: shade.extend(1.).to_array(),
            uv_rect: [lane(n, phase), lane(n * 2, phase), t, 1.],
            rotation: turn * 0.5 + lane(n * 19, phase) * std::f32::consts::TAU,
            alpha: fade,
            billboard: 1.,
            ..Default::default()
        });
    }
    out
}

/// Ground thrown forward of the impact: clods of whatever the wreck hit.
/// Hard paving and water throw none (water spray belongs to the surface).
pub fn crash_clods(source: &CrashBreakup, ground: &EnvSample) -> Vec<ParticleVertex> {
    let props = ground.material.props();
    if ground.material == Material::Water || props.hardness >= 0.8 {
        return Vec::new();
    }
    let phase = (source.seed % 1024) as f32 * 0.271_828 + 0.53;
    let tint = Vec3::from(props.albedo) * (1. - 0.3 * ground.wetness);
    let count = (10. + source.speed / 10.).min(24.) as u32;
    let mut out = Vec::new();
    for n in 0..count {
        let life = 0.9 + 0.6 * lane(n * 7 + 2, phase);
        let t = source.age;
        if !(0. ..life).contains(&t) {
            continue;
        }
        let v = launch(source, n, phase, 0.55, 0.6, 1.1);
        let (p, _, landed) = ballistic(source.at + Vec3::Z * 0.5, v, source.at.z, 9., t);
        let fade = if landed { 1. - ((t / life - 0.6) / 0.4).clamp(0., 1.) } else { 1. };
        let s = 1.1 + 1.8 * lane(n * 5, phase);
        out.push(ParticleVertex {
            position: p.into(),
            size: [s, s],
            color: (tint * (0.75 + 0.4 * lane(n * 3, phase))).extend(1.).to_array(),
            uv_rect: [lane(n, phase), lane(n * 2 + 1, phase), t / life, 1.],
            rotation: lane(n * 23, phase) * std::f32::consts::TAU + 4. * t,
            alpha: fade * (1. - 0.5 * ground.wetness),
            billboard: 1.,
            ..Default::default()
        });
    }
    out
}

impl ParticleRenderFrame {
    /// Enhanced crash breakup fragments for every recent wreck impact.
    pub fn add_crash_breakup(
        &mut self,
        mirror: Option<&mut Self>,
        sources: &[CrashBreakup],
        sample: impl Fn(Vec3) -> EnvSample,
    ) {
        if self.uniforms.source_z_up == 0 || sources.is_empty() {
            return;
        }
        let view = Mat4::from_cols_array_2d(&self.uniforms.view_matrix);
        let (mut sparks, mut flakes, mut clods) = (Vec::new(), Vec::new(), Vec::new());
        for source in sources {
            if !(0. ..CRASH_BREAKUP_SECONDS).contains(&source.age)
                || !source.at.is_finite()
                || !(source.speed > 0.)
                || !source.heading.is_normalized()
            {
                continue;
            }
            sparks.extend(crash_sparks(source, view));
            flakes.extend(crash_flakes(source));
            clods.extend(crash_clods(source, &sample(source.at)));
        }
        let batch = |vertices: Vec<ParticleVertex>, shader_type, field, texture: &str| PreparedParticleBatch {
            heat: None,
            impact: None,
            plume_base: None,
            burst: false, exhaust: None, taint: None,
            emits_heat: false,
            shader_type,
            field,
            verify_artwork: false,
            texture_name: texture.into(),
            vertices,
        };
        let batches = [
            batch(clods, ParticleShaderType::Alpha, FieldShader::Grit { motion: 1., density: 1. }, "EXDirtDebris.tga"),
            batch(flakes, ParticleShaderType::Alpha, FieldShader::Fragment { motion: 1., density: 1. }, "EXGenBit02.tga"),
            batch(sparks, ParticleShaderType::Additive, FieldShader::Spark { motion: 1., density: 1. }, "EXSpark01.tga"),
        ];
        let mut mirror = mirror.filter(|frame| frame.uniforms.source_z_up != 0);
        for b in batches.into_iter().filter(|b| !b.vertices.is_empty()) {
            if let Some(reflection) = mirror.as_deref_mut() {
                reflection.particles_rendered += b.vertices.len();
                reflection.batches.push(b.clone());
            }
            self.particles_rendered += b.vertices.len();
            self.batches.push(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(age: f32, material: Material) -> CrashBreakup {
        CrashBreakup {
            at: Vec3::new(100., 100., 10.),
            heading: Vec2::X,
            speed: 120.,
            age,
            seed: 7,
            material,
            radius: 14.,
        }
    }

    fn soil() -> EnvSample {
        EnvSample { material: Material::Soil, ..Default::default() }
    }

    fn frame() -> ParticleRenderFrame {
        ParticleRenderFrame {
            preloaded_texture_assets: Arc::default(),
            uniforms: ParticleUniforms { source_z_up: 1, ..Default::default() },
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
            gas: None,
            bursts: Vec::new(),
            fields: Vec::new(),
            nodes: Vec::new(),
        }
    }

    #[test]
    fn a_metal_wreck_throws_sparks_flakes_and_clods_ahead_of_the_slide() {
        let mut f = frame();
        f.add_crash_breakup(None, &[source(0.3, Material::Metal)], |_| soil());
        let names: Vec<_> = f.batches.iter().map(|b| b.texture_name.as_str()).collect();
        assert_eq!(names, ["EXDirtDebris.tga", "EXGenBit02.tga", "EXSpark01.tga"]);
        assert!(matches!(f.batches[2].shader_type, ParticleShaderType::Additive));
        for b in &f.batches {
            let ahead = b.vertices.iter().map(|v| v.position[0] - 100.).sum::<f32>() / b.vertices.len() as f32;
            assert!(ahead > 5., "{} thrown along the slide: {ahead}", b.texture_name);
            let wide = b.vertices.iter().map(|v| (v.position[1] - 100.).abs()).fold(0., f32::max);
            assert!(wide > 2., "{} fans out sideways: {wide}", b.texture_name);
            assert!(b.vertices.iter().all(|v| v.position[2] >= 10. - 1e-3), "nothing sinks below the ground");
        }
    }

    #[test]
    fn non_metal_hulls_throw_no_sparks_and_paving_throws_no_clods() {
        let mut f = frame();
        f.add_crash_breakup(None, &[source(0.3, Material::Wood)], |_| EnvSample {
            material: Material::Concrete,
            ..Default::default()
        });
        let names: Vec<_> = f.batches.iter().map(|b| b.texture_name.as_str()).collect();
        assert_eq!(names, ["EXGenBit02.tga"]);
    }

    #[test]
    fn the_breakup_is_a_closed_form_of_age_and_settles() {
        let s = source(0.5, Material::Metal);
        // Two presentations of the same instant agree exactly, whatever
        // display rate led there.
        assert_eq!(crash_flakes(&s), crash_flakes(&s));
        // Sparks are gone well before the flakes, and everything ends.
        assert!(crash_sparks(&source(1.2, Material::Metal), Mat4::IDENTITY).is_empty());
        assert!(!crash_flakes(&source(1.2, Material::Metal)).is_empty());
        let mut f = frame();
        f.add_crash_breakup(None, &[source(CRASH_BREAKUP_SECONDS, Material::Metal)], |_| soil());
        assert!(f.batches.is_empty());
        // Fragments move continuously between logic frames.
        let a = crash_flakes(&source(0.4, Material::Metal));
        let b = crash_flakes(&source(0.4 + 1. / 240., Material::Metal));
        let step = Vec3::from(a[0].position).distance(Vec3::from(b[0].position));
        assert!(step > 0. && step < 2., "{step}");
    }

    #[test]
    fn a_landed_fragment_slides_to_rest_on_the_floor() {
        let (p, v, landed) = ballistic(Vec3::new(0., 0., 5.), Vec3::new(60., 0., 30.), 0., 4., 3.);
        // Airborne for ~0.53 s (31.6 units), then a slide of at most 60 / 4.
        assert!(landed && p.z == 0. && p.x > 40. && p.x < 31.7 + 15.);
        assert!(v.length() < 0.1, "at rest: {v}");
    }
}
