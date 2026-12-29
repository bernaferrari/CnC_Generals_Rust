use super::*;

#[test]
fn hijack_hides_in_eject_capable_vehicle() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    let mut ht = ThingTemplate::new("GLAInfantryHijacker");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(5501);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.identity.name = "Jack".into();

        o.sensors.vision.vision_range = 100.0;
        o.sensors.vision.shroud_clearing_range = 80.0;
        o
    });
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    // C++ targetCanEject asks getEjectPilotDieInterface(); retail Crusader
    // authors an EjectPilotDie module — the gate is authored-only, no names.
    vt.destruction.eject_pilot_die = Some(crate::game_logic::EjectPilotDieMetadata::default());
    let vid = ObjectId(5502);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        o.sensors.vision.vision_range = 200.0;
        o.sensors.vision.shroud_clearing_range = 250.0;
        o
    });
    assert!(logic.vehicle_supports_hijacker_ride(vid));
    let donor = logic.objects.get(&hid).cloned();
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            donor.as_ref(),
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.events.ownership_events,
            &mut logic.partition_manager,
        );
    }
    logic.partition_manager.register_object_at(hid.0, 10.0, 0.0);
    {
        let h = logic.objects.get_mut(&hid).unwrap();
        h.begin_hijacker_in_vehicle(
            vid,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.partition_manager.unregister_object(hid.0);
    assert!(logic.objects[&hid].abilities.interactions.hijacker.in_vehicle);
    assert!(logic.objects[&hid].status.masked);
    assert!(logic.objects[&hid].display.appearance.drawable_hidden);
    assert!(!logic.objects[&hid].is_selectable());
    assert!(!logic.partition_manager.is_registered(hid.0));
    let stolen = &logic.objects[&vid];
    assert!((stolen.sensors.vision.vision_range - 100.0).abs() < 0.01);
    assert!((stolen.sensors.vision.shroud_clearing_range - 80.0).abs() < 0.01);

    // Move vehicle → rider follows
    {
        let (v, fixture_partition_v) = logic.host_object_and_partition_mut(vid).unwrap();
        v.set_position_with_partition_owner(
            glam::Vec3::new(40.0, 0.0, 5.0),
            0,
            &mut Default::default(),
            fixture_partition_v,
        );
    }
    logic.tick_hijacker_updates();
    let hp = logic.objects[&hid].get_position();
    assert!((hp.x - 40.0).abs() < 0.01);
    // Kill vehicle → rider restored
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        // Under damage authority, do not zero host HP mid-frame
        // (dual with GW HP writeback). Project lethal via damage log + flags.
        {
            v.active_body_ledger.health.current = 0.0;
        }
        v.status.destroyed = true;
    }
    logic.tick_hijacker_updates();
    assert!(
        logic.objects[&hid].abilities.interactions.hijacker.in_vehicle,
        "source follows a retained effectively-dead target"
    );
    logic.objects.remove(&vid);
    logic.partition_manager.unregister_object(vid.0);
    logic.tick_hijacker_updates();
    let h = &logic.objects[&hid];
    assert!(!h.abilities.interactions.hijacker.in_vehicle);
    assert!(!h.status.masked);
    assert!(!h.display.appearance.drawable_hidden);
    assert!(h.is_alive());
}

