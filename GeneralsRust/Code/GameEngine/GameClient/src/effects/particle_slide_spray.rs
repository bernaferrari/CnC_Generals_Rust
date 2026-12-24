//! Enhanced slide spray: material thrown up by wheels and tracks that are
//! sliding sideways or skidding under hard braking.
//!
//! Dry sand and soil lift a tan dust skirt, mud and soaked ground throw dark
//! clumps that arc back down, snow kicks a white powder and standing water
//! or wet paving sheets off as spray. Every puff is evaluated from the
//! presentation clock, so there is no emitter, random draw or saved state,
//! and the same instant looks the same at any frame rate. Each puff is
//! anchored where the contact patch was when it left the ground, so a
//! sliding hull leaves its spray behind it instead of dragging it along.
//!
//! Only the Enhanced particle path calls into this module. It changes
//! disposable render vertices, never emitters, the simulation or saves.
use super::*;
use generals_sim::environment::EnvSample;
use generals_sim::material::Material;
use glam::Vec2;

/// One wheel or track patch scrubbing across the ground (Z-up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlideSpray {
    /// Contact patch centre on the ground.
    pub contact: Vec3,
    /// Hull ground velocity on the XY plane, world units per second.
    pub velocity: Vec2,
    /// The patch's motion across the ground it is scrubbing (sideways slip
    /// or a locked skid), world units per second. Material leaves the
    /// patch along it.
    pub slip: Vec2,
    /// Patch half-width across the slip.
    pub width: f32,
    /// How hard the patch slides, 0..1, already scaled past the onset.
    pub load: f32,
    /// The contact sits in standing water.
    pub in_water: bool,
    /// Stable per-contact phase so neighbouring patches do not pulse in step.
    pub seed: u32,
}

/// What a sliding contact throws, by the ground under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SprayKind {
    /// Fine dry dust that billows and hangs.
    Dust,
    /// Heavy wet clumps that arc back down.
    Clumps,
    /// Light snow powder.
    Powder,
    /// Sheeting water.
    Water,
}

/// Ballistic and look parameters of one spray kind.
struct Throw {
    life: f32,
    lanes: u32,
    /// Share of the slip speed the material leaves the patch with.
    carry: f32,
    up: f32,
    /// Downward acceleration (negative rises).
    gravity: f32,
    size: (f32, f32),
    alpha: f32,
}

impl SprayKind {
    /// Paving and rock throw nothing while dry; wet, they shed spray.
    pub fn of(ground: &EnvSample, in_water: bool) -> Option<Self> {
        let wet = ground.wetness.clamp(0., 1.);
        if in_water || ground.material == Material::Water {
            return Some(Self::Water);
        }
        match ground.material {
            Material::Mud => Some(Self::Clumps),
            Material::Snow => Some(Self::Powder),
            Material::Sand | Material::Soil | Material::Turf if wet > 0.55 => Some(Self::Clumps),
            Material::Sand | Material::Soil | Material::Turf => Some(Self::Dust),
            _ if wet > 0.3 => Some(Self::Water),
            _ => None,
        }
    }

    fn throw(self) -> Throw {
        match self {
            Self::Dust => Throw {
                life: 1.4, lanes: 10, carry: 0.25, up: 3., gravity: -0.6,
                size: (2.5, 9.), alpha: 0.5,
            },
            Self::Clumps => Throw {
                life: 0.6, lanes: 12, carry: 0.45, up: 14., gravity: 50.,
                size: (0.9, 1.3), alpha: 0.95,
            },
            Self::Powder => Throw {
                life: 1.0, lanes: 10, carry: 0.35, up: 7., gravity: 6.,
                size: (2., 7.), alpha: 0.6,
            },
            Self::Water => Throw {
                life: 0.55, lanes: 12, carry: 0.5, up: 10., gravity: 35.,
                size: (1., 3.5), alpha: 0.5,
            },
        }
    }

    fn tint(self, ground: &EnvSample) -> Vec3 {
        let albedo = Vec3::from(ground.material.props().albedo);
        match self {
            Self::Dust => albedo.lerp(Vec3::splat(0.8), 0.3),
            Self::Clumps => Vec3::from(Material::Mud.props().albedo).lerp(albedo, 0.35) * 0.8,
            Self::Powder => Vec3::new(0.95, 0.96, 0.99),
            Self::Water => Vec3::new(0.82, 0.88, 0.93),
        }
    }
}

