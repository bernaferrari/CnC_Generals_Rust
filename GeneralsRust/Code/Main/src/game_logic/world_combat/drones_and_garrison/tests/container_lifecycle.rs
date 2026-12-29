use super::*;

fn garrison_gun_template() -> ThingTemplate {
    let mut t = ThingTemplate::new("GarrisonGun");
    t.set_health(1.0);
    t
}

/// TunnelContain is not garrisonable — occupants do not fire out.
#[test]
fn tunnel_occupants_do_not_garrison_fire() {
    use crate::game_logic::{ContainAdmission, ContainModuleKind, ContainModuleMetadata};
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::GLA, "GLA", true));
    let mut tunnel_t = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tunnel_t.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tunnel_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0);
    tunnel_t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Tunnel,
        slots: Some(10),
        admission: ContainAdmission::InfantryOrVehicle,
        ..ContainModuleMetadata::default()
    };
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tunnel_t);
    logic
        .definitions.templates
        .insert("GLARebel".into(), infantry_template("GLARebel"));
    logic
        .definitions.templates
        .insert("UsaRanger".into(), infantry_template("UsaRanger"));

    let tunnel = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::ZERO)
        .unwrap();
    {
        let t = logic.host_object_mut(tunnel).unwrap();
        t.owner_player_id = Some(0);
        t.install_tunnel_network(10);
    }
    let rebel = logic
        .create_object("GLARebel", Team::GLA, Vec3::ZERO)
        .unwrap();
    {
        let r = logic.host_object_mut(rebel).unwrap();
        r.owner_player_id = Some(0);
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
        r.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        r.targeting.target = Some(tunnel);
    }
    let _ = logic.update_support_states(&[rebel], 1.0 / 30.0);
    let after_enter = logic.host_object(rebel).unwrap();
    assert_eq!(after_enter.transit.contained_by, Some(tunnel));
    assert_eq!(
        after_enter.ai_state(),
        AIState::Docked,
        "TunnelContain must not stamp Garrisoned"
    );

    let enemy = logic
        .create_object("UsaRanger", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let hp_before = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    logic.set_current_frame(30);
    logic.try_garrison_fire(rebel);
    let hp_after = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    assert!(
        (hp_after - hp_before).abs() < 0.01,
        "tunnel occupants must not fire as garrison (before={hp_before} after={hp_after})"
    );
    assert_eq!(logic.garrison_fires(), 0);

    // Defense: even a wrongly stamped Garrisoned occupant stays silent.
    let frame = logic.timing.frame;
    if let Some(r) = logic.host_object_mut(rebel) {
        r.set_ai_state(
            AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.try_garrison_fire(rebel);
    let hp_forced = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    assert!(
        (hp_forced - hp_before).abs() < 0.01,
        "try_garrison_fire must refuse TunnelContain"
    );
}

/// Fire Base (IsEnclosingContainer=No) never creates GarrisonGun.
#[test]
fn firebase_does_not_spawn_garrison_gun() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "AmericaFireBase".into(),
        garrison_template("AmericaFireBase", false, false),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    logic
        .definitions.templates
        .insert("GLARebel".into(), infantry_template("GLARebel"));
    logic
        .definitions.templates
        .insert("GarrisonGun".into(), garrison_gun_template());

    let fb = logic
        .create_object("AmericaFireBase", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let b = logic.host_object_mut(fb).unwrap();
        if b.work.building_data.is_none() {
            b.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Bunker,
            )));
        }
    }
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let enemy = logic
        .create_object("GLARebel", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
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
        r.set_contained_by_with_partition_owner(Some(fb), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.host_object_mut(fb).unwrap().add_occupant(ranger));

    logic.set_current_frame(30);
    logic.try_garrison_fire(ranger);
    assert!(logic.garrison_fires() > 0);
    let guns = logic
        .host_object(fb)
        .and_then(|c| c.work.building_data.as_ref())
        .map(|bd| {
            bd.garrison_guns
                .iter()
                .filter(|g| g.drawable_id.is_some())
                .count()
        })
        .unwrap_or(0);
    assert_eq!(guns, 0, "Fire Base must not spawn GarrisonGun drawables");
    let spawned = logic
        .objects
        .registered_values()
        .filter(|o| o.identity.template_name == "GarrisonGun")
        .count();
    assert_eq!(spawned, 0, "no GarrisonGun object at Fire Base stations");
    let _ = enemy;
}

