//! AI state, target, weapon and path transitions on receiving objects.

use crate::game_logic::{
    AICommand, AIState, AttackFireResult, GameLogic, KindOf, ObjectId, Team, ThingTemplate, Weapon,
};
use glam::Vec3;

fn created_world(initial_state: AIState) -> (GameLogic, ObjectId) {
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("AiDecisionOwnerProbe");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AiDecisionOwnerProbe".to_string(), template);
    let id = logic
        .create_object("AiDecisionOwnerProbe", Team::USA, Vec3::ZERO)
        .expect("real Main host object creation");
    logic
        .host_object_mut(id)
        .expect("created host object")
        .set_ai_state(
            initial_state,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    (logic, id)
}

#[test]
fn patrol_state_changes_only_in_the_receiving_world() {
    let (mut a, a_id) = created_world(AIState::Idle);
    let (b, b_id) = created_world(AIState::Attacking);
    assert_eq!(
        a_id, b_id,
        "both real worlds must exercise the same host ID"
    );

    assert!(
        a.set_ai_state_decision_aware_for_ai(a_id, AIState::Patrolling)
            .unwrap()
    );

    assert_eq!(a.host_object(a_id).unwrap().ai_state(), AIState::Patrolling);
    assert_eq!(b.host_object(b_id).unwrap().ai_state(), AIState::Attacking);
}

#[test]
fn face_state_changes_only_in_the_receiving_world() {
    let (mut a, a_id) = created_world(AIState::Idle);
    let (b, b_id) = created_world(AIState::Attacking);
    assert_eq!(a_id, b_id);

    assert!(
        a.set_ai_state_decision_aware_for_ai(a_id, AIState::FacingPosition)
            .unwrap()
    );

    assert_eq!(
        a.host_object(a_id).unwrap().ai_state(),
        AIState::FacingPosition
    );
    assert_eq!(b.host_object(b_id).unwrap().ai_state(), AIState::Attacking);
}

fn create_attack_pair(logic: &mut GameLogic) -> (ObjectId, ObjectId) {
    let mut attacker_template = ThingTemplate::new("AiDecisionAttacker");
    attacker_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AiDecisionAttacker".into(), attacker_template);
    let mut victim_template = ThingTemplate::new("AiDecisionVictim");
    victim_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AiDecisionVictim".into(), victim_template);

    let attacker = logic
        .create_object("AiDecisionAttacker", Team::USA, Vec3::ZERO)
        .expect("Main host attacker");
    let victim = logic
        .create_object("AiDecisionVictim", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("Main host victim");
    let source = logic.host_object_mut(attacker).expect("attacker");
    crate::fixture_content::arm_slot_with_stats(
        source,
        0,
        Weapon {
            range: 100.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        },
    );
    (attacker, victim)
}

#[test]
fn receiving_ai_engagement_sets_an_enemy_and_accepts_an_ally() {
    let mut a = GameLogic::new();
    let mut b = GameLogic::new();
    let (a_attacker, a_victim) = create_attack_pair(&mut a);
    let (b_attacker, b_victim) = create_attack_pair(&mut b);
    assert_eq!((a_attacker, a_victim), (b_attacker, b_victim));

    assert!(a.apply_engagement_decision_aware_for_ai(a_attacker, a_victim));
    let attacker = a.host_object(a_attacker).expect("A attacker");
    assert_eq!(attacker.targeting.target, Some(a_victim));
    assert_eq!(attacker.ai_state(), AIState::Attacking);
    assert_eq!(b.host_object(b_attacker).unwrap().targeting.target, None);

    // WeaponSet.cpp:536-541 rejects a non-enemy only for CMD_FROM_PLAYER:
    // scripts and AI deliberately do not care about relationships. This entry
    // point is the AI/mood boundary, so a same-team target is still admitted.
    let friendly = a
        .create_object("AiDecisionVictim", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("friendly control");

    assert!(a.apply_engagement_decision_aware_for_ai(a_attacker, friendly));
    assert_eq!(a.host_object(a_attacker).unwrap().targeting.target, Some(friendly));

    assert!(a.apply_engagement_decision_aware_for_ai(a_attacker, a_victim));
    assert_eq!(a.host_object(a_attacker).unwrap().targeting.target, Some(a_victim));
}

fn fire_world() -> (GameLogic, ObjectId, ObjectId) {
    let mut logic = GameLogic::new();
    for name in ["DecisionFireSource", "DecisionFireVictim"] {
        let mut template = ThingTemplate::new(name);
        template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Attackable)
            .set_health(100.0);
        logic.definitions.templates.insert(name.into(), template);
    }
    let source = logic
        .create_object("DecisionFireSource", Team::USA, Vec3::ZERO)
        .unwrap();
    let victim = logic
        .create_object("DecisionFireVictim", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let unit = logic.host_object_mut(source).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            unit,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.0,
                last_fire_time: -10.0,
                ammo: Some(4),
                clip_size: 4,
                pre_attack_delay: 1.0,
                can_target_ground: true,
                ..Weapon::default()
            },
        );
        unit.set_prev_victim_pos(Some(Vec3::new(20.0, 0.0, 0.0)));
    }
    (logic, source, victim)
}

