//! The production GameClient admission path submits constructor audio to the
//! explicitly bound receiving manager, even for same-ID peer Drawables.
use game_client_rust::core::game_client::{
    ClientInputAuthority, GameClient, GameClientArchive, NativeDrawableBirthContext,
    NativeParticleRetirementService,
    PresentationDrawPhysics, PresentationDrawableSync, PresentationModuleAdmission,
    ReceivingDrawablePolicy,
};
use game_client_rust::drawable::drawable::{CustomAmbientArchive, DynamicAudioOverrideArchive};
use game_engine::common::audio::audio_event_rts::{AC_LOOP, ST_GLOBAL};
use game_engine::common::audio::game_audio::{AudioLocalityRelationship, AudioLocalityResolver};
use game_engine::common::audio::{AudioEventInfo, AudioManager, SoundPlaybackHook};
use game_engine::common::common_services::CommonServicesScope;
use game_engine::common::ini::INILoadType;
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::thing::module::StaticGameLodLevel;
use game_engine::common::thing::module_factory::ModuleFactory;
use game_engine::common::thing::receiving_module_content::ReceivingModuleContent;
use game_engine::common::thing::thing_template::AdmittedReceivingTemplate;
use std::sync::{Arc, Mutex};

struct Players;
impl AudioLocalityResolver for Players {
    fn get_local_player_index(&self) -> Option<i32> {
        Some(1)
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
    fn get_relationship_to_local_team(&self, _: i32, _: i32) -> AudioLocalityRelationship {
        AudioLocalityRelationship::Allies
    }
}

fn admitted() -> (ReceivingModuleContent, Arc<AdmittedReceivingTemplate>) {
    let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
    gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory).unwrap();
    let source = "Object OwnedAmbient\nSoundAmbient = OwnedPristine\nSoundAmbientDamaged = OwnedDamaged\nDraw = W3DModelDraw AmbientTag\nDefaultConditionState\nModel = NONE\nEnd\nEnd\nEnd\nObject OwnedOneShotAmbient\nSoundAmbient = OwnedOneShot\nDraw = W3DModelDraw OneShotTag\nDefaultConditionState\nModel = NONE\nEnd\nEnd\nEnd";
    let mut content = ReceivingModuleContent::new(factory);
    content
        .load_ini_text(source, INILoadType::Overwrite)
        .unwrap();
    let template = content.admitted_template("OwnedAmbient").unwrap();
    (content, template)
}

fn admitted_silent() -> (ReceivingModuleContent, Arc<AdmittedReceivingTemplate>) {
    let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
    gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory).unwrap();
    let mut content = ReceivingModuleContent::new(factory);
    content
        .load_ini_text(
            "Object OwnedSilent\nDraw = W3DModelDraw SilentTag\nDefaultConditionState\nModel = NONE\nEnd\nEnd\nEnd\n",
            INILoadType::Overwrite,
        )
        .unwrap();
    let template = content.admitted_template("OwnedSilent").unwrap();
    (content, template)
}

fn audio() -> AudioManager {
    let mut audio = AudioManager::new();
    audio.init();
    audio.register_audio_event_info(AudioEventInfo {
        audio_name: "OwnedPristine".into(),
        sounds: vec!["owned_sample".into()],
        type_field: ST_GLOBAL,
        control: AC_LOOP,
        loop_count: 0,
        ..Default::default()
    });
    audio.register_audio_event_info(AudioEventInfo {
        audio_name: "OwnedDamaged".into(),
        sounds: vec!["owned_damaged_sample".into()],
        type_field: ST_GLOBAL,
        control: AC_LOOP,
        loop_count: 0,
        ..Default::default()
    });
    audio
}

#[derive(Clone)]
struct Playback {
    events: Arc<Mutex<Vec<(char, u32)>>>,
    is_playing: bool,
}
impl SoundPlaybackHook for Playback {
    fn play(&self, event: &game_engine::common::audio::AudioEventRts) -> Result<(), String> {
        self.events
            .lock()
            .unwrap()
            .push(('P', event.get_playing_handle()));
        Ok(())
    }
    fn stop(&self, handle: u32) {
        self.events.lock().unwrap().push(('S', handle));
    }
    fn pause(&self, _: u32) {}
    fn resume(&self, _: u32) {}
    fn is_playing(&self, _: u32) -> bool {
        self.is_playing
    }
}

