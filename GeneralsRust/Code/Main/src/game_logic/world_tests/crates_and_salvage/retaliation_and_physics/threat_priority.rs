use super::*;

#[test]
fn apply_attack_priority_set_to_team_members() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("TeamHunt");
    logic.register_attack_priority_set(info);
    for i in 0..3u32 {
        let name = format!("Mem{i}");
        let mut t = ThingTemplate::new(&name);
        t.add_kind_of(KindOf::Infantry);
        let id = ObjectId(2910 + i);
        logic.objects.insert(id, Object::new(t, id, Team::GLA));
    }
    // USA unit should not be touched.
    let mut t = ThingTemplate::new("UsaX");
    t.add_kind_of(KindOf::Infantry);
    logic
        .objects
        .insert(ObjectId(2999), Object::new(t, ObjectId(2999), Team::USA));
    let n = logic.apply_attack_priority_set_to_team(Team::GLA, Some("TeamHunt"));
    assert_eq!(n, 3);
    assert_eq!(
        logic.objects[&ObjectId(2910)]
            .orders.attack_priority_set
            .as_deref(),
        Some("TeamHunt")
    );
    assert!(logic.objects[&ObjectId(2999)].orders.attack_priority_set.is_none());
}

#[test]
fn parse_attitude_token_covers_cpp_names() {
    assert_eq!(GameLogic::parse_attitude_token("sleep"), -2);
    assert_eq!(GameLogic::parse_attitude_token("Passive"), -1);
    assert_eq!(GameLogic::parse_attitude_token("normal"), 0);
    assert_eq!(GameLogic::parse_attitude_token("ALERT"), 1);
    assert_eq!(GameLogic::parse_attitude_token("defensive"), 1);
    assert_eq!(GameLogic::parse_attitude_token("aggressive"), 2);
}

#[test]
fn script_priority_set_applies_to_unit_via_host_api() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("ScriptHunt");
    info.default_priority = 1;
    info.set_priority("PriorityTarget", 80);
    logic.register_attack_priority_set(info);

    let mut at = ThingTemplate::new("ScriptHunter");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2801);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 300.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    // C++ NamedApplyAttackPrioritySet residual via host setter.
    logic.set_unit_attack_priority_set(aid, Some("ScriptHunt"));
    assert_eq!(
        logic.objects[&aid].orders.attack_priority_set.as_deref(),
        Some("ScriptHunt")
    );

    let mut lt = ThingTemplate::new("Filler");
    lt.add_kind_of(KindOf::Infantry);
    lt.add_kind_of(KindOf::Attackable);
    let lid = ObjectId(2802);
    logic.objects.insert(lid, {
        let mut o = Object::new(lt, lid, Team::GLA);
        o.set_position(Vec3::new(30.0, 0.0, 0.0));
        o
    });
    let mut ht = ThingTemplate::new("PriorityTarget");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    let hid = ObjectId(2803);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.set_position(Vec3::new(100.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.find_closest_enemy(aid, 400.0, find_enemy_flags::CAN_ATTACK),
        Some(hid)
    );
    // Clear set → closest wins.
    logic.set_unit_attack_priority_set(aid, None);
    assert_eq!(
        logic.find_closest_enemy(aid, 400.0, find_enemy_flags::CAN_ATTACK),
        Some(lid)
    );
}

#[test]
fn set_default_and_kind_priority() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::thing::thing_factory::get_thing_factory;

    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "attack_priority_fixture.ini".to_owned(),
        "Object TankX\n KindOf = VEHICLE\nEnd\nObject SpecInf\n KindOf = INFANTRY\nEnd\n"
            .to_owned(),
    )])
    .unwrap();
    let factory = content.module_content().compatibility_template_view();
    let mut logic = GameLogic::new();
    logic.with_own_services_mut(|world| {
        *get_thing_factory().unwrap() = Some(factory);
        world
            .with_owned_script_engine(|engine, world| {
                assert!(engine.set_priority_default("KindSet", 2));
                assert!(engine.set_priority_thing("KindSet", "SpecInf", 10));
                assert!(engine.set_priority_kind(
                    "KindSet",
                    generals_sim::kind_of::classic::KindOf::Vehicle,
                    40,
                ));
                let row = engine.shared_attack_info("KindSet").unwrap();
                assert_eq!(row.get_priority_for_template("Unknown"), 2);
                assert_eq!(row.get_priority_for_template("SpecInf"), 10);
                world.publish_attack_priority(row);
            })
            .unwrap();
    });
    let mut vt = ThingTemplate::new("TankX");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(2810);
    let v = Object::new(vt, vid, Team::GLA);
    let pinfo = logic.rules.combat_priorities.get("kindset").unwrap();
    assert_eq!(logic.attack_priority_for_target(pinfo, &v), 40);
}

#[test]
fn attack_priority_info_template_lookup() {
    let mut info = AttackPriorityInfo::named("TestSet");
    info.default_priority = 1;
    info.set_priority("AmericaRanger", 50);
    assert_eq!(info.get_priority_for_template("AmericaRanger"), 50);
    assert_eq!(info.get_priority_for_template("Other"), 1);
    assert_eq!(info.get_priority_for_template("americaranger"), 50);

    info.set_priority("americaranger", -8);
    assert_eq!(info.get_priority_for_template("AmericaRanger"), 50);
    assert_eq!(info.get_priority_for_template("americaranger"), -8);
    assert_eq!(info.get_priority_for_template("AMERICARANGER"), 50);
}

