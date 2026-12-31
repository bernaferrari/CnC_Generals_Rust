//! C++ GameEngine.cpp301 + GameLogic.cpp3669/3799: in-flight command tail
//! survives subsystem reset; the source frame increment observes NEW_GAME.
use super::*;
use game_engine::common::message_stream::{GameMessage, GameMessageArgumentType};
use game_engine::common::recorder::RecorderOwnerInputs;

fn fixture() -> (tempfile::TempDir, GameLogic) {
    let directory = tempfile::tempdir().unwrap();
    let mut world = GameLogic::new();
    world
        .timing.replay_pending
        .reset_recorder_owned(RecorderOwnerInputs {
            map: "Maps/SourceCommandPhase".into(),
            seed: 37,
            replay_directory: directory.path().join("Replays"),
            exe_crc: 0,
            ini_crc: 0,
            save_stats: false,
            stats_directory: directory.path().join("Stats"),
        });
    world.timing.frame = 37;
    world.restore_session_clock(37. * LOGIC_FRAME_TIMESTEP, world.timing.simulation_clock.carried_seconds());
    (directory, world)
}
fn boundary(progress: NativeTickProgress) -> NativeTickContinuation {
    match progress {
        NativeTickProgress::CommandBoundary(pending) => pending,
        NativeTickProgress::Complete(_) => panic!("source command must release world loan"),
        NativeTickProgress::Failed(error) => panic!("unexpected simulation failure: {error}"),
    }
}
fn begin(world: &mut GameLogic, messages: Vec<GameMessage>) -> NativeTickContinuation {
    world
        .timing.replay_pending
        .receive_client_messages(messages);
    boundary(world.begin_native_logic_tick(
        LOGIC_FRAME_TIMESTEP,
        Some(1),
        Default::default(),
        |_| None,
        |_| panic!("outgoing object/observer callbacks ran before command completion"),
    ))
}

#[test]
fn actual_source_clear_suspends_before_callbacks_and_advances_reset_frame_once() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_source_clear_suspends_before_callbacks_and_advances_reset_frame_once",
        || {
            let (_directory, mut world) = fixture();
            let mut pending = begin(
                &mut world,
                vec![GameMessage::new(GameMessageType::ClearGameData)],
            );
            assert_eq!(world.timing.frame, 37, "score must observe outgoing frame37");
            assert!(
                !world.work.host_logic_step_active,
                "Engine reset has no active world loan"
            );
            assert!(matches!(
                pending.take_action().unwrap(),
                NativeCommandAction::ClearGameData
            ));
            world.reset();
            let mut callbacks = 0;
            let result = world.resume_native_logic_tick(
                pending,
                NativeCommandCompletion::Cleared {
                    reset_performed: true,
                },
                Default::default(),
                |_| None,
                |receiving| {
                    callbacks += 1;
                    assert_eq!(receiving.timing.frame, 1, "source tail runs against cleared world");
                    assert!(receiving.objects.registered_is_empty());
                },
            );
            assert!(matches!(result, NativeTickProgress::Complete(_)));
            assert_eq!(callbacks, 1);
            assert_eq!(world.timing.frame, 1, "never increment stale outgoing frame37");
            assert_eq!(world.timing.simulation_clock.carried_seconds(), 0.);
            assert_eq!(world.get_total_play_time(), LOGIC_FRAME_TIMESTEP);
        },
    );
}

