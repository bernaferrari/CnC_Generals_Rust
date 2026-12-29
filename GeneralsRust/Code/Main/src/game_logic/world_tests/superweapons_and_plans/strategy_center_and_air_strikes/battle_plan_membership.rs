use super::*;

#[test]
fn battle_plan_membership_cpp_kindof_bits_not_weapon_runtime() {
    use crate::game_logic::host_strategy_center::{
        BATTLE_PLAN_INVALID_MEMBER_KINDOF_MASK, BATTLE_PLAN_VALID_MEMBER_KINDOF_MASK,
        HostBattlePlan, is_legal_battle_plan_member_cpp_mask,
    };
    use game_engine::common::system::kind_of::KindOfMask as M;

    assert_eq!(
        BATTLE_PLAN_VALID_MEMBER_KINDOF_MASK,
        M::INFANTRY.bits() | M::CAN_ATTACK.bits() | M::VEHICLE.bits()
    );
    assert_eq!(
        BATTLE_PLAN_INVALID_MEMBER_KINDOF_MASK,
        M::DOZER.bits() | M::STRUCTURE.bits() | M::AIRCRAFT.bits() | M::DRONE.bits()
    );
    assert!(is_legal_battle_plan_member_cpp_mask(M::CAN_ATTACK.bits()));
    assert!(is_legal_battle_plan_member_cpp_mask(M::VEHICLE.bits()));
    assert!(!is_legal_battle_plan_member_cpp_mask(
        M::CAN_ATTACK.bits() | M::STRUCTURE.bits()
    ));
    assert!(!is_legal_battle_plan_member_cpp_mask(
        M::VEHICLE.bits() | M::DOZER.bits()
    ));
    assert!(!is_legal_battle_plan_member_cpp_mask(M::STRUCTURE.bits()));

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut center_template = ThingTemplate::new("AmericaStrategyCenter");
    center_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), center_template);

    // C++ membership is ThingTemplate KindOf only. CAN_ATTACK alone qualifies;
    // a live weapon runtime is not part of the predicate.
    let mut can_attack_only = ThingTemplate::new("BattlePlanCanAttackOnly");
    can_attack_only
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("BattlePlanCanAttackOnly".to_string(), can_attack_only);
    let center = logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
        .expect("center");
    let member = logic
        .create_object(
            "BattlePlanCanAttackOnly",
            Team::USA,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("can-attack-only member");

    assert!(logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(center)));
    advance_battle_plan_door_to_active(&mut logic);
    assert!(
        logic
            .host_object(member)
            .expect("member")
            .armament.bonuses.battle_plan_bombardment,
        "CAN_ATTACK KindOf alone is valid membership even without a live weapon"
    );
}