fn recording_audio(events: Arc<Mutex<Vec<(char, u32)>>>) -> AudioManager {
    recording_audio_with_state(events, true)
}

fn recording_audio_with_state(
    events: Arc<Mutex<Vec<(char, u32)>>>,
    is_playing: bool,
) -> AudioManager {
    let mut audio = AudioManager::with_playback_hook(Box::new(Playback { events, is_playing }));
    audio.init();
    for (name, sample) in [
        ("OwnedPristine", "owned_sample"),
        ("OwnedDamaged", "owned_damaged_sample"),
    ] {
        audio.register_audio_event_info(AudioEventInfo {
            audio_name: name.into(),
            sounds: vec![sample.into()],
            type_field: ST_GLOBAL,
            control: AC_LOOP,
            loop_count: 0,
            ..Default::default()
        });
    }
    audio
}

fn register_one_shot(audio: &mut AudioManager) {
    audio.register_audio_event_info(AudioEventInfo {
        audio_name: "OwnedOneShot".into(),
        sounds: vec!["owned_one_shot_sample".into()],
        control: 0,
        loop_count: 1,
        ..Default::default()
    });
}

fn shared_custom_audio(details: Arc<Mutex<Vec<(String, Option<f32>)>>>) -> AudioManager {
    let mut audio = AudioManager::with_playback_hook(Box::new(PlayedDefinition(details)));
    audio.init();
    for (name, sample) in [
        ("OwnedPristine", "owned_sample"),
        ("OwnedDamaged", "owned_damaged_sample"),
    ] {
        audio.register_audio_event_info(AudioEventInfo {
            audio_name: name.into(),
            sounds: vec![sample.into()],
            type_field: ST_GLOBAL,
            control: AC_LOOP,
            loop_count: 0,
            ..Default::default()
        });
    }
    audio
}

#[derive(Clone)]
struct TodPlayback(Arc<Mutex<Vec<game_engine::common::audio::audio_event_rts::TimeOfDay>>>);
impl SoundPlaybackHook for TodPlayback {
    fn play(&self, event: &game_engine::common::audio::AudioEventRts) -> Result<(), String> {
        self.0.lock().unwrap().push(event.get_time_of_day());
        Ok(())
    }
    fn stop(&self, _: u32) {}
    fn pause(&self, _: u32) {}
    fn resume(&self, _: u32) {}
    fn is_playing(&self, _: u32) -> bool {
        true
    }
}

fn tod_recording_audio(
    played: Arc<Mutex<Vec<game_engine::common::audio::audio_event_rts::TimeOfDay>>>,
) -> AudioManager {
    let mut audio = AudioManager::with_playback_hook(Box::new(TodPlayback(played)));
    audio.init();
    for (name, sample) in [
        ("OwnedPristine", "owned_sample"),
        ("OwnedDamaged", "owned_damaged_sample"),
    ] {
        audio.register_audio_event_info(AudioEventInfo {
            audio_name: name.into(),
            sounds: vec![sample.into()],
            type_field: ST_GLOBAL,
            control: AC_LOOP,
            loop_count: 0,
            ..Default::default()
        });
    }
    audio
}

#[derive(Clone)]
struct PlayedDefinition(Arc<Mutex<Vec<(String, Option<f32>)>>>);
impl SoundPlaybackHook for PlayedDefinition {
    fn play(&self, event: &game_engine::common::audio::AudioEventRts) -> Result<(), String> {
        let volume = event.get_audio_event_info().map(|info| info.volume);
        self.0
            .lock()
            .unwrap()
            .push((event.get_event_name().to_string(), volume));
        Ok(())
    }
    fn stop(&self, _: u32) {}
    fn pause(&self, _: u32) {}
    fn resume(&self, _: u32) {}
    fn is_playing(&self, _: u32) -> bool {
        true
    }
}

