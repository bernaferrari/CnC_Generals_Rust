use super::*;

#[test]
fn garrison_fire_points_switch_with_body_damage() {
    use generals_sim::object::BodyDamageType;
    let t = garrison_template("CivBunker", false, true);
    let mut obj = crate::game_logic::Object::new(t, crate::game_logic::ObjectId(1), Team::USA);
    obj.set_position(Vec3::new(10.0, 0.0, 20.0));
    let mut bd = crate::game_logic::BuildingData::new(crate::game_logic::BuildingType::Bunker);
    bd.garrison_fire_points = vec![Vec3::new(11.0, 0.0, 20.0)];
    bd.garrison_fire_points_damaged = vec![Vec3::new(30.0, 0.0, 20.0)];
    bd.garrison_fire_points_really_damaged = vec![Vec3::new(50.0, 0.0, 20.0)];
    bd.garrison_point_occupant = vec![None];
    obj.work.building_data = Some(Box::new(bd));
    obj.active_body_ledger.body_damage_state = BodyDamageType::Pristine;
    let (_, p0) = garrison_occupant_fire_point(
        &obj,
        crate::game_logic::ObjectId(2),
        Vec3::new(100.0, 0.0, 20.0),
    );
    assert!((p0 - Vec3::new(11.0, 0.0, 20.0)).length() < 0.01);
    obj.active_body_ledger.body_damage_state = BodyDamageType::Damaged;
    let (_, p1) = garrison_occupant_fire_point(
        &obj,
        crate::game_logic::ObjectId(2),
        Vec3::new(100.0, 0.0, 20.0),
    );
    assert!((p1 - Vec3::new(30.0, 0.0, 20.0)).length() < 0.01);
    obj.active_body_ledger.body_damage_state = BodyDamageType::ReallyDamaged;
    let (_, p2) = garrison_occupant_fire_point(
        &obj,
        crate::game_logic::ObjectId(2),
        Vec3::new(100.0, 0.0, 20.0),
    );
    assert!((p2 - Vec3::new(50.0, 0.0, 20.0)).length() < 0.01);
}

#[test]
fn garrison_fire_releases_old_firepoint_before_taking_closer() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    logic
        .definitions.templates
        .insert("GLARebel".into(), infantry_template("GLARebel"));
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let b = logic.host_object_mut(bunker).unwrap();
        let mut bd = crate::game_logic::BuildingData::new(crate::game_logic::BuildingType::Bunker);
        bd.garrison_fire_points = vec![Vec3::new(-20.0, 0.0, 0.0), Vec3::new(20.0, 0.0, 0.0)];
        bd.garrison_point_occupant = vec![None, None];
        bd.garrison_points_initialized = true;
        b.work.building_data = Some(Box::new(bd));
    }
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(ranger).unwrap();
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            damage: 40.0,
            range: 200.0,
            reload_time: 0.1,
            last_fire_time: -10.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(ranger));
    {
        let b = logic.host_object_mut(bunker).unwrap();
        if let Some(bd) = b.work.building_data.as_mut() {
            bd.garrison_point_occupant = vec![Some(ranger), None];
        }
    }
    let _enemy = logic
        .create_object("GLARebel", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    logic.set_current_frame(30);
    logic.try_garrison_fire(ranger);
    let slots = logic
        .host_object(bunker)
        .and_then(|b| b.work.building_data.as_ref())
        .map(|bd| bd.garrison_point_occupant.clone())
        .unwrap_or_default();
    assert_eq!(
        slots,
        vec![None, Some(ranger)],
        "C++ trackTargets frees the old FIREPOINT before taking the closer window: {slots:?}"
    );
}

#[test]
fn garrison_fire_frees_firepoint_when_no_in_range_victim() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let b = logic.host_object_mut(bunker).unwrap();
        let mut bd = crate::game_logic::BuildingData::new(crate::game_logic::BuildingType::Bunker);
        bd.garrison_fire_points = vec![Vec3::new(-8.0, 0.0, 0.0), Vec3::new(8.0, 0.0, 0.0)];
        bd.garrison_point_occupant = vec![None, None];
        bd.garrison_points_initialized = true;
        b.work.building_data = Some(Box::new(bd));
    }
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(ranger).unwrap();
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            damage: 10.0,
            range: 20.0,
            reload_time: 0.1,
            last_fire_time: -10.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(ranger));
    {
        let b = logic.host_object_mut(bunker).unwrap();
        if let Some(bd) = b.work.building_data.as_mut() {
            bd.garrison_point_occupant = vec![Some(ranger), None];
        }
    }
    logic.set_current_frame(30);
    logic.try_garrison_fire(ranger);
    let slots = logic
        .host_object(bunker)
        .and_then(|b| b.work.building_data.as_ref())
        .map(|bd| bd.garrison_point_occupant.clone())
        .unwrap_or_default();
    assert_eq!(
        slots,
        vec![None, None],
        "C++ removeInvalid must free the window when no in-range victim: {slots:?}"
    );
}