#[test]
fn hijack_airborne_eject_puts_in_america_parachute() {
    use crate::game_logic::host_car_bomb::{HIJACKER_PARACHUTE_NAME, HostCarBombRegistry};
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    admit_authored_hijacker_content(&mut logic);
    let hid = logic
        .create_object("GLAInfantryHijacker", Team::GLA, glam::Vec3::ZERO)
        .expect("authored hijacker");
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(5522);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        // Airborne residual (significantly above terrain).
        o.set_position(glam::Vec3::new(10.0, 80.0, 0.0));
        o.status.airborne_target = true;
        o
    });
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            None,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.events.ownership_events,
            &mut logic.partition_manager,
        );
    }
    {
        let frame = logic.timing.frame;
        let (h, partition) = logic.host_object_and_partition_mut(hid).unwrap();
        h.begin_hijacker_in_vehicle_with_partition_owner(
            vid,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            partition,
        );
    }
    // Sync airborne flag onto rider.
    tick_hijacker_updates_with_bones(&mut logic);
    assert!(logic.objects[&hid].abilities.interactions.hijacker.was_airborne);

    // Kill airborne vehicle → PutInContainer AmericaParachute.
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        // Under damage authority, do not zero host HP mid-frame
        // (dual with GW HP writeback). Project lethal via damage log + flags.
        {
            v.active_body_ledger.health.current = 0.0;
        }
        v.status.destroyed = true;
    }
    tick_hijacker_updates_with_bones(&mut logic);
    assert!(
        logic.objects[&hid].abilities.interactions.hijacker.in_vehicle,
        "source follows a retained effectively-dead target"
    );
    logic.objects.remove(&vid);
    logic.partition_manager.unregister_object(vid.0);
    tick_hijacker_updates_with_bones(&mut logic);

    let h = &logic.objects[&hid];
    assert!(!h.abilities.interactions.hijacker.in_vehicle);
    assert!(h.is_alive());
    assert!(
        h.status.parachuting,
        "rider must parachute after airborne eject"
    );
    assert!(
        h.transit.contained_by.is_some(),
        "rider must be PutInContainer AmericaParachute"
    );
    let chute_id = h.transit.contained_by.unwrap();
    let chute = logic.objects.get(&chute_id).expect("parachute object");
    assert_eq!(chute.identity.template_name, HIJACKER_PARACHUTE_NAME);
    assert!(
        chute.contained_units().contains(&hid),
        "chute must contain hijacker"
    );
    assert!(
        logic.weapons.bombs.car_bomb.airborne_parachute_puts >= 1,
        "airborne PutInContainer counter"
    );
    assert!(logic.usa_pilot_registry().air_ejections >= 1);
}

#[test]
fn hijacker_hill_tank_is_not_airborne() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let hid = ObjectId(5523);
    logic.objects.insert(
        hid,
        Object::new(ThingTemplate::new("GLAHijacker"), hid, Team::GLA),
    );
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5524);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(10.0, 80.0, 0.0));
        o.motion.surface.ground_height = 80.0;
        o
    });
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .apply_hijacked(logic.timing.frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    logic
        .objects
        .get_mut(&hid)
        .unwrap()
        .begin_hijacker_in_vehicle(
            vid,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    logic.tick_hijacker_updates();
    assert!(!logic.objects[&hid].abilities.interactions.hijacker.was_airborne);
}

#[test]
fn hijacker_hill_tank_uses_height_above_terrain_not_world_y() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let w = logic.pathfinding_system.grid.width().max(8) as u32;
    let h = logic.pathfinding_system.grid.height().max(8) as u32;
    let heights = vec![80.0f32; (w * h) as usize];
    assert!(
        logic.restore_terrain_heights_from_grid(w, h, &heights),
        "hill height cache"
    );

    let hid = ObjectId(5525);
    logic.objects.insert(
        hid,
        Object::new(ThingTemplate::new("GLAInfantryHijacker"), hid, Team::GLA),
    );
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5526);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(0.0, 80.0, 0.0));
        o.motion.surface.ground_height = 0.0;
        o.status.airborne_target = false;
        o
    });
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .apply_hijacked(logic.timing.frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    logic
        .objects
        .get_mut(&hid)
        .unwrap()
        .begin_hijacker_in_vehicle(
            vid,
            logic.timing.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    logic.tick_hijacker_updates();
    assert!(
        !logic.objects[&hid].abilities.interactions.hijacker.was_airborne,
        "tank sitting on Y=80 terrain is not airborne"
    );

    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    logic.tick_hijacker_updates();
    // C++ HijackerUpdate follows a retained target; eject runs after removal.
    logic.objects.remove(&vid);
    logic.tick_hijacker_updates();
    let rider = &logic.objects[&hid];
    assert!(!rider.abilities.interactions.hijacker.in_vehicle);
    assert!(
        !rider.status.parachuting,
        "ground wreck on a hill must walk out, not AmericaParachute"
    );
}

#[test]
fn mixed_selection_hijack_skips_rebel() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{PendingSpecialAbility, Team};
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "mixed-selection-hijack.ini".to_string(),
            r#"
Object GLAInfantryHijacker
 KindOf = INFANTRY
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object GLAInfantryRebel
 KindOf = INFANTRY
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object AmericaTankCrusader
 KindOf = VEHICLE
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 400
  InitialHealth = 400
 End
End
"#
            .to_string(),
        )])
        .expect("mixed-selection hijack fixture admitted");
    let hijacker = logic
        .create_object("GLAInfantryHijacker", Team::GLA, glam::Vec3::ZERO)
        .expect("hijacker");
    let rebel = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("rebel");
    let tank = logic
        .create_object(
            "AmericaTankCrusader",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("tank");
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_hijack(&[hijacker, rebel], tank)
    };
    assert!(matches!(result, Ok(CommandResult::Success)));
    assert!(matches!(
        logic.special_ops.tactical_powers.pending_special_abilities.get(&hijacker),
        Some(PendingSpecialAbility::Hijack { target_id }) if *target_id == tank
    ));
    assert!(logic.special_ops.tactical_powers.pending_special_abilities.get(&rebel).is_none());
}

