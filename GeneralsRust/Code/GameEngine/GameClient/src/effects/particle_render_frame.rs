//! CPU preparation at the original post-scene particle boundary.
//! Prepared batches own vertices and immutable submission facts, never systems.

use super::*;

#[path = "particle_airflow.rs"]
mod airflow;
#[path = "particle_impact.rs"]
mod impact;
#[path = "particle_ground_memory.rs"]
mod ground_memory;
pub use ground_memory::{CollapseDust, COLLAPSE_DUST_SECONDS, collapse_jets};
#[path = "particle_crash_breakup.rs"]
mod crash_breakup;
pub use crash_breakup::{CrashBreakup, CRASH_BREAKUP_SECONDS};
#[path = "particle_gunfire.rs"]
mod gunfire;
pub use gunfire::{GunRound, Motor};
#[path = "particle_wake.rs"]
mod wake;
pub use wake::Wake;
#[path = "particle_field.rs"]
mod field;
pub use field::GasBanks;
#[path = "particle_ashfall.rs"]
mod ashfall;
#[path = "particle_worksite.rs"]
mod worksite;
pub use worksite::{FINISH_SECONDS, Worksite};
#[path = "particle_sky_beam.rs"]
mod sky_beam;
pub use sky_beam::{SCAR_SECONDS, SkyBeam};
#[path = "particle_zone.rs"]
mod zone;
pub use zone::{Zone, ZONE_FADE, ZoneKind};
#[path = "particle_spout.rs"]
mod spout;
pub use spout::{Liquid, Spout};
#[path = "particle_nuclear.rs"]
mod nuclear;
pub use nuclear::{CLOUD_TICKS, GroundBlast, NuclearBurst};
#[path = "particle_slide_spray.rs"]
mod slide_spray;
pub use slide_spray::{SlideSpray, SprayKind, slide_spray_puffs};
use impact::Impact;
#[path = "particle_burst.rs"]
mod burst;
pub use burst::{Burst, BurstKind, Charge, ChargeKind, SmokingHull};