#[test]
fn actual_source_tail_retains_newgame_payload_and_prevents_reset_frame_increment() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_source_tail_retains_newgame_payload_and_prevents_reset_frame_increment",
        || {
            let (_directory, mut world) = fixture();
            let mut newgame = GameMessage::new(GameMessageType::NewGame);
            for value in [3, 2, 71, 60] {
                newgame.append_integer_argument(value);
            }
            let mut pending = begin(
                &mut world,
                vec![GameMessage::new(GameMessageType::ClearGameData), newgame],
            );
            assert!(matches!(
                pending.take_action().unwrap(),
                NativeCommandAction::ClearGameData
            ));
            world.reset();
            let mut pending = boundary(world.resume_native_logic_tick(
                pending,
                NativeCommandCompletion::Cleared {
                    reset_performed: true,
                },
                Default::default(),
                |_| None,
                |_| panic!("NEW_GAME must still be dispatched before object callbacks"),
            ));
            assert_eq!(world.timing.frame, 0);
            let NativeCommandAction::PrepareNewGame(message) = pending.take_action().unwrap()
            else {
                panic!("ordered NewGame tail lost during reset")
            };
            for (index, expected) in [3, 2, 71, 60].into_iter().enumerate() {
                assert!(
                    matches!(message.get_argument(index), Some(GameMessageArgumentType::Integer(value)) if *value == expected)
                );
            }
            let mut callbacks = 0;
            assert!(matches!(
                world.resume_native_logic_tick(
                    pending,
                    NativeCommandCompletion::NewGamePrepared { prepared: true },
                    Default::default(),
                    |_| { None },
                    |_| callbacks += 1
                ),
                NativeTickProgress::Complete(_)
            ));
            assert_eq!(callbacks, 1);
            assert_eq!(world.timing.frame, 0, "C++ !m_startNewGame guards final increment");
            assert_eq!(world.get_total_play_time(), 0.);
            assert!(
                world
                    .timing.replay_pending
                    .take_lifecycle_messages_owned()
                    .is_empty()
            );
        },
    );
}

#[test]
fn later_source_clear_cancels_prepared_start_guard_without_dropping_tail() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "later_source_clear_cancels_prepared_start_guard_without_dropping_tail",
        || {
            let (_directory, mut world) = fixture();
            let mut pending = begin(
                &mut world,
                vec![
                    GameMessage::new(GameMessageType::NewGame),
                    GameMessage::new(GameMessageType::ClearGameData),
                ],
            );
            assert!(matches!(
                pending.take_action().unwrap(),
                NativeCommandAction::PrepareNewGame(_)
            ));
            let mut pending = boundary(world.resume_native_logic_tick(
                pending,
                NativeCommandCompletion::NewGamePrepared { prepared: true },
                Default::default(),
                |_| None,
                |_| panic!("remaining clear not yet dispatched"),
            ));
            assert_eq!(world.timing.frame, 37);
            assert!(matches!(
                pending.take_action().unwrap(),
                NativeCommandAction::ClearGameData
            ));
            world.reset();
            assert!(matches!(
                world.resume_native_logic_tick(
                    pending,
                    NativeCommandCompletion::Cleared {
                        reset_performed: true
                    },
                    Default::default(),
                    |_| { None },
                    |_| {}
                ),
                NativeTickProgress::Complete(_)
            ));
            assert_eq!(
                world.timing.frame, 1,
                "later actual reset cancels earlier prepared-start guard"
            );
        },
    );
}

#[test]
fn source_prepare_updates_receiving_interpreter_and_rank_grants_only_humans() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "source_prepare_updates_receiving_interpreter_and_rank_grants_only_humans",
        || {
            let (_directory, mut receiving) = fixture();
            let mut foreign = GameLogic::new();
            foreign.prepare_native_command_difficulty(0);
            receiving.prepare_native_command_difficulty(2);
            receiving.prepare_native_command_mode(GameMode::SinglePlayer);
            assert_eq!(receiving.game_mode(), GameMode::SinglePlayer);
            assert_eq!(
                receiving.script_interpreter().unwrap().frame().difficulty,
                generals_game_domain::AIDifficulty::Hard
            );
            assert_eq!(
                foreign.script_interpreter().unwrap().frame().difficulty,
                generals_game_domain::AIDifficulty::Easy
            );
            receiving.roster.players.clear();
            receiving.roster.players.insert(
                0,
                crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "Human", true),
            );
            receiving.roster.players.insert(
                1,
                crate::game_logic::Player::new(
                    1,
                    crate::game_logic::Team::China,
                    "Computer",
                    false,
                ),
            );
            receiving.admit_native_initial_rank_points(37);
            // Player.cpp:2439 addSkillPoints REAL_TO_INT_CEIL(modifier * 37):
            // the retail fast_float_ceil lands one above an integral product.
            assert_eq!(receiving.roster.players[&0].skill_points, 38);
            assert_eq!(receiving.roster.players[&1].skill_points, 0);
            receiving.prepare_native_command_mode(GameMode::Shell);
            receiving.admit_native_initial_rank_points(71);
            assert_eq!(
                receiving.roster.players[&0].skill_points, 38,
                "Shell has no SP starting-rank grant"
            );
        },
    );
}

