use super::*;

/// C++ `AIIdleState::update` (AIStates.cpp) never transitions to `AI_HUNT`.
/// Pre-fix: `frame % 300 == object_id % 300` flipped Idle → Patrolling.
#[test]
fn idle_units_hold_position_without_hunt_flip() {
    let mut logic = GameLogic::new();
    let object_id = ObjectId(300);
    let command = logic.process_ai_behavior(
        object_id,
        AIState::Idle,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        300,
        1.0 / 30.0,
    );
    assert!(
        !matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Patrolling,
                ..
            })
        ),
        "AIIdleState must not flip Idle to Patrolling/hunt; got {command:?}"
    );
    assert!(
        command.is_none(),
        "idle with no mood target holds position; got {command:?}"
    );
}

/// C++ `AIAttackState` never auto-retreats at 30% HP.
#[test]
fn attacking_does_not_auto_retreat_without_target_change() {
    let mut logic = GameLogic::new();
    let object_id = ObjectId(1);
    let target_id = ObjectId(2);
    let command = logic.process_ai_behavior(
        object_id,
        AIState::Attacking,
        Some(target_id),
        Vec3::ZERO,
        Team::USA,
        true,
        0,
        1.0 / 30.0,
    );
    assert!(
        !matches!(command, Some(AICommand::MoveTo { .. })),
        "AIAttackState must not emit retreat MoveTo; got {command:?}"
    );
}

#[test]
fn hunt_without_victim_exits_when_units_should_hunt_false() {
    let mut logic = GameLogic::new();
    let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
    hunter.set_hunting(true);
    hunter.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.add_object(hunter);
    logic
        .unit_ai_runtime_mut(ObjectId(1))
        .expect("unit")
        .set_hunt_scan_deadline(Some(30));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::Patrolling,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        30,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Idle,
                ..
            })
        ),
        "regular Hunt exits to Idle after map-clear; got {command:?}"
    );
}

#[test]
fn hunt_initial_scan_jitter_uses_the_receiving_world_rng() {
    let id = ObjectId(77);
    let seed = 0xA1_5CA7;
    let mut owner = GameLogic::new();
    let mut peer = GameLogic::new();
    for world in [&mut owner, &mut peer] {
        let mut hunter = Object::new(ThingTemplate::new("Hunter"), id, Team::USA);
        hunter.set_hunting(true);
        world.add_object(hunter);
        world.set_logic_random_seed(seed);
    }

    let peer_before = peer.timing.logic_random.seed_words();
    let owner_due = owner.hunt_acquire_scan_due(id, 0);
    assert_eq!(peer.timing.logic_random.seed_words(), peer_before);
    let peer_due = peer.hunt_acquire_scan_due(id, 0);
    assert_eq!(owner_due, peer_due);

    let expected = game_engine::common::random_value::SessionRandom::default();
    expected.seed_random(seed);
    let first_jitter = expected.next_int(0, 30).max(0) as u32;
    assert_eq!(owner_due, first_jitter == 0);
    assert_eq!(owner.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn weaponless_hunt_still_scans_and_exits() {
    // C++ AIHuntState::update has no isAbleToAttack gate.
    let mut logic = GameLogic::new();
    let mut worker = Object::new(ThingTemplate::new("Worker"), ObjectId(1), Team::USA);
    worker.set_hunting(true);
    worker.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(worker.id, worker);
    logic
        .unit_ai_runtime_mut(ObjectId(1))
        .expect("unit")
        .set_hunt_scan_deadline(Some(30));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::Patrolling,
        None,
        Vec3::ZERO,
        Team::USA,
        false,
        30,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Idle,
                ..
            })
        ),
        "weaponless Hunt must still scan and exit to Idle; got {command:?}"
    );
}

