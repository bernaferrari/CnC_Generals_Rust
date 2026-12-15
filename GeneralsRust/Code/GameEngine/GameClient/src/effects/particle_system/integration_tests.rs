use super::*;
use crate::effects::particle_manager::ParticleSystemTemplate;
use crate::effects::particle_system::ParticleInfo;
use std::sync::Arc;

#[test]
fn particle_integration_final_destroyed_particle_skips_system_lifetime_tick() {
    crate::test_support::ensure_ambient_host();
    let mut template = ParticleSystemTemplate::new("DestroyedLifetimePhase".into());
    template.info_mut().system_lifetime = 9;
    let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
    let mut info = ParticleInfo::default();
    info.lifetime = 1;
    info.alpha_keys[0].value = 1.0;
    system.push_particle(Particle::new(&info, 0, 0));
    system.destroy();
    assert_eq!(system.system_lifetime_left, 9);
    system.finish_frame_integrate(1);
    assert_eq!(system.particle_count(), 0);
    assert!(system.should_remove());
    assert_eq!(
        system.system_lifetime_left, 9,
        "C++ returns before finite lifetime after destroyed final particle removal"
    );
}

#[test]
fn particle_admission_wrap_binds_new_identity_not_repeated_personality() {
    crate::test_support::ensure_ambient_host();
    use crate::effects::particle_manager::{
        GameClientRandomVariable, ParticlePriorityType, ParticleSystemManager,
    };
    let mut manager = ParticleSystemManager::new();
    for (name, count, attached) in [
        ("WrappingParent", 1.0, "WrappingChild"),
        ("WrappingChild", 0.0, ""),
    ] {
        let mut definition = ParticleSystemTemplate::new(name.into());
        let info = definition.info_mut();
        info.priority = ParticlePriorityType::AlwaysRender;
        info.burst_count = GameClientRandomVariable::new(count, count);
        info.burst_delay = GameClientRandomVariable::new(0.0, 0.0);
        info.lifetime = GameClientRandomVariable::new(100.0, 100.0);
        info.attached_system_name = attached.into();
        info.alpha_keys[0].min_value = 1.0;
        info.alpha_keys[0].max_value = 1.0;
        info.alpha_keys[1].min_value = 1.0;
        info.alpha_keys[1].max_value = 1.0;
        info.alpha_keys[1].frame = 100;
        manager.register_template(Arc::new(definition));
    }
    let template = manager.find_template("WrappingParent").unwrap();
    let parent = manager
        .create_particle_system_with_random(&template, false, &mut |lo, _| lo)
        .unwrap();
    manager.update(0, 1);
    let old_child = manager.find_particle_system(parent).unwrap().particles()[0]
        .controlled_system
        .unwrap();
    manager
        .find_particle_system_mut(parent)
        .unwrap()
        .particles_mut()[0]
        .personality = u32::MAX;
    // Repeat the saved unsigned personality while its older particle remains alive.
    // Runtime receiver identity must still bind the new particle, not the old one.
    manager
        .find_particle_system_mut(parent)
        .unwrap()
        .personality_counter = u32::MAX;
    manager.update(0, 2);
    let system = manager.find_particle_system(parent).unwrap();
    assert_eq!(system.personality_counter(), 0);
    let particles = system.particles();
    assert_eq!(particles.len(), 2);
    assert_eq!(particles[0].personality, u32::MAX);
    assert_eq!(particles[1].personality, u32::MAX);
    assert_eq!(particles[0].controlled_system, Some(old_child));
    let new_child = particles[1]
        .controlled_system
        .expect("new admission has its own attached child");
    assert_ne!(old_child, new_child);
    assert_eq!(
        manager
            .all_particle_systems()
            .map(|system| system.system_id())
            .collect::<Vec<_>>(),
        vec![parent, old_child, new_child]
    );
    for child in [old_child, new_child] {
        assert_eq!(
            manager
                .find_particle_system(child)
                .unwrap()
                .template()
                .name(),
            "WrappingChild"
        );
    }
}

#[test]
fn grit_intercepts_a_crest_between_clear_endpoints_but_leaves_mapless_motion_alone() {
    let mut particle = Particle::new(&ParticleInfo::default(), 0, 0);
    particle.last_position = Vec3::new(0.0, 0.0, 3.0);
    particle.position = Vec3::new(20.0, 0.0, 2.0);
    particle.resolve_grit_contact(Vec3::ZERO, &|_| None);
    assert_eq!(particle.position.x, 20.0);
    let ridge = |p: Vec3| Some(flat(6.0 - (p.x - 10.0).abs()));
    particle.resolve_grit_contact(Vec3::ZERO, &ridge);
    assert!((6.6..6.8).contains(&particle.position.x));
    assert_eq!(Some(particle.position.z), ridge(particle.position).map(|s| s.height));
}