#[test]
fn containment_bones_follow_same_id_receiving_worlds_and_garrisoned_art() {
    use crate::assets::pristine_bones::{PristineBoneAssets, PristineBoneSource};

    struct Bones(f32);
    impl PristineBoneAssets for Bones {
        fn pristine_bones_for_draws(
            &self,
            source: &PristineBoneSource<'_>,
            prefix: &str,
            start: i32,
            limit: usize,
        ) -> Result<Vec<glam::Mat4>, String> {
            let draws = source.drawings.native_render_draws(source.condition_bits).unwrap();
            let model = draws.first().unwrap().model_key.to_ascii_lowercase();
            let y = match prefix {
                "FIREPOINT" => {
                    assert_eq!(start, 1);
                    assert_eq!(limit, 40);
                    match model.as_str() {
                        "occupied" => 1.0,
                        "occupieddamaged" => 2.0,
                        "occupiedrubble" => 3.0,
                        // Transport fire still selects the ordinary model.
                        "idle" => 4.0,
                        _ => panic!("unexpected firepoint model {model}"),
                    }
                }
                "ExitStart01" => 5.0,
                "ExitEnd01" => 6.0,
                "ATTACH" => 7.0,
                _ => panic!("unexpected pristine bone {prefix}"),
            };
            Ok(vec![glam::Mat4::from_translation(Vec3::new(self.0, y, 2.0))])
        }
    }

    let origin = Vec3::new(10.0, 5.0, 9.0);
    let fixture = || {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([("containment-bones.ini".into(), r#"
Object BoneTestBunker
 KindOf = STRUCTURE IMMOBILE
 Draw = W3DModelDraw Draw
  DefaultConditionState
   Model = Idle
  End
  ConditionState = GARRISONED
   Model = Occupied
  End
  ConditionState = GARRISONED DAMAGED
   Model = OccupiedDamaged
  End
  ConditionState = GARRISONED REALLYDAMAGED
   Model = OccupiedRubble
  End
 End
 Behavior = GarrisonContain Contain
  ContainMax = 2
  IsEnclosingContainer = Yes
 End
End
Object BoneTestRider
 KindOf = INFANTRY
End
"#.into())]).unwrap();
        let bunker = world.create_object("BoneTestBunker", Team::USA, origin).unwrap();
        let rider = world.create_object("BoneTestRider", Team::USA, origin).unwrap();
        (world, bunker, rider)
    };
    let (mut first, bunker, rider) = fixture();
    let (mut second, peer_bunker, peer_rider) = fixture();
    assert_eq!((bunker, rider), (peer_bunker, peer_rider));

    for (world, offset) in [(&mut first, 11.0), (&mut second, 37.0)] {
        let bones = Bones(offset);
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(&bones),
            ..Default::default()
        };
        world.apply_garrison_contain_on_enter_with_effects(bunker, rider, &mut effects).unwrap();
        let object = world.host_object(bunker).unwrap();
        let point = |z| origin + Vec3::new(offset, 2.0, z);
        let building = object.work.building_data.as_ref().unwrap();
        assert!(building.garrison_points_initialized);
        assert_eq!(building.garrison_fire_points, [point(1.0)]);
        assert_eq!(building.garrison_fire_points_damaged, [point(2.0)]);
        assert_eq!(building.garrison_fire_points_really_damaged, [point(3.0)]);
        assert_eq!(world.transport_passenger_fire_origin(object, 0, Some(&bones)), point(4.0));
        let (start, end, next) =
            world.open_contain_exit_path(object, Default::default(), 2, Some(&bones));
        assert_eq!((start, end, next.saved()), (point(5.0), point(6.0), 2));
        let (start, _) =
            world.special_ability_laser_endpoints_from_bone(bunker, rider, "ATTACH", Some(&bones))
                .unwrap();
        assert_eq!(start, point(7.0));
    }
}

#[test]
fn transport_fire_origin_uses_firepoint_or_hull() {
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.add_kind_of(KindOf::Vehicle).set_health(240.0);
    humvee.model_name = Some("nosuchmodel".into());
    let mut obj = crate::game_logic::Object::new(humvee, crate::game_logic::ObjectId(9), Team::USA);
    obj.set_position(Vec3::new(7.0, 0.0, 3.0));
    let origin = GameLogic::new().transport_passenger_fire_origin(&obj, 0, None);
    assert!(
        (origin - obj.get_position()).length() < 0.01,
        "no FIREPOINT bones → hull center (C++ m_noFirePointsInArt)"
    );
}

#[test]
fn helix_fire_origin_is_hull_plus_eight_not_firepoint() {
    let mut helix = ThingTemplate::new("ChinaVehicleHelix");
    helix
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .set_health(600.0);
    helix.model_name = Some("nosuchmodel".into());
    let mut obj =
        crate::game_logic::Object::new(helix, crate::game_logic::ObjectId(8), Team::China);
    obj.install_helix_transport();
    obj.set_position(Vec3::new(7.0, 10.0, 3.0));
    let origin = GameLogic::new().transport_passenger_fire_origin(&obj, 0, None);
    let expected = obj.get_position() + Vec3::new(0.0, HELIX_OCCUPANT_FIRE_HEIGHT, 0.0);
    assert!(
        (origin - expected).length() < 0.01,
        "HelixContain::redeployOccupants is hull+8 (host Y), not FIREPOINT: {origin:?}"
    );
}

/// Garrison auto-fire must skip undetected stealth (C++ acquire filters).
#[test]
fn garrison_fire_skips_undetected_stealth() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    logic
        .definitions.templates
        .insert("GLARebel".into(), infantry_template("GLARebel"));

    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let rebel = logic
        .create_object("GLARebel", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(ranger).unwrap();
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            damage: 40.0,
            range: 100.0,
            reload_time: 0.1,
            last_fire_time: -10.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(ranger));
    {
        let e = logic.host_object_mut(rebel).unwrap();
        e.set_status_stealthed(true);
        e.set_status_detected(false);
        assert!(e.is_effectively_stealthed());
    }

    let hp_before = logic.host_object(rebel).unwrap().active_body_ledger.health.current;
    logic.set_current_frame(30);
    logic.try_garrison_fire(ranger);
    let hp_after = logic.host_object(rebel).unwrap().active_body_ledger.health.current;
    assert!(
        (hp_after - hp_before).abs() < 0.01,
        "undetected stealth must not be auto-acquired (before={hp_before} after={hp_after})"
    );
    assert_eq!(logic.garrison_fires(), 0);

    {
        let e = logic.host_object_mut(rebel).unwrap();
        e.set_status_detected(true);
        assert!(!e.is_effectively_stealthed());
    }
    logic.try_garrison_fire(ranger);
    let hp_detected = logic.host_object(rebel).unwrap().active_body_ledger.health.current;
    assert!(
        hp_detected < hp_before - 0.01,
        "detected stealth remains a legal acquire"
    );
}

/// Garrison fire uses GARRISONED 133% range, not raw weapon.range.
#[test]
fn garrison_fire_uses_garrisoned_133_range() {
    let mut logic = GameLogic::new();
    logic
        .admit_combat_bonus_ini_sources([
            "GameData\n WeaponBonus = GARRISONED RANGE 133%\nEnd\n",
        ])
        .unwrap();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    logic
        .definitions.templates
        .insert("GLATank".into(), infantry_template("GLATank"));

    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    // 120 units: out of raw 100, inside 100 * 1.33.
    let enemy = logic
        .create_object("GLATank", Team::GLA, Vec3::new(120.0, 0.0, 0.0))
        .unwrap();
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(ranger).unwrap();
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            damage: 25.0,
            range: 100.0,
            reload_time: 0.1,
            last_fire_time: -10.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(ranger));
    logic.apply_garrison_contain_on_enter(bunker, ranger);
    assert!(
        (logic
            .receiving_weapon_bonus_fields_for_slot(logic.host_object(ranger).unwrap(), 0)
            .1
            - 1.33)
            .abs()
            < 0.01,
        "Garrisoned infantry must receive RANGE 133%"
    );

    let hp_before = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    logic.set_current_frame(30);
    logic.try_garrison_fire(ranger);
    let hp_after = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after < hp_before - 0.01,
        "garrisoned 133% range must reach 120 with base 100 (before={hp_before} after={hp_after})"
    );
    assert!(logic.garrison_fires() > 0);
}

