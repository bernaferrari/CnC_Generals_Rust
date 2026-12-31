use super::*;

#[test]
#[ignore = "requires native WGPU and mounted Zero Hour content"]
fn mounted_emp_pulse_installs_stock_sparks_with_original_geometry_and_lifetime() {
    use crate::game_logic::{CombatParticleKind, Player, ScriptPresentationEffects};

    let retail = crate::fixture_content::retail_content_root()
        .join("Command & Conquer Generals Zero Hour/Data/INIZH.big");
    let mut files = crate::assets::ArchiveFileSystem::new();
    files.set_local_search_roots(Vec::new());
    files.load_big_file(retail).unwrap();
    let mut read_block = |path: &str, header: &str| {
        let bytes = files
            .read_optional_definition_source(path)
            .unwrap()
            .unwrap();
        let source = String::from_utf8_lossy(&bytes);
        let mut lines = source
            .lines()
            .skip_while(|line| !line.trim().eq_ignore_ascii_case(header));
        let mut block = format!("{}\n", lines.next().expect(header));
        for line in lines {
            block.push_str(line);
            block.push('\n');
            if line.trim_end().eq_ignore_ascii_case("End") {
                return block;
            }
        }
        panic!("missing end for {header}");
    };
    let pulse = read_block(
        "Data/INI/Object/System.ini",
        "Object EMPPatriotEffectSpheroid",
    );
    let sparks = read_block("Data/INI/ParticleSystem.ini", "ParticleSystem EMPSparks");
    let victim_definition = "
Object EmpSparkSphereFixture
  KindOf = VEHICLE
  Body = ActiveBody Body
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Geometry = Sphere
  GeometryMajorRadius = 32
  GeometryHeight = 1
  GeometryIsSmall = No
End
";
    let mut world = GameLogic::new();
    world.timing.frame = 40;
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([
                ("Object/System.ini".into(), pulse),
                ("emp-victim.ini".into(), victim_definition.into()),
            ])
            .unwrap(),
        )
        .unwrap();
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let mut enemy = Player::new(1, Team::China, "China", true);
    enemy.alliance_team = 1;
    world.add_player(enemy);

    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    let (device, queue, color, depth) = {
        let engine = engine.lock();
        (
            engine.device(),
            engine.queue(),
            engine.color_format(),
            engine.depth_format(),
        )
    };
    let mut graphics = GraphicsSystem::new(device, queue, color, depth).unwrap();
    let mut pipeline = RenderPipeline::initialize(engine, &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let position = Vec3::new(160.0, 0.0, 160.0);
    let victim = {
        let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
        let mut view = NativeRendererViewEffects::new(
            pipeline.borrow_native_installed_poses(),
            &mut graphics,
            drawables,
            EPOCH,
            0,
            receiving_native_drawable_policy(),
            &mut retirement,
        );
        view.admit_map_particle_definitions(&[sparks]).unwrap();
        let mut effects = ScriptPresentationEffects {
            view: Some(&mut view),
            ..Default::default()
        };
        let victim = world
            .create_object_for_player_with_effects_checked(
                "EmpSparkSphereFixture",
                1,
                position,
                None,
                &mut effects,
            )
            .unwrap()
            .unwrap();
        world
            .create_object_for_player_with_effects_checked(
                "EMPPatriotEffectSpheroid",
                0,
                position,
                None,
                &mut effects,
            )
            .unwrap()
            .unwrap();
        victim
    };
    for frame in 40..=43 {
        assert_eq!(world.timing.frame, frame);
        assert_eq!(world.supw_patriot_emp_sparks_spawned(), 0);
        let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
        let mut view = NativeRendererViewEffects::new(
            pipeline.borrow_native_installed_poses(),
            &mut graphics,
            drawables,
            EPOCH,
            0,
            receiving_native_drawable_policy(),
            &mut retirement,
        );
        world.tick_logic_frame_with_script_effects(
            1.0 / 30.0,
            None,
            None,
            ScriptPresentationEffects {
                view: Some(&mut view),
                ..Default::default()
            },
            |_| {},
            |_| {},
        );
    }

    assert_eq!(
        world
            .host_object(victim)
            .unwrap()
            .status
            .disabled.until.emp,
        343
    );
    let instances = world
        .combat_particles()
        .systems_of_kind(CombatParticleKind::DisableFx);
    // EMPUpdate.cpp uses a sphere's radius above its position and caps that
    // height at 10 for the particle count. Its GeometryHeight field is irrelevant.
    let expected = game_engine::base_type::real_to_int_ceil(
        0.001 * (std::f32::consts::PI * 32.0 * 32.0 * 10.0),
    ) as usize;
    assert_eq!(expected, 33);
    assert_eq!(instances.len(), expected);
    let (_, _, mut drawables) = client.split_frame_snow_and_drawable_owner();
    let particles = drawables.particle_systems_mut();
    for receipt in instances {
        assert_eq!(receipt.source_object, Some(victim));
        assert_eq!(receipt.spawned_frame, 43);
        assert_eq!(receipt.template_name, "EMPSparks");
        assert_eq!(receipt.attachment.as_ref().unwrap().lifetime, Some(270));
        let system = particles
            .find_particle_system(receipt.client_system_id.expect("native EMPSparks binding"))
            .expect("live receiving particle system");
        assert_eq!(system.attached_object(), Some(victim.0));
        assert!((1..=100).contains(&system.initial_delay_left()));
    }
}

