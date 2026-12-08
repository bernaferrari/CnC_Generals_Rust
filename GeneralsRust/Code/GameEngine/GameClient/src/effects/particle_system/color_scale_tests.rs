//! Source-derived native fields, not an original-engine captured save.
use super::*;

fn definition(name: &str, authored_scale: f32) -> Arc<ParticleSystemTemplate> {
    let mut template = ParticleSystemTemplate::new(name.into());
    let info = template.info_mut();
    info.particle_type_name.clear();
    info.priority = ParticlePriorityType::AlwaysRender;
    for key in &mut info.alpha_keys {
        key.min_value = 1.0;
        key.max_value = 1.0;
    }
    info.lifetime = GameClientRandomVariable::new(30.0, 30.0);
    info.burst_count = GameClientRandomVariable::new(1.0, 1.0);
    info.burst_delay = GameClientRandomVariable::new(30.0, 30.0);
    info.color_scale = GameClientRandomVariable {
        min: authored_scale,
        max: authored_scale,
        distribution_type: 5,
    };
    Arc::new(template)
}

#[test]
fn authored_color_scale_runtime_normalizes_once_without_mutating_shared_definition() {
    crate::test_support::ensure_ambient_host();
    let template = definition("NormalizedColor", 51.0);
    let mut a = ParticleSystem::new(template.clone(), 1, false);
    let b = ParticleSystem::new(template.clone(), 1, false);
    assert!(Arc::ptr_eq(a.template(), &template));
    assert!(Arc::ptr_eq(b.template(), &template));
    assert_eq!(
        (
            template.info().color_scale.min,
            template.info().color_scale.distribution_type
        ),
        (51.0, 5)
    );
    for system in [&a, &b] {
        assert_eq!(
            (
                system.info().color_scale.min,
                system.info().color_scale.max,
                system.info().color_scale.distribution_type
            ),
            (0.2, 0.2, 1)
        );
    }
    assert_eq!(a.generate_particle_info(0, 1, &mut game_engine::common::random_value::RandomState::default()).unwrap().color_scale, 0.2);
    assert_eq!(b.info().color_scale.min, 0.2);
    assert_eq!(template.info().color_scale.min, 51.0);
    let mut manager = ParticleSystemManager::new();
    manager.register_template(template.clone());
    manager.create_particle_system(&template, false).unwrap();
    let archive = manager.capture_archive();
    let scale = &archive.systems[0].info.color_scale;
    assert_eq!(
        (scale.min, scale.max, scale.distribution_type),
        (0.2, 0.2, 1)
    );
}

#[test]
fn source_native_uniform_color_scale_load_emits_runtime_units_and_resaves_them() {
    crate::test_support::ensure_ambient_host();
    let template = definition("NativeColor", 51.0);
    let mut source = ParticleSystemManager::new();
    source.register_template(template.clone());
    let id = source.create_particle_system(&template, false).unwrap();
    let mut archive = source.capture_archive();
    archive.systems[0].info.color_scale = GameClientRandomVariable {
        min: 0.25,
        max: 0.25,
        distribution_type: 1,
    };
    let receiving_definition = definition("NativeColor", 204.0);
    let mut receiving = ParticleSystemManager::new();
    receiving.register_template(receiving_definition.clone());
    receiving.restore_archive(&archive).unwrap();
    assert!(Arc::ptr_eq(
        receiving.find_particle_system(id).unwrap().template(),
        &receiving_definition
    ));
    assert_eq!(
        receiving
            .find_particle_system(id)
            .unwrap()
            .info()
            .color_scale
            .min,
        0.25
    );
    let resaved = receiving.capture_archive();
    let scale = &resaved.systems[0].info.color_scale;
    assert_eq!(
        (scale.min, scale.max, scale.distribution_type),
        (0.25, 0.25, 1)
    );
    receiving.update(0, 1);
    let system = receiving.find_particle_system(id).unwrap();
    assert_eq!(system.particle_count(), 1);
    let particle = &system.particles()[0];
    assert_eq!(particle.color_scale, 0.25);
    assert_eq!(particle.color, [0.25; 3]);
    assert_eq!(receiving_definition.info().color_scale.min, 204.0);
    let mut resumed = ParticleSystemManager::new();
    resumed.register_template(receiving_definition);
    let continuation = receiving.capture_archive();
    resumed.restore_archive(&continuation).unwrap();
    receiving.update(0, 2);
    resumed.update(0, 2);
    assert_eq!(
        receiving.find_particle_system(id).unwrap().particles()[0].color,
        [0.5; 3]
    );
    assert_eq!(
        receiving.find_particle_system(id).unwrap().particles()[0].color,
        resumed.find_particle_system(id).unwrap().particles()[0].color
    );
}