// Authored systems have one source. Transport batches span independent
// floors and bridge decks. These elevations stay on the CPU.
#[derive(Debug, Clone, PartialEq)]
enum PlumeBase {
    Emitter(f32),
    Surface(Vec<f32>),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreparedParticleBatch {
    heat: Option<HeatSource>,
    impact: Option<Impact>,
    plume_base: Option<PlumeBase>,
    /// Part of an explosion, gun blast or hit the shared air can draw itself.
    burst: bool,
    /// Where a missile's exhaust is, so a drawn trail can take its place.
    exhaust: Option<Vec3>,
    /// Tainted ground this emitter marks.
    taint: Option<field::Field>,
    emits_heat: bool,
    pub(super) shader_type: ParticleShaderType,
    pub(super) field: FieldShader,
    pub(super) verify_artwork: bool,
    pub(super) texture_name: String,
    pub(super) vertices: Vec<ParticleVertex>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticleRenderFrame {
    preloaded_texture_assets: Arc<[String]>,
    pub(super) uniforms: ParticleUniforms,
    pub(super) batches: Vec<PreparedParticleBatch>,
    pub(super) particles_rendered: usize,
    /// C++ W3DParticleSys.cpp:328 — capped source point-group count (not layer instances).
    pub(super) source_particle_count: usize,
    pub(super) preparation_time: std::time::Duration,
    pub(super) scatter: SurfacePulses,
    heat_smudges: Vec<crate::effects::heat_haze::HeatHazeSmudge>,
    /// Soft effects draw as one lit medium instead of separate sprites.
    pub(super) gas: Option<super::gas_volume::GasFrame>,
    /// Charged tips of particle uplinks.
    nodes: Vec<sky_beam::Node>,
    bursts: Vec<Burst>,
    fields: Vec<field::Field>,
}

impl ParticleRenderFrame {
    /// Draw this frame's smoke, dust and fire as one shared volume.
    pub fn use_gas(&mut self, light: super::gas_volume::GasLight) {
        self.gas = Some(super::gas_volume::GasFrame::new(light));
        self.drop_burst_sprites();
    }

    /// The shared air draws these events itself.
    pub fn drop_burst_sprites(&mut self) {
        for field in self.batches.iter().filter_map(|b| b.taint) { field.join(&mut self.fields); }
        self.batches.retain(|b| b.taint.is_none());
        // Leftover mushroom art outlives the cloud that stands in for it.
        self.batches.retain(|batch| !batch.burst && !matches!(batch.impact, Some(Impact::AuthoredNuclear(_))));
    }

    pub fn has_bursts(&self) -> bool {
        self.gas.is_some() && !(self.bursts.is_empty() && self.fields.is_empty() && self.nodes.is_empty())
    }

    /// Size this frame's bursts by the weapons that caused them.
    pub fn weigh_bursts(&mut self, charges: &[Charge]) {
        burst::weigh(&mut self.bursts, charges);
        // The flame front has eaten the fuel.
        let bursts = &self.bursts;
        self.fields.retain(|f| f.taint != field::Taint::Fuel || !bursts.iter().any(|b| {
            b.kind == BurstKind::Great && b.at.distance_squared(f.at) < f.radius.max(b.size).powi(2)
        }));
    }

    /// Poison hangs in the air on its own once its source has given it off.
    pub fn hang_banks(&mut self, banks: &mut GasBanks, time: f32, wind: glam::Vec2) {
        if self.gas.is_some() { banks.follow(&mut self.fields, time, wind); }
    }

    /// Smoke from damaged machines joins the shared medium.
    pub fn add_hull_smoke(&mut self, hulls: &[SmokingHull], tick: u32, lag: f32, wind: glam::Vec2) {
        if let Some(gas) = self.gas.as_mut() { burst::hulls(gas, hulls, tick, lag, wind); }
    }

    /// Torches and dust of everything that is being built.
    pub fn add_worksites(&mut self, sites: &[Worksite], time: f32, wind: glam::Vec2, ground: impl Fn(Vec3) -> PickupSurface) {
        if sites.is_empty() || self.uniforms.source_z_up == 0 { return; }
        if let Some(gas) = self.gas.as_mut() { worksite::dust(gas, sites, time, wind, |at| nuclear::Ground::of(ground(at)).tint); }
        let (glows, sparks) = worksite::torches(sites, time, Mat4::from_cols_array_2d(&self.uniforms.view_matrix));
        self.push_glow(glows);
        self.push_sparks(sparks);
    }

    /// Beams from orbit, the ground they boil and the line they leave.
    pub fn add_sky_beams(&mut self, beams: &[SkyBeam], time: f32, wind: glam::Vec2, ground: impl Fn(Vec3) -> PickupSurface) {
        let nodes = std::mem::take(&mut self.nodes);
        if beams.is_empty() && nodes.is_empty() || self.uniforms.source_z_up == 0 { return; }
        if let Some(gas) = self.gas.as_mut() { sky_beam::boil(gas, beams, time, wind, |at| nuclear::Ground::of(ground(at)).tint); }
        let [streaks, glows, sparks] = sky_beam::shine(beams, &nodes, time, Mat4::from_cols_array_2d(&self.uniforms.view_matrix));
        self.push_glow(glows);
        self.push_sparks(sparks);
        self.push_streaks(streaks);
    }

    fn push_streaks(&mut self, streaks: Vec<ParticleVertex>) {
        if streaks.is_empty() { return; }
        self.particles_rendered += streaks.len();
        self.batches.push(PreparedParticleBatch {
            heat: None, impact: None, plume_base: None, burst: false, exhaust: None, taint: None, emits_heat: false,
            shader_type: ParticleShaderType::Additive, field: FieldShader::Trail, verify_artwork: false,
            texture_name: "EXContrail.tga".into(), vertices: streaks,
        });
    }

    /// Pulses, burning ground and fire whirls.
    pub fn add_zones(&mut self, zones: &[Zone], time: f32, wind: glam::Vec2, floor: impl Fn(Vec3) -> f32) {
        if zones.is_empty() || self.uniforms.source_z_up == 0 { return; }
        if let Some(gas) = self.gas.as_mut() { zone::burn(gas, zones, time, wind, &floor); }
        let flames = zone::flames(zones, time, wind, &floor);
        if !flames.is_empty() {
            self.particles_rendered += flames.len();
            self.batches.push(PreparedParticleBatch {
                heat: None, impact: None, plume_base: None, burst: false, exhaust: None, taint: None, emits_heat: false,
                shader_type: ParticleShaderType::Additive, field: FieldShader::Flame { motion: 1., density: 1. },
                verify_artwork: false, texture_name: "EXFire01.tga".into(), vertices: flames,
            });
        }
        let [streaks, glows, sparks] = zone::shine(zones, time, &floor);
        self.push_glow(glows);
        self.push_sparks(sparks);
        self.push_streaks(streaks);
    }

    /// Flame throwers, poison sprayers and hoses.
    pub fn add_spouts(&mut self, spouts: &[Spout], time: f32) {
        if let Some(gas) = self.gas.as_mut() { spout::spray(gas, spouts, time); }
    }

    /// Trails of everything that flies on a rocket motor. They replace the
    /// authored exhaust of the same missiles.
    pub fn add_wakes(&mut self, wakes: &[Wake], now: f32, wind: glam::Vec2) {
        let Some(gas) = self.gas.as_mut() else { return };
        wake::add(gas, wakes, now, wind);
        self.batches.retain(|batch| batch.exhaust.is_none_or(|at| !wakes.iter().any(|w| w.passes(at))));
    }

    pub(crate) fn with_bursts(mut self, bursts: &[Burst]) -> Self {
        self.bursts.extend_from_slice(bursts);
        self
    }

    /// Move large smoke, dust and fire sprites into the shared medium. Call
    /// once wind, heat and terrain have finished moving them.
    pub fn settle_gas(&mut self) {
        use super::gas_volume::{GasBody, GasKind, join_cells};
        let Some(gas) = self.gas.as_mut().filter(|_| self.uniforms.source_z_up != 0) else { return };
        for batch in &mut self.batches {
            let Some(kind) = GasKind::of(
                batch.shader_type,
                batch.field,
                &batch.texture_name,
                batch.vertices.first().is_some_and(|v| v.billboard < 0.5),
            ) else { continue };
            let additive = batch.shader_type == ParticleShaderType::Additive;
            let impact = &batch.impact;
            let first = gas.bodies.len();
            batch.vertices.retain(|vertex| {
                let mut placed = *vertex;
                if let Some(impact) = impact { impact.compose_vertex(&mut placed); }
                let Some(body) = GasBody::from_particle(&placed, kind, additive) else {
                    return kind != GasKind::Fallout;
                };
                gas.bodies.push(body);
                false
            });
            // A contaminated field stacks dozens of layers on one spot.
            if kind == GasKind::Haze {
                let haze = join_cells(&gas.bodies[first..], 34., |_| true);
                gas.bodies.truncate(first);
                gas.bodies.extend(haze);
            }
        }
        // Everything is in the air now, so every blast can act on all of it.
        gas.settle();
        let thick: Vec<_> = gas.bodies.iter().filter(|b| b.axis[3] == 0. && b.density * b.radius.min(b.height) > 0.25).copied().collect();
        if !thick.is_empty() {
            let sprites = self.batches.iter().filter(|b| b.impact.is_none()).map(|b| b.vertices.len()).sum();
            let sight = super::gas_volume::GasSight::new(&thick, &self.uniforms, sprites);
            for batch in &mut self.batches {
                // Sprites placed by their own shader have no position here yet.
                if batch.impact.is_some() { continue; }
                let additive = batch.shader_type == ParticleShaderType::Additive;
                sight.hide_behind(&mut batch.vertices, additive);
            }
        }
        self.batches.retain(|batch| !batch.vertices.is_empty());
    }

    pub fn set_uniforms(&mut self, uniforms: ParticleUniforms) {
        self.uniforms = uniforms;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum HeatSource {
    Jet,
    Wreck,
}

impl HeatSource {
    fn from_system(system: &ParticleSystem) -> Option<Self> {
        let info = system.info();
        let template = system.template();
        if info.particle_type != ParticleType::Particle || info.is_ground_aligned
            || template.field_shader != FieldShader::Auto
            || info.shader_type != ParticleShaderType::Additive
        {
            return None;
        }
        let named = |a: &str, b: &str| template.name().eq_ignore_ascii_case(a)
            || template.name().eq_ignore_ascii_case(b);
        if info.particle_type_name.eq_ignore_ascii_case("EXLnzFlar2.tga")
            && named("JetExhaust", "CINE_U06_JetExhaust")
        {
            Some(Self::Jet)
        } else if info.particle_type_name.eq_ignore_ascii_case("EXexplo03.tga")
            && named("SmolderingFire", "SmolderingFireTower")
        {
            Some(Self::Wreck)
        } else {
            None
        }
    }
}

#[path = "particle_render_frame/shader_selection.rs"]
mod shader_selection;
#[path = "particle_render_frame/scene_accents.rs"]
mod scene_accents;
#[path = "particle_render_frame/prepare.rs"]
mod prepare;
#[path = "particle_render_frame/post_process.rs"]
mod post_process;

#[cfg(test)]
fn impact_sprite(
    name: &str,
    texture: &str,
    blend: ParticleShaderType,
    ground: bool,
) -> ParticleSystem {
    impact_sprite_with_artwork(name, texture, blend, ground, FieldShader::Classic)
}

#[cfg(test)]
fn impact_sprite_with_artwork(
    name: &str,
    texture: &str,
    blend: ParticleShaderType,
    ground: bool,
    artwork: FieldShader,
) -> ParticleSystem {
    impact_sprite_with_size(name, texture, blend, ground, artwork, 10.)
}

#[cfg(test)]
fn impact_sprite_with_size(
    name: &str,
    texture: &str,
    blend: ParticleShaderType,
    ground: bool,
    artwork: FieldShader,
    size: f32,
) -> ParticleSystem {
    let mut template = ParticleSystemTemplate::new(name.into());
    template.artwork_shader = artwork;
    let info = template.info_mut();
    // Generic artwork fixtures use lifetime phase. Weapon explosions have a shorter heat clock.
    info.priority = ParticlePriorityType::Critical;
    info.particle_type_name = texture.into();
    info.particle_type = ParticleType::Particle;
    info.shader_type = blend;
    info.is_ground_aligned = ground;
    info.start_size.min = size;
    info.start_size.max = size;
    let mut system =
        ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
    let mut particle = Particle::new(&crate::system::particle_sys::ParticleInfo::default(), 7, 60);
    particle.lifetime = 100;
    particle.lifetime_left = 75;
    particle.size = size;
    particle.position = Vec3::new(3., 5., 7.);
    system.push_particle(particle);
    system
}

#[cfg(test)]
#[path = "particle_render_frame/impact_tests.rs"]
mod impact_tests;
#[cfg(test)]
#[path = "particle_render_frame/grit_and_water_tests.rs"]
mod grit_and_water_tests;
#[cfg(test)]
#[path = "particle_render_frame/airflow_and_contact_tests.rs"]
mod airflow_and_contact_tests;
#[cfg(test)]
#[path = "particle_render_frame/contrail_and_field_tests.rs"]
mod contrail_and_field_tests;
#[cfg(test)]
#[path = "particle_render_frame/volume_tests.rs"]
mod volume_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "particle_render_frame/native_gpu_tests.rs"]
mod native_gpu_tests;
