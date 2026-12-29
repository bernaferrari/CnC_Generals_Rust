//! Actual receiving victory evaluation, script consumers, and frozen defeat events.
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use game_engine::common::game_common::Relationship;
use generals_sim::scripting::program::{Condition, ConditionType, OrCondition, Script};

fn fixture(allied: bool) -> (GameLogic, ObjectId, ObjectId) {
    let (mut world, unit, target) = super::named_command_test_support::world();
    world.rules.match_rules.game_mode = GameMode::Skirmish;
    // Restore validation requires the saved initial SkirmishGameInfo admission
    // in skirmish mode; a real skirmish session establishes it at setup.
    world.definitions.player_setup.initial_skirmish_admission = Some(Box::new(
        crate::skirmish_config::saved_admission::SavedSkirmishAdmission {
            config: crate::skirmish_config::golden_skirmish_config("VictoryFixture"),
            source: None,
            local_slot: Some(0),
            local_slot_from_client: false,
        },
    ));
    world.timing.frame = 8;
    world.get_player_mut(1).unwrap().alliance_team = 1;
    world.get_player_mut(2).unwrap().alliance_team = 2;
    let owner_team = world.host_default_team_id(1).expect("owner Team");
    let victim_team = world.host_default_team_id(2).expect("victim Team");
    for (source, dest, team_id) in [(1, 2, victim_team), (2, 1, owner_team)] {
        let player = world.get_player_mut(source).unwrap();
        player
            .map_side
            .relations
            .insert(dest, Relationship::Enemies);
        if allied {
            player.set_team_relationship_override(team_id, Relationship::Allies);
        }
    }
    (world, unit, target)
}
fn query(world: &mut GameLogic, kind: ConditionType) -> bool {
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(kind))));
    let mut script = Script::new();
    script.condition = Some(Box::new(branch));
    world
        .with_owned_script_engine(|engine, receiving| {
            let frame = receiving.timing.frame;
            let mut driver = HostScriptExecutionDriver::with_interpreter(receiving, engine);
            engine.evaluate_conditions_with_driver(
                &mut script,
                None,
                None,
                generals_sim::scripting::context::ScriptContext::at_frame(frame),
                &mut driver,
            )
        })
        .unwrap()
}

#[test]
fn same_id_victory_conditions_survive_peer_reset_and_encoded_restore() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, unit, target) = fixture(true);
    let (mut peer, peer_unit, peer_target) = fixture(false);
    assert_eq!((unit, target), (peer_unit, peer_target));
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    assert!(owner.evaluate_victory_condition().unwrap().is_some());
    assert!(peer.evaluate_victory_condition().unwrap().is_none());
    assert!(query(&mut owner, ConditionType::MultiplayerAlliedVictory));
    assert!(!query(&mut peer, ConditionType::MultiplayerAlliedVictory));
    assert!(!query(&mut peer, ConditionType::MultiplayerAlliedDefeat));
    peer.reset();
    assert!(query(&mut owner, ConditionType::MultiplayerAlliedVictory));
    let (mut restored, _, _) = fixture(false);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert!(restored.evaluate_victory_condition().unwrap().is_some());
    assert!(query(
        &mut restored,
        ConditionType::MultiplayerAlliedVictory
    ));
    assert!(!query(
        &mut restored,
        ConditionType::MultiplayerAlliedDefeat
    ));
}

#[test]
fn receiving_defeat_keeps_script_and_native_presentation_events() {
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    let (mut owner, unit, _) = fixture(false);
    let (mut peer, _, _) = fixture(false);
    // Remove only the local army. The enemy remains alive: local allied
    // defeat wins over the separate pre-final-alliance player-defeat condition.
    let (object, health_events) = owner.host_object_and_health_events_mut(unit).unwrap();
    object.take_damage_from_immediate(1_000_000.0, None, 0, health_events);
    assert!(owner.evaluate_victory_condition().unwrap().is_some());
    assert!(query(&mut owner, ConditionType::MultiplayerAlliedDefeat));
    assert!(!query(&mut owner, ConditionType::MultiplayerPlayerDefeat));
    assert!(!query(&mut peer, ConditionType::MultiplayerAlliedDefeat));
    let frame = crate::presentation_frame::PresentationFrame::try_publish(&mut owner, 1, None, true).unwrap();
    assert!(frame.match_info.defeated_player_ids.contains(&1));
    assert!(peer.host_object(unit).unwrap().is_alive());
}
