//! Actual GameClient → receiving RenderPipeline lifecycle regression.
//! Synthetic immutable art; no rendered-match or whole-game parity claim.
use super::*;
use crate::assets::models::test_animation::{motion, raw_animation, visibility};
use crate::assets::{W3dAnimation, W3dHierarchy, W3dPivot};
use crate::game_logic::{GameLogic, Object, ObjectId, Team, ThingTemplate};
use crate::presentation_frame::{PresentationFrame, UnitRenderInput};
use game_client::core::game_client::{GameClient, PresentationDrawableSync};

const ID: ObjectId = ObjectId(42);
const DRAW: &str = "Draw = W3DModelDraw First\n DefaultConditionState\n Model = CameraModel\n Animation = TREE.MOVE\n AnimationMode = LOOP\n End\n ConditionState = MOVING\n Model = CameraModel\n Animation = TREE.MOVE\n AnimationMode = LOOP\n End\nEnd\n";

fn template(draw: &str) -> ThingTemplate {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            &format!("Object NativeReceiver\n{draw}End\n"),
            "receiver.ini",
        )
        .unwrap();
    let definition = parser.get_definition("NativeReceiver").unwrap();
    let mut template = ThingTemplate::new("NativeReceiver");
    template.set_authored_draw_models(definition.model_name.as_deref(), &definition.draw_modules);
    template
}
fn admit(world: &mut GameLogic, draw: &str, x: f32) {
    let mut object = Object::new(template(draw), ID, Team::USA);
    object.set_position(Vec3::new(x, 5., 7.));
    world.add_object(object);
}
fn source(world: &mut GameLogic) -> UnitRenderInput {
    let frame = PresentationFrame::try_build_from_logic(world, 0).unwrap();
    frame
        .native_resident_drawable_inputs()
        .into_iter()
        .find(|unit| unit.id == ID)
        .unwrap()
}
fn model() -> W3DModel {
    let mut model = W3DModel::new("CameraModel".into());
    model.hierarchy = Some(W3dHierarchy {
        name: "TREE".into(),
        pivot_fixups: vec![],
        pivots: vec![
            W3dPivot {
                name: "ROOT".into(),
                parent_idx: u32::MAX,
                translation: [0.; 3],
                euler_angles: [0.; 3],
                rotation: [0., 0., 0., 1.],
            },
            W3dPivot {
                name: "CAMERA".into(),
                parent_idx: 0,
                translation: [0.; 3],
                euler_angles: [0.; 3],
                rotation: [0., 0., 0., 1.],
            },
        ],
    });
    model.hlods.push(crate::assets::W3dHlod {
        version: 0x0001_0000,
        name: "CAMERA_MODEL".into(),
        hierarchy_name: "TREE".into(),
        lods: vec![crate::assets::W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: vec![],
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    model.animations.push(raw_animation(
        "MOVE",
        "TREE",
        4,
        1,
        vec![motion(1, 0, 0, 3, vec![0., 10., 20., 30.])],
        vec![],
    ));
    model
}
// Only fixture payload construction. Admission and all mutable lifecycle state
// go through actual GameClient and the production native receiver methods.
fn entry(unit: &UnitRenderInput) -> PresentationDrawableSync {
    PresentationDrawableSync {
        receiving_science_player: None,
        object_id: ID.0,
        ambient_audio_locality: None,
        host_epoch: 19,
        resident: true,
        visual_template_name: unit.template_name.clone(),
        template_name: unit.template_name.clone(),
        position: unit.position.to_array(),
        orientation: 0.,
        float_yaw: 0.,
        float_pitch: 0.,
        destroyed: false,
        model_condition_bits: unit.conditions.model_condition_bits,
        body_damage_state: 0,
        kind_names: Arc::new(vec![]),
        team_color: [1.; 4],
        hotkey_group: -1,
        effectively_stealthed: false,
        scene_hidden_by_stealth: false,
        health_current: 100.,
        health_max: 100.,
        selected: false,
        veterancy_level: 0,
        under_construction: false,
        construction_percent: 0.,
        sold: false,
        ammo_pip_total: 0,
        ammo_pip_full: 0,
        occupant_count: 0,
        max_garrison: 0,
        disabled: false,
        is_carbomb: false,
        bomb_type: 0,
        bomb_timer_seconds: 0,
        weapon_bonus_enthusiastic: false,
        weapon_bonus_subliminal: false,
        show_healing: false,
        healing_icon_type: 0,
        garrisoned_ids: vec![],
        emoticon_name: String::new(),
        emoticon_frames_left: 0,
        formation_id: 0,
        caption: String::new(),
        module_admission:
            game_client::core::game_client::PresentationModuleAdmission::Compatibility,
        draw_logic_frame: 0,
        draw_indicator_color: [0, 0, 0],
        draw_physics: Default::default(),
        draw_velocity_magnitude_squared: 0.0,
        draw_module_names: Arc::new(vec!["W3DModelDraw".into()]),
        health_box_width: 0.,
        health_box_z_offset: 0.,
    }
}
fn sync(
    client: &mut GameClient,
    pipeline: &mut RenderPipeline,
    graphics: &mut GraphicsSystem,
    unit: &UnitRenderInput,
    sync_ms: u32,
) {
    pipeline.observe_animation_sync(sync_ms);
    client
        .sync_presentation_drawables_observed([entry(unit)], sync_ms, |event| {
            pipeline.receive_native_drawable_mutation(event, Some(unit), graphics);
        })
        .unwrap();
}
fn eye(
    pipeline: &mut RenderPipeline,
    graphics: &mut GraphicsSystem,
    unit: &UnitRenderInput,
    bone: &str,
) -> Result<Vec3, NativeCameraPoseUnavailable> {
    let first = unit.first_object_draw().unwrap().unwrap();
    pipeline.consume_native_camera_conditions(ID, graphics);
    pipeline
        .native_installed_camera_pose(ID, first.module_index, bone)
        .map(|matrix| matrix.w_axis.truncate())
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated receiver acceptance"]
fn scaled_actor_particles_read_the_installed_animated_bone() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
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
    let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format).unwrap();
    graphics.cache_model(
        crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel"),
        model(),
    );
    let mut pipeline = RenderPipeline::initialize(engine, &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut world = GameLogic::new();
    admit(&mut world, DRAW, 103.);
    // Retail AmphibiousTransport uses a 0.7 Drawable scale with an animated
    // W3DModelDraw and named ParticleSysBone attachments.
    world.host_object_mut(ID).unwrap().display.appearance.drawable_instance_scale = 0.7;
    let unit = source(&mut world);
    sync(&mut client, &mut pipeline, &mut graphics, &unit, 0);
    let source = world.current_native_slave_source(ID, 0).unwrap();
    let key = client
        .borrow_native_drawable_owner()
        .binding_key(19, ID.0)
        .unwrap();
    pipeline
        .admit_native_drawable_binding(&source.identity, key)
        .unwrap();
    pipeline.observe_animation_sync(1000);
    let transforms = pipeline
        .borrow_native_installed_poses()
        .sample_current_client_bone_transforms(&source, key, "CAMERA", 0, 1, &mut graphics)
        .unwrap();
    assert_eq!(transforms.len(), 1);
    // HTreeClass::Scale scales frame-one's ten-unit translation, then
    // W3DModelDraw's particle lookup applies the Drawable scale to the pose.
    assert!((transforms[0].w_axis.x - 4.9).abs() < 1e-5);
    assert!((transforms[0].x_axis.x - 0.7).abs() < 1e-5);
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated receiver acceptance"]
fn detonation_fx_samples_first_armed_draw_module_and_preserves_birth_identity() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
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
    let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format).unwrap();
    graphics.cache_model(
        crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel"),
        model(),
    );
    let mut pipeline = RenderPipeline::initialize(engine, &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut world = GameLogic::new();
    let recoil_draw = DRAW.replace(
        " Model = CameraModel",
        " Model = CameraModel
 WeaponRecoilBone = PRIMARY CAMERA",
    );
    let armed_draw = recoil_draw.replace(" First", " Second").replace(
        " Model = CameraModel",
        " Model = CameraModel
 WeaponFireFXBone = PRIMARY CAMERA",
    );
    let last_draw = recoil_draw.replace(" First", " Third");
    let draws = format!("{recoil_draw}{armed_draw}{last_draw}");
    admit(&mut world, &draws, 103.0);
    let render_unit = source(&mut world);
    sync(&mut client, &mut pipeline, &mut graphics, &render_unit, 0);
    let actor = world.current_native_slave_source(ID, 0).unwrap();
    let drawable = client
        .borrow_native_drawable_owner()
        .direct_drawable_state(19, ID.0)
        .unwrap();
    pipeline
        .admit_native_drawable_binding(&actor.identity, drawable.binding_key)
        .unwrap();
    pipeline.observe_animation_sync(1000);
    let mut poses = pipeline.borrow_native_installed_poses();
    let phase = |poses: &super::native_pose_loan::NativeInstalledPoseLoan<'_>, module| {
        poses.drawable_visual_states[&(actor.identity.owner_id(), module)].recoil_slots[0]
            .first()
            .map(|recoil| recoil.phase)
    };
    let started = Some(crate::save_load::snapshot::ClientDrawableRecoilPhase::RecoilStart);
    let current = poses
        .begin_detonation_draw(&actor, drawable, None, true, &mut graphics)
        .unwrap()
        .expect("the second Draw module owns the authored FX pivot");
    assert_eq!(current.pose.w_axis.truncate(), Vec3::new(113.0, 5.0, 7.0));
    assert_eq!(current.module_index, 1);
    assert_eq!(phase(&poses, 0), started);
    assert_ne!(phase(&poses, 1), started);
    assert_ne!(phase(&poses, 2), started);
    poses.finish_detonation_draw(&actor.identity, drawable.binding_key, current);
    assert_eq!(phase(&poses, 1), started);
    assert_ne!(phase(&poses, 2), started);
    let earlier = Mat4::from_translation(Vec3::new(40.0, 5.0, 7.0));
    let captured = poses
        .begin_detonation_draw(&actor, drawable, Some(earlier), true, &mut graphics)
        .unwrap()
        .unwrap();
    assert_eq!(captured.pose.w_axis.truncate(), Vec3::new(50.0, 5.0, 7.0));
    let hidden = game_client::core::game_client::PresentationDirectDrawableState {
        scene_effectively_hidden: true,
        ..drawable
    };
    assert_eq!(
        poses
            .begin_detonation_draw(&actor, hidden, Some(earlier), true, &mut graphics)
            .unwrap()
            .unwrap()
            .pose,
        earlier,
    );
    assert!(
        poses
            .begin_detonation_draw(&actor, drawable, None, false, &mut graphics)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        phase(&poses, 2),
        started,
        "null FX must visit the final Draw module"
    );

    let mut peer = GameLogic::new();
    admit(&mut peer, &draws, 3.0);
    let foreign = peer.current_native_slave_source(ID, 0).unwrap();
    assert!(
        poses
            .begin_detonation_draw(&foreign, drawable, None, true, &mut graphics)
            .is_err()
    );
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated receiver acceptance"]
fn real_receiver_owns_constructor_dirty_setters_and_peer_reset_lifetimes_before_draw() {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .expect("native receiver acceptance requires a headless device");
    let _engine_scope = engine.clone();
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
    let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format).unwrap();
    // Production canonicalization preserves authored case; the cache is an
    // exact-key map, so lowercase-only fixture insertion is a missing asset.
    graphics.cache_model(
        crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel"),
        model(),
    );
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut peer_pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut peer_client = GameClient::new().unwrap();
    let mut a = GameLogic::new();
    admit(&mut a, DRAW, 3.);
    let mut b = GameLogic::new();
    admit(&mut b, DRAW, 103.);
    let initial = source(&mut a);
    let selected = initial.first_object_draw().unwrap().unwrap();
    let asset = graphics
        .get_model(&crate::assets::mesh_asset_resolve::canonical_model_key(
            &selected.model_key,
        ))
        .expect("synthetic art must be admitted through the exact production model key");
    assert!(
        asset
            .local_animation_binding_for_draw_identity(&selected.animations[0].name)
            .is_some()
    );
    assert_eq!(initial.mesh_scale, 1.);
    sync(&mut client, &mut pipeline, &mut graphics, &initial, 0);
    // Constructor installed its HAnim before any collect/Draw invocation.
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &initial, "CAMERA").unwrap(),
        Vec3::new(3., 5., 7.)
    );
    pipeline.observe_animation_sync(1000);
    // A valid hierarchy is not invalidated merely by observing a newer Sync.
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &initial, "CAMERA")
            .unwrap()
            .x,
        3.
    );
    a.set_fixture_object_position(ID, Vec3::new(3., 5., 7.));
    let moved = source(&mut a);
    sync(&mut client, &mut pipeline, &mut graphics, &moved, 1000);
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &moved, "CAMERA")
            .unwrap()
            .x,
        13.
    );
    let peer = source(&mut b);
    sync(
        &mut peer_client,
        &mut peer_pipeline,
        &mut graphics,
        &peer,
        2000,
    );
    assert_eq!(
        eye(&mut peer_pipeline, &mut graphics, &peer, "CAMERA")
            .unwrap()
            .x,
        103.
    );
    // Same frozen setter fact repeated through real mirror sync cannot advance A.
    sync(&mut client, &mut pipeline, &mut graphics, &moved, 2000);
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &moved, "CAMERA")
            .unwrap()
            .x,
        13.
    );
    let visual_world = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&a.services.world_services));
    let saved = pipeline.capture_client_drawable_snapshot(&visual_world);
    assert_eq!(saved.drawables.len(), 1);
    assert_eq!(saved.drawables[0].animation.as_ref().unwrap().frame, 1.);
    a.objects.get_mut(&ID).unwrap().status.moving = true;
    a.objects
        .get_mut(&ID)
        .unwrap()
        .refresh_model_condition_bits();
    let dirty = source(&mut a);
    sync(&mut client, &mut pipeline, &mut graphics, &dirty, 2000);
    assert!(
        pipeline.native_draw_world.drawable_visual_states[&(NativeDrawOwnerId::Actor(42), 0)]
            .native_pending_condition
            .is_some()
    );
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &dirty, "CAMERA")
            .unwrap()
            .x,
        3.
    );
    assert!(
        pipeline.native_draw_world.drawable_visual_states[&(NativeDrawOwnerId::Actor(42), 0)]
            .native_pending_condition
            .is_none()
    );
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &dirty, "MISSING").unwrap(),
        Vec3::ZERO
    );
    // Failed selection of a later interface must invalidate the old first pose,
    // even though first_object_draw still succeeds for that first module.
    let invalid = format!(
        "{DRAW}Draw = W3DModelDraw BadLater\n DefaultConditionState\n Model = CameraModel\n End\n ConditionState = NOT_A_MODEL_FLAG\n Model = CameraModel\n End\nEnd\n"
    );
    let invalid_template = template(&invalid);
    *a.objects.get_mut(&ID).unwrap().template_mut() = invalid_template;
    let invalid_source = source(&mut a);
    assert!(invalid_source.first_object_draw().is_ok());
    sync(
        &mut client,
        &mut pipeline,
        &mut graphics,
        &invalid_source,
        2500,
    );
    assert!(
        eye(&mut pipeline, &mut graphics, &invalid_source, "CAMERA").is_err(),
        "failed dirty flush cannot reuse old Ready pose"
    );
    *a.objects.get_mut(&ID).unwrap().template_mut() = template(DRAW);
    let recovered = source(&mut a);
    assert_eq!(
        recovered.conditions.model_condition_bits,
        invalid_source.conditions.model_condition_bits
    );
    sync(&mut client, &mut pipeline, &mut graphics, &recovered, 2500);
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &recovered, "CAMERA")
            .unwrap()
            .x,
        3.,
        "same bits and selected first identity must retry after rejected sibling admission"
    );
    // Reset/re-admission changes the frozen world/object lease even with same
    // mirror host epoch, numeric ObjectId, visual name, and pose revision.
    a.reset();
    admit(&mut a, DRAW, 203.);
    // A resident passenger is excluded by the visible mesh input query, but
    // its real Drawable still owns the saved HAnim and must serve a camera.
    a.add_object(Object::new(template(DRAW), ObjectId(99), Team::USA));
    a.objects.get_mut(&ID).unwrap().transit.contained_by = Some(ObjectId(99));
    let frame = Arc::new(PresentationFrame::try_build_from_logic(&mut a, 0).unwrap());
    assert!(!frame.unit_render_inputs().iter().any(|unit| unit.id == ID));
    let reset = frame
        .native_resident_drawable_inputs()
        .into_iter()
        .find(|unit| unit.id == ID)
        .unwrap();
    pipeline.set_presentation_frame(Some(frame));
    pipeline.queue_client_drawable_restore(saved);
    sync(&mut client, &mut pipeline, &mut graphics, &reset, 3000);
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &reset, "CAMERA")
            .unwrap()
            .x,
        213.,
        "first post-load camera query must observe saved frame1, not constructor frame0"
    );
    assert_eq!(
        eye(&mut peer_pipeline, &mut graphics, &peer, "CAMERA")
            .unwrap()
            .x,
        103.
    );
    // Exact first interface Model=None cannot fall through to visible module2.
    let none = "Draw = W3DModelDraw First\n DefaultConditionState\n Model = NONE\n End\nEnd\nDraw = W3DModelDraw VisibleLater\n DefaultConditionState\n Model = CameraModel\n End\nEnd\n";
    a.reset();
    admit(&mut a, none, 303.);
    let absent = source(&mut a);
    sync(&mut client, &mut pipeline, &mut graphics, &absent, 4000);
    assert_eq!(
        eye(&mut pipeline, &mut graphics, &absent, "CAMERA"),
        Err(NativeCameraPoseUnavailable::NoRenderObject)
    );
    assert!(matches!(
        pipeline.native_draw_world.drawable_visual_states[&(NativeDrawOwnerId::Actor(42), 1)]
            .installed_draw_pose,
        installed_draw_pose::InstalledDrawObject::Ready(_)
    ));
}