/// Puffs from one patch at presentation time `time` (seconds).
pub fn slide_spray_puffs(source: &SlideSpray, ground: &EnvSample, time: f32, rain: f32) -> Vec<ParticleVertex> {
    let load = source.load.clamp(0., 1.);
    let speed = source.slip.length();
    if !(load > 0.)
        || !(speed > 0.)
        || !source.contact.is_finite()
        || !source.velocity.is_finite()
        || !time.is_finite()
    {
        return Vec::new();
    }
    let Some(kind) = SprayKind::of(ground, source.in_water) else {
        return Vec::new();
    };
    let throw = kind.throw();
    let along = source.slip / speed;
    let across = along.perp();
    let width = source.width.max(0.5);
    // Rain binds dust and powder, and washes the air.
    let damp = match kind {
        SprayKind::Dust | SprayKind::Powder => 1. - 0.6 * rain,
        _ => 1.,
    };
    let yield_scale = match kind {
        SprayKind::Dust => ground.dust_release().clamp(0.3, 1.5) * if ground.material == Material::Turf { 0.5 } else { 1. },
        _ => 1.,
    };
    let tint = kind.tint(ground);
    let phase = (source.seed % 1024) as f32 * 0.381966;
    let mut vertices = Vec::with_capacity(throw.lanes as usize);
    for lane in 0..throw.lanes {
        let seed = (lane as f32 * 0.618034 + phase).rem_euclid(1.);
        // Each lane relaunches once per lifetime, staggered across lanes.
        let u = (time / throw.life + lane as f32 / throw.lanes as f32 + phase).rem_euclid(1.);
        let age = u * throw.life;
        let launch = source.contact.truncate() - source.velocity * age
            + across * (width * (seed * 2. - 1.));
        let fan = across * ((seed - 0.5) * 0.6);
        let out = (along + fan) * (speed * throw.carry * (0.6 + 0.8 * seed));
        let at = launch + out * age + ground.effective_wind() * (age * 0.3);
        let up = throw.up * (0.6 + 0.8 * seed);
        let z = (up * age - 0.5 * throw.gravity * age * age).max(0.);
        let grow = throw.size.0 + (throw.size.1 - throw.size.0) * u.sqrt();
        let size = grow * (0.75 + 0.5 * seed) * (0.6 + 0.4 * load);
        // Quick onset, long fade.
        let presence = (1. - (-14. * u).exp()) * (1. - u).powi(2);
        let alpha = throw.alpha * load * presence * damp * yield_scale;
        if alpha <= 1.0e-3 {
            continue;
        }
        vertices.push(ParticleVertex {
            position: [at.x, at.y, source.contact.z + z + size * 0.3],
            size: [size, size * (0.7 + 0.2 * seed)],
            color: (tint * (0.88 + 0.2 * seed)).extend(1.).to_array(),
            uv_rect: [seed, lane as f32 / throw.lanes as f32, u, 1.],
            rotation: seed * std::f32::consts::TAU + age * (1. + seed),
            alpha,
            billboard: 1.,
            ..Default::default()
        });
    }
    vertices
}

