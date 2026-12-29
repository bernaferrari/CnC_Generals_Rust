use super::*;

#[test]
fn out_of_weapon_range_object_distance() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("OorA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1901);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("OorV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1902);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(!logic.out_of_weapon_range_object(aid, vid));
    logic.set_fixture_object_position(vid, Vec3::new(200.0, 0.0, 0.0));
    assert!(logic.out_of_weapon_range_object(aid, vid));
}

#[test]
fn out_of_weapon_range_leech_bypasses() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("LeeA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1903);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o.armament.firing.leech_range_active_primary = true;
        o
    });
    let mut vt = ThingTemplate::new("LeeV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1904);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o
    });
    assert!(!logic.out_of_weapon_range_object(aid, vid));
}

#[test]
fn want_to_squish_vehicle_vs_infantry() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("SqA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1905);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.motion.collision.crusher_level = 1;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("SqV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1906);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.motion.collision.crushable_level = 0;
        o
    });
    // can_crush_only residual may depend on levels — assert function is callable.
    let _ = logic.want_to_squish_target(aid, vid);
    // Contained victim cannot be squished.
    logic.objects.get_mut(&vid).unwrap().transit.contained_by = Some(ObjectId(1));
    assert!(!logic.want_to_squish_target(aid, vid));
}

#[test]
fn want_to_squish_honors_ally_computer_and_dont_auto_crush() {
    // C++ AIStates.cpp:1140-1166 wantToSquishTarget. hq-mvho2.
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut human = Player::new(0, Team::USA, "Human", true);
    human.is_alive = true;
    let mut cpu = Player::new(1, Team::China, "CPU", false);
    cpu.is_alive = true;
    cpu.alliance_team = 3;
    let mut ally = Player::new(2, Team::USA, "Ally", false);
    ally.is_alive = true;
    ally.alliance_team = 3;
    logic.add_player(human);
    logic.add_player(cpu);
    logic.add_player(ally);

    let spawn = |name: &str, id: u32, team: Team, owner: u32, infantry: bool| {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(if infantry {
            KindOf::Infantry
        } else {
            KindOf::Vehicle
        });
        if name.to_ascii_uppercase().contains("DOZER") {
            t.add_kind_of(KindOf::Dozer);
        }
        let mut o = Object::new(t, ObjectId(id), team);
        o.owner_player_id = Some(owner);
        if infantry {
            o.motion.collision.crushable_level = 0;
        } else {
            o.motion.collision.crusher_level = 1;
            o.turrets.turret_ai.turret_enabled = true;
            crate::fixture_content::arm_with_stats(
                &mut o,
                crate::game_logic::Weapon {
                    range: 50.0,
                    ..Default::default()
                },
            );
        }
        o
    };

    let tank = spawn("CpuTank", 3001, Team::China, 1, false);
    let inf = spawn("EnemyInf", 3002, Team::USA, 0, true);
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    admit_fixture_content(
        &mut logic,
        &[
            FixtureObject::new("AmericaVehicleDozer")
                .kind_of("VEHICLE DOZER DONT_AUTO_CRUSH_INFANTRY")
                .armed("SquishGun"),
            FixtureObject::new("CustomLauncher")
                .kind_of("VEHICLE DONT_AUTO_CRUSH_INFANTRY")
                .armed("SquishGun"),
        ],
        &[FixtureWeapon::new("SquishGun").damage(10.0).range(50.0)],
    );
    let unflagged = spawn("TomahawkVariant", 3007, Team::China, 1, false);
    let human_tank = spawn("HumanTank", 3005, Team::USA, 0, false);
    let ally_inf = spawn("AllyInf", 3006, Team::USA, 2, true);
    logic.objects.insert(tank.id, tank);
    logic.objects.insert(inf.id, inf);
    logic.objects.insert(unflagged.id, unflagged);
    logic.objects.insert(human_tank.id, human_tank);
    logic.objects.insert(ally_inf.id, ally_inf);
    for name in ["AmericaVehicleDozer", "CustomLauncher"] {
        let id = logic.create_object_for_player(name, 1, glam::Vec3::ZERO).unwrap();
        let vehicle = logic.objects.get_mut(&id).unwrap();
        vehicle.motion.collision.crusher_level = 1;
        vehicle.turrets.turret_ai.turret_enabled = true;
        assert!(vehicle.is_weapon_slot_on_turret(vehicle.armament.selected_slot().unwrap()));
        assert!(!logic.want_to_squish_target(id, ObjectId(3002)));
    }

    assert!(
        logic.want_to_squish_target(ObjectId(3001), ObjectId(3002)),
        "computer turreted tank may chase-squish enemy infantry"
    );
    assert!(!logic.want_to_squish_target(ObjectId(3005), ObjectId(3002)));
    assert!(!logic.want_to_squish_target(ObjectId(3001), ObjectId(3006)));
    assert!(logic.want_to_squish_target(ObjectId(3007), ObjectId(3002)));

    // The pursuit exception is distinct from wantToSquishTarget (AIStates.cpp:2350).
    assert!(logic.should_chase_attack_target(ObjectId(3001), ObjectId(3002)));
    assert!(!logic.should_chase_attack_target(ObjectId(3005), ObjectId(3006)));
    let mut data = logic.definitions.map_definitions.ai_definitions.data().clone();
    data.ai_crushes_infantry = false;
    logic.set_ai_definition_base(data);
    assert!(!logic.want_to_squish_target(ObjectId(3001), ObjectId(3002)));
    assert!(!logic.should_chase_attack_target(ObjectId(3001), ObjectId(3002)));
}

