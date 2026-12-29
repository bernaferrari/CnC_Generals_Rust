use super::*;

#[test]
fn actual_drawable_admission_uses_each_world_lod_despite_ambient_changes() {
    use game_client::core::game_client::PresentationModuleAdmission;
    use game_client::drawable::BasicDrawable;
    use game_engine::common::game_lod::{get_static_lod, set_static_lod_from_string_for_session};
    use game_engine::common::ini::ini_game_lod::StaticGameLODLevel as Lod;

    fn world(level: Option<Lod>) -> GameLogic {
        let mut world = GameLogic::new();
        world.admit_static_lod_level(level);
        let mut rules = world.lighting_rules_baseline().clone();
        rules.use_draw_module_lod = true;
        world.admit_lighting_rules_base(rules);
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "drawable-lod-owner.ini".into(),
                "Object LodOwner\nKindOf = VEHICLE\nDraw = W3DModelDraw LowTag\nDefaultConditionState\nModel = NONE\nEnd\nEnd\nDraw = W3DModelDraw HighTag\nMinLODRequired = HIGH\nDefaultConditionState\nModel = NONE\nEnd\nEnd\nEnd\n".into(),
            )]).unwrap(),
        ).unwrap();
        world
    }

    fn admit_to_client(
        world: &mut GameLogic,
        client: &mut GameClient,
        source: &crate::presentation_frame::UnitRenderInput,
    ) {
        let policy = receiving_native_drawable_policy_for(world);
        let content = world.definitions.object_content.receiving_module_content.as_mut().unwrap();
        let mut drawable = entry(source);
        drawable.module_admission = PresentationModuleAdmission::Authored(
            content.admitted_template("LodOwner").unwrap(),
        );
        client.sync_presentation_drawables_observed_with_content(
            [drawable], 0, content.module_factory_mut(), policy, |_| {},
        ).unwrap();
    }

    fn tags(client: &mut GameClient) -> Vec<String> {
        let id = client.get_drawable_for_object(ID.0).unwrap();
        client.find_drawable_by_id_mut(id).unwrap().as_any_mut()
            .downcast_mut::<BasicDrawable>().unwrap().get_draw_modules_mut().iter()
            .map(|module| module.snapshot_module_identifier().unwrap().to_owned())
            .collect()
    }

    let _common = game_engine::common::common_services::CommonServicesScope::new();
    game_engine::common::ini::ini_game_data::init_global_data();
    game_engine::common::ini::get_global_data().unwrap().write().enable_static_lod = true;
    let mut low = world(Some(Lod::Low));
    let mut high = world(Some(Lod::High));
    let mut source_world = GameLogic::new();
    admit(&mut source_world, 0.0);
    let source = frame_source(&mut source_world);
    let mut low_first = GameClient::new().unwrap();
    let mut high_first = GameClient::new().unwrap();
    let mut low_second = GameClient::new().unwrap();
    let mut high_second = GameClient::new().unwrap();

    set_static_lod_from_string_for_session("High");
    assert_eq!(get_static_lod(), "High");
    admit_to_client(&mut low, &mut low_first, &source);
    admit_to_client(&mut high, &mut high_first, &source);
    set_static_lod_from_string_for_session("Low");
    assert_eq!(get_static_lod(), "Low");
    admit_to_client(&mut high, &mut high_second, &source);
    admit_to_client(&mut low, &mut low_second, &source);
    assert_eq!(tags(&mut low_first), ["LowTag"]);
    assert_eq!(tags(&mut high_first), ["LowTag", "HighTag"]);
    assert_eq!(tags(&mut high_second), ["LowTag", "HighTag"]);
    assert_eq!(tags(&mut low_second), ["LowTag"]);

    // Drawable.cpp compares the real ordered LOD values: Custom retains all
    // these modules, whereas Unknown precedes even Low.
    for (level, expected) in [
        (Some(Lod::Custom), vec!["LowTag", "HighTag"]),
        (Some(Lod::Unknown), vec![]),
        (Some(Lod::Medium), vec!["LowTag"]),
        (None, vec!["LowTag"]),
    ] {
        let mut receiving = world(level);
        let mut client = GameClient::new().unwrap();
        admit_to_client(&mut receiving, &mut client, &source);
        assert_eq!(tags(&mut client), expected, "{level:?}");
    }
}

#[test]
fn native_constructor_policy_keeps_receiving_tod_across_peer_changes_and_invalid_values() {
    use game_client::system::TimeOfDay as Native;
    use game_engine::common::ini::TimeOfDay as Source;
    let mut owner = GameLogic::new();
    let mut peer = GameLogic::new();
    owner.set_receiving_time_of_day(Source::Night);
    peer.set_receiving_time_of_day(Source::Morning);
    assert_eq!(
        receiving_native_drawable_policy_for(&owner).time_of_day,
        Some(Native::Night)
    );
    assert_eq!(
        receiving_native_drawable_policy_for(&peer).time_of_day,
        Some(Native::Morning)
    );
    peer.set_receiving_time_of_day(Source::Evening);
    assert_eq!(
        receiving_native_drawable_policy_for(&owner).time_of_day,
        Some(Native::Night)
    );
    assert_eq!(
        receiving_native_drawable_policy_for(&peer).time_of_day,
        Some(Native::Evening)
    );
    peer.set_receiving_time_of_day(Source::Invalid);
    assert_eq!(
        receiving_native_drawable_policy_for(&peer).time_of_day,
        None
    );
    assert_eq!(
        receiving_native_drawable_policy_for(&owner).time_of_day,
        Some(Native::Night)
    );
}