impl ParticleRenderFrame {
    /// Material spray from sliding and skidding wheels and tracks. `sample`
    /// takes a Z-up point; `uniforms.time` is the presentation clock.
    pub fn add_slide_spray(
        &mut self,
        mirror: Option<&mut Self>,
        sources: &[SlideSpray],
        sample: impl Fn(Vec3) -> EnvSample,
        rain: f32,
    ) {
        if self.uniforms.source_z_up == 0 || sources.is_empty() {
            return;
        }
        let rain = if rain.is_finite() { rain.clamp(0., 1.) } else { 0. };
        let time = self.uniforms.time;
        let mut vertices = Vec::new();
        for source in sources {
            vertices.extend(slide_spray_puffs(source, &sample(source.contact), time, rain));
        }
        if vertices.is_empty() {
            return;
        }
        let spray = PreparedParticleBatch {
            heat: None,
            impact: None,
            plume_base: None,
            burst: false, exhaust: None, taint: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: "EXSmokePuff.tga".into(),
            vertices,
        };
        if let Some(reflection) = mirror.filter(|frame| frame.uniforms.source_z_up != 0) {
            reflection.particles_rendered += spray.vertices.len();
            reflection.batches.push(spray.clone());
        }
        self.particles_rendered += spray.vertices.len();
        self.batches.push(spray);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(time: f32) -> ParticleRenderFrame {
        ParticleRenderFrame {
            preloaded_texture_assets: Arc::default(),
            uniforms: ParticleUniforms { source_z_up: 1, time, ..Default::default() },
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

    fn ground(material: Material, wetness: f32) -> EnvSample {
        EnvSample { material, wetness, ..Default::default() }
    }

    fn slide(load: f32) -> SlideSpray {
        SlideSpray {
            contact: Vec3::new(50., 50., 4.),
            velocity: Vec2::new(20., 0.),
            slip: Vec2::new(0., 12.),
            width: 3.,
            load,
            in_water: false,
            seed: 7,
        }
    }

    fn spray(material: Material, wetness: f32, load: f32, time: f32) -> Vec<ParticleVertex> {
        let mut f = frame(time);
        f.add_slide_spray(None, &[slide(load)], |_| ground(material, wetness), 0.);
        f.batches.into_iter().flat_map(|b| b.vertices).collect()
    }

    fn mean_color(v: &[ParticleVertex]) -> Vec3 {
        v.iter().map(|v| Vec3::from_slice(&v.color[..3])).sum::<Vec3>() / v.len() as f32
    }

    #[test]
    fn the_ground_decides_what_a_slide_throws() {
        assert_eq!(SprayKind::of(&ground(Material::Sand, 0.), false), Some(SprayKind::Dust));
        assert_eq!(SprayKind::of(&ground(Material::Sand, 0.9), false), Some(SprayKind::Clumps));
        assert_eq!(SprayKind::of(&ground(Material::Mud, 0.), false), Some(SprayKind::Clumps));
        assert_eq!(SprayKind::of(&ground(Material::Snow, 0.), false), Some(SprayKind::Powder));
        assert_eq!(SprayKind::of(&ground(Material::Concrete, 0.), false), None);
        assert_eq!(SprayKind::of(&ground(Material::Concrete, 0.8), false), Some(SprayKind::Water));
        assert_eq!(SprayKind::of(&ground(Material::Sand, 0.), true), Some(SprayKind::Water));
        assert!(spray(Material::Concrete, 0., 1., 3.).is_empty());
        let sand = spray(Material::Sand, 0., 1., 3.);
        let mud = spray(Material::Mud, 0., 1., 3.);
        let snow = spray(Material::Snow, 0., 1., 3.);
        assert!(!sand.is_empty() && !mud.is_empty() && !snow.is_empty());
        let (sand_c, mud_c, snow_c) = (mean_color(&sand), mean_color(&mud), mean_color(&snow));
        assert!(mud_c.length() < sand_c.length() && sand_c.length() < snow_c.length());
        let size = |v: &[ParticleVertex]| v.iter().map(|v| v.size[0]).fold(0f32, f32::max);
        assert!(size(&mud) < size(&sand), "clumps are small, dust billows");
    }

    #[test]
    fn spray_scales_with_slip_and_never_appears_without_it() {
        let total = |load| spray(Material::Sand, 0., load, 3.).iter().map(|v| v.alpha * v.size[0]).sum::<f32>();
        assert_eq!(total(0.), 0.);
        assert!(0. < total(0.3) && total(0.3) < total(1.));
        let mut still = slide(1.);
        still.slip = Vec2::ZERO;
        let mut f = frame(3.);
        f.add_slide_spray(None, &[still], |_| ground(Material::Sand, 0.), 0.);
        assert!(f.batches.is_empty());
        let mut classic = frame(3.);
        classic.uniforms.source_z_up = 0;
        classic.add_slide_spray(None, &[slide(1.)], |_| ground(Material::Sand, 0.), 0.);
        assert!(classic.batches.is_empty());
    }

    #[test]
    fn spray_depends_only_on_the_presentation_clock() {
        // Same instant, any number or order of rendered frames before it.
        let direct = spray(Material::Mud, 0., 1., 2.5);
        let mut f = frame(0.);
        for step in [0.1, 0.9, 1.7] {
            f.uniforms.time = step;
            f.add_slide_spray(None, &[slide(1.)], |_| ground(Material::Mud, 0.), 0.);
        }
        f.batches.clear();
        f.uniforms.time = 2.5;
        f.add_slide_spray(None, &[slide(1.)], |_| ground(Material::Mud, 0.), 0.);
        assert_eq!(f.batches[0].vertices, direct);
        // Clumps arc back to the ground and are left behind the moving hull.
        for v in &direct {
            assert!(v.position[2] >= 4.);
            assert!(v.position[0] <= 50. + 3., "{:?}", v.position);
        }
    }
}