fn custom_archive(
    client: &mut GameClient,
    base: &AudioEventInfo,
    volume: f32,
    (gameplay_enabled, script_enabled): (bool, bool),
) -> GameClientArchive {
    let mut archive = client.capture_archive().unwrap();
    let [entry] = archive.drawables.as_mut_slice() else {
        panic!("fixture must have one admitted Drawable");
    };
    entry.drawable.ambient_sound_enabled = gameplay_enabled;
    entry.drawable.ambient_sound_enabled_from_script = script_enabled;
    entry.drawable.custom_ambient = CustomAmbientArchive::Custom {
        base_name: base.audio_name.clone(),
        overrides: DynamicAudioOverrideArchive {
            loop_flag: None,
            loop_count: None,
            volume: Some(volume),
            min_volume: None,
            min_range: None,
            max_range: None,
            priority: None,
        },
    };
    archive
}

fn entry(plan: Arc<AdmittedReceivingTemplate>) -> PresentationDrawableSync {
    PresentationDrawableSync {
        module_admission: PresentationModuleAdmission::Authored(plan),
        receiving_science_player: None,
        draw_indicator_color: [255; 3],
        draw_physics: PresentationDrawPhysics::default(),
        draw_velocity_magnitude_squared: 0.0,
        draw_logic_frame: 4,
        object_id: 77,
        ambient_audio_locality: Some(
            game_engine::common::audio::AudioSubmissionLocality::from_resolver(1, &Players),
        ),
        host_epoch: 3,
        resident: true,
        visual_template_name: "OwnedAmbient".into(),
        template_name: "OwnedAmbient".into(),
        position: [0.0; 3],
        orientation: 0.0,
        float_yaw: 0.0,
        float_pitch: 0.0,
        destroyed: false,
        model_condition_bits: 1 << 3, // ModelConditionFlags::DAMAGED
        body_damage_state: 1,
        kind_names: Arc::new(Vec::new()),
        team_color: [1.0; 4],
        effectively_stealthed: false,
        scene_hidden_by_stealth: false,
        health_current: 100.0,
        health_max: 100.0,
        selected: false,
        veterancy_level: 0,
        under_construction: false,
        construction_percent: 0.0,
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
        garrisoned_ids: Vec::new(),
        emoticon_name: String::new(),
        emoticon_frames_left: 0,
        formation_id: 0,
        caption: String::new(),
        draw_module_names: Arc::new(Vec::new()),
        health_box_width: 0.0,
        health_box_z_offset: 0.0,
    }
}

fn unbound_client() -> GameClient {
    let mut client =
        GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
    client.particle_systems_mut().finish_definition_admission();
    client
}

#[test]
fn admitted_silent_drawable_can_retire_without_an_audio_device() {
    let _services = CommonServicesScope::new();
    let mut world =
        GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
    world.particle_systems_mut().finish_definition_admission();
    let (mut content, plan) = admitted_silent();
    let mut source = entry(plan);
    source.template_name = "OwnedSilent".into();
    source.visual_template_name = "OwnedSilent".into();
    world
        .sync_presentation_drawables_observed_with_content(
            [source],
            0,
            content.module_factory_mut(),
            ReceivingDrawablePolicy {
                time_of_day: Some(game_client_rust::system::TimeOfDay::Night),
                use_draw_module_lod: true,
                static_game_lod: StaticGameLodLevel::High,
                use_tree_sway: true,
            },
            |_| {},
        )
        .unwrap();
    let drawable = world.get_drawable_for_object(77).unwrap();
    world
        .retire_native_drawables_for_application_shutdown()
        .unwrap();
    assert_eq!(world.get_drawable_for_object(77), None);
    assert_ne!(drawable, game_client_rust::drawable::INVALID_DRAWABLE_ID);
}

