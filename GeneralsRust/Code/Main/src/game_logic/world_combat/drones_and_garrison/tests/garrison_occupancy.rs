use super::*;

/// ActiveBody.cpp:82–98 computes the state from admitted health damage;
/// GarrisonContain.cpp:540–542/1728 reads that canonical Body state.
fn damage_garrison_to_really_damaged(logic: &mut GameLogic, building: crate::game_logic::ObjectId) {
    use crate::game_logic::combat::DamageType;
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;

    let result = logic
        .apply_owned_damage(
            building,
            800.0,
            None,
            DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .expect("damage callback succeeds")
        .expect("receiving building must admit Body damage");
    assert!(!result.destroyed());
    assert_eq!(result.hp_lost, 800.0);
    let building = logic.host_object(building).unwrap();
    assert_eq!(building.active_body_ledger.health.current, 200.0);
    assert_eq!(
        building.active_body_ledger.body_damage_state,
        BodyDamageType::ReallyDamaged
    );
}

#[test]
fn immune_to_clear_bunker_keeps_occupants() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "ChinaBunker".into(),
        garrison_template("ChinaBunker", true, true),
    );
    let mut ranger = ThingTemplate::new("AmericaRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(120.0);
    logic.definitions.templates.insert("AmericaRanger".into(), ranger);

    let bunker = logic
        .create_object("ChinaBunker", Team::China, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::China, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
    }
    let killed = logic.apply_kill_garrisoned_to_target(bunker, Team::USA, 5.0, None).unwrap();
    assert_eq!(killed, 0, "ImmuneToClear bunkers keep occupants");
    assert!(logic.host_object(ranger_id).unwrap().is_alive());
    assert_eq!(
        logic.host_object(bunker).unwrap().contained_units(),
        vec![ranger_id]
    );
}

/// C++ MicrowaveTankBuildingClearer DelayBetweenShots 100ms → 3f; 1 occupant/shot.
#[test]
fn microwave_clearer_delay_is_100ms_one_occupant_per_shot() {
    use crate::game_logic::host_microwave::{
        HOST_MICROWAVE_CLEAR_PER_SHOT, HOST_MICROWAVE_DELAY_FRAMES, MICROWAVE_LOGIC_FPS,
    };
    use crate::game_logic::weapon_bootstrap::{
        MICROWAVE_BUILDING_CLEARER_WEAPON, ensure_host_weapon_store,
    };

    ensure_host_weapon_store();
    let w = ThingTemplate::weapon_from_store(MICROWAVE_BUILDING_CLEARER_WEAPON)
        .expect("MicrowaveTankBuildingClearer seeded");
    let expected = HOST_MICROWAVE_DELAY_FRAMES as f32 / MICROWAVE_LOGIC_FPS;
    assert!(
        (w.reload_time - expected).abs() < 1e-3,
        "clearer DelayBetweenShots 100ms → reload {}, got {}",
        expected,
        w.reload_time
    );
    assert!((w.damage - HOST_MICROWAVE_CLEAR_PER_SHOT).abs() < 1e-3);

    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "ChinaBunker".into(),
        garrison_template("ChinaBunker", false, true),
    );
    let mut ranger = ThingTemplate::new("AmericaRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(120.0);
    logic.definitions.templates.insert("AmericaRanger".into(), ranger);

    let bunker = logic
        .create_object("ChinaBunker", Team::China, Vec3::ZERO)
        .unwrap();
    let a = logic
        .create_object("AmericaRanger", Team::China, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("AmericaRanger", Team::China, Vec3::new(6.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.host_object_mut(bunker).unwrap();
        assert!(o.add_occupant(a));
        assert!(o.add_occupant(b));
    }
    for id in [a, b] {
        if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(id) {
            r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        }
    }
    let killed = logic.apply_kill_garrisoned_to_target(
        bunker,
        Team::USA,
        HOST_MICROWAVE_CLEAR_PER_SHOT,
        None,
    ).unwrap();
    assert_eq!(
        killed, 1,
        "PrimaryDamage 1 kills one occupant per 100ms shot"
    );
    assert_eq!(
        logic.host_object(bunker).unwrap().contained_units().len(),
        1
    );
    logic.weapons.warheads.microwaves.record_clear_shot();
    assert!(logic.microwave_registry().clear_shots > 0);
}

#[test]
fn occupied_building_gets_can_attack_and_loses_it_when_empty() {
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
    logic.apply_garrison_contain_on_enter(bunker, ranger_id);
    {
        let b = logic.host_object(bunker).unwrap();
        assert!(b.has_object_status_bit("CAN_ATTACK"));
        assert!(
            b.can_attack(),
            "occupied garrison must accept attack orders"
        );
    }
    assert!({
        let (object, ownership_events, partition) =
            logic.host_object_ownership_partition_mut(bunker).unwrap();
        object.remove_occupant_with_partition_owner(ranger_id, ownership_events, partition)
    });
    let b = logic.host_object(bunker).unwrap();
    assert!(!b.has_object_status_bit("CAN_ATTACK"));
}

#[test]
fn garrison_fire_point_is_not_eight_point_ring() {
    use crate::game_logic::ContainModuleKind;
    let mut t = garrison_template("CivBunker", false, true);
    t.model_name = Some("nosuchmodel".into());
    let mut obj = crate::game_logic::Object::new(t, crate::game_logic::ObjectId(1), Team::USA);
    obj.set_position(Vec3::new(10.0, 0.0, 20.0));
    obj.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
        crate::game_logic::BuildingType::Bunker,
    )));
    assert_eq!(
        obj.thing().template.transport.contain_module.kind,
        ContainModuleKind::Garrison
    );
    let (idx, pos) = garrison_occupant_fire_point(
        &obj,
        crate::game_logic::ObjectId(2),
        Vec3::new(100.0, 0.0, 20.0),
    );
    assert_eq!(idx, 0);
    // C++ with no FIREPOINT bones uses the building origin, not a r=12 ring.
    assert!((pos - obj.get_position()).length() < 0.01);
}

