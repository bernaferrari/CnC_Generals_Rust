use super::*;

#[test]
#[ignore = "requires native WGPU; run explicit isolated terrain-track retirement acceptance"]
fn actual_tank_track_retires_with_its_own_drawable_and_keeps_the_peer() {
    use game_client::terrain::terrain_visual::TerrainVisualImpl;

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    let mut graphics = {
        let engine = engine.lock();
        GraphicsSystem::new(engine.device(), engine.queue(), engine.color_format(), engine.depth_format())
            .unwrap()
    };
    graphics.cache_model(
        crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel"),
        model("CameraModel", 0.0),
    );
    let name = "StrictTrackTank";
    let trackless_name = "StrictTracklessActor";
    let make_world = || {
        let mut world = GameLogic::new();
        let source = "Object StrictTrackTank\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nDraw = W3DTankDraw TrackTag\nDefaultConditionState\nModel = CameraModel\nEnd\nTrackMarks = EXTnkTrack.tga\nEnd\nEnd\n";
        let trackless = "Object StrictTracklessActor\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nDraw = W3DModelDraw ModelTag\nDefaultConditionState\nModel = CameraModel\nEnd\nEnd\nEnd\n";
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([
                ("track-test.ini".into(), source.into()),
                ("trackless-test.ini".into(), trackless.into()),
            ])
                .unwrap(),
        ).unwrap();
        world.require_native_drawable_owner();
        world
    };
    let mut world = make_world();
    let mut peer = make_world();
    let mut client = GameClient::new().unwrap();
    let mut peer_client = GameClient::new().unwrap();
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut peer_pipeline = RenderPipeline::initialize(engine, &graphics).unwrap();
    let id = birth_physical_retirement_actor(
        &mut world, name, Vec3::new(20.0, 10.0, 20.0), &mut client, &mut pipeline, &mut graphics, EPOCH,
    );
    let peer_id = birth_physical_retirement_actor(
        &mut peer, name, Vec3::new(60.0, 10.0, 20.0), &mut peer_client, &mut peer_pipeline, &mut graphics, EPOCH,
    );
    assert_eq!(id, peer_id);
    let bind = |client: &mut GameClient, terrain: &mut TerrainVisualImpl| {
        let mut owner = client.borrow_native_drawable_owner();
        let key = owner.binding_key(EPOCH, id.0).unwrap();
        assert!(
            owner
                .bind_installed_model_track(key, "TrackTag", || Some(14.0), terrain)
                .unwrap()
        );
        assert!(
            !owner
                .bind_installed_model_track(
                    key,
                    "TrackTag",
                    || panic!("an already-bound model cannot resample track width"),
                    terrain,
                )
                .unwrap()
        );
        let mut bindings = owner.terrain_track_bindings_for_retirement(key).unwrap();
        assert_eq!(bindings.len(), 1);
        bindings.pop().unwrap()
    };
    let trackless_id = birth_physical_retirement_actor(
        &mut world,
        trackless_name,
        Vec3::new(50.0, 0.0, 50.0),
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    let mut terrain = TerrainVisualImpl::new();
    let mut peer_terrain = TerrainVisualImpl::new();
    let local_binding = bind(&mut client, &mut terrain);
    for (actor, expected_queries) in [(trackless_id, 0), (id, 1)] {
        let mut logic_queries = 0;
        client.borrow_native_drawable_owner().advance_installed_model_tracks(
            EPOCH,
            actor.0,
            &mut terrain,
            |key| {
                assert_eq!(key.object_id, actor.0);
                logic_queries += 1;
                Some(world.services.world_services.terrain().read().unwrap())
            },
            Vec3::new(20.0, 20.0, 10.0),
            generals_sim::pathfinding::PathfindLayerEnum::Ground,
            false,
            1234,
            world.host_object(actor).unwrap().gravity_per_tick_squared(),
            1.0,
        );
        assert_eq!(logic_queries, expected_queries);
    }
    let peer_binding = bind(&mut peer_client, &mut peer_terrain);
    assert_eq!(local_binding.slot(), peer_binding.slot());
    assert!(!terrain.receives_terrain_track(&peer_binding));
    pipeline.observe_animation_sync(1_234);
    with_physical_retirement_view(&mut client, &mut pipeline, &mut graphics, EPOCH, |view| {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            view: Some(view),
            terrain: Some(&mut terrain),
            ..Default::default()
        };
        for x in [20.0, 40.0, 60.0] {
            assert!(world.set_registered_object_position_with_effects(
                id, Vec3::new(x, 10.0, 20.0), 4, &mut effects,
            ));
        }
        world.objects.get_mut(&id).unwrap().status.stealthed = true;
        assert!(world.set_registered_object_position_with_effects(
            id, Vec3::new(80.0, 10.0, 20.0), 4, &mut effects,
        ));
        let _ = world.destroy_object_with_effects(id, &mut effects);
        world.process_destroy_list_with_effects_checked(&mut effects).unwrap();
        assert!(!world.objects.contains_key(&id));
    });
    assert!(client.borrow_native_drawable_owner().binding_key(EPOCH, id.0).is_none());
    assert!(!terrain.receives_terrain_track(&local_binding));
    let retired = terrain.terrain_tracks().track(local_binding.slot()).unwrap();
    let edges = retired.active_edges(terrain.terrain_tracks().config().max_tank_track_edges);
    assert_eq!(edges.len(), 3, "all intermediate source setter visits ran before retirement");
    for (edge, x) in edges.iter().zip([40.0, 60.0, 80.0]) {
        assert_eq!(edge.time_added, 1_234);
        assert_eq!(edge.endpoint_pos[0], Vec3::new(x, 27.0, 2.0));
    }
    assert_eq!(edges.last().unwrap().alpha, 0.0);
    assert!(peer_terrain.receives_terrain_track(&peer_binding));
    assert_eq!(peer_terrain.terrain_tracks().track(peer_binding.slot()).unwrap().active_edge_count(), 0);
    assert!(peer_client.borrow_native_drawable_owner().binding_key(EPOCH, peer_id.0).is_some());
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated physical-retirement acceptance"]
fn actual_physical_delete_retires_semantic_receiver_only_after_queue_and_rejects_stale_rebirth_including_no_draw()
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
    let mut world = physical_retirement_world();
    let mut peer = physical_retirement_world();
    let id = birth_physical_retirement_actor(
        &mut world,
        "StrictFactoryOwner",
        Vec3::new(3., 5., 7.),
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    let peer_id = birth_physical_retirement_actor(
        &mut peer,
        "StrictFactoryOwner",
        Vec3::new(303., 5., 7.),
        &mut peer_client,
        &mut peer_pipeline,
        &mut graphics,
        EPOCH + 1,
    );
    assert_eq!(
        id, peer_id,
        "independent allocators deliberately reuse the same ObjectID"
    );
    let old = world.current_native_slave_source(id, 0).unwrap();
    let peer_source = peer.current_native_slave_source(peer_id, 0).unwrap();
    let old_key = with_physical_retirement_view(
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
        |runtime| {
            let key = runtime.drawables.binding_key(EPOCH, id.0).unwrap();
            assert_eq!(
                pose(runtime.sample_slave(&old, "CAMERA")).w_axis.truncate(),
                Vec3::new(3., 5., 7.)
            );
            let _ = world.destroy_object_with_effects(
                id,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
},
            );
            assert!(world.has_pending_object_removals());
            assert!(
                world.objects.contains_key(&id),
                "marking is not physical removal"
            );
            assert!(world.objects[&id].status.destroyed);
            assert_eq!(
                world.objects[&id].active_body_ledger.health.current, 40.,
                "direct deletion must not manufacture body damage"
            );
            assert_eq!(runtime.drawables.binding_key(EPOCH, id.0), Some(key));
            assert_eq!(
                pose(runtime.sample_slave(&old, "CAMERA")).w_axis.truncate(),
                Vec3::new(3., 5., 7.)
            );
            world
                .process_destroy_list_with_effects_checked(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        ..Default::default()
},
                )
                .unwrap();
            assert!(!world.objects.contains_key(&id));
            assert!(!world.has_pending_object_removals());
            assert!(runtime.drawables.binding_key(EPOCH, id.0).is_none());
            assert!(matches!(
                runtime.sample_slave(&old, "CAMERA"),
                SlaveCameraSample::MissingDrawable
            ));
            key
        },
    );
    with_physical_retirement_view(
        &mut peer_client,
        &mut peer_pipeline,
        &mut graphics,
        EPOCH + 1,
        |runtime| {
            assert!(
                runtime.retire_object_drawable(&old.identity, None).is_err(),
                "a foreign world cannot retire the same numeric ID"
            );
            assert!(
                runtime
                    .drawables
                    .binding_key(EPOCH + 1, peer_id.0)
                    .is_some()
            );
            assert_eq!(
                pose(runtime.sample_slave(&peer_source, "CAMERA"))
                    .w_axis
                    .truncate(),
                Vec3::new(303., 5., 7.)
            );
        },
    );
    // Reuse only after actual physical removal, through the real restore allocator.
    world.set_next_object_id_for_restore(id);
    let reborn = birth_physical_retirement_actor(
        &mut world,
        "StrictFactoryOwner",
        Vec3::new(43., 5., 7.),
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    assert_eq!(reborn, id);
    let current = world.current_native_slave_source(reborn, 0).unwrap();
    assert_ne!(old.identity, current.identity);
    let mut audio = game_engine::common::audio::AudioManager::new();
    audio.init();
    with_physical_retirement_view(
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
        |runtime| {
            let key = runtime.drawables.binding_key(EPOCH, id.0).unwrap();
            assert_ne!(key, old_key);
            assert!(runtime.retire_object_drawable(&old.identity, None).is_err());
            assert_eq!(runtime.drawables.binding_key(EPOCH, id.0), Some(key));
            assert_eq!(
                pose(runtime.sample_slave(&current, "CAMERA"))
                    .w_axis
                    .truncate(),
                Vec3::new(43., 5., 7.)
            );
            // A lethal Body operation is distinct from direct deletion above, and
            // still does not itself erase the installed semantic receiver.
            // Use the complete production admission, which executes Body's
            // synchronous callbacks and admits the resulting death lifecycle.
            // The lower apply_host_damage adapter only returns Body's result.
            let damage = world
                .apply_owned_damage_with_effects(
                    reborn,
                    80.,
                    None,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    None,
                    &crate::game_logic::object::DamageHitContext::default(),
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        audio: Some(&mut audio),
                        ..Default::default()
},
                )
                .unwrap()
                .expect("receiving Body accepts damage");
            assert!(damage.destroyed());
            assert!(world.objects.contains_key(&reborn));
            assert!(world.objects[&reborn].active_body_ledger.health.current <= 0.);
            assert!(world.has_pending_object_removals());
            assert_eq!(runtime.drawables.binding_key(EPOCH, reborn.0), Some(key));
            world
                .process_destroy_list_with_effects_checked(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        ..Default::default()
},
                )
                .unwrap();
            assert!(!world.objects.contains_key(&reborn));
            assert!(runtime.drawables.binding_key(EPOCH, reborn.0).is_none());
            assert!(matches!(
                runtime.sample_slave(&current, "CAMERA"),
                SlaveCameraSample::MissingDrawable
            ));
        },
    );
    // NoDraw still has a semantic constructor lifetime; zero Draw modules must
    // not allow a stale identity to alias a newly bound Object of the same ID.
    world.set_next_object_id_for_restore(id);
    let no_draw = birth_physical_retirement_actor(
        &mut world,
        "StrictNoDrawOwner",
        Vec3::ZERO,
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    assert_eq!(no_draw, id);
    let no_draw_old = world.live_draw_playback_identity(&world.objects[&no_draw]);
    with_physical_retirement_view(
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
        |runtime| {
            assert!(runtime.drawables.binding_key(EPOCH, no_draw.0).is_some());
            let _ = world.destroy_object_with_effects(
                no_draw,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
},
            );
            assert!(world.objects.contains_key(&no_draw));
            assert!(runtime.drawables.binding_key(EPOCH, no_draw.0).is_some());
            world
                .process_destroy_list_with_effects_checked(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        ..Default::default()
},
                )
                .unwrap();
            assert!(!world.objects.contains_key(&no_draw));
            assert!(runtime.drawables.binding_key(EPOCH, no_draw.0).is_none());
        },
    );
    world.set_next_object_id_for_restore(no_draw);
    let no_draw_reborn = birth_physical_retirement_actor(
        &mut world,
        "StrictNoDrawOwner",
        Vec3::ZERO,
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    assert_eq!(no_draw_reborn, no_draw);
    let no_draw_current = world.live_draw_playback_identity(&world.objects[&no_draw_reborn]);
    assert_ne!(no_draw_old, no_draw_current);
    with_physical_retirement_view(
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
        |runtime| {
            let key = runtime
                .drawables
                .binding_key(EPOCH, no_draw_reborn.0)
                .unwrap();
            assert!(runtime.retire_object_drawable(&no_draw_old, None).is_err());
            assert_eq!(
                runtime.drawables.binding_key(EPOCH, no_draw_reborn.0),
                Some(key)
            );
            let _ = world.destroy_object_with_effects(
                no_draw_reborn,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
},
            );
            world
                .process_destroy_list_with_effects_checked(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        ..Default::default()
},
                )
                .unwrap();
            assert!(
                runtime
                    .drawables
                    .binding_key(EPOCH, no_draw_reborn.0)
                    .is_none()
            );
        },
    );
    with_physical_retirement_view(
        &mut peer_client,
        &mut peer_pipeline,
        &mut graphics,
        EPOCH + 1,
        |runtime| {
            assert!(peer.objects.contains_key(&peer_id));
            assert_eq!(
                pose(runtime.sample_slave(&peer_source, "CAMERA"))
                    .w_axis
                    .truncate(),
                Vec3::new(303., 5., 7.)
            );
            let _ = peer.destroy_object_with_effects(
                peer_id,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
},
            );
            peer.process_destroy_list_with_effects_checked(
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
},
            )
            .unwrap();
        },
    );
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated missing-binding acceptance"]
fn missing_client_key_with_canonical_constructor_is_not_prebirth_absence() {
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
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut world = physical_retirement_world();
    let id = birth_physical_retirement_actor(
        &mut world,
        "StrictNoDrawOwner",
        Vec3::ZERO,
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    let identity = world.live_draw_playback_identity(&world.objects[&id]);
    // Execute a real CPU-only owner invalidation. Renderer constructor remains,
    // exactly the mismatch the failclosed view must distinguish from prebirth.
    client.invalidate_presentation_drawable_world();
    with_physical_retirement_view(
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
        |runtime| {
            assert!(runtime.drawables.binding_key(EPOCH, id.0).is_none());
            assert!(!runtime.drawables.has_object_drawable(id.0));
            assert!(runtime.poses.has_drawable_lifetime(id.0));
            assert!(runtime.retire_object_drawable(&identity, None).is_err());
            assert!(
                runtime.poses.has_drawable_lifetime(id.0),
                "failed preflight cannot erase surviving owner"
            );
            runtime.discard_map_attempt().unwrap();
            assert!(!runtime.poses.has_drawable_lifetime(id.0));
            assert!(
                runtime.retire_object_drawable(&identity, None).is_ok(),
                "both owners absent is genuine prebirth absence"
            );
        },
    );
}

#[test]
#[ignore = "requires native WGPU; exercises the production Client-before-GameLogic reset phase"]
fn actual_client_reset_retires_renderer_receipts_before_logic_reset_and_preserves_peer() {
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
    let mut world = physical_retirement_world();
    let mut peer = physical_retirement_world();
    let id = birth_physical_retirement_actor(
        &mut world,
        "StrictFactoryOwner",
        Vec3::ZERO,
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
    );
    let peer_id = birth_physical_retirement_actor(
        &mut peer,
        "StrictFactoryOwner",
        Vec3::new(303., 5., 7.),
        &mut peer_client,
        &mut peer_pipeline,
        &mut graphics,
        EPOCH + 1,
    );
    assert_eq!(id, peer_id, "same numeric IDs are session-local");
    let peer_source = peer.current_native_slave_source(peer_id, 0).unwrap();
    assert!(pipeline
        .borrow_native_installed_poses()
        .has_drawable_lifetime(id.0));

    // Match start_game.rs: GameClient::reset, world visual bridge clear,
    // then host_reset_game_logic. The production pipeline hook retires only
    // this engine's Main renderer receipts after Client reset succeeds.
    client.reset().unwrap();
    let (_, _, client_drawables) = client.split_frame_snow_and_drawable_owner();
    pipeline
        .retire_native_drawables_after_client_reset(&client_drawables)
        .unwrap();
    gamelogic::helpers::ClientVisualHandle::new(std::sync::Arc::clone(
        &world.services.world_services,
    ))
    .clear_visual_state_for_reset();
    assert!(!pipeline
        .borrow_native_installed_poses()
        .has_drawable_lifetime(id.0));

    with_physical_retirement_view(
        &mut client,
        &mut pipeline,
        &mut graphics,
        EPOCH,
        |runtime| {
            assert!(runtime.drawables.binding_key(EPOCH, id.0).is_none());
            assert!(runtime.retire_object_drawable(
                &world.live_draw_playback_identity(&world.objects[&id]),
                None,
            ).is_ok());
            world
                .reset_with_effects_checked(&mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
})
                .unwrap();
            assert!(world.objects.registered_is_empty());
        },
    );
    with_physical_retirement_view(
        &mut peer_client,
        &mut peer_pipeline,
        &mut graphics,
        EPOCH + 1,
        |runtime| {
            assert!(runtime.drawables.binding_key(EPOCH + 1, peer_id.0).is_some());
            assert!(runtime.poses.has_drawable_lifetime(peer_id.0));
            assert_eq!(
                pose(runtime.sample_slave(&peer_source, "CAMERA"))
                    .w_axis
                    .truncate(),
                Vec3::new(303., 5., 7.)
            );
        },
    );
}

