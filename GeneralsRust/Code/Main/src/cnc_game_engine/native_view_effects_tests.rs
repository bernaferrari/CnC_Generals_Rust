//! Actual Client sync/key allocation and the strict production view backend.
//! Native WGPU resources, synthetic immutable art; no rendered-match claim.
use super::*;
use crate::game_logic::{GameLogic, Object, ObjectId, Team, ThingTemplate};
use crate::presentation_frame::PresentationFrame;
use game_client::core::game_client::{GameClient, PresentationDrawableSync};
const ID: ObjectId = ObjectId(42);
const EPOCH: u64 = 19;
fn admit(world: &mut GameLogic, x: f32) {
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content("Object StrictCameraOwner\n Draw = W3DModelDraw DrawTag\n DefaultConditionState\n Model = CameraModel\n End\n ConditionState = MOVING\n Model = MovingModel\n End\n End\nEnd\n","strict_camera.ini").unwrap();
    let definition = parser.get_definition("StrictCameraOwner").unwrap();
    let mut template = ThingTemplate::new("StrictCameraOwner");
    template.set_authored_draw_models(definition.model_name.as_deref(), &definition.draw_modules);
    let mut object = Object::new(template, ID, Team::USA);
    object.set_position(Vec3::new(x, 5., 7.));
    world.add_object(object);
}
fn model(name: &str, camera_x: f32) -> W3DModel {
    let mut model = W3DModel::new(name.into());
    let pivot = |name: &str, parent_idx, translation| crate::assets::W3dPivot {
        name: name.into(),
        parent_idx,
        translation,
        euler_angles: [0.; 3],
        rotation: [0., 0., 0., 1.],
    };
    model.hierarchy = Some(crate::assets::W3dHierarchy {
        name: "TREE".into(),
        pivot_fixups: vec![],
        pivots: vec![
            pivot("ROOT", u32::MAX, [0.; 3]),
            pivot("CAMERA", 0, [camera_x, 0., 0.]),
        ],
    });
    model.hlods.push(crate::assets::W3dHlod {
        version: 0x10000,
        name: name.into(),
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
    model
}
fn frame_source(world: &mut GameLogic) -> crate::presentation_frame::UnitRenderInput {
    PresentationFrame::try_build_from_logic(world, 0).unwrap()
        .native_resident_drawable_inputs()
        .into_iter()
        .find(|source| source.id == ID)
        .unwrap()
}
// Immutable synthetic host payload only; all constructor/bind/model/key/query
// behavior below uses the actual production Client and renderer operations.
fn entry(unit: &crate::presentation_frame::UnitRenderInput) -> PresentationDrawableSync {
    PresentationDrawableSync {
        receiving_science_player: None,
        object_id: ID.0,
        ambient_audio_locality: None,
        host_epoch: EPOCH,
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
    source: &crate::presentation_frame::UnitRenderInput,
) {
    client
        .sync_presentation_drawables_observed([entry(source)], 0, |event| {
            pipeline.receive_native_drawable_mutation(event, Some(source), graphics);
        })
        .unwrap();
    let key = client
        .presentation_direct_drawable_state(EPOCH, ID.0)
        .unwrap()
        .binding_key;
    pipeline
        .admit_native_drawable_binding(source.draw_playback_identity.as_ref().unwrap(), key)
        .unwrap();
}
fn sample(
    client: &mut GameClient,
    pipeline: &mut RenderPipeline,
    graphics: &mut GraphicsSystem,
    source: &NativeSlaveSource,
) -> SlaveCameraSample {
    let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    NativeRendererViewEffects::new(
        pipeline.borrow_native_installed_poses(),
        graphics,
        drawables,
        EPOCH,
        0,
        receiving_native_drawable_policy(),
        &mut retirement,
    )
    .sample_slave(source, "CAMERA")
}
fn pose(sample: SlaveCameraSample) -> Mat4 {
    match sample {
        SlaveCameraSample::Pose(pose) => pose,
        _ => panic!("strict current owner pose unavailable"),
    }
}

struct ActualFactoryProbe<'a, 'b> {
    runtime: &'a mut NativeRendererViewEffects<'b>,
    births: Vec<u32>,
}
impl NativeViewEffects for ActualFactoryProbe<'_, '_> {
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
        source: crate::game_logic::NativeFactoryDrawableSource,
        birth: game_client::core::game_client::NativeDrawableBirthContext,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<(), String> {
        let object = source.drawable.object_id;
        assert!(matches!(
            &source.drawable.module_admission,
            game_client::core::game_client::PresentationModuleAdmission::Authored(_)
        ));
        assert_eq!(source.render.identity.object_id(), object);
        assert_eq!(
            source.drawable.position, [0.0; 3],
            "this template has no onCreate pose mutation; caller placement follows birth"
        );
        assert!(
            self.runtime
                .drawables
                .binding_key(self.runtime.host_epoch, object)
                .is_none(),
            "actual factory callback must precede receiving Object association"
        );
        self.runtime
            .admit_factory_drawable(source, birth, content)?;
        assert!(
            self.runtime
                .drawables
                .binding_key(self.runtime.host_epoch, object)
                .is_some()
        );
        self.births.push(object);
        Ok(())
    }
}

fn receiving_factory_world() -> GameLogic {
    let text = "Object StrictFactoryOwner\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nDraw = W3DModelDraw DrawTag\nDefaultConditionState\nModel = CameraModel\nEnd\nEnd\nEnd\n";
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "strict-factory.ini".to_owned(),
                text.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
    world.require_native_drawable_owner();
    world
}

fn physical_retirement_world() -> GameLogic {
    let text = "Object StrictFactoryOwner\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nBehavior = DestroyDie DeleteTag\nEnd\nDraw = W3DModelDraw DrawTag\nDefaultConditionState\nModel = CameraModel\nEnd\nEnd\nEnd\nObject StrictNoDrawOwner\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n";
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "strict-retirement.ini".to_owned(),
                text.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
    world.require_native_drawable_owner();
    world
}
fn with_physical_retirement_view<R>(
    client: &mut GameClient,
    pipeline: &mut RenderPipeline,
    graphics: &mut GraphicsSystem,
    epoch: u64,
    run: impl FnOnce(&mut NativeRendererViewEffects<'_>) -> R,
) -> R {
    let (_, _, owner) = client.split_frame_snow_and_drawable_owner();
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let mut runtime = NativeRendererViewEffects::new(
        pipeline.borrow_native_installed_poses(),
        graphics,
        owner,
        epoch,
        0,
        receiving_native_drawable_policy(),
        &mut retirement,
    );
    run(&mut runtime)
}
fn birth_physical_retirement_actor(
    world: &mut GameLogic,
    name: &str,
    position: Vec3,
    client: &mut GameClient,
    pipeline: &mut RenderPipeline,
    graphics: &mut GraphicsSystem,
    epoch: u64,
) -> ObjectId {
    with_physical_retirement_view(client, pipeline, graphics, epoch, |runtime| {
        world
            .create_object_with_script_effects_checked(
                name,
                Team::USA,
                position,
                None,
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(&mut *runtime),
                    ..Default::default()
},
            )
            .unwrap()
            .unwrap()
    })
}

#[path = "native_physical_callback_tests.rs"]
mod native_physical_callback_tests;

#[path = "native_deletion_phase_tests.rs"]
mod native_deletion_phase_tests;

#[path = "native_airfield_sell_tests.rs"]
mod native_airfield_sell_tests;

fn exercise_scaffold_draw_particles(follows_animated_bone: bool) {
    use crate::assets::models::test_animation::{motion, raw_animation};
    use game_client::core::game_client::PresentationModuleAdmission;
    use game_client::effects::particle_manager::ParticleSystemTemplate;

    let _ = env_logger::builder().is_test(true).try_init();
    const SOURCE: &str = r#"
Object StrictCameraOwner
 KindOf = STRUCTURE IMMOBILE
 Body = StructureBody StructureBodyTag
  MaxHealth = 100
  InitialHealth = 100
 End
 Draw = W3DModelDraw OptionalDraw
  MinLODRequired = HIGH
  DefaultConditionState
   Model = BaseModel
  End
 End
 Draw = W3DModelDraw ScaffoldDraw
  DefaultConditionState
   Model = None
   TransitionKey = DOWN
  End
  ConditionState = PARTIALLY_CONSTRUCTED
   Model = ScaffoldModel
   Animation = TREE.RAISE
   AnimationMode = MANUAL
   Flags = START_FRAME_LAST
   TransitionKey = UP
   ParticleSysBone = CAMERA BuildSmoke
  End
  TransitionState = DOWN UP
   Model = ScaffoldModel
   Animation = TREE.RAISE
   AnimationMode = ONCE
   Flags = START_FRAME_FIRST
  End
  TransitionState = UP DOWN
   Model = ScaffoldModel
   Animation = TREE.RAISE
   AnimationMode = ONCE_BACKWARDS
   Flags = START_FRAME_LAST
  End
 End
End
"#;
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    let (device, queue, color_format, depth_format) = {
        let engine = engine.lock();
        (engine.device(), engine.queue(), engine.color_format(), engine.depth_format())
    };
    let mut graphics = GraphicsSystem::new(device, queue, color_format, depth_format).unwrap();
    let mut scaffold = model("ScaffoldModel", 0.);
    scaffold.animations.push(raw_animation(
        "RAISE", "TREE", 4, 1, vec![motion(1, 0, 0, 3, vec![0., 2., 4., 6.])], vec![],
    ));
    for (name, model) in [("BaseModel", model("BaseModel", 0.)), ("ScaffoldModel", scaffold)] {
        graphics.cache_model(crate::assets::mesh_asset_resolve::canonical_model_key(name), model);
    }
    let mut pipeline = RenderPipeline::initialize(engine, &graphics).unwrap();
    let mut world = GameLogic::new();
    let mut rules = world.lighting_rules_baseline().clone();
    rules.use_draw_module_lod = true;
    world.admit_lighting_rules_base(rules);
    let authored_source = if follows_animated_bone {
        SOURCE.replace(
            "Draw = W3DModelDraw ScaffoldDraw",
            "Draw = W3DModelDraw ScaffoldDraw\n  ParticlesAttachedToAnimatedBones = Yes",
        )
    } else {
        SOURCE.to_owned()
    };
    world.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "scaffold-gpu.ini".into(), authored_source,
        )]).unwrap(),
    ).unwrap();
    let template = world.definitions.templates["StrictCameraOwner"].clone();
    world.add_object(Object::new(template, ID, Team::USA));
    let mut client = GameClient::new().unwrap();
    client.borrow_native_drawable_owner().particle_systems_mut()
        .register_template(Arc::new(ParticleSystemTemplate::new("BuildSmoke".into())));
    let mut bridge = game_client::render_bridge::RenderBridge::new();
    let snow = game_client::snow::SnowRenderState {
        manager: Default::default(),
        definition: Default::default(),
    };
    let assets = crate::assets::AssetManager::new().unwrap();
    let mut modes = super::mouse::LookAtHostModes::default();
    let active = 1u128 << crate::game_logic::host_enum_table_residual::partially_constructed_model_bit();
    let mut installed_emitter = None;
    let visual_world = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&world.services.world_services));
    for (clock, bits) in [
        (0, 0), (10, active), (1010, active), (2010, active), (3010, active),
        (3011, active), (3012, active), (4000, active), (5000, active),
        (5001, active), (5010, 0),
    ] {
        let offset = if follows_animated_bone && clock >= 5000 { 27. } else { 0. };
        if follows_animated_bone {
            world.set_fixture_object_position(ID, Vec3::new(offset, 0., 0.));
        }
        let object = world.host_object_mut(ID).unwrap();
        object.set_status_under_construction(bits == active);
        object.work.construction.percent = if bits == active { 0.25 } else { 1.0 };
        if bits == active {
            object.set_under_construction_model_conditions(true);
        } else {
            object.clear_under_construction_model_conditions();
        }
        let frame = std::sync::Arc::new(PresentationFrame::try_build_from_logic(&mut world, 0).unwrap());
        let source = frame.native_resident_drawable_inputs().into_iter()
            .find(|source| source.id == ID).unwrap();
        let expected_destination = if bits == active { "ScaffoldModel" } else { "" };
        let ordinary = frame.unit_render_inputs().into_iter()
            .find(|input| input.id == ID).unwrap();
        let receiving = ordinary.receiving_draw_models.as_ref().unwrap();
        let conditions = ordinary.model_condition_bits_with_combat_flags();
        let selected = receiving.native_render_draws(conditions).unwrap();
        assert_eq!(selected[1].model_key, expected_destination, "clock {clock}, mask {conditions:#x}");
        assert!(ordinary.fow_should_render());
        let policy = receiving_native_drawable_policy_for(&world);
        let content = world.definitions.object_content.receiving_module_content.as_mut().unwrap();
        let mut drawable = entry(&source);
        drawable.under_construction = source.conditions.under_construction;
        drawable.construction_percent = source.conditions.construction_percent;
        drawable.module_admission = PresentationModuleAdmission::Authored(
            content.admitted_template("StrictCameraOwner").unwrap(),
        );
        pipeline.observe_animation_sync(clock);
        client.sync_presentation_drawables_observed_with_content(
            [drawable], clock, content.module_factory_mut(), policy, |event| {
                pipeline.receive_native_drawable_mutation(event, Some(&source), &mut graphics);
            },
        ).unwrap();
        if clock == 0 {
            let id = client.get_drawable_for_object(ID.0).unwrap();
            let drawable = client.find_drawable_by_id_mut(id).unwrap().as_any_mut()
                .downcast_mut::<game_client::drawable::BasicDrawable>().unwrap();
            let tags: Vec<_> = drawable.get_draw_modules().iter()
                .filter_map(|module| module.snapshot_module_identifier()).collect();
            assert_eq!(tags, ["ScaffoldDraw"], "the preceding high-LOD Draw was omitted");
        }
        let mut drawables = client.borrow_native_drawable_owner();
        let key = drawables.binding_key(EPOCH, ID.0).unwrap();
        if !follows_animated_bone {
            assert!(drawables.skips_host_state_particles(key.host_epoch, key.object_id, "ScaffoldDraw", true, |found| found == key));
            assert!(!drawables.skips_host_state_particles(key.host_epoch, key.object_id, "ScaffoldDraw", false, |found| found == key));
            assert!(drawables.skips_host_state_particles(key.host_epoch, key.object_id, "OptionalDraw", false, |found| found == key));
        }
        pipeline.admit_native_drawable_binding(source.draw_playback_identity.as_ref().unwrap(), key)
            .unwrap();
        pipeline.set_presentation_frame(Some(frame));
        let mut receiver = super::native_frame_receiver::NativeFrameReceiver {
            ground: &Default::default(),
            view: super::native_frame_receiver::DrawView::take(&mut world.view.session_view),
            terrain: super::native_frame_receiver::DrawTerrain::capture(world.services.world_services.terrain()),
            shroud: None,
            feedback: Default::default(),
            drawables: Some(drawables),
            look_at_modes: &mut modes,
            world_bounds: (Vec3::splat(-100.), Vec3::splat(100.)),
            slave_source: None,
            slave_binding_key: None,
            host_epoch: EPOCH,
            logic_frame: clock,
            use_shadow_decals: true,
        };
        pipeline.execute(
            &mut graphics,
            crate::graphics::render_pipeline::RenderFrame {
                view: &Mat4::IDENTITY,
                projection: &Mat4::IDENTITY,
                eye: Vec3::ZERO,
                delta_seconds: 0.,
                model_loading: crate::graphics::render_pipeline::ModelLoading::Deferred(0),
                skip_world_scene: false,
                client: crate::graphics::render_pipeline::ClientFrame {
                    bridge: &mut bridge,
                    receiver: &mut receiver,
                    radius_items: vec![],
                    particles: None,
                    snow: &snow,
                    filter_scroll: Vec2::ZERO,
                    logic_frame: clock,
                },
            },
            None,
        ).unwrap();
        receiver.view.finish(&mut world.view.session_view);
        let active_systems: Vec<_> = receiver.drawables.as_mut().unwrap().particle_systems().draw_particle_systems()
            .into_iter().filter(|system| !system.is_destroyed()).collect();
        let saved = pipeline.capture_client_drawable_snapshot(&visual_world);
        let scaffold = saved.drawables.iter().find(|row| row.draw_module_index == 1);
        use crate::save_load::snapshot::ClientDrawableAnimationMode;
        let animation = scaffold.and_then(|row| row.animation.as_ref());
        let held = bits == active && animation.is_some_and(|clip| {
            clip.mode == ClientDrawableAnimationMode::Manual
        });
        assert_eq!(active_systems.len(), usize::from(held), "clock {clock}: {scaffold:?}");
        if clock == 1010 {
            assert_eq!(
                animation.map(|clip| &clip.mode), Some(&ClientDrawableAnimationMode::Once),
                "clock {clock}, projected mask {conditions:#x}, actual rows {saved:?}",
            );
        }
        if clock == 5000 {
            assert!(held, "scaffold never admitted the held clip: {saved:?}");
        }
        if let Some(system) = active_systems.first() {
            assert_eq!(system.attached_drawable_id(), key.drawable_id);
            assert!(!system.is_saveable());
            assert_eq!(system.position(), Vec3::new(6. + offset, 0., 0.));
            let initial = installed_emitter.get_or_insert(system.system_id());
            assert_eq!(*initial, system.system_id());
        }
    }
    assert!(installed_emitter.is_some());
}

#[path = "native_view_effects_tests/drawable_binding.rs"]
mod drawable_binding;
#[path = "native_view_effects_tests/retirement.rs"]
mod retirement;
#[path = "native_view_effects_tests/construction_and_pose.rs"]
mod construction_and_pose;
#[path = "native_view_effects_tests/mounted_effects.rs"]
mod mounted_effects;