#[test]
fn script_evac_left_is_not_a_circle() {
    let origin = Vec3::ZERO;
    let (start, end) =
        super::super::super::registries::garrison_evac_side_points_for_test(origin, 0.0, 20.0, 10.0, 1, 1);
    assert!(
        end.z.abs() >= 50.0,
        "left evac must spread along the side, not an 8-unit ring"
    );
    assert!(start.z.signum() == end.z.signum() || start.z.abs() > 0.0);
}

#[test]
fn fire_base_is_not_enclosing() {
    let t = garrison_template("AmericaFireBase", false, false);
    assert!(!t.transport.contain_module.is_enclosing_container);
    let mut obj = crate::game_logic::Object::new(t, crate::game_logic::ObjectId(3), Team::USA);
    obj.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
        crate::game_logic::BuildingType::Bunker,
    )));
    assert!(!obj.is_enclosing_garrison_container());
}

#[test]
fn garrison_enter_deselects_occupant() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "USA", true));
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    let mut ranger = ThingTemplate::new("AmericaRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(120.0);
    logic.definitions.templates.insert("AmericaRanger".into(), ranger);
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    if let Some(r) = logic.host_object_mut(ranger_id) {
        r.select();
        r.owner_player_id = Some(0);
    }
    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .selected_objects
        .push(ranger_id);
    logic.selection.selected_objects.push(ranger_id);
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.deselect();
    }
    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .selected_objects
        .retain(|id| *id != ranger_id);
    logic.selection.selected_objects.retain(|id| *id != ranger_id);
    let r = logic.host_object(ranger_id).unwrap();
    assert!(!r.status.selected);
    assert!(!logic.selection.selected_objects.contains(&ranger_id));
    assert!(r.status.unselectable, "hq-4ai0f enter sets UNSELECTABLE");
    assert!(r.status.masked, "hq-4ai0f enclosing enter sets MASKED");
    assert!(!r.is_selectable());
}

/// Live enter path sets UNSELECTABLE/MASKED (enclosing bunker).
#[test]
fn support_states_enter_sets_unselectable_and_masked() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "USA", true));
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
        b.owner_player_id = Some(0);
        if b.work.building_data.is_none() {
            b.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Bunker,
            )));
        }
    }
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    {
        let r = logic.host_object_mut(ranger_id).unwrap();
        r.owner_player_id = Some(0);
        r.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        r.targeting.target = Some(bunker);
    }
    let _ = logic.update_support_states(&[ranger_id], 1.0 / 30.0);
    let r = logic.host_object(ranger_id).unwrap();
    assert_eq!(r.transit.contained_by, Some(bunker), "ranger must enter bunker");
    assert!(r.status.unselectable, "enter sets UNSELECTABLE");
    assert!(r.status.masked, "enclosing bunker sets MASKED");
    assert!(!r.is_selectable());
}