#[test]
fn attack_state_machine_oor_chases_fleeing_victim() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("ChaseA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1801);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.movement.max_speed = 20.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 30.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("ChaseV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1802);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        // Far out of range, fleeing +X.
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o.set_orientation(0.0);
        o.movement.velocity = Vec3::new(8.0, 0.0, 0.0); // speed 8 < 20, > 2
        o
    });
    let attacker = logic.objects.get_mut(&aid).unwrap();
    attacker.turrets.turret_ai.turret_enabled = true;
    attacker.turrets.turret_runtime.controlled_weapon_slots = 0b010;
    assert!(!logic.should_chase_attack_target(aid, vid));
    logic.objects.get_mut(&aid).unwrap().turrets.turret_runtime.controlled_weapon_slots = 0b001;
    logic.objects.get_mut(&vid).unwrap().movement.velocity.x = -8.0;
    assert!(!logic.should_chase_attack_target(aid, vid));
    logic.objects.get_mut(&vid).unwrap().movement.velocity.x = 8.0;
    assert!(logic.should_chase_attack_target(aid, vid));
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    let r = logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ChaseTarget
    );
}

#[test]
fn attack_state_machine_oor_approaches_stationary_victim() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AppA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1803);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.movement.max_speed = 10.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AppV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1804);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        // Stationary — can_pursue false.
        o.movement.velocity = Vec3::ZERO;
        o
    });
    assert!(!logic.should_chase_attack_target(aid, vid));
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    let r = logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ApproachTarget
    );

    // AIStates.cpp:2414-2428 checks for a moved target every ten frames.
    // Keep an existing route so the empty-path override cannot mask a stale timer.
    logic.scenario.map_load.map_loaded = true;
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.motion.navigation.waiting_for_path = false;
    unit.set_approach_timestamp(100);
    unit.set_prev_victim_pos(Some(Vec3::new(200.0, 0.0, 0.0)));
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::new(170.0, 0.0, 0.0)]);
    logic.set_fixture_object_position(vid, Vec3::new(200.0, 0.0, 150.0));
    for frame in 101..=110 {
        logic.timing.frame = frame;
        logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
        assert_eq!(logic.pathfinding_system.pending_path_count(), usize::from(frame == 110));
    }
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(logic.objects[&vid].get_position()));
}