#[test]
fn hunt_without_victim_stays_when_units_should_hunt() {
    let mut logic = GameLogic::new();
    let mut player = Player::new(1, Team::USA, "USA AI", false);
    player.units_should_hunt = true;
    logic.roster.players.insert(1, player);
    let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
    hunter.owner_player_id = Some(1);
    hunter.set_hunting(true);
    hunter.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(hunter.id, hunter);
    logic
        .unit_ai_runtime_mut(ObjectId(1))
        .expect("unit")
        .set_hunt_scan_deadline(Some(30));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::Patrolling,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        30,
        1.0 / 30.0,
    );
    assert!(
        !matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Idle,
                ..
            })
        ),
        "PLAYER_HUNT stays in hunt with no victims; got {command:?}"
    );
}

#[test]
fn attack_moving_jet_out_of_special_reload_ammo_returns_to_base() {
    let mut logic = GameLogic::new();
    let mut jet = Object::new(
        ThingTemplate::new("AmericaJetRaptor"),
        ObjectId(7),
        Team::USA,
    );
    crate::fixture_content::arm_with_stats_and_fields(
        &mut jet,
        Weapon {
            ammo: Some(0),
            clip_size: 4,
            ..Weapon::default()
        },
        &["AutoReloadsClip = RETURN_TO_BASE"],
    );
    jet.set_ai_state(
        AIState::AttackMoving,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    jet.motion.navigation.is_attack_path = true;
    logic.objects.insert(jet.id, jet);
    let command = logic.process_ai_behavior(
        ObjectId(7),
        AIState::AttackMoving,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        0,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Idle,
                ..
            })
        ),
        "empty-clip jet must leave attack-move; got {command:?}"
    );
    let jet = logic.objects.get(&ObjectId(7)).expect("jet");
    assert!(jet.aircraft.flights.return_to_base_requested);
    assert!(!jet.motion.navigation.is_attack_path);
}

#[test]
fn idle_auto_acquire_requires_yes_bit() {
    use crate::game_logic::AbleToAttackType;
    let mut logic = GameLogic::new();
    let mut idle = Object::new(ThingTemplate::new("IdleScout"), ObjectId(1), Team::USA);
    idle.orders.auto_acquire_idle_bits = 0;
    idle.set_auto_acquire_when_idle(false);
    idle.set_ai_state(
        AIState::Idle,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    crate::fixture_content::arm_with_stats(&mut idle, Weapon {
        range: 200.0,
        damage: 10.0,
        ..Weapon::default()
    });
    let mut enemy = Object::new(ThingTemplate::new("Enemy"), ObjectId(2), Team::GLA);
    enemy.set_position(Vec3::new(50.0, 0.0, 0.0));
    logic.objects.insert(idle.id, idle);
    logic.objects.insert(enemy.id, enemy);
    assert!(
        logic
            .get_next_mood_target(ObjectId(1), true, true)
            .is_none()
    );
    if let Some(o) = logic.objects.get_mut(&ObjectId(1)) {
        o.orders.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        o.set_auto_acquire_when_idle(true);
    }
    let _ = AbleToAttackType::NewTarget;
    let _ = logic.get_next_mood_target(ObjectId(1), true, true);
}

#[test]
fn attack_move_with_victim_does_not_rescan() {
    let mut logic = GameLogic::new();
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::AttackMoving,
        Some(ObjectId(2)),
        Vec3::ZERO,
        Team::USA,
        true,
        20,
        1.0 / 30.0,
    );
    assert!(
        command.is_none(),
        "nested attack-move must not re-issue AttackTarget; got {command:?}"
    );
}