#[test]
fn beacon_authored_admission_uses_receiving_logic_frame_and_archive_restores_it() {
    let _services = CommonServicesScope::new();
    use game_client_rust::drawable::BasicDrawable;
    use game_client_rust::drawable::BeaconClientUpdateModule;
    use game_client_rust::drawable::{
        capture_drawable_module_state, restore_drawable_module_state,
    };
    use generals_presentation::drawable_state::{BeaconUpdateState, DrawableModuleState};

    fn beacon_content() -> (ReceivingModuleContent, Arc<AdmittedReceivingTemplate>) {
        let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
        gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory)
            .unwrap();
        game_client_rust::drawable::register_native_client_update_modules(&mut factory).unwrap();
        let mut content = ReceivingModuleContent::new(factory);
        content.load_ini_text(
            "Object OwnedBeacon\nClientUpdate = BeaconClientUpdate BeaconTag\nRadarPulseFrequency = 1s\nRadarPulseDuration = 500ms\nEnd\nEnd\n",
            INILoadType::Overwrite,
        ).unwrap();
        let plan = content.admitted_template("OwnedBeacon").unwrap();
        (content, plan)
    }
    fn with_beacon<R>(
        client: &mut GameClient,
        operation: impl FnOnce(&mut dyn game_engine::common::thing::module::Module) -> R,
    ) -> R {
        let id = client
            .get_drawable_for_object(77)
            .expect("receiving object drawable");
        let draw = client.find_drawable_by_id_mut(id).unwrap();
        let basic = draw.as_any_mut().downcast_mut::<BasicDrawable>().unwrap();
        let module = basic
            .get_draw_modules_mut()
            .iter_mut()
            .find_map(|slot| {
                let module = slot.logic_module_mut()?;
                if module.as_any().is::<BeaconClientUpdateModule>() {
                    Some(module)
                } else {
                    None
                }
            })
            .expect("actual admitted beacon module");
        operation(module)
    }
    fn capture(client: &mut GameClient) -> BeaconUpdateState {
        with_beacon(client, |module| {
            let Some(DrawableModuleState::Beacon(state)) =
                capture_drawable_module_state(module).unwrap()
            else {
                panic!("installed beacon owns a typed continuation");
            };
            state
        })
    }

    let mut first =
        GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
    let mut peer =
        GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
    first.particle_systems_mut().finish_definition_admission();
    peer.particle_systems_mut().finish_definition_admission();
    let (mut content_a, plan_a) = beacon_content();
    let (mut content_b, plan_b) = beacon_content();
    let policy = ReceivingDrawablePolicy {
        time_of_day: Some(game_client_rust::system::TimeOfDay::Night),
        use_draw_module_lod: true,
        static_game_lod: StaticGameLodLevel::High,
        use_tree_sway: true,
    };
    let mut a = entry(plan_a);
    a.visual_template_name = "OwnedBeacon".into();
    a.template_name = "OwnedBeacon".into();
    a.draw_logic_frame = 37;
    let mut b = entry(plan_b);
    b.visual_template_name = "OwnedBeacon".into();
    b.template_name = "OwnedBeacon".into();
    b.draw_logic_frame = 900;
    first
        .sync_presentation_drawables_observed_with_content(
            [a],
            0,
            content_a.module_factory_mut(),
            policy,
            |_| {},
        )
        .unwrap();
    peer.sync_presentation_drawables_observed_with_content(
        [b],
        0,
        content_b.module_factory_mut(),
        policy,
        |_| {},
    )
    .unwrap();
    assert_eq!(
        first.get_drawable_for_object(77),
        peer.get_drawable_for_object(77)
    );
    let saved_a = capture(&mut first);
    let saved_b = capture(&mut peer);
    assert_eq!(saved_a.last_radar_pulse, 37);
    assert_eq!(saved_b.last_radar_pulse, 900);
    let continuation = DrawableModuleState::Beacon(saved_a.clone());
    with_beacon(&mut peer, |module| {
        restore_drawable_module_state(module, &continuation).unwrap();
    });
    assert_eq!(capture(&mut peer), saved_a);
    assert_eq!(capture(&mut first), saved_a);
}
