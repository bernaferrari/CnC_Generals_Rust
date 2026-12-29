use super::*;

#[test]
fn get_next_mood_target_finds_nearby_enemy() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    logic.timing.frame = 100;
    let mut at = ThingTemplate::new("MoodT1");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2501);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        // C++ AIUpdate.cpp:4484-4490 — calledDuringIdle acquisition requires
        // AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle & AAS_Idle; the C++
        // module default is 0 (AIUpdate.cpp:64), so the fixture opts in.
        o.orders.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        o.orders.ai_attitude = 0; // Normal
        o.sensors.vision.vision_range = 200.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 80.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("MoodT2");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2502);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(50.0, 0.0, 0.0));
        o
    });
    assert!(logic.adjusted_vision_range_for_mood(aid) > 0.0);
    let t = logic.get_next_mood_target(aid, true, true);
    assert_eq!(t, Some(vid));
    // Rate limit: immediate second call should be None.
    assert!(logic.get_next_mood_target(aid, true, true).is_none());
}

#[test]
fn get_next_mood_target_sleep_returns_none() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    let mut at = ThingTemplate::new("MoodS");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2503);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        o.set_ai_attitude_i8(-2);
        o.orders.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        o.sensors.vision.vision_range = 200.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 80.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("MoodSE");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2504);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert_eq!(logic.objects[&aid].owner_player_id, Some(1));
    assert_eq!(logic.adjusted_vision_range_for_mood(aid), 0.0);
    assert!(logic.get_next_mood_target(aid, true, true).is_none());
}

#[test]
fn get_next_mood_target_passive_uses_last_damage_source() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    logic.timing.frame = 50;
    let mut at = ThingTemplate::new("MoodP");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2505);
    let enemy = ObjectId(2506);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        o.orders.ai_attitude = -1; // Passive
        o.condition.damage.last_damage_source = Some(enemy);
        o.sensors.vision.vision_range = 200.0;
        // C++ AIUpdate.cpp:4484-4490 — calledDuringIdle requires AAS_Idle
        // (module default 0, AIUpdate.cpp:64); passive mood still passes
        // through this gate before the last-damage-source branch.
        o.orders.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 5.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("MoodPE");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(enemy, {
        let mut o = Object::new(vt, enemy, Team::GLA);
        o.set_position(Vec3::new(30.0, 0.0, 0.0));
        o
    });
    assert!(logic.adjusted_vision_range_for_mood(aid) > 0.0);
    assert_eq!(logic.get_next_mood_target(aid, true, true), Some(enemy));
}

#[test]
fn try_mood_auto_acquire_enters_attack() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ TAiData defaults these factors to zero until AIData is loaded;
    // retail AIData authors 1.333 outer range and 1.5 aggressive range.
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        guard_inner_modifier_ai: 1.1,
        guard_outer_modifier_ai: 1.333,
        aggressive_range_modifier: 1.5,
        ..Default::default()
    });
    // AIUpdate.cpp:4287-4325 requires an AI controlling player for mood bits.
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "MoodAI",
        false,
    ));
    logic.timing.frame = 10;
    let mut at = ThingTemplate::new("MoodAc");
    // C++ AI.cpp:780-790: adjusted vision requires an authored AI interface.
    at.set_authored_ai_update_interface(Some(true));
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2507);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.owner_player_id = Some(1);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.set_ai_state(
            AIState::Idle,
            10,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.orders.ai_attitude = 2; // Aggressive
        o.sensors.vision.vision_range = 200.0;
        o.orders.next_mood_check_time = 0;
        // C++ AIIdleState::update → getNextMoodTarget(TRUE, TRUE) is gated on
        // AAS_Idle (AIUpdate.cpp:4484-4490; module default 0, AIUpdate.cpp:64).
        o.orders.auto_acquire_idle_bits =
            game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("MoodAcE");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2508);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    assert!(logic.adjusted_vision_range_for_mood(aid) > 0.0);
    let got = logic.try_mood_auto_acquire(aid);
    assert_eq!(got, Some(vid));
    assert_eq!(logic.objects[&aid].targeting.target, Some(vid));
    assert!(logic.objects[&aid].status.attacking);
}

#[test]
fn transfer_attack_retargets_attackers() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut mk = |id: u32, team| {
        let name = format!("T{id}");
        let mut t = ThingTemplate::new(&name);
        t.add_kind_of(KindOf::Infantry);
        let mut o = Object::new(t, ObjectId(id), team);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    };
    let from = ObjectId(2401);
    let to = ObjectId(2402);
    let atk = ObjectId(2403);
    logic.objects.insert(from, mk(2401, Team::GLA));
    logic.objects.insert(to, mk(2402, Team::GLA));
    logic.objects.insert(atk, {
        let mut o = mk(2403, Team::USA);
        o.targeting.target = Some(from);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.turrets.turret_ai.turret_enabled = true;
        o.turrets.turret_ai.turret_target_id = Some(from);
        o.turrets.turret_ai.turret_substate = TurretSubState::Aim;
        o
    });
    let n = logic.transfer_attack(from, to);
    assert!(n >= 1);
    assert_eq!(logic.objects[&atk].targeting.target, Some(to));
    assert_eq!(logic.objects[&atk].turrets.turret_ai.turret_target_id, Some(to));
}

#[test]
fn mood_matrix_sleep_blocks_attack() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AI", false));
    let mut t = ThingTemplate::new("MoodA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(2410);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        o.owner_player_id = Some(1);
        o.orders.ai_attitude = -2; // Sleep
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let adj = logic.get_mood_matrix_action_adjustment(id, MoodMatrixAction::Attack);
    assert_eq!(
        adj & mood_action_adjust::ACTION_TO_IDLE,
        mood_action_adjust::ACTION_TO_IDLE
    );
    assert!(!logic.mood_allows_attack(id));
    // A human controlling player is exempt from mood restrictions.
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Human", true));
    logic.objects.get_mut(&id).unwrap().owner_player_id = Some(0);
    assert!(logic.mood_allows_attack(id));
}

#[test]
fn mood_matrix_aggressive_move_to_attack_move() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "AI", false));
    let mut t = ThingTemplate::new("MoodB");
    t.add_kind_of(KindOf::Vehicle);
    let id = ObjectId(2411);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::GLA);
        o.owner_player_id = Some(1);
        o.orders.ai_attitude = 2; // Aggressive
        o
    });
    let adj = logic.get_mood_matrix_action_adjustment(id, MoodMatrixAction::Move);
    assert_eq!(
        adj & mood_action_adjust::ACTION_TO_ATTACK_MOVE,
        mood_action_adjust::ACTION_TO_ATTACK_MOVE
    );
    assert_eq!(
        adj & mood_action_adjust::AFFECT_RANGE_AGGRESSIVE,
        mood_action_adjust::AFFECT_RANGE_AGGRESSIVE
    );
}
