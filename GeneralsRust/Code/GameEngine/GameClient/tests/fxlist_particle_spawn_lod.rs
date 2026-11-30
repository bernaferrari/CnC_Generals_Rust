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

#[test]
fn fxlist_light_pulse_nugget_creates_display_pulse() {
    let _services = game_engine::common::common_services::CommonServicesScope::new();
    let mut catalog = game_client_rust::fx_list::FXListStore::new();
    catalog
        .apply_source(
            "FXList FX_OwnedLightPulse\n LightPulse\n Color = R:204 G:25 B:0\n Radius = 60\n IncreaseTime = 133\n DecreaseTime = 400\n End\nEnd\n",
        )
        .expect("authored light-pulse FXList parses");

    let rules = game_engine::common::global_data::GlobalData::default();
    let mut view = game_client_rust::display::view::View::new();
    let mut lights = game_client_rust::fx_list::DisplayLightScene::default();
    with_owned_fx_execution(&catalog, &rules, &mut view, &mut lights, |fx| {
        fx.execute_named(
            "FX_OwnedLightPulse",
            &game_client_rust::fx_list::FxInvocation::at_position(
                Some(generals_game_domain::primitives::Coord3D::new(
                    1.0, 2.0, 3.0,
                )),
                None,
                0.0,
                None,
                0.0,
                true,
            ),
        )
        .expect("light-pulse FX executes");
    });

    let pulses = lights.drain_pulses();
    assert_eq!(pulses.len(), 1);
    assert_eq!(pulses[0].inner_radius, 1.0);
    assert_eq!(pulses[0].outer_radius, 60.0);
    assert_eq!(pulses[0].pos, [1.0, 2.0, 3.0]);
    assert_eq!(pulses[0].color, [204.0 / 255.0, 25.0 / 255.0, 0.0]);
    assert_eq!(pulses[0].increase_frames, 4);
    assert_eq!(pulses[0].decay_frames, 12);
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
fn particle_manager_create_respects_lod_priority_floor() {
    let _services = game_engine::common::common_services::CommonServicesScope::new();
    let mut manager = ParticleSystemManager::new();
    let preset = particle_presets::get_preset_by_name("Fire").expect("Fire preset");
    assert_eq!(preset.info().priority, ParticlePriorityType::Constant);
    manager.register_template(preset);

    manager.set_fallback_particle_limits(2500, 500);
    use game_engine::common::ini::ParticlePriorityType as LodPriority;
    let mut lod = particle_lod(LodPriority::Critical, LodPriority::AlwaysRender);

    let fire = manager.find_template("Fire").expect("Fire template");
    // C++ createParticleSystem always instantiates; LOD skips createParticle.
    let id = manager
        .create_particle_system(&fire, false)
        .expect("system must exist even when LOD floor is Critical");
    assert_eq!(manager.active_system_count(), 1);

    {
        let system = manager.find_particle_system_mut(id).expect("active");
        system.trigger();
    }
    manager.update_with_lod(0, 1, &mut lod);
    assert_eq!(
        manager.find_particle_system(id).unwrap().particle_count(),
        0,
        "Constant < Critical must skip individual particles"
    );

    lod = particle_lod(LodPriority::WeaponExplosion, LodPriority::Critical);
    {
        let system = manager.find_particle_system_mut(id).expect("active");
        system.trigger();
    }
    manager.update_with_lod(0, 2, &mut lod);
    assert!(
        manager.find_particle_system(id).unwrap().particle_count() > 0,
        "Fire particles spawn when LOD floor is WeaponExplosion"
    );
}

#[test]
fn finite_lifetime_last_burst_survives_same_tick_create_particle_commit() {
    let _services = game_engine::common::common_services::CommonServicesScope::new();
    use game_client_rust::effects::particle_manager::{
        GameClientRandomVariable, ParticleSystemTemplate,
    };
    use std::sync::Arc;

    let mut manager = ParticleSystemManager::new();
    manager.set_fallback_particle_limits(2500, 500);

    let mut template = ParticleSystemTemplate::new("FiniteBurst".to_string());
    {
        let info = template.info_mut();
        info.priority = ParticlePriorityType::Constant;
        info.system_lifetime = 1;
        info.lifetime = GameClientRandomVariable::new(5.0, 5.0);
        info.burst_count = GameClientRandomVariable::new(3.0, 3.0);
        info.burst_delay = GameClientRandomVariable::new(0.0, 0.0);
        info.initial_delay = GameClientRandomVariable::new(0.0, 0.0);
        info.is_one_shot = false;
        // C++ removes alpha-zero particles during the same update. This
        // lifetime fixture authors visible particles so it observes retirement.
        for key in &mut info.alpha_keys[..2] {
            key.min_value = 1.0;
            key.max_value = 1.0;
        }
        info.alpha_keys[1].frame = 100;
    }
    let template = Arc::new(template);
    manager.register_template(template.clone());

    let id = manager
        .create_particle_system(&template, false)
        .expect("finite-lifetime system must instantiate");
    {
        let system = manager.find_particle_system_mut(id).expect("active");
        system.trigger();
    }

    manager.update(0, 1);
    let first = manager
        .find_particle_system(id)
        .expect("C++ keeps system until last burst particles die");
    assert!(
        first.particle_count() >= 3,
        "lifetime=1 last burst must commit before remove; got {}",
        first.particle_count()
    );

    manager.update(0, 2);
    assert!(
        manager.find_particle_system(id).is_some(),
        "particles with lifetime 5 still keep the system on the next tick"
    );
}

#[test]
fn particle_gpu_mesh_bake_matches_live_particle_positions() {
    let _services = game_engine::common::common_services::CommonServicesScope::new();
    use game_client_rust::effects::bake_particle_system_gpu_mesh;

    let mut manager = ParticleSystemManager::new();
    let preset = particle_presets::get_preset_by_name("Fire").expect("Fire preset");
    manager.register_template(preset);
    manager.set_fallback_particle_limits(2500, 500);
    let fire = manager.find_template("Fire").expect("Fire template");
    let id = manager.create_particle_system(&fire, false).unwrap();
    {
        let system = manager.find_particle_system_mut(id).unwrap();
        system.set_position(Vec3::new(12.0, 4.0, -3.0));
        system.trigger();
    }
    manager.update(0, 1);
    let system = manager.find_particle_system(id).unwrap();
    let mesh = bake_particle_system_gpu_mesh(system);
    assert_eq!(mesh.len(), system.particle_count());
    assert!(!mesh.is_empty());
    let live: Vec<_> = system.particles().iter().collect();
    for (vertex, particle) in mesh.iter().zip(live.iter()) {
        assert_eq!(
            vertex.position,
            [
                particle.position.x,
                particle.position.y,
                particle.position.z
            ]
        );
        assert_eq!(vertex.size, [particle.size, particle.size]);
        assert_eq!(vertex.rotation, particle.angle_z);
        assert_eq!(vertex.alpha, particle.alpha);
    }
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
fn terrain_scorch_gpu_bake_drapes_height_and_type_uv() {
    use game_client_rust::terrain::height_map::HeightMap;
    use game_client_rust::terrain::scorch_mesh::{
        SCORCH_FLOAT_AMOUNT, SCORCH_PER_ROW, add_terrain_scorch, bake_terrain_scorch_gpu_mesh,
    };
    use generals_sim::terrain::MAP_XY_FACTOR;

    with_published_terrain_visual(|| {
        let mut height = HeightMap::new(16, 16, 80.0, MAP_XY_FACTOR);
        height.set_height_at_index(5, 5, 1.0);
        let loc = [5.0 * MAP_XY_FACTOR, 5.0 * MAP_XY_FACTOR, 0.0];
        assert!(add_terrain_scorch(loc, 20.0, 4));
        let mesh = bake_terrain_scorch_gpu_mesh(&height, 0xFF112233);
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.indices.len() % 6, 0);
        assert!(!mesh.indices.is_empty());

        let center = mesh
            .vertices
            .iter()
            .find(|v| (v.x - loc[0]).abs() < 0.01 && (v.y - loc[1]).abs() < 0.01)
            .expect("grid sample at scorch center");
        let expected_z = SCORCH_FLOAT_AMOUNT + height.world_height_at_index(5, 5);
        assert!(
            (center.z - expected_z).abs() < 0.001,
            "z {} vs expected {}",
            center.z,
            expected_z
        );
        assert_eq!(center.diffuse, 0xFF112233);

        let u_offset = (4 % SCORCH_PER_ROW) as f32 * 1.5;
        let v_offset = (4 / SCORCH_PER_ROW) as f32 * 1.5;
        let expected_u = (u_offset + 0.5) / (SCORCH_PER_ROW as f32 + 1.0);
        let expected_v = (v_offset + 0.5) / (SCORCH_PER_ROW as f32 + 1.0);
        assert!((center.u1 - expected_u).abs() < 0.001);
        assert!((center.v1 - expected_v).abs() < 0.001);
    });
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
fn fxlist_terrain_scorch_nugget_does_not_invent_decal_quad() {
    use game_client_rust::effects::decals::DecalManager;
    use game_client_rust::effects::fxlist_integration::{
        FXContext, FXNugget, ScorchType, TerrainScorchFXNugget,
    };
    use game_client_rust::terrain::scorch_mesh::terrain_scorch_marks;

    with_published_terrain_visual(|| {
        let nugget = TerrainScorchFXNugget {
            scorch_type: ScorchType::Scorch1,
            radius: 12.0,
        };
        let mut manager = ParticleSystemManager::new();
        let mut decals = DecalManager::new();
        let mut ctx = FXContext {
            particle_manager: &mut manager,
            ray_effect_manager: None,
            decal_manager: Some(&mut decals),
            bone_query: None,
            current_frame: 1,
            local_player_index: 0,
            shroud_visibility: None,
            tracer_ray_stores: None,
            client_random: &mut Default::default(),
        };
        FXNugget::do_fx_pos(
            &nugget,
            Vec3::new(8.0, 9.0, 1.0),
            None,
            0.0,
            None,
            0.0,
            &mut ctx,
        );
        assert_eq!(terrain_scorch_marks().len(), 1);
        assert_eq!(
            decals.active_decal_count(),
            0,
            "C++ TerrainScorchFXNugget never creates a timed decal quad"
        );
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
fn fxlist_view_shake_nugget_uses_tactical_view_cpp_falloff() {
    let _services = game_engine::common::common_services::CommonServicesScope::new();
    let mut catalog = game_client_rust::fx_list::FXListStore::new();
    catalog
        .apply_source("FXList FX_OwnedViewShake\n ViewShake\n Type = SUBTLE\n End\nEnd\n")
        .expect("authored view-shake FXList parses");

    let rules = game_engine::common::global_data::GlobalData::default();
    let mut view = game_client_rust::display::view::View::new();
    view.set_position(&game_client_rust::display::view::Point3::new(0.0, 0.0, 0.0));
    let mut lights = game_client_rust::fx_list::DisplayLightScene::default();
    let shake_at = |fx: &mut game_client_rust::fx_list::FxExecution<'_>, x: f32| {
        fx.execute_named(
            "FX_OwnedViewShake",
            &game_client_rust::fx_list::FxInvocation::at_position(
                Some(generals_game_domain::primitives::Coord3D::new(x, 0.0, 0.0)),
                None,
                0.0,
                None,
                0.0,
                true,
            ),
        )
        .expect("view-shake FX executes");
    };

    with_owned_fx_execution(&catalog, &rules, &mut view, &mut lights, |fx| {
        shake_at(fx, 75.0);
    });
    let expected = rules.shake_subtle_intensity * (1.0 - 75.0 / rules.max_shake_range);
    assert!(
        (view.camera_shake_intensity() - expected).abs() < 1e-4,
        "got {} expected {expected}",
        view.camera_shake_intensity()
    );

    view.reset_camera_shake();
    with_owned_fx_execution(&catalog, &rules, &mut view, &mut lights, |fx| {
        shake_at(fx, rules.max_shake_range + 10.0);
    });
    assert_eq!(
        view.camera_shake_intensity(),
        0.0,
        "beyond maxShakeRange is a no-op"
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
