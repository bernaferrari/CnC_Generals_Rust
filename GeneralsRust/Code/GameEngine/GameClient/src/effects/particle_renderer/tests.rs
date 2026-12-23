//! Unit and headless GPU readback tests for the particle renderer.

use super::super::decals::DecalRenderItem;
use super::super::particle_system::ParticleInfo;
use super::decal_mesh::{DECAL_HEIGHT_LIFT, build_decal_lattice, decal_batch_vertices};
use super::*;
use parking_lot::Mutex;

#[test]
fn decal_batches_flush_at_each_original_texture_or_type_boundary() {
    crate::test_support::ensure_ambient_host();
    let mut groups = Vec::new();
    let vertex = |stamp| DecalVertex {
        position: [stamp, 0.0, 0.0],
        ..DecalVertex::zeroed()
    };
    for (texture, kind, stamp) in [
        ("A.tga", 2, 1.0),
        ("A.tga", 2, 2.0),
        ("B.tga", 2, 3.0),
        ("A.tga", 2, 4.0),
        ("A.tga", 1, 5.0),
        ("A.tga", 2, 6.0),
    ] {
        decal_batch_vertices(&mut groups, (texture.into(), kind)).push(vertex(stamp));
    }
    let actual: Vec<_> = groups
        .iter()
        .map(|(texture, kind, vertices)| {
            (
                texture.as_str(),
                *kind,
                vertices
                    .iter()
                    .map(|vertex| vertex.position[0])
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        actual,
        vec![
            ("A.tga", 2, vec![1.0, 2.0]),
            ("B.tga", 2, vec![3.0]),
            ("A.tga", 2, vec![4.0]),
            ("A.tga", 1, vec![5.0]),
            ("A.tga", 2, vec![6.0]),
        ]
    );
}

#[test]
fn decal_lattice_uses_explicit_receiving_ground_height() {
    let decal = DecalRenderItem {
        position: Vec3::new(10.0, 20.0, 3.0),
        size: 4.0,
        size_x: 0.0,
        size_y: 0.0,
        rotation: 0.0,
        color: [1.0; 4],
        texture_name: String::new(),
        shadow_type: 0,
        uv_offset: [0.0; 2],
        layer_height: None,
    };
    let calls = std::cell::Cell::new(0usize);
    let ground_height = |_: f32, _: f32| {
        calls.set(calls.get() + 1);
        Some(7.0)
    };
    let lattice = build_decal_lattice(&decal, Some(&ground_height)).expect("valid decal lattice");
    assert_eq!(calls.get(), (lattice.cells_x + 1) * (lattice.cells_y + 1));
    assert!(
        lattice.vertices.iter().all(|vertex| {
            (vertex.position[2] - (7.0 + DECAL_HEIGHT_LIFT)).abs() < f32::EPSILON
        }),
        "every draped decal point must use the explicit receiving terrain height"
    );
}

#[test]
fn decal_lattice_clamps_to_bridge_layer_height_like_cpp() {
    let decal = DecalRenderItem {
        position: Vec3::new(10.0, 20.0, 25.0),
        size: 4.0,
        size_x: 4.0,
        size_y: 4.0,
        rotation: 0.0,
        color: [1.0; 4],
        texture_name: String::new(),
        shadow_type: 0,
        uv_offset: [0.0; 2],
        layer_height: Some(26.5),
    };
    // Terrain is below the bridge on the left (x < 10) and above on the right (x >= 10).
    let ground_height = |x: f32, _: f32| Some(if x < 10.0 { 5.0 } else { 30.0 });
    let lattice =
        build_decal_lattice(&decal, Some(&ground_height)).expect("valid bridge decal lattice");
    for vertex in &lattice.vertices {
        let expected = if vertex.position[0] < 10.0 {
            26.5
        } else {
            30.0
        };
        assert!(
            (vertex.position[2] - expected).abs() < f32::EPSILON,
            "C++ W3DProjectedShadow.cpp:1026 max(terrainHeight, layerHeight) mismatch at x={}",
            vertex.position[0]
        );
    }
}

static HEAT_SMUDGE_TEST_LOCK: Mutex<()> = Mutex::new(());

fn test_system(particle_type: ParticleType, depth: u32) -> ParticleSystem {
    let mut template = ParticleSystemTemplate::new("test".to_string());
    template.info_mut().particle_type = particle_type;
    template.info_mut().volume_particle_depth = depth;
    ParticleSystem::new(Arc::new(template), 1, false)
}

#[test]
fn test_particle_vertex_layout() {
    crate::test_support::ensure_ambient_host();
    // Test that ParticleVertex is correctly sized and aligned
    assert_eq!(std::mem::size_of::<ParticleVertex>(), 96);
    assert_eq!(std::mem::align_of::<ParticleVertex>(), 4);
    assert_eq!(std::mem::offset_of!(ParticleVertex, position), 0);
    assert_eq!(std::mem::offset_of!(ParticleVertex, size), 12);
    assert_eq!(std::mem::offset_of!(ParticleVertex, color), 20);
    assert_eq!(std::mem::offset_of!(ParticleVertex, uv_rect), 36);
    assert_eq!(std::mem::offset_of!(ParticleVertex, rotation), 52);
    assert_eq!(std::mem::offset_of!(ParticleVertex, alpha), 56);
    assert_eq!(std::mem::offset_of!(ParticleVertex, billboard), 60);
}

#[test]
fn test_particle_batch() {
    crate::test_support::ensure_ambient_host();
    let batch = ParticleBatch::new(ParticleShaderType::Alpha, "test.tga".to_string());
    assert_eq!(batch.vertices.len(), 0);
    assert!(batch.dirty);
}

#[test]
fn streak_system_emits_polyline_segments_in_creation_order() {
    crate::test_support::ensure_ambient_host();
    let mut template = ParticleSystemTemplate::new("test".into());
    template.info_mut().particle_type = ParticleType::Streak;
    template.info_mut().shader_type = ParticleShaderType::Additive;
    let mut system = ParticleSystem::new(Arc::new(template), 1, false);
    let mut first = ParticleInfo::default();
    first.position = Vec3::new(0.0, 0.0, 2.0);
    first.size = 0.5;
    first.color_keys[0].color = [1.0, 0.0, 0.0];
    let mut second = ParticleInfo::default();
    second.position = Vec3::new(4.0, 3.0, 2.0);
    second.size = 0.5;
    second.color_keys[0].color = [0.0, 1.0, 0.0];
    let mut third = ParticleInfo::default();
    third.position = Vec3::new(4.0, 3.0, 6.0);
    third.size = 0.25;
    third.color_keys[0].color = [0.0, 0.0, 1.0];
    system.push_particle(Particle::new(&first, 0, 0));
    system.push_particle(Particle::new(&second, 1, 0));
    system.push_particle(Particle::new(&third, 2, 0));

    let vertices = bake_particle_system_gpu_mesh(&system);
    assert_eq!(vertices.len(), 2);
    assert_eq!(vertices[0].position, [2.0, 1.5, 2.0]);
    assert_eq!(vertices[0].size[0], 5.0);
    assert_eq!(vertices[0].color, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(vertices[0].alpha, 0.0);
    assert_eq!(vertices[1].position, [4.0, 3.0, 4.0]);
    assert_eq!(vertices[1].size[0], 4.0);
    assert_eq!(vertices[1].size[1], 0.25);
    assert_eq!(vertices[1].color[2], 1.0);
    let mut ribbon = Vec::new();
    append_streak_polyline(&mut ribbon, &system, true);
    assert_eq!(ribbon[0].uv_rect, [4., 3., 0., 0.5]);
    assert_eq!(ribbon[1].uv_rect, [0., 0., 4., 0.5]);
    assert_eq!(vertices[1].uv_rect, [0., 0., 1., 1.]);
    system.push_particle(Particle::new(&first, 3, 0));
    ribbon.clear();
    append_streak_polyline(&mut ribbon, &system, true);
    assert_eq!(ribbon[2].contact_plane[..3], ribbon[1].color[..3]);
}

#[test]
fn ground_aligned_particles_disable_camera_billboard() {
    crate::test_support::ensure_ambient_host();
    let mut template = ParticleSystemTemplate::new("ground".to_string());
    template.info_mut().particle_type = ParticleType::Particle;
    template.info_mut().is_ground_aligned = true;
    let system = ParticleSystem::new(Arc::new(template), 1, false);
    let info = ParticleInfo::default();
    let particle = Particle::new(&info, 0, 0);
    let vertex = bake_particle_gpu_vertex(&particle, &system);
    assert_eq!(vertex.billboard, 0.0);
    assert!(!system.should_billboard());
}

/// C++ PointGroup `!Billboard` keeps Z constant (Z-up ground = world-XY).
/// Host is Y-up, so the live collect path must emit world-XZ quads.
#[test]
fn collect_system_particles_emits_world_xz_quads_when_ground_aligned() {
    crate::test_support::ensure_ambient_host();
    let mut template = ParticleSystemTemplate::new("ground".to_string());
    template.info_mut().particle_type = ParticleType::Particle;
    template.info_mut().is_ground_aligned = true;
    let mut system = ParticleSystem::new(Arc::new(template), 1, false);
    let mut info = ParticleInfo::default();
    info.position = Vec3::new(10.0, 5.0, 20.0);
    info.size = 4.0;
    system.push_particle(Particle::new(&info, 0, 0));

    let vertices = bake_particle_system_gpu_mesh(&system);
    assert_eq!(vertices.len(), 1);
    assert_eq!(vertices[0].billboard, 0.0);
    assert!(!system.should_billboard());

    let corners = expand_particle_world_corners(&vertices[0]);
    for corner in corners {
        assert!(
            (corner[1] - 5.0).abs() < 1e-5,
            "ground-aligned quad must stay on world-XZ (Y-up); got {corner:?}"
        );
    }
    let spans_x = corners.iter().any(|c| (c[0] - 10.0).abs() > 0.1);
    let spans_z = corners.iter().any(|c| (c[2] - 20.0).abs() > 0.1);
    assert!(
        spans_x && spans_z,
        "quad must extend in X and Z, not stand up: {corners:?}"
    );

    let shader = include_str!("../shaders/particle_vertex.wgsl");
    assert!(
        shader.contains("up = vec3<f32>(0.0, 0.0, 1.0)"),
        "live vertex shader must use world-Z as the ground-quad V axis (Y-up host)"
    );
    assert!(
        shader.contains("if uniforms.source_z_up != 0u")
            && shader.contains("up = vec3<f32>(0.0, 1.0, 0.0)"),
        "source Z-up draws require XY while default host draws retain XZ"
    );
}

#[test]
fn volume_particle_emits_default_depth_layers() {
    crate::test_support::ensure_ambient_host();
    let system = test_system(ParticleType::VolumeParticle, 0);
    let mut info = ParticleInfo::default();
    info.position = Vec3::new(0.0, 0.0, 3.0);
    info.size = 6.0;
    info.alpha_keys[0].value = 0.75;
    let particle = Particle::new(&info, 0, 0);
    let mut batch = ParticleBatch::new(ParticleShaderType::Alpha, "test.tga".to_string());

    batch.add_volume_particle(&particle, &system, [0.0, 0.0, 0.0]);

    assert_eq!(batch.vertices.len(), OPTIMUM_VOLUME_PARTICLE_DEPTH as usize);
    assert!(
        batch
            .vertices
            .iter()
            .all(|vertex| vertex.alpha == particle.alpha)
    );
    assert_eq!(
        batch.vertices.first().unwrap().position,
        particle.position.to_array()
    );
    assert!(batch.vertices.last().unwrap().position[2] < particle.position.z);
}

#[test]
fn particle_stats_frame_reset_preserves_gpu_memory() {
    crate::test_support::ensure_ambient_host();
    let mut stats = ParticleRenderStats {
        particles_rendered: 17,
        source_particle_count: 17,
        batches_rendered: 3,
        draw_calls: 3,
        gpu_memory_used: 4096,
        render_time_ms: 2.5,
        volumetric_active: true,
        volumetric_size: (320, 180),
        volumetric_draws: 2,
        full_res_draws: 1,
    };

    stats.reset_frame_counters();

    assert_eq!(stats.particles_rendered, 0);
    assert_eq!(stats.source_particle_count, 0);
    assert_eq!(stats.batches_rendered, 0);
    assert_eq!(stats.draw_calls, 0);
    assert_eq!(stats.gpu_memory_used, 4096);
    assert_eq!(stats.render_time_ms, 0.0);
    assert!(!stats.volumetric_active);
    assert_eq!(stats.volumetric_size, (0, 0));
    assert_eq!(stats.volumetric_draws, 0);
    assert_eq!(stats.full_res_draws, 0);
}

fn smudge_named_system(type_name: &str, particle_type: ParticleType) -> ParticleSystem {
    let mut template = ParticleSystemTemplate::new("heat".to_string());
    template.info_mut().particle_type = particle_type;
    template.info_mut().particle_type_name = type_name.to_string();
    ParticleSystem::new(Arc::new(template), 1, false)
}

fn live_particle(x: f32, y: f32, z: f32, size: f32, alpha: f32) -> Particle {
    let mut info = ParticleInfo::default();
    info.position = Vec3::new(x, y, z);
    info.size = size;
    let mut particle = Particle::new(&info, 0, 0);
    particle.alpha = alpha;
    particle
}

#[test]
fn particle_type_name_smud_matches_cpp_dword_prefix() {
    crate::test_support::ensure_ambient_host();
    assert!(particle_type_name_is_smud("SMUD"));
    assert!(particle_type_name_is_smud("SMUDGE RESERVED"));
    assert!(particle_type_name_is_smud("SMUDjetExhaust.tga"));
    assert!(!particle_type_name_is_smud("smudge.tga"));
    assert!(!particle_type_name_is_smud("SMU"));
    assert!(!particle_type_name_is_smud("EXSmokePuff.tga"));
    assert!(!particle_type_name_is_smud(""));
}

#[test]
fn smud_prefix_system_feeds_smudge_manager_not_sprites() {
    crate::test_support::ensure_ambient_host();
    let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
    begin_particle_heat_smudge_frame();

    let mut system = smudge_named_system("SMUDGE RESERVED", ParticleType::Particle);
    system.push_particle(live_particle(10.0, 20.0, 30.0, 8.0, 0.4));
    let mut dead = live_particle(1.0, 1.0, 1.0, 4.0, 1.0);
    dead.lifetime_left = 0;
    system.push_particle(dead);
    let mut culled = live_particle(2.0, 2.0, 2.0, 4.0, 1.0);
    culled.is_culled = true;
    system.push_particle(culled);

    assert!(bake_particle_system_gpu_mesh(&system).is_empty());
    assert_eq!(feed_system_heat_smudges(&system, &mut |lo, _| lo), 1);

    let items = get_smudge_manager()
        .lock()
        .unwrap()
        .collect_decal_render_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].position, Vec3::new(10.0, 20.0, 30.0));
    assert_eq!(items[0].size, 8.0);
    assert!((items[0].color[3] - 0.4).abs() < f32::EPSILON);

    let smudges = get_smudge_manager().lock().unwrap().collect_used_smudges();
    assert_eq!(smudges.len(), 1);
    assert!(smudges[0].offset.x >= -0.06 && smudges[0].offset.x <= 0.06);
    assert!(smudges[0].offset.y >= -0.03 && smudges[0].offset.y <= 0.03);

    begin_particle_heat_smudge_frame();
    assert!(
        get_smudge_manager()
            .lock()
            .unwrap()
            .collect_decal_render_items()
            .is_empty()
    );
}

#[test]
fn explicit_smudge_owner_feeds_only_the_receiving_manager() {
    crate::test_support::ensure_ambient_host();
    let receiving = Arc::new(std::sync::Mutex::new(
        crate::system::smudge::SmudgeManager::new(),
    ));
    let foreign = Arc::new(std::sync::Mutex::new(
        crate::system::smudge::SmudgeManager::new(),
    ));
    begin_particle_heat_smudge_frame_on(&receiving);
    begin_particle_heat_smudge_frame_on(&foreign);

    let mut system = smudge_named_system("SMUDjetExhaust.tga", ParticleType::Particle);
    system.push_particle(live_particle(10.0, 20.0, 30.0, 8.0, 0.4));
    assert_eq!(
        feed_system_heat_smudges_on(&system, &mut |lo, _| lo, &receiving),
        1
    );

    assert_eq!(
        receiving.lock().unwrap().collect_decal_render_items().len(),
        1
    );
    assert!(
        foreign
            .lock()
            .unwrap()
            .collect_decal_render_items()
            .is_empty()
    );
}

#[test]
fn heat_effects_off_skips_smudge_insert_and_sprites() {
    crate::test_support::ensure_ambient_host();
    let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
    let previous = game_engine::common::global_data::read().use_heat_effects;
    game_engine::common::global_data::write().use_heat_effects = false;
    begin_particle_heat_smudge_frame();

    let mut system = smudge_named_system("SMUDjetExhaust.tga", ParticleType::Smudge);
    system.push_particle(live_particle(0.0, 0.0, 5.0, 3.0, 0.8));

    let feed_count = feed_system_heat_smudges(&system, &mut |lo, _| lo);
    let empty_mesh = bake_particle_system_gpu_mesh(&system).is_empty();
    let empty_items = get_smudge_manager()
        .lock()
        .unwrap()
        .collect_decal_render_items()
        .is_empty();

    game_engine::common::global_data::write().use_heat_effects = previous;
    begin_particle_heat_smudge_frame();

    assert!(empty_mesh);
    assert_eq!(feed_count, 0);
    assert!(empty_items);
}

#[test]
fn smudge_type_without_smud_prefix_does_not_take_heat_path() {
    crate::test_support::ensure_ambient_host();
    let mut system = smudge_named_system("HeatHaze.tga", ParticleType::Smudge);
    system.push_particle(live_particle(4.0, 5.0, 6.0, 2.5, 0.55));

    assert!(system.is_using_smudge());
    assert!(!system_is_heat_smudge(&system));
    assert!(bake_particle_system_gpu_mesh(&system).is_empty());
    assert_eq!(feed_system_heat_smudges(&system, &mut |lo, _| lo), 0);
}

#[test]
fn ordinary_particle_does_not_feed_heat_smudges() {
    crate::test_support::ensure_ambient_host();
    let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
    begin_particle_heat_smudge_frame();

    let mut system = smudge_named_system("EXSmokePuff.tga", ParticleType::Particle);
    system.push_particle(live_particle(1.0, 2.0, 3.0, 1.0, 1.0));

    assert!(!system.is_using_smudge());
    assert!(!system_is_heat_smudge(&system));
    assert_eq!(feed_system_heat_smudges(&system, &mut |lo, _| lo), 0);
    assert_eq!(bake_particle_system_gpu_mesh(&system).len(), 1);
    assert!(
        get_smudge_manager()
            .lock()
            .unwrap()
            .collect_decal_render_items()
            .is_empty()
    );

    begin_particle_heat_smudge_frame();
}

#[test]
fn multiply_blend_is_dest_times_src_not_subtract_to_black() {
    crate::test_support::ensure_ambient_host();
    let blend = particle_multiply_color_blend();
    assert_eq!(blend.src_factor, wgpu::BlendFactor::Zero);
    assert_eq!(blend.dst_factor, wgpu::BlendFactor::Src);
    assert_eq!(blend.operation, wgpu::BlendOperation::Add);
    let dest = 0.8_f32;
    let src = 0.5_f32;
    let src_term = src * blend_factor_value(src, dest, blend.src_factor);
    let dest_term = dest * blend_factor_value(src, dest, blend.dst_factor);
    let out = src_term + dest_term;
    assert!((out - dest * src).abs() < 1.0e-5);
    assert!((out - 0.4).abs() < 1.0e-5);
}

fn blend_factor_value(src: f32, dest: f32, factor: wgpu::BlendFactor) -> f32 {
    match factor {
        wgpu::BlendFactor::Zero => 0.0,
        wgpu::BlendFactor::One => 1.0,
        wgpu::BlendFactor::Src => src,
        wgpu::BlendFactor::Dst => dest,
        _ => panic!("unexpected factor"),
    }
}

#[test]
fn sea_particle_capture_freezes_its_cull_and_leaves_scene_heat_rng_untouched() {
    crate::test_support::ensure_ambient_host();
    let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
    let mut manager = ParticleSystemManager::new();
    for (id, name) in [(1, "Reflection"), (2, "Main"), (3, "SMUDGE RESERVED")] {
        let mut template = ParticleSystemTemplate::new(name.into());
        template.info_mut().particle_type = ParticleType::Particle;
        template.info_mut().particle_type_name = name.into();
        template.info_mut().shader_type = ParticleShaderType::Alpha;
        template.info_mut().priority = ParticlePriorityType::AlwaysRender;
        manager
            .create_particle_system_with_id_and_random(
                &Arc::new(template),
                id,
                false,
                &mut |lo, _| lo,
            )
            .unwrap();
        let x = if id == 1 { 100. } else { 0. };
        manager
            .admit_particle(id, live_particle(x, 0., 0., 2., 0.75))
            .unwrap();
    }
    let uniforms = ParticleUniforms::default();
    manager.seed_presentation_random(72);
    manager.cull_particles_to_visible_box([100., 0., 0.], [10.; 3], 512);
    let mirror = manager.prepare_sea_particle_frame(&uniforms).unwrap();
    manager.cull_particles_to_visible_box([0.; 3], [10.; 3], 512);
    let heat_only = manager.prepare_sea_particle_frame(&uniforms).unwrap();
    let scene = manager.prepare_render_frame(&uniforms, true).unwrap();
    assert_eq!(mirror.batches.len(), 1);
    assert_eq!(mirror.batches[0].texture_name, "Reflection");
    assert_eq!(scene.batches.len(), 1);
    assert_eq!(scene.batches[0].texture_name, "Main");
    assert!(heat_only.heat_smudges().is_empty());
    assert_eq!(scene.heat_smudges().len(), 1);
    manager.seed_presentation_random(72);
    let control = manager.prepare_render_frame(&uniforms, true).unwrap();
    assert_eq!(scene.heat_smudges(), control.heat_smudges());
}

#[test]
fn prepared_particle_frame_keeps_real_manager_order_culling_and_peer_identity() {
    crate::test_support::ensure_ambient_host();
    let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
    fn owner(x: f32) -> ParticleSystemManager {
        let mut manager = ParticleSystemManager::new();
        for (id, texture) in [(19, "FirstTexture"), (3, "SecondTexture")] {
            let mut template = ParticleSystemTemplate::new(texture.into());
            template.info_mut().particle_type = ParticleType::Particle;
            template.info_mut().particle_type_name = texture.into();
            template.info_mut().shader_type = ParticleShaderType::Alpha;
            template.info_mut().priority = ParticlePriorityType::AlwaysRender;
            manager
                .create_particle_system_with_id_and_random(
                    &Arc::new(template),
                    id,
                    false,
                    &mut |lo, _| lo,
                )
                .unwrap();
            manager
                .admit_particle(id, live_particle(x, 0.0, 0.0, 2.0, 0.75))
                .unwrap();
            manager
                .admit_particle(id, live_particle(1000.0, 0.0, 0.0, 2.0, 0.75))
                .unwrap();
        }
        manager.cull_particles_to_visible_box([0.0; 3], [10.0; 3], 512);
        manager
    }
    let mut first = owner(2.0);
    let mut peer = owner(7.0);
    let uniforms = ParticleUniforms {
        particle_count: 4,
        time: 3.0,
        ..Default::default()
    };
    let frame = ParticleRenderFrame::prepare(
        &first.draw_particle_systems(),
        &uniforms,
        &mut Default::default(),
    );
    let frozen = frame.clone();
    assert_eq!(frame.uniforms, uniforms);
    assert_eq!(frame.batches.len(), 2);
    assert_eq!(frame.batches[0].texture_name, "FirstTexture");
    assert_eq!(frame.batches[1].texture_name, "SecondTexture");
    assert_eq!(frame.particles_rendered, 2);
    assert_eq!(frame.batches[0].vertices.len(), 1);
    assert_eq!(frame.batches[0].vertices[0].position, [2.0, 0.0, 0.0]);
    assert_eq!(frame.batches[0].shader_type, ParticleShaderType::Alpha);
    let other = ParticleRenderFrame::prepare(
        &peer.draw_particle_systems(),
        &uniforms,
        &mut Default::default(),
    );
    assert_eq!(other.batches[0].vertices[0].position, [7.0, 0.0, 0.0]);
    peer.destroy_particle_system(19);
    peer.update(0, 1);
    first.find_particle_system_mut(19).unwrap().particles_mut()[0].position =
        Vec3::new(9.0, 0.0, 0.0);
    first.destroy_particle_system(3);
    assert_eq!(
        frame, frozen,
        "completed vertex/shader/texture/uniform data cannot follow either live owner"
    );
    assert_eq!(
        ParticleRenderFrame::prepare(
            &first.draw_particle_systems(),
            &uniforms,
            &mut Default::default()
        )
        .batches[0]
            .vertices[0]
            .position,
        [9.0, 0.0, 0.0]
    );
}

#[test]
fn prepared_particle_frame_freezes_smud_values_before_another_preparation() {
    crate::test_support::ensure_ambient_host();
    let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
    let mut system = smudge_named_system("SMUDGE RESERVED", ParticleType::Smudge);
    system.push_particle(live_particle(4.0, 5.0, 6.0, 2.5, 0.55));
    let frame = ParticleRenderFrame::prepare(
        &[&system],
        &ParticleUniforms::default(),
        &mut Default::default(),
    );
    assert!(frame.batches.is_empty());
    assert_eq!(frame.heat_smudges().len(), 1);
    assert_eq!(frame.heat_smudges()[0].world_pos, [4.0, 5.0, 6.0]);
    assert_eq!(frame.heat_smudges()[0].size, 2.5);
    assert_eq!(frame.heat_smudges()[0].opacity, 0.55);
    let before = frame.clone();
    let empty =
        ParticleRenderFrame::prepare(&[], &ParticleUniforms::default(), &mut Default::default());
    assert!(empty.heat_smudges().is_empty());
    assert_eq!(frame, before);
}

#[cfg(not(target_arch = "wasm32"))]
fn try_headless_device() -> Option<(Arc<wgpu::Device>, Arc<wgpu::Queue>)> {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).ok()?;
    Some((Arc::new(device), Arc::new(queue)))
}

