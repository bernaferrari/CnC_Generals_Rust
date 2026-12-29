//! CPP ScriptActions1336–1359 validates the polygon before leave/Normal/AttackArea.
use super::named_command_test_support::{execute, world};
use super::*;
use game_engine::common::game_common::Relationship;
use generals_sim::scripting::program::ScriptActionType;

fn polygon(owner: &GameLogic, min: i32, max: i32) {
    owner
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[game_engine::polygon_trigger::PolygonTrigger::new(
            8470,
            "OwnedAttackArea".into(),
            vec![
                glam::IVec3::new(min, min, 0),
                glam::IVec3::new(max, min, 0),
                glam::IVec3::new(max, max, 0),
                glam::IVec3::new(min, max, 0),
            ],
        )]);
}

#[test]
fn named_attack_area_uses_the_driving_polygon_and_persistent_target_selection() {
    let (mut owner, unit, target) = world();
    let (foreign, peer, _) = world();
    assert_eq!(unit, peer);
    polygon(&owner, 60, 90);
    polygon(&foreign, 500, 600);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::NamedAttackArea,
                "NamedUnit",
                "MissingArea"
            )]
        ),
        1
    );
    assert_eq!(owner.host_object(unit).unwrap().motion.navigation.formation_id, 19);
    assert_eq!(
        owner
            .host_object(unit)
            .unwrap()
            .motion.locomotor.cur_locomotor_set
            .as_deref(),
        Some("SET_PANIC")
    );
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::NamedAttackArea,
                "NamedUnit",
                "OwnedAttackArea"
            )]
        ),
        1
    );
    assert_eq!(owner.host_object(unit).unwrap().motion.navigation.formation_id, 19);
    assert_eq!(
        owner
            .host_object(unit)
            .unwrap()
            .motion.locomotor.cur_locomotor_set
            .as_deref(),
        Some("SET_NORMAL")
    );
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(target));
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    let next = owner
        .create_object_for_player("OwnedNamedInfantry", 2, Vec3::new(85.0, 0.0, 85.0))
        .unwrap();
    owner.host_object_mut(target).unwrap().active_body_ledger.health.current = 0.0;
    owner.tick_attack_area_persist(&[unit]);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(next));
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(foreign.host_object(peer).unwrap().motion.navigation.formation_id, 19);
    assert_eq!(foreign.host_object(peer).unwrap().targeting.target, None);
    assert_eq!(
        foreign
            .host_object(peer)
            .unwrap()
            .motion.locomotor.cur_locomotor_set
            .as_deref(),
        Some("SET_PANIC")
    );
}

#[test]
fn named_attack_area_move_without_a_victim_retains_script_source() {
    let (mut owner, unit, _) = world();
    polygon(&owner, 200, 300);
    assert_eq!(
        execute(
            &mut owner,
            &[(
                ScriptActionType::NamedAttackArea,
                "NamedUnit",
                "OwnedAttackArea"
            )]
        ),
        1
    );
    let object = owner.host_object(unit).unwrap();
    assert_eq!(object.targeting.target, None);
    assert_eq!(
        object.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(object.motion.navigation.formation_id, 19);
    assert_eq!(
        object.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_NORMAL")
    );
}

#[test]
fn player_attack_area_resolves_owned_polygon_and_retains_player_source_on_rescan() {
    let (mut owner, unit, target) = world();
    owner.get_player_mut(1).unwrap().set_map_relationship(2, Relationship::Enemies);
    let (foreign, peer, _) = world();
    polygon(&owner, 60, 90);
    polygon(&foreign, 500, 600);
    {
        let mut executor = crate::command_executor::CommandExecutor::new(&mut owner, 1);
        assert!(
            executor
                .execute_attack_area(&[unit], Vec3::ZERO, 1.0, Some("OwnedAttackArea"))
                .expect("valid owned attack-area fixture") == crate::command_system::CommandResult::Success);
    }
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(target));
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
    );
    let next = owner
        .create_object_for_player("OwnedNamedInfantry", 2, Vec3::new(85.0, 0.0, 85.0))
        .unwrap();
    owner.host_object_mut(target).unwrap().active_body_ledger.health.current = 0.0;
    owner.tick_attack_area_persist(&[unit]);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(next));
    assert_eq!(
        owner.host_object(unit).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
    );
    assert_eq!(foreign.host_object(peer).unwrap().targeting.target, None);
}