#[test]
fn airborne_grit_separates_and_stops_expanding_on_descent() {
    let flight = |seed, vz, terrain: Option<f32>| {
        let mut p = Particle::new(&ParticleInfo::default(), seed, 0);
        p.last_position = Vec3::new(0., 0., 10.);
        p.velocity = Vec3::new(1., 0., vz);
        p.position = p.last_position + p.velocity;
        p.size_rate = 3.;
        p.resolve_grit_contact(Vec3::ZERO, &|_| terrain.map(flat));
        (p.velocity, p.size_rate)
    };
    let (rising, growth) = flight(1, 5., Some(0.));
    let (falling, spread) = flight(1, -5., Some(0.));
    assert!(rising.z > 0. && rising.z < 5. && falling.z < 0.);
    assert!(spread < growth && growth < 3.);
    assert_ne!(rising, flight(2, 5., Some(0.)).0);
    assert_eq!(flight(1, 5., None), (Vec3::new(1., 0., 5.), 3.));
}

#[test]
fn falling_structure_debris_requires_matching_artwork_and_gravity() {
    crate::test_support::ensure_ambient_host();
    let mut template = ParticleSystemTemplate::new("StructureExplosionDebris".into());
    let info = template.info_mut();
    info.particle_type = super::super::ParticleType::Particle;
    info.shader_type = ParticleShaderType::AlphaTest;
    info.particle_type_name = "EXDirtDebris.tga".into();
    info.gravity = -0.5;
    let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
    assert!(system.uses_debris_contact());
    for image in ["EXSmallDirtDebris.tga", "EXDirtDebrisBig.tga", "EXDirtDebrisSnow.tga"] {
        system.info.particle_type_name = image.into();
        for blend in [ParticleShaderType::Alpha, ParticleShaderType::AlphaTest] {
            system.info.shader_type = blend;
            assert!(system.uses_debris_contact());
        }
    }
    system.info.is_ground_aligned = true;
    assert!(!system.uses_debris_contact());
    system.info.is_ground_aligned = false;
    system.info.gravity = 0.0;
    assert!(!system.uses_debris_contact());
    system.info.gravity = -0.5;
    system.info.particle_type_name = "Replacement.tga".into();
    assert!(!system.uses_debris_contact());
}

fn flat(height: f32) -> ParticleSurface {
    ParticleSurface { height, normal: Vec3::Z, water: None }
}

#[test]
fn grit_rolls_downhill_stops_on_the_flat_and_releases_when_support_drops() {
    let hill = |p: Vec3| Some(if p.x < 6. {
        ParticleSurface { normal: Vec3::new(1., 0., 1.).normalize(), ..flat(6. - p.x) }
    } else { flat(0.) });
    let mut p = Particle::new(&ParticleInfo::default(), 0, 0);
    p.position = Vec3::Z * 6.;
    let tick = |p: &mut Particle, sample: &ParticleSurfaceQuery<'_>| {
        p.last_position = p.position;
        p.velocity.z -= 0.15;
        p.position += p.velocity;
        p.deposited = false;
        p.resolve_grit_contact(Vec3::ZERO, sample);
    };
    for _ in 0..70 {
        tick(&mut p, &hill);
        assert!(p.position.z >= hill(p.position).unwrap().height - 0.001);
    }
    assert!(p.position.x >= 6. && p.position.x < 9., "{:?}", p.position);
    assert!(p.deposited);
    assert_eq!(p.velocity, Vec3::ZERO);
    tick(&mut p, &|_| Some(flat(-3.)));
    assert!(!p.deposited && p.position.z < 0.);
}

#[test]
fn grit_sinks_in_water_without_bouncing_or_leaving_a_dry_patch() {
    let water = |_: Vec3| Some(ParticleSurface { water: Some(3.), ..flat(0.) });
    let mut p = Particle::new(&ParticleInfo::default(), 7, 0);
    p.last_position = Vec3::Z * 5.;
    p.position = -Vec3::Z * 4.;
    p.resolve_grit_contact(Vec3::ZERO, &water);
    assert!(p.position.z > 2.5 && p.position.z < 3.);
    for _ in 0..20 {
        p.last_position = p.position;
        p.velocity.z -= 0.15;
        p.position += p.velocity;
        p.resolve_grit_contact(Vec3::ZERO, &water);
        assert!(p.position.z >= 0. && p.position.z <= p.last_position.z);
        assert!(!p.deposited);
    }
    assert_eq!(p.position.z, 0.);
}

#[test]
fn coarse_grit_runs_farther_than_fines_and_both_stop_on_level_ground() {
    let run = |seed| {
        let mut p = Particle::new(&ParticleInfo::default(), seed, 0);
        p.velocity = Vec3::X;
        for _ in 0..40 {
            p.last_position = p.position;
            p.velocity.z -= 0.15;
            p.position += p.velocity;
            p.resolve_grit_contact(Vec3::ZERO, &|_| Some(flat(0.)));
            if p.deposited { break; }
            assert!(p.angular_rate_z > 0.);
        }
        assert!(p.deposited && p.angular_rate_z == 0.);
        p.position.x
    };
    assert!(run(0) > run(1));
}