#[test]
#[ignore = "requires native WGPU; run isolated actual bulk receiving-owner acceptance"]
fn actual_native_bulk_clear_retires_each_owner_without_touching_peer() {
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
    {
        let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
        let mut peer_pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
        let mut client = GameClient::new().unwrap();
        let mut peer_client = GameClient::new().unwrap();
        let mut world = physical_retirement_world();
        let mut peer = physical_retirement_world();
        let mut ids = Vec::new();
        for name in [
            "StrictFactoryOwner",
            "StrictNoDrawOwner",
            "StrictFactoryOwner",
        ] {
            ids.push(birth_physical_retirement_actor(
                &mut world,
                name,
                Vec3::ZERO,
                &mut client,
                &mut pipeline,
                &mut graphics,
                EPOCH,
            ));
        }
        let peer_id = birth_physical_retirement_actor(
            &mut peer,
            "StrictFactoryOwner",
            Vec3::new(303., 5., 7.),
            &mut peer_client,
            &mut peer_pipeline,
            &mut graphics,
            EPOCH + 1,
        );
        assert_eq!(ids[0], peer_id);
        let peer_source = peer.current_native_slave_source(peer_id, 0).unwrap();
        with_physical_retirement_view(
            &mut client,
            &mut pipeline,
            &mut graphics,
            EPOCH,
            |runtime| {
                for id in &ids {
                    assert!(runtime.drawables.binding_key(EPOCH, id.0).is_some());
                    assert!(runtime.poses.has_drawable_lifetime(id.0));
                }
                let mut effects = crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
};
                world
                    .clear_all_objects_with_effects_checked(&mut effects)
                    .unwrap();
                drop(effects);
                assert!(world.objects.registered_is_empty());
                assert!(world.pending_object_removal_snapshot().is_empty());
                for id in &ids {
                    assert!(runtime.drawables.binding_key(EPOCH, id.0).is_none());
                    assert!(!runtime.poses.has_drawable_lifetime(id.0));
                }
            },
        );
        with_physical_retirement_view(
            &mut peer_client,
            &mut peer_pipeline,
            &mut graphics,
            EPOCH + 1,
            |runtime| {
                assert!(
                    runtime
                        .drawables
                        .binding_key(EPOCH + 1, peer_id.0)
                        .is_some()
                );
                assert_eq!(
                    pose(runtime.sample_slave(&peer_source, "CAMERA"))
                        .w_axis
                        .truncate(),
                    Vec3::new(303., 5., 7.)
                );
                peer.clear_all_objects_with_effects_checked(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        ..Default::default()
},
                )
                .unwrap();
            },
        );
    }
}

