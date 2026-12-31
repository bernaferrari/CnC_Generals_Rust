use super::*;
use super::manager::admit_global_data_user_data_root;
use game_engine::get_game_state;
use game_engine::common::ini::ini_control_bar_scheme::get_control_bar_scheme_manager;
use std::time::{Duration, Instant};

#[test]
fn independently_owned_managers_update_and_reset_only_their_own_subsystems() {
    #[derive(Default)]
    struct ProbeSubsystem {
        updates: usize,
        resets: usize,
    }
    impl SubsystemInterface for ProbeSubsystem {
        fn init(&mut self) -> Result<()> {
            Ok(())
        }
        fn reset(&mut self) -> Result<()> {
            self.resets += 1;
            Ok(())
        }
        fn update(&mut self, _: f32) -> Result<()> {
            self.updates += 1;
            Ok(())
        }
        fn shutdown(&mut self) -> Result<()> {
            Ok(())
        }
        fn name(&self) -> &'static str {
            "ProbeSubsystem"
        }
    }

    // Probe-only managers: the ordered engine roster (FileSystem, ...) is
    // not under test, and initialize_all fails closed on a missing entry.
    let mut first = SubsystemManager::new();
    let mut second = SubsystemManager::new();
    first.initialization_order.clear();
    second.initialization_order.clear();
    first.add_subsystem(ProbeSubsystem::default());
    second.add_subsystem(ProbeSubsystem::default());
    first.initialize_all().unwrap();
    second.initialize_all().unwrap();
    first
        .update_all(1.0 / 30.0, &mut Default::default())
        .unwrap();
    second
        .update_all(1.0 / 30.0, &mut Default::default())
        .unwrap();
    first
        .update_all(1.0 / 30.0, &mut Default::default())
        .unwrap();
    first.reset_all().unwrap();
    assert_eq!(
        (
            first.get::<ProbeSubsystem>().unwrap().updates,
            first.get::<ProbeSubsystem>().unwrap().resets
        ),
        (2, 1),
    );
    assert_eq!(
        (
            second.get::<ProbeSubsystem>().unwrap().updates,
            second.get::<ProbeSubsystem>().unwrap().resets
        ),
        (1, 0),
    );
}

#[test]
fn retry_rebinds_existing_global_data_before_actual_preference_callbacks() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "retry_rebinds_existing_global_data_before_actual_preference_callbacks",
        || {
            struct PreferenceCallback {
                seen: Vec<(PathBuf, i32)>,
            }
            impl SubsystemInterface for PreferenceCallback {
                fn init(&mut self) -> Result<()> {
                    let mut preferences =
                        game_engine::common::user_preferences::UserPreferences::new();
                    assert!(preferences.load("Options.ini"));
                    self.seen.push((
                        preferences.configured_path().unwrap().to_owned(),
                        preferences.get_int_or("ScrollFactor", 0),
                    ));
                    if self.seen.len() == 1 {
                        return Err(anyhow!(
                            "first initialization intentionally fails after preference observation"
                        ));
                    }
                    Ok(())
                }
                fn reset(&mut self) -> Result<()> {
                    Ok(())
                }
                fn update(&mut self, _: f32) -> Result<()> {
                    Ok(())
                }
                fn shutdown(&mut self) -> Result<()> {
                    Ok(())
                }
                fn name(&self) -> &'static str {
                    "PreferenceCallback"
                }
            }
            let a = tempfile::tempdir().unwrap();
            let b = tempfile::tempdir().unwrap();
            std::fs::write(a.path().join("Options.ini"), "ScrollFactor = 21\n").unwrap();
            std::fs::write(b.path().join("Options.ini"), "ScrollFactor = 77\n").unwrap();
            let mut manager = SubsystemManager::new();
            manager.initialization_order = vec!["GlobalData", "PreferenceCallback"];
            manager.add_subsystem(GlobalDataSubsystem::with_user_data_root(Some(a.path())));
            let callback = manager.add_subsystem(PreferenceCallback { seen: Vec::new() });
            assert!(manager.initialize_all().is_err());
            assert!(!manager.is_initialized());
            let count = manager.subsystems.len();
            let original_order = manager.initialization_order.clone();
            admit_global_data_user_data_root(&mut manager, Some(b.path()));
            manager.initialize_all().unwrap();
            assert!(manager.is_initialized());
            assert_eq!(manager.subsystems.len(), count);
            assert_eq!(manager.initialization_order, original_order);
            let observed = &callback.get(&manager).unwrap().seen;
            assert_eq!(
                observed,
                &vec![
                    (a.path().join("Options.ini"), 21),
                    (b.path().join("Options.ini"), 77)
                ]
            );
            assert_eq!(
                game_engine::common::global_data::read().get_user_data_dir(),
                b.path().to_str().unwrap()
            );
        },
    );
}