#[test]
fn source_cursor_rejects_a_foreign_receiving_world_before_mutating_it() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "source_cursor_rejects_a_foreign_receiving_world_before_mutating_it",
        || {
            let (_directory, mut source) = fixture();
            let mut foreign = GameLogic::new();
            foreign.timing.frame = 19;
            let mut pending = begin(
                &mut source,
                vec![GameMessage::new(GameMessageType::ClearGameData)],
            );
            assert!(matches!(
                pending.take_action().unwrap(),
                NativeCommandAction::ClearGameData
            ));
            assert!(pending.take_action().is_err());
            let rejected = foreign.resume_native_logic_tick(
                pending,
                NativeCommandCompletion::Cleared {
                    reset_performed: true,
                },
                Default::default(),
                |_| None,
                |_| panic!("foreign observer must never execute"),
            );
            assert!(matches!(rejected, NativeTickProgress::Failed(
                generals_sim::GameLogicError::Configuration(reason)
            ) if reason.contains("different receiving world")));
            assert_eq!(foreign.timing.frame, 19);
            assert_eq!(source.timing.frame, 37);
        },
    );
}

#[test]
fn invalid_command_resume_never_runs_the_frame_tail() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "invalid_command_resume_never_runs_the_frame_tail",
        || {
            for consume in [false, true] {
                let (_directory, mut world) = fixture();
                let mut cursor = begin(
                    &mut world,
                    vec![GameMessage::new(GameMessageType::ClearGameData)],
                );
                if consume {
                    cursor.take_action().unwrap();
                }
                let result = world.resume_native_logic_tick(
                    cursor,
                    NativeCommandCompletion::NewGamePrepared { prepared: true },
                    Default::default(),
                    |_| panic!("rejected command must not restart input"),
                    |_| panic!("rejected command must not advance observers"),
                );
                let NativeTickProgress::Failed(generals_sim::GameLogicError::Configuration(reason)) =
                    result
                else {
                    panic!("invalid continuation was not rejected");
                };
                assert!(reason.contains(if consume {
                    "does not match"
                } else {
                    "consume source action"
                }));
                assert_eq!(world.timing.frame, 37);
                assert!(!world.work.host_logic_step_active);
            }
        },
    );
}

#[derive(Debug, PartialEq)]
struct BudgetReceipt {
    frame: u32,
    sim_time_bits: u32,
    carry_bits: u32,
    advanced: usize,
    frozen: usize,
    budget_hit: bool,
    dropped: bool,
    before: Vec<u32>,
    after: Vec<(u32, u32)>,
}

fn budget_receipt(
    mut message: Option<GameMessage>,
    late: bool,
    freeze_after_first: bool,
    budget: Option<usize>,
    delta: f32,
) -> BudgetReceipt {
    let (_directory, mut world) = fixture();
    if !late {
        if let Some(message) = message.take() {
            world
                .timing.replay_pending
                .receive_client_messages(vec![message]);
        }
    }
    let mut before_frames = Vec::new();
    let mut after_frames = Vec::new();
    {
        let mut before = |frame| {
            before_frames.push(frame);
            None
        };
        let mut after = |receiving: &mut GameLogic| {
            after_frames.push((receiving.timing.frame, receiving.get_total_play_time().to_bits()));
            if freeze_after_first {
                receiving.set_script_time_frozen_for_test(true);
            }
            if let Some(message) = message.take() {
                receiving
                    .timing.replay_pending
                    .receive_client_messages(vec![message]);
            }
        };
        let mut progress = world.begin_native_logic_tick(
            delta,
            budget,
            Default::default(),
            &mut before,
            &mut after,
        );
        loop {
            let NativeTickProgress::CommandBoundary(mut cursor) = progress else {
                break;
            };
            let completion = match cursor.take_action().unwrap() {
                NativeCommandAction::ClearGameData => NativeCommandCompletion::Cleared {
                    reset_performed: false,
                },
                NativeCommandAction::PrepareNewGame(_) => {
                    NativeCommandCompletion::NewGamePrepared { prepared: false }
                }
            };
            progress = world.resume_native_logic_tick(
                cursor,
                completion,
                Default::default(),
                &mut before,
                &mut after,
            );
        }
    }
    let diagnostics = world.fixed_step_diagnostics();
    BudgetReceipt {
        frame: world.timing.frame,
        sim_time_bits: world.get_total_play_time().to_bits(),
        carry_bits: world.timing.simulation_clock.carried_seconds().to_bits(),
        advanced: diagnostics.steps_run,
        frozen: diagnostics.frozen_steps,
        budget_hit: diagnostics.budget_hit,
        dropped: diagnostics.dropped_excess_time,
        before: before_frames,
        after: after_frames,
    }
}

