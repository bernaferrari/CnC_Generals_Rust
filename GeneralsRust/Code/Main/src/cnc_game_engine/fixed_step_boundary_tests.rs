//! Execute the same borrowed fixed-step adapter used by the live engine.
use super::*;
use crate::presentation_frame::{PresentationFrame, RenderableObject};

#[path = "owned_frame_boundary_tests.rs"]
mod owned_frames;

fn fixture(name: &str, health: f32) -> (GameLogic, ObjectId) {
    fixture_with(name, health, &[])
}

/// A started skirmish whose admitted content authors the witness walker,
/// both players' victory-counting keep-alives and `extra` (C++ loads every
/// Object INI before NewGame).
fn fixture_with(
    name: &str,
    health: f32,
    extra: &[crate::fixture_content::FixtureObject],
) -> (GameLogic, ObjectId) {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    let mut logic = GameLogic::new();
    let config = crate::skirmish_config::golden_skirmish_config(name);
    let mut objects = vec![
        FixtureObject::new("BoundaryKeepAlive")
            .kind_of("STRUCTURE MP_COUNT_FOR_VICTORY")
            .energy(0)
            .health(1000.0),
        FixtureObject::new(name)
            .kind_of("INFANTRY")
            .health(health)
            .walker()
            .instant_death(),
    ];
    objects.extend_from_slice(extra);
    admit_fixture_objects(&mut logic, &objects);
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &config).expect("content admission");
    // Retail short-game rules defeat structure-less players and remove their
    // armies. Admit both players' real victory-counting structures so these
    // fixed-step witnesses survive ordinary victory processing.
    for (team, position) in [
        (Team::USA, Vec3::new(60.0, 0.0, 60.0)),
        (Team::GLA, Vec3::new(160.0, 0.0, 160.0)),
    ] {
        logic
            .create_object("BoundaryKeepAlive", team, position)
            .expect("retail victory fixture");
    }
    let id = logic
        .create_object(name, Team::USA, Vec3::new(3.0, 0.0, 4.0))
        .expect("object admission");
    assert!(logic.host_object(id).is_some());
    (logic, id)
}

fn frame_object(frame: &PresentationFrame, id: ObjectId) -> Option<&RenderableObject> {
    frame.objects.iter().find(|row| row.id == id)
}

#[test]
fn presentation_observes_each_completed_frame_before_the_next_step() {
    let (mut logic, id) = fixture("BoundaryOwner", 100.0);
    let mut frames = Vec::new();
    let mut observed_frames = Vec::new();
    let snap = CnCGameEngine::host_update_logic_frame(
        &mut logic,
        false,
        2.0 / 30.0,
        None,
        Some(2),
        |_| {},
        |owner| {
            frames.push(owner.get_frame());
            owner.complete_presentation_observations();
            let frame = PresentationFrame::try_build_from_logic(owner, 0).unwrap();
            observed_frames.push(frame.frame.0);
            assert_eq!(frame_object(&frame, id).unwrap().health_current, 100.0);
        },
    );
    assert_eq!(snap.steps_run, 2);
    assert_eq!(snap.frame, 2);
    assert_eq!(
        frames,
        vec![1, 2],
        "each boundary precedes the next host step"
    );
    assert_eq!(
        observed_frames,
        vec![1, 2],
        "observations copy each completed frame"
    );
}