#[test]
fn attack_move_stop_attack_keeps_parent_and_dest() {
    let dest = Vec3::new(120.0, 0.0, 80.0);
    let mut unit = Object::new(ThingTemplate::new("Crusader"), ObjectId(1), Team::USA);
    unit.set_ai_state(
        AIState::AttackMoving,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.motion.navigation.is_attack_path = true;
    unit.motion.navigation.requested_destination = Some(dest);
    unit.movement.target_position = Some(dest);
    unit.targeting.target = Some(ObjectId(2));
    unit.status.attacking = true;
    unit.stop_attack(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    assert_eq!(unit.ai_state(), AIState::AttackMoving);
    assert!(unit.targeting.target.is_none());
    assert_eq!(unit.motion.navigation.requested_destination, Some(dest));
    assert_eq!(unit.movement.target_position, Some(dest));
    assert!(unit.motion.navigation.is_attack_path);
}

#[test]
fn attack_move_engagement_does_not_peel_parent() {
    let dest = Vec3::new(200.0, 0.0, 0.0);
    let mut logic = GameLogic::new();
    let mut tank = Object::new(ThingTemplate::new("Crusader"), ObjectId(1), Team::USA);
    crate::fixture_content::arm_with_stats(&mut tank, Weapon {
        range: 150.0,
        damage: 10.0,
        ..Weapon::default()
    });
    tank.set_ai_state(
        AIState::AttackMoving,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    tank.motion.navigation.is_attack_path = true;
    tank.motion.navigation.requested_destination = Some(dest);
    tank.movement.target_position = Some(dest);
    tank.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
    let mut enemy = Object::new(ThingTemplate::new("Enemy"), ObjectId(2), Team::GLA);
    enemy.set_position(Vec3::new(20.0, 0.0, 0.0));
    logic.objects.insert(tank.id, tank);
    logic.objects.insert(enemy.id, enemy);
    let engaged = logic.apply_engagement_decision_aware(ObjectId(1), ObjectId(2));
    let tank = logic.objects.get(&ObjectId(1)).expect("tank");
    if engaged {
        assert_eq!(tank.ai_state(), AIState::AttackMoving);
        assert_eq!(tank.targeting.target, Some(ObjectId(2)));
        assert_eq!(tank.movement.target_position, Some(dest));
        assert_eq!(tank.motion.navigation.requested_destination, Some(dest));
        assert_eq!(tank.movement.velocity, Vec3::ZERO);
        assert!(!tank.status.moving);
    } else {
        assert_eq!(tank.ai_state(), AIState::AttackMoving);
        assert_eq!(tank.movement.target_position, Some(dest));
    }
}

// C++ AI.cpp:783–810 requires an AIUpdate interface and authored AIData;
// its constructor leaves guard factors at zero. These scenarios exercise
// an active computer controller's attack-move, not an unadmitted template.
fn attack_move_world() -> GameLogic {
    let mut logic = GameLogic::new();
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_outer_modifier_ai: 2.2,
        ..Default::default()
    });
    let mut attacker = Player::new(1, Team::USA, "AttackMoveAI", false);
    attacker.set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    let mut enemy = Player::new(2, Team::GLA, "AttackMoveEnemy", false);
    enemy.set_map_relationship(1, game_engine::common::game_common::Relationship::Enemies);
    logic.add_player(attacker);
    logic.add_player(enemy);
    logic
        .behavior.ai_manager
        .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
    logic.set_ai_active(1, true);
    logic
}

fn attack_move_unit(id: u32, dest: Vec3) -> Object {
    let mut tmpl = ThingTemplate::new("AtkMv");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.add_kind_of(KindOf::Attackable);
    tmpl.set_authored_ai_update_interface(Some(true));
    let mut unit = Object::new(tmpl, ObjectId(id), Team::USA);
    unit.owner_player_id = Some(1);
    unit.set_position(Vec3::ZERO);
    unit.set_ai_state(
        AIState::AttackMoving,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.motion.navigation.is_attack_path = true;
    unit.motion.navigation.requested_destination = Some(dest);
    unit.motion.navigation.attack_move_retry_count = 5;
    unit.motion.navigation.attack_move_sleep_until = 0;
    unit.orders.ai_attitude = 0;
    unit.sensors.vision.vision_range = 200.0;
    unit.orders.next_mood_check_time = 0;
    crate::fixture_content::arm_with_stats(&mut unit, Weapon {
        range: 50.0,
        damage: 10.0,
        can_target_ground: true,
        ..Weapon::default()
    });
    unit
}

fn attack_move_enemy(id: u32, pos: Vec3) -> Object {
    let mut tmpl = ThingTemplate::new("AtkMvEnemy");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut enemy = Object::new(tmpl, ObjectId(id), Team::GLA);
    enemy.owner_player_id = Some(2);
    enemy.set_position(pos);
    enemy
}

/// Mood victim is engaged even when should_attack would Hold
/// (distance > weapon.range * 1.5).
#[test]
fn attack_move_mood_target_skips_should_attack_hold() {
    let mut logic = attack_move_world();
    logic
        .objects
        .insert(ObjectId(1), attack_move_unit(1, Vec3::new(400.0, 0.0, 0.0)));
    logic
        .objects
        .insert(ObjectId(2), attack_move_enemy(2, Vec3::new(90.0, 0.0, 0.0)));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::AttackMoving,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        20,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::AttackTarget {
                object_id: ObjectId(1),
                target_id: ObjectId(2),
            })
        ),
        "attack-move must engage the mood victim without Hold wrap; got {command:?}"
    );
}

