//! Tests for field-shader aging, owned particle loads, contrails, and volume counts.

use super::*;
use crate::system::particle_sys::ParticleInfo;

#[test]
fn field_shader_preserves_positions_and_uses_particle_age_without_new_random_draws() {
    for (name, field) in [
        ("AnthraxFieldLarge", true), ("GC_Chem_AnthraxGammaFieldMedium", true),
        ("PoisonFieldSmall", true), ("ToxinPuddle", true),
        ("RadiationFieldLarge", true), ("CleanupPuddle", false), ("MyAnthraxCloud", false),
    ] {
        let mut template = ParticleSystemTemplate::new(name.into());
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Additive;
        info.is_ground_aligned = true;
        info.particle_type_name = "EXPuddle.tga".into();
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for id in 1..=2 {
            let mut particle = Particle::new(&ParticleInfo::default(), id, 20);
            particle.lifetime = 80;
            particle.lifetime_left = 60;
            particle.size = 10.;
            particle.position = Vec3::new(3., 5., 7.);
            system.push_particle(particle);
        }
        let capture = || ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
        );
        let frame = capture();
        assert_eq!(frame.batches, capture().batches);
        let batch = &frame.batches[0];
        assert_eq!(batch.verify_artwork, field);
        let expected = match name {
            "RadiationFieldLarge" => FieldShader::Radiance { motion: 1., density: 1. },
            _ if field => FieldShader::Mist { motion: 1., density: 1. },
            _ => FieldShader::Classic,
        };
        assert_eq!(batch.field, expected);
        assert_eq!(batch.vertices.len(), 2);
        let first = batch.vertices[0];
        assert_eq!(first.position, [3., 5., 7.]);
        assert_eq!(first.size, [10.; 2]);
        if field {
            assert_eq!(first.uv_rect[2], 0.25);
            assert_ne!(first.uv_rect, batch.vertices[1].uv_rect);
            let mut adjusted = capture();
            adjusted.apply_sprite_preferences(false, true);
            assert_eq!(adjusted.batches[0].vertices[0].uv_rect[2], 0.0625);
            adjusted.apply_sprite_preferences(true, false);
            assert_eq!(adjusted.batches[0].field, FieldShader::Classic);
            assert!(!adjusted.batches[0].verify_artwork);
            assert_eq!(adjusted.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
            assert_eq!(frame.batches, capture().batches);
        } else {
            assert_eq!(first.uv_rect, [0., 0., 1., 1.]);
        }
    }
}

#[test]
fn owned_particle_info_load_drives_emission_and_prepared_vertices() {
    crate::test_support::ensure_ambient_host();
    let mut authored = ParticleSystemTemplate::new("OwnedInfo".into());
    authored.info_mut().particle_type = ParticleType::Particle;
    authored.info_mut().shader_type = ParticleShaderType::Alpha;
    authored.info_mut().particle_type_name = "SavedTexture".into();
    authored.info_mut().alpha_keys[0].min_value = 1.0;
    authored.info_mut().alpha_keys[0].max_value = 1.0;
    authored.info_mut().color_keys[0].color = [1.0, 0.5, 0.25];
    authored.info_mut().color_keys[1].color = [1.0, 0.5, 0.25];
    authored.info_mut().color_keys[1].frame = 10;
    let authored = Arc::new(authored);
    let mut saved =
        ParticleSystem::new_with_random(authored.clone(), 7, false, &mut |lo, _| lo);
    saved.set_lifetime_range(99.0, 99.0);
    saved.tint_all_colors([0.25, 0.5, 1.0]);
    let archive = saved.capture_archive();
    let receiving = Arc::new(ParticleSystemTemplate::new("OwnedInfo".into()));
    let sibling = ParticleSystem::new_with_random(receiving.clone(), 8, false, &mut |lo, _| lo);
    let mut loaded = ParticleSystem::restore_archive(
        receiving.clone(),
        &archive,
        &mut game_engine::common::random_value::RandomState::default(),
    )
    .unwrap();
    assert!(Arc::ptr_eq(loaded.template(), &receiving));
    assert!(Arc::ptr_eq(sibling.template(), &receiving));
    assert_eq!(receiving.info().particle_type_name, "");
    assert_eq!(sibling.info().particle_type_name, "");
    let emitted = loaded
        .generate_particle_info(0, 1, &mut game_engine::common::random_value::RandomState::default())
        .unwrap();
    assert_eq!(emitted.lifetime, 99);
    assert_eq!(emitted.color_keys[1].color, [0.25, 0.25, 0.25]);
    assert_eq!(emitted.alpha_keys[0].value, 1.0);
    loaded.push_particle(Particle::new(&emitted, 1, 0));
    let mut frame = ParticleRenderFrame {
        preloaded_texture_assets: Arc::default(),
        uniforms: ParticleUniforms::default(),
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
    };
    // Exercise the actual CPU collector without unrelated global SMUD
    // reset/collection: this is an ordinary sprite system.
    frame.collect_system_particles(&loaded, [0.0; 3]);
    assert_eq!(frame.particles_rendered, 1);
    assert_eq!(frame.source_particle_count, 1);
    assert_eq!(frame.batches.len(), 1);
    assert_eq!(frame.batches[0].shader_type, ParticleShaderType::Alpha);
    assert_eq!(frame.batches[0].texture_name, "SavedTexture");
    assert_eq!(frame.batches[0].vertices.len(), 1);
    assert_eq!(frame.batches[0].vertices[0].color, [1.0, 0.5, 0.25, 1.0]);
    assert!(Arc::ptr_eq(saved.template(), &authored));
}