#[test]
fn windup_discharge_and_stop_change_only_the_receiving_actor() {
    let (mut a, source, victim) = fire_world();
    let (b, foreign_source, foreign_victim) = fire_world();
    assert_eq!((source, victim), (foreign_source, foreign_victim));

    assert_eq!(
        a.attack_fire_weapon_update(source, victim, 10.0),
        AttackFireResult::Continue
    );
    let unit = a.host_object(source).unwrap();
    assert_eq!(unit.ai_state(), AIState::Attacking);
    assert_eq!(unit.targeting.target, Some(victim));
    assert_eq!(unit.armament.firing.pre_attack_target, Some(victim));
    assert_eq!(unit.armament.firing.pre_attack_ready_at, 11.0);
    assert_eq!(unit.armament.weapon.as_ref().unwrap().ammo, Some(4));
    assert_eq!(unit.weapon_discharge_marker().sequence, 0);

    // An active pre-attack wait neither consumes ammo nor repeats decisions.

    assert_eq!(
        a.attack_fire_weapon_update(source, victim, 10.5),
        AttackFireResult::Continue
    );

    assert_eq!(
        a.host_object(source).unwrap().armament.weapon.as_ref().unwrap().ammo,
        Some(4)
    );

    assert_eq!(
        a.attack_fire_weapon_update(source, victim, 11.0),
        AttackFireResult::Success
    );
    let unit = a.host_object(source).unwrap();
    assert_eq!(unit.armament.weapon.as_ref().unwrap().ammo, Some(3));
    assert_eq!(unit.weapon_discharge_marker().sequence, 1);

    assert!(a.private_stop(source));
    let unit = a.host_object(source).unwrap();
    assert_eq!(unit.ai_state(), AIState::Idle);
    assert_eq!(unit.targeting.target, None);

    let foreign = b.host_object(foreign_source).unwrap();
    assert_eq!(foreign.ai_state(), AIState::Idle);
    assert_eq!(foreign.targeting.target, None);
    assert_eq!(foreign.armament.firing.pre_attack_target, None);
    assert_eq!(foreign.armament.weapon.as_ref().unwrap().ammo, Some(4));
    assert_eq!(foreign.weapon_discharge_marker().sequence, 0);
}