/// Blocked / unfinished dest sleeps 3s and decrements retry.
#[test]
fn attack_move_blocked_path_sleeps_three_seconds() {
    let dest = Vec3::new(200.0, 0.0, 0.0);
    let mut logic = attack_move_world();
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    logic.objects.insert(ObjectId(1), attack_move_unit(1, dest));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::AttackMoving,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        21,
        1.0 / 30.0,
    );
    assert!(
        command.is_none(),
        "sleep start is CONTINUE; got {command:?}"
    );
    let unit = logic.objects.get(&ObjectId(1)).expect("unit");
    assert_eq!(unit.motion.navigation.attack_move_retry_count, 4);
    assert_eq!(unit.motion.navigation.attack_move_sleep_until, 111);
    assert_eq!(unit.ai_state(), AIState::AttackMoving);
    assert!(unit.movement.target_position.is_none());
    assert_eq!(unit.motion.navigation.requested_destination, Some(dest));
}

/// After ATTACK_RETRY_COUNT sleeps, still-far dest gives up.
#[test]
fn attack_move_blocked_path_gives_up_after_five_retries() {
    let mut logic = attack_move_world();
    let mut unit = attack_move_unit(1, Vec3::new(200.0, 0.0, 0.0));
    unit.motion.navigation.attack_move_retry_count = 0;
    logic.objects.insert(ObjectId(1), unit);
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::AttackMoving,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        21,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Idle,
                ..
            })
        ),
        "exhausted retries must leave attack-move; got {command:?}"
    );
}

#[test]
fn attack_move_infantry_retries_short_leg_and_accepts_early_path() {
    let mut logic = attack_move_world();
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let id = ObjectId(1);
    let goal = Vec3::X * 50.;
    let mut unit = attack_move_unit(id.0, goal);
    unit.motion.navigation.path_goal_position = Some(Vec3::ZERO);
    logic.objects.insert(id, unit);
    assert!(logic.tick_attack_move_blocked_progress(id, 21).is_none());
    assert_eq!(logic.objects[&id].motion.navigation.attack_move_sleep_until, 28);
    let unit = logic.objects.get_mut(&id).unwrap();
    unit.movement.target_position = Some(goal);
    unit.movement.velocity = Vec3::X * 12.;
    assert!(logic.tick_attack_move_blocked_progress(id, 22).is_none());
    assert_eq!(logic.objects[&id].motion.navigation.attack_move_sleep_until, 0);
    assert_eq!(logic.objects[&id].movement.velocity.x, 12.);
    assert_eq!(logic.objects[&id].motion.navigation.attack_move_retry_count, 4);
}

/// Within 8 pathfind cells, accept the move result.
#[test]
fn attack_move_close_enough_does_not_retry() {
    let mut logic = attack_move_world();
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    logic
        .objects
        .insert(ObjectId(1), attack_move_unit(1, Vec3::new(50.0, 0.0, 0.0)));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::AttackMoving,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        21,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::SetAIState {
                state: AIState::Idle,
                ..
            })
        ),
        "close-enough dest must not sleep/retry; got {command:?}"
    );
}

