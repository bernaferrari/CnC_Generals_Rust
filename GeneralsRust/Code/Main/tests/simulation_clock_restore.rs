use generals_main::game_logic::GameLogic;
use generals_main::save_load::{SnapshotBuilder, WorldSnapshot, snapshot::TerrainHeightSnapshot};
use generals_sim::{terrain::TerrainHeightMapSnapshot, time::SimulationClockSnapshot};

#[test]
fn restored_budgeted_time_is_consumed_once_without_a_render_clock() {
    let step = generals_sim::time::LOGIC_FRAME_TIMESTEP;
    let mut original = GameLogic::new();
    let offered = original.update_with_dt_budget(3.25 * step, 0);
    assert_eq!(offered.steps_run, 1);
    assert!(offered.budget_hit);
    assert!(offered.accumulated_time_seconds > 2.0 * step);

    let builder = SnapshotBuilder::new();
    let bytes = builder
        .create_world_snapshot(&original)
        .unwrap()
        .to_bytes()
        .unwrap();
    let mut restored = GameLogic::new();
    builder
        .restore_from_snapshot(&WorldSnapshot::from_bytes(&bytes).unwrap(), &mut restored)
        .unwrap();
    for (frame, steps, exhausted) in [(2, 1, true), (3, 1, false), (3, 0, false)] {
        let actual = restored.update_with_dt_budget(0.0, 1);
        assert_eq!(actual, original.update_with_dt_budget(0.0, 1));
        assert_eq!(
            (actual.frame, actual.steps_run, actual.budget_hit),
            (frame, steps, exhausted)
        );
        assert_eq!(
            restored.get_total_play_time(),
            original.get_total_play_time()
        );
    }
    let carry = restored.sim_timing_snapshot().accumulated_time_seconds;
    assert!((carry - 0.25 * step).abs() < f32::EPSILON);
}

#[test]
fn snapshot_restores_session_clock_and_partial_fixed_step() {
    let mut original = GameLogic::new();
    let initial = original.update_with_dt(0.05);
    assert_eq!(initial.steps_run, 1);
    assert!(initial.accumulated_time_seconds > 0.0);
    let saved_time = original.get_total_play_time();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&original).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&bytes).unwrap();

    let deltas = [0.01, 0.015, 0.025, 0.04, 0.005];
    let mut expected = Vec::new();
    for delta in deltas {
        let timing = original.update_with_dt(delta);
        expected.push((
            timing.frame,
            timing.steps_run,
            timing.accumulated_time_seconds,
            original.get_total_play_time(),
        ));
    }
    let mut fresh = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut fresh)
        .unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut original)
        .unwrap();
    assert_eq!(fresh.get_total_play_time(), saved_time);
    assert_eq!(original.get_total_play_time(), saved_time);
    for (delta, expected) in deltas.into_iter().zip(expected) {
        for world in [&mut fresh, &mut original] {
            let timing = world.update_with_dt(delta);
            assert_eq!(
                (
                    timing.frame,
                    timing.steps_run,
                    timing.accumulated_time_seconds,
                    world.get_total_play_time()
                ),
                expected
            );
        }
    }
}

#[test]
fn invalid_clock_is_rejected_before_mutating_a_session() {
    let mut world = GameLogic::new();
    world.update_with_dt(0.05);
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let frame = world.get_frame();
    let time = world.get_total_play_time();
    for (elapsed_seconds, carried_seconds) in [(f32::NAN, 0.0), (time, -0.1)] {
        snapshot.session_clock = SimulationClockSnapshot {
            elapsed_seconds,
            carried_seconds,
        };
        assert!(snapshot.to_bytes().is_err());
        let malformed = generals_save::codec::encode(&snapshot).unwrap();
        assert!(WorldSnapshot::from_bytes(&malformed).is_err());
        let error = builder
            .restore_from_snapshot(&snapshot, &mut world)
            .unwrap_err();
        assert!(error.to_string().contains("invalid session clock"));
        assert_eq!(world.get_frame(), frame);
        assert_eq!(world.get_total_play_time(), time);
    }
}

