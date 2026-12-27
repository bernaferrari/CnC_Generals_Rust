use super::*;

#[test]
#[ignore = "requires native WGPU; run explicit isolated strict-backend acceptance"]
fn actual_view_backend_uses_current_dirty_source_and_rejects_peer_or_unobserved_client_replacement()
{
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
        // One guard for these reads: separate lock() temporaries in one call
        // keep the first guard until the statement ends (non-reentrant Mutex).
        let (device, queue, color_format, depth_format) = {
            let engine = engine.lock();
            (
                engine.device(),
                engine.queue(),
                engine.color_format(),
                engine.depth_format(),
            )
        };
        let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format)
            .unwrap();
    for (name, x) in [("CameraModel", 0.), ("MovingModel", 10.)] {
        graphics.cache_model(
            crate::assets::mesh_asset_resolve::canonical_model_key(name),
            model(name, x),
        );
    }
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut world = GameLogic::new();
    admit(&mut world, 3.);
    let initial = frame_source(&mut world);
    sync(&mut client, &mut pipeline, &mut graphics, &initial);
    let current = world.current_native_slave_source(ID, 0).unwrap();
    assert_eq!(
        pose(sample(&mut client, &mut pipeline, &mut graphics, &current))
            .w_axis
            .truncate(),
        Vec3::new(3., 5., 7.)
    );
    // No display sync or new PresentationFrame is allowed between these host
    // setters and the actual script-time dirty/bone observation.
    let (object, fixture_partition_object) = world.host_object_and_partition_mut(ID).unwrap();
    object.set_position_with_partition_owner(
        Vec3::new(43., 17., 29.),
        0,
        &mut Default::default(),
        fixture_partition_object,
    );
    object.status.moving = true;
    object.refresh_model_condition_bits();
    let fresh = world.current_native_slave_source(ID, 0).unwrap();
    assert_ne!(fresh.condition_bits, current.condition_bits);
    assert_eq!(
        pose(sample(&mut client, &mut pipeline, &mut graphics, &fresh))
            .w_axis
            .truncate(),
        Vec3::new(53., 17., 29.)
    );
    let mut peer = GameLogic::new();
    admit(&mut peer, 303.);
    let peer_source = peer.current_native_slave_source(ID, 0).unwrap();
    assert!(matches!(
        sample(&mut client, &mut pipeline, &mut graphics, &peer_source),
        SlaveCameraSample::Unavailable(_)
    ));
    assert_eq!(
        pose(sample(&mut client, &mut pipeline, &mut graphics, &fresh))
            .w_axis
            .truncate(),
        Vec3::new(53., 17., 29.)
    );
    // Real Client destroy/recreate WITHOUT the renderer observer must not let
    // a same-object/same-template association adopt its predecessor's RenderObj.
    let old = client
        .presentation_direct_drawable_state(EPOCH, ID.0)
        .unwrap()
        .binding_key;
    client.destroy_drawable(old.drawable_id).unwrap();
    client
        .sync_presentation_drawables([entry(&initial)])
        .unwrap();
    let replacement = client
        .presentation_direct_drawable_state(EPOCH, ID.0)
        .unwrap()
        .binding_key;
    assert_ne!(old, replacement);
    assert!(matches!(
        sample(&mut client, &mut pipeline, &mut graphics, &fresh),
        SlaveCameraSample::Unavailable(_)
    ));
    assert!(
        pipeline
            .admit_native_drawable_binding(&fresh.identity, replacement)
            .is_err()
    );
    // Only an actual new constructor observation may install that lifetime.
    client.destroy_drawable(replacement.drawable_id).unwrap();
    let recreated = frame_source(&mut world);
    sync(&mut client, &mut pipeline, &mut graphics, &recreated);
    assert_eq!(
        pose(sample(&mut client, &mut pipeline, &mut graphics, &fresh))
            .w_axis
            .truncate(),
        Vec3::new(53., 17., 29.)
    );
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated strict-backend acceptance"]
fn actual_factory_birth_installs_receiving_drawable_before_immediate_query_and_isolates_same_id_peer()
 {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
        // One guard for these reads: separate lock() temporaries in one call
        // keep the first guard until the statement ends (non-reentrant Mutex).
        let (device, queue, color_format, depth_format) = {
            let engine = engine.lock();
            (
                engine.device(),
                engine.queue(),
                engine.color_format(),
                engine.depth_format(),
            )
        };
        let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format)
            .unwrap();
    graphics.cache_model(
        crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel"),
        model("CameraModel", 0.),
    );
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut peer_pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut peer_client = GameClient::new().unwrap();
    let mut world = receiving_factory_world();
    let mut peer = receiving_factory_world();
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let policy = receiving_native_drawable_policy();
    let (id, binding) = {
        let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
        let mut runtime = NativeRendererViewEffects::new(
            pipeline.borrow_native_installed_poses(),
            &mut graphics,
            drawables,
            EPOCH,
            0,
            policy,
            &mut retirement,
        );
        let mut probe = ActualFactoryProbe {
            runtime: &mut runtime,
            births: Vec::new(),
        };
        let id = world
            .create_object_with_script_effects_checked(
                "StrictFactoryOwner",
                Team::USA,
                Vec3::new(3., 5., 7.),
                None,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut probe),
                    ..Default::default()
},
            )
            .unwrap()
            .unwrap();
        assert_eq!(probe.births, vec![id.0]);
        drop(probe);
        let current = world.current_native_slave_source(id, 0).unwrap();
        // No presentation sync, bulk admission, or new frame occurs here.
        assert_eq!(
            pose(runtime.sample_slave(&current, "CAMERA"))
                .w_axis
                .truncate(),
            Vec3::new(3., 5., 7.)
        );
        let key = runtime
            .drawables
            .binding_key(EPOCH, id.0)
            .expect("actual factory callback admitted receiving association");
        (id, key)
    };
    let peer_id = {
        let (_, _, drawables) = peer_client.split_frame_snow_and_drawable_owner();
        let mut runtime = NativeRendererViewEffects::new(
            peer_pipeline.borrow_native_installed_poses(),
            &mut graphics,
            drawables,
            EPOCH + 1,
            0,
            policy,
            &mut retirement,
        );
        let id = peer
            .create_object_with_script_effects_checked(
                "StrictFactoryOwner",
                Team::USA,
                Vec3::new(303., 5., 7.),
                None,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut runtime),
                    ..Default::default()
},
            )
            .unwrap()
            .unwrap();
        let current = peer.current_native_slave_source(id, 0).unwrap();
        assert_eq!(
            pose(runtime.sample_slave(&current, "CAMERA"))
                .w_axis
                .truncate(),
            Vec3::new(303., 5., 7.)
        );
        id
    };
    assert_eq!(id, peer_id);
    let current = world.current_native_slave_source(id, 0).unwrap();
    let foreign = peer.current_native_slave_source(peer_id, 0).unwrap();
    let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
    let mut runtime = NativeRendererViewEffects::new(
        pipeline.borrow_native_installed_poses(),
        &mut graphics,
        drawables,
        EPOCH,
        0,
        policy,
        &mut retirement,
    );
    assert_eq!(runtime.drawables.binding_key(EPOCH, id.0), Some(binding));
    assert!(matches!(
        runtime.sample_slave(&foreign, "CAMERA"),
        SlaveCameraSample::Unavailable(_)
    ));
    assert_eq!(
        pose(runtime.sample_slave(&current, "CAMERA"))
            .w_axis
            .truncate(),
        Vec3::new(3., 5., 7.)
    );
    drop(runtime);
    struct RejectRetirement;
    impl game_client::core::game_client::NativeDrawableRetirement for RejectRetirement {
        fn retire(
            &mut self,
            _: &mut game_client::core::game_client::NativeDrawableOwner<'_>,
            _: Option<game_client::core::DrawableId>,
        ) -> game_client::core::GameClientResult<()> {
            Err(game_client::core::GameClientError::SubsystemError(
                "retirement unavailable".into(),
            ))
        }
    }
    struct WrongSource<'a, 'b> {
        runtime: &'a mut NativeRendererViewEffects<'b>,
        identity: crate::assets::LiveDrawPlaybackIdentity,
    }
    impl NativeViewEffects for WrongSource<'_, '_> {
        fn projected_radius_allocator(
            &mut self,
        ) -> Option<&mut dyn crate::game_logic::NativeProjectedRadiusAllocator> {
            self.runtime.projected_radius_allocator()
        }

        #[cfg(feature = "game_client")]
        fn body_visual_changed(
            &mut self,
            change: &crate::game_logic::NativeBodyVisualChange,
            audio: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
        ) -> Result<bool, String> {
            self.runtime.body_visual_changed(change, audio)
        }

        fn local_player_id(&self) -> u32 {
            self.runtime.local_player_id()
        }
        fn host_epoch(&self) -> u64 {
            self.runtime.host_epoch()
        }
        fn retire_physical_object_drawable(
            &mut self,
            source: &crate::game_logic::NativeObjectRetirement<'_>,
        ) -> Result<(), String> {
            self.runtime.retire_physical_object_drawable(source)
        }
        fn sample_slave(&mut self, source: &NativeSlaveSource, bone: &str) -> SlaveCameraSample {
            self.runtime.sample_slave(source, bone)
        }
        fn admit_factory_drawable(
            &mut self,
            mut source: crate::game_logic::NativeFactoryDrawableSource,
            birth: game_client::core::game_client::NativeDrawableBirthContext,
            content: &mut game_engine::common::thing::module_factory::ModuleFactory,
        ) -> Result<(), String> {
            source.render.identity = self.identity.clone();
            self.runtime.admit_factory_drawable(source, birth, content)
        }
    }
    let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
    let mut rejected_cleanup = RejectRetirement;
    let mut runtime = NativeRendererViewEffects::new(
        pipeline.borrow_native_installed_poses(),
        &mut graphics,
        drawables,
        EPOCH,
        0,
        policy,
        &mut rejected_cleanup,
    );
    let mut wrong = WrongSource {
        runtime: &mut runtime,
        identity: foreign.identity.clone(),
    };
    let failed = world.create_object_with_script_effects_checked(
        "StrictFactoryOwner",
        Team::USA,
        Vec3::new(9., 5., 7.),
        None,
        &mut crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut wrong),
            ..Default::default()
},
    );
    assert!(failed.is_err());
    assert!(
        failed
            .unwrap_err()
            .to_string()
            .contains("retirement unavailable")
    );
    drop(wrong);
    assert_eq!(runtime.drawables.binding_key(EPOCH, id.0), Some(binding));
    assert_eq!(
        pose(runtime.sample_slave(&current, "CAMERA"))
            .w_axis
            .truncate(),
        Vec3::new(3., 5., 7.)
    );
    drop(runtime);
    let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
    NativeRendererViewEffects::new(
        pipeline.borrow_native_installed_poses(),
        &mut graphics,
        drawables,
        EPOCH,
        0,
        policy,
        &mut retirement,
    )
    .discard_map_attempt()
    .unwrap();
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated strict-backend acceptance"]
fn detached_no_client_chunk_snapshot_rebuild_removes_absent_actor_and_rejects_old_generation() {
    use crate::game_logic::NativeMapAdmission;
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
        // One guard for these reads: separate lock() temporaries in one call
        // keep the first guard until the statement ends (non-reentrant Mutex).
        let (device, queue, color_format, depth_format) = {
            let engine = engine.lock();
            (
                engine.device(),
                engine.queue(),
                engine.color_format(),
                engine.depth_format(),
            )
        };
        let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format)
            .unwrap();
    graphics.cache_model(
        crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel"),
        model("CameraModel", 0.),
    );
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut candidate = super::super::map_native_admission::NativeMapCandidate::with_epoch(EPOCH);
    let mut world = receiving_factory_world();
    world.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let mut attempt = candidate
        .attempt(
            pipeline.borrow_native_draw_services(),
            &mut graphics,
            0,
            receiving_native_drawable_policy(),
            &mut retirement,
            None,
        )
        .unwrap();
    let mut birth = |position| {
        world
            .create_object_with_script_effects_checked(
                "StrictFactoryOwner",
                Team::USA,
                position,
                None,
                &mut attempt.effects(),
            )
            .unwrap()
            .unwrap()
    };
    let retained = birth(Vec3::new(3., 5., 7.));
    let absent = birth(Vec3::new(13., 5., 7.));
    drop(birth);
    let old = world.current_native_slave_source(retained, 0).unwrap();
    // The archive comes from a distinct, valid logical save owner containing
    // only the retained actor. Its real factory maintains matching team roster;
    // the outgoing native foundation initially still has both Drawables.
    // A logical-only archive writer has no native renderer requirement.
    let mut saved_source = GameLogic::new();
    saved_source.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "strict-factory-save-source.ini".to_owned(),
            "Object StrictFactoryOwner\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nDraw = W3DModelDraw DrawTag\nDefaultConditionState\nModel = CameraModel\nEnd\nEnd\nEnd\n".to_owned(),
        )]).unwrap(),
    ).unwrap();
    saved_source.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let saved_retained = saved_source
        .create_object("StrictFactoryOwner", Team::USA, Vec3::new(43., 5., 7.))
        .unwrap();
    assert_eq!(saved_retained, retained);
    assert!(!saved_source.objects.contains_key(&absent));
    assert!(
        world.objects.contains_key(&absent),
        "native map foundation remains intact before reconciliation"
    );
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&saved_source).unwrap();
    // Saved replacement retires the outgoing logical/native foundation through
    // its actual receiver before decoding incoming objects with reused IDs.
    world
        .clear_all_objects_with_effects_checked(&mut attempt.effects())
        .unwrap();
    assert!(world.objects.registered_is_empty());
    assert!(world.pending_object_removal_snapshot().is_empty());
    {
        let mut effects = attempt.effects();
        assert!(
            matches!(
                effects
                    .view
                    .as_deref_mut()
                    .unwrap()
                    .sample_slave(&old, "CAMERA"),
                SlaveCameraSample::MissingDrawable
            ),
            "old constructor must already be retired before snapshot restoration"
        );
    }
    world.begin_saved_snapshot_admission().unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut world)
        .unwrap();
    let current = world.current_native_slave_source(retained, 0).unwrap();
    assert_ne!(
        old.identity, current.identity,
        "actual snapshot must replace host instance identity"
    );
    attempt.admit_restored_object_drawables(&mut world, None).unwrap();
    let mut effects = attempt.effects();
    let view = effects.view.as_deref_mut().unwrap();
    assert!(matches!(
        view.sample_slave(&old, "CAMERA"),
        SlaveCameraSample::Unavailable(_)
    ));
    assert_eq!(
        pose(view.sample_slave(&current, "CAMERA"))
            .w_axis
            .truncate(),
        Vec3::new(43., 5., 7.)
    );
    drop(effects);
    drop(attempt);
    let (owner, _) = candidate.drawable_owners();
    assert!(owner.binding_key(EPOCH, retained.0).is_some());
    assert!(owner.binding_key(EPOCH, absent.0).is_none());
    drop(owner);
    // No CHUNK_GameClient decode or display bulk sync is involved in this route.
    let mut attempt = candidate
        .attempt(
            pipeline.borrow_native_draw_services(),
            &mut graphics,
            0,
            receiving_native_drawable_policy(),
            &mut retirement,
            None,
        )
        .unwrap();
    world
        .clear_all_objects_with_effects_checked(&mut attempt.effects())
        .unwrap();
    assert!(world.objects.registered_is_empty());
    assert!(world.pending_object_removal_snapshot().is_empty());
    attempt.discard_attempt().unwrap();
}
