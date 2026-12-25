//! FXList ParticleSystemFXNugget apply + ParticleSystemManager LOD spawn.
//!
//! Drives shipped `FXNugget::do_fx_pos` and `ParticleSystemManager::create_particle_system`.

use game_client_rust::effects::fxlist_integration::{FXContext, FXNugget, ParticleSystemFXNugget};
use game_client_rust::effects::particle_manager::{
    GameClientRandomVariable, ParticlePriorityType, ParticleSystemManager,
};
use game_client_rust::effects::particle_presets;
use glam::{Mat3, Vec3};

#[test]
fn fxlist_particle_nugget_trait_apply_spawns_and_honors_delay_and_orient() {
    let mut manager = ParticleSystemManager::new();
    let preset = particle_presets::get_preset_by_name("Fire").expect("Fire preset");
    manager.register_template(preset);

    let mut nugget = ParticleSystemFXNugget::new("Fire".to_string());
    nugget.delay = GameClientRandomVariable::new(1000.0, 1000.0);
    nugget.orient_to_object = true;
    let mtx = Mat3::from_cols_array(&[0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);

    let mut ctx = FXContext {
        particle_manager: &mut manager,
        ray_effect_manager: None,
        decal_manager: None,
        bone_query: None,
        current_frame: 0,
        local_player_index: 0,
        shroud_visibility: None,
        tracer_ray_stores: None,
        client_random: &mut Default::default(),
    };
    FXNugget::do_fx_pos(
        &nugget,
        Vec3::new(10.0, 20.0, 30.0),
        Some(&mtx),
        0.0,
        None,
        0.0,
        &mut ctx,
    );

    assert_eq!(
        manager.active_system_count(),
        1,
        "FXList particle nugget must spawn via trait do_fx_pos"
    );
    let system = manager.all_particle_systems().next().expect("spawned");
    assert_eq!(
        system.initial_delay_left(),
        30,
        "1000ms delay → 30 logic frames (ceil(msec*30/1000))"
    );
    assert_eq!(
        system.local_transform(),
        mtx,
        "orient_to_object copies caller matrix"
    );
}

/// The actual receiving GameLOD owner, including its per-particle skip state.
fn particle_lod(
    minimum: game_engine::common::ini::ParticlePriorityType,
    skip_minimum: game_engine::common::ini::ParticlePriorityType,
) -> game_engine::common::ini::GameLODManager {
    use game_engine::common::ini::{DynamicGameLODLevel, GameLODManager};
    let mut lod = GameLODManager::new();
    let config = &mut lod.dynamic_game_lod_info[DynamicGameLODLevel::Low.to_index().unwrap()];
    config.min_dynamic_particle_priority = minimum;
    config.min_dynamic_particle_skip_priority = skip_minimum;
    config.dynamic_particle_skip_mask = 0;
    assert!(lod.set_dynamic_lod_level(DynamicGameLODLevel::Low));
    lod
}

/// Run `f` with the receiving world's terrain visual published, matching the
/// production route used by `W3DGameClient::addScorch`.
fn with_published_terrain_visual<R>(f: impl FnOnce() -> R) -> R {
    use game_client_rust::terrain::terrain_visual::init_terrain_visual;
    use gamelogic::system::engine_stores::{new_world_services, with_world_services};

    let world = new_world_services();
    with_world_services(&world, || {
        init_terrain_visual().expect("publish receiving terrain visual");
        f()
    })
}

struct AllPlayersActive;
impl game_engine::common::audio::game_audio::AudioLocalityResolver for AllPlayersActive {
    fn get_local_player_index(&self) -> Option<i32> {
        Some(0)
    }
    fn is_player_active(&self, _: i32) -> bool {
        true
    }
    fn player_exists(&self, _: i32) -> bool {
        true
    }
    fn has_default_team(&self, _: i32) -> bool {
        true
    }
    fn get_relationship_to_local_team(
        &self,
        _: i32,
        _: i32,
    ) -> game_engine::common::audio::game_audio::AudioLocalityRelationship {
        game_engine::common::audio::game_audio::AudioLocalityRelationship::Allies
    }
}

/// Run one authored FXList through the receiving-owner execution path used by
/// the live client. This avoids the ownerless compatibility singletons whose
/// `cfg(test)` state is not compiled into dependency crates.
fn with_owned_fx_execution<R>(
    catalog: &game_client_rust::fx_list::FXListStore,
    rules: &game_engine::common::global_data::GlobalData,
    view: &mut game_client_rust::display::view::View,
    lights: &mut game_client_rust::fx_list::DisplayLightScene,
    f: impl FnOnce(&mut game_client_rust::fx_list::FxExecution<'_>) -> R,
) -> R {
    use game_engine::common::audio::AudioInstance;
    use game_engine::common::audio::game_audio::AudioManager;
    use game_engine::common::random_value::RandomState;

    let mut particles = ParticleSystemManager::new();
    let mut audio = AudioManager::new();
    let mut logic_random = RandomState::default();
    let mut audio_random = RandomState::default();
    let mut client_random = RandomState::default();
    let mut scorches = game_client_rust::terrain::scorch_mesh::TerrainScorchBuffer::new();
    let mut ground_height = |_| Some(0.0);
    let audio_instance = AudioInstance::default();
    let mut fx = game_client_rust::fx_list::FxExecution {
        catalog,
        particles: &mut particles,
        audio: &mut audio,
        audio_instance: &audio_instance,
        audio_locality: &AllPlayersActive,
        logic_random: &mut logic_random,
        audio_random: &mut audio_random,
        client_random: &mut client_random,
        ground_height: &mut ground_height,
        view,
        rules,
        scorches: &mut scorches,
        lights,
        drawables: None,
        frame: 0,
    };
    f(&mut fx)
}

#[test]
fn terrain_scorch_add_dedups_and_drops_oldest_like_cpp() {
    use game_client_rust::terrain::scorch_mesh::{MAX_SCORCH_MARKS, TerrainScorchBuffer};

    let mut buf = TerrainScorchBuffer::new();
    assert!(buf.add_scorch([100.0, 200.0, 0.0], 20.0, 1));
    assert!(
        !buf.add_scorch([101.0, 201.0, 0.0], 20.0, 1),
        "abs(dx)<radius/4 and same type/radius is a C++ duplicate"
    );
    assert!(
        buf.add_scorch([100.0, 200.0, 0.0], 20.0, 2),
        "different type is not a duplicate"
    );
    assert_eq!(buf.len(), 2);

    buf.clear();
    for i in 0..MAX_SCORCH_MARKS {
        assert!(buf.add_scorch([i as f32 * 1000.0, 0.0, 0.0], 10.0, 0));
    }
    assert_eq!(buf.len(), MAX_SCORCH_MARKS);
    assert!(buf.add_scorch([999_000.0, 0.0, 0.0], 10.0, 0));
    assert_eq!(buf.len(), MAX_SCORCH_MARKS);
    assert_eq!(buf.marks()[0].location[0], 1000.0);
    assert_eq!(buf.marks()[MAX_SCORCH_MARKS - 1].location[0], 999_000.0);
}

#[test]
fn fxlist_terrain_scorch_nugget_calls_add_scorch_with_type_and_radius() {
    use game_client_rust::effects::fxlist_integration::{
        FXContext, FXNugget, ScorchType, TerrainScorchFXNugget,
    };
    use game_client_rust::terrain::scorch_mesh::terrain_scorch_marks;

    with_published_terrain_visual(|| {
        let nugget = TerrainScorchFXNugget {
            scorch_type: ScorchType::Scorch3,
            radius: 25.0,
        };
        let mut manager = ParticleSystemManager::new();
        let mut ctx = FXContext {
            particle_manager: &mut manager,
            ray_effect_manager: None,
            decal_manager: None,
            bone_query: None,
            current_frame: 12,
            local_player_index: 0,
            shroud_visibility: None,
            tracer_ray_stores: None,
            client_random: &mut Default::default(),
        };
        FXNugget::do_fx_pos(
            &nugget,
            Vec3::new(40.0, 50.0, 6.0),
            None,
            0.0,
            None,
            0.0,
            &mut ctx,
        );
        let marks = terrain_scorch_marks();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].location, [40.0, 50.0, 6.0]);
        assert_eq!(marks[0].radius, 25.0);
        assert_eq!(marks[0].scorch_type, 2);
    });
}