/// During the 3s sleep the unit can still mood-attack.
#[test]
fn attack_move_sleep_still_mood_attacks() {
    let mut logic = attack_move_world();
    let mut unit = attack_move_unit(1, Vec3::new(400.0, 0.0, 0.0));
    unit.motion.navigation.attack_move_sleep_until = 200;
    unit.motion.navigation.attack_move_retry_count = 3;
    logic.objects.insert(ObjectId(1), unit);
    logic
        .objects
        .insert(ObjectId(2), attack_move_enemy(2, Vec3::new(40.0, 0.0, 0.0)));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::AttackMoving,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        20,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::AttackTarget {
                object_id: ObjectId(1),
                target_id: ObjectId(2),
            })
        ),
        "sleep must not block mood engage; got {command:?}"
    );
    let unit = logic.objects.get(&ObjectId(1)).expect("unit");
    assert_eq!(unit.motion.navigation.attack_move_retry_count, 3);
    assert_eq!(unit.motion.navigation.attack_move_sleep_until, 200);
}

#[test]
fn hunt_scan_prefers_higher_priority_over_team_victim() {
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("HuntPrio");
    info.default_priority = 1;
    info.set_priority("Dozer", 5);
    info.set_priority("Tank", 80);
    logic.register_attack_priority_set(info);

    // 2026-09-07 re-pin: the team-common-target surface is
    // PLAYER_COMPUTER-only (`set_host_team_common_target` clears for
    // local/human owners) and `object_units_should_hunt` reads the
    // owning player's flag, so the hunter needs a non-local AI owner
    // with units_should_hunt armed.
    let mut player = Player::new(1, Team::USA, "USA AI", false);
    player.units_should_hunt = true;
    logic.roster.players.insert(1, player);
    logic
        .behavior.ai_manager
        .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
    logic.set_ai_active(1, true);

    let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
    hunter.owner_player_id = Some(1);
    hunter.orders.attack_priority_set = Some("HuntPrio".into());
    crate::fixture_content::arm_with_stats(&mut hunter, Weapon {
        range: 150.0,
        damage: 10.0,
        ..Weapon::default()
    });
    hunter.set_hunting(true);
    hunter.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    hunter.set_position(Vec3::ZERO);

    let mut dozer_t = ThingTemplate::new("Dozer");
    dozer_t.add_kind_of(KindOf::Attackable);
    let mut dozer = Object::new(dozer_t, ObjectId(2), Team::GLA);
    dozer.set_position(Vec3::new(10.0, 0.0, 0.0));
    let mut tank_t = ThingTemplate::new("Tank");
    tank_t.add_kind_of(KindOf::Attackable);
    let mut tank = Object::new(tank_t, ObjectId(3), Team::GLA);
    tank.set_position(Vec3::new(40.0, 0.0, 0.0));
    logic.objects.insert(hunter.id, hunter);
    logic.objects.insert(dozer.id, dozer);
    logic.objects.insert(tank.id, tank);
    // Hunt touches the team victim only for an AttackCommonTarget team
    // prototype (AIStates.cpp:7154-7193).
    logic.bind_common_target_fixture(ObjectId(1), "teamUSA");
    logic.set_host_team_common_target(ObjectId(1), Some(ObjectId(2)));
    logic
        .unit_ai_runtime_mut(ObjectId(1))
        .expect("unit")
        .set_hunt_scan_deadline(Some(30));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::Patrolling,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        30,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::AttackTarget {
                target_id: ObjectId(3),
                ..
            })
        ),
        "hunt must retarget higher-priority tank; got {command:?}"
    );
    assert_eq!(
        logic.host_team_common_target(ObjectId(1)),
        Some(ObjectId(3))
    );
}