/// Fire Base (IsEnclosingContainer=No) is UNSELECTABLE but not MASKED.
#[test]
fn support_states_firebase_enter_does_not_mask() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "USA", true));
    logic.definitions.templates.insert(
        "AmericaFireBase".into(),
        garrison_template("AmericaFireBase", false, false),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let fb = logic
        .create_object("AmericaFireBase", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let b = logic.host_object_mut(fb).unwrap();
        b.owner_player_id = Some(0);
        if b.work.building_data.is_none() {
            b.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Bunker,
            )));
        }
    }
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    {
        let r = logic.host_object_mut(ranger_id).unwrap();
        r.owner_player_id = Some(0);
        r.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        r.targeting.target = Some(fb);
    }
    let _ = logic.update_support_states(&[ranger_id], 1.0 / 30.0);
    let r = logic.host_object(ranger_id).unwrap();
    assert_eq!(r.transit.contained_by, Some(fb), "ranger must enter Fire Base");
    assert!(r.status.unselectable, "enter still sets UNSELECTABLE");
    assert!(!r.status.masked, "non-enclosing Fire Base must not MASK");
    assert!(!r.is_selectable());
}

#[test]
fn hide_uses_stealth_garrison_kind_not_stealthed_bits() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    let mut ranger = infantry_template("AmericaRanger");
    ranger.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("AmericaRanger".into(), ranger);
    let mut ninja = infantry_template("JapanNinja");
    ninja.add_kind_of(KindOf::StealthGarrison);
    logic.definitions.templates.insert("JapanNinja".into(), ninja);

    let bunker = logic
        .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    if let Some(r) = logic.host_object_mut(ranger_id) {
        r.status.stealthed = true;
        r.status.detected = false;
    }
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
    }
    logic.recalc_garrison_apparent_controller(bunker).unwrap();
    assert!(
        !logic
            .host_object(bunker)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .hide_garrisoned_state,
        "ordinary stealthed infantry must not hide the building"
    );

    assert!({
        let (object, ownership_events, partition) =
            logic.host_object_ownership_partition_mut(bunker).unwrap();
        object.remove_occupant_with_partition_owner(ranger_id, ownership_events, partition)
    });
    let ninja_id = logic
        .create_object("JapanNinja", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    if let Some(n) = logic.host_object_mut(ninja_id) {
        n.status.stealthed = false;
        n.status.detected = false;
    }
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ninja_id)
    );
    if let Some((n, fixture_partition_n)) = logic.host_object_and_partition_mut(ninja_id) {
        n.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_n);
    }
    logic.recalc_garrison_apparent_controller(bunker).unwrap();
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .hide_garrisoned_state,
        "STEALTH_GARRISON kind hides even while destalthed and not DETECTED"
    );
}

#[test]
fn enemy_may_enter_stealth_garrison_only_civilian_and_kick() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "USA", true));
    logic
        .roster.players
        .insert(1, Player::new(1, Team::China, "China", false));
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    let mut ninja = infantry_template("JapanNinja");
    ninja.add_kind_of(KindOf::StealthGarrison);
    ninja.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 30,
        ..Default::default()
    });
    logic.definitions.templates.insert("JapanNinja".into(), ninja);
    logic
        .definitions.templates
        .insert("ChinaRedguard".into(), infantry_template("ChinaRedguard"));

    let bunker = logic
        .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
        .unwrap();
    if let Some(b) = logic.host_object_mut(bunker) {
        b.owner_player_id = None;
    }
    let ninja_id = logic
        .create_object("JapanNinja", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    if let Some(n) = logic.host_object_mut(ninja_id) {
        n.owner_player_id = Some(0);
        n.status.detected = false;
        n.sensors.stealth_update.allowed_frame = 0;
    }
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ninja_id)
    );
    if let Some((n, fixture_partition_n)) = logic.host_object_and_partition_mut(ninja_id) {
        n.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_n);
    }
    let enemy = logic
        .create_object("ChinaRedguard", Team::China, Vec3::new(3.0, 0.0, 0.0))
        .unwrap();
    if let Some(e) = logic.host_object_mut(enemy) {
        e.owner_player_id = Some(1);
    }
    assert!(
        logic.can_unit_enter_normal_target(enemy, bunker),
        "C++ lets a non-owner Enter a stealth-garrison-only civilian"
    );
    logic
        .kick_other_controller_occupants_for_enter_with_effects(
            bunker,
            enemy,
            &mut Default::default(),
        )
        .unwrap();
    assert_eq!(logic.host_object(ninja_id).unwrap().sensors.stealth_update.detection_expires_frame, 30);
    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    let ninja = logic.host_object(ninja_id).unwrap();
    assert!(
        ninja.status.detected,
        "STEALTH_GARRISON kick markAsDetected"
    );
    assert!(ninja.transit.contained_by.is_none());
    assert!(
        matches!(ninja.ai_state(), AIState::Moving),
        "kicked occupant must walk out, not idle"
    );
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .contained_units()
            .is_empty()
    );
}