#[test]
fn battle_plan_mid_unpack_reselect_waits_for_active_and_idle_update_boundaries() {
    use crate::game_logic::host_strategy_center::{
        BATTLE_PLAN_ANIMATION_FRAMES, HostBattlePlan, HostBattlePlanTransition,
    };

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut center_template = ThingTemplate::new("AmericaStrategyCenter");
    center_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), center_template);
    let center = logic
        .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
        .expect("center");
    let member = logic
        .create_object("TestTank", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .expect("member");

    assert!(logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(center)));
    assert_eq!(
        logic
            .battle_plans()
            .door_state_for_center(center)
            .expect("door")
            .status,
        HostBattlePlanTransition::Unpacking
    );

    // C++ initiateIntent only writes m_desiredPlan during UNPACKING. It does
    // not restart the door, enter PACKING, or paralyze the army.
    assert!(logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center)));
    {
        let state = logic
            .battle_plans()
            .door_state_for_center(center)
            .expect("door");
        assert_eq!(state.status, HostBattlePlanTransition::Unpacking);
        assert_eq!(state.door_plan, Some(HostBattlePlan::Bombardment));
        assert_eq!(state.desired_plan, Some(HostBattlePlan::HoldTheLine));
    }
    assert!(!logic.host_object(member).expect("member").is_paralyzed_disabled());

    // The current Bombardment unpack completes and applies Bombardment first.
    logic.timing.frame = logic.timing.frame.saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    logic
        .tick_battle_plan_door()
        .expect("valid battle-plan state");
    assert!(
        logic
            .host_object(member)
            .expect("member")
            .armament.bonuses.battle_plan_bombardment
    );
    assert_eq!(
        logic.battle_plans().active_plan_for_player(0),
        Some(HostBattlePlan::Bombardment)
    );

    // On the next ACTIVE update C++ observes current != desired and packs.
    logic.timing.frame = logic.timing.frame.saturating_add(1);
    logic
        .tick_battle_plan_door()
        .expect("valid battle-plan state");
    assert_eq!(
        logic
            .battle_plans()
            .door_state_for_center(center)
            .expect("door")
            .status,
        HostBattlePlanTransition::Packing
    );
    assert!(!logic.host_object(member).expect("member").has_battle_plan_bonus());

    // PACKING completion enters IDLE only; IDLE consumes desired on a later
    // update even when TransitionIdleTime is zero.
    logic.timing.frame = logic.timing.frame.saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    logic
        .tick_battle_plan_door()
        .expect("valid battle-plan state");
    assert_eq!(
        logic
            .battle_plans()
            .door_state_for_center(center)
            .expect("door")
            .status,
        HostBattlePlanTransition::Idle
    );
    logic.timing.frame = logic.timing.frame.saturating_add(1);
    logic
        .tick_battle_plan_door()
        .expect("valid battle-plan state");
    assert_eq!(
        logic
            .battle_plans()
            .door_state_for_center(center)
            .expect("door")
            .status,
        HostBattlePlanTransition::Unpacking
    );

    logic.timing.frame = logic.timing.frame.saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    logic
        .tick_battle_plan_door()
        .expect("valid battle-plan state");
    assert!(
        logic
            .host_object(member)
            .expect("member")
            .armament.bonuses.battle_plan_hold_the_line
    );
    assert_eq!(
        logic.battle_plans().active_plan_for_player(0),
        Some(HostBattlePlan::HoldTheLine)
    );
}

fn admit_battle_plan_strategy_center_template(logic: &mut GameLogic) {
    if logic.definitions.templates.contains_key("AmericaStrategyCenter") {
        return;
    }
    let mut template = ThingTemplate::new("AmericaStrategyCenter");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSStrategyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1500.0);
    logic
        .definitions.templates
        .insert("AmericaStrategyCenter".to_string(), template);
}

#[test]
fn battle_plan_duplicate_hold_the_line_counts_transition_once_and_invert_at_zero() {
    use crate::game_logic::host_strategy_center::{HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR, HostBattlePlan};

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    admit_battle_plan_strategy_center_template(&mut logic);

    let member = logic
        .create_object_for_player("TestTank", 0, Vec3::new(50.0, 0.0, 0.0))
        .expect("member");
    logic
        .host_object_mut(member)
        .expect("member")
        .armament.upgrades.body_damage_scalar = 2.0;
    let center_a = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(-100.0, 0.0, 0.0))
        .expect("center a");
    let center_b = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(100.0, 0.0, 0.0))
        .expect("center b");

    assert!(logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center_a)));
    advance_battle_plan_door_to_active(&mut logic);
    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::HoldTheLine), 1);
    let expected = 2.0 * HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR;
    assert!(
        (logic.host_object(member).expect("member").armament.upgrades.body_damage_scalar - expected).abs() < 0.0001,
        "0→1 applies HoldTheLine once to the persistent body scalar"
    );
    assert!(logic.host_object(member).expect("member").armament.bonuses.battle_plan_hold_the_line);

    assert!(logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center_b)));
    advance_battle_plan_door_to_active(&mut logic);
    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::HoldTheLine), 2);
    assert!(
        (logic.host_object(member).expect("member").armament.upgrades.body_damage_scalar - expected).abs() < 0.0001,
        "1→2 is not a retail bonus application transition"
    );

    logic.destroy_object(center_a).expect("destroy first center");
    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::HoldTheLine), 1);
    assert!(
        (logic.host_object(member).expect("member").armament.upgrades.body_damage_scalar - expected).abs() < 0.0001,
        "2→1 must not invert or multiply the persistent scalar"
    );
    assert!(logic.host_object(member).expect("member").armament.bonuses.battle_plan_hold_the_line);

    logic.destroy_object(center_b).expect("destroy second center");
    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::HoldTheLine), 0);
    let restored_scalar = logic.host_object(member).expect("member").armament.upgrades.body_damage_scalar;
    assert!(
        (restored_scalar - 2.0).abs() < 0.0001,
        "1→0 applies the inverted scalar and restores the pre-plan product; got {restored_scalar}"
    );
    assert!(!logic.host_object(member).expect("member").armament.bonuses.battle_plan_hold_the_line);
}