#[cfg(not(target_arch = "wasm32"))]
fn make_volumetric_test_frame(
    specs: &[(
        FieldShader,
        ParticleShaderType,
        [f32; 3],
        f32,
        [f32; 3],
        f32,
        usize,
    )],
) -> ParticleRenderFrame {
    let mut owned = Vec::with_capacity(specs.len());
    for (idx, &(style, shader, pos, size, color, alpha, count)) in specs.iter().enumerate() {
        let mut template = ParticleSystemTemplate::new(format!("vol_{idx}"));
        template.field_shader = style;
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = shader;
        info.particle_type_name = "volumetric_test".into();
        info.is_ground_aligned = false;
        info.priority = ParticlePriorityType::AlwaysRender;
        let mut system = ParticleSystem::new_with_random(
            Arc::new(template),
            idx as u32 + 1,
            false,
            &mut |lo, _| lo,
        );
        for p_idx in 0..count {
            let mut particle = Particle::new(&ParticleInfo::default(), p_idx as u32 + 1, 60);
            particle.lifetime = 100;
            particle.lifetime_left = 70;
            particle.position = Vec3::from(pos);
            particle.size = size;
            particle.color = color;
            particle.alpha = alpha;
            system.push_particle(particle);
        }
        owned.push(system);
    }
    let refs: Vec<&ParticleSystem> = owned.iter().collect();
    let uniforms = ParticleUniforms {
        view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        projection_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        source_z_up: 1,
        ..Default::default()
    };
    ParticleRenderFrame::prepare_owned(&refs, &uniforms, false, &mut |lo, _| lo)
}

