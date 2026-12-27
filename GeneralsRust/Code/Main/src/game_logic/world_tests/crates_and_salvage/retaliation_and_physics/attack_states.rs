use super::*;

#[test]
fn attack_state_enter_fails_without_legal_weapon() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("NwA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2207);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        // no weapon
        o
    });
    let mut vt = ThingTemplate::new("NwV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2208);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Failure
    );
}

#[test]
fn attack_state_machine_aim_to_fire_when_facing() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1601);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("AsmV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1602);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::AimAtTarget
    );
    // Facing target: one tick should promote Aim → Fire.
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::FireWeapon
    );
}

#[test]
fn attack_state_machine_out_of_range_approaches() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA2");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1603);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("AsmV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1604);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(400.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ApproachTarget
    );
}

#[test]
fn attack_state_machine_success_when_victim_dies() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1605);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AsmV3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1606);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Success);
}

#[test]
fn attack_state_machine_fire_returns_to_aim() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AsmA4");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1607);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.set_attack_substate(AttackSubState::FireWeapon);
        o.set_status_firing_weapon(true);
        o
    });
    let mut vt = ThingTemplate::new("AsmV4");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1608);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(15.0, 0.0, 0.0));
        o
    });
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::AimAtTarget
    );
}

#[test]
fn attack_aim_enter_exit_flags() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AimA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1501);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    assert!(logic.attack_aim_at_target_enter(id));
    assert!(logic.objects[&id].status.is_aiming_weapon);
    logic.attack_aim_at_target_exit(id);
    assert!(!logic.objects[&id].status.is_aiming_weapon);
}

#[test]
fn attack_aim_update_success_when_facing() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AimAtk");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1502);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0); // +X
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AimVic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1503);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0)); // along +X
        o
    });
    let r = logic.attack_aim_at_target_update(aid, vid, 1.0);
    assert_eq!(r, AttackAimResult::Success);
}

#[test]
fn attack_aim_update_continues_while_turning() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AimAtk2");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1504);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0); // +X
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AimVic2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1505);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        // Behind shooter — need ~180° turn; small step keeps Continue.
        o.set_position(Vec3::new(-40.0, 0.0, 0.0));
        o
    });
    let r = logic.attack_aim_at_target_update(aid, vid, 0.05); // ~3°
    assert_eq!(r, AttackAimResult::Continue);
    assert!(logic.objects[&aid].status.is_aiming_weapon);
}

#[test]
fn attack_aim_update_uses_object_edge_only_for_held_shooters() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let fixture = || {
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("AimEdgeAtk");
        at.add_kind_of(KindOf::Infantry);
        let aid = ObjectId(1514);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(Vec3::ZERO);
            o.set_orientation(0.0);
            crate::fixture_content::arm_with_stats(
                &mut o,
                Weapon {
                    range: 200.0,
                    ..Default::default()
                },
            );
            o
        });
        let mut vt = ThingTemplate::new("AimEdgeVic");
        vt.add_kind_of(KindOf::Infantry);
        vt.geometry_info.major_radius = 10.0;
        vt.geometry_info.minor_radius = 10.0;
        let vid = ObjectId(1515);
        logic.objects.insert(vid, Object::new(vt, vid, Team::GLA));
        (logic, aid, vid)
    };

    let (mut logic, aid, vid) = fixture();
    logic.objects.get_mut(&vid).unwrap().set_position(Vec3::new(-500.0, 0.0, 0.0));
    assert_eq!(
        logic.attack_aim_at_target_update(aid, vid, 0.05),
        AttackAimResult::Continue,
        "mobile attackers keep turning and pursuing even when the victim is out of reach",
    );

    let (mut logic, aid, vid) = fixture();
    logic.objects.get_mut(&aid).unwrap().status.disabled_held = true;
    logic.objects.get_mut(&vid).unwrap().set_position(Vec3::new(-500.0, 0.0, 0.0));
    assert_eq!(
        logic.attack_aim_at_target_update(aid, vid, 0.05),
        AttackAimResult::Failure,
    );

    let (mut logic, aid, vid) = fixture();
    let shooter_radius = logic.objects[&aid].geometry_info().bounding_circle_radius();
    let victim_radius = logic.objects[&vid].geometry_info().bounding_circle_radius();
    assert!(victim_radius > 0.0);
    let edge_position = 200.0 + shooter_radius + victim_radius * 0.5;
    logic.objects.get_mut(&vid).unwrap().set_position(Vec3::new(-edge_position, 0.0, 0.0));
    logic.objects.get_mut(&aid).unwrap().status.disabled_held = true;
    let slot = logic.objects[&aid].selected_weapon_slot().unwrap();
    let victim_pos = logic.objects[&vid].get_position();
    assert!(
        logic.objects[&aid].is_within_attack_range_for_slot_with_solo_set(
            slot,
            &logic.objects[&vid],
            &logic.solo_weapon_bonus_set,
        ),
        "the victim edge is inside the weapon range",
    );
    assert!(
        !logic.objects[&aid].is_within_attack_range_pos_for_slot_with_solo_set(
            slot,
            victim_pos,
            &logic.solo_weapon_bonus_set,
        ),
        "the victim center is outside the weapon range",
    );
    assert_eq!(
        logic.attack_aim_at_target_update(aid, vid, 0.05),
        AttackAimResult::Continue,
    );
}