#[test]
fn battle_plan_independent_plan_counts_coexist_and_new_object_gets_accumulated_rows() {
    use crate::game_logic::host_strategy_center::{HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR, HostBattlePlan};

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    admit_battle_plan_strategy_center_template(&mut logic);

    let hold_center = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(-100.0, 0.0, 0.0))
        .expect("hold center");
    let bombardment_center = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(100.0, 0.0, 0.0))
        .expect("bombardment center");

    assert!(logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(hold_center)));
    advance_battle_plan_door_to_active(&mut logic);
    assert!(logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(bombardment_center)));
    advance_battle_plan_door_to_active(&mut logic);

    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::HoldTheLine), 1);
    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::Bombardment), 1);
    assert_eq!(logic.battle_plans().num_battle_plans_active_for_player(0), 2);

    let member = logic
        .create_object_for_player("TestTank", 0, Vec3::new(50.0, 0.0, 0.0))
        .expect("created while both plans are active");
    let object = logic.host_object(member).expect("member");
    assert!(object.armament.bonuses.battle_plan_hold_the_line);
    assert!(object.armament.bonuses.battle_plan_bombardment);
    assert!(
        (object.armament.upgrades.body_damage_scalar - HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR).abs() < 0.0001,
        "creation receives the player's accumulated plan row once"
    );

    logic.destroy_object(hold_center).expect("destroy hold center");
    assert_eq!(logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::HoldTheLine), 0);
    assert_eq!(
        logic.battle_plans().battle_plan_count_for_player(0, HostBattlePlan::Bombardment),
        1,
        "independent Bombardment count survives HoldTheLine removal"
    );
    assert!(
        (logic.host_object(member).expect("member").armament.upgrades.body_damage_scalar - 1.0).abs() < 0.0001,
        "HoldTheLine removal still inverts only its persistent armor scalar"
    );
}