#[test]
fn audio_timing_update_drains_receiving_request_queue() {
    let mut audio = AudioManagerSubsystem::new();
    audio.queue_event(crate::game_logic::AudioEventRequest::new("UnitCommand"));
    audio.queue_event(
        crate::game_logic::AudioEventRequest::new("AmericaTankFire")
            .with_position(glam::Vec3::new(10.0, 20.0, 0.0)),
    );
    let timing = FrameTiming {
        frame_number: 1,
        delta_time: Duration::from_millis(16),
        total_time: Duration::from_millis(16),
        fps: 60.0,
        frame_start: Instant::now(),
        sync_time: 16,
        previous_sync_time: 0,
    };
    audio
        .update_receiving_audio(Some(&timing), &mut Default::default())
        .unwrap();
    assert!(
        audio.queued_events.is_empty(),
        "timing-driven updates drain this receiver's accepted audio requests"
    );
}

#[test]
fn audio_variants_advance_only_the_receiving_stream_without_an_output_device() {
    use crate::assets::SoundEffectsTable;
    use crate::game_logic::{AudioEventRequest, ObjectId};
    use game_engine::common::random_value::RandomState;

    let receiver = || {
        let mut audio = AudioManagerSubsystem::new();
        let table = SoundEffectsTable::from_text(
            "AudioEvent SingleCue\n Sounds = Only\nEnd\nAudioEvent LoopCue\n Sounds = A B\nEnd",
        );
        audio.init_with_sound_effects_table(Some(table)).unwrap();
        audio.queue_event(AudioEventRequest::new("SingleCue"));
        let mut request = AudioEventRequest::new("LoopCue").with_object(ObjectId(41));
        request.is_looping = true;
        audio.queue_event(request);
        audio
    };
    let mut first = receiver();
    let mut peer = receiver();
    let mut random = RandomState::default();
    random.seed_random(123);
    let mut expected = random.clone();
    expected.next_u32();

    first.update_receiving_audio(None, &mut random).unwrap();
    assert_eq!(random, expected);
    assert_eq!(first.looping_object_audio[&41], [("LoopCue".to_owned(), 0)]);
    assert_eq!(peer.queued_events.len(), 2);
    first.reset().unwrap();
    assert!(first.looping_object_audio.is_empty());

    let mut peer_random = RandomState::default();
    peer_random.seed_random(456);
    let muted = peer_random.clone();
    peer.apply_startup_channel_flags(true, true, false, true, true);
    peer.update_receiving_audio(None, &mut peer_random).unwrap();
    assert_eq!(peer_random, muted);
    assert_eq!(random, expected);
    assert!(peer.queued_events.is_empty());
    assert!(peer.looping_object_audio.is_empty());
}

#[test]
fn same_id_receiving_audio_queues_survive_peer_reset_and_drop() {
    let mut a = AudioManagerSubsystem::new();
    let mut b = AudioManagerSubsystem::new();
    a.queue_event(
        crate::game_logic::AudioEventRequest::new("AuthoredWorldA")
            .with_object(crate::game_logic::ObjectId(41)),
    );
    b.queue_event(
        crate::game_logic::AudioEventRequest::new("AuthoredWorldB")
            .with_object(crate::game_logic::ObjectId(41)),
    );
    b.reset().unwrap();
    assert!(b.queued_events.is_empty());
    drop(b);
    let requests = a.drain_events();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].object_id, Some(crate::game_logic::ObjectId(41)));
    assert_eq!(requests[0].event_type, "AuthoredWorldA");
}

