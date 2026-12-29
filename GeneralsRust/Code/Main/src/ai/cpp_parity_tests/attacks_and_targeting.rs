//! Attack launch, raid sequencing, attack opportunities, and enemy acquisition.

use super::*;

/// Gate-only early-attack intervals must not reappear; keep 60s spacing number.
#[test]
fn host_attack_recheck_uses_sixty_second_spacing_not_gate_hack() {
    // Same NUMBER as C++ ready-team force-start (60s), not full checkReadyTeams semantics.
    assert_eq!(AIPlayer::ATTACK_RECHECK_SECONDS, 60.0);
    assert!(
        AIPlayer::ATTACK_RECHECK_SECONDS >= 30.0,
        "must not use gate-only early-attack shortcut (<30s)"
    );
}

#[test]
fn second_attack_starts_after_first_raid_finishes() {
    // C++ checkReadyTeams only setActive. OnCreate Hunt/Guard/AttackMove
    // come from scripts. evaluate_attack_opportunities must not dump the army.
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut unit_t = ThingTemplate::new("Ai2Infantry");
    unit_t.set_health(100.0);
    unit_t.add_kind_of(KindOf::Infantry);
    unit_t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ai2Infantry".into(), unit_t);

    let usa_unit = logic
        .create_object("Ai2Infantry", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("usa unit");
    let _ = logic.create_object("Ai2Infantry", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0));
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;

    let mut order = AIWorkOrder::new("Ai2Infantry".into(), 1, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(usa_unit);
    let mut team = AITeamQueue::new("USA_RangerSquad".into(), vec![order], false, 0);
    team.execute_actions = true;
    install_ready_roster(&mut logic, 1, &mut team);
    ai.team_ready_queue.push_back(team);
    logic.behavior.ai_manager.ai_players.insert(1, ai);
    logic.check_owned_ai_ready_teams(1);
    let mut ai = logic.behavior.ai_manager.ai_players.remove(&1).unwrap();
    assert!(
        ai.team_ready_queue.is_empty(),
        "ready team must activate via setActive"
    );
    assert!(
        !ai.attack_in_progress,
        "empty OnCreate must not invent AttackMove"
    );
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Idle),
        "setActive without OnCreate leaves members idle at rally"
    );
    let first_count = ai.activity_count;

    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(
        !ai.attack_in_progress,
        "evaluate_attack_opportunities must not dump the army"
    );
    assert_eq!(ai.activity_count, first_count);

    let mut order2 = AIWorkOrder::new("Ai2Infantry".into(), 1, 100);
    order2.num_completed = 1;
    order2.observed_unit_ids.push(usa_unit);
    ai.team_ready_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order2],
        false,
        0,
    ));
    logic.host_object_mut(usa_unit).unwrap().restore_ai_state(AIState::GuardingArea);
    logic.host_object_mut(usa_unit).unwrap().unit_ai_runtime
        .set_guard_phase(Some(generals_sim::object::ai::GuardPhase::Idle));
    install_ready_roster(&mut logic, 1, ai.team_ready_queue.back_mut().unwrap());
    logic.behavior.ai_manager.ai_players.insert(1, ai);
    logic.check_owned_ai_ready_teams(1);
    let ai = &logic.behavior.ai_manager.ai_players[&1];
    assert!(
        ai.activity_count > first_count,
        "second ready team setActive still counts as activity"
    );
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::GuardingArea),
        "second setActive without OnCreate must not overwrite Guard with AttackMove"
    );
}

