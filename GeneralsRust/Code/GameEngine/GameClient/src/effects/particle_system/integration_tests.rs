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
    system.info.particle_type_name = "EXDrtExp01.tga".into();
    assert!(!system.uses_debris_contact());
    system.info.particle_type_name = "EXDirtDebris.tga".into();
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

fn tick_grit(p: &mut Particle, sample: &ParticleSurfaceQuery<'_>) {
    p.last_position = p.position;
    p.velocity.z -= 0.15;
    p.position += p.velocity;
    p.resting_normal = None;
    p.resolve_grit_contact(Vec3::ZERO, sample);
}

#[test]
fn grit_rolls_downhill_stops_on_the_flat_and_releases_when_support_drops() {
    let hill = |p: Vec3| Some(if p.x < 6. {
        ParticleSurface { normal: Vec3::new(1., 0., 1.).normalize(), ..flat(6. - p.x) }
    } else { flat(0.) });
    let mut p = Particle::new(&ParticleInfo::default(), 0, 0);
    p.position = Vec3::Z * 6.;
    for _ in 0..70 {
        tick_grit(&mut p, &hill);
        assert!(p.position.z >= hill(p.position).unwrap().height - 0.001);
    }
    assert!(p.position.x >= 6. && p.position.x < 9., "{:?}", p.position);
    assert!(p.resting_normal.is_some());
    assert_eq!(p.velocity, Vec3::ZERO);
    tick_grit(&mut p, &|_| Some(flat(-3.)));
    assert!(p.resting_normal.is_none() && p.position.z < 0.);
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
        assert!(p.resting_normal.is_none());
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
            if p.resting_normal.is_some() { break; }
            assert!(p.angular_rate_z > 0.);
        }
        assert!(p.resting_normal.is_some() && p.angular_rate_z == 0.);
        p.position.x
    };
    assert!(run(0) > run(1));
}

#[test]
fn short_lived_grit_lands_before_the_authored_alpha_runs_out() {
    crate::test_support::ensure_ambient_host();
    // Highest launches, weakest drag and the shortest retail alpha ramps.
    let slope = |p: Vec3| Some(ParticleSurface {
        normal: Vec3::new(0.15, 0., 1.).normalize(),
        ..flat(-0.15 * p.x)
    });
    for (name, vertical, radial, gravity, lift, damping) in [
        ("StrategyCenterBarrageDebris", 4., 1., -0.15, 0.4, 0.85),
        ("StrategyCenterBarrageDebris", 4., 1., -0.15, 0.4, 0.90),
        ("InfantryMortarDebris", 2.5, 0.2, -0.10, 0., 1.),
        ("TankStruckDebris", 0., 1.5, -0.10, 0., 1.),
        ("ArtilleryBarrageDebris", 2., 1., -0.15, 0., 1.),
        ("SpectreHowitzerDebris", 2., 1., -0.15, 0., 1.),
    ] {
        let mut template = ParticleSystemTemplate::new(name.into());
        let info = template.info_mut();
        info.particle_type = super::super::ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.particle_type_name = "EXDrtExp01.tga".into();
        info.gravity = gravity;
        info.drift_velocity.z = lift;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        let source = system.begin_particle_integration(0, false);
        assert_eq!((source.gravity, source.drift_velocity.z), (gravity, lift));
        let mut seed = ParticleInfo::default();
        seed.position.z = 2.5;
        seed.velocity = Vec3::new(radial, 0., vertical);
        seed.vel_damping = damping;
        seed.lifetime = 50;
        seed.alpha_keys[0].value = 1.;
        seed.alpha_keys[1].frame = 50;
        seed.alpha_keys[1].value = 0.;
        system.push_particle(Particle::new(&seed, 0, 0));
        let mut landed = false;
        for tick in 1..=42 {
            let mut cursor = system.begin_particle_integration(tick, system.uses_debris_contact());
            assert!(matches!(system.step_particle_integration(&mut cursor, Some(ParticleTerrain {
                surface: &slope, crossing: &|_, _| None,
            })), ParticleIntegrationStep::Alive));
            let p = &system.particles()[0];
            let clearance = p.position.z - slope(p.position).unwrap().height;
            assert!(clearance >= -0.001);
            landed |= clearance < 0.001;
        }
        assert!(landed, "{name} still airborne at tick 42");
    }
}