#[test]
fn queued_object_audio_uses_receiving_birth_at_the_device() {
    use crate::game_logic::{AudioEventRequest, GameLogic, Team, ThingTemplate};
    use game_engine::common::audio::{AudioEventInfo, AudioManager, AudioType};
    use std::sync::{Arc, Mutex};

    let scene = |x| {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("QueuedSoundActor");
        template.set_health(100.0);
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object("QueuedSoundActor", Team::USA, glam::Vec3::new(x, 0.0, 0.0))
            .unwrap();
        (world, id)
    };
    let (world, id) = scene(7.0);
    let (peer, peer_id) = scene(11.0);
    assert_eq!(id, peer_id);
    let actual = &world.host_object(id).unwrap().display.visual_draw_identity_token;
    let other = &peer.host_object(id).unwrap().display.visual_draw_identity_token;

    let mut device = AudioManager::new();
    device.init();
    device.register_audio_event_info(AudioEventInfo {
        audio_name: "QueuedObjectCue".into(),
        sound_type: AudioType::SoundEffect,
        volume: 1.0,
        ..Default::default()
    });
    let device = Arc::new(Mutex::new(device));
    let mut audio = AudioManagerSubsystem::new();
    audio.bind_common_audio_device(Arc::clone(&device));

    let mut request = AudioEventRequest::new("QueuedObjectCue").with_object(id);
    request.script_audio_policy = Some(Default::default());
    let mut request = crate::game_logic::audio_dispatch_impl::admit_audio_request(
        request,
        None,
        &mut |_, _| true,
    )
    .unwrap();
    peer.with_own_services(|| world.bind_receiving_audio_object(&mut request));
    audio.queue_admitted_event(request);
    audio.update_receiving_audio(None, &mut Default::default()).unwrap();
    assert_eq!(audio.common_audio_handles.len(), 1);

    let mut found = false;
    let mut device = device.lock().unwrap();
    device.refresh_receiving_object_audio_positions(&audio.common_audio_handles, |source, identity| {
        assert_eq!(source, id.0);
        assert_eq!(identity.as_ptr(), Arc::as_ptr(actual));
        assert_ne!(identity.as_ptr(), Arc::as_ptr(other));
        found = true;
        Some((game_engine::common::audio::Coord3D { x: 17.0, y: 0.0, z: 0.0 }, -1))
    });
    assert!(found);
}

#[test]
fn semantic_audio_drains_using_the_receiving_shroud_observation() {
    use crate::game_logic::AudioEventRequest;
    use crate::game_logic::audio_dispatch_impl::{
        LiveAudioLocality, admit_audio_request_with_info_lookup,
    };
    use game_engine::common::audio::{
        AudioEventInfo, AudioManager, AudioShroudResolver, Coord3D, ST_SHROUDED, ST_WORLD,
        register_audio_shroud_resolver,
    };
    use std::sync::{Arc, Mutex};

    struct HiddenFromOtherWorld;
    impl AudioShroudResolver for HiddenFromOtherWorld {
        fn is_position_visible_to_local_player(&self, _: &Coord3D) -> bool {
            false
        }
    }

    let _scope = game_engine::common::common_services::CommonServicesScope::new();
    assert!(register_audio_shroud_resolver(Arc::new(HiddenFromOtherWorld)));
    let mut device = AudioManager::new();
    device.init();
    device.register_audio_event_info(AudioEventInfo {
        audio_name: "ReceivingShroudCue".into(),
        sounds: vec!["test_sample".into()],
        type_field: ST_WORLD | ST_SHROUDED,
        volume: 1.0,
        ..Default::default()
    });
    let device = Arc::new(Mutex::new(device));
    let mut audio = AudioManagerSubsystem::new();
    audio.bind_common_audio_device(Arc::clone(&device));
    let facts = LiveAudioLocality { local_player_index: 3, ..Default::default() };
    let position = glam::Vec3::new(5.0, 0.0, 7.0);
    let admit = |clear| {
        let mut request = AudioEventRequest::new("ReceivingShroudCue").with_position(position);
        request.script_audio_policy = Some(Default::default());
        admit_audio_request_with_info_lookup(
            request,
            Some(&facts),
            &mut |player, observed_position| {
                assert_eq!((player, observed_position), (3, position));
                clear
            },
            |name| audio.receiving_audio_event_info(name),
        )
    };
    assert!(admit(false).is_none());
    let cue = admit(true).expect("the receiving cell is clear");
    audio.queue_admitted_event(cue);
    audio.update_receiving_audio(None, &mut Default::default()).unwrap();
    assert_eq!(device.lock().unwrap().pending_play_request_count_for("ReceivingShroudCue"), 1);
}