#[test]
fn standalone_and_native_admit_the_same_fixed_frames_across_pause_and_freeze() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "standalone_and_native_admit_the_same_fixed_frames_across_pause_and_freeze",
        || {
            let (_headless_dir, mut headless) = fixture();
            let (_native_dir, mut native) = fixture();
            let clock_bits = |world: &GameLogic| {
                let clock = world.snapshot_session_clock();
                (clock.elapsed_seconds.to_bits(), clock.carried_seconds.to_bits())
            };
            headless.set_logic_random_seed(71);
            native.set_logic_random_seed(71);
            let mut before = Vec::new();
            let mut after = Vec::new();
            for (paused, frozen, expected) in [
                (false, false, 38),
                (true, false, 38),
                (false, true, 38),
                (false, false, 39),
            ] {
                for world in [&mut headless, &mut native] {
                    world.timing.is_paused = paused;
                    world.set_script_time_frozen_for_test(frozen);
                }
                let previous = clock_bits(&native);
                headless.with_own_services_mut(GameLogic::update);
                assert_eq!(clock_bits(&native), previous);
                let progress = native.begin_native_logic_tick(
                    LOGIC_FRAME_TIMESTEP,
                    None,
                    Default::default(),
                    |frame| {
                        before.push(frame);
                        Some(frame)
                    },
                    |world| after.push(world.timing.frame),
                );
                let NativeTickProgress::Complete(snapshot) = progress else {
                    panic!("command-free frame did not complete");
                };
                assert_eq!(snapshot.frame, expected);
                assert_eq!(snapshot, headless.sim_timing_snapshot());
                assert_eq!(clock_bits(&headless), clock_bits(&native));
                assert_eq!(headless.timing.logic_random.seed_words(), native.timing.logic_random.seed_words());
                assert_eq!(headless.logic_crc(), native.logic_crc());
            }
            assert_eq!(before, [37, 38, 38], "frozen scripts still receive a frame");
            assert_eq!(after, [38, 39], "only completed frames advance the observer");
        },
    );
}

#[test]
fn explicit_zero_budget_preserves_debt_across_host_and_standalone_steps() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "explicit_zero_budget_preserves_debt_across_host_and_standalone_steps",
        || {
            let (_a, mut standalone) = fixture();
            let (_b, mut native) = fixture();
            standalone.set_logic_random_seed(71);
            native.set_logic_random_seed(71);
            let mut delivered = Vec::new();
            for (seconds, frame, hit) in [
                (2.5 * LOGIC_FRAME_TIMESTEP, 38, true),
                (0.0, 39, false),
                (0.0, 39, false),
            ] {
                let expected = standalone.update_with_dt_budget(seconds, 0);
                let result = native.begin_native_logic_tick(
                    seconds,
                    Some(0),
                    Default::default(),
                    |_| None,
                    |world| delivered.push(world.timing.frame),
                );
                let NativeTickProgress::Complete(actual) = result else {
                    panic!("uninterrupted host step must finish");
                };
                assert_eq!(actual.frame, frame);
                assert_eq!(actual.budget_hit, hit);
                assert_eq!(actual, expected);
                assert_eq!(native.logic_crc(), standalone.logic_crc());
                assert_eq!(native.timing.logic_random.seed_words(), standalone.timing.logic_random.seed_words());
            }
            assert_eq!(delivered, [38, 39]);
            assert!((native.snapshot_session_clock().carried_seconds - 0.5 * LOGIC_FRAME_TIMESTEP).abs() < f32::EPSILON);
        },
    );
}