#[test]
#[ignore = "requires native WGPU; actual Tree/Prop collection and physical retirement"]
fn actual_tree_prop_render_collection_preserves_constructor_retirement_and_peer() {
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
    for class in ["W3DTreeDraw", "W3DPropDraw"] {
        let name = format!("Retirement{class}");
        let text = format!(
            "Object {name}\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nDraw = {class} DrawTag\nModelName = CameraModel\nEnd\nEnd\n"
        );
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "non-camera-retirement.ini".to_owned(),
                    text,
                )])
                .unwrap(),
            )
            .unwrap();
        world.require_native_drawable_owner();
        let mut peer = physical_retirement_world();
        let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
        let mut peer_pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
        let mut client = GameClient::new().unwrap();
        let mut peer_client = GameClient::new().unwrap();
        let id = birth_physical_retirement_actor(
            &mut world,
            &name,
            Vec3::ZERO,
            &mut client,
            &mut pipeline,
            &mut graphics,
            EPOCH,
        );
        let peer_id = birth_physical_retirement_actor(
            &mut peer,
            "StrictFactoryOwner",
            Vec3::new(303., 5., 7.),
            &mut peer_client,
            &mut peer_pipeline,
            &mut graphics,
            EPOCH + 1,
        );
        assert_eq!(id, peer_id);
        let source = world.current_native_slave_source(id, 0).unwrap();
        let peer_source = peer.current_native_slave_source(peer_id, 0).unwrap();
        assert!(
            source
                .receiving_draw_models
                .first_object_draw(0)
                .unwrap()
                .is_none(),
            "native lifetime admission must not invent a camera ObjectDrawInterface"
        );
        with_physical_retirement_view(
            &mut client,
            &mut pipeline,
            &mut graphics,
            EPOCH,
            |runtime| {
                assert!(!matches!(
                    runtime.sample_slave(&source, "CAMERA"),
                    SlaveCameraSample::Pose(_)
                ));
            },
        );
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.fow_shell_bypass = true;
        pipeline.set_presentation_frame(Some(std::sync::Arc::new(frame)));
        let (installed, items) =
            pipeline.collect_native_retirement_acceptance_frame(&mut graphics, id.0);
        assert!(installed > 0, "the Drawable keeps its installed registration");
        if class == "W3DTreeDraw" {
            assert_eq!(items, 0, "tree Draw belongs to the terrain renderer");
        }
        with_physical_retirement_view(
            &mut client,
            &mut pipeline,
            &mut graphics,
            EPOCH,
            |runtime| {
                assert!(!matches!(
                    runtime.sample_slave(&source, "CAMERA"),
                    SlaveCameraSample::Pose(_)
                ));
                let key = runtime.drawables.binding_key(EPOCH, id.0).unwrap();
                let mut effects = crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
};
                let _ = world.destroy_object_with_effects(id, &mut effects);
                world
                    .process_destroy_list_with_effects_checked(&mut effects)
                    .unwrap();
                drop(effects);
                assert!(!world.objects.contains_key(&id));
                assert!(world.pending_object_removal_snapshot().is_empty());
                assert!(runtime.drawables.binding_key(EPOCH, id.0).is_none());
                assert!(!runtime.poses.has_drawable_lifetime(id.0));
                assert_eq!(key.object_id, id.0);
            },
        );
        with_physical_retirement_view(
            &mut peer_client,
            &mut peer_pipeline,
            &mut graphics,
            EPOCH + 1,
            |runtime| {
                assert!(
                    runtime
                        .drawables
                        .binding_key(EPOCH + 1, peer_id.0)
                        .is_some()
                );
                assert_eq!(
                    pose(runtime.sample_slave(&peer_source, "CAMERA"))
                        .w_axis
                        .truncate(),
                    Vec3::new(303., 5., 7.)
                );
                peer.clear_all_objects_with_effects_checked(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut *runtime),
                        ..Default::default()
},
                )
                .unwrap();
            },
        );
    }
}