/// DAMAGE_POISON occupant shots skip window FIRING_A muzzle.
#[test]
fn poison_garrison_shot_skips_muzzle_flash() {
    use crate::game_logic::host_enum_table_residual::MC_BIT_FIRING_A;
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    let mut toxin = infantry_template("GLAToxinRebel");
    toxin.set_primary_weapon_name("ToxinTruckGun");
    logic.definitions.templates.insert("GLAToxinRebel".into(), toxin);
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    logic
        .definitions.templates
        .insert("GarrisonGun".into(), garrison_gun_template());

    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let b = logic.host_object_mut(bunker).unwrap();
        if b.work.building_data.is_none() {
            b.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Bunker,
            )));
        }
    }
    let rebel = logic
        .create_object("GLAToxinRebel", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let enemy = logic
        .create_object("AmericaRanger", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rebel).unwrap();
        crate::fixture_content::arm_with_slot_stats_and_fields(
            r,
            [
                Some(crate::game_logic::Weapon {
                    damage: 20.0,
                    range: 100.0,
                    reload_time: 0.1,
                    last_fire_time: -10.0,
                    projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                    ..crate::game_logic::Weapon::default()
                }),
                None,
                None,
            ],
            [&["DamageType = POISON"], &[], &[]],
        );
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
        r.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.host_object_mut(bunker).unwrap().add_occupant(rebel));

    logic.set_current_frame(30);
    logic.try_garrison_fire(rebel);
    assert!(logic.garrison_fires() > 0);
    let gun_id = logic
        .host_object(bunker)
        .and_then(|c| c.work.building_data.as_ref())
        .and_then(|bd| bd.garrison_guns.iter().find_map(|g| g.drawable_id));
    let Some(gid) = gun_id else {
        panic!("enclosing bunker must still spawn GarrisonGun");
    };
    let bits = logic.host_object(gid).unwrap().model_condition_bits;
    assert_eq!(
        bits & (1u128 << MC_BIT_FIRING_A),
        0,
        "DAMAGE_POISON must not set MODELCONDITION_FIRING_A"
    );
    let _ = enemy;
}

/// GarrisonGun barrels aim at the occupant's victim.
#[test]
fn garrison_gun_aims_at_occupant_target() {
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
    logic
        .definitions.templates
        .insert("GarrisonGun".into(), garrison_gun_template());

    let bunker = logic
        .create_object("CivBunker", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let b = logic.host_object_mut(bunker).unwrap();
        if b.work.building_data.is_none() {
            b.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Bunker,
            )));
        }
    }
    let ranger = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let enemy = logic
        .create_object("GLARebel", Team::GLA, Vec3::new(20.0, 0.0, 10.0))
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

    logic.set_current_frame(30);
    logic.try_garrison_fire(ranger);
    assert!(logic.garrison_fires() > 0);
    let gun_id = logic
        .host_object(bunker)
        .and_then(|c| c.work.building_data.as_ref())
        .and_then(|bd| bd.garrison_guns.iter().find_map(|g| g.drawable_id));
    let Some(gid) = gun_id else {
        panic!("enclosing bunker must spawn GarrisonGun");
    };
    let gun_pos = logic.host_object(gid).unwrap().get_position();
    let enemy_pos = logic.host_object(enemy).unwrap().get_position();
    let expected = (enemy_pos.z - gun_pos.z).atan2(enemy_pos.x - gun_pos.x);
    let got = logic.host_object(gid).unwrap().get_orientation();
    assert!(
        (got - expected).abs() < 0.01,
        "GarrisonGun yaw {got} must face victim {expected} (gun={gun_pos:?} tgt={enemy_pos:?})"
    );
}