#[test]
fn battle_plan_search_and_destroy_delete_inverts_persistent_sight_not_zeroes() {
    use crate::game_logic::host_strategy_center::{HostBattlePlan, SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR};

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    admit_battle_plan_strategy_center_template(&mut logic);

    let member = logic
        .create_object_for_player("TestTank", 0, Vec3::new(50.0, 0.0, 0.0))
        .expect("member");
    {
        let object = logic.host_object_mut(member).expect("member");
        object.sensors.vision.vision_range = 200.0;
        object.sensors.vision.shroud_clearing_range = 150.0;
    }
    let center = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("center");

    assert!(logic.activate_battle_plan(0, HostBattlePlan::SearchAndDestroy, Some(center)));
    advance_battle_plan_door_to_active(&mut logic);
    {
        let object = logic.host_object(member).expect("member");
        assert!((object.sensors.vision.vision_range - 200.0 * SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR).abs() < 0.001);
        assert!((object.sensors.vision.shroud_clearing_range - 150.0 * SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR).abs() < 0.001);
        assert!((object.armament.upgrades.battle_plan_sight_scalar_applied - SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR).abs() < 0.001);
        assert!(object.armament.bonuses.battle_plan_search_and_destroy);
    }

    logic.destroy_object(center).expect("destroy center");
    let object = logic.host_object(member).expect("member");
    assert!(
        (object.sensors.vision.vision_range - 200.0).abs() < 0.001,
        "vision inversion restores 200; got {}",
        object.sensors.vision.vision_range
    );
    assert!(
        (object.sensors.vision.shroud_clearing_range - 150.0).abs() < 0.001,
        "shroud inversion restores 150; got {}",
        object.sensors.vision.shroud_clearing_range
    );
    assert!((object.armament.upgrades.battle_plan_sight_scalar_applied - 1.0).abs() < 0.001);
    assert!(!object.armament.bonuses.battle_plan_search_and_destroy);
}

#[test]
fn battle_plan_team_departure_inverts_and_entry_reapplies_accumulated_bonus() {
    use crate::game_logic::host_strategy_center::{HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR, HostBattlePlan};

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    logic.add_player(Player::new(0, Team::USA, "Original", true));
    logic.add_player(Player::new(1, Team::USA, "Second", false));
    admit_battle_plan_strategy_center_template(&mut logic);

    let member = logic
        .create_object_for_player("TestTank", 0, Vec3::new(50.0, 0.0, 0.0))
        .expect("member");
    logic
        .host_object_mut(member)
        .expect("member")
        .armament.upgrades.body_damage_scalar = 2.0;
    let center = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("center");
    assert!(logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center)));
    advance_battle_plan_door_to_active(&mut logic);
    let buffed = 2.0 * HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR;
    assert!((logic.host_object(member).expect("member").armament.upgrades.body_damage_scalar - buffed).abs() < 0.0001);

    assert!(logic.transfer_object_to_player(member, 1).expect("transfer away"));
    {
        let object = logic.host_object(member).expect("member");
        assert!(
            (object.armament.upgrades.body_damage_scalar - 2.0).abs() < 0.0001,
            "team departure inverts the accumulated persistent scalar"
        );
        assert!(!object.has_battle_plan_bonus());
    }

    assert!(logic.transfer_object_to_player(member, 0).expect("transfer back"));
    let object = logic.host_object(member).expect("member");
    assert!(
        (object.armament.upgrades.body_damage_scalar - buffed).abs() < 0.0001,
        "team entry reapplies the accumulated persistent scalar"
    );
    assert!(object.armament.bonuses.battle_plan_hold_the_line);
}