#[test]
fn mixed_selection_carbomb_skips_rebel() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    use crate::game_logic::{PendingSpecialAbility, Team};
    let mut logic = GameLogic::new();
    admit_fixture_objects(&mut logic, &[
        FixtureObject::new("GLAInfantryTerrorist")
            .kind_of("INFANTRY")
            .health(100.)
            .module("Behavior = ConvertToCarBombCrateCollide CarBomb\nRequiredKindOf = VEHICLE\nEnd"),
        FixtureObject::new("GLAInfantryRebel").kind_of("INFANTRY").health(100.),
        FixtureObject::new("CivilianCar")
            .kind_of("VEHICLE")
            .health(80.)
            .module("WeaponSet\nConditions = CARBOMB\nEnd"),
        FixtureObject::new("NoConversion").kind_of("VEHICLE").health(80.),
    ]);
    let terrorist = logic
        .create_object("GLAInfantryTerrorist", Team::GLA, glam::Vec3::ZERO)
        .expect("terrorist");
    let rebel = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("rebel");
    let car = logic
        .create_object(
            "CivilianCar",
            Team::Neutral,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("car");
    let ineligible = logic
        .create_object("NoConversion", Team::Neutral, glam::Vec3::X * 50.)
        .unwrap();
    let rejected = CommandExecutor::new(&mut logic, 0)
        .execute_convert_carbomb(&[terrorist, rebel], ineligible)
        .unwrap();
    assert!(matches!(rejected, CommandResult::InvalidTarget));
    assert!(logic.pending_special_ability(terrorist).is_none());
    assert_eq!(logic.host_object(terrorist).unwrap().targeting.target, None);
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_convert_carbomb(&[terrorist, rebel], car)
    };
    assert!(matches!(result, Ok(CommandResult::Success)));
    assert!(matches!(
        logic.special_ops.tactical_powers.pending_special_abilities.get(&terrorist),
        Some(PendingSpecialAbility::CarBomb { target_id }) if *target_id == car
    ));
    assert!(logic.special_ops.tactical_powers.pending_special_abilities.get(&rebel).is_none());
}

#[test]
fn deliver_payload_parachute_directly_arms_landing_override() {
    use crate::game_logic::host_deliver_payload::{
        HostDeliverPayloadKind, SUPPLY_DROP_PARACHUTE_DIRECTLY,
        SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE,
    };
    use crate::game_logic::{KindOf, ThingTemplate};
    assert!(SUPPLY_DROP_PARACHUTE_DIRECTLY);
    let mut logic = GameLogic::new();
    // Residual supply-drop crate template.
    if !logic
        .definitions.templates
        .contains_key(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE)
    {
        let mut t = ThingTemplate::new(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE);
        t.add_kind_of(KindOf::Resource).set_health(1.0);
        logic
            .definitions.templates
            .insert(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string(), t);
    }
    let zone = ObjectId(8801);
    logic.objects.insert(zone, {
        let mut t = ThingTemplate::new("AmericaSupplyDropZone");
        t.add_kind_of(KindOf::Structure);
        Object::new(t, zone, Team::USA)
    });
    let target = glam::Vec3::new(200.0, 0.0, 150.0);
    let mission_id = logic.economy.income.host_deliver_payloads.queue(
        HostDeliverPayloadKind::SupplyDropZoneCrate,
        zone,
        Team::USA,
        target,
        logic.timing.frame,
        SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string(),
    );
    // Advance frames until items spawn.
    let mut spawned_any = false;
    for _ in 0..400 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        logic.update_deliver_payloads();
        if logic
            .economy.income.host_deliver_payloads
            .get(mission_id)
            .map(|m| !m.spawned_payload_ids.is_empty())
            .unwrap_or(false)
        {
            spawned_any = true;
            break;
        }
    }
    assert!(spawned_any, "DeliverPayload must spawn residual crate");
    let crate_id = logic
        .economy.income.host_deliver_payloads
        .get(mission_id)
        .unwrap()
        .spawned_payload_ids[0];
    let c = logic.objects.get(&crate_id).expect("crate object");
    assert!(c.is_parachuting(), "crate must parachute");
    assert!(
        c.has_parachute_landing_override(),
        "ParachuteDirectly must arm landingOverride"
    );
    let ov = c.parachute_landing_override().unwrap();
    assert!(
        (ov.x - target.x).abs() < 0.1 && (ov.z - target.z).abs() < 0.1,
        "override LZ must match DeliverPayload target {:?}",
        ov
    );
    assert!(
        logic.economy.income.host_deliver_payloads.parachute_directly_overrides >= 1,
        "DeliverPayload ParachuteDirectly must arm the landing override"
    );

    // Open + step toward target.
    {
        let c = logic.objects.get_mut(&crate_id).unwrap();
        c.open_eject_parachute();
        // Force open path for XZ step.
        c.status.parachute_mut().start_height = c.get_position().y + 200.0;
    }
    let before = logic.objects[&crate_id].get_position();
    for _ in 0..10 {
        logic.tick_crate_parachute(crate_id);
    }
    let after = logic.objects[&crate_id].get_position();
    let d0 = ((before.x - target.x).powi(2) + (before.z - target.z).powi(2)).sqrt();
    let d1 = ((after.x - target.x).powi(2) + (after.z - target.z).powi(2)).sqrt();
    assert!(
        d1 < d0 - 0.5,
        "crate must steer XZ toward LZ: before {} after {}",
        d0,
        d1
    );
}