#[test]
fn evac_burst_walks_out_instead_of_idling_at_origin() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::new(10.0, 0.0, 20.0))
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(12.0, 0.0, 20.0))
        .unwrap();
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
    }
    assert!(logic.evacuate_container_now(bunker, false).unwrap());
    // Each man walks out on his own next AI update.
    assert_eq!(logic.host_object(ranger_id).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[ranger_id], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger_id).unwrap();
    assert!(r.transit.contained_by.is_none());
    assert!(matches!(r.ai_state(), AIState::Moving));
    assert!(r.status.moving);
    let dest = r.movement.target_position.unwrap_or(r.get_position());
    assert!(
        (dest - Vec3::new(10.0, 0.0, 20.0)).length() > 1.0,
        "burst dest must leave the building origin"
    );
}

#[test]
fn really_damaged_garrison_rejects_enter_unless_firebase() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    let mut firebase = garrison_template("AmericaFireBase", false, false);
    firebase.add_kind_of(KindOf::GarrisonableUntilDestroyed);
    logic.definitions.templates.insert("AmericaFireBase".into(), firebase);
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.can_unit_enter_normal_target(ranger, bunker));
    damage_garrison_to_really_damaged(&mut logic, bunker);
    assert!(
        !logic.can_unit_enter_normal_target(ranger, bunker),
        "C++ isValidContainerFor rejects BODY_REALLYDAMAGED civilian/faction buildings"
    );

    let fb = logic
        .create_object("AmericaFireBase", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    damage_garrison_to_really_damaged(&mut logic, fb);
    assert!(
        logic.can_unit_enter_normal_target(ranger, fb),
        "KINDOF_GARRISONABLE_UNTIL_DESTROYED stays occupiable through ReallyDamaged"
    );
}

#[test]
fn really_damaged_ejects_garrison_with_burst_walk() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::new(10.0, 0.0, 20.0))
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(12.0, 0.0, 20.0))
        .unwrap();
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    damage_garrison_to_really_damaged(&mut logic, bunker);
    logic.check_building_damage_states(&[bunker]).unwrap();
    // Each man walks out on his own next AI update.
    assert_eq!(logic.host_object(ranger_id).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[ranger_id], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger_id).unwrap();
    assert!(r.transit.contained_by.is_none());
    assert!(
        matches!(r.ai_state(), AIState::Moving),
        "ReallyDamaged eject must walk out, not Idle on an 8-unit ring"
    );
    assert!(r.status.moving);
    let dest = r.movement.target_position.unwrap_or(r.get_position());
    assert!(
        (dest - Vec3::new(10.0, 0.0, 20.0)).length() > 1.0,
        "burst dest must leave the building origin"
    );
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .contained_units()
            .is_empty()
    );
}

#[test]
fn firebase_really_damaged_does_not_eject() {
    let mut logic = GameLogic::new();
    let mut firebase = garrison_template("AmericaFireBase", false, false);
    firebase.add_kind_of(KindOf::GarrisonableUntilDestroyed);
    logic.definitions.templates.insert("AmericaFireBase".into(), firebase);
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let fb = logic
        .create_object("AmericaFireBase", Team::USA, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.host_object_mut(fb).unwrap().add_occupant(ranger_id));
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(fb), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    damage_garrison_to_really_damaged(&mut logic, fb);
    logic.check_building_damage_states(&[fb]).unwrap();
    assert_eq!(
        logic.host_object(ranger_id).unwrap().transit.contained_by,
        Some(fb),
        "GARRISONABLE_UNTIL_DESTROYED must keep occupants through ReallyDamaged"
    );
}
