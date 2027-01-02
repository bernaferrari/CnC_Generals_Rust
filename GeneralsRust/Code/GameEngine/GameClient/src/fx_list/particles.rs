//! C++ `ParticleSystemFXNugget::reallyDoFX` (FXList.cpp:570): starts the particle systems of an effect.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::{Distribution, FxRandomVariable, ParticleSystemEffect};
use glam::{Mat3, Vec3};

use crate::effects::particle_manager::{EmissionVolumeType, ParticleSystemManager};

/// Where an effect starts its particle systems.
#[derive(Clone, Copy, Default)]
pub struct ParticleSpawn {
    pub position: Vec3,
    pub basis: Option<Mat3>,
    /// Object the systems may attach to.
    pub object: Option<u32>,
    /// Area the caller asked for; zero keeps the template's own.
    pub radius: f32,
}

/// Start the systems of `effect` in `manager`. The order of the random draws is the original's.
pub fn spawn_particle_effect(
    effect: &ParticleSystemEffect<AsciiString>,
    spawn: ParticleSpawn,
    manager: &mut ParticleSystemManager,
    random: &mut dyn FnMut(f32, f32) -> f32,
    ground_height: &mut dyn FnMut(Vec3) -> Option<f32>,
) {
    let Some(template) = manager.find_template(effect.name.as_str()) else {
        return;
    };
    let offset = Vec3::from(effect.offset);
    let origin = spawn.position + spawn.basis.map_or(offset, |basis| basis * offset);

    for _ in 0..effect.count.max(0) {
        // A system the manager refuses consumes no placement draws.
        let Ok(id) = manager.create_particle_system_with_random(&template, true, random) else {
            continue;
        };
        let radius = sample(effect.radius, random);
        let angle = random(0.0, 2.0 * std::f32::consts::PI);
        let mut position = origin + Vec3::new(radius * angle.cos(), radius * angle.sin(), 0.0);
        let ground = effect
            .create_at_ground_height
            .then(|| ground_height(position))
            .flatten();
        match ground {
            Some(height) => position.z = height,
            None => position.z += sample(effect.height, random),
        }

        let Some(system) = manager.find_particle_system_mut(id) else {
            continue;
        };
        if let Some(basis) = spawn.basis.filter(|_| effect.orient_to_object) {
            system.set_local_transform(basis);
        }
        if effect.rotate_x != 0.0 {
            system.rotate_local_transform_x(effect.rotate_x);
        }
        if effect.rotate_y != 0.0 {
            system.rotate_local_transform_y(effect.rotate_y);
        }
        if effect.rotate_z != 0.0 {
            system.rotate_local_transform_z(effect.rotate_z);
        }
        match spawn.object.filter(|_| effect.attach_to_object) {
            Some(object) => system.attach_to_object(object),
            None => system.set_position(position),
        }

        // -1, the authored default, keeps the delay of the template.
        let delay_msec = sample(effect.initial_delay, random);
        if delay_msec >= 0.0 {
            system.set_initial_delay((delay_msec * 30.0 / 1000.0).ceil() as u32);
        }
        if spawn.radius > 0.0 && effect.use_callers_radius {
            match system.get_emission_volume_type() {
                EmissionVolumeType::Sphere => {
                    system.set_emission_volume_sphere_radius(spawn.radius)
                }
                EmissionVolumeType::Cylinder => {
                    system.set_emission_volume_cylinder_radius(spawn.radius)
                }
                _ => {}
            }
        }
        system.start();
    }
}

/// An empty range draws nothing. The original's release build knows only these distributions.
fn sample(range: FxRandomVariable, random: &mut dyn FnMut(f32, f32) -> f32) -> f32 {
    match range.distribution {
        Distribution::Constant | Distribution::Uniform if range.maximum > range.minimum => {
            random(range.minimum, range.maximum)
        }
        Distribution::Constant | Distribution::Uniform => range.maximum,
        _ => 0.0,
    }
}