#[test]
fn attack_chase_drops_when_victim_stops_fleeing() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("DropA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1805);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.turrets.turret_ai.turret_enabled = true;
        o.movement.max_speed = 20.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                ..Default::default()
            },
        );
        o.set_attack_substate(AttackSubState::ChaseTarget);
        o
    });
    let mut vt = ThingTemplate::new("DropV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1806);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o.movement.velocity = Vec3::ZERO; // stopped
        o
    });
    logic.scenario.map_load.map_loaded = true;
    logic.timing.frame = 1;
    let r = logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ApproachTarget
    );
    let unit = &logic.objects[&aid];
    assert!(unit.motion.navigation.is_attack_path);
    assert_eq!(unit.motion.navigation.requested_victim_id, Some(vid));
    assert_eq!(logic.pathfinding_system.pending_path_count(), 1);
}

fn moving_pursuit_fixture() -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId, f32) {
    use crate::game_logic::{AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let aid = ObjectId(1813);
    let vid = ObjectId(1814);
    let mut template = ThingTemplate::new("Pursuer");
    template.add_kind_of(KindOf::Vehicle);
    template.add_kind_of(KindOf::AttackNeedsLineOfSight);
    let mut attacker = Object::new(template, aid, Team::USA);
    attacker.set_position(Vec3::ZERO);
    attacker.motion.locomotor.cur_locomotor_name = Some("GattlingTankLocomotor".into());
    attacker.movement.max_speed = 20.0;
    attacker.movement.velocity = Vec3::X * 18.0;
    attacker.turrets.turret_ai.turret_enabled = true;
    attacker.turrets.turret_runtime.controlled_weapon_slots = 1;
    crate::fixture_content::arm_with_stats(
        &mut attacker,
        Weapon {
            damage: 10.0,
            range: 120.0,
            reload_time: 1.0,
            can_target_ground: true,
            ..Default::default()
        },
    );
    attacker.set_attack_substate(AttackSubState::ChaseTarget);
    let mut target_template = ThingTemplate::new("FleeingVehicle");
    target_template.add_kind_of(KindOf::Vehicle);
    let mut target = Object::new(target_template, vid, Team::GLA);
    target.set_position(Vec3::X * 80.0);
    target.set_orientation(0.0);
    target.movement.velocity = Vec3::X * 10.0;
    let radii = attacker.geometry_info().bounding_circle_radius()
        + target.geometry_info().bounding_circle_radius();
    logic.objects.insert(aid, attacker);
    logic.objects.insert(vid, target);

    (logic, aid, vid, radii)
}

#[test]
fn attack_chase_recomputes_only_on_due_movement_or_missing_route() {
    use crate::game_logic::AttackSubState;
    use glam::Vec3;

    let (mut logic, aid, vid, _) = moving_pursuit_fixture();
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.set_attack_substate(AttackSubState::AimAtTarget);
    unit.set_prev_victim_pos(Some(Vec3::X * 190.0));
    unit.set_approach_timestamp(99);
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::X * 190.0]);
    logic.set_fixture_object_position(vid, Vec3::X * 200.0);
    let tick = |logic: &mut GameLogic, frame| {
        logic.timing.frame = frame;
        assert_eq!(
            logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap(),
            AttackMachineResult::Continue
        );
    };
    // Entry must bypass the inherited route's recent timestamp.
    tick(&mut logic, 100);
    assert_eq!(logic.objects[&aid].attack_substate(), AttackSubState::ChaseTarget);
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_target_id, Some(vid));
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 200.0));
    assert_eq!(logic.objects[&aid].approach_timestamp(), 100);
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::X * 200.0]);
    unit.motion.navigation.path_timestamp = 100;
    logic.set_fixture_object_position(vid, Vec3::X * 210.0);
    for frame in 101..110 {
        tick(&mut logic, frame);
        assert_eq!(logic.objects[&aid].approach_timestamp(), 100);
    }
    // A ten-unit displacement at 210 is within the C++ distance/10 tolerance.
    tick(&mut logic, 110);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 110);
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 200.0));
    assert_eq!(logic.objects[&aid].motion.navigation.path_timestamp, 100);
    logic.set_fixture_object_position(vid, Vec3::X * 280.0);
    tick(&mut logic, 119);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 110);
    tick(&mut logic, 120);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 120);
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 280.0));

    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.movement.path.clear();
    unit.motion.navigation.waiting_for_path = true;
    tick(&mut logic, 121);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 120);
    logic.objects.get_mut(&aid).unwrap().motion.navigation.waiting_for_path = false;
    tick(&mut logic, 122);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 122);
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.motion.navigation.waiting_for_path = true;
    unit.motion.blocking.is_blocked_and_stuck = true;
    tick(&mut logic, 123);
    assert_eq!(logic.objects[&aid].attack_substate(), AttackSubState::ApproachTarget);
}