#[test]
fn same_id_world_boundaries_keep_their_own_presented_health() {
    let (mut a, id_a) = fixture("BoundaryA", 100.0);
    let (mut b, id_b) = fixture("BoundaryB", 240.0);
    assert_eq!(id_a, id_b);
    let mut a_frames = Vec::new();
    let mut b_frames = Vec::new();
    CnCGameEngine::host_update_logic_frame(
        &mut a,
        false,
        2.0 / 30.0,
        None,
        Some(2),
        |_| {},
        |owner| {
            a_frames.push(owner.get_frame());
            owner.complete_presentation_observations();
            let outer_frame = PresentationFrame::try_build_from_logic(owner, 0).unwrap();
            assert_eq!(owner.host_authoritative_health(id_a), Some(100.0));
            CnCGameEngine::host_update_logic_frame(
                &mut b,
                false,
                1.0 / 30.0,
                None,
                Some(1),
                |_| {},
                |other| {
                    b_frames.push(other.get_frame());
                    other.complete_presentation_observations();
                    let frame = PresentationFrame::try_build_from_logic(other, 0).unwrap();
                    assert_eq!(frame.frame.0, other.get_frame());
                    assert_eq!(frame_object(&frame, id_b).unwrap().health_current, 240.0);
                    assert_eq!(other.host_authoritative_health(id_b), Some(240.0));
                },
            );
            assert_eq!(
                owner.host_authoritative_health(id_a),
                Some(100.0),
                "B cannot change A's owner"
            );
            assert_eq!(outer_frame.frame.0, owner.get_frame());
            assert_eq!(
                frame_object(&outer_frame, id_a).unwrap().health_current,
                100.0
            );
        },
    );
    assert_eq!(a_frames, vec![1, 2]);
    assert_eq!(b_frames, vec![1, 2]);
    assert_eq!(a.get_frame(), 2);
    assert_eq!(b.get_frame(), 2);
}

#[test]
fn display_delta_drives_only_the_unpaced_match_and_preserves_budgeted_carry() {
    let step = generals_sim::time::LOGIC_FRAME_TIMESTEP;
    let timing = FrameTiming {
        frame_number: 300,
        delta_time: Duration::from_millis(75),
        total_time: Duration::from_secs(10),
        fps: 30.0,
        frame_start: Instant::now(),
        sync_time: 10_000,
        previous_sync_time: 9967,
    };
    let fallback = step * 0.5;
    assert_eq!(CnCGameEngine::native_logic_elapsed(fallback, Some(&timing), true, true), fallback);
    assert_eq!(CnCGameEngine::native_logic_elapsed(fallback, Some(&timing), false, true), step);
    assert_eq!(CnCGameEngine::native_logic_elapsed(fallback, None, false, false), fallback);

    // The renderer may have been running for a long time before this match began.
    // Neither its absolute clock nor the caller's zero fallback belongs to the world.
    for total_time in [timing.total_time, Duration::from_secs(86_400)] {
        let timing = FrameTiming { total_time, ..timing };
        let mut world = GameLogic::new();
        let mut completed = Vec::new();
        let snap = CnCGameEngine::host_update_logic_frame(
            &mut world,
            false,
            0.0,
            Some(&timing),
            Some(1),
            |frame| assert_eq!(frame, 0),
            |world| completed.push(world.get_frame()),
        );
        assert_eq!(completed, [1]);
        assert_eq!(snap.frame, 1);
        assert!(snap.budget_hit);
        assert_eq!(snap.accumulated_time_seconds, timing.delta_seconds() - step);
        assert_eq!(world.get_total_play_time(), step);
    }

    let mut frozen = GameLogic::new();
    frozen.set_script_time_frozen_for_test(true);
    let snap = CnCGameEngine::host_update_logic_frame(
        &mut frozen,
        false,
        0.0,
        Some(&timing),
        Some(1),
        |frame| assert_eq!(frame, 0),
        |_| panic!("a frozen step cannot deliver"),
    );
    assert_eq!(snap.steps_run, 0);
    assert_eq!(frozen.fixed_step_diagnostics().frozen_steps, 1);
    assert_eq!(frozen.get_total_play_time(), 0.0);
}