#[cfg(not(target_arch = "wasm32"))]
fn make_test_targets(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::Texture) {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let color = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vol_test_color"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vol_test_depth"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    (color, depth)
}

#[cfg(not(target_arch = "wasm32"))]
fn clear_color_and_split_depth(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    color_view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
    clear_color: wgpu::Color,
    split_x_ndc: Option<f32>,
    fg_depth: f32,
    bg_depth: f32,
) {
    let shader = split_x_ndc.map(|split| {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vol_test_occluder"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    r#"
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {{
    let x = {split:.6};
    let xy = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(x, -1.0), vec2f(x, 1.0),
        vec2f(-1.0, -1.0), vec2f(x, 1.0), vec2f(-1.0, 1.0),
    );
    return vec4f(xy[i], {fg_depth:.6}, 1.0);
}}
@fragment
fn fs() -> @location(0) vec4f {{ return vec4f(0.0, 0.0, 0.0, 1.0); }}
"#
                )
                .into(),
            ),
        })
    });
    let pipeline = shader.as_ref().map(|module| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vol_test_occluder_pipeline"),
            layout: None,
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::empty(),
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("vol_test_clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear_color),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(bg_depth),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    });
    if let Some(pipeline) = pipeline.as_ref() {
        pass.set_pipeline(pipeline);
        pass.draw(0..6, 0..1);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_rgba8_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> (u32, u32, Vec<u8>) {
    let w = texture.width();
    let h = texture.height();
    let row_bytes = (w * 4).next_multiple_of(256);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("vol_test_readback"),
        size: u64::from(row_bytes * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = slice.get_mapped_range().unwrap();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let start = (y * row_bytes) as usize;
        out.extend_from_slice(&mapped[start..start + (w * 4) as usize]);
    }
    drop(mapped);
    readback.unmap();
    (w, h, out)
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn volumetric_pass_allocates_half_res_ceil_and_reuses_targets() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else {
        return;
    };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(),
        queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    )
    .unwrap();
    let frame = make_volumetric_test_frame(&[(
        FieldShader::Plume {
            motion: 1.0,
            density: 1.0,
        },
        ParticleShaderType::Alpha,
        [0.0, 0.0, 0.5],
        1.8,
        [0.8, 0.7, 0.6],
        0.7,
        1,
    )]);

    let (color, depth) = make_test_targets(&device, 65, 33);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());

    let render_once = |renderer: &mut ParticleRenderer,
                       c: &wgpu::TextureView,
                       d: &wgpu::TextureView,
                       w: u32,
                       h: u32| {
        let mut enc = device.create_command_encoder(&Default::default());
        clear_color_and_split_depth(&device, &mut enc, c, d, wgpu::Color::BLACK, None, 0.2, 0.95);
        renderer.render_soft_particles_clipped(&mut enc, c, d, &frame, [0, 0, w, h], None);
        queue.submit([enc.finish()]);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    };

    render_once(&mut renderer, &color_view, &depth_view, 65, 33);
    assert!(renderer.stats.volumetric_active);
    assert_eq!(renderer.stats.volumetric_size, (33, 17));
    assert_eq!(renderer.volumetric_target_size(), Some((33, 17)));
    assert_eq!(renderer.stats.volumetric_draws, 1);
    assert_eq!(renderer.stats.full_res_draws, 0);
    assert_eq!(renderer.volumetric.target_allocations(), 1);
    assert_eq!(renderer.volumetric.bind_group_rebuilds(), 1);
    let first_half = renderer.volumetric.targets_half_color().unwrap().clone();

    // Repeated same-size frame with same depth texture: zero allocations/rebuilds.
    render_once(&mut renderer, &color_view, &depth_view, 65, 33);
    assert_eq!(renderer.volumetric.target_allocations(), 1);
    assert_eq!(renderer.volumetric.bind_group_rebuilds(), 1);
    assert_eq!(
        renderer.volumetric.targets_half_color().unwrap(),
        &first_half
    );

    // Same-size replacement depth texture: reuses half-res targets, rebuilds bind groups only.
    let (color2, depth2) = make_test_targets(&device, 65, 33);
    render_once(
        &mut renderer,
        &color2.create_view(&Default::default()),
        &depth2.create_view(&Default::default()),
        65,
        33,
    );
    assert_eq!(renderer.volumetric.target_allocations(), 1);
    assert_eq!(renderer.volumetric.bind_group_rebuilds(), 2);
    assert_eq!(
        renderer.volumetric.targets_half_color().unwrap(),
        &first_half
    );

    // Resize triggers a single reallocation to the new half-res ceil dimensions.
    let (color3, depth3) = make_test_targets(&device, 128, 64);
    render_once(
        &mut renderer,
        &color3.create_view(&Default::default()),
        &depth3.create_view(&Default::default()),
        128,
        64,
    );
    assert_eq!(renderer.stats.volumetric_size, (64, 32));
    assert_eq!(renderer.volumetric_target_size(), Some((64, 32)));
    assert_eq!(renderer.volumetric.target_allocations(), 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sparse_volume_tiles_match_full_coverage_on_odd_targets() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else { return };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(), queue.clone(), wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    ).unwrap();
    let (w, h) = (513, 257);
    let (color, depth) = make_test_targets(&device, w, h);
    let c = color.create_view(&Default::default());
    let d = depth.create_view(&Default::default());
    let mut frame = make_volumetric_test_frame(&[(
        FieldShader::Plume { motion: 1., density: 1. }, ParticleShaderType::Alpha,
        [0., 0., 0.6], 0.18, [0.55, 0.48, 0.35], 0.95, 1,
    )]);
    let puff = frame.batches[0].vertices[0];
    frame.batches[0].vertices = [(-0.95, 0.6), (-0.34, -0.28), (-0.29, -0.22), (0.68, 0.6)]
        .map(|(x, y)| ParticleVertex {
            position: [x, y, 0.6], rotation: 0.71, size: [0.24, 0.14], ..puff
        }).to_vec();
    let mut draw = |frame: &ParticleRenderFrame| {
        let mut enc = device.create_command_encoder(&Default::default());
        clear_color_and_split_depth(&device, &mut enc, &c, &d, wgpu::Color::BLACK,
                                    Some(-0.35), 0.2, 0.9);
        renderer.render_soft_particles_clipped(&mut enc, &c, &d, frame, [3, 7, w-6, h-14], None);
        let pixels = read_rgba8_texture(&device, &queue, enc, &color).2;
        (pixels, renderer.volumetric.covered_tiles())
    };
    let (sparse, count) = draw(&frame);
    assert!(count > 0 && count < 512, "unexpected coverage of {count} / 1024 tiles");
    assert!(sparse.chunks_exact(4).filter(|rgba| rgba[0] > 5).count() > 100);

    // Force a full-screen resolve with a transparent puff. Identical colors
    // verify bilateral tap margins, blend order and rasterization at seams.
    frame.batches[0].vertices.push(ParticleVertex { size: [8.; 2], alpha: 0., ..puff });
    let (full, count) = draw(&frame);
    assert_eq!(count, 1024);
    assert_eq!(sparse.iter().zip(&full).position(|(a, b)| a != b), None);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn volumetric_bilateral_composite_prevents_bleed_over_foreground_occluder() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else {
        return;
    };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(),
        queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    )
    .unwrap();
    // Put a foreground silhouette across a volume texel in both grids.
    for (w, h, split, stride) in [(64u32, 32u32, 33, 2), (3840, 2160, 1921, 3)] {
        let (color, depth) = make_test_targets(&device, w, h);
        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());

        let split_x_ndc = (split as f32 / w as f32) * 2.0 - 1.0;
        let mut frame = make_volumetric_test_frame(&[(
            FieldShader::Plume {
                motion: 1.0,
                density: 1.0,
            },
            ParticleShaderType::Alpha,
            [0.0, 0.0, 0.6],
            1.9,
            [0.95, 0.85, 0.7],
            0.95,
            2,
        )]);

        // Keep the midpoint at z=0.6 but fit the entire 3D lobe between
        // the occluder and the background. In an identity projection the near
        // face now physically protrudes through the wall.
        frame.uniforms.projection_matrix[2][2] = 0.25;
        frame.uniforms.projection_matrix[3][2] = 0.45;

        let mut enc = device.create_command_encoder(&Default::default());
        clear_color_and_split_depth(
            &device,
            &mut enc,
            &color_view,
            &depth_view,
            wgpu::Color::BLACK,
            Some(split_x_ndc),
            0.2,
            0.9,
        );
        renderer.render_soft_particles_clipped(
            &mut enc,
            &color_view,
            &depth_view,
            &frame,
            [0, 0, w, h],
            None,
        );
        assert_eq!(renderer.stats.volumetric_size, (w.div_ceil(stride), h.div_ceil(stride)));
        let (_, _, pixels) = read_rgba8_texture(&device, &queue, enc, &color);

        // Foreground occluder must stay strictly free of smoke bleed.
        for y in 0..h {
            for x in 0..split {
                let idx = ((y * w + x) * 4) as usize;
                assert_eq!(
                    &pixels[idx..idx + 3],
                    &[0, 0, 0],
                    "smoke bled onto foreground occluder at ({x}, {y}): {:?}",
                    &pixels[idx..idx + 4]
                );
            }
        }
        // Background just past the edge must receive smoke clearly.
        let mid_y = h / 2;
        let bg_near = ((mid_y * w + split + stride - 1) * 4) as usize;
        let bg_open = ((mid_y * w + split + 3 * stride - 1) * 4) as usize;
        assert!(
            pixels[bg_open] > 20 && pixels[bg_near] > 0,
            "expected smoke on background beside edge (near {:?}, open {:?})",
            &pixels[bg_near..bg_near + 4],
            &pixels[bg_open..bg_open + 4]
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn dense_cloud_shades_receivers_below_it_along_the_sun_ray() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else { return; };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(), queue.clone(), wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    ).unwrap();
    let (color, depth) = make_test_targets(&device, 128, 128);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    let mut frame = make_volumetric_test_frame(&[(
        FieldShader::Crown, ParticleShaderType::Alpha, [0., 0., 46.],
        64., [1.; 3], 1., 1,
    )]);
    let puff = &mut frame.batches[0].vertices[0];
    puff.size = [64.; 2];
    puff.uv_rect[3] = 1.;
    // Orthographic view from above. Depth 0.5 is the ground. The two
    // probes are clear of the puff itself and 45 world units to either side.
    frame.uniforms.projection_matrix =
        Mat4::orthographic_rh(-120., 120., -120., 120., -120., 120.).to_cols_array_2d();
    let mut draw = |sun: f32, limit: f32| {
        renderer.set_particle_sun([sun, -1., 0.], [1.; 3]);
        let mut enc = device.create_command_encoder(&Default::default());
        clear_color_and_split_depth(
            &device, &mut enc, &color_view, &depth_view,
            wgpu::Color::WHITE, None, limit, limit,
        );
        renderer.render_soft_particles_clipped(
            &mut enc, &color_view, &depth_view, &frame, [0, 0, 128, 128], None,
        );
        let (_, _, pixels) = read_rgba8_texture(&device, &queue, enc, &color);
        [40, 88].map(|x| pixels[4 * (64 * 128 + x)])
    };
    let east = draw(1., 0.5);
    let west = draw(-1., 0.5);
    assert!(east[1] < 245 && east[0] == 255, "{east:?}");
    assert!(west[0] < 245 && west[1] == 255, "{west:?}");
    assert_eq!(draw(1., 0.08), [255; 2], "roof above the cloud");
    assert_eq!(draw(1., 1.), [255; 2], "empty sky");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wide_steam_foreshortens_with_pitch_and_tracks_the_map_sun() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else { return; };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(), queue.clone(), wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    ).unwrap();
    let (color, depth) = make_test_targets(&device, 128, 128);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    let mut frame = make_volumetric_test_frame(&[(
        FieldShader::Plume { motion: 1., density: 1. },
        ParticleShaderType::Alpha, [0.; 3], 1.2, [0.84; 3], 0.95, 1,
    )]);
    frame.uniforms.source_z_up = 1;
    frame.batches[0].vertices[0].size = [1.2, 0.3];
    frame.uniforms.projection_matrix[2][2] = 0.5;
    frame.uniforms.projection_matrix[3][2] = 0.5;
    let mut draw = |view: Mat4, sun: f32, floor: [f32; 4], ceiling: [f32; 4]| {
        frame.uniforms.view_matrix = view.to_cols_array_2d();
        let puff = &mut frame.batches[0].vertices[0];
        puff.contact_plane = floor;
        puff.ceiling_plane = ceiling;
        renderer.set_particle_sun([sun, -0.35, 0.], [1.; 3]);
        let mut enc = device.create_command_encoder(&Default::default());
        clear_color_and_split_depth(
            &device, &mut enc, &color_view, &depth_view,
            wgpu::Color::BLACK, None, 1., 1.,
        );
        renderer.render_soft_particles_clipped(
            &mut enc, &color_view, &depth_view, &frame, [0, 0, 128, 128], None,
        );
        let (_, _, pixels) = read_rgba8_texture(&device, &queue, enc, &color);
        pixels.chunks_exact(4).map(|p| p[0]).collect::<Vec<_>>()
    };
    let open = [0., 0., 0., 1.];
    let top = draw(Mat4::IDENTITY, 1., open, open);
    let side = draw(Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2), 1., open, open);
    let area = |pixels: &[u8]| pixels.iter().filter(|v| **v > 3).count();
    assert!(area(&side) > 40 && area(&top) > 2 * area(&side));
    let reversed = draw(Mat4::IDENTITY, -1., open, open);
    let moment = |pixels: &[u8]| pixels.iter().enumerate()
        .map(|(i, v)| ((i % 128) as i64 - 64) * i64::from(*v)).sum::<i64>();
    assert!(moment(&top) < moment(&reversed));
    // Looking along Z, the proxy center sits outside this narrow opening.
    // A slice in front of it is still visible between ground and deck.
    let floor = [0., 0., 100., 12.];
    let deck = [0., 0., -100., -3.];
    let slice = draw(Mat4::IDENTITY, 1., floor, deck);
    let energy = |pixels: &[u8]| pixels.iter().map(|v| u64::from(*v)).sum::<u64>();
    assert!(energy(&slice) > 0 && energy(&slice) < energy(&top));
    let blocked = draw(Mat4::IDENTITY, 1., [0., 0., 100., 2.], deck);
    assert_eq!(energy(&blocked), 0);
    assert_eq!(top, draw(Mat4::IDENTITY, 1., open, open));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn volume_depth_reveals_partial_columns_and_orbits_expose_different_folds() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else { return; };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(), queue.clone(), wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    ).unwrap();
    let (color, depth) = make_test_targets(&device, 128, 128);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    for (style, shader) in [
        (FieldShader::Plume { motion: 1., density: 1. }, ParticleShaderType::Alpha),
        (FieldShader::Fireball, ParticleShaderType::Additive),
    ] {
        let mut frame = make_volumetric_test_frame(&[(
            style, shader, [0.; 3], 1.35, [0.92, 0.72, 0.51], 0.95, 1,
        )]);
        frame.uniforms.projection_matrix[2][2] = 0.5;
        frame.uniforms.projection_matrix[3][2] = 0.5;
        let mut draw = |angle: f32, limit: f32| {
            frame.uniforms.view_matrix = Mat4::from_rotation_y(angle).to_cols_array_2d();
            let mut enc = device.create_command_encoder(&Default::default());
            clear_color_and_split_depth(
                &device, &mut enc, &color_view, &depth_view,
                wgpu::Color::BLACK, None, limit, limit,
            );
            renderer.render_soft_particles_clipped(
                &mut enc, &color_view, &depth_view, &frame, [0, 0, 128, 128], None,
            );
            let (_, _, pixels) = read_rgba8_texture(&device, &queue, enc, &color);
            pixels.chunks_exact(4).map(|p| p[0]).collect::<Vec<_>>()
        };
        let energy = |image: &[u8]| image.iter().map(|&v| u64::from(v)).sum::<u64>();
        assert_eq!(energy(&draw(0., 0.03)), 0, "{style:?}");
        let front = draw(0., 0.5);
        let half = energy(&front);
        // Undo the horizontal mirror caused by orbiting 180 degrees.
        // With a collapsed eye vector the two half-columns are identical.
        let mut back = draw(std::f32::consts::PI, 0.5);
        for row in back.chunks_exact_mut(128) {
            row.reverse();
        }
        let changed = front.iter().zip(back).filter(|(a, b)| a.abs_diff(*b) > 3).count();
        assert!(changed > 100, "{style:?} identical near and far folds ({changed})");
        let full = draw(0., 0.98);
        assert!(half > 0 && half < energy(&full), "{style:?} {half} / {}", energy(&full));
        let side = draw(1.2, 0.98);
        assert!(side.iter().zip(&full).filter(|(a, b)| a.abs_diff(**b) > 3).count() > 100,
            "camera-facing texture on {style:?}");
        assert_eq!(full, draw(0., 0.98), "a paused view must be repeatable");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn volumetric_overlapping_plumes_follow_bounded_beer_lambert_curve() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else {
        return;
    };
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(),
        queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    )
    .unwrap();
    let (w, h) = (64_u32, 64_u32);
    let (color, depth) = make_test_targets(&device, w, h);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());

    let mut render_stack = |count: usize| -> (u32, u8) {
        let frame = make_volumetric_test_frame(&[(
            FieldShader::Plume {
                motion: 1.0,
                density: 1.0,
            },
            ParticleShaderType::Alpha,
            [0.0, 0.0, 0.5],
            1.8,
            [0.75, 0.65, 0.55],
            0.55,
            count,
        )]);
        let mut enc = device.create_command_encoder(&Default::default());
        clear_color_and_split_depth(
            &device,
            &mut enc,
            &color_view,
            &depth_view,
            wgpu::Color::TRANSPARENT,
            None,
            0.2,
            0.95,
        );
        renderer.render_soft_particles_clipped(
            &mut enc,
            &color_view,
            &depth_view,
            &frame,
            [0, 0, w, h],
            None,
        );
        let (_, _, pixels) = read_rgba8_texture(&device, &queue, enc, &color);
        let total_red: u32 = pixels.chunks_exact(4).map(|p| u32::from(p[0])).sum();
        let peak_alpha = pixels.chunks_exact(4).map(|p| p[3]).max().unwrap_or(0);
        (total_red, peak_alpha)
    };

    let (e1, a1) = render_stack(1);
    let (e2, a2) = render_stack(2);
    let (e3, a3) = render_stack(3);
    let (e8, a8) = render_stack(8);
    assert!(e1 > 0 && a1 > 0);
    assert!(
        e2 > e1 && e3 > e2 && e8 >= e3,
        "expected monotonic stack: {e1} {e2} {e3} {e8}"
    );
    assert!(
        a2 >= a1 && a3 >= a2 && a8 >= a3 && a8 < 255,
        "alpha bounded in [0, 1): {a1} {a2} {a3} {a8}"
    );
    // Beer-Lambert accumulation must compress well below linear 3x additive growth.
    assert!(
        e3 < e1 * 3,
        "expected sublinear Beer-Lambert accumulation: e1={e1}, e3={e3}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn volumetric_disabled_and_classic_bypass_offscreen_pass() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else {
        return;
    };
    let (w, h) = (64_u32, 64_u32);
    let (color, depth) = make_test_targets(&device, w, h);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());

    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(),
        queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    )
    .unwrap();

    let classic = make_volumetric_test_frame(&[(
        FieldShader::Classic,
        ParticleShaderType::Alpha,
        [0.0, 0.0, 0.5],
        1.4,
        [0.8, 0.4, 0.2],
        0.7,
        1,
    )]);
    let mut enc_on = device.create_command_encoder(&Default::default());
    clear_color_and_split_depth(
        &device,
        &mut enc_on,
        &color_view,
        &depth_view,
        wgpu::Color::BLACK,
        None,
        0.2,
        0.95,
    );
    renderer.render_soft_particles_clipped(
        &mut enc_on,
        &color_view,
        &depth_view,
        &classic,
        [0, 0, w, h],
        None,
    );
    assert!(!renderer.stats.volumetric_active);
    assert_eq!(renderer.stats.volumetric_draws, 0);
    assert_eq!(renderer.stats.full_res_draws, 1);
    assert_eq!(renderer.volumetric_target_size(), None);
    assert_eq!(renderer.volumetric.target_allocations(), 0);
    let (_, _, classic_on) = read_rgba8_texture(&device, &queue, enc_on, &color);

    renderer.set_volumetric_half_res(false);
    assert!(!renderer.volumetric_half_res());
    let mut enc_off = device.create_command_encoder(&Default::default());
    clear_color_and_split_depth(
        &device,
        &mut enc_off,
        &color_view,
        &depth_view,
        wgpu::Color::BLACK,
        None,
        0.2,
        0.95,
    );
    renderer.render_soft_particles_clipped(
        &mut enc_off,
        &color_view,
        &depth_view,
        &classic,
        [0, 0, w, h],
        None,
    );
    let (_, _, classic_off) = read_rgba8_texture(&device, &queue, enc_off, &color);
    assert_eq!(
        classic_on, classic_off,
        "Classic output must be byte-identical"
    );

    // Enhanced volumetric batch also bypasses offscreen pass when disabled.
    let plume = make_volumetric_test_frame(&[(
        FieldShader::Plume {
            motion: 1.0,
            density: 1.0,
        },
        ParticleShaderType::Alpha,
        [0.0, 0.0, 0.5],
        1.4,
        [0.8, 0.7, 0.6],
        0.7,
        1,
    )]);
    let mut enc_plume = device.create_command_encoder(&Default::default());
    clear_color_and_split_depth(
        &device,
        &mut enc_plume,
        &color_view,
        &depth_view,
        wgpu::Color::BLACK,
        None,
        0.2,
        0.95,
    );
    renderer.render_soft_particles_clipped(
        &mut enc_plume,
        &color_view,
        &depth_view,
        &plume,
        [0, 0, w, h],
        None,
    );
    queue.submit([enc_plume.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(!renderer.stats.volumetric_active);
    assert_eq!(renderer.stats.volumetric_draws, 0);
    assert_eq!(renderer.stats.full_res_draws, 1);
    assert_eq!(renderer.volumetric_target_size(), None);
    assert_eq!(renderer.volumetric.target_allocations(), 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn volumetric_quiet_frames_skip_pass_and_mixed_frames_split_draws() {
    crate::test_support::ensure_ambient_host();
    let Some((device, queue)) = try_headless_device() else {
        return;
    };
    let (w, h) = (64_u32, 64_u32);
    let (color, depth) = make_test_targets(&device, w, h);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    let mut renderer = ParticleRenderer::new_with_depth_format(
        device.clone(),
        queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    )
    .unwrap();

    let empty = make_volumetric_test_frame(&[]);
    let mut enc = device.create_command_encoder(&Default::default());
    clear_color_and_split_depth(
        &device,
        &mut enc,
        &color_view,
        &depth_view,
        wgpu::Color::BLACK,
        None,
        0.2,
        0.95,
    );
    renderer.render_soft_particles_clipped(
        &mut enc,
        &color_view,
        &depth_view,
        &empty,
        [0, 0, w, h],
        None,
    );
    queue.submit([enc.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(!renderer.stats.volumetric_active);
    assert_eq!(renderer.stats.volumetric_draws, 0);
    assert_eq!(renderer.stats.full_res_draws, 0);
    assert_eq!(renderer.volumetric.target_allocations(), 0);

    let sharp_only = make_volumetric_test_frame(&[
        (
            FieldShader::Spark {
                motion: 1.0,
                density: 1.0,
            },
            ParticleShaderType::Additive,
            [0.0, 0.0, 0.5],
            0.5,
            [1.0, 0.8, 0.3],
            1.0,
            1,
        ),
        (
            FieldShader::Grit {
                motion: 1.0,
                density: 1.0,
            },
            ParticleShaderType::Alpha,
            [0.1, 0.0, 0.5],
            0.5,
            [0.5, 0.4, 0.3],
            1.0,
            1,
        ),
    ]);
    let mut enc = device.create_command_encoder(&Default::default());
    clear_color_and_split_depth(
        &device,
        &mut enc,
        &color_view,
        &depth_view,
        wgpu::Color::BLACK,
        None,
        0.2,
        0.95,
    );
    renderer.render_soft_particles_clipped(
        &mut enc,
        &color_view,
        &depth_view,
        &sharp_only,
        [0, 0, w, h],
        None,
    );
    queue.submit([enc.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(!renderer.stats.volumetric_active);
    assert_eq!(renderer.stats.volumetric_draws, 0);
    assert_eq!(renderer.stats.full_res_draws, 2);
    assert_eq!(renderer.volumetric.target_allocations(), 0);

    let mixed = make_volumetric_test_frame(&[
        (
            FieldShader::Plume {
                motion: 1.0,
                density: 1.0,
            },
            ParticleShaderType::Alpha,
            [0.0, 0.0, 0.5],
            1.4,
            [0.7, 0.6, 0.5],
            0.7,
            1,
        ),
        (
            FieldShader::Fireball,
            ParticleShaderType::Additive,
            [0.0, 0.0, 0.45],
            1.2,
            [1.0, 0.6, 0.2],
            0.8,
            1,
        ),
        (
            FieldShader::Spark {
                motion: 1.0,
                density: 1.0,
            },
            ParticleShaderType::Additive,
            [0.0, 0.0, 0.4],
            0.5,
            [1.0, 0.9, 0.5],
            1.0,
            1,
        ),
    ]);
    let mut enc = device.create_command_encoder(&Default::default());
    clear_color_and_split_depth(
        &device,
        &mut enc,
        &color_view,
        &depth_view,
        wgpu::Color::BLACK,
        None,
        0.2,
        0.95,
    );
    renderer.render_soft_particles_clipped(
        &mut enc,
        &color_view,
        &depth_view,
        &mixed,
        [0, 0, w, h],
        None,
    );
    queue.submit([enc.finish()]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(renderer.stats.volumetric_active);
    assert_eq!(renderer.stats.volumetric_size, (32, 32));
    assert_eq!(renderer.stats.volumetric_draws, 2);
    assert_eq!(renderer.stats.full_res_draws, 1);
    assert_eq!(renderer.stats.batches_rendered, 3);
    assert_eq!(renderer.volumetric.target_allocations(), 1);
}