#[test]
#[ignore = "requires native WGPU and mounted Zero Hour content"]
fn mounted_supply_draw_latches_stock_pristine_children_only_at_real_status() {
    use crate::game_logic::{Player, ScriptPresentationEffects, Team};

    let _ = env_logger::builder().is_test(true).try_init();

    let mounted = crate::fixture_content::retail_content_root();
    let install = mounted.join("Command & Conquer Generals Zero Hour");
    let stock =
        crate::match_host::RetailWorldDefinitions::load_from_install(Some(&install)).unwrap();
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    let (device, queue, color, depth) = {
        let engine = engine.lock();
        (
            engine.device(),
            engine.queue(),
            engine.color_format(),
            engine.depth_format(),
        )
    };
    let mut assets = crate::assets::AssetManager::new().unwrap();
    pollster::block_on(assets.init(device.as_ref(), queue.as_ref())).unwrap();
    assets
        .archive_file_system_mut()
        .set_local_search_roots(Vec::new());
    for archive in [
        mounted.join("Command & Conquer Generals/Data/W3D.big"),
        install.join("Data/W3DZH.big"),
    ] {
        assets.archive_file_system_mut().load_big_file(archive).unwrap();
    }
    let assets = std::sync::Arc::new(std::sync::Mutex::new(assets));
    let mut graphics = GraphicsSystem::new(device, queue, color, depth).unwrap();
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;

    let mut pipelines = [
        RenderPipeline::initialize(engine.clone(), &graphics).unwrap(),
        RenderPipeline::initialize(engine, &graphics).unwrap(),
    ];
    let mut worlds = [GameLogic::new(), GameLogic::new()];
    let mut clients = [GameClient::new().unwrap(), GameClient::new().unwrap()];
    let mut depot_ids = Vec::new();
    let mut control_ids = None;
    for index in 0..worlds.len() {
        let world = &mut worlds[index];
        stock.admit(world).unwrap();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let pipeline = &mut pipelines[index];
        pipeline.bind_application_assets(assets.clone());
        let (_, _, drawables) = clients[index].split_frame_snow_and_drawable_owner();
        let mut view = NativeRendererViewEffects::new(
            pipeline.borrow_native_installed_poses(),
            &mut graphics,
            drawables,
            EPOCH,
            0,
            receiving_native_drawable_policy(),
            &mut retirement,
        );
        let mut effects = ScriptPresentationEffects {
            view: Some(&mut view),
            ..Default::default()
        };
        let i = world
            .create_object_with_script_effects_checked(
                "SupplyWarehouse",
                Team::Neutral,
                Vec3::new(100., 0., 100.),
                None,
                &mut effects,
            )
            .unwrap()
            .expect("retail warehouse");
        assert!(world.set_host_object_name(i, "Depot"));
        depot_ids.push(i);
        if index == 0 {
            control_ids = Some([("SupplyDock", "Dock"), ("SupplyPile", "Pile")].map(
                |(template, name)| {
                    let id = world
                        .create_object_with_script_effects_checked(
                            template,
                            Team::Neutral,
                            Vec3::new(140., 0., 100.),
                            None,
                            &mut effects,
                        )
                        .unwrap()
                        .expect("retail supply control");
                    assert!(world.set_host_object_name(id, name));
                    id
                },
            ));
        }
        world.initialize_receiving_named_cache_for_fixture();
    }
    assert_eq!(depot_ids[0], depot_ids[1]);
    let id = depot_ids[0];
    // Only the second draw is W3DSupplyDraw. Start stock is 400 in both
    // worlds, but the warehouse constructor runs before Drawable admission.
    let read = |pipe: &RenderPipeline| pipe.observe_native_supply_draw(id, 1).unwrap();
    assert_eq!(read(&pipelines[0]).0, None);
    assert_eq!(read(&pipelines[0]).1.len(), 35);
    assert!(read(&pipelines[0]).2.is_empty());
    assert!(
        assets
            .lock()
            .unwrap()
            .cached_w3d_render_object_prototype("ZBSupplyWH_B")
            .is_none(),
        "the warehouse mesh must already draw before the pristine cache is admitted",
    );
    assert!(
        pipelines[0]
            .observe_native_supply_draw(id, 0)
            .unwrap()
            .2
            .is_empty()
    );

    for (receiver, boxes, shown) in [(0, 200, 18), (1, 100, 9), (0, 400, 35)] {
        let world = &mut worlds[receiver];
        let pipeline = &mut pipelines[receiver];
        {
            let (_, _, drawables) = clients[receiver].split_frame_snow_and_drawable_owner();
            let mut view = NativeRendererViewEffects::new(
                pipeline.borrow_native_installed_poses(),
                &mut graphics,
                drawables,
                EPOCH,
                0,
                receiving_native_drawable_policy(),
                &mut retirement,
            );
            let cash = boxes * world.supply_box_value();
            assert!(world.apply_warehouse_set_value_with_effects(
                "Depot",
                cash,
                &mut ScriptPresentationEffects {
                    view: Some(&mut view),
                    ..Default::default()
                },
            ));
        }
        let (latch, visible, writes) = read(pipeline);
        assert_eq!(latch, Some((35, shown)));
        assert!(
            assets
                .lock()
                .unwrap()
                .cached_w3d_render_object_prototype("ZBSupplyWH_B")
                .is_some(),
            "the first real supply status must resolve the exact authored prototype",
        );
        assert_eq!(visible.len(), shown as usize);
        assert!(visible.contains(&format!("SUP{shown:02}")));
        if shown != 35 {
            assert!(!visible.contains(&format!("SUP{:02}", shown + 1)));
            assert_eq!(writes.len(), (35 - shown) as usize);
        }
        assert_eq!(world.host_object(id).unwrap().warehouse_boxes(), boxes);
        if receiver == 1 {
            assert_eq!(read(&pipelines[0]).0, Some((35, 18)));
        }
    }
    assert_eq!(read(&pipelines[1]).0, Some((35, 9)));

    let [dock, pile] = control_ids.unwrap();
    for (name, id, module, boxes, total, shown) in
        [("Dock", dock, 1, 200, 64, 32), ("Pile", pile, 0, 75, 0, 0)]
    {
        let pipeline = &mut pipelines[0];
        assert!(
            pipeline
                .observe_native_supply_draw(id, module)
                .unwrap()
                .0
                .is_none()
        );
        let world = &mut worlds[0];
        {
            let (_, _, drawables) = clients[0].split_frame_snow_and_drawable_owner();
            let mut view = NativeRendererViewEffects::new(
                pipeline.borrow_native_installed_poses(),
                &mut graphics,
                drawables,
                EPOCH,
                0,
                receiving_native_drawable_policy(),
                &mut retirement,
            );
            assert!(world.apply_warehouse_set_value_with_effects(
                name,
                boxes * world.supply_box_value(),
                &mut ScriptPresentationEffects {
                    view: Some(&mut view),
                    ..Default::default()
                },
            ));
        }
        let (latch, visible, writes) = pipeline.observe_native_supply_draw(id, module).unwrap();
        assert_eq!(latch, Some((total, shown)));
        assert_eq!(visible.len(), shown as usize);
        assert_eq!(writes.len(), (total - shown) as usize);
    }

    // A native snapshot replaces an already drawn SupplyDock at the same ID
    // with a SupplyWarehouse. The peer keeps its own 35-child, 9-shown latch.
    let mut sender = GameLogic::new();
    stock.admit(&mut sender).unwrap();
    sender.add_player(Player::new(0, Team::USA, "Local", true));
    let saved_id = sender
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(160., 0., 100.))
        .unwrap();
    let full_id = sender
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(200., 0., 100.))
        .unwrap();
    assert_eq!(saved_id, id);
    assert!(sender.set_host_object_name(saved_id, "SavedDepot"));
    sender.initialize_receiving_named_cache_for_fixture();
    assert!(sender.apply_warehouse_set_value("SavedDepot", 200 * sender.supply_box_value()));
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&sender).unwrap();

    for client_xfer in [false, true] {
        let mut staged = GameLogic::new();
        stock.admit(&mut staged).unwrap();
        staged.add_player(Player::new(0, Team::USA, "Local", true));
        let mut candidate = super::super::map_native_admission::NativeMapCandidate::with_epoch(EPOCH);
        let mut attempt = candidate
            .attempt(
                pipelines[0].borrow_native_draw_services(),
                &mut graphics,
                0,
                receiving_native_drawable_policy(),
                &mut retirement,
                None,
            )
            .unwrap();
        let outgoing = staged
            .create_object_with_script_effects_checked(
                "SupplyDock",
                Team::Neutral,
                Vec3::new(80., 0., 100.),
                None,
                &mut attempt.effects(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(outgoing, id);
        let old = staged.current_native_slave_source(id, 0).unwrap();
        assert_eq!(old.template_name, "SupplyDock");
        staged
            .clear_all_objects_with_effects_checked(&mut attempt.effects())
            .unwrap();
        staged.begin_saved_snapshot_admission().unwrap();
        builder.restore_from_snapshot(&snapshot, &mut staged).unwrap();
        let incoming = staged.current_native_slave_source(id, 0).unwrap();
        assert_ne!(incoming.identity, old.identity);
        assert_eq!(incoming.template_name, "SupplyWarehouse");
        attempt.admit_restored_object_drawables(&mut staged, None).unwrap();
        if !client_xfer {
            staged
                .post_process_restored_supply_warehouses(&mut attempt.effects())
                .unwrap();
        }
        drop(attempt);
        let mut receiver = GameClient::new().unwrap();
        candidate
            .install_owned_worlds(&mut receiver, &mut pipelines[0])
            .map_err(|(reason, _)| reason)
            .unwrap();

        if client_xfer {
            // The attached fresh Drawable still has every native child and no
            // supply latch. Importing its real Client payload retires its
            // binding and leaves the next key unadopted until postprocess.
            assert_eq!(read(&pipelines[0]).0, None);
            assert!(read(&pipelines[0]).2.is_empty());
            let archive = receiver.capture_archive_with_owned_auxiliaries(&[]).unwrap();
            let pre_xfer = receiver
                .presentation_direct_drawable_state(EPOCH, id.0)
                .unwrap()
                .binding_key;
            let policy = super::super::native_view_effects::receiving_native_drawable_policy_for(&staged);
            let (content, colors) = staged.drawable_restore_inputs(false);
            receiver
                .restore_from_archive_with_receiving_content_and_indicator_colors(
                    &archive, content, policy, colors,
                )
                .unwrap();
            assert!(receiver.presentation_direct_drawable_state(EPOCH, id.0).is_none());
            let (_, _, drawables) = receiver.split_frame_snow_and_drawable_owner();
            let mut view = NativeRendererViewEffects::new(
                pipelines[0].borrow_native_installed_poses(),
                &mut graphics,
                drawables,
                EPOCH,
                0,
                policy,
                &mut retirement,
            );
            view.adopt_saved_supply_warehouse_drawables(&staged).unwrap();
            staged
                .post_process_restored_supply_warehouses(&mut ScriptPresentationEffects {
                    view: Some(&mut view),
                    ..Default::default()
                })
                .unwrap();
            assert_ne!(
                receiver.presentation_direct_drawable_state(EPOCH, id.0).unwrap().binding_key,
                pre_xfer
            );
        }

        let (latch, visible, writes) = read(&pipelines[0]);
        assert_eq!(latch, Some((35, 18)));
        assert_eq!(visible.len(), 18);
        assert_eq!(writes.len(), 17);
        assert_eq!(staged.host_object(id).unwrap().warehouse_boxes(), 200);
        let full = pipelines[0].observe_native_supply_draw(full_id, 1).unwrap();
        assert_eq!(full.0, Some((35, 35)));
        assert_eq!(full.1.len(), 35);
        assert!(full.2.is_empty());
        assert_eq!(staged.host_object(full_id).unwrap().warehouse_boxes(), 400);
        assert_eq!(read(&pipelines[1]).0, Some((35, 9)));
        assert_eq!(worlds[1].host_object(id).unwrap().warehouse_boxes(), 100);
    }

    // Use real warehouse and dock prototypes to distinguish the active
    // RenderObj from the logical CARRYING selection on the same Drawable.
    let mut swapping_world = GameLogic::new();
    swapping_world.admit_object_ini_sources([(
        "supply-swap.ini".into(),
        r#"
Object SupplySwapWarehouse
    KindOf = STRUCTURE SUPPLY_SOURCE
    Body = ActiveBody BodyTag
        MaxHealth = 100
        InitialHealth = 100
    End
    Behavior = SupplyWarehouseDockUpdate DockTag
        StartingBoxes = 400
    End
    Draw = W3DSupplyDraw SupplyDrawTag
        DefaultConditionState
            Model = ZBSupplyDK_B
        End
        ConditionState = CARRYING
            Model = ZBSupplyWH_B
        End
        ConditionState = CARRYING USER_1
            Model = ZBSupplyWH_B
            ShowSubObject = ZBSupplyWH_B.SUP19
        End
        ExtraPublicBone = SUP
        SupplyBonePrefix = SUP
    End
End
"#.into(),
    )]).unwrap();
    swapping_world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut swapping_client = GameClient::new().unwrap();
    // Keep the actual app asset service and native WGPU owner. Retire existing
    // test bindings before this separate scenario reuses the same engine.
    pipelines[0].install_native_draw_world(Default::default());
    let pipeline = &mut pipelines[0];
    let swapping_id = {
        let (_, _, drawables) = swapping_client.split_frame_snow_and_drawable_owner();
        let mut view = NativeRendererViewEffects::new(
            pipeline.borrow_native_installed_poses(),
            &mut graphics,
            drawables,
            EPOCH,
            0,
            receiving_native_drawable_policy(),
            &mut retirement,
        );
        swapping_world
            .create_object_with_script_effects_checked(
                "SupplySwapWarehouse",
                Team::Neutral,
                Vec3::new(100., 0., 100.),
                None,
                &mut ScriptPresentationEffects {
                    view: Some(&mut view),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap()
    };
    let observe = |pipeline: &RenderPipeline| pipeline.observe_native_supply_draw(swapping_id, 0).unwrap();
    assert!(observe(pipeline).0.is_none());
    assert_eq!(observe(pipeline).1.len(), 64);
    let status = |boxes: i32,
                  world: &mut GameLogic,
                  client: &mut GameClient,
                  pipeline: &mut RenderPipeline,
                  graphics: &mut GraphicsSystem,
                  retirement: &mut game_client::core::game_client::NativeParticleRetirementService| {
        let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
        let mut view = NativeRendererViewEffects::new(
            pipeline.borrow_native_installed_poses(),
            graphics,
            drawables,
            EPOCH,
            0,
            receiving_native_drawable_policy(),
            retirement,
        );
        assert!(world.apply_warehouse_set_value_to_object_with_effects(
            swapping_id,
            boxes * world.supply_box_value(),
            &mut ScriptPresentationEffects {
                view: Some(&mut view),
                ..Default::default()
            }
        ));
    };
    status(200, &mut swapping_world, &mut swapping_client, pipeline, &mut graphics, &mut retirement);
    let (latch, visible, writes) = observe(pipeline);
    assert_eq!(latch, Some((35, 18)));
    assert_eq!(visible.len(), 18);
    assert_eq!(writes.len(), 17, "first latch edits the new 35-child RenderObj");
    assert!(visible.contains(&"SUP18".to_owned()));
    assert!(!visible.contains(&"SUP19".to_owned()));

    let carrying = swapping_world.current_native_slave_source(swapping_id, 0).unwrap();
    use game_engine::common::bit_flags::ModelConditionFlags;
    let carry = 1u128 << ModelConditionFlags::CARRYING;
    let user = 1u128 << ModelConditionFlags::USER_1;
    assert_ne!(carrying.condition_bits & carry, 0, "live projection preserves the receiving bit");
    for bits in [carrying.condition_bits | user, carrying.condition_bits] {
        let mut poses = pipeline.borrow_native_installed_poses();
        poses.mark_receiving_drawable_conditions(&carrying, bits, &mut graphics);
        poses.consume_native_camera_conditions(swapping_id, &mut graphics);
        let (latch, visible, writes) = observe(pipeline);
        assert_eq!(latch, Some((35, 18)));
        assert_eq!(visible.len(), 19);
        assert!(visible.contains(&"SUP19".to_owned()));
        assert!(!visible.contains(&"SUP20".to_owned()));
        assert_eq!(writes.len(), 17, "full/leaf alias keeps just one latest target");
    }

    status(0, &mut swapping_world, &mut swapping_client, pipeline, &mut graphics, &mut retirement);
    let (latch, visible, writes) = observe(pipeline);
    assert_eq!(latch, Some((35, 0)));
    assert_eq!(visible, ["SUP19"], "a later delta does not touch SUP19");
    assert_eq!(writes.len(), 35, "later decrement still edits the old 35-child RenderObj");
    pipeline.borrow_native_installed_poses().consume_native_camera_conditions(swapping_id, &mut graphics);
    let (latch, visible, writes) = observe(pipeline);
    assert_eq!(latch, Some((35, 0)));
    assert_eq!(visible.len(), 64);
    assert!(writes.is_empty(), "replacement inherits no writes from the retired RenderObj");
}

#[test]
#[ignore = "requires native WGPU for consecutive submitted frames"]
fn retained_scene_keeps_drawing_the_ground_between_ticks() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 64,
        height: 64,
        ..Default::default()
    })
    .unwrap();
    let (device, queue, color_format, depth_format) = {
        let engine = engine.lock();
        (
            engine.device(),
            engine.queue(),
            engine.color_format(),
            engine.depth_format(),
        )
    };
    let mut graphics =
        GraphicsSystem::new(device.clone(), queue.clone(), color_format, depth_format).unwrap();
    // The worker may replace an HTree while we still present the previous
    // generation. Retained skinning must resolve both model keys unchanged.
    graphics.cache_model_aliases(
        "Ranger",
        "RangerAlias",
        &std::sync::Arc::new(model("Ranger", 3.)),
    );
    let retained = graphics.retained_view();
    let source = retained.get_model("RangerAlias").unwrap();
    assert!(Arc::ptr_eq(source, graphics.get_model("Ranger").unwrap()));
    graphics.cache_model("Ranger".into(), model("Ranger", 9.));
    assert!(Arc::ptr_eq(source, retained.get_model("Ranger").unwrap()));
    let pivot = |g: &GraphicsSystem| {
        g.get_model("Ranger").unwrap().hierarchy.as_ref().unwrap().pivots[1].translation[0]
    };
    assert_eq!(pivot(&retained), 3.);
    assert_eq!(pivot(&graphics.retained_view()), 9.);
    drop(retained);
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let map = game_client::terrain::height_map::HeightMap::new(8, 8, 159.375, 10.);
    let mut terrain = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
    terrain.load_heightmap_from_data(map, None, None).unwrap();
    terrain.set_skybox_enabled(false);
    pipeline.install_native_terrain_cpu(Some(terrain));

    let mut world = GameLogic::new();
    let mut client = GameClient::new().unwrap();
    let mut bridge = game_client::render_bridge::RenderBridge::new();
    let mut modes = super::super::mouse::LookAtHostModes::default();
    let snow = game_client::snow::SnowRenderState {
        manager: Default::default(),
        definition: Default::default(),
    };
    let projection = glam::camera::rh::proj::directx::orthographic(-32., 32., -32., 32., 1., 200.);
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let meta = super::super::tick_meta::capture_published_tick_meta_from_logic(
        &mut world, &frame, EPOCH, 0, false, true,
    );
    let captured = super::super::native_frame_receiver::DrawView::from_session_view(&world.view.session_view);
    let map = Arc::downgrade(world.services.world_services.terrain());
    drop(world);
    assert!(map.upgrade().is_none(), "a retained frame cannot keep live terrain");
    pipeline.set_presentation_frame(Some(Arc::new(frame)));
    let mut draw = |reuse, x| {
        let eye = Vec3::new(x, 100., 32.);
        let view = glam::camera::rh::view::look_at_mat4(eye, eye.with_y(0.), Vec3::NEG_Z);
        let mut receiver = super::super::native_frame_receiver::NativeFrameReceiver {
            ground: &Default::default(),
            view: captured.clone(),
            terrain: meta.terrain.as_ref().unwrap().for_draw(),
            shroud: None,
            feedback: Default::default(),
            drawables: Some(client.borrow_native_drawable_owner()),
            look_at_modes: &mut modes,
            world_bounds: (Vec3::splat(-100.), Vec3::splat(100.)),
            slave_source: None,
            slave_binding_key: None,
            host_epoch: EPOCH,
            logic_frame: 0,
            use_shadow_decals: false,
        };
        pipeline.set_reuse_collected_items(reuse);
        pipeline
            .execute(
                &mut graphics,
                crate::graphics::render_pipeline::RenderFrame {
                    view: &view,
                    projection: &projection,
                    eye,
                    ..crate::graphics::render_pipeline::RenderFrame::for_test(&mut bridge, &mut receiver, &snow, 0)
                },
                None,
            )
            .unwrap();
        // A center scanline catches a clear-only frame even when meshes still draw.
        let row = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ground scanline"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x: 0, y: 32, z: 0 },
                ..engine
                    .lock()
                    .headless_color_texture()
                    .unwrap()
                    .as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &row,
                layout: Default::default(),
            },
            wgpu::Extent3d {
                width: 64,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        encoder.map_buffer_on_submit(&row, wgpu::MapMode::Read, .., |result| result.unwrap());
        queue.submit([encoder.finish()]);
        row
    };
    // Submit the whole sequence before waiting. Per-draw waits would hide
    // ordering faults when successive draws reuse the same GPU resources.
    let ground = draw(false, 32.);
    let repeats = [true, true, false, true].map(|reuse| (reuse, draw(reuse, 32.)));
    let pan: Vec<_> = [false, true, true, false, true, true, true, false]
        .into_iter().enumerate().map(|(step, reuse)| {
            let x = 8 + 2 * step;
            (reuse, x, draw(reuse, x as f32))
        }).collect();

    // A script can show a tick's endpoint while the display keeps running
    // at 120 Hz. Thawing before a fresh publication must leave it there.
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("RenderLimit.txt"), "120").unwrap();
    let mut clock = super::super::render_limit::RenderLimit::load(root.path());
    let start = crate::platform::MonotonicInstant::now();
    let tick = std::time::Duration::from_nanos(33_333_332);
    clock.begin(start, Some((EPOCH, tick)));
    clock.begin_camera_tick(Vec3::new(8., 100., 32.));
    let thaw = [1, 2, 3].map(|step| {
        let now = start + (tick / 4) * step;
        assert!(clock.due(now));
        let phase = clock.published_alpha(17, Some(start), now, true);
        let frozen = clock.hold_frozen_draw(EPOCH, Some(17), false, step == 2);
        let eye = clock.present_camera(Vec3::new(16., 100., 32.), phase, !frozen);
        draw(step != 1, eye.x)
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let pixels = |row: wgpu::Buffer| row.slice(..).get_mapped_range().unwrap().to_vec();
    let ground = pixels(ground);
    assert!(
        ground
            .chunks_exact(4)
            .filter(|p| p[..3].iter().any(|&v| v > 10))
            .count()
            > 32
    );
    for (reuse, row) in repeats {
        assert_eq!(pixels(row), ground, "scene reuse = {reuse}");
    }

    // Pan parallel to the scanline. One world unit is one pixel in this
    // projection. Track the boundary itself so a stale frame cannot pass
    // merely because the submission clock and camera metadata advanced.
    let edge = |row| {
        let line = pixels(row);
        line.chunks_exact(4).position(|p| p[..3] != line[..3])
    };
    for (reuse, x, row) in pan {
        assert_eq!(edge(row), Some(32 - x), "eye x={x}, reuse = {reuse}");
    }
    assert_eq!(thaw.map(edge), [Some(22), Some(16), Some(16)]);
}
