//! C++ ScriptConditions.cpp1427–1438 queries and flushes the driving engine.
use super::*;
use crate::game_logic::ScriptInterpreter;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};

const NAME: &str = "SameCompletionProbe";

fn message(text: &str) -> Box<ScriptAction> {
    let mut action = ScriptAction::new(ScriptActionType::DisplayText);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::TextString,
            text.into(),
        ))
        .unwrap();
    Box::new(action)
}

fn authored(retained: Option<Arc<MissionScriptHooks>>) -> ScriptInterpreter {
    let mut engine = crate::game_logic::detached_script_interpreter();
    if let Some(hooks) = retained {
    }
    install_completion_scripts(&mut engine, NAME);
    engine
}

fn install_completion_scripts(engine: &mut ScriptInterpreter, name: &str) {
    let mut list = ScriptList::new();
    for (kind, label) in [
        (ConditionType::HasFinishedSpeech, "speech"),
        (ConditionType::HasFinishedAudio, "audio"),
    ] {
        let mut condition = Condition::new(kind);
        condition
            .add_parameter(Parameter::with_string(
                if kind == ConditionType::HasFinishedSpeech {
                    ParameterType::Dialog
                } else {
                    ParameterType::Sound
                },
                name.into(),
            ))
            .unwrap();
        let mut or_condition = OrCondition::new();
        or_condition.set_first_and_condition(Some(Box::new(condition)));
        let mut script = Script::new();
        script.script_name = format!("Same{label}Script");
        script.is_one_shot = false;
        script.condition = Some(Box::new(or_condition));
        script.action = Some(message(&format!("{label}:done")));
        script.action_false = Some(message(&format!("{label}:waiting")));
        list.append_script(Box::new(script));
    }
    engine
        .install_script_list(0, Some(Box::new(list)), |lo, _| lo, |_| None)
        .unwrap();
}

fn walk(world: &mut GameLogic, engine: ScriptInterpreter) -> ScriptInterpreter {
    world.install_script_interpreter(engine);
    world.scenario.scripts_loaded = true;
    world.evaluate_and_execute_scripts(0.0);
    world.take_script_interpreter().unwrap()
}

fn seed(world: &mut GameLogic, engine: &ScriptInterpreter, speech: u32, audio: u32, frame: u32) {
    world.timing.frame = frame;
    saved_timers(engine, speech, audio);
}