/// Helix infantry stay Docked but still get GARRISONED 133% range.
#[test]
fn helix_infantry_fire_uses_garrisoned_133_range() {
    let mut logic = GameLogic::new();
    // The receiving world's GameData owns the GARRISONED multiplier; an
    // empty GameLogic intentionally has no implicit retail bonus rows.
    logic.admit_combat_bonus_ini_sources([
        "GameData\n WeaponBonus = GARRISONED RANGE 133%\nEnd\n"
    ]).unwrap();
    let mut helix = ThingTemplate::new("AuthoredAirCarrier");
    helix
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(600.0);
    helix.transport.contain_module.kind = ContainModuleKind::Transport;
    helix.transport.contain_module.is_helix_contain = true;
    helix.transport.contain_module.slots = Some(3);
    helix.transport.contain_module.passengers_allowed_to_fire = true;
    logic.definitions.templates.insert("AuthoredAirCarrier".into(), helix);
    logic
        .definitions.templates
        .insert("ChinaRedguard".into(), infantry_template("ChinaRedguard"));
    logic
        .definitions.templates
        .insert("UsaRanger".into(), infantry_template("UsaRanger"));

    let heli = logic
        .create_object("AuthoredAirCarrier", Team::China, Vec3::ZERO)
        .unwrap();
    let rider = logic
        .create_object("ChinaRedguard", Team::China, Vec3::ZERO)
        .unwrap();
    assert!(logic.host_object_mut(heli).unwrap().add_occupant(rider));
    GameLogic::set_owned_containment_in_parts(
        &mut logic.objects, &mut logic.partition_manager, &mut logic.roster.ai_groups,
        &mut logic.pathfinding_system, rider, Some(heli), true,
    );
    logic.apply_helix_contain_on_enter(heli, rider);
    {
        let r = logic.host_object_mut(rider).unwrap();
        assert!(r.is_held_disabled());
        r.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            damage: 20.0,
            range: 100.0,
            reload_time: 0.1,
            last_fire_time: -10.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
        // Docked + contained must not grant the bunker AIState bonus.
        assert!((r.effective_weapon_range(100.0) - 100.0).abs() < 0.01);
    }
    let victim = logic
        .create_object("UsaRanger", Team::USA, Vec3::new(120.0, 0.0, 0.0))
        .unwrap();
    assert!((logic.receiving_weapon_bonus_fields_for_slot(logic.host_object(rider).unwrap(), 0).1 - 1.33).abs() < 0.001);
    let hp_before = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    logic.set_current_frame(30);
    logic
        .try_transport_passenger_fire_with_effects(
            rider,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("transport passenger fire");
    let hp_after = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after < hp_before - 0.01,
        "Helix infantry GARRISONED 133% must reach 120 with base 100 (before={hp_before} after={hp_after})"
    );
}