#[test]
fn resumed_batch_lends_each_client_hint_once_and_only_to_the_current_receiver() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "resumed_batch_lends_each_client_hint_once_and_only_to_the_current_receiver",
        || {
            #[derive(Default)]
            struct Hints(Vec<Option<u32>>);
            impl crate::game_logic::ScriptUiEffects for Hints {
                fn admit_command_hint_client_frame(&mut self, frame: Option<u32>) {
                    self.0.push(frame);
                }
                fn weather_visible(&mut self, _: bool) {}
                fn letterbox(
                    &mut self,
                    _: &mut crate::presentation_frame::camera::SessionCamera,
                    _: bool,
                    _: bool,
                    _: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<'_>,
                    _: bool,
                ) {}
            }
            let (_directory, mut world) = fixture();
            let mut first = Hints::default();
            let mut resumed = Hints::default();
            world.timing.replay_pending.receive_client_messages(vec![
                GameMessage::new(GameMessageType::ClearGameData),
            ]);
            let mut cursor = boundary(world.begin_native_logic_tick(
                3.25 * LOGIC_FRAME_TIMESTEP,
                Some(3),
                crate::game_logic::ScriptPresentationEffects { ui: Some(&mut first), ..Default::default() },
                |frame| Some(frame + 100),
                |_| panic!("incomplete frame was published"),
            ));
            assert!(matches!(cursor.take_action().unwrap(), NativeCommandAction::ClearGameData));
            let mut after = Vec::new();
            let result = world.resume_native_logic_tick(
                cursor,
                NativeCommandCompletion::Cleared { reset_performed: false },
                crate::game_logic::ScriptPresentationEffects { ui: Some(&mut resumed), ..Default::default() },
                |frame| Some(frame + 200),
                |logic| after.push(logic.timing.frame),
            );
            assert!(matches!(result, NativeTickProgress::Complete(_)));
            assert_eq!(first.0, [Some(137)]);
            assert_eq!(resumed.0, [Some(238), Some(239)]);
            assert_eq!(after, [38, 39, 40]);
            world.tick_logic_frame_with_script_ui(
                LOGIC_FRAME_TIMESTEP, None, Some(&mut resumed), |_| {}, |_| {},
            );
            assert_eq!(resumed.0, [Some(238), Some(239)], "standalone grants no hint");
        },
    );
}

#[test]
fn ignored_source_lifecycle_preserves_entire_original_fixed_step_budget() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "ignored_source_lifecycle_preserves_entire_original_fixed_step_budget",
        || {
            for (budget, delta, late, freeze) in [
                (Some(4), 4. * LOGIC_FRAME_TIMESTEP, false, false),
                (Some(4), 6. * LOGIC_FRAME_TIMESTEP, false, false),
                (None, 6. * LOGIC_FRAME_TIMESTEP, false, false),
                (Some(4), 6. * LOGIC_FRAME_TIMESTEP, true, false),
                (Some(4), 6. * LOGIC_FRAME_TIMESTEP, false, true),
            ] {
                let neutral = budget_receipt(None, late, freeze, budget, delta);
                for kind in [GameMessageType::ClearGameData, GameMessageType::NewGame] {
                    let receiving = budget_receipt(
                        Some(GameMessage::new(kind)),
                        late,
                        freeze,
                        budget,
                        delta,
                    );
                    assert_eq!(
                        receiving, neutral,
                        "ignored source command changed counts, carry, logic clock, or client callbacks: budget={budget:?} late={late} freeze={freeze}"
                    );
                }
            }
        },
    );
}

// Existing fixture()/begin()/boundary() exercise the actual receiving Recorder
// and private non-Clone cursor. This does not construct a native Engine.
fn repeated_new_game_message(difficulty: i32, rank: i32, fps: i32) -> GameMessage {
    let mut message = GameMessage::new(GameMessageType::NewGame);
    for value in [0, difficulty, rank, fps] {
        message.append_integer_argument(value);
    }
    message
}
fn prepare_retained_new_game(world: &mut GameLogic, message: GameMessage) -> [i32; 4] {
    let mut values = [0; 4];
    for (index, value) in values.iter_mut().enumerate() {
        let Some(GameMessageArgumentType::Integer(actual)) = message.get_argument(index) else {
            panic!("real admitted NewGame lost integer payload {index}")
        };
        *value = *actual;
    }
    assert_eq!(values[0], 0); // Original GAME_SINGLE_PLAYER, not a fabricated None mode.
    world.prepare_native_command_difficulty(values[1]);
    world.prepare_native_command_mode(GameMode::SinglePlayer);
    values
}
fn resume_repeated_cursor(
    world: &mut GameLogic,
    cursor: NativeTickContinuation,
    completion: NativeCommandCompletion,
    after: impl FnMut(&mut GameLogic),
) -> NativeTickProgress {
    world.resume_native_logic_tick(cursor, completion, Default::default(), |_| None, after)
}