fn contrail_system(blend: ParticleShaderType, texture: &str) -> ParticleSystem {
    let mut template = ParticleSystemTemplate::new("MissileDefenderMissileExhaust".into());
    template.artwork_shader = FieldShader::Trail;
    let info = template.info_mut();
    info.priority = ParticlePriorityType::WeaponTrail;
    info.particle_type_name = texture.into();
    info.particle_type = ParticleType::Streak;
    info.shader_type = blend;
    info.is_ground_aligned = false;
    let mut system =
        ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
    for (id, x, color) in [
        (0, 0., [1.0, 0.2, 0.0]),
        (1, 4., [1.0, 0.6, 0.1]),
        (2, 8., [1.0, 0.9, 0.3]),
    ] {
        let mut info = ParticleInfo::default();
        info.position = Vec3::new(x, 0., 2.);
        info.size = 0.5;
        info.color_keys[0].color = color;
        system.push_particle(Particle::new(&info, id, 0));
    }
    system
}

fn prepare_contrails(count: usize) -> ParticleRenderFrame {
    let systems = (0..count)
        .map(|_| contrail_system(ParticleShaderType::Additive, "EXContrail.tga"))
        .collect::<Vec<_>>();
    let refs = systems.iter().collect::<Vec<_>>();
    let frame = ParticleRenderFrame::prepare_owned(
        &refs,
        &ParticleUniforms::default(),
        false,
        &mut |_, _| unreachable!(),
    );
    assert!(frame.batches.iter().all(|batch| batch.field == FieldShader::Trail));
    frame
}

#[test]
fn contrail_single_ribbon_is_identical_at_default_exposure() {
    let mut frame = prepare_contrails(1);
    let before = frame.clone();
    frame.apply_sprite_preferences(false, false);
    assert_eq!(frame, before);
}

#[test]
fn contrail_crowd_dims_every_ribbon_endpoint_without_compounding() {
    let mut frame = prepare_contrails(20);
    frame.apply_sprite_preferences(false, false);
    for batch in &frame.batches {
        assert_eq!(batch.vertices.len(), 2);
        assert!((batch.vertices.first().unwrap().contact_plane[3] - 0.58).abs() < 1e-6);
        assert!((batch.vertices.last().unwrap().contact_plane[3] - 0.58).abs() < 1e-6);
    }
    let once = frame.clone();
    frame.apply_sprite_preferences(false, false);
    assert_eq!(frame, once);
}

#[test]
fn contrail_gentle_preference_dims_even_a_single_ribbon() {
    let mut frame = prepare_contrails(1);
    frame.apply_sprite_preferences(false, true);
    assert!(frame
        .batches
        .iter()
        .flat_map(|batch| &batch.vertices)
        .all(|vertex| vertex.contact_plane[3] == 0.52));
}

#[test]
fn contrail_dimming_leaves_alpha_and_other_trails_unchanged() {
    let mut systems = (0..5)
        .map(|_| contrail_system(ParticleShaderType::Additive, "EXContrail.tga"))
        .collect::<Vec<_>>();
    systems.push(contrail_system(ParticleShaderType::Alpha, "EXContrail.tga"));
    systems.push(contrail_system(ParticleShaderType::Additive, "EXOtherTrail.tga"));
    let refs = systems.iter().collect::<Vec<_>>();
    let mut frame = ParticleRenderFrame::prepare_owned(
        &refs,
        &ParticleUniforms::default(),
        false,
        &mut |_, _| unreachable!(),
    );
    frame.apply_sprite_preferences(false, false);
    let dimmed = 1.0 - 0.42 / 16.;
    for batch in &frame.batches[..5] {
        assert!(batch
            .vertices
            .iter()
            .all(|vertex| (vertex.contact_plane[3] - dimmed).abs() < 1e-6));
    }
    for batch in &frame.batches[5..] {
        assert!(batch
            .vertices
            .iter()
            .all(|vertex| vertex.contact_plane[3] == 1.));
    }
}

#[test]
fn contrail_original_preference_restores_neutral_exposure_and_the_atlas() {
    let mut frame = prepare_contrails(20);
    frame.apply_sprite_preferences(false, false);
    assert!((frame.batches[0].vertices[0].contact_plane[3] - 0.58).abs() < 1e-6);
    frame.apply_sprite_preferences(true, false);
    for batch in &frame.batches {
        assert_eq!(batch.field, FieldShader::Classic);
        for vertex in &batch.vertices {
            assert_eq!(vertex.contact_plane, [0., 0., 0., 1.]);
            assert_eq!(vertex.uv_rect, [0., 0., 1., 1.]);
        }
    }
}

#[test]
fn volume_source_count_excludes_layer_instances() {
    // hq-twhpt — on-screen diagnostic uses source points, not 6x layers.
    let mut authored = ParticleSystemTemplate::new("VolSrcCount".into());
    authored.info_mut().particle_type = ParticleType::VolumeParticle;
    authored.info_mut().shader_type = ParticleShaderType::Alpha;
    authored.info_mut().particle_type_name = "vol.tga".into();
    let template = Arc::new(authored);
    let mut system =
        ParticleSystem::new_with_random(template, 1, false, &mut |lo, _| lo);
    let base = ParticleInfo::default();
    for i in 0..8 {
        let mut particle = Particle::new(&base, i, 0);
        particle.size = 1.0;
        particle.alpha = 1.0;
        system.push_particle(particle);
    }
    let uniforms = ParticleUniforms::default();
    let frame =
        ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |a, _| a);
    assert_eq!(frame.source_particle_count, 8);
    assert_eq!(
        frame.particles_rendered,
        8 * OPTIMUM_VOLUME_PARTICLE_DEPTH as usize
    );
}