#[test]
fn metal_fragments_rebound_farther_than_masonry_debris() {
    crate::test_support::ensure_ambient_host();
    let rebound = |name: &str, texture: &str| {
        let mut template = ParticleSystemTemplate::new(name.into());
        let info = template.info_mut();
        info.particle_type = super::super::ParticleType::Particle;
        info.shader_type = ParticleShaderType::AlphaTest;
        info.particle_type_name = texture.into();
        info.gravity = -0.1;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        assert!(system.uses_debris_contact());
        let mut seed = ParticleInfo::default();
        seed.position.z = 1.2;
        seed.velocity = Vec3::new(0., 0., -2.);
        seed.lifetime = 50;
        system.push_particle(Particle::new(&seed, 0, 0));
        let surface = |_| Some(flat(0.));
        let mut cursor = system.begin_particle_integration(0, system.uses_debris_contact());
        assert!(matches!(system.step_particle_integration(&mut cursor, Some(ParticleTerrain {
            surface: &surface,
            crossing: &|_, _| None,
        })), ParticleIntegrationStep::Alive));
        (system.particles()[0].velocity.z, system.particles()[0].size)
    };
    let (masonry, masonry_size) = rebound("StructureExplosionDebris", "EXDirtDebris.tga");
    let (metal, metal_size) = rebound("TankStruckDebris", "EXDrtExp01.tga");
    assert!(masonry > 0.25, "masonry rebound: {masonry}");
    assert!(metal > masonry, "metal {metal} should rebound farther than masonry {masonry}");
    assert!(masonry_size < 1., "masonry clump size: {masonry_size}");
    assert_eq!(metal_size, 1., "rigid metal fragment size");
}

#[test]
fn descending_grit_hits_a_deck_from_above_and_passes_underneath() {
    let deck = |p: Vec3| Some(flat(if p.z >= 10. { 10. } else { 0. }));
    for (start, expected) in [(25., 10.), (8., 0.)] {
        let mut p = Particle::new(&ParticleInfo::default(), 0, 0);
        p.last_position = Vec3::Z * start;
        p.position = -Vec3::Z;
        p.resolve_grit_contact(Vec3::ZERO, &deck);
        assert_eq!(p.position.z, expected);
        assert!(p.velocity.z > 0.);
    }
}

#[test]
fn rising_grit_rebounds_under_a_deck_then_lands_on_ground() {
    let mut p = Particle::new(&ParticleInfo::default(), 0, 0);
    p.last_position = Vec3::Z * 3.;
    p.position = Vec3::Z * 43.;
    p.velocity = Vec3::Z * 40.;
    p.resolve_terrain_contact(Vec3::ZERO, ParticleTerrain {
        surface: &|_| Some(flat(0.)),
        crossing: &|_, _| Some(crate::effects::particle_manager::DeckHit {
            point: Vec3::Z * 10., normal: -Vec3::Z,
        }),
    }, None);
    assert!(p.position.z < 9.95 && p.velocity.z < 0. && p.resting_normal.is_none());
    for _ in 0..60 {
        tick_grit(&mut p, &|_| Some(flat(0.)));
        assert!((0.0..9.95).contains(&p.position.z));
    }
    assert_eq!(p.position.z, 0.);
}

#[test]
fn short_distance_to_deck_does_not_erase_incoming_speed() {
    let mut p = Particle::new(&ParticleInfo::default(), 0, 0);
    p.last_position = Vec3::Z * 10.25;
    p.position = Vec3::Z * 0.25;
    p.resolve_terrain_contact(Vec3::ZERO, ParticleTerrain {
        surface: &|_| Some(flat(10.)),
        crossing: &|_, _| Some(crate::effects::particle_manager::DeckHit {
            point: Vec3::Z * 10., normal: Vec3::Z,
        }),
    }, None);
    assert_eq!(p.position.z, 10.);
    assert!((p.velocity.z - 2.2).abs() < 1e-5);
}