#[test]
fn repeated_source_newgame_replaces_preparation_and_retains_first_stage_frame_guard() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "repeated_source_newgame_replaces_preparation_and_retains_first_stage_frame_guard",
        || {
            let (_directory, mut world) = fixture();
            let source_frame = world.timing.frame;
            let mut first = begin(
                &mut world,
                vec![
                    repeated_new_game_message(0, 11, 30),
                    repeated_new_game_message(2, 29, 60),
                ],
            );
            let NativeCommandAction::PrepareNewGame(message) = first.take_action().unwrap() else {
                panic!("first start")
            };
            assert_eq!(
                prepare_retained_new_game(&mut world, message),
                [0, 0, 11, 30]
            );
            let mut second = boundary(resume_repeated_cursor(
                &mut world,
                first,
                NativeCommandCompletion::NewGamePrepared { prepared: true },
                |_| panic!("second NewGame must dispatch before completed-step observer"),
            ));
            let NativeCommandAction::PrepareNewGame(message) = second.take_action().unwrap() else {
                panic!("second start")
            };
            assert_eq!(
                prepare_retained_new_game(&mut world, message),
                [0, 2, 29, 60]
            );
            let mut callbacks = 0;
            assert!(matches!(
                resume_repeated_cursor(
                    &mut world,
                    second,
                    NativeCommandCompletion::NewGamePrepared { prepared: true },
                    |receiving| {
                        callbacks += 1;
                        assert_eq!(receiving.timing.frame, source_frame);
                    }
                ),
                NativeTickProgress::Complete(_)
            ));
            assert_eq!(callbacks, 1);
            assert_eq!(
                world.timing.frame, source_frame,
                "prepareNewGame resets start flag before EACH startNewGame first stage; do not synchronously load on second message"
            );
            assert_eq!(
                world.script_interpreter().unwrap().frame().difficulty,
                generals_game_domain::AIDifficulty::Hard
            );
        },
    );
}

#[test]
fn repeated_source_newgame_then_clear_cancels_guard_only_after_actual_reset() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "repeated_source_newgame_then_clear_cancels_guard_only_after_actual_reset",
        || {
            let (_directory, mut world) = fixture();
            let mut cursor = begin(
                &mut world,
                vec![
                    repeated_new_game_message(0, 11, 30),
                    repeated_new_game_message(2, 29, 60),
                    GameMessage::new(GameMessageType::ClearGameData),
                ],
            );
            for expected in [[0, 0, 11, 30], [0, 2, 29, 60]] {
                let NativeCommandAction::PrepareNewGame(message) = cursor.take_action().unwrap()
                else {
                    panic!("ordered start")
                };
                assert_eq!(prepare_retained_new_game(&mut world, message), expected);
                cursor = boundary(resume_repeated_cursor(
                    &mut world,
                    cursor,
                    NativeCommandCompletion::NewGamePrepared { prepared: true },
                    |_| panic!("Clear must still dispatch before completed observer"),
                ));
            }
            assert!(matches!(
                cursor.take_action().unwrap(),
                NativeCommandAction::ClearGameData
            ));
            assert_eq!(
                world.game_mode(),
                GameMode::SinglePlayer,
                "native Clear sees prepared non-None mode even before a map loads"
            );
            world.reset();
            world.finish_clear_game_data_after_reset();
            assert!(matches!(
                resume_repeated_cursor(
                    &mut world,
                    cursor,
                    NativeCommandCompletion::Cleared {
                        reset_performed: true
                    },
                    |_| {}
                ),
                NativeTickProgress::Complete(_)
            ));
            assert_eq!(
                world.timing.frame, 1,
                "actual later reset cancels both prepared guards"
            );
            assert_eq!(world.game_mode(), GameMode::None);
        },
    );
}