#[test]
fn find_closest_enemy_uses_attack_priority() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("Hunt");
    info.default_priority = 1;
    info.set_priority("HighValue", 100);
    info.set_priority("LowValue", 5);
    logic.register_attack_priority_set(info);

    let mut at = ThingTemplate::new("Hunter");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2701);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        o.orders.attack_priority_set = Some("Hunt".into());
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 500.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    // Low value close
    let mut lt = ThingTemplate::new("LowValue");
    lt.add_kind_of(KindOf::Infantry);
    lt.add_kind_of(KindOf::Attackable);
    let lid = ObjectId(2702);
    logic.objects.insert(lid, {
        let mut o = Object::new(lt, lid, Team::GLA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    // High value farther
    let mut ht = ThingTemplate::new("HighValue");
    ht.add_kind_of(KindOf::Infantry);
    ht.add_kind_of(KindOf::Attackable);
    let hid = ObjectId(2703);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.set_position(Vec3::new(120.0, 0.0, 0.0));
        o
    });
    let found = logic.find_closest_enemy(aid, 400.0, find_enemy_flags::CAN_ATTACK);
    assert_eq!(
        found,
        Some(hid),
        "higher priority should win despite distance"
    );
}

#[test]
fn find_closest_enemy_skips_zero_priority() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut info = AttackPriorityInfo::named("Zero");
    info.default_priority = 0; // never attack default
    info.set_priority("Allowed", 10);
    logic.register_attack_priority_set(info);

    let mut at = ThingTemplate::new("Hunter2");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2704);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        o.orders.attack_priority_set = Some("Zero".into());
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    let mut zt = ThingTemplate::new("Forbidden");
    zt.add_kind_of(KindOf::Infantry);
    zt.add_kind_of(KindOf::Attackable);
    let zid = ObjectId(2705);
    logic.objects.insert(zid, {
        let mut o = Object::new(zt, zid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let mut ok_t = ThingTemplate::new("Allowed");
    ok_t.add_kind_of(KindOf::Infantry);
    ok_t.add_kind_of(KindOf::Attackable);
    let okid = ObjectId(2706);
    logic.objects.insert(okid, {
        let mut o = Object::new(ok_t, okid, Team::GLA);
        o.set_position(Vec3::new(80.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.find_closest_enemy(aid, 200.0, find_enemy_flags::CAN_ATTACK),
        Some(okid)
    );
}

#[test]
fn find_closest_enemy_skips_pure_buildings_by_default() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FceA");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2601);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    // Pure building (no weapon) nearby.
    let mut bt = ThingTemplate::new("FceB");
    bt.add_kind_of(KindOf::Structure);
    bt.add_kind_of(KindOf::Attackable);
    let bid = ObjectId(2602);
    logic.objects.insert(bid, {
        let mut o = Object::new(bt, bid, Team::GLA);
        o.identity.object_type = ObjectType::Building;
        o.set_position(Vec3::new(30.0, 0.0, 0.0));
        o
    });
    // Infantry farther.
    let mut it = ThingTemplate::new("FceI");
    it.add_kind_of(KindOf::Infantry);
    it.add_kind_of(KindOf::Attackable);
    let iid = ObjectId(2603);
    logic.objects.insert(iid, {
        let mut o = Object::new(it, iid, Team::GLA);
        o.set_position(Vec3::new(80.0, 0.0, 0.0));
        o
    });
    let found = logic.find_closest_enemy(aid, 200.0, find_enemy_flags::CAN_ATTACK);
    assert_eq!(found, Some(iid));
    // With ATTACK_BUILDINGS, building wins as closer.
    let found_b = logic.find_closest_enemy(
        aid,
        200.0,
        find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
    );
    assert_eq!(found_b, Some(bid));
}

#[test]
fn find_closest_enemy_within_attack_range_flag() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FceA2");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    let aid = ObjectId(2604);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            },
        );
        o
    });
    let mut et = ThingTemplate::new("FceE2");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(2605);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.set_position(Vec3::new(100.0, 0.0, 0.0)); // outside weapon range
        o
    });
    assert!(
        logic
            .find_closest_enemy(
                aid,
                200.0,
                find_enemy_flags::CAN_ATTACK | find_enemy_flags::WITHIN_ATTACK_RANGE,
            )
            .is_none()
    );
    // Without WITHIN_ATTACK_RANGE, still found (PossibleAfterMoving).
    assert_eq!(
        logic.find_closest_enemy(aid, 200.0, find_enemy_flags::CAN_ATTACK),
        Some(eid)
    );
}

#[test]
fn find_closest_enemy_rejects_unable_attacker() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("FceA3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2606);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::China);
        o.set_position(Vec3::ZERO);
        // no weapon → cannot attack
        o
    });
    let mut et = ThingTemplate::new("FceE3");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(2607);
    logic.objects.insert(eid, {
        let mut o = Object::new(et, eid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .find_closest_enemy(aid, 100.0, find_enemy_flags::CAN_ATTACK)
            .is_none()
    );
}