/// Hunt engages the map-wide victim even when should_attack
/// would Hold (distance > weapon.range * 1.5).
#[test]
fn hunt_map_wide_victim_skips_should_attack_hold() {
    let mut logic = GameLogic::new();
    let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
    hunter.set_hunting(true);
    hunter.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    hunter.set_position(Vec3::ZERO);
    crate::fixture_content::arm_with_stats(&mut hunter, Weapon {
        range: 50.0,
        damage: 10.0,
        can_target_ground: true,
        ..Weapon::default()
    });
    logic.objects.insert(hunter.id, hunter);
    logic
        .objects
        .insert(ObjectId(2), attack_move_enemy(2, Vec3::new(90.0, 0.0, 0.0)));
    logic
        .unit_ai_runtime_mut(ObjectId(1))
        .expect("unit")
        .set_hunt_scan_deadline(Some(30));
    let command = logic.process_ai_behavior(
        ObjectId(1),
        AIState::Patrolling,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        30,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            command,
            Some(AICommand::AttackTarget {
                object_id: ObjectId(1),
                target_id: ObjectId(2),
            })
        ),
        "hunt must chase the map-wide victim without Hold wrap; got {command:?}"
    );
}

/// Hunt scan is per-unit m_nextEnemyScanTime, not frame%30.
#[test]
fn hunt_scan_uses_per_unit_clock_not_frame_mod_30() {
    let mut logic = GameLogic::new();
    let mut due = Object::new(ThingTemplate::new("DueHunter"), ObjectId(1), Team::USA);
    due.set_hunting(true);
    due.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    due.set_position(Vec3::ZERO);
    crate::fixture_content::arm_with_stats(&mut due, Weapon {
        range: 50.0,
        damage: 10.0,
        can_target_ground: true,
        ..Weapon::default()
    });
    let mut waiting = Object::new(ThingTemplate::new("WaitHunter"), ObjectId(2), Team::USA);
    waiting.set_hunting(true);
    waiting.set_ai_state(
        AIState::Patrolling,
        logic.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    waiting.set_position(Vec3::new(5.0, 0.0, 0.0));
    crate::fixture_content::arm_with_stats(&mut waiting, Weapon {
        range: 50.0,
        damage: 10.0,
        can_target_ground: true,
        ..Weapon::default()
    });
    logic.objects.insert(due.id, due);
    logic.objects.insert(waiting.id, waiting);
    logic
        .objects
        .insert(ObjectId(3), attack_move_enemy(3, Vec3::new(80.0, 0.0, 0.0)));
    // Frame 31 is not a multiple of 30. Old lockstep would skip both.
    logic
        .unit_ai_runtime_mut(ObjectId(1))
        .expect("unit")
        .set_hunt_scan_deadline(Some(31));
    logic
        .unit_ai_runtime_mut(ObjectId(2))
        .expect("unit")
        .set_hunt_scan_deadline(Some(50));
    let due_cmd = logic.process_ai_behavior(
        ObjectId(1),
        AIState::Patrolling,
        None,
        Vec3::ZERO,
        Team::USA,
        true,
        31,
        1.0 / 30.0,
    );
    let wait_cmd = logic.process_ai_behavior(
        ObjectId(2),
        AIState::Patrolling,
        None,
        Vec3::new(5.0, 0.0, 0.0),
        Team::USA,
        true,
        31,
        1.0 / 30.0,
    );
    assert!(
        matches!(
            due_cmd,
            Some(AICommand::AttackTarget {
                object_id: ObjectId(1),
                target_id: ObjectId(3),
            })
        ),
        "due hunter must scan off the global 30-boundary; got {due_cmd:?}"
    );
    assert!(
        wait_cmd.is_none(),
        "waiting hunter must keep its own clock; got {wait_cmd:?}"
    );
    assert_eq!(
        logic
            .unit_ai_runtime(ObjectId(1))
            .and_then(|runtime| runtime.hunt_scan_deadline()),
        Some(61),
        "after a scan, next time is now + ENEMY_SCAN_RATE"
    );
}