#[test]
fn partial_exit_recalcs_hide_garrisoned_state() {
    // C++ GarrisonContain::onRemoving always recals hide.
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let mut ninja = infantry_template("JapanNinja");
    ninja.add_kind_of(KindOf::StealthGarrison);
    logic.definitions.templates.insert("JapanNinja".into(), ninja);

    let bunker = logic
        .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    let ninja_id = logic
        .create_object("JapanNinja", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ninja_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
    }
    if let Some((n, fixture_partition_n)) = logic.host_object_and_partition_mut(ninja_id) {
        n.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_n);
        n.status.detected = false;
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
        "mixed garrison must not hide"
    );

    assert!(logic.unit_command_remove_occupant(bunker, ranger_id).unwrap());
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .hide_garrisoned_state,
        "stealth-only remainder after ranger exit must hide from non-allies"
    );
}

#[test]
fn occupant_death_recalcs_hide_garrisoned_state() {
    let mut logic = GameLogic::new();
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let mut ninja = infantry_template("JapanNinja");
    ninja.add_kind_of(KindOf::StealthGarrison);
    logic.definitions.templates.insert("JapanNinja".into(), ninja);

    let bunker = logic
        .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    let ninja_id = logic
        .create_object("JapanNinja", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ranger_id)
    );
    assert!(
        logic
            .host_object_mut(bunker)
            .unwrap()
            .add_occupant(ninja_id)
    );
    if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(ranger_id) {
        r.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_r);
    }
    if let Some((n, fixture_partition_n)) = logic.host_object_and_partition_mut(ninja_id) {
        n.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_n);
        n.status.detected = false;
    }
    logic.recalc_garrison_apparent_controller(bunker).unwrap();
    let _ = logic.mark_object_for_destruction(ranger_id, None);
    logic.process_destroy_list();
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .hide_garrisoned_state,
        "stealth-only remainder after ranger death must hide"
    );
}

#[test]
fn player_who_entered_pulses_one_frame() {
    // C++ OpenContain::update zeros the mask; BUILDING_ENTERED is not sticky.

    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "PlyrAmerica", true));
    logic.definitions.templates.insert(
        "CivBunker".into(),
        garrison_template("CivBunker", false, true),
    );
    logic
        .definitions.templates
        .insert("AmericaRanger".into(), infantry_template("AmericaRanger"));
    let bunker = logic
        .create_object("CivBunker", Team::Neutral, Vec3::ZERO)
        .unwrap();
    if let Some(b) = logic.host_object_mut(bunker) {
        b.identity.name = "NamedBunker".into();
    }
    let ranger_id = logic
        .create_object("AmericaRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    if let Some(r) = logic.host_object_mut(ranger_id) {
        r.owner_player_id = Some(0);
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
    logic.stamp_player_who_entered(bunker, ranger_id);
    logic.inject_host_script_query_snapshot();
    assert_eq!(
        gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_building_entered_by_player("NamedBunker", "PlyrAmerica"),
        Some(true),
        "enter frame must pulse BUILDING_ENTERED"
    );

    // OpenContain::update first runs on frame 1 (registerObject schedules a new
    // module no earlier), so the clearing update is the one after frame 0.
    logic.set_current_frame(1);
    let _ = logic.update_support_states(&[bunker, ranger_id], 1.0 / 30.0);
    logic.inject_host_script_query_snapshot();
    assert_eq!(
        gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_building_entered_by_player("NamedBunker", "PlyrAmerica"),
        Some(false),
        "next OpenContain::update must clear the pulse even while occupied"
    );
}