#[test]
fn malformed_terrain_is_rejected_before_replacing_a_live_session() {
    use generals_main::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    let builder = SnapshotBuilder::new();
    let mut source = GameLogic::new();
    source.add_player(Player::new(7, Team::USA, "Receiving player", true));
    for _ in 0..3 {
        source.update_with_dt(1.0 / 30.0);
    }
    for malformed in 0..4 {
        let mut receiving = GameLogic::new();
        receiving.add_player(Player::new(7, Team::USA, "Receiving player", true));
        receiving
            .definitions
            .templates
            .insert("RestoreProbe".into(), ThingTemplate::new("RestoreProbe"));
        let object = receiving
            .create_object_for_player("RestoreProbe", 7, Vec3::ZERO)
            .unwrap();
        receiving.update_with_dt(0.04);
        let frame = receiving.get_frame();
        let time = receiving.get_total_play_time();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot.terrain.passability_map.clear();
        match malformed {
            0 => {
                snapshot.terrain.heights = TerrainHeightSnapshot::Raw(TerrainHeightMapSnapshot {
                    width: 2,
                    height: 2,
                    border: 0,
                    samples: vec![0; 3],
                });
            }
            1 => {
                snapshot.terrain.width = 2;
                snapshot.terrain.height = 2;
                snapshot.terrain.heights = TerrainHeightSnapshot::Coarse(vec![0.0; 3]);
            }
            _ => {
                snapshot.terrain.width = 2;
                snapshot.terrain.height = 2;
                snapshot.terrain.passability_map = if malformed == 2 {
                    vec![0; 3] // Short grid.
                } else {
                    vec![0, 0, 0, u8::MAX] // Unknown cell type, correct length.
                };
            }
        }
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        let expected = match malformed {
            0 => "invalid complete terrain byte grid",
            1 => "invalid coarse terrain height grid",
            _ => "invalid terrain passability grid",
        };
        assert!(error.to_string().contains(expected), "{error:?}");
        assert_eq!(receiving.get_frame(), frame, "malformed case {malformed}");
        assert_eq!(receiving.get_total_play_time(), time);
        assert!(receiving.get_player(7).is_some());
        assert!(receiving.host_object(object).is_some());
        assert_eq!(source.get_frame(), 3);
        assert!(source.get_player(7).is_some());
    }
}

#[test]
fn version_zero_preserves_clock_independently_of_the_logic_frame() {
    let mut source = GameLogic::new();
    source.set_current_frame(90);
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let snapshot = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
    let mut receiver = GameLogic::new();
    builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap();
    assert_eq!(receiver.get_frame(), 90);
    assert_eq!(receiver.get_total_play_time(), 0.0);
    assert_eq!(receiver.update_with_dt(0.01).steps_run, 0);
}

#[test]
fn ai_clock_follows_logic_steps_across_uneven_updates_and_restore() {
    use generals_main::game_logic::{Player, Team};
    let quarter_step = generals_sim::time::LOGIC_FRAME_TIMESTEP / 4.0;
    // Both schedules reach a full step on the same call with different partial carries.
    let uneven = [0.0, 2.0 * quarter_step, 0.0, 2.0 * quarter_step];
    let mut first = GameLogic::new();
    let mut second = GameLogic::new();
    for world in [&mut first, &mut second] {
        world.add_player(Player::new(0, Team::USA, "Human", true));
        world.add_player(Player::new(1, Team::GLA, "AI", false));
        world.setup_skirmish_ai(0);
        assert_eq!(world.host_ai_player_count(), 1);
    }
    let mut saw_ai_update = false;
    for delta in uneven.into_iter().cycle().take(12) {
        let a = first.update_with_dt(quarter_step);
        let b = second.update_with_dt(delta);
        assert_eq!((a.frame, a.steps_run), (b.frame, b.steps_run));
        assert_eq!(first.get_total_play_time(), second.get_total_play_time());
        assert!((first.get_total_play_time() - a.frame as f32 / 30.0).abs() < 0.00001);
        let first_ai = first.capture_ai_player_queue_persist();
        let second_ai = second.capture_ai_player_queue_persist();
        assert_eq!(first_ai.len(), 1);
        assert_eq!(second_ai.len(), 1);
        assert_eq!(first_ai[0].last_update_time, second_ai[0].last_update_time);
        if a.frame > 1 {
            assert!((first_ai[0].last_update_time - (a.frame - 1) as f32 / 30.0).abs() < 0.00001);
            saw_ai_update = true;
        }
    }
    assert!(saw_ai_update, "the owned AI must actually update");

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&first).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "Human", true));
    restored.add_player(Player::new(1, Team::GLA, "AI", false));
    restored.setup_skirmish_ai(0);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    for delta in uneven.into_iter().cycle().take(12) {
        let a = first.update_with_dt(quarter_step);
        let b = restored.update_with_dt(delta);
        assert_eq!((a.frame, a.steps_run), (b.frame, b.steps_run));
        let a_ai = first.capture_ai_player_queue_persist();
        let b_ai = restored.capture_ai_player_queue_persist();
        assert_eq!(a_ai.len(), 1);
        assert_eq!(b_ai.len(), 1);
        assert_eq!(a_ai[0].last_update_time, b_ai[0].last_update_time);
        assert_eq!(a_ai[0].next_team_time, b_ai[0].next_team_time);
        assert_eq!(a_ai[0].next_building_time, b_ai[0].next_building_time);
    }
}