#[test]
fn queued_selection_and_control_group_messages_execute_in_admission_order() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_selection_and_control_group_messages_execute_in_admission_order",
        || {
            use crate::command_system::{CommandType, GameCommand, ModifierKeys};
            use crate::game_logic::{KindOf, ObjectId, Player, Team, ThingTemplate};

            fn command(command_type: CommandType) -> GameCommand {
                GameCommand {
                    command_type,
                    player_id: 0,
                    command_id: 0,
                    timestamp: std::time::UNIX_EPOCH,
                    selected_units: Vec::new(),
                    modifier_keys: ModifierKeys::default(),
                }
            }

            fn roster() -> (GameLogic, ObjectId, ObjectId) {
                let mut world = GameLogic::new();
                let mut template = ThingTemplate::new("OrderedSelectionProbe");
                template
                    .set_health(100.0)
                    .add_kind_of(KindOf::Infantry)
                    .add_kind_of(KindOf::Selectable);
                world.definitions.templates.insert(template.name.clone(), template);
                world.add_player(Player::new(0, Team::USA, "OrderedSelection", true));
                let clicked = world
                    .create_object_for_player("OrderedSelectionProbe", 0, glam::Vec3::new(0.0, 0.0, 0.0))
                    .expect("clicked object");
                let grouped = world
                    .create_object_for_player("OrderedSelectionProbe", 0, glam::Vec3::new(10.0, 0.0, 0.0))
                    .expect("grouped object");
                world.process_player_create_team(0, 3, &[grouped]);
                (world, clicked, grouped)
            }

            // Selection admitted before the team operation is already in the
            // Player selection when AddTeam reads it at command execution time.
            let (mut world, clicked, grouped) = roster();
            world.queue_command(command(CommandType::CreateSelectedGroup {
                create_new: true,
                units: vec![clicked],
            }));
            world.queue_command(command(CommandType::AddTeamSlot { slot: 3 }));
            world.process_commands();
            assert_eq!(world.player_selected_objects(0), vec![clicked, grouped]);

            // The reverse admission order must reverse the authoritative result:
            // AddTeam first appends its member, then the later full selection
            // replaces it. This is the ordering a single user-input FIFO must
            // preserve rather than applying selection synchronously at input time.
            let (mut world, clicked, grouped) = roster();
            world.queue_command(command(CommandType::AddTeamSlot { slot: 3 }));
            world.queue_command(command(CommandType::CreateSelectedGroup {
                create_new: true,
                units: vec![clicked],
            }));
            world.process_commands();
            assert_eq!(world.player_selected_objects(0), vec![clicked]);
        },
    );
}

#[test]
fn standalone_client_team_order_is_executed_once_in_the_receiving_world() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "standalone_client_team_order_is_executed_once_in_the_receiving_world",
        || {
            use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

            let (_directory, mut world) = fixture();
            let mut template = ThingTemplate::new("CommandProbe");
            template
                .set_health(100.0)
                .add_kind_of(KindOf::Infantry)
                .add_kind_of(KindOf::Selectable);
            world
                .definitions
                .templates
                .insert(template.name.clone(), template);
            world.add_player(Player::new(0, Team::USA, "Commander", true));
            let unit = world
                .create_object_for_player("CommandProbe", 0, glam::Vec3::ZERO)
                .unwrap();
            let mut assign = GameMessage::with_player(GameMessageType::CreateTeamSlot(3), 0);
            assign.append_object_id_argument(unit.0);
            world.timing.replay_pending.receive_client_messages(vec![
                assign,
                GameMessage::with_player(GameMessageType::SelectTeamSlot(3), 0),
            ]);
            world.process_commands();
            assert_eq!(world.player_hotkey_squad_ids(0, 3), [unit]);
            assert_eq!(world.player_selected_objects(0), [unit]);
            assert!(world.timing.replay_pending.take_team_ops().is_empty());

            // The synchronous shell drain must observe routed input even
            // when the direct command queue has no entries.
            world
                .timing
                .replay_pending
                .receive_client_messages(vec![GameMessage::with_player(
                    GameMessageType::SelectTeamSlot(4),
                    0,
                )]);
            assert!(world.has_pending_commands());
            assert!(!world.process_commands_if_needed_with_effects(&mut Default::default()));
            assert_eq!(world.player_selected_objects(0), [unit]);
            world.timing.frame += 1;
            assert!(world.process_commands_if_needed_with_effects(&mut Default::default()));
            assert!(!world.has_pending_commands());
            assert!(world.player_selected_objects(0).is_empty());
            assert!(!world.process_commands_if_needed_with_effects(&mut Default::default()));
        },
    );
}
