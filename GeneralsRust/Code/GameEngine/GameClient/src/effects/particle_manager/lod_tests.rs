//! The real Common LOD owner's counter drives the actual admission loop.
use super::*;
use game_engine::common::ini::{
    DynamicGameLODLevel, GameLODManager, ParticlePriorityType as IniPriority,
};

fn lod(minimum: IniPriority, skip_minimum: IniPriority, mask: u32) -> GameLODManager {
    let mut lod = GameLODManager::new();
    let info = &mut lod.dynamic_game_lod_info[DynamicGameLODLevel::Low.to_index().unwrap()];
    info.min_dynamic_particle_priority = minimum;
    info.min_dynamic_particle_skip_priority = skip_minimum;
    info.dynamic_particle_skip_mask = mask;
    assert!(lod.set_dynamic_lod_level(DynamicGameLODLevel::Low));
    lod
}

fn owner(slave: bool) -> (ParticleSystemManager, ParticleSystemId) {
    let mut manager = ParticleSystemManager::new();
    for (name, priority) in [
        ("OwnedLodMaster", ParticlePriorityType::Constant),
        ("OwnedLodSlave", ParticlePriorityType::AlwaysRender),
    ] {
        let mut definition = ParticleSystemTemplate::new(name.into());
        let info = definition.info_mut();
        info.priority = priority;
        info.burst_count = GameClientRandomVariable::new(3.0, 3.0);
        info.burst_delay = GameClientRandomVariable::new(0.0, 0.0);
        info.lifetime = GameClientRandomVariable::new(100.0, 100.0);
        for key in &mut info.alpha_keys[..2] {
            key.min_value = 1.0;
            key.max_value = 1.0;
        }
        info.alpha_keys[1].frame = 100;
        if slave && name == "OwnedLodMaster" {
            info.slave_system_name = "OwnedLodSlave".into();
        }
        manager.register_template(Arc::new(definition));
    }
    let definition = manager.find_template("OwnedLodMaster").unwrap();
    let id = manager
        .create_particle_system_with_random(&definition, slave, &mut |lo, _| lo)
        .unwrap();
    (manager, id)
}

#[test]
fn owned_particle_lod_reject_and_always_render_do_not_advance_skip_counter() {
    crate::test_support::ensure_ambient_host();
    let mut owner = lod(IniPriority::Critical, IniPriority::AlwaysRender, 3);
    assert!(owner.should_skip(ParticlePriorityType::Constant));
    assert!(!owner.should_skip(ParticlePriorityType::AlwaysRender));
    // Neither branch consumes (++generation & mask): these are draws1,2,3.
    assert!(owner.is_particle_skipped());
    assert!(owner.is_particle_skipped());
    assert!(!owner.is_particle_skipped());
}

#[test]
fn owned_particle_admission_zero_cap_evicts_before_rejecting_new_particle() {
    crate::test_support::ensure_ambient_host();
    let (mut manager, id) = owner(false);
    let info = crate::effects::particle_system::ParticleInfo::default();
    manager
        .admit_particle(
            id,
            crate::effects::particle_system::Particle::new(&info, 0, 0),
        )
        .unwrap();
    assert!(!manager.enforce_particle_limit(ParticlePriorityType::Critical, 0));
    assert_eq!(
        manager.particle_count(),
        0,
        "C++ evicts the existing lower-priority particle before its zero-cap rejection"
    );
    assert_eq!(
        manager.find_particle_system(id).unwrap().particle_count(),
        0
    );
}