#[test]
fn player_attack_area_skips_allies_and_rechecks_live_targets_from_polygon_center() {
    let (mut owner, unit, initial) = world();
    polygon(&owner, 60, 90);
    owner.add_player(Player::new(3, Team::GLA, "Ally", false).with_script_identity("Ally"));
    owner.add_player(Player::new(4, Team::USA, "Rival", false).with_script_identity("Rival"));
    let player = owner.get_player_mut(1).unwrap();
    player.set_map_relationship(2, Relationship::Enemies);
    player.set_map_relationship(3, Relationship::Allies);
    player.set_map_relationship(4, Relationship::Enemies);
    let mut spawn = |player, p| {
        owner.create_object_for_player("OwnedNamedInfantry", player, Vec3::new(p, 0., p)).unwrap()
    };
    // The closest infantry belong to an ally and an undetected enemy.
    let _ally = spawn(3, 75.);
    let hidden = spawn(4, 74.);
    let edge = spawn(4, 61.);
    let middle = spawn(4, 82.);
    owner.host_object_mut(hidden).unwrap().set_status_stealthed(true);
    let result = crate::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_attack_area(&[unit], Vec3::ZERO, 1., Some("OwnedAttackArea"))
        .unwrap();
    assert_eq!(result, crate::command_system::CommandResult::Success);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(initial));

    // The first victim is still alive but has joined our alliance. Choose
    // the same-faction enemy nearest the polygon center, not the map origin.
    owner.get_player_mut(1).unwrap().set_map_relationship(2, Relationship::Allies);
    owner.tick_attack_area_persist(&[unit]);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(middle));
    owner.host_object_mut(middle).unwrap().set_status_masked(true);
    owner.tick_attack_area_persist(&[unit]);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(edge));
    owner.get_player_mut(1).unwrap().set_map_relationship(4, Relationship::Neutral);
    owner.tick_attack_area_persist(&[unit]);
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.targeting.target, None);
    assert_eq!(actor.orders.last_command_source, crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER);
}

fn active_area_order() -> (GameLogic, ObjectId, ObjectId) {
    let (mut owner, unit, target) = world();
    polygon(&owner, 60, 90);
    owner.get_player_mut(1).unwrap().set_map_relationship(2, Relationship::Enemies);
    let result = crate::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_attack_area(&[unit], Vec3::ZERO, 1., Some("OwnedAttackArea"))
        .unwrap();
    assert_eq!(result, crate::command_system::CommandResult::Success);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(target));
    (owner, unit, target)
}

#[test]
fn attack_area_rescan_survives_rejection_but_not_a_direct_attack() {
    let (mut owner, unit, initial) = active_area_order();
    let outside = owner.create_object_for_player(
        "OwnedNamedInfantry", 2, Vec3::new(42., 0., 42.),
    ).unwrap();
    owner.host_object_mut(outside).unwrap().set_status_masked(true);
    assert!(!owner.unit_command_attack(unit, outside).unwrap());
    let next = owner.create_object_for_player(
        "OwnedNamedInfantry", 2, Vec3::new(85., 0., 85.),
    ).unwrap();
    owner.host_object_mut(initial).unwrap().active_body_ledger.health.current = 0.;
    owner.tick_attack_area_persist(&[unit]);
    assert_eq!(owner.host_object(unit).unwrap().targeting.target, Some(next));

    owner.host_object_mut(outside).unwrap().set_status_masked(false);
    assert!(owner.unit_command_attack(unit, outside).unwrap());
    owner.tick_attack_area_persist(&[unit]);
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.targeting.target, Some(outside));
    assert_eq!(actor.orders.attack_priority_set, None);
}

#[test]
fn stopping_an_area_attack_prevents_reacquisition_on_the_next_scan() {
    let (mut owner, unit, _) = active_area_order();
    let result = crate::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_stop(&[unit]).unwrap();
    assert_eq!(result, crate::command_system::CommandResult::Success);
    owner.tick_attack_area_persist(&[unit]);
    let actor = owner.host_object(unit).unwrap();
    assert_eq!(actor.targeting.target, None);
    assert_eq!(actor.orders.attack_priority_set, None);
}

#[test]
fn player_move_replaces_attack_team_but_leaves_authored_priorities_alone() {
    let (mut owner, unit, target) = world();
    owner.get_player_mut(1).unwrap().set_map_relationship(2, Relationship::Enemies);
    let result = crate::command_executor::CommandExecutor::new(&mut owner, 1)
        .execute_attack_team(&[unit], 2, -1);
    assert_eq!(result, crate::command_system::CommandResult::Success);
    assert!(owner.host_object(unit).unwrap().orders.attack_priority_set.is_some());
    assert!(owner.unit_command_move_to_waypoints(unit, Vec3::new(100., 0., 100.), &[]));
    assert_eq!(owner.host_object(unit).unwrap().orders.attack_priority_set, None);

    owner.set_unit_attack_priority_set(unit, Some("PrioritizeArtillery"));
    assert!(owner.unit_command_attack(unit, target).unwrap());
    assert!(owner.unit_command_stop(unit).unwrap());
    assert!(owner.unit_command_move_to(unit, Vec3::new(150., 0., 150.)));
    assert_eq!(
        owner.host_object(unit).unwrap().orders.attack_priority_set.as_deref(),
        Some("PrioritizeArtillery")
    );
}