#[test]
fn attack_chase_retarget_and_stealth_bypass_recompute_delay() {
    use crate::game_logic::{AttackSubState, ObjectId};
    use glam::Vec3;

    let (mut logic, aid, vid, _) = moving_pursuit_fixture();
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.targeting.target = Some(ObjectId(999));
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::X * 300.0]);
    unit.set_prev_victim_pos(Some(Vec3::X * 300.0));
    unit.set_approach_timestamp(10);
    logic.set_fixture_object_position(vid, Vec3::X * 200.0);
    logic.timing.frame = 11;
    logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    assert_eq!(logic.objects[&aid].turrets.turret_ai.turret_target_id, Some(vid));
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 200.0));
    assert_eq!(logic.objects[&aid].approach_timestamp(), 11);

    logic.objects.get_mut(&aid).unwrap().motion.navigation.waiting_for_path = true;
    logic.objects.get_mut(&vid).unwrap().status.stealthed = true;
    logic.timing.frame = 12;
    let result = logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    // A rejected target exits the machine in the outer tick. Otherwise the
    // pursuit state itself must leave without waiting for another path check.
    assert!(result == AttackMachineResult::Failure
        || logic.objects[&aid].attack_substate() != AttackSubState::ChaseTarget);
}

#[test]
fn attack_view_respects_vehicle_sight_requirement() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    let (mut logic, direct, victim, _) = moving_pursuit_fixture();
    let indirect = ObjectId(1815);
    let mut template = ThingTemplate::new("IndirectVehicle");
    template.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(template, indirect, Team::USA);
    unit.set_position(logic.objects[&direct].get_position());
    logic.objects.insert(indirect, unit);
    let wall = logic.pathfinding_system.grid.world_to_grid(Vec3::X * 40.0);
    logic.set_pathfinding_static_block(wall.x, wall.y, true);
    let target = logic.objects[&victim].get_position();
    assert!(logic.attack_view_blocked(direct, Some(victim), target));
    assert!(!logic.attack_view_blocked(indirect, Some(victim), target));

    use crate::game_logic::AttackSubState;
    let unit = logic.objects.get_mut(&direct).unwrap();
    unit.set_attack_substate(AttackSubState::ApproachTarget);
    logic.engage_step(direct, victim, 10.0, &mut Default::default()).unwrap();
    assert_ne!(logic.objects[&direct].attack_substate(), AttackSubState::AimAtTarget);
}

#[test]
fn attack_chase_tracks_moving_target_through_range_and_cover() {
    use crate::game_logic::AttackSubState;
    use glam::Vec3;
    let (mut logic, aid, vid, radii) = moving_pursuit_fixture();
    let wall = logic.pathfinding_system.grid.world_to_grid(Vec3::X * 40.0);
    logic.set_pathfinding_static_block(wall.x, wall.y, true);
    assert!(logic.attack_view_blocked(aid, Some(vid), Vec3::X * 80.0));
    logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    assert_eq!(logic.objects[&aid].motion.locomotor.desired_speed, 999_999.0);
    assert_eq!(logic.objects[&aid].attack_substate(), AttackSubState::ChaseTarget);
    logic.set_pathfinding_static_block(wall.x, wall.y, false);

    // Weapon.cpp:2241-2287 deducts another quarter cell for the goal test.
    // Only the inner position should be paced at 95% of the victim's speed.
    let edge = generals_sim::weapon::attack_range_with_multiplier(120.0, 1.0) + radii - 1.0;
    for (frame, distance, speed) in [(2, 80.0, 9.5), (3, edge, 10.0), (4, 200.0, 999_999.0)] {
        logic.set_fixture_object_position(vid, Vec3::X * distance);
        logic.timing.frame = frame;
        assert_eq!(
            logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap(),
            AttackMachineResult::Continue
        );
        let unit = &logic.objects[&aid];
        assert_eq!(unit.attack_substate(), AttackSubState::ChaseTarget);
        assert!(unit.status.moving);
        assert_eq!(unit.turrets.turret_ai.turret_target_id, Some(vid));
        assert_eq!(unit.motion.locomotor.desired_speed, speed);
        assert_eq!(unit.movement.velocity, Vec3::X * 18.0);
    }
}

