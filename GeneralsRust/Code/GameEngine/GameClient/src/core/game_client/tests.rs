// GameClient unit tests.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

#[cfg(test)]
mod tests {
    mod drawable_world_owner_tests {
        include!("drawable_world_owner_tests.rs");
    }
    mod drawable_id_owner_tests {
        include!("drawable_id_owner_tests.rs");
    }
    mod owned_laser_tests {
        include!("owned_laser_tests.rs");
    }
    include!("specialized_draw_owner_tests.rs");
    use super::*;
    use crate::drawable::Drawable;
use crate::message_stream::game_message::GameMessageType;
    use crate::network::is_network_command_message;
    use crate::system::{Coord3D, GameMessageResult};
    use game_engine::common::thing::{
        ThingFactory as CommonThingFactory, get_thing_factory, init_thing_factory,
    };
    use game_engine::common::{
        global_data as runtime_global_data,
        ini::{get_global_data, ini_game_data::init_global_data},
        recorder::Recorder,
    };
    use generals_sim::object::{ObjectShroudStatus, ObjectStatusMaskType};
    use gamelogic::thing_template::DefaultThingTemplate as LogicDefaultThingTemplate;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    #[test]
    fn direct_and_menu_cues_share_one_client_scope_on_a_shared_device() {
        use crate::audio::GameAudio;
        use crate::gui::menu_audio::{CommonMenuAudioService, MenuAudioEffects, MenuAudioView};
        use crate::system::SubsystemInterface;
        use game_engine::common::audio::game_audio::{
            AudioLocalityRelationship, AudioLocalityResolver, AudioViewObservation,
        };
        use game_engine::common::audio::script_policy::ScriptAudioPolicy;
        use game_engine::common::audio::{
            AudioEventInfo, AudioInstance, AudioManager, AudioSubmissionLocality, AudioType,
            Coord3D as AudioCoord, ST_GLOBAL,
        };
        use game_engine::common::random_value::RandomState;
        use std::sync::Mutex;

        struct View;
        impl MenuAudioView for View {
            fn observation(&self) -> AudioViewObservation {
                AudioViewObservation {
                    ground_position: AudioCoord::ZERO,
                    heading: 0.0,
                    camera_position: AudioCoord::ZERO,
                    ground_height: 0.0,
                }
            }
            fn is_on_screen(&self, _: &AudioCoord) -> bool {
                true
            }
        }
        impl AudioLocalityResolver for View {
            fn get_local_player_index(&self) -> Option<i32> {
                None
            }
            fn is_player_active(&self, _: i32) -> bool {
                false
            }
            fn player_exists(&self, _: i32) -> bool {
                false
            }
            fn has_default_team(&self, _: i32) -> bool {
                false
            }
            fn get_relationship_to_local_team(&self, _: i32, _: i32) -> AudioLocalityRelationship {
                AudioLocalityRelationship::Neutral
            }
        }

        crate::test_support::ensure_ambient_host();
        let mut manager = AudioManager::new();
        manager.init();
        manager.register_audio_event_info(AudioEventInfo {
            audio_name: "SharedDirectCue".into(),
            sounds: vec!["owned_sample".into()],
            type_field: ST_GLOBAL,
            limit: 1,
            volume: 1.0,
            ..Default::default()
        });
        manager.register_audio_event_info(AudioEventInfo {
            audio_name: "SharedMenuMusic".into(),
            sound_type: AudioType::Music,
            filename: "owned_track.mp3".into(),
            volume: 1.0,
            ..Default::default()
        });
        let device = Arc::new(Mutex::new(manager));
        let instance = AudioInstance::default();
        let mut client =
            GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
        client.bind_native_audio_instance(Arc::clone(&device), instance.clone());
        client.init_audio_subsystems().unwrap();
        let direct = client.subsystem_manager.audio.as_ref().unwrap();
        let mut menu = CommonMenuAudioService::default();
        menu.bind_instance(Arc::clone(&device), instance);
        let mut peer_menu = CommonMenuAudioService::default();
        peer_menu.bind(Arc::clone(&device));
        let mut audio_random = RandomState::default();
        let policy = ScriptAudioPolicy::default();
        let locality = AudioSubmissionLocality::from_resolver(-1, &View);
        let pending = || {
            device
                .lock()
                .unwrap()
                .pending_play_request_count_for("SharedDirectCue")
        };

        direct
            .lock()
            .unwrap()
            .play_event("SharedDirectCue", None)
            .unwrap();
        assert!(
            menu.lend(&mut audio_random, &policy, locality, View)
                .play("SharedDirectCue")
                .is_none()
        );
        assert!(
            peer_menu
                .lend(&mut audio_random, &policy, locality, View)
                .play("SharedDirectCue")
                .is_some()
        );
        assert_eq!(pending(), 2);

        direct.lock().unwrap().reset().unwrap();
        assert_eq!(pending(), 1);
        assert!(
            menu.lend(&mut audio_random, &policy, locality, View)
                .play("SharedDirectCue")
                .is_some()
        );
        assert_eq!(pending(), 2);
        menu.reset();
        assert_eq!(pending(), 1);

        let play_direct_music = || {
            direct
                .lock()
                .unwrap()
                .play_event("SharedMenuMusic", None)
                .unwrap();
        };
        play_direct_music();
        assert!(
            peer_menu
                .lend(&mut audio_random, &policy, locality, View)
                .play("SharedMenuMusic")
                .is_some()
        );
        let [direct_music, peer_music] = {
            let mut device = device.lock().unwrap();
            let handles: Vec<_> = device
                .pending_play_events()
                .filter(|event| event.get_event_name() == "SharedMenuMusic")
                .map(|event| event.get_playing_handle())
                .collect();
            device.process_request_list();
            let handles: [u32; 2] = handles.try_into().unwrap();
            assert!(
                handles
                    .iter()
                    .all(|handle| device.active_event_loop_count(*handle).is_some())
            );
            handles
        };
        play_direct_music();
        menu.lend(&mut audio_random, &policy, locality, View)
            .stop_the_music_fade();
        let mut device = device.lock().unwrap();
        assert!(device.active_event_loop_count(direct_music).is_some());
        let next_direct_music = device
            .pending_play_events()
            .find(|event| event.get_event_name() == "SharedMenuMusic")
            .unwrap()
            .get_playing_handle();
        device.process_request_list();
        assert!(device.active_event_loop_count(direct_music).is_none());
        assert!(device.active_event_loop_count(peer_music).is_some());
        assert!(device.active_event_loop_count(next_direct_music).is_some());
        assert_eq!(device.pending_play_request_count_for("SharedMenuMusic"), 0);
    }

    struct StubCommandTranslator;

    impl CommandTranslator for StubCommandTranslator {
        fn evaluate_context_command(
            &self,
            _drawable: &dyn Drawable,
            _position: &Coord3D,
            _cmd_type: CommandEvaluateType,
            _ui: &mut crate::message_stream::ReceivingUi<'_>,
        ) -> GameMessageResult<GameMessageType> {
            Ok(GameMessageType::ValidGUICommandHint)
        }
    }

    fn capture_client(client: &mut GameClient) -> GameClientArchive {
        client.capture_archive().expect("capture GameClient archive")
    }