#[test]
fn native_semantic_audio_limit_is_shared_with_direct_cues_only_inside_one_receiver() {
    use crate::cnc_game_engine::native_audio_effects::NativeAudioService;
    use crate::game_logic::{AudioEventRequest, NativeAudioEffects};
    use game_engine::common::audio::{AudioEventInfo, AudioEventRts, AudioManager, AudioType};
    use std::sync::{Arc, Mutex};

    let mut audio = AudioManager::new();
    audio.init();
    audio.register_audio_event_info(AudioEventInfo {
        audio_name: "SharedSemanticCue".into(),
        sound_type: AudioType::SoundEffect,
        volume: 1.0,
        limit: 1,
        ..Default::default()
    });
    let device = Arc::new(Mutex::new(audio));
    let session = || {
        let mut owner = AudioManagerSubsystem::new();
        owner.bind_common_audio_device(Arc::clone(&device));
        let mut manager = SubsystemManager::new();
        manager.add_subsystem(owner);
        manager
    };
    let mut first = session();
    let mut second = session();
    let mut request = AudioEventRequest::new("SharedSemanticCue");
    request.script_audio_policy = Some(Default::default());
    let left = first.get_mut::<AudioManagerSubsystem>().unwrap();
    left.queue_event(request);
    left.update_receiving_audio(None, &mut Default::default()).unwrap();
    let left_handle = left.common_audio_handles[0];

    let cue = AudioEventRts::with_event_name("SharedSemanticCue");
    let locality = crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None);
    NativeAudioService::receiving(&mut first).unwrap().add_audio_event(&cue, &locality);
    NativeAudioService::receiving(&mut second).unwrap().add_audio_event(&cue, &locality);
    device.lock().unwrap().process_request_list();
    assert_eq!(device.lock().unwrap().active_event_count(), 2);

    second.get_mut::<AudioManagerSubsystem>().unwrap().reset().unwrap();
    let audio = device.lock().unwrap();
    assert_eq!(audio.active_event_count(), 1);
    assert!(audio.contains_audio_handle(left_handle));
}