#[test]
fn attack_chase_crush_floors_to_fast_as_possible() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("CrushTank");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1811);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.movement.max_speed = 20.0;
        o.movement.velocity = Vec3::new(18.0, 0.0, 0.0);
        // canPursue requires the current weapon to be on a turret.
        o.turrets.turret_ai.turret_enabled = true;
        o.motion.collision.crusher_level = 1;
        o.motion.locomotor.group_speed_factor = 0.5;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 80.0,
                reload_time: 1.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.restore_ai_state(AIState::Attacking);
        o.set_attack_substate(AttackSubState::ChaseTarget);
        o
    });
    let mut vt = ThingTemplate::new("CrushInf");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1812);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o.set_orientation(0.0);
        o.motion.collision.crushable_level = 0;
        o.motion.collision.has_squish_collide = true;
        o.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
        o
    });
    assert!(logic.objects[&aid].can_crush_or_squish(&logic.objects[&vid], false));
    let r = logic.engage_step(aid, vid, 10.0, &mut Default::default()).unwrap();
    assert_eq!(r, AttackMachineResult::Continue);
    let tank = &logic.objects[&aid];
    assert_eq!(tank.attack_substate(), AttackSubState::ChaseTarget);
    assert!(
        (tank.motion.locomotor.group_speed_factor - 1.0).abs() < 1e-5,
        "canCrushOrSquish must floor to FAST_AS_POSSIBLE, factor={}",
        tank.motion.locomotor.group_speed_factor
    );
    let spd = (tank.movement.velocity.x * tank.movement.velocity.x
        + tank.movement.velocity.z * tank.movement.velocity.z)
        .sqrt();
    assert!(
        spd > 10.0 * 0.95 + 0.1,
        "tank must not pace fleeing infantry at victim*0.95, spd={}",
        spd
    );
}

#[test]
fn choose_best_weapon_prefers_ready_slot() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("CwA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2201);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        // Both slots are authored WeaponSet entries (C++ chooses only among them).
        crate::fixture_content::arm_with_slot_stats(
            &mut o,
            [
                Some(Weapon {
                    damage: 5.0,
                    range: 50.0,
                    reload_time: 1.0,
                    last_fire_time: -10.0,
                    ..Default::default()
                }),
                Some(Weapon {
                    damage: 40.0,
                    range: 50.0,
                    reload_time: 1.0,
                    last_fire_time: -10.0,
                    ..Default::default()
                }),
                None,
            ],
        );
        o
    });
    let mut vt = ThingTemplate::new("CwV");
    vt.add_kind_of(KindOf::Structure);
    let vid = ObjectId(2202);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert!(logic.choose_best_weapon_for_target(aid, Some(vid), 10.0));
    // Prefer secondary vs structure when damage higher (select_combat residual).
    assert_eq!(logic.objects[&aid].armament.firing.active_weapon_slot, 1);
}