#[test]
fn actual_client_transform_observer_preserves_each_matrix_with_one_frozen_source_revision() {
    use super::installed_draw_pose::{InstalledDrawObject, InstalledDrawPose};
    use super::native_draw_source::NativeDrawSource;
    let mut world = GameLogic::new();
    admit(&mut world, DRAW, 3.);
    let unit = source(&mut world);
    let identity = unit.draw_playback_identity.as_ref().unwrap();
    let selected = unit.first_object_draw().unwrap().unwrap();
    let mut state = ObjectVisualState {
        native_host_identity: Some(identity.clone()),
        installed_draw_pose: InstalledDrawObject::Ready(InstalledDrawPose::created(
            Arc::new(model()),
            Mat4::IDENTITY,
            &selected,
            None,
        )),
        ..Default::default()
    };
    let mut client = GameClient::new().unwrap();
    let mut observations = Vec::new();
    for (position, angle) in [([11., 13., 17.], 0.7), ([23., 29., 31.], -0.3)] {
        let mut payload = entry(&unit);
        payload.position = position;
        payload.orientation = angle;
        client.sync_presentation_drawables_observed([payload], 321, |event| {
            if let game_client::core::game_client::PresentationDrawableMutation::TransformInstalled { transform, .. } = event {
                let expected = Mat4::from_cols_array_2d(&transform.elements).transpose();
                let InstalledDrawObject::Ready(pose) = &mut state.installed_draw_pose else { panic!() };
                pose.hierarchy_valid = true;
                NativeDrawSource::display(&unit).install_observed_transform(&mut state, transform);
                let InstalledDrawObject::Ready(pose) = &state.installed_draw_pose else { panic!() };
                assert_eq!(pose.world, expected);
                assert!(!pose.hierarchy_valid);
                assert_eq!(state.native_transform_revision, identity.native_pose().map(|(revision, _)| revision));
                observations.push(expected);
            }
        }).unwrap();
    }
    assert_eq!(observations.len(), 4);
    assert_ne!(
        observations[0], observations[1],
        "position and orientation callbacks are distinct source phases"
    );
    assert_ne!(observations[2], observations[3]);
    assert_eq!(state.native_drawable_transform, observations[3]);
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated receiver acceptance"]
fn same_named_w3d_receivers_keep_distinct_owned_models_and_caches() {
    use std::sync::{Arc, Mutex};

    fn source_bytes(x: f32) -> Vec<u8> {
        let mut bytes = crate::assets::models::tests::visibility_hlod_fixture();
        let original = b"NOT_A_MESH_NAME";
        let offset = bytes
            .windows(original.len())
            .position(|window| window == original)
            .unwrap();
        bytes[offset..offset + 16].fill(0);
        bytes[offset..offset + 6].copy_from_slice(b"CAMERA");
        // W3dPivotStruct: fixed name[16], parent u32, then translation.
        bytes[offset + 20..offset + 24].copy_from_slice(&x.to_le_bytes());
        bytes
    }

    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let scope_world = GameLogic::new();
        scope_world.with_own_services(|| {
            let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
                width: 32,
                height: 32,
                ..Default::default()
            }).expect("native receiver acceptance requires a headless device");
            let device = engine.lock().device();
            let queue = engine.lock().queue();
            let (color_format, depth_format) = {
                let engine = engine.lock();
                (engine.color_format(), engine.depth_format())
            };
            let first_root = tempfile::tempdir().unwrap();
            let second_root = tempfile::tempdir().unwrap();
            for (root, x) in [(&first_root, 3.0), (&second_root, 13.0)] {
                let directory = root.path().join("Art/W3D");
                std::fs::create_dir_all(&directory).unwrap();
                std::fs::write(directory.join("CameraModel.w3d"), source_bytes(x)).unwrap();
            }
            let make_manager = |root: &std::path::Path| {
                let mut manager = crate::assets::AssetManager::new().unwrap();
                pollster::block_on(manager.init(device.as_ref(), queue.as_ref())).unwrap();
                manager.archive_file_system_mut().set_local_search_roots([root.to_path_buf()]);
                Arc::new(Mutex::new(manager))
            };
            let first_assets = make_manager(first_root.path());
            let second_assets = make_manager(second_root.path());
            // A resident model must win over a later disk change for this
            // manager, without becoming the other receiver's same-name art.
            first_assets.lock().unwrap().load_w3d_model("CameraModel").unwrap();
            std::fs::write(first_root.path().join("Art/W3D/CameraModel.w3d"), source_bytes(23.0)).unwrap();
            let mut first_graphics = GraphicsSystem::new(
                device.clone(), queue.clone(), color_format, depth_format,
            ).unwrap();
            let mut second_graphics = GraphicsSystem::new(
                device.clone(), queue.clone(), color_format, depth_format,
            ).unwrap();
            let mut first_pipeline = RenderPipeline::initialize(engine.clone(), &first_graphics).unwrap();
            let mut second_pipeline = RenderPipeline::initialize(engine.clone(), &second_graphics).unwrap();
            // A request before the receiving owner is bound is deferred, not
            // negatively cached; the same pipeline must retry after binding.
            assert!(matches!(
                RenderPipeline::ensure_render_model_loaded(
                    None,
                    &mut first_pipeline.failed_model_resolutions,
                    &mut first_graphics,
                    "NativeReceiver",
                    "CameraModel",
                    &mut ModelLoading::Synchronous,
                ),
                RenderModelLoadResult::Deferred
            ));
            first_pipeline.bind_application_assets(Arc::clone(&first_assets));
            second_pipeline.bind_application_assets(Arc::clone(&second_assets));
            let mut first_client = GameClient::new().unwrap();
            let mut second_client = GameClient::new().unwrap();
            let mut first_world = GameLogic::new();
            let mut second_world = GameLogic::new();
            first_world.bind_application_assets(Arc::clone(&first_assets));
            second_world.bind_application_assets(Arc::clone(&second_assets));
            const DRAW_ONLY: &str = "Draw = W3DModelDraw First\n DefaultConditionState\n Model = CameraModel\n End\n ConditionState = MOVING\n Model = CameraModel\n End\nEnd\n";
            admit(&mut first_world, DRAW_ONLY, 0.);
            admit(&mut second_world, DRAW_ONLY, 0.);
            second_world.host_object_mut(ID).unwrap().status.moving = true;
            let first_source = source(&mut first_world);
            let second_source = source(&mut second_world);
            assert_eq!(first_source.first_object_draw().unwrap().unwrap().selected_condition_state_index, 0);
            assert_eq!(second_source.first_object_draw().unwrap().unwrap().selected_condition_state_index, 1);
            sync(&mut first_client, &mut first_pipeline, &mut first_graphics, &first_source, 0);
            let first_pose = eye(&mut first_pipeline, &mut first_graphics, &first_source, "CAMERA").unwrap();
            sync(&mut second_client, &mut second_pipeline, &mut second_graphics, &second_source, 0);
            let second_pose = eye(&mut second_pipeline, &mut second_graphics, &second_source, "CAMERA").unwrap();
            assert_ne!(first_pose, second_pose);
            assert_eq!(eye(&mut first_pipeline, &mut first_graphics, &first_source, "CAMERA").unwrap(), first_pose);

            let key = crate::assets::mesh_asset_resolve::canonical_model_key("CameraModel");
            let first_model = first_graphics.get_model(&key).expect("first receiver cached model");
            let second_model = second_graphics.get_model(&key).expect("second receiver cached model");
            assert_eq!(first_model.hierarchy.as_ref().unwrap().pivots[1].translation[0], 3.0);
            assert_eq!(second_model.hierarchy.as_ref().unwrap().pivots[1].translation[0], 13.0);
            assert_eq!(first_assets.lock().unwrap().get_cached_model("CameraModel").unwrap().hierarchy.unwrap().pivots[1].translation[0], 3.0);
            assert_eq!(second_assets.lock().unwrap().get_cached_model("CameraModel").unwrap().hierarchy.unwrap().pivots[1].translation[0], 13.0);
        });
    });
}