#[test]
fn garrison_initial_roster_spawns_occupants_on_create() {
    let mut logic = GameLogic::new();
    let mut bunker = garrison_template("RosterBunker", false, true);
    bunker.transport.contain_module.initial_roster.template_name = "AmericaRanger".to_string();
    bunker.transport.contain_module.initial_roster.count = 3;
    logic.definitions.templates.insert("RosterBunker".into(), bunker);
    let mut ranger = ThingTemplate::new("AmericaRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(120.0);
    logic.definitions.templates.insert("AmericaRanger".into(), ranger);

    let bunker_id = logic
        .create_object("RosterBunker", Team::USA, Vec3::ZERO)
        .expect("roster bunker");
    let occupants = logic
        .host_object(bunker_id)
        .map(|o| o.contained_units())
        .unwrap_or_default();
    assert_eq!(
        occupants.len(),
        3,
        "C++ GarrisonContain::onObjectCreated must add InitialRoster count"
    );
    let actual: Vec<_> = logic.host_objects().registered_keys().copied().collect();
    let expected = [
        bunker_id,
        ObjectId(bunker_id.0 + 3),
        ObjectId(bunker_id.0 + 2),
        ObjectId(bunker_id.0 + 1),
    ];
    assert_eq!(actual, expected, "the garrison registers after its payloads");
    for occupant_id in occupants {
        let occupant = logic.host_object(occupant_id).expect("roster occupant");
        assert_eq!(occupant.identity.template_name, "AmericaRanger");
        assert_eq!(occupant.transit.contained_by, Some(bunker_id));
        assert_eq!(occupant.team, Team::USA);
    }
}

#[test]
fn garrison_without_heal_objects_does_not_heal_occupants() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    let mut ranger = ThingTemplate::new("AmericaRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(120.0);
    logic.definitions.templates.insert("AmericaRanger".into(), ranger);
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.active_body_ledger.health.current = 40.0;
        r.active_body_ledger.health.maximum = 120.0;
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
    }
    logic
        .economy.infrastructure.tunnel_network
        .stamp_contained_by_frame(ranger_id, logic.timing.frame);
    logic.timing.frame = logic.timing.frame.saturating_add(1);
    let _ = logic.update_support_states(&[ranger_id], 1.0 / 30.0);
    let after = logic.host_object(ranger_id).unwrap().active_body_ledger.health.current;
    assert!(
        (after - 40.0).abs() < 0.01,
        "HealObjects=No must not regenerate occupants, got {after}"
    );
}