#[test]
fn update_combat_temp_lock_waits_instead_of_firing_primary() {
    // LOCKED_TEMPORARILY mid-reload must wait on that slot.
    // PreferMostDamage must not fall through to ready PRIMARY.
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    let mut logic = GameLogic::new();
    for (name, kinds) in [
        ("LockWaitAtk", vec![KindOf::Infantry, KindOf::Attackable]),
        ("LockWaitTgt", vec![KindOf::Infantry, KindOf::Attackable]),
    ] {
        if !logic.definitions.templates.contains_key(name) {
            let mut tmpl = ThingTemplate::new(name);
            tmpl.set_health(200.0);
            for k in kinds {
                tmpl.add_kind_of(k);
            }
            logic.definitions.templates.insert(name.into(), tmpl);
        }
    }
    let atk = logic
        .create_object("LockWaitAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let tgt = logic
        .create_object("LockWaitTgt", Team::GLA, glam::Vec3::new(30.0, 0.0, 0.0))
        .expect("tgt");
    if let Some(o) = logic.objects.get_mut(&atk) {
        crate::fixture_content::arm_with_slot_stats(
            o,
            [
                Some(Weapon {
                    damage: 25.0,
                    range: 200.0,
                    reload_time: 0.0,
                    last_fire_time: -100.0,
                    ..Default::default()
                }),
                Some(Weapon {
                    damage: 80.0,
                    range: 200.0,
                    reload_time: 10.0,
                    last_fire_time: 1.0,
                    ammo: Some(0),
                    clip_size: 1,
                    ..Weapon::default()
                }),
                None,
            ],
        );
        assert!(o.set_weapon_lock(1, WeaponLockType::LockedTemporarily));
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    logic.set_current_frame(30);
    let hp_before = logic.objects[&tgt].active_body_ledger.health.current;
    let primary_last = logic.objects[&atk].armament.weapon.as_ref().unwrap().last_fire_time;
    let secondary_last = logic.objects[&atk]
        .armament.secondary_weapon
        .as_ref()
        .unwrap()
        .last_fire_time;
    let _ = logic.update_combat(&[atk, tgt], LOGIC_FRAME_TIMESTEP);
    assert_eq!(
        logic.objects[&tgt].active_body_ledger.health.current, hp_before,
        "temp-locked reloading SECONDARY must wait, not auto-choose PRIMARY"
    );
    assert_eq!(
        logic.objects[&atk].armament.weapon.as_ref().unwrap().last_fire_time,
        primary_last
    );
    assert_eq!(
        logic.objects[&atk]
            .armament.secondary_weapon
            .as_ref()
            .unwrap()
            .last_fire_time,
        secondary_last
    );
    assert_eq!(
        logic.objects[&atk].armament.firing.weapon_lock_type,
        WeaponLockType::LockedTemporarily
    );
}

#[test]
fn choose_best_and_attack_ground_reset_primary_unless_locked() {
    // Unlocked chooseBest/attack-ground leftover-resets PRIMARY.
    // A leftover PreferMostDamage SECONDARY (Humvee TOW) must not stick.
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, Weapon, WeaponLockType,
    };
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("GroundResetHumvee");
    at.add_kind_of(KindOf::Vehicle);
    at.add_kind_of(KindOf::Attackable);
    at.set_health(200.0);
    let aid = ObjectId(4010);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 150.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.armament.secondary_weapon = Some(Box::new(Weapon {
            damage: 30.0,
            range: 150.0,
            last_fire_time: -10.0,
            ..Weapon::default()
        }));
        o.set_active_weapon_slot(1);
        o
    });
    assert!(logic.choose_best_weapon_for_target(aid, None, 10.0));
    assert_eq!(
        logic.objects[&aid].armament.firing.active_weapon_slot, 0,
        "unlocked chooseBest no-victim leftover-resets PRIMARY"
    );

    logic
        .objects
        .get_mut(&aid)
        .unwrap()
        .set_active_weapon_slot(1);
    assert!(logic.unit_command_attack_ground(aid, glam::Vec3::new(20.0, 0.0, 0.0)));
    assert_eq!(
        logic.objects[&aid].armament.firing.active_weapon_slot, 0,
        "unlocked attack-ground leftover-resets PRIMARY"
    );
    assert_eq!(logic.objects[&aid].ai_state(), AIState::AttackingGround);

    assert!(
        logic
            .objects
            .get_mut(&aid)
            .unwrap()
            .set_weapon_lock(1, WeaponLockType::LockedTemporarily)
    );
    assert!(logic.unit_command_attack_ground(aid, glam::Vec3::new(25.0, 0.0, 0.0)));
    assert_eq!(
        logic.objects[&aid].armament.firing.active_weapon_slot, 1,
        "locked attack-ground keeps the locked slot"
    );
    assert_eq!(logic.objects[&aid].armament.firing.weapon_lock_slot, 1);
}