#[test]
fn attack_aim_update_fails_dead_victim() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AimAtk3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1506);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AimVic3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1507);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.status.destroyed = true;
        o
    });
    let r = logic.attack_aim_at_target_update(aid, vid, 1.0);
    assert_eq!(r, AttackAimResult::Failure);
}

#[test]
fn attack_fire_weapon_enter_exit_flags() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("FireA");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(1401);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(logic.objects[&id].status.is_firing_weapon);
    assert_eq!(logic.objects[&id].ai_state(), AIState::Attacking);
    logic.attack_fire_weapon_exit(id);
    assert!(!logic.objects[&id].status.is_firing_weapon);
}

#[test]
fn attack_fire_weapon_enter_reveals_defector_only_when_prefire_is_due() {
    let mut logic = GameLogic::new();
    let id = ObjectId(1401);
    let mut obj = Object::new(ThingTemplate::new("PreFireDefector"), id, Team::USA);
    obj.begin_undetected_defection(100, 50, true);
    logic.objects.insert(id, obj);

    logic.frame = 100;
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(
        logic.objects[&id].is_undetected_defector(),
        "weaponless entry"
    );
    logic.attack_fire_weapon_exit(id);

    let unit = logic.objects.get_mut(&id).unwrap();
    crate::fixture_content::arm_with_stats(unit, crate::game_logic::Weapon::default());
    let weapon = unit.weapon.as_mut().unwrap();
    weapon.frame_clock_active = true;
    weapon.next_fire_frame = 102;
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(
        logic.objects[&id].is_undetected_defector(),
        "shot is two frames away"
    );
    logic.attack_fire_weapon_exit(id);

    logic.frame = 101;
    assert!(logic.attack_fire_weapon_enter(id));
    assert!(
        !logic.objects[&id].is_undetected_defector(),
        "prefire at frame + 1"
    );
}

#[test]
fn attack_fire_weapon_update_fires_in_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireAtk");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1402);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.set_weapons_jammed(true);
        o.begin_undetected_defection(0, 50, true);
        o
    });
    let mut vt = ThingTemplate::new("FireVic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1403);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    logic.frame = 10;
    let r = logic.attack_fire_weapon_update(aid, vid, 10.0 / 30.0);
    assert_eq!(r, AttackFireResult::Failure);
    assert!(logic.objects[&aid].is_undetected_defector());

    logic.frame = 11;
    logic
        .objects
        .get_mut(&aid)
        .unwrap()
        .set_weapons_jammed(false);
    let r = logic.attack_fire_weapon_update(aid, vid, 11.0 / 30.0);
    assert_eq!(r, AttackFireResult::Success);
    assert!(logic.objects[&aid].status.is_firing_weapon);
    assert!(!logic.objects[&aid].is_undetected_defector());
}

#[test]
fn attack_fire_weapon_update_fails_dead_victim() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireAtk2");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1404);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("FireVic2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1405);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.status.destroyed = true;
        o
    });
    let r = logic.attack_fire_weapon_update(aid, vid, 10.0);
    assert_eq!(r, AttackFireResult::Failure);
}

#[test]
fn attack_fire_weapon_update_fails_out_of_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FireAtk3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1406);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 30.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("FireVic3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1407);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(500.0, 0.0, 0.0));
        o
    });
    let r = logic.attack_fire_weapon_update(aid, vid, 10.0);
    assert_eq!(r, AttackFireResult::Failure);
}

#[test]
fn is_within_attack_range_object() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut at = ThingTemplate::new("RngA");
    at.add_kind_of(KindOf::Infantry);
    let mut a = Object::new(at, ObjectId(1301), Team::USA);
    a.set_position(Vec3::ZERO);
    crate::fixture_content::arm_with_stats(
        &mut a,
        crate::game_logic::Weapon {
            range: 50.0,
            min_range: 0.0,
            ..Default::default()
        },
    );
    let mut vt = ThingTemplate::new("RngV");
    vt.add_kind_of(KindOf::Infantry);
    let mut v = Object::new(vt, ObjectId(1302), Team::GLA);
    v.set_position(Vec3::new(40.0, 0.0, 0.0));
    assert!(a.is_within_attack_range(&v));
    v.set_position(Vec3::new(80.0, 0.0, 0.0));
    assert!(!a.is_within_attack_range(&v));
}