#[test]
#[ignore = "requires native WGPU; run explicit isolated strict-backend acceptance"]
fn actual_early_body_bridge_uses_real_native_actor_and_captured_local_audio() {
    use game_client::system::TimeOfDay;
    use game_engine::common::audio::{AC_LOOP, AudioEventInfo, AudioManager, ST_GLOBAL};
    use generals_sim::object::BodyDamageType;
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
        model("CameraModel", 0.0),
    );
    let mut pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    let mut client = GameClient::new().unwrap();
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources([(
        "early-native-runtime.ini".into(),
        "Object NativeEarlyBody\nKindOf = VEHICLE\nSoundAmbientDamaged = NativeEarlyDamaged\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nDraw = W3DModelDraw DrawTag\nDefaultConditionState\nModel = CameraModel\nEnd\nEnd\nEnd\n".into()
    )]).unwrap()).unwrap();
    world.add_player(crate::game_logic::Player::new(0, Team::USA, "Owner", true));
    world.set_receiving_time_of_day(game_engine::common::ini::TimeOfDay::Night);
    world.require_native_drawable_owner();
    let mut audio = AudioManager::new();
    audio.init();
    audio.register_audio_event_info(AudioEventInfo {
        audio_name: "NativeEarlyDamaged".into(),
        sounds: vec!["native_early_sample".into()],
        type_field: ST_GLOBAL,
        control: AC_LOOP,
        loop_count: 0,
        ..Default::default()
    });
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let (_, _, drawables) = client.split_frame_snow_and_drawable_owner();
    let mut runtime = NativeRendererViewEffects::new(
        pipeline.borrow_native_installed_poses(),
        &mut graphics,
        drawables,
        EPOCH,
        0,
        receiving_native_drawable_policy_for(&world),
        &mut retirement,
    );
    let id = world
        .create_object_with_script_effects_checked(
            "NativeEarlyBody",
            Team::USA,
            Vec3::new(3., 5., 7.),
            None,
            &mut crate::game_logic::ScriptPresentationEffects {
                view: Some(&mut runtime),
                ..Default::default()
},
        )
        .unwrap()
        .unwrap();
    let identity = world.live_draw_playback_identity(world.host_object(id).unwrap());
    let locality = world.receiving_audio_locality_for_player(0);
    // Actual native lifetime requires audio outside map load; reject before
    // model flag callback, not a fabricated service or lost queued request.
    assert!(
        runtime
            .react_owned_body_state(
                &identity,
                BodyDamageType::Damaged,
                false,
                Some(TimeOfDay::Night),
                None,
                &locality,
                &game_engine::common::audio::script_policy::ScriptAudioPolicy::default(),
            )
            .is_err()
    );
    assert!(
        runtime
            .react_owned_body_state(
                &identity,
                BodyDamageType::Damaged,
                true,
                Some(TimeOfDay::Night),
                None,
                &locality,
                &game_engine::common::audio::script_policy::ScriptAudioPolicy::default(),
            )
            .unwrap()
    );
    assert_eq!(audio.pending_play_request_count(), 0);
    // A real object with no admitted native lifetime remains an ordinary null
    // Drawable even without TOD/audio, not an invariant failure.
    let mut detached = GameLogic::new();
    let mut template = ThingTemplate::new("PreNativeBody");
    template.set_health(100.0);
    detached.add_object(Object::new(template, ObjectId(999), Team::USA));
    let missing =
        detached.live_draw_playback_identity(detached.host_object(ObjectId(999)).unwrap());
    assert!(
        !runtime
            .react_owned_body_state(
                &missing,
                BodyDamageType::Damaged,
                false,
                None,
                None,
                &locality,
                &game_engine::common::audio::script_policy::ScriptAudioPolicy::default(),
            )
            .unwrap()
    );
    world
        .apply_owned_damage_with_effects(
            id,
            40.0,
            None,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
            &mut crate::game_logic::ScriptPresentationEffects {
                view: Some(&mut runtime),
                audio: Some(&mut audio),
                ..Default::default()
},
        )
        .unwrap();
    assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.current, 60.0);
    assert_eq!(
        audio.pending_play_request_count_for("NativeEarlyDamaged"),
        1
    );
    let event = audio
        .pending_play_events()
        .find(|event| event.get_event_name() == "NativeEarlyDamaged")
        .unwrap();
    assert_eq!(
        event.get_time_of_day(),
        game_engine::common::audio::audio_event_rts::TimeOfDay::Night
    );
    assert_ne!(event.get_playing_handle(), 0);
}

#[test]
#[ignore = "requires native WGPU; run explicit installed particle pose acceptance"]
fn visible_scaffold_particles_take_the_held_clip_bone_from_the_real_draw_receiver() {
    exercise_scaffold_draw_particles(false);
}

#[test]
#[ignore = "requires native WGPU; run explicit animated particle bone acceptance"]
fn animated_scaffold_emitter_keeps_its_id_and_follows_the_installed_draw_pose() {
    exercise_scaffold_draw_particles(true);
}