fn completion_frame(engine: &ScriptInterpreter, speech: bool, name: &str) -> Option<u32> {
    let tail = engine.capture_continuation(Vec::new());
    let timers = if speech {
        tail.testing_speech
    } else {
        tail.testing_audio
    };
    timers
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, frame)| frame)
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn first_completion_query_measures_the_receiving_worlds_audio() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "first_completion_query_measures_the_receiving_worlds_audio",
        || {
            use game_engine::common::audio::game_audio::initialize_global_audio_manager;
            use game_engine::common::audio::{AudioEventInfo, AudioEventRts, AudioType};
            use game_engine::common::ini::ini_audio_settings::AudioSettings;
            use game_engine::common::common_services::with_common_services;

            // An exact-test child has its own working directory and file system.
            let files = tempfile::tempdir().unwrap();
            let original_dir = std::env::current_dir().unwrap();
            std::env::set_current_dir(files.path()).unwrap();
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            let mut stereo = GameLogic::new();
            let first_random = first.timing.logic_random.seed_words();
            let second_random = second.timing.logic_random.seed_words();
            for (world, filename, frames, channels) in [
                (&first, "first.wav", 800_u32, 1_u16),
                (&second, "second.wav", 1_600, 1),
                (&stereo, "stereo.wav", 800, 2),
            ] {
                let info = AudioEventInfo {
                    audio_name: NAME.into(),
                    sound_type: AudioType::Music,
                    sound_type_field: AudioType::Music,
                    filename: filename.into(),
                    ..Default::default()
                };
                with_common_services(world.services.world_services.common(), || {
                    let manager = initialize_global_audio_manager();
                    let mut path_settings = AudioSettings::default();
                    path_settings.audio_root = "Data\\Audio".into();
                    path_settings.sounds_folder = "Sounds".into();
                    path_settings.music_folder = "Music".into();
                    path_settings.streaming_folder = "Speech".into();
                    path_settings.sounds_extension = "wav".into();
                    let mut manager_guard = manager.lock().unwrap();
                    manager_guard.apply_receiving_audio_settings(&path_settings);
                    manager_guard.register_audio_event_info(info.clone());
                    drop(manager_guard);
                    let mut event = AudioEventRts::with_event_name(NAME);
                    event.set_audio_event_info(Arc::new(info));
                    event.generate_filename(&mut Default::default());
                    let path = std::path::PathBuf::from(event.get_filename().replace('\\', "/"));
                    assert!(!path.is_absolute(), "logical audio filename became absolute: {path:?}");
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    let block_align = channels * 2;
                    let data_bytes = frames * u32::from(block_align);
                    let mut wav = Vec::new();
                    wav.extend_from_slice(b"RIFF");
                    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
                    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
                    wav.extend_from_slice(&channels.to_le_bytes());
                    wav.extend_from_slice(&8_000_u32.to_le_bytes());
                    wav.extend_from_slice(&(8_000 * u32::from(block_align)).to_le_bytes());
                    wav.extend_from_slice(&block_align.to_le_bytes());
                    wav.extend_from_slice(b"\x10\0data");
                    wav.extend_from_slice(&data_bytes.to_le_bytes());
                    wav.resize((44 + data_bytes) as usize, 0);
                    std::fs::write(path, wav).unwrap();
                    assert_eq!(
                        manager.lock().unwrap().get_audio_length_ms(&event),
                        frames as f32 / 8.0
                    );
                });
            }

            // Swapping unstarted interpreters crosses their legacy service handles.
            let mut first_engine = crate::game_logic::new_script_interpreter(second.services.world_services.common());
            let mut second_engine = crate::game_logic::new_script_interpreter(first.services.world_services.common());
            let mut stereo_engine = crate::game_logic::new_script_interpreter(first.services.world_services.common());
            install_completion_scripts(&mut first_engine, NAME);
            install_completion_scripts(&mut second_engine, NAME);
            install_completion_scripts(&mut stereo_engine, NAME);
            first.timing.frame = 10;
            second.timing.frame = 10;
            stereo.timing.frame = 10;
            let first_engine = walk(&mut first, first_engine);
            let second_engine = walk(&mut second, second_engine);
            let stereo_engine = walk(&mut stereo, stereo_engine);
            for speech in [true, false] {
                assert_eq!(completion_frame(&first_engine, speech, NAME), Some(13));
                assert_eq!(completion_frame(&second_engine, speech, NAME), Some(16));
                assert_eq!(completion_frame(&stereo_engine, speech, NAME), Some(13));
            }
            first.timing.frame = 13;
            second.timing.frame = 13;
            stereo.timing.frame = 13;
            let first_engine = walk(&mut first, first_engine);
            let second_engine = walk(&mut second, second_engine);
            let stereo_engine = walk(&mut stereo, stereo_engine);
            assert_eq!(
                &first.scenario.scripting.new_script_messages[2..],
                ["speech:done", "audio:done"]
            );
            assert_eq!(stereo.scenario.scripting.new_script_messages, first.scenario.scripting.new_script_messages);
            assert_eq!(
                &second.scenario.scripting.new_script_messages[2..],
                [
                    "speech:waiting",
                    "audio:waiting"
                ]
            );
            second.timing.frame = 16;
            let second_engine = walk(&mut second, second_engine);
            assert_eq!(
                &second.scenario.scripting.new_script_messages[4..],
                ["speech:done", "audio:done"]
            );
            for speech in [true, false] {
                assert_eq!(completion_frame(&first_engine, speech, NAME), None);
                assert_eq!(completion_frame(&second_engine, speech, NAME), None);
                assert_eq!(completion_frame(&stereo_engine, speech, NAME), None);
            }
            assert_eq!(first.timing.logic_random.seed_words(), first_random);
            assert_eq!(second.timing.logic_random.seed_words(), second_random);
            std::env::set_current_dir(original_dir).unwrap();
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn completion_queries_use_authored_names_including_empty_strings() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "completion_queries_use_authored_names_including_empty_strings",
        || {
            use generals_sim::scripting::program::THIS_TEAM;
            for name in [THIS_TEAM, "", " "] {
                let mut world = GameLogic::new();
                world.timing.frame = 10;
                let mut engine = crate::game_logic::detached_script_interpreter();
                install_completion_scripts(&mut engine, name);
                let mut tail = engine.capture_continuation(Vec::new());
                tail.testing_speech = vec![(name.into(), 11)];
                tail.testing_audio = vec![(name.into(), 11)];
                engine.restore_archive_continuation(&tail);
                let engine = walk(&mut world, engine);
                assert_eq!(
                    &world.scenario.scripting.new_script_messages[..],
                    [
                        "speech:waiting",
                        "audio:waiting"
                    ],
                    "{name:?}"
                );
                world.timing.frame = 11;
                let engine = walk(&mut world, engine);
                assert_eq!(
                    &world.scenario.scripting.new_script_messages[2..],
                    ["speech:done", "audio:done"],
                    "{name:?}"
                );
                for speech in [true, false] {
                    assert_eq!(completion_frame(&engine, speech, name), None, "{name:?}");
                }
            }
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_timed_audio_queries_ignore_foreign_retained_owners_and_flush_only_the_driver() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_timed_audio_queries_ignore_foreign_retained_owners_and_flush_only_the_driver",
        || {
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            let first_engine = authored(Some(second.scenario.scripting.mission_scripts.clone()));
            let second_engine = authored(Some(first.scenario.scripting.mission_scripts.clone()));
            seed(&mut first, &first_engine, 10, 10, 10);
            seed(&mut second, &second_engine, 20, 20, 10);
            let first_engine = walk(&mut first, first_engine);
            assert_eq!(
                first.scenario.scripting.new_script_messages,
                ["speech:done", "audio:done"]
            );
            assert!(second.scenario.scripting.new_script_messages.is_empty());
            for speech in [true, false] {
                assert_eq!(completion_frame(&first_engine, speech, NAME), None);
                assert_eq!(completion_frame(&second_engine, speech, NAME), Some(20));
            }
            let second_engine = walk(&mut second, second_engine);
            assert_eq!(
                second.scenario.scripting.new_script_messages,
                [
                    "speech:waiting",
                    "audio:waiting"
                ]
            );
            for speech in [true, false] {
                assert_eq!(completion_frame(&second_engine, speech, NAME), Some(20));
            }
            second.timing.frame = 20;
            let second_engine = walk(&mut second, second_engine);
            assert_eq!(
                second.scenario.scripting.new_script_messages,
                [
                    "speech:waiting",
                    "audio:waiting",
                    "speech:done",
                    "audio:done"
                ]
            );
            for speech in [true, false] {
                assert_eq!(completion_frame(&second_engine, speech, NAME), None);
            }
            // A new first query on the first owner must not borrow the second
            // owner's newer clock or flushed rows. Missing sound length is zero.
            let _ = walk(&mut first, first_engine);
            assert_eq!(
                first.scenario.scripting.new_script_messages,
                [
                    "speech:done",
                    "audio:done",
                    "speech:done",
                    "audio:done"
                ]
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_timed_audio_queries_use_the_driver_without_a_retained_handler() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_timed_audio_queries_use_the_driver_without_a_retained_handler",
        || {
            let mut world = GameLogic::new();
            let engine = authored(None);
            seed(&mut world, &engine, 10, 20, 10);
            let engine = walk(&mut world, engine);
            assert_eq!(
                world.scenario.scripting.new_script_messages,
                ["speech:done", "audio:waiting"]
            );
            assert_eq!(completion_frame(&engine, true, NAME), None);
            assert_eq!(completion_frame(&engine, false, NAME), Some(20));
        },
    );
}

// Canonical timer rows are the actual ScriptEngine Xfer state, not hook seeds.
fn saved_timers(engine: &ScriptInterpreter, speech: u32, audio: u32) {
    let mut tail = engine.capture_continuation(Vec::new());
    tail.testing_speech = vec![(NAME.into(), speech)];
    tail.testing_audio = vec![(NAME.into(), audio)];
    engine.restore_archive_continuation(&tail);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_completion_queries_use_canonical_saved_timers() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_completion_queries_use_canonical_saved_timers",
        || {
            let mut first = GameLogic::new();
            let mut second = GameLogic::new();
            first.timing.frame = 10;
            second.timing.frame = 10;
            let first_engine = authored(Some(second.scenario.scripting.mission_scripts.clone()));
            let second_engine = authored(Some(first.scenario.scripting.mission_scripts.clone()));
            saved_timers(&first_engine, 10, 20);
            saved_timers(&second_engine, 20, 30);
            let first_engine = walk(&mut first, first_engine);
            assert_eq!(
                first.scenario.scripting.new_script_messages,
                ["speech:done", "audio:waiting"]
            );
            assert!(first_engine.capture_continuation(Vec::new()).testing_speech.is_empty());
            assert_eq!(
                first_engine.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 20)]
            );
            assert_eq!(
                second_engine.capture_continuation(Vec::new()).testing_speech,
                [(NAME.into(), 20)]
            );
            let second_engine = walk(&mut second, second_engine);
            assert_eq!(
                second.scenario.scripting.new_script_messages,
                [
                    "speech:waiting",
                    "audio:waiting"
                ]
            );
            assert_eq!(
                second_engine.capture_continuation(Vec::new()).testing_speech,
                [(NAME.into(), 20)]
            );
            assert_eq!(
                second_engine.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 30)]
            );
            second.timing.frame = 20;
            let second_engine = walk(&mut second, second_engine);
            assert!(second_engine.capture_continuation(Vec::new()).testing_speech.is_empty());
            assert_eq!(
                second_engine.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 30)]
            );
            assert_eq!(
                &second.scenario.scripting.new_script_messages[2..],
                ["speech:done", "audio:waiting"]
            );
            // Interleaving a newer second-world frame does not finish first's audio.
            let first_engine = walk(&mut first, first_engine);
            assert_eq!(
                &first.scenario.scripting.new_script_messages[2..],
                ["speech:done", "audio:waiting"]
            );
            assert_eq!(
                first_engine.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 20)]
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_main_completion_continues_through_typed_script_restore() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "actual_main_completion_continues_through_typed_script_restore",
        || {
            use crate::save_load::snapshot::world_runtime_persist;
            let mut source = GameLogic::new();
            source.timing.frame = 10;
            let engine = authored(None);
            saved_timers(&engine, 20, 30);
            let engine = walk(&mut source, engine);
            assert_eq!(
                source.scenario.scripting.new_script_messages,
                [
                    "speech:waiting",
                    "audio:waiting"
                ]
            );
            let foreign = authored(None);
            saved_timers(&foreign, 80, 90);
            source.install_script_interpreter(engine);
            let persist = world_runtime_persist::capture_world_runtime(&source);
            let source_engine = source.take_script_interpreter().unwrap();
            let encoded = generals_save::codec::encode(&persist).unwrap();
            let restored_persist: world_runtime_persist::WorldRuntimeSnapshot =
                generals_save::codec::decode_exact(&encoded).unwrap();
            let tail = restored_persist.script_engine_tail.as_ref().unwrap();
            assert_eq!(tail.testing_speech, [(NAME.into(), 20)]);
            assert_eq!(tail.testing_audio, [(NAME.into(), 30)]);
            let mut restored = GameLogic::new();
            restored.timing.frame = 19;
            restored.install_script_interpreter(authored(None));
            world_runtime_persist::restore_world_runtime(&restored_persist, &mut restored).unwrap();
            let engine = restored.take_script_interpreter().unwrap();
            let engine = walk(&mut restored, engine);
            assert_eq!(
                restored.scenario.scripting.new_script_messages,
                [
                    "speech:waiting",
                    "audio:waiting"
                ]
            );
            restored.timing.frame = 20;
            let engine = walk(&mut restored, engine);
            assert_eq!(
                &restored.scenario.scripting.new_script_messages[2..],
                ["speech:done", "audio:waiting"]
            );
            assert!(engine.capture_continuation(Vec::new()).testing_speech.is_empty());
            assert_eq!(
                engine.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 30)]
            );
            restored.timing.frame = 30;
            let engine = walk(&mut restored, engine);
            assert_eq!(
                &restored.scenario.scripting.new_script_messages[4..],
                ["speech:done", "audio:done"]
            );
            assert!(engine.capture_continuation(Vec::new()).testing_audio.is_empty());
            assert_eq!(
                foreign.capture_continuation(Vec::new()).testing_speech,
                [(NAME.into(), 80)]
            );
            assert_eq!(
                foreign.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 90)]
            );
            assert_eq!(
                source_engine.capture_continuation(Vec::new()).testing_speech,
                [(NAME.into(), 20)]
            );
            assert_eq!(
                source_engine.capture_continuation(Vec::new()).testing_audio,
                [(NAME.into(), 30)]
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn headless_completion_loads_retail_audio_without_opening_a_device() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "headless_completion_loads_retail_audio_without_opening_a_device",
        || {
            use crate::match_host::RetailWorldDefinitions;
            use game_engine::common::audio::game_audio::{
                get_audio_manager_in, initialize_global_audio_manager,
                sound_playback_hook_registered,
            };
            use game_engine::common::common_services::ApplicationChannels;

            let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
            let mut world = definitions.new_mounted_world().unwrap();
            let common = Arc::clone(world.services.world_services.common());
            assert!(get_audio_manager_in(&common).is_none());
            common.system.runtime_global_data.write().writable.audio_on = true;
            let random = world.timing.logic_random.seed_words();
            let mut engine =
                crate::game_logic::new_script_interpreter(world.services.world_services.common());
            install_completion_scripts(&mut engine, "GUIClick");
            world.timing.frame = 10;
            world.with_own_services_mut(|world| {
                walk(world, engine);
            });

            // ScriptEngine.cpp:7280,7315 needs the event catalog and duration
            // even when there is no client to consume playback requests.
            let manager =
                get_audio_manager_in(&common).expect("cold audio query loaded the catalog");
            assert!(manager
                .lock()
                .unwrap()
                .find_audio_event_info("GUIClick")
                .is_some());
            assert_eq!(world.timing.logic_random.seed_words(), random);
            assert!(
                common.system.rodio_stream_slot.lock().is_none(),
                "attempted to open a device"
            );
            assert!(!world.with_own_services(sound_playback_hook_registered));

            // The same mounts may also back an ordinary client. Keep its hooks
            // enabled even when the user's audio setting suppresses device I/O.
            let application = ApplicationChannels::with_shared_file_system(Arc::clone(
                &common.application.file_system,
            ));
            let peer = GameLogic::in_application(&Arc::new(application));
            peer.with_own_services(|| {
                game_engine::common::global_data::write().writable.audio_on = false;
                let other = initialize_global_audio_manager();
                assert!(!Arc::ptr_eq(&manager, &other));
                assert!(sound_playback_hook_registered());
            });
            world.with_own_services(|| {
                assert!(Arc::ptr_eq(&manager, &initialize_global_audio_manager()));
                assert!(!sound_playback_hook_registered());
            });
        },
    );
}