#[test]
fn fxlist_tracer_nugget_sets_parms_transform_and_ceil_expiration() {
    use game_client_rust::effects::TracerRayEffectStores;
    use game_client_rust::effects::fxlist_integration::{FXContext, FXNugget, TracerFXNugget};
    use game_client_rust::effects::tracer_fx::{
        bake_tracer_gpu_mesh, build_tracer_transform, tracer_distance, tracer_expiration_frames,
    };
    use glam::Vec3;

    let effect_stores = TracerRayEffectStores::default();
    let mut nugget = TracerFXNugget::new("GenericTracer".to_string());
    nugget.speed = 10.0;
    nugget.length = 10.0;
    nugget.width = 2.0;
    nugget.color = [0.9, 0.2, 0.1];
    nugget.decay_at = 0.5;
    nugget.probability = 1.0;

    let primary = Vec3::new(0.0, 0.0, 0.0);
    let secondary = Vec3::new(100.0, 0.0, 0.0);
    let mut manager = ParticleSystemManager::new();
    let mut ctx = FXContext {
        particle_manager: &mut manager,
        ray_effect_manager: None,
        decal_manager: None,
        bone_query: None,
        current_frame: 30,
        local_player_index: 0,
        shroud_visibility: None,
        tracer_ray_stores: Some(&effect_stores),
        client_random: &mut Default::default(),
    };
    FXNugget::do_fx_pos(&nugget, primary, None, 0.0, Some(secondary), 0.0, &mut ctx);

    let tracers = effect_stores.lock_tracers().live_tracers();
    assert_eq!(tracers.len(), 1);
    let tracer = &tracers[0];
    assert_eq!(tracer.tracer_name, "GenericTracer");
    assert_eq!(tracer.speed, 10.0);
    assert_eq!(tracer.length, 10.0);
    assert_eq!(tracer.width, 2.0);
    assert_eq!(tracer.color, [0.9, 0.2, 0.1]);
    assert_eq!(tracer.opacity, 1.0);
    assert!((tracer.dir[0] - 1.0).abs() < 1e-5);
    assert!(tracer.dir[1].abs() < 1e-5);
    assert!(tracer.dir[2].abs() < 1e-5);

    let dist = tracer_distance([0.0, 0.0, 0.0], [100.0, 0.0, 0.0]);
    let frames = tracer_expiration_frames(dist - 10.0, 10.0, 0.5);
    assert_eq!(frames, 5, "ceil((90/10)*0.5) = ceil(4.5) = 5");
    assert_eq!(tracer.expire_frame, 30 + frames);

    let xform = build_tracer_transform(tracer.pos, tracer.dir);
    let x_axis = xform.transform_vector3(Vec3::X);
    assert!((x_axis - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-4);
    let origin = xform.transform_point3(Vec3::ZERO);
    assert!((origin - Vec3::from(tracer.pos)).length() < 1e-4);

    let mesh = bake_tracer_gpu_mesh(tracer, 0);
    assert_eq!(mesh.vertices.len(), 4);
    assert_eq!(mesh.indices, vec![0, 1, 2, 0, 2, 3]);
    assert_eq!(mesh.vertices[0].color[3], 1.0);

    effect_stores.lock_tracers().update(30);
    let after = effect_stores.lock_tracers().live_tracers();
    assert_eq!(after.len(), 1);
    assert!((after[0].pos[0] - 10.0).abs() < 1e-4);
    assert!((after[0].opacity - 0.8).abs() < 1e-4, "1.0 - 1.0/5 = 0.8");

    effect_stores.lock_tracers().update(35);
    assert!(
        effect_stores.lock_tracers().live_tracers().is_empty(),
        "drawable expires at spawn+ceil frames"
    );
}

#[test]
fn fxlist_ray_effect_nugget_creates_midpoint_template_entry() {
    use game_client_rust::effects::TracerRayEffectStores;
    use game_client_rust::effects::fxlist_integration::{FXContext, FXNugget, RayEffectFXNugget};
    use game_client_rust::effects::ray_effect_system::{
        MAX_RAY_EFFECTS, bake_ray_effect_gpu_endpoints, create_ray_effect_by_template_in_state,
        ray_effect_midpoint,
    };

    let effect_stores = TracerRayEffectStores::default();
    let mut nugget = RayEffectFXNugget::new("GenericLaser".to_string());
    nugget.primary_offset = Vec3::new(1.0, 2.0, 3.0);
    nugget.secondary_offset = Vec3::new(-1.0, 0.0, 1.0);

    let mut manager = ParticleSystemManager::new();
    let mut ctx = FXContext {
        particle_manager: &mut manager,
        ray_effect_manager: None,
        decal_manager: None,
        bone_query: None,
        current_frame: 0,
        local_player_index: 0,
        shroud_visibility: None,
        tracer_ray_stores: Some(&effect_stores),
        client_random: &mut Default::default(),
    };
    FXNugget::do_fx_pos(
        &nugget,
        Vec3::new(10.0, 20.0, 30.0),
        None,
        0.0,
        Some(Vec3::new(50.0, 60.0, 70.0)),
        0.0,
        &mut ctx,
    );

    let rays = effect_stores.lock_rays().live_effects();
    assert_eq!(rays.len(), 1);
    let start = [11.0, 22.0, 33.0];
    let end = [49.0, 60.0, 71.0];
    assert_eq!(rays[0].template_name, "GenericLaser");
    assert_eq!(rays[0].start, start);
    assert_eq!(rays[0].end, end);
    assert_eq!(rays[0].midpoint, ray_effect_midpoint(start, end));
    let (b_start, b_mid, b_end) = bake_ray_effect_gpu_endpoints(&rays[0]);
    assert_eq!(b_start, start);
    assert_eq!(b_end, end);
    assert_eq!(b_mid, rays[0].midpoint);

    assert!(
        create_ray_effect_by_template_in_state(&mut effect_stores.lock_rays(), start, end, "")
            .is_none()
    );

    effect_stores.clear();
    for i in 0..MAX_RAY_EFFECTS {
        assert!(
            create_ray_effect_by_template_in_state(
                &mut effect_stores.lock_rays(),
                [i as f32, 0.0, 0.0],
                [i as f32, 1.0, 0.0],
                "Laser"
            )
            .is_some()
        );
    }
    assert!(
        create_ray_effect_by_template_in_state(
            &mut effect_stores.lock_rays(),
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            "Laser"
        )
        .is_none(),
        "C++ MAX_RAY_EFFECTS=128 rejects overflow"
    );
    effect_stores.clear();
}

#[test]
fn fxlist_ray_effect_expires_after_max_intensity_plus_fade() {
    use game_client_rust::effects::TracerRayEffectStores;
    use game_client_rust::effects::ray_effect_system::{
        create_ray_effect_by_template_in_state, update_ray_effects_in_state,
    };

    let effect_stores = TracerRayEffectStores::default();
    update_ray_effects_in_state(&mut effect_stores.lock_rays(), 10);
    let ray = create_ray_effect_by_template_in_state(
        &mut effect_stores.lock_rays(),
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        "GenericLaser",
    )
    .expect("template present");
    assert_eq!(effect_stores.lock_rays().live_effects().len(), 1);
    assert!((ray.width_scalar - 1.0).abs() < 1e-5);
    assert!(ray.expire_frame > ray.created_frame);

    update_ray_effects_in_state(&mut effect_stores.lock_rays(), ray.fade_start_frame);
    assert_eq!(effect_stores.lock_rays().live_effects().len(), 1);

    update_ray_effects_in_state(&mut effect_stores.lock_rays(), ray.expire_frame);
    assert!(
        effect_stores.lock_rays().live_effects().is_empty(),
        "FXList RayEffect must expire after MaxIntensityLifetime+FadeLifetime"
    );
}