#[test]
fn parachute_landing_override_steers_xz() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::PARACHUTE_OPEN_DIST;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    if !logic.definitions.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .definitions.templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    // Start high enough that freefall opens after OpenDist.
    let start_y = PARACHUTE_OPEN_DIST + 80.0;
    let chute_id = logic
        .create_object(
            HIJACKER_PARACHUTE_NAME,
            Team::USA,
            glam::Vec3::new(0.0, start_y, 0.0),
        )
        .expect("chute");
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        c.transit.passengers.max_transport = 1;
        c.apply_eject_parachuting();
    }
    // C++ empty AmericaParachute dies in update; fixture needs a living rider.
    if !logic.definitions.templates.contains_key("AmericaInfantryRanger") {
        let mut rt = ThingTemplate::new("AmericaInfantryRanger");
        rt.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic
            .definitions.templates
            .insert("AmericaInfantryRanger".to_string(), rt);
    }
    let rider_id = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, start_y, 0.0),
        )
        .expect("rider");
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        if !c.enter_transport(rider_id) {
            if !c.transit.occupants.contains(&rider_id) {
                c.transit.occupants.push(rider_id);
            }
        }
    }
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider_id).unwrap();
        r.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_r);
        r.apply_eject_parachuting();
        r.set_position_with_partition_owner(
            glam::Vec3::new(0.0, start_y, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_r,
        );
    }
    let dest = glam::Vec3::new(100.0, 0.0, 50.0);
    assert!(logic.set_parachute_override_destination(chute_id, dest));
    assert!(logic.objects[&chute_id].has_parachute_landing_override());

    // Tick until open + several override steps.
    let mut opened = false;
    for _ in 0..80 {
        let _ = logic.tick_eject_parachute(chute_id);
        if logic.objects[&chute_id].is_parachute_open() {
            opened = true;
        }
        if opened && logic.usa_pilot_registry().landing_override_steps >= 3 {
            break;
        }
    }
    assert!(opened, "chute must open");
    let p = logic.objects[&chute_id].get_position();
    assert!(
        p.x > 1.0 || p.z > 1.0,
        "landingOverride must steer XZ toward dest, got {:?}",
        p
    );
    // Should be closer to dest in XZ than origin.
    let d0 = (0.0f32.hypot(0.0) - 0.0).abs(); // origin dist to dest xz
    let dist_origin = (100.0f32.powi(2) + 50.0f32.powi(2)).sqrt();
    let dist_now = ((p.x - 100.0).powi(2) + (p.z - 50.0).powi(2)).sqrt();
    assert!(
        dist_now < dist_origin - 1.0,
        "must approach override LZ: now {} start {}",
        dist_now,
        dist_origin
    );
    assert!(logic.usa_pilot_registry().landing_overrides > 0);
    assert!(logic.usa_pilot_registry().landing_override_steps > 0);
    let _ = d0;
}