#[test]
fn evaluate_attack_opportunities_moves_scriptless_ready_team_on_known_enemy() {
    // No skirmish script set exists in this workspace, so checkReadyTeams →
    // setActive issues no OnCreate orders (AIPlayer.cpp:2729-2803 expects the
    // script to order the AttackMove). The fallback stands in for it.
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut unit_t = ThingTemplate::new("Ai4Infantry");
    unit_t.set_health(100.0);
    unit_t.add_kind_of(KindOf::Infantry);
    unit_t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ai4Infantry".into(), unit_t);

    let mut base_t = ThingTemplate::new("Ai4Hut");
    base_t.set_health(500.0);
    base_t.add_kind_of(KindOf::Structure);
    base_t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ai4Hut".into(), base_t);

    let usa_unit = logic
        .create_object("Ai4Infantry", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("usa unit");
    let _gla_base = logic
        .create_object("Ai4Hut", Team::GLA, Vec3::new(300.0, 0.0, 0.0))
        .expect("gla base");
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;

    let mut order = AIWorkOrder::new("Ai4Infantry".into(), 1, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(usa_unit);
    ai.team_ready_queue
        .push_back(AITeamQueue::new("Ai4Rangers".into(), vec![order], false, 0));

    // The same armed template can serve as a paid gatherer or a soldier.
    // The work assignment determines which orders the fallback may issue.
    ai.team_ready_queue[0].work_orders[0].is_resource_gatherer = true;
    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert_eq!(logic.host_object(usa_unit).unwrap().ai_state(), AIState::Idle);
    assert!(!ai.attack_in_progress);
    assert_eq!(ai.last_attack_time, 0.0);
    ai.team_ready_queue[0].work_orders[0].is_resource_gatherer = false;

    let count_before = ai.activity_count;
    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(
        ai.attack_in_progress,
        "ready team + known enemy must attack-move"
    );
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::AttackMoving)
    );
    assert_eq!(ai.last_attack_time, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(ai.activity_count > count_before);
}

#[test]
fn evaluate_attack_opportunities_stays_noop_without_team_or_enemy() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut unit_t = ThingTemplate::new("Ai5Infantry");
    unit_t.set_health(100.0);
    unit_t.add_kind_of(KindOf::Infantry);
    unit_t.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ai5Infantry".into(), unit_t);

    let usa_unit = logic
        .create_object("Ai5Infantry", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("usa unit");
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }

    // Known enemy but no ready team → no-op.
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    let count_before = ai.activity_count;
    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(!ai.attack_in_progress, "no ready team → no-op");
    assert_eq!(ai.activity_count, count_before);
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Idle)
    );

    // Ready team but no known enemy → still no-op.
    let mut ai2 = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai2.is_active = true;
    let mut order = AIWorkOrder::new("Ai5Infantry".into(), 1, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(usa_unit);
    ai2.team_ready_queue
        .push_back(AITeamQueue::new("Ai5Rangers".into(), vec![order], false, 0));
    ai2.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(!ai2.attack_in_progress, "no known enemy → no-op");
    assert_eq!(ai2.activity_count, 0);
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Idle)
    );
}

#[test]
fn acquire_enemy_keeps_healthy_current_target() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", true));
    logic.add_player(crate::game_logic::Player::new(
        3,
        Team::China,
        "China",
        true,
    ));

    let mut barracks = crate::game_logic::ThingTemplate::new("GLABarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("GLABarracks".into(), barracks);
    let mut rebel = crate::game_logic::ThingTemplate::new("GLAInfantryRebel");
    rebel
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    logic.definitions.templates.insert("GLAInfantryRebel".into(), rebel);
    let mut china_cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    china_cc
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaCommandCenter".into(), china_cc);

    let _ = logic.create_object("GLABarracks", Team::GLA, Vec3::new(400.0, 0.0, 0.0));
    let _ = logic.create_object("GLAInfantryRebel", Team::GLA, Vec3::new(410.0, 0.0, 0.0));
    let _ = logic.create_object("ChinaCommandCenter", Team::China, Vec3::new(20.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    ai.enemy_player_id = Some(2);
    ai.update_enemy_assessment(&mut logic, 0.0);
    assert_eq!(
        ai.enemy_player_id,
        Some(2),
        "healthy current enemy with units and a factory must be kept"
    );
}

/// C++ `AISkirmishPlayer::getAiEnemy` (AISkirmishPlayer.cpp:530-537): the deadline
/// starts at frame 0 (immediate first check), advances five seconds of logic
/// frames when it fires, and fires again only at `frame >= deadline`.
#[test]
fn enemy_check_deadline_is_a_logic_frame_with_immediate_first_check() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(ai.frame_to_check_enemy, 0);
    ai.update_enemy_assessment(&mut logic, 0.0);
    assert_eq!(ai.frame_to_check_enemy, 150, "first check is immediate");
    logic.timing.frame = 149;
    ai.update_enemy_assessment(&mut logic, 4.97);
    assert_eq!(ai.frame_to_check_enemy, 150, "no check before the deadline");
    logic.timing.frame = 150;
    ai.update_enemy_assessment(&mut logic, 5.0);
    assert_eq!(ai.frame_to_check_enemy, 300, "check fires at frame >= deadline");
}
