use super::*;

#[test]
fn attack_order_chases_target_when_out_of_range() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // A C++ attack approach needs both a bound current weapon and a
    // current ground locomotor. The shared bare tank fixture intentionally
    // supplies neither; author this combat case's own dependencies.
    let template = game_logic.definitions.templates.get_mut("TestTank").unwrap();
    template.set_primary_weapon(Weapon {
        range: 50.0,
        reload_time: 0.0,
        ..Weapon::default()
    });
    template.locomotion.locomotor_name =
        Some(crate::game_logic::locomotor_bootstrap::CRUSADER_LOCOMOTOR.to_string());
    game_logic.pathfinding_system = PathfindingSystem::new(400.0, 400.0);
    game_logic.force_map_loaded_for_path_test(true);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker should be created from template");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(300.0, 0.0, 0.0))
        .expect("target should be created from template");

    {
        let (attacker, attack_events) = game_logic
            .host_object_and_attack_events_mut(attacker_id)
            .expect("attacker should exist");
        attacker.attack_target(
            target_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let weapon = attacker.armament.weapon.as_mut().expect("authored current weapon");
        weapon.range = 50.0;
        weapon.reload_time = 0.0;
        weapon.last_fire_time = 0.0;
        assert!(
            attacker
                .motion.locomotor.cur_locomotor_name
                .as_ref()
                .is_some_and(|name| !name.is_empty()),
            "authored current locomotor"
        );
    }

    game_logic.timing.frame = 60;
    let _ = game_logic.update_combat(&[attacker_id, target_id], 1.0 / 60.0);

    let attacker = game_logic
        .host_object(attacker_id)
        .expect("attacker should exist");
    assert!(attacker.motion.navigation.waiting_for_path || !attacker.movement.path.is_empty(), "it asks for a route into range");
    // C++ AIAttackState chases via findAttackPath to an in-range cell of the
    // current target; the chase destination is the pathfinder's cell, not the
    // target pose. The chase is observable through the attack state machine.
    assert_eq!(
        attacker.ai_state(),
        AIState::Attacking,
        "attacker must enter the attack chase state machine"
    );
    assert!(attacker.status.moving);
}

#[test]
fn attack_order_clears_dead_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker should be created from template");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target should be created from template");

    {
        let (attacker, attack_events) = game_logic
            .host_object_and_attack_events_mut(attacker_id)
            .expect("attacker should exist");
        attacker.attack_target(
            target_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let target = game_logic
            .host_object_mut(target_id)
            .expect("target should exist");
        target.status.destroyed = true;
    }

    game_logic.timing.frame = 60;
    let _ = game_logic.update_combat(&[attacker_id, target_id], 1.0 / 60.0);

    let attacker = game_logic
        .host_object(attacker_id)
        .expect("attacker should exist");
    assert!(attacker.targeting.target.is_none(), "dead targets should be cleared");
    assert_eq!(attacker.ai_state(), AIState::Idle);
    assert!(!attacker.status.attacking);
}

#[test]
fn attack_move_to_command_sets_moving() {
    use crate::command_system::{CommandType, GameCommand, ModifierKeys};
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    logic.queue_command(GameCommand {
        command_type: CommandType::AttackMoveTo {
            destination: glam::Vec3::new(50.0, 0.0, 50.0),
            max_shots: -1,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![id],
        modifier_keys: ModifierKeys::default(),
    });
    logic.process_commands();
    let o = logic.host_object(id).expect("alive");
    assert!(
        matches!(
            o.ai_state(),
            AIState::Moving | AIState::AttackMoving | AIState::Attacking
        ) || o.movement.target_position.is_some()
            || !o.movement.path.is_empty(),
        "attack-move should order unit motion residual: state={:?}",
        o.ai_state()
    );
}