#[test]
fn test_subsystem_initialization_order_includes_bootstrap_milestones() {
    let manager = SubsystemManager::new();

    let expected = [
        "FileSystem",
        "GlobalData",
        "ScienceStore",
        "TerrainTypes",
        "TerrainRoads",
        "GlobalLanguage",
        "RankInfoStore",
        "PlayerTemplateStore",
        "FXListStore",
        "LocomotorStore",
        "ObjectCreationListStore",
        "BuildAssistant",
        "GameClient",
        "InputSystem",
        "GameLogic",
        "Radar",
        "MetaMap",
        "ActionManager",
        "GameStateMap",
        "GameState",
        "GameResultsQueue",
    ];

    for name in expected {
        assert!(
            manager.initialization_order.contains(&name),
            "missing initialization order entry: {}",
            name
        );
    }

    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["TerrainTypes", "TerrainRoads"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["TerrainRoads", "GlobalLanguage"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["RankInfoStore", "PlayerTemplateStore"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["ObjectCreationListStore", "BuildAssistant"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["Radar", "MetaMap"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["MetaMap", "ActionManager"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["ActionManager", "GameStateMap"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["GameStateMap", "GameState"].as_slice())
    );
    assert!(
        manager
            .initialization_order
            .windows(2)
            .any(|pair| pair == ["GameState", "GameResultsQueue"].as_slice())
    );
}

#[test]
fn test_bootstrap_subsystems_initialize_successfully() {
    let mut terrain_types = TerrainTypesSubsystem::new();
    let mut terrain_roads = TerrainRoadsSubsystem::new();
    let mut global_language = GlobalLanguageSubsystem::new();
    let mut science_store = ScienceStoreSubsystem::new();
    let mut rank_info = RankInfoStoreSubsystem::new();
    let mut player_template = PlayerTemplateSubsystem::new();
    let mut fx_list = FXListSubsystem::new();
    let mut locomotor = LocomotorSubsystem::new();
    let mut object_creation_list = ObjectCreationListSubsystem::new();
    let mut build_assistant = BuildAssistantSubsystem::new();
    let mut meta_map = MetaMapSubsystem::new();
    let mut action_manager = ActionManagerSubsystem::new();
    let mut game_state_map = GameStateMapSubsystem::new();
    let mut game_state = GameStateSubsystem::new();
    let mut game_results_queue = GameResultsQueueSubsystem::new();

    assert!(terrain_types.init().is_ok());
    assert!(terrain_roads.init().is_ok());
    assert!(global_language.init().is_ok());
    assert!(science_store.init().is_ok());
    assert!(rank_info.init().is_ok());
    assert!(player_template.init().is_ok());
    assert!(fx_list.init().is_ok());
    assert!(locomotor.init().is_ok());
    assert!(object_creation_list.init().is_ok());
    assert!(build_assistant.init().is_ok());
    assert!(meta_map.init().is_ok());
    assert!(action_manager.init().is_ok());
    assert!(game_state_map.init().is_ok());
    assert!(game_state.init().is_ok());
    assert!(game_results_queue.init().is_ok());
}

#[test]
fn test_resolve_save_directory_from_user_data_path() {
    let resolved = resolve_save_directory_from(Some("/tmp/custom-data"));
    assert_eq!(resolved, PathBuf::from("/tmp/custom-data").join("Save"));

    let fallback = resolve_save_directory_from(None);
    assert_eq!(fallback, PathBuf::from("UserData").join("Save"));
}

#[test]
fn test_game_state_subsystem_init_and_reset_follow_cplusplus_lifecycle() {
    let mut subsystem = GameStateSubsystem::new();
    assert!(subsystem.init().is_ok());

    {
        let state = get_game_state();
        assert!(state.get_pristine_map_name().is_empty());
    }

    {
        let mut state = get_game_state();
        state.set_pristine_map_name("Maps/Lone Eagle/Lone Eagle.map".into());
    }

    assert!(subsystem.reset().is_ok());
    {
        let state = get_game_state();
        assert_eq!(state.get_pristine_map_name(), "Maps/Lone Eagle/Lone Eagle.map");
    }

    assert!(subsystem.init().is_ok());
    {
        let state = get_game_state();
        assert!(state.get_pristine_map_name().is_empty());
    }
}

#[test]
fn test_game_results_queue_subsystem_lifecycle() {
    let mut subsystem = GameResultsQueueSubsystem::new();
    assert!(subsystem.queue_mut().dequeue().is_err());
    assert!(subsystem.init().is_ok());
    let mut victory = crate::game_logic::victory::VictorySummary::new();
    victory.mission_name = Some("Lifecycle".into());
    subsystem.queue_mut().enqueue(victory).unwrap();
    assert_eq!(subsystem.queue().len(), 1);
    assert!(subsystem.reset().is_ok());
    assert_eq!(subsystem.queue().len(), 1);
    assert!(!subsystem.queue().is_empty());
    assert_eq!(
        subsystem
            .queue()
            .peek()
            .unwrap()
            .unwrap()
            .mission_name
            .as_deref(),
        Some("Lifecycle")
    );
    assert!(subsystem.shutdown().is_ok());
    assert!(subsystem.queue_mut().dequeue().is_err());
    assert!(subsystem.init().is_ok());
    assert!(subsystem.queue().is_empty());
    subsystem
        .queue_mut()
        .enqueue(crate::game_logic::victory::VictorySummary::new())
        .unwrap();
    assert_eq!(subsystem.queue().len(), 1);
}

#[test]
fn test_reset_all_runs_in_reverse_order() {
    use std::sync::{Arc, Mutex};

    struct ResetOrderSubsystem {
        name: &'static str,
        log: Arc<Mutex<Vec<&'static str>>>,
    }

    impl SubsystemInterface for ResetOrderSubsystem {
        fn name(&self) -> &'static str {
            self.name
        }

        fn init(&mut self) -> Result<()> {
            Ok(())
        }

        fn reset(&mut self) -> Result<()> {
            self.log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(self.name);
            Ok(())
        }

        fn update(&mut self, _dt: f32) -> Result<()> {
            Ok(())
        }

        fn shutdown(&mut self) -> Result<()> {
            Ok(())
        }
    }

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut manager = SubsystemManager::new();
    let _ = manager.add_subsystem(ResetOrderSubsystem {
        name: "First",
        log: log.clone(),
    });
    let _ = manager.add_subsystem(ResetOrderSubsystem {
        name: "Second",
        log: log.clone(),
    });
    let _ = manager.add_subsystem(ResetOrderSubsystem {
        name: "Third",
        log: log.clone(),
    });

    manager.reset_all().unwrap();

    assert_eq!(
        &*log.lock().unwrap_or_else(|e| e.into_inner()),
        &["Third", "Second", "First"]
    );
}

#[test]
fn test_shutdown_all_runs_in_reverse_order() {
    use std::sync::{Arc, Mutex};

    struct ShutdownOrderSubsystem {
        name: &'static str,
        log: Arc<Mutex<Vec<&'static str>>>,
    }

    impl SubsystemInterface for ShutdownOrderSubsystem {
        fn name(&self) -> &'static str {
            self.name
        }

        fn init(&mut self) -> Result<()> {
            Ok(())
        }

        fn reset(&mut self) -> Result<()> {
            Ok(())
        }

        fn update(&mut self, _dt: f32) -> Result<()> {
            Ok(())
        }

        fn shutdown(&mut self) -> Result<()> {
            self.log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(self.name);
            Ok(())
        }
    }

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut manager = SubsystemManager::new();
    let _ = manager.add_subsystem(ShutdownOrderSubsystem {
        name: "First",
        log: log.clone(),
    });
    let _ = manager.add_subsystem(ShutdownOrderSubsystem {
        name: "Second",
        log: log.clone(),
    });
    let _ = manager.add_subsystem(ShutdownOrderSubsystem {
        name: "Third",
        log: log.clone(),
    });

    manager.shutdown_all().unwrap();

    assert_eq!(
        &*log.lock().unwrap_or_else(|e| e.into_inner()),
        &["Third", "Second", "First"]
    );
}

#[test]
fn test_initialize_shell_ui_schemes_is_idempotent() {
    initialize_shell_ui_schemes();
    initialize_shell_ui_schemes();

    assert!(get_control_bar_scheme_manager().is_some());
    // The parallel Common ShellMenuScheme store was deleted;
    // GameClient's own ShellMenuSchemeManager (gui/shell/base/scheme.rs)
    // is the live retail INI discovery path.
}

#[test]
fn drain_stop_clears_tracked_loop() {
    let mut audio = AudioManagerSubsystem::new();
    audio.track_looping_object_audio(7, "RaptorAfterburner".into(), 1001);
    audio.track_looping_object_audio(7, "WarFactoryAmbientLoop".into(), 1002);
    audio.queue_event(
        crate::game_logic::AudioEventRequest::new("RaptorAfterburner")
            .with_object(crate::game_logic::ObjectId(7))
            .stopping(),
    );
    audio.drain_and_dispatch_queued_audio(&mut Default::default());
    let left = audio
        .looping_object_audio
        .get(&7)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        left,
        vec![("WarFactoryAmbientLoop".to_string(), 1002)],
        "stop must remove only the named leftover loop"
    );
}

/// MilesAudioManager removePlayingAudio(name) by-name stop may
/// only touch this session's receipts, never a same-name peer on the shared device.
#[test]
fn untracked_stop_by_name_leaves_same_name_peer_playing() {
    use game_engine::common::audio::{AudioEventRts, AudioManager};
    let mut device = AudioManager::new();
    for handle in [1001u32, 1002] {
        let mut event = AudioEventRts::with_event_name("SharedLoop");
        event.set_playing_handle(handle);
        device.test_insert_active_audio_event(event);
    }
    let device = std::sync::Arc::new(std::sync::Mutex::new(device));
    let mut audio = AudioManagerSubsystem::new();
    audio.bind_common_audio_device(device.clone());
    audio.common_audio_handles.push(1001);
    audio.stop_leftover_looping_audio(Some(9), "SharedLoop");
    let device = device.lock().unwrap();
    assert_eq!(device.active_event_count(), 1, "only the peer loop survives");
    assert!(device.active_event_loop_count(1001).is_none(), "own loop stops");
    assert!(device.active_event_loop_count(1002).is_some(), "peer loop survives");
}

/// An exact-object loop stop never falls back to canceling a same-name
/// receipt tracked for another object when its own object is untracked.
#[test]
fn exact_object_loop_stop_never_cancels_untracked_object_peers() {
    use game_engine::common::audio::{AudioEventRts, AudioManager};
    let mut device = AudioManager::new();
    let mut event = AudioEventRts::with_event_name("SharedLoop");
    event.set_playing_handle(1001);
    device.test_insert_active_audio_event(event);
    let device = std::sync::Arc::new(std::sync::Mutex::new(device));
    let mut audio = AudioManagerSubsystem::new();
    audio.bind_common_audio_device(device.clone());
    audio.common_audio_handles.push(1001);
    audio.track_looping_object_audio(7, "SharedLoop".into(), 1001);

    audio.queue_event(
        crate::game_logic::AudioEventRequest::new("SharedLoop")
            .with_object(crate::game_logic::ObjectId(8))
            .stopping_object_loop(),
    );
    audio.drain_and_dispatch_queued_audio(&mut Default::default());
    {
        let device = device.lock().unwrap();
        assert_eq!(
            device.active_event_count(),
            1,
            "untracked object stop must not fall back to the name"
        );
        assert!(
            device.active_event_loop_count(1001).is_some(),
            "object 7 loop survives the unrelated stop"
        );
    }
    assert!(audio.looping_object_audio.contains_key(&7));

    audio.queue_event(
        crate::game_logic::AudioEventRequest::new("SharedLoop")
            .with_object(crate::game_logic::ObjectId(7))
            .stopping_object_loop(),
    );
    audio.drain_and_dispatch_queued_audio(&mut Default::default());
    let device = device.lock().unwrap();
    assert_eq!(
        device.active_event_count(),
        0,
        "exact object stop drains its tracked loop"
    );
    assert!(device.active_event_loop_count(1001).is_none());
    drop(device);
    assert!(audio.looping_object_audio.get(&7).is_none());
}

#[test]
fn live_muted_drain_does_not_need_sound_table() {
    // C++ Miles is the only backend. When leftover TheAudio is constructed,
    // AHSV_MUTED / AHSV_NOT_FOR_LOCAL / missing info stay silent — no rodio.
    if !crate::assets::audio::leftover_the_audio_is_live() {
        return;
    }
    let mut audio = AudioManagerSubsystem::new();
    audio.queue_event(
        crate::game_logic::AudioEventRequest::new("DefinitelyNotARealAudioEvent_hq_9cfvs")
            .with_object(crate::game_logic::ObjectId(7))
            .with_position(glam::Vec3::new(10.0, 4.0, 20.0)),
    );
    audio.drain_and_dispatch_queued_audio(&mut Default::default());
    assert!(
        audio.sound_effects_table.is_none(),
        "leftover-muted drain must not require the rodio SoundEffectsTable"
    );
}

#[test]
fn set_paused_calls_the_game_logic_set_game_paused() {
    // C++ GameLogic::setGamePaused → TheAudio.pauseAudio / resumeAudio
    // via leftover TheGameLogic::set_game_paused.
    let prev = gamelogic::helpers::TheGameLogic::is_game_paused();
    gamelogic::helpers::TheGameLogic::set_game_paused(false, true);
    let mut logic = crate::game_logic::GameLogic::new();
    logic.set_paused(true);
    assert!(logic.is_paused());
    assert!(
        gamelogic::helpers::TheGameLogic::is_game_paused(),
        "live pause must latch leftover TheGameLogic (and thus TheAudio.pauseAudio)"
    );
    logic.set_paused(false);
    assert!(!logic.is_paused());
    assert!(!gamelogic::helpers::TheGameLogic::is_game_paused());
    gamelogic::helpers::TheGameLogic::set_game_paused(prev, true);
}
