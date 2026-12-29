//! ScriptActions.cpp1966 / AIUpdate.cpp3611: commands belong to the driving session.
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use gamelogic::scripting::engine::ScriptEngine;

use super::named_command_test_support::{NAMED_RIFLE, execute, world, world_with};

fn hunt(world: &mut GameLogic, name: &str) {
    assert_eq!(
        execute(world, &[(ScriptActionType::NamedHunt, name, "")]),
        1
    );
}

#[test]
fn hunt_action_walk_calibration() {
    let (mut world, _, _) = world();
    assert_eq!(execute(&mut world, &[]), 1);
}

#[test]
fn player_hunt_leaves_groups_and_stamps_script_source_on_its_own_roster() {
    let (mut receiving, unit, other) = world();
    let (peer, peer_unit, _) = world();
    assert_eq!(unit, peer_unit);
    let group = receiving.create_team_ai_group(&[unit.0]);
    assert_eq!(receiving.ai_group_id_of(unit), Some(group));

    assert_eq!(
        execute(&mut receiving, &[(ScriptActionType::PlayerHunt, "NamedOwner", "")]),
        1
    );
    assert!(receiving.get_player(1).unwrap().units_should_hunt);
    let object = receiving.host_object(unit).unwrap();
    assert!(object.is_hunting());
    assert_eq!(
        object.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT,
        "Player::setUnitsShouldHunt forwards CMD_FROM_SCRIPT"
    );
    assert_eq!(receiving.ai_group_id_of(unit), None);
    assert_eq!(object.motion.navigation.formation_id, 19);
    assert!(!receiving.host_object(other).unwrap().is_hunting());
    assert!(!peer.get_player(1).unwrap().units_should_hunt);
    assert!(!peer.host_object(peer_unit).unwrap().is_hunting());
}