#[test]
fn zero_frozen_paused_and_budgeted_offers_preserve_their_timing() {
    let dt = 1.0 / 30.0;
    let mut zero = GameLogic::new();
    let mut callbacks = 0;
    let mut admitted = Vec::new();
    let snap = CnCGameEngine::host_update_logic_frame(
        &mut zero,
        false,
        dt * 0.5,
        None,
        Some(4),
        |frame| admitted.push(frame),
        |_| callbacks += 1,
    );
    assert_eq!(callbacks, 0);
    assert_eq!(snap.frame, 0);
    assert_eq!(snap.steps_run, 0);
    assert!(admitted.is_empty());
    assert_eq!(snap.accumulated_time_seconds, dt * 0.5);

    let mut frozen = GameLogic::new();
    frozen.set_script_time_frozen_for_test(true);
    let snap = CnCGameEngine::host_update_logic_frame(
        &mut frozen,
        false,
        4.0 * dt,
        None,
        Some(2),
        |frame| admitted.push(frame),
        |_| callbacks += 1,
    );
    assert_eq!(callbacks, 0);
    assert_eq!(snap.frame, 0);
    assert_eq!(snap.steps_run, 0);
    assert!(snap.budget_hit);
    assert_eq!(frozen.fixed_step_diagnostics().frozen_steps, 2);
    assert_eq!(
        admitted,
        vec![0, 0],
        "each frozen script attempt observes the unchanged Client frame"
    );
    admitted.clear();
    assert!(snap.accumulated_time_seconds >= dt);

    let mut paused = GameLogic::new();
    paused.set_paused(true);
    let snap = CnCGameEngine::host_update_logic_frame(
        &mut paused,
        true,
        dt,
        None,
        Some(1),
        |frame| admitted.push(frame),
        |_| callbacks += 1,
    );
    assert_eq!(snap, SimTimingSnapshot::default());
    assert!(paused.is_paused());
    assert!(admitted.is_empty());
    assert_eq!(callbacks, 0);
    let snap = CnCGameEngine::host_update_logic_frame(
        &mut paused,
        false,
        dt,
        None,
        Some(1),
        |frame| admitted.push(frame),
        |_| callbacks += 1,
    );
    assert_eq!(snap.steps_run, 1);
    assert!(!paused.is_paused());
    assert_eq!(callbacks, 1);
    assert_eq!(admitted, vec![0]);

    for (budget, expected, dropped) in [(Some(4), 4, false), (None, 1, true)] {
        admitted.clear();
        let mut logic = GameLogic::new();
        let mut frames = Vec::new();
        let snap = CnCGameEngine::host_update_logic_frame(
            &mut logic,
            false,
            20.0 * dt,
            None,
            budget,
            |frame| admitted.push(frame),
            |logic| frames.push(logic.get_frame()),
        );
        assert_eq!(frames, (1..=expected).collect::<Vec<_>>());
        assert_eq!(admitted, (0..expected).collect::<Vec<_>>());
        assert_eq!(snap.steps_run, expected as usize);
        assert!(snap.budget_hit);
        assert_eq!(logic.fixed_step_diagnostics().dropped_excess_time, dropped);
        if dropped {
            assert_eq!(snap.accumulated_time_seconds, 0.0);
        } else {
            assert!(snap.accumulated_time_seconds >= dt);
        }
    }
}

/// C++ RadarUpgrade grants its controlling Player, even when two slots use
/// the same PlayerTemplate/faction. The live post-logic boundary cannot turn
/// that owner-specific count into a faction-wide grant.
#[test]
fn native_frames_preserve_same_faction_player_radar_ownership() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "native_frames_preserve_same_faction_player_radar_ownership",
        native_frames_preserve_same_faction_player_radar_ownership_case,
    );
}

