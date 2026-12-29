use super::*;
use crate::game_logic::{
    BuildingData, BuildingType, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
};
use glam::Vec3;

#[test]
fn garrisoned_building_recurses_to_occupant_fire() {
    let mut logic = GameLogic::new();
    let mut bt = ThingTemplate::new("CivBunker");
    bt.add_kind_of(KindOf::Structure);
    bt.add_kind_of(KindOf::Immobile);
    let bid = ObjectId(4001);
    logic.objects.insert(bid, {
        let mut o = Object::new(bt, bid, Team::USA);
        o.set_position(Vec3::ZERO);
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.garrisoned_units = vec![ObjectId(4002)];
        bd.garrison_fire_points = vec![Vec3::new(70.0, 0.0, 0.0)];
        bd.garrison_point_occupant = vec![Some(ObjectId(4002))];
        o.work.building_data = Some(Box::new(bd));
        o
    });
    let mut rt = ThingTemplate::new("AmericaRanger");
    rt.add_kind_of(KindOf::Infantry);
    rt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4002), {
        let mut o = Object::new(rt, ObjectId(4002), Team::USA);
        o.set_position(Vec3::ZERO);
        o.transit.contained_by = Some(bid);
        o.movement.max_speed = 10.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 40.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("GlaRebel");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4003), {
        let mut o = Object::new(vt, ObjectId(4003), Team::GLA);
        o.set_position(Vec3::new(100.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_use_weapon_against_target(
            bid,
            Some(ObjectId(4003)),
            None,
            AbleToAttackType::NewTarget,
        ),
        CanAttackResult::Possible,
            "garrisoned bunker with no own weapon must inherit occupant FIREPOINT shot"
    );
}

#[test]
fn contained_infantry_oor_is_invalid_shot_not_after_moving() {
    let mut logic = GameLogic::new();
    let mut rt = ThingTemplate::new("GarrRangerOor");
    rt.add_kind_of(KindOf::Infantry);
    rt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4010), {
        let mut o = Object::new(rt, ObjectId(4010), Team::USA);
        o.set_position(Vec3::ZERO);
        o.transit.contained_by = Some(ObjectId(4099));
        o.movement.max_speed = 10.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 30.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("GarrVicOor");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4011), {
        let mut o = Object::new(vt, ObjectId(4011), Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_use_weapon_against_target(
            ObjectId(4010),
            Some(ObjectId(4011)),
            None,
            AbleToAttackType::NewTarget,
        ),
        CanAttackResult::InvalidShot,
            "contained infantry cannot show walk-there cursor"
    );
}

#[test]
fn pitch_limited_weapon_is_invalid_shot() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PitchLimitedVehicle");
    at.add_kind_of(KindOf::Vehicle);
    logic.objects.insert(ObjectId(4020), {
        let mut o = Object::new(at, ObjectId(4020), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_slot_stats_and_fields(
            &mut o,
            [
                Some(Weapon {
                    range: 200.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                }),
                None,
                None,
            ],
            [&["MinTargetPitch = -15", "MaxTargetPitch = 15"], &[], &[]],
        );
        o
    });
    let mut vt = ThingTemplate::new("HighInf");
    vt.add_kind_of(KindOf::Infantry);
    vt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4021), {
        let mut o = Object::new(vt, ObjectId(4021), Team::GLA);
        o.set_position(Vec3::new(10.0, 50.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_use_weapon_against_target(
            ObjectId(4020),
            Some(ObjectId(4021)),
            None,
            AbleToAttackType::NewTarget,
        ),
        CanAttackResult::InvalidShot,
            "pitch-limited tank gun must reject a steep loft"
    );
}

#[test]
fn stinger_site_falls_through_to_hive_slaves() {
    // C++ WeaponSet::getAbleToUseWeaponAgainstTarget: a weaponless
    // SPAWNS_ARE_THE_WEAPONS site asks its live SpawnBehavior slaves.
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "StingerSite.ini".into(),
                "Object FixtureStingerSite\n KindOf = STRUCTURE IMMOBILE SPAWNS_ARE_THE_WEAPONS\n Body = ActiveBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = DefaultProductionExitUpdate Exit\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = FixtureStingerSoldier\n End\nEnd\n\
                 Object FixtureStingerSoldier\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
                 Object FixtureStingerVictim\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "Site", true));
    logic.add_player(crate::game_logic::Player::new(
        2,
        Team::USA,
        "Victim",
        false,
    ));
    for (player, other) in [(1, 2), (2, 1)] {
        logic.get_player_mut(player).unwrap().set_map_relationship(
            other,
            game_engine::common::game_common::Relationship::Enemies,
        );
    }
    let site = logic
        .create_object_for_player("FixtureStingerSite", 1, Vec3::ZERO)
        .unwrap();
    let victim = logic
        .create_object_for_player("FixtureStingerVictim", 2, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    logic.timing.frame = 1;
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    let slaves = logic
        .host_object(site)
        .unwrap()
        .life.spawn_behavior
        .child_births();
    assert_eq!(slaves.len(), 1, "the site spawned its slave");
    crate::fixture_content::arm_with_stats(
        logic.objects.get_mut(&slaves[0].0).unwrap(),
        Weapon {
            range: 200.0,
            damage: 10.0,
            ..Default::default()
        },
    );
    assert_eq!(
        logic.get_able_to_use_weapon_against_target(
            site,
            Some(victim),
            None,
            AbleToAttackType::NewTarget,
        ),
        CanAttackResult::Possible,
            "immobile SPAWNS_ARE_THE_WEAPONS site must inherit slave POSSIBLE"
    );
}

#[test]
fn get_able_accepts_non_enclosing_firebase_crew() {
    use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AbleAtk");
    at.add_kind_of(KindOf::Infantry);
    at.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4101), {
        let mut o = Object::new(at, ObjectId(4101), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut fb = ThingTemplate::new("AmericaFireBase");
    fb.add_kind_of(KindOf::Structure);
    fb.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(4),
        is_enclosing_container: false,
        ..Default::default()
    };
    let bid = ObjectId(4102);
    logic.objects.insert(bid, {
        let mut o = Object::new(fb, bid, Team::GLA);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 4;
        bd.garrisoned_units = vec![ObjectId(4103)];
        o.work.building_data = Some(Box::new(bd));
        o
    });
    let mut crew = ThingTemplate::new("AbleCrew");
    crew.add_kind_of(KindOf::Infantry);
    crew.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4103), {
        let mut o = Object::new(crew, ObjectId(4103), Team::GLA);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o.set_contained_by_enclosing(Some(bid), false);
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4101),
            ObjectId(4103),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
            "Fire Base crew is non-enclosing and must stay targetable"
    );
}

#[test]
fn get_able_rejects_enclosing_garrison_occupant() {
    use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AbleAtk2");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4111), {
        let mut o = Object::new(at, ObjectId(4111), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut bunker = ThingTemplate::new("CivBunkerAble");
    bunker.add_kind_of(KindOf::Structure);
    bunker.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        is_enclosing_container: true,
        ..Default::default()
    };
    let bid = ObjectId(4112);
    logic.objects.insert(bid, {
        let mut o = Object::new(bunker, bid, Team::GLA);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.garrisoned_units = vec![ObjectId(4113)];
        o.work.building_data = Some(Box::new(bd));
        o
    });
    let mut occ = ThingTemplate::new("AbleOcc");
    occ.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4113), {
        let mut o = Object::new(occ, ObjectId(4113), Team::GLA);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o.set_contained_by_enclosing(Some(bid), true);
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4111),
            ObjectId(4113),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::NotPossible,
            "enclosing garrison occupants stay untargetable"
    );
}