fn moving_world() -> (GameLogic, ObjectId) {
    let mut logic = GameLogic::new();
    // C++ loads Locomotor and Object INI before NewGame: the aircraft authors
    // an AIUpdateInterface and an AIR Locomotor, or no move order reaches it.
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor DecisionMoveFlight\n Surfaces = AIR\n Speed = 60\n Acceleration = 100\n Braking = 100\n TurnRate = 180\n Lift = 300\n Appearance = HOVER\n PreferredHeight = 50\n AllowAirborneMotiveForce = Yes\nEnd\n",
        )
        .expect("authored locomotor");
    logic
        .admit_locomotor_definitions(locomotors)
        .expect("locomotor admitted before Object content");
    logic
        .admit_object_ini_sources([(
            "decision-move-source.ini".to_string(),
            "Object DecisionMoveSource\n KindOf = VEHICLE AIRCRAFT\n Body = ActiveBody ModuleTag_Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = AIUpdateInterface ModuleTag_AI\n End\n Locomotor = SET_NORMAL DecisionMoveFlight\nEnd\n".to_string(),
        )])
        .expect("authored aircraft admitted before NewGame");
    let source = logic
        .create_object("DecisionMoveSource", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.host_object_mut(source).unwrap().motion.locomotor.locomotor_surfaces =
        crate::game_logic::object::LOCO_SURFACE_AIR;
    (logic, source)
}

#[test]
fn move_command_installs_a_path_in_its_receiving_world() {
    let (mut a, source) = moving_world();
    let (b, foreign_source) = moving_world();
    assert_eq!(source, foreign_source);

    let destination = Vec3::new(50.0, 10.0, 20.0);
    // The thin test entry executes the existing production command dispatch
    // and its real path installation, with no replacement command runner.
    a.apply_ai_command_for_test(AICommand::MoveTo {
        object_id: source,
        position: destination,
    });
    // aiMoveTo queues the search; Pathfinder::processPathfindQueue installs it
    // (its first pass may only calculate the zones and skip the queue).
    for _ in 0..2 {
        a.process_pathfind_queue().unwrap();
    }
    let unit = a.host_object(source).unwrap();
    assert_eq!(unit.ai_state(), AIState::Moving);
    // AIInternalMoveToState::onEnter runs Pathfinder::adjustDestination
    // (AIStates.cpp:1640) before requestPath, so the installed goal is the
    // cell-aligned in-map spot nearest the order; computeQuickPath then
    // builds the aircraft path to exactly that requested destination.
    let installed = unit
        .motion.navigation.requested_destination
        .expect("requestPath stores m_requestedDestination");
    assert!(
        (installed - destination).truncate().length() < 25.0,
        "adjusted goal stays at the commanded spot: {installed:?} vs {destination:?}"
    );
    assert_eq!(unit.motion.navigation.path_goal_position, Some(installed));
    assert_eq!(unit.movement.path.last(), Some(&installed));

    let foreign = b.host_object(foreign_source).unwrap();
    assert_eq!(foreign.ai_state(), AIState::Idle);
    assert!(foreign.movement.path.is_empty());
    assert_eq!(foreign.motion.navigation.path_goal_position, None);
}
#[test]
fn exact_path_face_and_waypoint_change_only_the_receiving_actor() {
    let (mut a, source) = moving_world();
    let (b, foreign_source) = moving_world();
    assert_eq!(source, foreign_source);

    let destination = Vec3::new(50.0, 10.0, 20.0);
    assert!(a.assign_unit_path_exact(source, destination, &[destination]));
    assert_eq!(a.host_object(source).unwrap().ai_state(), AIState::Moving);

    assert!(a.private_face_position(source, Vec3::new(-20.0, 0.0, 0.0)));
    assert_eq!(
        a.host_object(source).unwrap().ai_state(),
        AIState::FacingPosition
    );

    assert!(a.append_unit_waypoint(source, Vec3::new(70.0, 10.0, 30.0)));
    assert_eq!(a.host_object(source).unwrap().ai_state(), AIState::Moving);

    assert_eq!(
        b.host_object(foreign_source).unwrap().ai_state(),
        AIState::Idle
    );
    assert!(
        b.host_object(foreign_source)
            .unwrap()
            .movement
            .path
            .is_empty()
    );
}