fn native_frames_preserve_same_faction_player_radar_ownership_case() {
    let make_world = || {
        let mut logic = GameLogic::new();
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        // The provider's radar is its authored RadarUpgrade (RadarUpgrade.cpp:72-96).
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("AmericaCommandCenter")
                    .kind_of("STRUCTURE COMMANDCENTER MP_COUNT_FOR_VICTORY")
                    .health(1000.0)
                    .radar_provider(),
                FixtureObject::new("AmericaBarracks")
                    .kind_of("STRUCTURE MP_COUNT_FOR_VICTORY")
                    .health(1000.0),
                FixtureObject::new("OwnedRadarPowerPlant")
                    .kind_of("STRUCTURE")
                    .energy(10)
                    .health(1000.0),
            ],
        );
        let mut config = crate::skirmish_config::golden_skirmish_config("RadarBoundary");
        config.slots[1].player_template = config.slots[0].player_template.clone();
        config.slots[1].faction = config.slots[0].faction.clone();
        config.slots[0].player_name = "USA provider owner".into();
        config.slots[1].player_name = "USA without radar".into();
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &config)
            .expect("admit both USA slots");
        for slot in [0, 1] {
            assert_eq!(logic.get_player(slot).expect("admitted slot").team, Team::USA);
        }
        let provider = logic
            .create_object_for_player("AmericaCommandCenter", 0, Vec3::new(60.0, 0.0, 60.0))
            .expect("completed radar provider belongs to slot 0");
        logic
            .host_object_mut(provider)
            .expect("provider")
            .extend_radar(1);
        logic
            .create_object_for_player("AmericaBarracks", 1, Vec3::new(160.0, 0.0, 160.0))
            .expect("slot 1 has a real victory-counting building, but no provider");
        // Real radar providers lose availability during a brownout. Keep this
        // owner-identity witness powered, using an actual authored plant per slot.
        for (player, position) in [
            (0, Vec3::new(80.0, 0.0, 60.0)),
            (1, Vec3::new(180.0, 0.0, 160.0)),
        ] {
            logic
                .create_object_for_player("OwnedRadarPowerPlant", player, position)
                .expect("real owned power source");
        }
        logic
    };
    let assert_radar = |logic: &GameLogic, expected_transitions: (u32, u32)| {
        let owner = logic.get_player(0).expect("provider owner");
        let other = logic
            .get_player(1)
            .expect("same-faction independent player");
        assert_eq!(owner.radar_count, 1, "only one owned radar provider");
        assert!(owner.has_radar());
        assert_eq!(
            other.radar_count, 0,
            "faction does not confer another player's radar"
        );
        assert!(!other.has_radar());
        assert_eq!(
            (
                logic.special_ops.recon.host_radar.online_transitions,
                logic.special_ops.recon.host_radar.offline_transitions
            ),
            expected_transitions,
            "restoring a provider must not invent another online edge"
        );
        let dish = logic
            .host_objects()
            .registered_values()
            .find(|obj| obj.identity.template_name == "AmericaCommandCenter")
            .expect("actual provider object");
        // The adapter reports the next frame, after completing the previous
        // frame's RadarUpdate phase. C++ compares that processed frame > 1.
        let completed = logic.get_frame().saturating_sub(1) > 1;
        assert_eq!(
            dish.sensors.vision.radar_extension.is_complete(), completed,
            "C++ strict frame > deadline"
        );
        assert_eq!(dish.sensors.vision.radar_extension.deadline(), if completed { 0 } else { 1 });
        use crate::game_logic::host_enum_table_residual::{
            host_model_condition_has, radar_extending_model_bit, radar_upgraded_model_bit,
        };
        assert_eq!(
            host_model_condition_has(dish.model_condition_bits, radar_extending_model_bit()),
            !completed
        );
        assert_eq!(
            host_model_condition_has(dish.model_condition_bits, radar_upgraded_model_bit()),
            completed
        );
    };

    let mut unpublished = make_world();
    // Three actual 30-FPS frame offers avoid rounding a single f32 3/30
    // interval below three stored fixed steps. Every deadline assertion still
    // observes each completed frame, including the strict frame > 1 crossing.
    let mut completed_steps = 0;
    for expected_frame in 1..=3 {
        let snap = CnCGameEngine::host_update_logic_frame(
            &mut unpublished,
            false,
            1.0 / 30.0,
            None,
            Some(1),
            |_| {},
            |logic| assert_radar(logic, (1, 0)),
        );
        assert_eq!(snap.steps_run, 1);
        assert_eq!(snap.frame, expected_frame);
        completed_steps += snap.steps_run;
    }
    assert_eq!(completed_steps, 3);
    assert_radar(&unpublished, (1, 0));

    let source = make_world();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("pending radar snapshot");
    // Recreate the map's prototype admission history on the receiving owner.
    let mut restored = make_world();
    // The outgoing map foundation really goes offline before replacement.
    // Snapshot admission must preserve that receiver history without inventing
    // another online edge while restoring the saved provider.
    restored
        .clear_all_objects_with_effects_checked(&mut Default::default())
        .unwrap();
    assert!(restored.objects.registered_is_empty());
    assert_eq!(
        (
            restored.special_ops.recon.host_radar.online_transitions,
            restored.special_ops.recon.host_radar.offline_transitions
        ),
        (1, 1)
    );
    let restored_transitions = (
        restored.special_ops.recon.host_radar.online_transitions,
        restored.special_ops.recon.host_radar.offline_transitions,
    );
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore pending radar timer");
    assert_eq!(
        (
            restored.special_ops.recon.host_radar.online_transitions,
            restored.special_ops.recon.host_radar.offline_transitions
        ),
        restored_transitions
    );
    for (mut logic, expected_transitions) in [(source, (1, 0)), (restored, restored_transitions)] {
        let mut completed_steps = 0;
        for expected_frame in 1..=3 {
            let snap = CnCGameEngine::host_update_logic_frame(
                &mut logic,
                false,
                1.0 / 30.0,
                None,
                Some(1),
                |_| {},
                |owner| {
                    assert_radar(owner, expected_transitions);
                    owner.complete_presentation_observations();
                    for (slot, radar_count) in [(0, 1), (1, 0)] {
                        let frame = PresentationFrame::try_build_from_logic(owner, slot).unwrap();
                        assert_eq!(frame.frame.0, expected_frame);
                        assert_eq!(frame.local.player_id, slot);
                        assert_eq!(frame.local.radar_count, radar_count);
                        assert_eq!(frame.local_radar_active(), radar_count > 0);
                    }
                    assert_radar(owner, expected_transitions);
                },
            );
            assert_eq!(snap.steps_run, 1);
            assert_eq!(snap.frame, expected_frame);
            completed_steps += snap.steps_run;
        }
        assert_eq!(completed_steps, 3);
        assert_eq!(logic.get_frame(), 3);
        assert_radar(&logic, expected_transitions);
    }
}

#[cfg(feature = "game_client")]
#[test]
fn client_frame_is_admitted_before_each_actual_catchup_step() {
    // GameLogic.cpp:3593-3596: setFrame precedes script/object callbacks.
    let (mut logic, _) = fixture("CreationFrameBoundary", 100.0);
    let mut client = game_client::core::game_client::GameClient::new().unwrap();
    let mut admitted = Vec::new();
    let mut completed = Vec::new();
    let snapshot = CnCGameEngine::host_update_logic_frame(
        &mut logic,
        false,
        // Leave a quarter-step margin so f32 subtraction admits all three
        // budgeted steps; the production kernel still owns exact admission.
        3.25 / 30.0,
        None,
        Some(3),
        |frame| {
            client.set_frame(frame);
            admitted.push(frame);
        },
        |owner| completed.push(owner.timing.frame),
    );
    assert_eq!(snapshot.steps_run, 3);
    assert_eq!(admitted, vec![0, 1, 2]);
    assert_eq!(completed, vec![1, 2, 3]);
    assert_eq!(
        client.get_frame(),
        2,
        "presentation retains last executed client frame"
    );
    assert_eq!(logic.timing.frame, 3, "logic has advanced to its next frame");
}