#[test]
fn battle_plan_announcements_and_radar_events_fire_on_unpack_not_pack_intent() {
    use crate::game_logic::host_strategy_center::{
        BATTLE_PLAN_ANIMATION_FRAMES, BATTLE_PLAN_BOMBARDMENT_AUDIO,
        BATTLE_PLAN_BOMBARDMENT_MESSAGE, BATTLE_PLAN_HOLD_THE_LINE_AUDIO,
        BATTLE_PLAN_HOLD_THE_LINE_MESSAGE, HostBattlePlan,
    };
    use game_engine::common::system::radar::RadarEventType;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    admit_battle_plan_strategy_center_template(&mut logic);
    let center = logic
        .create_object_for_player("AmericaStrategyCenter", 0, Vec3::new(120.0, 0.0, 80.0))
        .expect("center");
    rest_strategy_center_turret_at_natural_pose(&mut logic, center);

    // 1. Initial plan from Idle enters Unpacking immediately -> radar event,
    //    localized MESSAGE:BattlePlan*Initiated label, and announcement audio.
    logic.queued_audio_events.clear();
    logic.mission.alerts.radar_notifications.clear();
    assert!(logic.activate_battle_plan(0, HostBattlePlan::Bombardment, Some(center)));
    assert!(
        logic
            .radar()
            .get_active_events()
            .iter()
            .any(|ev| ev.event_type == RadarEventType::BattlePlan),
        "initial unpack must create RADAR_EVENT_BATTLE_PLAN"
    );
    let initial_notices = logic.mission.alerts.radar_notifications.snapshot();
    assert!(
        initial_notices
            .iter()
            .any(|n| n.text == BATTLE_PLAN_BOMBARDMENT_MESSAGE),
        "initial unpack must post MESSAGE:BattlePlanBombardmentInitiated, got {:?}",
        initial_notices
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|a| a.event_type == BATTLE_PLAN_BOMBARDMENT_AUDIO),
        "initial unpack must queue Bombardment announcement audio"
    );

    // Finish Bombardment unpack -> Active.
    advance_battle_plan_door_to_active(&mut logic);

    // 2. Switching to HoldTheLine starts Packing (not Unpacking yet) -> must
    //    NOT announce HoldTheLine or emit a BattlePlan radar event yet.
    logic.queued_audio_events.clear();
    logic.mission.alerts.radar_notifications.clear();
    let battle_plan_events_before = logic
        .radar()
        .get_active_events()
        .iter()
        .filter(|ev| ev.event_type == RadarEventType::BattlePlan)
        .count();
    assert!(logic.activate_battle_plan(0, HostBattlePlan::HoldTheLine, Some(center)));
    let packing_notices = logic.mission.alerts.radar_notifications.snapshot();
    assert!(
        !packing_notices
            .iter()
            .any(|n| n.text == BATTLE_PLAN_HOLD_THE_LINE_MESSAGE || n.text.starts_with("Battle plan:")),
        "plan switch must not announce during Packing or emit debug strings, got {:?}",
        packing_notices
    );
    assert!(
        !logic
            .queued_audio_events
            .iter()
            .any(|a| a.event_type == BATTLE_PLAN_HOLD_THE_LINE_AUDIO),
        "HoldTheLine announcement audio must wait until Unpacking"
    );
    assert_eq!(
        logic
            .radar()
            .get_active_events()
            .iter()
            .filter(|ev| ev.event_type == RadarEventType::BattlePlan)
            .count(),
        battle_plan_events_before,
        "no new RADAR_EVENT_BATTLE_PLAN during Packing"
    );

    // Finish Packing -> Idle (still no HoldTheLine announcement).
    logic.timing.frame = logic.timing.frame.saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    logic
        .tick_battle_plan_door()
        .expect("pack -> idle tick");
    assert!(
        !logic
            .mission.alerts.radar_notifications
            .snapshot()
            .iter()
            .any(|n| n.text == BATTLE_PLAN_HOLD_THE_LINE_MESSAGE),
        "still Idle before Unpacking starts"
    );

    // Next update enters Idle -> Unpacking -> now announce HoldTheLine!
    logic.timing.frame = logic.timing.frame.saturating_add(1);
    logic
        .tick_battle_plan_door()
        .expect("idle -> unpack tick");
    assert!(
        logic
            .mission.alerts.radar_notifications
            .snapshot()
            .iter()
            .any(|n| n.text == BATTLE_PLAN_HOLD_THE_LINE_MESSAGE),
        "Idle -> Unpacking must post MESSAGE:BattlePlanHoldTheLineInitiated"
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|a| a.event_type == BATTLE_PLAN_HOLD_THE_LINE_AUDIO),
        "Idle -> Unpacking must queue HoldTheLine announcement audio"
    );
    assert_eq!(
        logic
            .radar()
            .get_active_events()
            .iter()
            .filter(|ev| ev.event_type == RadarEventType::BattlePlan)
            .count(),
        battle_plan_events_before + 1,
        "Idle -> Unpacking must create RADAR_EVENT_BATTLE_PLAN"
    );
}