#[test]
fn hunt_enters_driving_object_without_leaving_group() {
    let (mut first, id, _) = world();
    let (mut foreign, foreign_id, _) = world();
    assert_eq!(id, foreign_id);
    hunt(&mut first, "NamedUnit");
    let unit = first.host_object(id).unwrap();
    assert!(unit.is_hunting());
    assert_eq!(unit.ai_state(), AIState::Patrolling);
    assert_eq!(
        unit.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(unit.motion.navigation.formation_id, 19);
    assert_eq!(unit.motion.navigation.formation_offset, glam::Vec2::new(4.0, 6.0));
    assert!(!unit.orders.is_panicking, "NORMAL must precede Hunt");
    assert_eq!(
        unit.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("BasicHumanLocomotor")
    );
    assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
    assert!(!foreign.host_object(id).unwrap().is_hunting());
    foreign.reset();
    assert!(first.host_object(id).unwrap().is_hunting());
}

#[test]
fn hunt_reentry_clears_previous_route_target_and_scan() {
    let (mut world, id, target) = world();
    hunt(&mut world, "NamedUnit");
    world.timing.frame = 100;
    world
        .host_object_mut(id)
        .unwrap()
        .unit_ai_runtime
        .set_hunt_scan_deadline(Some(9000));
    let frame = world.timing.frame;
    {
        let (object, attack_events) = world.host_object_and_attack_events_mut(id).unwrap();
        object.set_target(
            Some(target),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    };
    world.host_object_mut(id).unwrap().motion.navigation.pending_move = Some(Vec3::splat(200.0));
    assert!(world.append_unit_waypoint(id, Vec3::new(200.0, 0.0, 200.0)));
    hunt(&mut world, "NamedUnit");
    let _ = world.reissue_pending_moves();
    let unit = world.host_object(id).unwrap();
    assert!(unit.is_hunting());
    assert_eq!(unit.targeting.target, None);
    assert_eq!(unit.motion.navigation.pending_move, None);
    assert!(unit.movement.path.is_empty());
    assert!(
        unit.unit_ai_runtime
            .hunt_scan_deadline()
            .is_some_and(|n| (100..=130).contains(&n))
    );
    assert_eq!(unit.motion.navigation.formation_id, 19);
}

/// C++ AIHuntState::update ends Hunt when its scan finds no enemy, so the
/// victim player must be an enemy (Player::setPlayerRelationship), as map
/// sides declare; the bare fixture players are neutral to each other.
fn make_enemies(world: &mut GameLogic) {
    for (a, b) in [(1, 2), (2, 1)] {
        world
            .get_player_mut(a)
            .unwrap()
            .set_map_relationship(b, game_engine::common::game_common::Relationship::Enemies);
    }
}

#[test]
fn hunt_snapshot_continues_on_restored_owner() {
    let (mut source, id, _) = world();
    make_enemies(&mut source);
    hunt(&mut source, "NamedUnit");
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let (mut restored, _, _) = world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    make_enemies(&mut restored);
    assert!(restored.host_object(id).unwrap().is_hunting());
    assert_eq!(
        restored.host_object(id).unwrap().orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        restored
            .host_object(id)
            .unwrap()
            .unit_ai_runtime
            .hunt_scan_deadline(),
        source
            .host_object(id)
            .unwrap()
            .unit_ai_runtime
            .hunt_scan_deadline()
    );
    // Both continue the saved Hunt parent, with no new command. Model the
    // nested attack finishing: the real AI phase must resume its Hunt scan.
    for world in [&mut source, &mut restored] {
        let unit = world.host_object_mut(id).unwrap();
        unit.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        // The nested attack's own Idle result goes through the owned AI
        // transition, which keeps the Hunt parent (raw set_ai_state is aiIdle).
        assert!(world
            .set_ai_state_decision_aware_with_effects(id, AIState::Idle, &mut Default::default())
            .unwrap());
        world.timing.frame = 1;
        world
            .update_ai(&[id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        assert!(world.host_object(id).unwrap().is_hunting());
        assert_ne!(world.host_object(id).unwrap().ai_state(), AIState::Idle);
    }
    assert_eq!(
        source.host_object(id).unwrap().ai_state(),
        restored.host_object(id).unwrap().ai_state()
    );
    source.reset();
    hunt(&mut restored, "NamedUnit");
    assert!(restored.host_object(id).unwrap().is_hunting());
    assert_eq!(restored.host_object(id).unwrap().motion.navigation.formation_id, 19);
}

#[test]
fn missing_hunt_is_an_authoritative_noop() {
    let (mut world, id, _) = world();
    hunt(&mut world, "Absent");
    assert!(!world.host_object(id).unwrap().is_hunting());
    assert!(world.host_object(id).unwrap().orders.is_panicking);
}

#[test]
fn existing_hunt_parent_survives_snapshot_without_reissuing_order() {
    let (mut source, id, _) = world();
    // Existing production admission calibrates this save regression independently
    // of the new script-driver route (also executable on the OLD source).
    assert!(source.unit_command_patrol(id));
    assert!(source.host_object(id).unwrap().is_hunting());
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let (mut restored, _, _) = world();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert!(restored.host_object(id).unwrap().is_hunting());
    assert_eq!(
        restored.host_object(id).unwrap().auto_acquire_when_idle(),
        source.host_object(id).unwrap().auto_acquire_when_idle()
    );
}

// Tests below additionally exercise command admission on the owned route.
#[test]
fn sleeping_computer_rejects_hunt_after_normal_selection() {
    let (mut world, id, _) = world();
    world.roster.players.get_mut(&1).unwrap().is_human = false;
    // Display locality is independent of the simulation controller.
    assert!(world.select_local_player(Some(1)));
    world
        .host_object_mut(id)
        .unwrap()
        .set_ai_attitude(crate::game_logic::host_strategy_center::HostAiAttitude::Sleep);
    hunt(&mut world, "NamedUnit");
    let unit = world.host_object(id).unwrap();
    assert!(!unit.orders.is_panicking);
    assert_eq!(
        unit.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("BasicHumanLocomotor")
    );
    assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
    assert!(!unit.is_hunting());
    assert_eq!(unit.motion.navigation.formation_id, 19);
}

#[test]
fn sleeping_human_accepts_script_hunt() {
    let (mut world, id, _) = world();
    assert!(world.select_local_player(None));
    world
        .host_object_mut(id)
        .unwrap()
        .set_ai_attitude(crate::game_logic::host_strategy_center::HostAiAttitude::Sleep);
    hunt(&mut world, "NamedUnit");
    assert!(world.host_object(id).unwrap().is_hunting());
}

#[test]
fn effectively_dead_unit_rejects_hunt_after_normal_selection() {
    let (mut world, id, _) = world();
    world.host_object_mut(id).unwrap().status.effectively_dead = true;
    hunt(&mut world, "NamedUnit");
    assert!(!world.host_object(id).unwrap().is_hunting());
    assert!(!world.host_object(id).unwrap().orders.is_panicking);
}

#[test]
fn nonmobile_and_projectile_units_reject_hunt() {
    for projectile in [false, true] {
        let kinds = if projectile {
            "INFANTRY PROJECTILE"
        } else {
            "STRUCTURE IMMOBILE"
        };
        let (mut world, _, _) = world_with(
            &[crate::fixture_content::FixtureObject::new("RejectedHunt")
                .kind_of(kinds)
                .health(100.0)
                .armed(NAMED_RIFLE)
                .module("Behavior = AIUpdateInterface ModuleTag_AI\nEnd")],
            &[],
            "",
        );
        let id = world
            .create_object_for_player("RejectedHunt", 1, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().identity.name = "Rejected".into();
        assert!(world.host_object(id).unwrap().has_ai_update_interface());
        assert_eq!(
            world.host_object(id).unwrap().is_mobile_for_ai_command(),
            projectile
        );
        hunt(&mut world, "Rejected");
        assert!(!world.host_object(id).unwrap().is_hunting());
    }
}

#[test]
fn hunt_exits_attack_submachine_before_reentering_parent() {
    let (mut world, id, target) = world();
    hunt(&mut world, "NamedUnit");
    let frame = world.timing.frame;
    let (unit, attack_events) = world.host_object_and_attack_events_mut(id).unwrap();
    unit.set_ai_state(
        AIState::Attacking,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_target(
        Some(target),
        frame,
        attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.status.weapon.firing = true;
    unit.status.weapon.aiming = true;
    unit.status.attacking = true;
    unit.status.weapon.ignoring_stealth = true;
    unit.model_condition_bits |=
        1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_ATTACKING;
    unit.armament.firing.leech_range_active_primary = true;
    unit.armament.firing.leech_range_active_secondary = true;
    unit.turrets.turret_ai.turret_enabled = true;
    unit.set_turret_target_object(Some(target), true);
    hunt(&mut world, "NamedUnit");
    let unit = world.host_object(id).unwrap();
    assert!(unit.is_hunting());
    assert!(!unit.status.weapon.firing);
    assert!(!unit.status.weapon.aiming);
    assert!(!unit.status.attacking);
    assert!(!unit.status.weapon.ignoring_stealth);
    assert_eq!(
        unit.model_condition_bits
            & (1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_ATTACKING),
        0
    );
    assert!(!unit.armament.firing.leech_range_active_primary);
    assert!(!unit.armament.firing.leech_range_active_secondary);
    assert_eq!(unit.turrets.turret_ai.turret_target_id, None);
}

#[test]
fn hunt_this_object_is_exclusively_the_supplied_owned_id() {
    use generals_sim::scripting::driver::ScriptExecutionDriver;
    use generals_sim::scripting::world::ScriptNamedCommand;
    let (mut world, id, other) = world();
    let (foreign, foreign_id, _) = self::world();
    assert_eq!(id, foreign_id);
    let token = generals_sim::scripting::program::THIS_OBJECT;
    for supplied in [Some(u32::MAX), None] {
        HostScriptExecutionDriver::new(&mut world)
            .named_command(ScriptNamedCommand::Hunt { unit: token }, supplied)
            .unwrap()
            .unwrap();
        assert!(!world.host_object(id).unwrap().is_hunting());
    }
    HostScriptExecutionDriver::new(&mut world)
        .named_command(ScriptNamedCommand::Hunt { unit: token }, Some(id.0))
        .unwrap()
        .unwrap();
    assert!(world.host_object(id).unwrap().is_hunting());
    assert!(!world.host_object(other).unwrap().is_hunting());
    assert!(!foreign.host_object(id).unwrap().is_hunting());
}

#[test]
fn admitted_no_ai_template_is_inert_despite_mobile_type() {
    let (mut world, id, _) = world();
    world
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(false));
    assert!(!world.host_object(id).unwrap().has_ai_update_interface());
    hunt(&mut world, "NamedUnit");
    assert!(!world.host_object(id).unwrap().is_hunting());
    assert_eq!(
        world.host_object(id).unwrap().motion.locomotor.cur_locomotor_name.as_deref(),
        Some("RedguardLocomotor")
    );
}

#[test]
fn immobile_infantry_rejects_hunt_even_with_owned_ai() {
    let (mut world, id, _) = world();
    world
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .add_kind_of(KindOf::Immobile);
    assert!(world.host_object(id).unwrap().has_ai_update_interface());
    assert!(!world.host_object(id).unwrap().is_mobile_for_ai_command());
    hunt(&mut world, "NamedUnit");
    let unit = world.host_object(id).unwrap();
    assert!(!unit.is_hunting());
    assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
    assert_eq!(unit.motion.navigation.formation_id, 19);
}

#[test]
fn every_disabled_mask_rejects_hunt_after_normal_selection() {
    let setters: [fn(&mut ObjectStatus); 11] = [
        |s| s.disabled.underpowered = true,
        |s| s.disabled.unmanned = true,
        |s| s.disabled.hacked = true,
        |s| s.disabled.emp = true,
        |s| s.disabled.paralyzed = true,
        |s| s.disabled.subdued = true,
        |s| s.disabled.freefall = true,
        |s| s.disabled.default = true,
        |s| s.disabled.script_disabled = true,
        |s| s.disabled.script_underpowered = true,
        |s| s.disabled.held = true,
    ];
    for (index, disable) in setters.into_iter().enumerate() {
        let (mut world, id, _) = world();
        disable(&mut world.host_object_mut(id).unwrap().status);
        hunt(&mut world, "NamedUnit");
        let unit = world.host_object(id).unwrap();
        assert!(!unit.is_hunting(), "disabled bit {index}");
        assert_eq!(
            unit.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
        );
        assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
        assert_eq!(unit.motion.navigation.formation_id, 19);
    }
}

#[test]
fn construction_and_weapon_jam_flags_do_not_replace_the_disabled_mask() {
    let (mut world, id, _) = world();
    let unit = world.host_object_mut(id).unwrap();
    unit.status.under_construction = true;
    unit.status.weapon.jammed = true;
    assert!(unit.is_mobile_for_ai_command());
    hunt(&mut world, "NamedUnit");
    assert!(world.host_object(id).unwrap().is_hunting());
}