    fn restore_client(archive: &GameClientArchive) -> GameClient {
        let mut loaded = GameClient::new().expect("create receiving GameClient");
        loaded.restore_from_archive(archive).expect("restore GameClient archive");
        loaded
    }

    #[test]
    fn owner_aware_dynamic_light_states_follow_bound_world_while_foreign_active() {
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let object_id = 4244;
        let owner_visual = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&owner));
        let foreign_visual = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&foreign));

        owner_visual
            .visual_hook_port()
            .set_receives_dynamic_lights(object_id, false);
        foreign_visual
            .visual_hook_port()
            .set_receives_dynamic_lights(object_id, true);

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        client.bind_visual_world(owner_visual.clone());
        let entry = presentation_drawable_sync_for_test(
            object_id,
            17,
            "DynamicLightVisual",
            true,
            false,
            [0.0, 0.0, 0.0],
            0.0,
        );
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client
                .sync_presentation_drawables([entry.clone()])
                .expect("initial dynamic-light admission");
        });

        let drawable_id = client
            .get_drawable_for_object(object_id)
            .expect("admitted drawable");
        assert!(
            !client
                .find_drawable_by_id(drawable_id)
                .expect("drawable")
                .receives_dynamic_lights(),
            "owner false must win even though the foreign active world says true"
        );

        owner_visual
            .visual_hook_port()
            .set_receives_dynamic_lights(object_id, true);
        foreign_visual
            .visual_hook_port()
            .set_receives_dynamic_lights(object_id, false);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client
                .sync_presentation_drawables([entry])
                .expect("dynamic-light update admission");
        });
        assert!(
            client
                .find_drawable_by_id(drawable_id)
                .expect("drawable")
                .receives_dynamic_lights(),
            "owner true must win even though the foreign active world says false"
        );
    }

    fn read_utf16_z_end(bytes: &[u8], mut offset: usize) -> usize {
        loop {
            assert!(
                offset + 1 < bytes.len(),
                "Malformed replay header while reading UTF-16 string"
            );
            let code_unit = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
            offset += 2;
            if code_unit == 0 {
                return offset;
            }
        }
    }

    fn replay_version_offsets(bytes: &[u8]) -> (usize, usize, usize, usize, usize, usize) {
        // Magic + fixed replay stats block
        let mut offset = 6 + 8 + 8 + 4 + 1 + 1 + 8;
        // Replay name
        offset = read_utf16_z_end(bytes, offset);
        // Recorder.cpp:558-560 writes SYSTEMTIME: eight little-endian WORDs,
        // not the earlier scalar time_t fields. This includes midnight's zero hour.
        offset += 16;
        let version_string_start = offset;
        let version_string_end = read_utf16_z_end(bytes, offset);
        let version_time_start = version_string_end;
        let version_time_end = read_utf16_z_end(bytes, version_time_start);
        let version_number_offset = version_time_end;
        let exe_crc_offset = version_number_offset + 4;
        let ini_crc_offset = version_number_offset + 8;
        (
            version_string_start,
            version_string_end,
            version_time_start,
            version_number_offset,
            exe_crc_offset,
            ini_crc_offset,
        )
    }

    fn replay_utf16_field(bytes: &[u8], start: usize, end: usize) -> String {
        let units: Vec<_> = bytes[start..end - 2]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).expect("valid authored replay UTF-16 field")
    }

    mod replay_header_offsets_tests {
        include!("replay_header_offsets_tests.rs");
    }

    fn mutate_utf16_first_code_unit(bytes: &mut [u8], start: usize, end: usize, field_name: &str) {
        assert!(
            end >= start + 4,
            "Replay {field_name} field is unexpectedly empty"
        );
        let current = u16::from_le_bytes([bytes[start], bytes[start + 1]]);
        let next = current.wrapping_add(1).max(1);
        bytes[start..start + 2].copy_from_slice(&next.to_le_bytes());
    }

    fn write_variant(
        base_path: &Path,
        replays_dir: &Path,
        variant_name: &str,
        mutate: impl FnOnce(&mut Vec<u8>),
    ) -> PathBuf {
        let mut bytes = std::fs::read(base_path).expect("base replay should be readable");
        mutate(&mut bytes);
        let variant_path = replays_dir.join(variant_name);
        std::fs::write(&variant_path, bytes).expect("variant replay should be writable");
        variant_path
    }

    fn ensure_templates_registered(names: &[&str]) {
        let _ = init_thing_factory();
        let mut guard = get_thing_factory().expect("thing factory lock should be available");
        let factory = guard
            .as_mut()
            .expect("thing factory should be initialized for save/load tests");
        for &name in names {
            if factory.find_template(name, false).is_none() {
                factory.new_template(name);
            }
        }
    }

    fn insert_basic_drawable_for_test(
        client: &mut GameClient,
        id: u32,
        template_name: &str,
        position: Vector3,
    ) {
        let drawable_id = DrawableId(id);
        let mut drawable = BasicDrawable::new(drawable_id);
        drawable.set_id(drawable_id);
        drawable.set_template_name(Some(template_name.to_string()));
        drawable.set_position(position);
        client
            .drawables
            .admit_native_drawable(drawable_id, Box::new(drawable));
    }

    #[test]
    fn test_create_drawable_from_template_attaches_w3d_snapshot_modules() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::rts::AsciiString;
        use game_engine::common::thing::module::{ModuleDataHandle, ModuleInterfaceType};

        let mut template = ThingTemplate::new();
        template.set_template_name(AsciiString::from("SnapshotTemplate"));
        template.add_draw_module_info(
            AsciiString::from("W3DTreeDraw"),
            AsciiString::from("TreeDrawTag"),
            ModuleDataHandle::new(W3DTreeDrawModuleData::new()),
            ModuleInterfaceType::DRAW,
        );

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        let drawable_id = client
            .create_drawable_from_template(&template)
            .expect("template drawable should be created");
        let drawable = client
            .find_drawable_by_id(drawable_id)
            .expect("created drawable should be registered");
        let basic = drawable
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .expect("template drawable should be BasicDrawable");

        assert_eq!(basic.get_draw_modules().len(), 1);
        assert_eq!(
            basic.get_draw_modules()[0].snapshot_module_identifier(),
            Some("TreeDrawTag")
        );
        assert_eq!(
            basic.get_draw_modules()[0].drawable_module_type_index(),
            LogicDrawModuleSnapshotAdapter::DRAW_MODULE_TYPE_INDEX
        );
    }

    #[test]
    fn test_create_drawable_from_template_attaches_tank_laser_debris_modules() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DModuleFactory.cpp:38-52 addModule(W3DTankDraw/W3DLaserDraw/W3DDebrisDraw).
        use game_engine::common::rts::AsciiString;
        use game_engine::common::thing::module::{ModuleDataHandle, ModuleInterfaceType};

        let mut template = ThingTemplate::new();
        template.set_template_name(AsciiString::from("SpecializedDrawTemplate"));
        template.add_draw_module_info(
            AsciiString::from("W3DTankDraw"),
            AsciiString::from("TankDrawTag"),
            ModuleDataHandle::new(W3DTankDrawModuleData::new()),
            ModuleInterfaceType::DRAW,
        );
        template.add_draw_module_info(
            AsciiString::from("W3DLaserDraw"),
            AsciiString::from("LaserDrawTag"),
            ModuleDataHandle::new(W3DLaserDrawModuleData::new()),
            ModuleInterfaceType::DRAW,
        );
        template.add_draw_module_info(
            AsciiString::from("W3DDebrisDraw"),
            AsciiString::from("DebrisDrawTag"),
            ModuleDataHandle::new(W3DDebrisDrawModuleData::new()),
            ModuleInterfaceType::DRAW,
        );

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        let drawable_id = client
            .create_drawable_from_template(&template)
            .expect("template drawable should be created");
        let drawable = client
            .find_drawable_by_id(drawable_id)
            .expect("created drawable should be registered");
        let basic = drawable
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .expect("template drawable should be BasicDrawable");

        let ids: Vec<_> = basic
            .get_draw_modules()
            .iter()
            .filter_map(|module| module.snapshot_module_identifier())
            .collect();
        assert!(ids.contains(&"TankDrawTag"));
        assert!(ids.contains(&"LaserDrawTag"));
        assert!(ids.contains(&"DebrisDrawTag"));
    }

    #[test]
    fn infer_draw_modules_match_cpp_w3d_factory_names() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DModuleFactory.cpp:38-52.
        assert_eq!(
            infer_presentation_draw_module_names("AmericaTankCrusader", &["TANK".into()]),
            vec!["W3DTankDraw".to_string()]
        );
        assert_eq!(
            infer_presentation_draw_module_names("AmericaVehicleHumvee", &[]),
            vec!["W3DTruckDraw".to_string()]
        );
        assert_eq!(
            infer_presentation_draw_module_names("ChinaTankOverlord", &[]),
            vec!["W3DOverlordTankDraw".to_string()]
        );
        assert_eq!(
            infer_presentation_draw_module_names("PatriotBinaryDataStream", &["IMMOBILE".into()]),
            vec!["W3DLaserDraw".to_string()]
        );
        assert_eq!(
            infer_presentation_draw_module_names("OCL_GenericTankDebris", &[]),
            vec!["W3DDebrisDraw".to_string()]
        );
        assert_eq!(
            infer_presentation_draw_module_names("CivilianPoliceCar", &[]),
            vec!["W3DPoliceCarDraw".to_string()]
        );
        assert!(
            PresentationSpecializedDrawKind::from_module_name("W3DPoliceCarDraw")
                == Some(PresentationSpecializedDrawKind::PoliceCar)
                && PresentationSpecializedDrawKind::from_module_name("W3DScienceModelDraw")
                    == Some(PresentationSpecializedDrawKind::ScienceModel)
        );
        let snap = PresentationSpecializedDrawSnapshot {
            kind: PresentationSpecializedDrawKind::Tank,
            module_name: "W3DTankDraw".into(),
            object_id: 1,
            tread_uv: 0.25,
            tread_uv_right: 0.75,
            wheel_angle: 0.0,
            laser_width: 0.5,
            debris_state: 0,
            debris_anim_time: 0.0,
            model_name: String::new(),
            science_hidden: false,
        };
        assert_eq!(snap.tread_uv_for_mesh("AV.TREADSL"), Some([0.25, 0.0]));
        assert_eq!(snap.tread_uv_for_mesh("AV.TREADSR"), Some([0.75, 0.0]));
        assert_eq!(snap.tread_uv_for_mesh("AV.HULL"), None);
    }

    #[test]
    fn test_create_drawable_from_template_attaches_client_update_snapshot_modules() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::rts::AsciiString;
        use game_engine::common::thing::module::{BaseModuleData, ModuleDataHandle, ModuleInterfaceType};

        let mut template = ThingTemplate::new();
        template.set_template_name(AsciiString::from("ClientUpdateSnapshotTemplate"));
        template.add_client_update_module_info(
            AsciiString::from("SwayClientUpdate"),
            AsciiString::from("SwayTag"),
            ModuleDataHandle::new(BaseModuleData::new()),
            ModuleInterfaceType::CLIENT_UPDATE,
        );

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        let drawable_id = client
            .create_drawable_from_template(&template)
            .expect("template drawable should be created");
        let drawable = client
            .find_drawable_by_id(drawable_id)
            .expect("created drawable should be registered");
        let basic = drawable
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .expect("template drawable should be BasicDrawable");

        assert_eq!(basic.get_draw_modules().len(), 1);
        assert_eq!(
            basic.get_draw_modules()[0].snapshot_module_identifier(),
            Some("SwayTag")
        );
        assert_eq!(
            basic.get_draw_modules()[0].drawable_module_type_index(),
            LogicDrawModuleSnapshotAdapter::CLIENT_UPDATE_MODULE_TYPE_INDEX
        );
    }

    #[test]
    fn test_context_command_uses_stored_translator() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().expect("GameClient::new should succeed");
        client.input.command_translator = Some(Arc::new(StubCommandTranslator));

        insert_basic_drawable_for_test(
            &mut client,
            42,
            "ContextProbe",
            Vector3::new(3.0, 4.0, 0.0),
        );
        let drawable_id = DrawableId(42);
        let drawable = client
            .drawables
            .drawable_map
            .remove(&drawable_id)
            .expect("drawable should exist");

        // Ensure receiving UI for context command ownership.
        client.subsystem_manager.in_game_ui = Some(InGameUISubsystem::default());
        let result = client
            .evaluate_context_command(
                drawable.as_ref(),
                &Coord3D::new(3.0, 4.0, 0.0),
                CommandEvaluateType::Context,
                0,
            )
            .expect("context evaluation should succeed");
        client.drawables.drawable_map.insert(drawable_id, drawable);

        assert_eq!(result, GameMessageType::ValidGUICommandHint);
    }

    #[test]
    fn test_no_draw_skip_condition_matches_cpp_guard() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "test_no_draw_skip_condition_matches_cpp_guard",
        ) {
            return;
        }
        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();
        let saved_no_draw = global_data.read().diagnostics.no_draw;
        let saved_logic_frame = gamelogic::system::game_logic::get_game_logic()
            .lock()
            .map(|logic| logic.get_current_frame())
            .unwrap_or(0);

        {
            global_data.write().diagnostics.no_draw = 10;
            if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
                logic.set_current_frame(1);
            }
            let client = GameClient::new().expect("GameClient::new should succeed");
            assert!(client.should_skip_visual_updates_for_no_draw());
        }

        {
            global_data.write().diagnostics.no_draw = 1;
            if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
                logic.set_current_frame(1);
            }
            let client = GameClient::new().expect("GameClient::new should succeed");
            assert!(!client.should_skip_visual_updates_for_no_draw());
        }

        {
            global_data.write().diagnostics.no_draw = u32::MAX;
            if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
                logic.set_current_frame(0);
            }
            let client = GameClient::new().expect("GameClient::new should succeed");
            assert!(!client.should_skip_visual_updates_for_no_draw());
        }

        global_data.write().diagnostics.no_draw = saved_no_draw;
        if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
            logic.set_current_frame(saved_logic_frame);
        }
    }

    #[test]
    fn test_freeze_visual_time_same_frame_guard_uses_logic_frame() {
        crate::test_support::ensure_ambient_host();
        let saved_logic_frame = gamelogic::system::game_logic::get_game_logic()
            .lock()
            .map(|logic| logic.get_current_frame())
            .unwrap_or(0);
        let saved_paused = TheGameLogic::is_game_paused();
        let (saved_script_frozen, saved_debug_frozen) =
            if let Ok(engine_guard) = gamelogic::get_script_engine().read() {
                if let Some(engine) = engine_guard.as_ref() {
                    (
                        engine.is_time_frozen_script(),
                        engine.is_time_frozen_debug(),
                    )
                } else {
                    (false, false)
                }
            } else {
                (false, false)
            };

        TheGameLogic::set_game_paused(false, false);
        if let Ok(mut engine_guard) = gamelogic::get_script_engine().write() {
            if let Some(engine) = engine_guard.as_mut() {
                engine.do_unfreeze_time();
                engine.set_time_frozen_debug(false);
            }
        }

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        client.set_frame(100);
        assert!(
            !client.should_freeze_visual_time(),
            "first pass at a logic frame should not freeze when no freeze flags are set"
        );
        assert!(
            client.should_freeze_visual_time(),
            "second pass in the same logic frame should freeze (C++ lastFrame == m_frame guard)"
        );

        client.set_frame(100);
        assert!(
            client.should_freeze_visual_time(),
            "same host logic frame must remain frozen"
        );

        client.set_frame(101);
        assert!(
            !client.should_freeze_visual_time(),
            "advancing simulation frame should clear same-frame freeze guard"
        );

        TheGameLogic::set_game_paused(saved_paused, false);
        if let Ok(mut engine_guard) = gamelogic::get_script_engine().write() {
            if let Some(engine) = engine_guard.as_mut() {
                if saved_script_frozen {
                    engine.do_freeze_time();
                } else {
                    engine.do_unfreeze_time();
                }
                engine.set_time_frozen_debug(saved_debug_frozen);
            }
        }
        if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
            logic.set_current_frame(saved_logic_frame);
        }
    }

    #[test]
    fn test_drawable_id_creation() {
        crate::test_support::ensure_ambient_host();
        let id = DrawableId(42);
        assert!(id.is_valid());
        assert_eq!(id.0, 42);

        let invalid = DrawableId::INVALID;
        assert!(!invalid.is_valid());
    }

    #[test]
    fn test_game_client_creation() {
        crate::test_support::ensure_ambient_host();
        let client = GameClient::new();
        assert!(client.is_ok());

        let client = client.unwrap();
        assert_eq!(client.get_frame(), 0);
        assert!(!client.initialized);
    }

    #[test]
    fn test_startup_movie_action_prefers_logo_before_after_intro() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            startup_movie_action(true, true, true, true),
            Some(StartupMovieAction::PlayLogo("EALogoMovie"))
        );
    }

    #[test]
    fn test_startup_movie_action_only_plays_sizzle_when_pending() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            startup_movie_action(false, true, true, true),
            Some(StartupMovieAction::PlaySizzle("Sizzle"))
        );
        assert_eq!(
            startup_movie_action(false, true, true, false),
            Some(StartupMovieAction::FinalizeStartup)
        );
    }

    #[test]
    fn test_startup_movie_action_ignores_sizzle_when_after_intro_is_clear() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(startup_movie_action(false, false, true, true), None);
    }

    #[test]
    fn update_startup_movies_without_display_finishes_movie_state() {
        crate::test_support::ensure_ambient_host();
        init_global_data();
        let global_data = get_global_data().expect("global data should be initialized");
        {
            let mut global = global_data.write();
            global.files.initial_file = "Maps\\TestMap\\TestMap.map".to_string();
            global.media.play_intro = true;
            global.media.after_intro = false;
            global.media.play_sizzle = true;
            global.media.break_the_movie = false;
            global.media.allow_exit_out_of_movies = false;
        }

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        client.shell.startup_sizzle_pending = true;
        assert!(client.subsystem_manager.display.is_none());

        client
            .update_startup_movies()
            .expect("movie fallback should finish without display");

        let global = global_data.read();
        assert!(!global.media.play_intro);
        assert!(!global.media.after_intro);
        assert!(global.media.break_the_movie);
        assert!(global.media.allow_exit_out_of_movies);
        assert!(!client.shell.startup_sizzle_pending);
        assert!(!client.startup_movies_active());
    }

    #[test]
    fn ensure_shell_visible_does_not_requeue_active_shell_map() {
        crate::test_support::ensure_ambient_host();
        init_global_data();
        let global_data = get_global_data().expect("global data should be initialized");
        {
            let mut global = global_data.write();
            global.files.initial_file.clear();
            global.media.shell_map_on = false;
            global.media.shell_map_name = "Maps\\ShellMap\\ShellMap.map".to_string();
            global.pending_file.clear();
        }
        if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
            logic.set_game_mode(generals_game_domain::primitives::GAME_NONE);
        }

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        let mut shell = client.window_manager_owner().shell_handle();
        shell.init().unwrap();
        shell.reset().unwrap();
        shell.show_shell_map(false);
        client.message_stream_mut().clear_messages();
        {
            let mut global = global_data.write();
            global.media.shell_map_on = true;
        }

        client
            .ensure_shell_visible(None)
            .expect("first shell activation should succeed");
        client
            .ensure_shell_visible(None)
            .expect("second shell activation should succeed");

        // NewGame is owned by the receiving client's stream (not THE_MESSAGE_STREAM).
        let new_games: Vec<_> = client
            .message_stream()
            .get_messages()
            .iter()
            .filter(|msg| matches!(msg.get_type(), GameMessageType::NewGame))
            .collect();
        assert_eq!(new_games.len(), 1);
        let launch_map = new_games[0]
            .shell_map_launch()
            .map(|launch| launch.map.as_str());
        assert_eq!(launch_map, Some("Maps\\ShellMap\\ShellMap.map"));
        assert!(client.window_manager_owner().shell_handle().is_shell_map_on());
    }

    #[test]
    fn game_client_reset_restores_snow_visibility() {
        crate::test_support::ensure_ambient_host();
        // C++ GameClient.cpp:451-452 TheSnowManager->reset() → m_isVisible=TRUE
        let mut client = GameClient::new().expect("GameClient::new");
        client.snow_mut().set_visible(false);
        client.reset().expect("GameClient::reset");
        assert!(client.snow_render_state().manager.is_visible());
    }

    #[test]
    fn test_drawable_id_allocation() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();

        let id1 = client.alloc_drawable_id();
        let id2 = client.alloc_drawable_id();

        assert_ne!(id1, id2);
        assert_eq!(id1.0 + 1, id2.0);
    }

    #[test]
    fn test_apply_lod_texture_reduction_clamps_and_updates_renderer_state() {
        crate::test_support::ensure_ambient_host();
        init_global_data();
        let global_data = get_global_data().expect("global data should be available for LOD test");
        global_data.write().texture_reduction_factor = 0;
        if let Ok(mut runtime_global) = runtime_global_data::write_safe() {
            runtime_global.display.texture_reduction_factor = 0;
        }
        let r3d = ww3d_renderer_3d::Renderer3dState::new();
        ww3d_renderer_3d::rendering::texture_quality::set_texture_reduction(
            &r3d,
            0,
            WW3D_TEXTURE_REDUCTION_MIN_DIMENSION,
        );

        assert_eq!(
            crate::core::game_client::apply_lod_texture_reduction_to_session(&r3d, 9, &mut |_| {}),
            Some(4)
        );
        assert_eq!(global_data.read().texture_reduction_factor, 4);
        assert_eq!(runtime_global_data::read().display.texture_reduction_factor, 4);
        assert_eq!(
            ww3d_renderer_3d::rendering::texture_quality::texture_reduction(&r3d),
            4
        );
    }

    #[test]
    fn test_register_drawable_replaces_object_lookup_owner() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();

        let mut first = BasicDrawable::new(DrawableId::INVALID);
        first.set_object_id(Some(77));
        let first_id = client.register_drawable(Box::new(first)).unwrap();

        let mut second = BasicDrawable::new(DrawableId::INVALID);
        second.set_object_id(Some(77));
        let second_id = client.register_drawable(Box::new(second)).unwrap();

        assert_eq!(client.get_drawable_for_object(77), Some(second_id));
        assert_eq!(
            client
                .find_drawable_by_id(first_id)
                .and_then(|d| d.get_object_id()),
            None
        );
    }

    #[test]
    fn test_bind_drawable_to_object_rebinds_and_destroy_keeps_new_owner() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();

        let first_id = client
            .register_drawable(Box::new(BasicDrawable::new(DrawableId::INVALID)))
            .unwrap();
        let second_id = client
            .register_drawable(Box::new(BasicDrawable::new(DrawableId::INVALID)))
            .unwrap();

        client.bind_drawable_to_object(first_id, 99).unwrap();
        client.bind_drawable_to_object(second_id, 99).unwrap();

        assert_eq!(client.get_drawable_for_object(99), Some(second_id));
        assert_eq!(
            client
                .find_drawable_by_id(first_id)
                .and_then(|d| d.get_object_id()),
            None
        );

        client.destroy_drawable(first_id).unwrap();
        assert_eq!(client.get_drawable_for_object(99), Some(second_id));
    }

    #[test]
    fn owner_aware_dynamic_light_state_applies_to_direct_bind_and_rebind() {
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let object_id = 99;
        gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&owner))
            .visual_hook_port()
            .set_receives_dynamic_lights(object_id, false);
        gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&foreign))
            .visual_hook_port()
            .set_receives_dynamic_lights(object_id, true);

        let mut client = GameClient::new().unwrap();
        client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&owner)));
        let first_id = client
            .register_drawable(Box::new(BasicDrawable::new(DrawableId::INVALID)))
            .unwrap();
        let second_id = client
            .register_drawable(Box::new(BasicDrawable::new(DrawableId::INVALID)))
            .unwrap();

        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.bind_drawable_to_object(first_id, object_id).unwrap();
        });
        assert!(
            !client
                .find_drawable_by_id(first_id)
                .unwrap()
                .receives_dynamic_lights(),
            "direct binding must receive the owner world value, not the foreign active value"
        );

        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            client.bind_drawable_to_object(second_id, object_id).unwrap();
        });
        assert!(
            !client
                .find_drawable_by_id(second_id)
                .unwrap()
                .receives_dynamic_lights(),
            "replacement binding must receive the persistent owner world value"
        );
    }

    #[test]
    fn contained_selection_flash_stays_with_receiving_client_after_move_and_drop() {
        use crate::drawable::drawable::DrawableExt;

        fn entries(selected: bool) -> [PresentationDrawableSync; 2] {
            let mut host = presentation_drawable_sync_for_test(
                41, 7, "Host", true, false, [0.0; 3], 0.0,
            );
            host.selected = selected;
            host.garrisoned_ids = vec![42];
            let occupant = presentation_drawable_sync_for_test(
                42, 7, "Occupant", true, false, [0.0; 3], 0.0,
            );
            [host, occupant]
        }

        fn advance_and_tint(client: &mut GameClient) -> Option<Vector3> {
            let id = client.get_drawable_for_object(42).unwrap();
            let drawable = client.drawables.drawable_map.get_mut(&id).unwrap();
            let basic = drawable.downcast_mut::<BasicDrawable>().unwrap();
            basic.set_current_frame(0);
            basic.update(0.0, 0);
            basic.tint_color_effect()
        }

        crate::test_support::ensure_ambient_host();
        let mut first = GameClient::new().unwrap();
        let mut second = GameClient::new().unwrap();
        first.sync_presentation_drawables(entries(false)).unwrap();
        second.sync_presentation_drawables(entries(false)).unwrap();
        first.sync_presentation_drawables(entries(true)).unwrap();
        assert_eq!(first.host_contained_flash_queue, vec![42]);
        assert!(second.host_contained_flash_queue.is_empty());
        let mut first = Box::new(first);
        second.drain_host_contained_flashes();
        assert!(advance_and_tint(&mut second).is_none());
        first.drain_host_contained_flashes();
        assert!(advance_and_tint(&mut first).is_some());
        second.sync_presentation_drawables(entries(true)).unwrap();
        drop(first);
        second.drain_host_contained_flashes();
        assert!(advance_and_tint(&mut second).is_some());
    }

    include!("direct_scene_tests.rs");

    #[test]
    fn destroyed_owner_drawable_is_retired_before_the_next_draw() {
        // C++ GameLogic::sendObjectDestroyed -> GameClient::destroyDrawable:
        // a Draw between syncs never walks the Drawable of a destroyed Object.
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        let epoch = 21;
        let entry = |id| {
            presentation_drawable_sync_for_test(
                id, epoch, "VisualA", true, false, [0.0, 0.0, 0.0], 0.0,
            )
        };
        assert_eq!(
            client.sync_presentation_drawables([entry(7), entry(8)]).unwrap(),
            (2, 0, 0)
        );
        let mut destroyed = Vec::new();
        let retired = client
            .destroy_presentation_drawables_of_dead_owners(
                epoch,
                |object_id| object_id != 7,
                |mutation| {
                    if let PresentationDrawableMutation::Destroyed { object_id, .. } = mutation {
                        destroyed.push(object_id);
                    }
                },
            )
            .unwrap();
        assert_eq!(retired, 1);
        assert_eq!(destroyed, vec![7]);
        assert_eq!(client.presentation_direct_drawable_state(epoch, 7), None);
        assert!(client.presentation_direct_drawable_state(epoch, 8).is_some());
        // Another epoch's owners are left to that epoch's sync.
        assert_eq!(
            client
                .destroy_presentation_drawables_of_dead_owners(epoch + 1, |_| false, |_| {})
                .unwrap(),
            0
        );
    }

    #[test]
    fn post_draw_pass_populates_drawable_icon_ui() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        let mut drawable = BasicDrawable::new(DrawableId::INVALID);
        drawable.set_caption_text("Beacon Alpha");
        drawable.overlay_data.health_region =
            Some(IRegion2D::new(ICoord2D::new(0, 0), ICoord2D::new(64, 12)));

        let drawable_id = client.register_drawable(Box::new(drawable)).unwrap();
        client.draw_drawable_icon_ui();

        let drawable = client
            .find_drawable_by_id(drawable_id)
            .expect("drawable should remain registered");
        let basic = drawable
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .expect("registered drawable should be BasicDrawable");
        assert_eq!(basic.overlay_data.caption.as_deref(), Some("Beacon Alpha"));
        assert!(basic.overlay_data.visible);
    }

    #[test]
    fn military_caption_same_text_rearms_when_remaining_ms_jumps() {
        crate::test_support::ensure_ambient_host();
        // C++ InGameUI::militarySubtitle always remove+recreate. Live
        // apply used to ignore same-text re-fires; remaining_ms increase
        // is the leftover re-arm edge (scripts_camera re-fire).
        let mut client = GameClient::new().unwrap();
        client.subsystem_manager.in_game_ui = Some(InGameUISubsystem::default());
        client.apply_presentation_military_caption(Some("General: Hold the line!"), Some(2500), 0);
        client.apply_presentation_military_caption(Some("General: Hold the line!"), Some(2000), 0);
        client.apply_presentation_military_caption(Some("General: Hold the line!"), Some(5000), 0);
        let ui = client.subsystem_manager.in_game_ui.as_ref().unwrap();
        let subs = ui.military_subtitles();
        assert_eq!(
            subs.len(),
            2,
            "countdown must not re-push; remaining_ms jump must re-arm"
        );
        assert_eq!(subs[0], ("General: Hold the line!".to_string(), 2500));
        assert_eq!(subs[1], ("General: Hold the line!".to_string(), 5000));
    }

    #[test]
    fn named_timers_do_not_replace_superweapon_strip() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        client.subsystem_manager.in_game_ui = Some(InGameUISubsystem::default());
        client.apply_presentation_superweapon_timers(&[(
            "Particle Uplink Cannon".to_string(),
            "1:00".to_string(),
            false,
        )]);
        if let Some(ui) = client.subsystem_manager.in_game_ui.as_mut() {
            crate::gui::ingame_ui::add_named_timer(&mut ui.live_hud, "MissionTimer", "Evacuate", true);
        }
        let counts = client.draw_live_ingame_hud(0);
        assert_eq!(
            counts.superweapon_timers, 1,
            "named timers must not replace the superweapon countdown strip"
        );
        if let Some(ui) = client.subsystem_manager.in_game_ui.as_mut() {
            crate::gui::ingame_ui::remove_named_timer(&mut ui.live_hud, "MissionTimer");
        }
    }

    #[test]
    fn live_world_anim_apply_keeps_money_pickup() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        client.subsystem_manager.in_game_ui = Some(InGameUISubsystem::default());
        client.apply_presentation_world_anims(
            7,
            3,
            false,
            &[
                game_engine::common::world_animation::WorldAnimationPresentation {
                    identity: 19,
                    template: "MoneyPickUp".to_string(),
                    position: [12.0, 0.0, 8.0],
                    duration: 4.0,
                    rise: 15.0,
                    fades: true,
                    spawn_frame: 0,
                    initial_frame: 2,
                },
            ],
        );
        let ui = client.subsystem_manager.in_game_ui.as_ref().unwrap();
        assert_eq!(ui.presentation_world_anims().len(), 1);
        assert_eq!(ui.presentation_world_anims()[0].template, "MoneyPickUp");
        assert_eq!(ui.presentation_world_anims()[0].initial_frame, 2);
    }

    include!("drawable_archive_tests.rs");

    #[test]
    fn test_register_drawable_preserves_explicit_template_name_over_object_fallback() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "test_register_drawable_preserves_explicit_template_name_over_object_fallback",
        ) {
            return;
        }
        let mut client = GameClient::new().unwrap();
        let object_id: ObjectID = 990_002;

        let template: Arc<dyn gamelogic::thing_template::ThingTemplate> = Arc::new(
            LogicDefaultThingTemplate::new("FallbackTemplate".to_string()),
        );
        let object = Arc::new(RwLock::new(GameLogicObject::new_raw(
            template,
            object_id,
            ObjectStatusMaskType::none(),
            None,
        )));
        OBJECT_REGISTRY.register_object(object_id, &object);

        let mut drawable = BasicDrawable::new(DrawableId::INVALID);
        drawable.set_object_id(Some(object_id));
        drawable.set_template_name(Some("ExplicitTemplate".to_string()));
        let drawable_id = client.register_drawable(Box::new(drawable)).unwrap();

        let bytes = capture_client(&mut client);
        assert!(!bytes.drawables.is_empty());
        assert_eq!(
            client
                .find_drawable_by_id(drawable_id)
                .and_then(|d| d.get_template_name()),
            Some("ExplicitTemplate")
        );
        assert!(
            bytes
                .drawables
                .iter()
                .any(|entry| entry.template_name == "ExplicitTemplate")
        );
        assert!(
            !bytes
                .drawables
                .iter()
                .any(|entry| entry.template_name == "FallbackTemplate")
        );

        OBJECT_REGISTRY.unregister_object(object_id);
    }

    #[test]
    fn test_drawable_template_equivalence_uses_final_override() {
        crate::test_support::ensure_ambient_host();
        let mut factory = CommonThingFactory::new();
        let base_a = factory.new_template("TemplateA");
        let base_b = factory.new_template("TemplateB");
        let shared_final = factory.new_template("SharedFinal");
        base_a.set_next_override(Some(shared_final.clone()));
        base_b.set_next_override(Some(shared_final));

        let mut drawable = BasicDrawable::new(DrawableId::INVALID);
        drawable.set_template_name(Some("TemplateA".to_string()));

        assert!(GameClient::drawable_matches_saved_template(
            &drawable, &base_b, &factory
        ));

        let different = factory.new_template("DifferentFinal");
        assert!(!GameClient::drawable_matches_saved_template(
            &drawable, &different, &factory
        ));
    }

    #[test]
    fn test_message_dispatcher() {
        crate::test_support::ensure_ambient_host();
        let dispatcher = GameClientMessageDispatcher::new();
        assert_eq!(dispatcher.message_filters.len(), 0);

        let move_cmd = GameMessage::new(GameMessageType::DoMoveTo(Coord3D::default()));
        assert_eq!(
            dispatcher.translate_game_message(&move_cmd),
            GameMessageDisposition::KeepMessage
        );

        let crc_cmd = GameMessage::new(GameMessageType::LogicCRC(0xABCD1234));
        assert_eq!(
            dispatcher.translate_game_message(&crc_cmd),
            GameMessageDisposition::KeepMessage
        );

        let new_game = GameMessage::new(GameMessageType::NewGame);
        assert_eq!(
            dispatcher.translate_game_message(&new_game),
            GameMessageDisposition::KeepMessage
        );

        let meta_toggle = GameMessage::new(GameMessageType::MetaToggleControlBar);
        assert_eq!(
            dispatcher.translate_game_message(&meta_toggle),
            GameMessageDisposition::DestroyMessage
        );
    }

    #[test]
    fn test_recorder_update_records_network_commands_from_source() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "test_recorder_update_records_network_commands_from_source",
        ) {
            return;
        }
        let temp = tempfile::tempdir().expect("temp dir should be created");
        if let Some(global) = get_global_data() {
            let mut data = global.write();
            data.set_path_user_data(temp.path().to_string_lossy().to_string());
            data.files.map_name = "Maps/ReplayRecordSourceParity.map".to_string();
            data.pending_file.clear();
        }

        let mut writer = Recorder::new();
        writer
            .start_recording(1, 2, 3, 60)
            .expect("recording should start");

        let source_state = std::sync::Arc::new(std::sync::Mutex::new(true));
        let source_state_clone = source_state.clone();
        let command_source: Arc<dyn Fn() -> Vec<GameMessage> + Send + Sync> = Arc::new(move || {
            let mut emit = source_state_clone
                .lock()
                .expect("command source mutex should not be poisoned");
            if !*emit {
                return Vec::new();
            }
            *emit = false;
            vec![
                GameMessage::new(GameMessageType::DoMoveTo(Coord3D {
                    x: 11.0,
                    y: 22.0,
                    z: 0.0,
                })),
                GameMessage::new(GameMessageType::MetaToggleControlBar),
            ]
        });
        writer.set_command_source(Some(command_source));
        writer.set_current_frame(9);
        writer.update();
        writer.stop_recording();

        let replay_name = format!(
            "{}{}",
            writer.last_replay_filename(),
            writer.replay_extension()
        );
        let replay_path = writer.replay_dir().join(&replay_name);
        assert!(replay_path.exists());

        let mut reader = Recorder::new();
        assert!(
            reader
                .playback_file(replay_name)
                .expect("recorded replay should be playable")
        );
        reader.set_current_frame(9);
        reader.update();

        let pending = reader.drain_pending_commands();
        assert!(pending.iter().any(|msg| {
            matches!(
                msg.get_type(),
                GameMessageType::DoMoveTo(coord)
                if (coord.x - 11.0).abs() <= f32::EPSILON
                    && (coord.y - 22.0).abs() <= f32::EPSILON
            )
        }));
        assert!(
            !pending
                .iter()
                .any(|msg| matches!(msg.get_type(), GameMessageType::MetaToggleControlBar))
        );
    }

    #[test]
    fn test_playback_file_clears_stale_pending_commands_when_sink_absent() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "test_playback_file_clears_stale_pending_commands_when_sink_absent",
        ) {
            return;
        }
        let temp = tempfile::tempdir().expect("temp dir should be created");
        if let Some(global) = get_global_data() {
            let mut data = global.write();
            data.set_path_user_data(temp.path().to_string_lossy().to_string());
            data.files.map_name = "Maps/ReplayPendingQueueParity.map".to_string();
            data.pending_file.clear();
        }

        let mut writer = Recorder::new();
        writer
            .start_recording(1, 2, 3, 60)
            .expect("recording should start");
        writer.set_current_frame(6);
        writer
            .write_to_file(&GameMessage::new(GameMessageType::DoMoveTo(
                Coord3D::default(),
            )))
            .expect("recorded replay command should be written");
        writer.stop_recording();

        let replay_name = format!(
            "{}{}",
            writer.last_replay_filename(),
            writer.replay_extension()
        );

        let mut reader = Recorder::new();
        assert!(
            reader
                .playback_file(replay_name.clone())
                .expect("first playback should start")
        );
        reader.set_current_frame(6);
        reader.update();
        reader.stop_playback();

        assert!(
            reader
                .playback_file(replay_name)
                .expect("second playback should start")
        );
        reader.set_current_frame(6);
        reader.update();
        let pending = reader.drain_pending_commands();

        let new_game_count = pending
            .iter()
            .filter(|msg| matches!(msg.get_type(), GameMessageType::NewGame))
            .count();
        let move_count = pending
            .iter()
            .filter(|msg| matches!(msg.get_type(), GameMessageType::DoMoveTo(_)))
            .count();

        // Recorder.cpp1205 stops at EOF and stopPlayback.cpp447 appends
        // CLEAR_GAME_DATA after the recorded command. Starting playback from
        // an active game may additionally clear before NEW_GAME; neither
        // lifecycle clear is a stale replay command.
        let clear_count = pending
            .iter()
            .filter(|msg| matches!(msg.get_type(), GameMessageType::ClearGameData))
            .count();
        let start_clear = usize::from(matches!(
            pending[0].get_type(),
            GameMessageType::ClearGameData
        ));
        assert_eq!(clear_count, 1 + start_clear);
        assert_eq!(pending.len(), 3 + start_clear);
        assert!(matches!(
            pending[start_clear].get_type(),
            GameMessageType::NewGame
        ));
        assert!(matches!(
            pending[start_clear + 1].get_type(),
            GameMessageType::DoMoveTo(_)
        ));
        assert!(matches!(
            pending[start_clear + 2].get_type(),
            GameMessageType::ClearGameData
        ));
        assert_eq!(new_game_count, 1);
        assert_eq!(move_count, 1);
    }

    #[test]
    fn test_replay_version_playback_detects_combined_header_mismatches() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "test_replay_version_playback_detects_combined_header_mismatches",
        ) {
            return;
        }
        let temp = tempfile::tempdir().expect("temp dir should be created");
        if let Some(global) = get_global_data() {
            let mut data = global.write();
            data.set_path_user_data(temp.path().to_string_lossy().to_string());
            data.files.map_name = "Maps/ReplayVersionCombined.map".to_string();
            data.pending_file.clear();
            data.files.exe_crc = 0x0102_0304;
            data.files.ini_crc = 0x0506_0708;
        }

        let mut writer = Recorder::new();
        writer
            .start_recording(1, 2, 3, 60)
            .expect("recording should start");
        writer.set_current_frame(4);
        writer
            .write_to_file(&GameMessage::new(GameMessageType::LogicCRC(0x0A0B0C0D)))
            .expect("recorded replay message should be written");
        writer.stop_recording();

        let base_name = format!(
            "{}{}",
            writer.last_replay_filename(),
            writer.replay_extension()
        );
        let replays_dir = writer.replay_dir();
        let base_path = replays_dir.join(&base_name);
        assert!(base_path.exists());

        let (
            version_string_start,
            version_string_end,
            version_time_start,
            version_number_offset,
            exe_crc_offset,
            ini_crc_offset,
        ) = replay_version_offsets(
            &std::fs::read(&base_path).expect("base replay should be readable for offset parsing"),
        );
        let base_bytes = std::fs::read(&base_path).expect("recorded header bytes");
        let version = game_engine::common::version::get_version();
        assert_eq!(
            replay_utf16_field(&base_bytes, version_string_start, version_string_end),
            version.get_unicode_version(),
            "fixture must mutate the actual version field, not SYSTEMTIME"
        );
        assert_eq!(
            replay_utf16_field(&base_bytes, version_time_start, version_number_offset),
            version.get_unicode_build_time()
        );
        assert_eq!(
            u32::from_le_bytes(
                base_bytes[version_number_offset..version_number_offset + 4]
                    .try_into()
                    .unwrap()
            ),
            version.get_version_number()
        );
        drop(version);

        // Baseline: exact match must report no mismatch.
        assert!(
            !Recorder::new()
                .test_version_playback(base_name.clone())
                .expect("baseline replay should be readable")
        );

        let ext = writer.replay_extension();

        let version_and_exe_crc = format!("combined_version_exe_crc{ext}");
        write_variant(&base_path, &replays_dir, &version_and_exe_crc, |bytes| {
            mutate_utf16_first_code_unit(
                bytes,
                version_string_start,
                version_string_end,
                "version string",
            );

            let current = u32::from_le_bytes(
                bytes[exe_crc_offset..exe_crc_offset + 4]
                    .try_into()
                    .expect("exe CRC slice should be 4 bytes"),
            );
            bytes[exe_crc_offset..exe_crc_offset + 4]
                .copy_from_slice(&current.wrapping_add(1).to_le_bytes());
        });
        assert!(
            Recorder::new()
                .test_version_playback(version_and_exe_crc)
                .expect("combined mismatch replay should be readable")
        );

        let version_number_and_ini_crc = format!("combined_version_number_ini_crc{ext}");
        write_variant(
            &base_path,
            &replays_dir,
            &version_number_and_ini_crc,
            |bytes| {
                let version_number = u32::from_le_bytes(
                    bytes[version_number_offset..version_number_offset + 4]
                        .try_into()
                        .expect("version number slice should be 4 bytes"),
                );
                bytes[version_number_offset..version_number_offset + 4]
                    .copy_from_slice(&version_number.wrapping_add(1).to_le_bytes());

                let ini_crc = u32::from_le_bytes(
                    bytes[ini_crc_offset..ini_crc_offset + 4]
                        .try_into()
                        .expect("ini CRC slice should be 4 bytes"),
                );
                bytes[ini_crc_offset..ini_crc_offset + 4]
                    .copy_from_slice(&ini_crc.wrapping_add(1).to_le_bytes());
            },
        );
        assert!(
            Recorder::new()
                .test_version_playback(version_number_and_ini_crc)
                .expect("combined mismatch replay should be readable")
        );
    }

    #[test]
    fn test_region_3d_containment() {
        crate::test_support::ensure_ambient_host();
        let region = Region3D {
            lo: Coord3D {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            hi: Coord3D {
                x: 10.0,
                y: 10.0,
                z: 10.0,
            },
        };

        let point_inside = Coord3D {
            x: 5.0,
            y: 5.0,
            z: 5.0,
        };
        let point_outside = Coord3D {
            x: 15.0,
            y: 5.0,
            z: 5.0,
        };

        // Test containment logic
        let inside = point_inside.x >= region.lo.x
            && point_inside.x <= region.hi.x
            && point_inside.y >= region.lo.y
            && point_inside.y <= region.hi.y
            && point_inside.z >= region.lo.z
            && point_inside.z <= region.hi.z;

        let outside = point_outside.x >= region.lo.x
            && point_outside.x <= region.hi.x
            && point_outside.y >= region.lo.y
            && point_outside.y <= region.hi.y
            && point_outside.z >= region.lo.z
            && point_outside.z <= region.hi.z;

        assert!(inside);
        assert!(!outside);
    }

    #[test]
    fn local_drawable_flash_consumes_on_client_frame_multiple() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "local_drawable_flash_consumes_on_client_frame_multiple",
        ) {
            return;
        }
        // C++ Drawable.cpp:1219 — `m_flashCount > 0 && (TheGameClient->getFrame()
        // % DRAWABLE_FRAMES_PER_FLASH) == 0`. Live host ticks
        // `GameClient::update_drawables_local`; without stamping `self.frame`
        // onto drawable_map, `current_frame` stays 0 and flash fires every tick.
        use crate::drawable::drawable::DRAWABLE_FRAMES_PER_FLASH;

        let mut client = GameClient::new().expect("GameClient::new should succeed");
        insert_basic_drawable_for_test(&mut client, 7, "FlashUnit", Vector3::new(0.0, 0.0, 0.0));
        {
            let drawable = client
                .drawables
                .drawable_map
                .get_mut(&DrawableId(7))
                .expect("inserted drawable");
            let basic = drawable
                .downcast_mut::<BasicDrawable>()
                .expect("BasicDrawable");
            basic.color_flash(Vector3::new(1.0, 1.0, 1.0), 4);
        }

        for frame in 1..DRAWABLE_FRAMES_PER_FLASH {
            client.set_frame(frame);
            client
                .update_drawables_local(
                    SECONDS_PER_LOGICFRAME_REAL,
                    NativeParticleFrames {
                        logic_frame: 1,
                        client_frame: frame,
                    },
                )
                .expect("local drawable tick");
            let tint = client
                .find_drawable_by_id(DrawableId(7))
                .expect("drawable")
                .get_tint_color();
            assert!(
                tint.x == 0.0 && tint.y == 0.0 && tint.z == 0.0,
                "flash must not consume on frame {frame} (not a DRAWABLE_FRAMES_PER_FLASH multiple)"
            );
        }

        client.set_frame(DRAWABLE_FRAMES_PER_FLASH);
        client
            .update_drawables_local(
                SECONDS_PER_LOGICFRAME_REAL,
                NativeParticleFrames {
                    logic_frame: 1,
                    client_frame: DRAWABLE_FRAMES_PER_FLASH,
                },
            )
            .expect("local drawable tick");
        let tint = client
            .find_drawable_by_id(DrawableId(7))
            .expect("drawable")
            .get_tint_color();
        assert!(
            tint.x > 0.0,
            "flash must consume when client frame is a DRAWABLE_FRAMES_PER_FLASH multiple"
        );
    }

    #[test]
    fn local_drawable_tick_destroys_expired_drawable_that_frame() {
        crate::test_support::ensure_ambient_host();
        if crate::core::game_client::global_boundary_fixture::run_in_private_child(
            module_path!(),
            "local_drawable_tick_destroys_expired_drawable_that_frame",
        ) {
            return;
        }
        let mut client = GameClient::new().expect("GameClient::new should succeed");
        insert_basic_drawable_for_test(
            &mut client,
            90_002,
            "ExpireMe",
            Vector3::new(0.0, 0.0, 0.0),
        );
        {
            let drawable = client
                .drawables
                .drawable_map
                .get_mut(&DrawableId(90_002))
                .expect("inserted drawable");
            let basic = drawable
                .downcast_mut::<BasicDrawable>()
                .expect("BasicDrawable");
            basic.set_expiration_frame(4);
        }

        client.set_frame(30);
        client
            .update_drawables_local(
                0.0,
                NativeParticleFrames {
                    logic_frame: 3,
                    client_frame: 30,
                },
            )
            .expect("local drawable tick");
        assert!(
            client.find_drawable_by_id(DrawableId(90_002)).is_some(),
            "drawable must live until its expiration frame"
        );

        client.set_frame(45);
        client
            .update_drawables_local(
                0.0,
                NativeParticleFrames {
                    logic_frame: 4,
                    client_frame: 45,
                },
            )
            .expect("local drawable tick");
        assert!(
            client.find_drawable_by_id(DrawableId(90_002)).is_none(),
            "expired drawable is destroyed on that Logic frame despite a different Client clock"
        );
    }
}
