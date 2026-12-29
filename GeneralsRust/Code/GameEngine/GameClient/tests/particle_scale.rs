//! GameData's ParticleScale is a generation-time input in C++:
//! velocity/emission spread use `0.5 + scale/2`, while size and size-rate use
//! the scale directly (ParticleSys.cpp:1518-1520, 1644-1646, 1782-1783).

use std::sync::Arc;

use game_client_rust::effects::particle_manager::{
    EmissionVelocity, EmissionVelocityType, EmissionVolume, EmissionVolumeType,
    GameClientRandomVariable, ParticlePriorityType, ParticleSystemManager, ParticleSystemTemplate,
    RandomKeyframe,
};
use game_engine::common::common_services::CommonServicesScope;
use game_engine::common::ini::ini_game_data::ensure_global_data;
use glam::Vec3;

#[test]
fn global_particle_scale_is_read_when_particles_are_generated() {
    let _services = CommonServicesScope::new();

    let mut template = ParticleSystemTemplate::new("ScaledParticle".to_string());
    {
        let info = template.info_mut();
        info.priority = ParticlePriorityType::AlwaysRender;
        info.alpha_keys[0] = RandomKeyframe {
            min_value: 1.0,
            max_value: 1.0,
            distribution_type: 0,
            frame: 0,
        };
        info.start_size = GameClientRandomVariable::new(4.0, 4.0);
        info.size_rate = GameClientRandomVariable::new(2.0, 2.0);
        info.emission_velocity_type = EmissionVelocityType::Ortho;
        info.emission_velocity = EmissionVelocity::Ortho {
            x: GameClientRandomVariable::new(10.0, 10.0),
            y: GameClientRandomVariable::new(0.0, 0.0),
            z: GameClientRandomVariable::new(0.0, 0.0),
        };
        info.emission_volume_type = EmissionVolumeType::Line;
        info.emission_volume = EmissionVolume::Line {
            start: Vec3::new(2.0, 0.0, 0.0),
            end: Vec3::new(2.0, 0.0, 0.0),
        };
    }

    let mut manager = ParticleSystemManager::new();
    let system_id = manager
        .create_particle_system(&Arc::new(template), false)
        .expect("particle system");

    // C++ reads TheGlobalData inside generateParticleInfo, so changing the
    // admitted value after system construction still affects this emission.
    {
        let global = ensure_global_data();
        let mut data = global.write();
        data.media.use_fx = true;
        data.particles.particle_scale = 2.0;
    }

    manager.update(0, 1);
    let system = manager
        .find_particle_system(system_id)
        .expect("system survives first emission");
    assert_eq!(system.particle_count(), 1);
    let particle = &system.particles()[0];

    // scale=2: velocity/spread multiplier is 1.5; size multiplier is 2.
    // The same update integrates once: position 3 + velocity 15, size 8 + rate 4.
    assert!((particle.velocity.x - 15.0).abs() < 1e-5);
    assert!((particle.position.x - 18.0).abs() < 1e-5);
    assert!((particle.size - 12.0).abs() < 1e-5);
    assert!((particle.size_rate - 4.0).abs() < 1e-5);
}
