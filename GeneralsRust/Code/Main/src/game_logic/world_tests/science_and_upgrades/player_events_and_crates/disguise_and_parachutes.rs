use super::*;

#[test]
fn disguise_transition_halfpoint_commits_appearance() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_bomb_truck_disguise::BOMB_TRUCK_DISGUISE_TRANSITION_FRAMES;

    let mut game_logic = gla_vs_usa_world();
    ensure_test_bomb_truck_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    let truck_id = game_logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("truck");
    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("tank");
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DisguiseAsVehicle { target_id: tank_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![truck_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[truck_id, tank_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    {
        let t = game_logic.host_object(truck_id).unwrap();
        assert!(t.is_disguise_transitioning());
        assert!(!t.status.disguised, "pre-halfpoint not yet DISGUISED");
        assert!(t.status.stealthed);
        assert!(t.sensors.disguise.pending_template.is_some());
    }
    // Just before halfpoint
    for _ in 0..(BOMB_TRUCK_DISGUISE_TRANSITION_FRAMES / 2 - 2) {
        game_logic
            .update_ai(&[truck_id, tank_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    assert!(
        !game_logic.host_object(truck_id).unwrap().status.disguised,
        "still pre-halfpoint"
    );
    // Cross halfpoint
    for _ in 0..4 {
        game_logic
            .update_ai(&[truck_id, tank_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    let t = game_logic.host_object(truck_id).unwrap();
    assert!(t.status.disguised, "halfpoint commits DISGUISED");
    assert_eq!(t.sensors.disguise.shown_template.as_deref(), Some("TestTank"));
    assert!(
        game_logic.bomb_truck_disguise().transition_halfpoints >= 1,
        "halfpoint counter must advance"
    );
}

#[test]
fn disguise_copies_already_disguised_template() {
    // C++ StealthUpdate::disguiseAsObject: if target already disguised,
    // copy its disguise template/player, not the target's true template.
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = gla_vs_usa_world();
    ensure_test_bomb_truck_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let truck_a = game_logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("truck a");
    let truck_b = game_logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("truck b");
    let usa_tank = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .expect("usa tank");

    // A disguises as USA tank first.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DisguiseAsVehicle {
            target_id: usa_tank,
        },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![truck_a],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[truck_a, usa_tank], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    advance_disguise_halfpoint(&mut game_logic, &[truck_a, usa_tank]);
    {
        let a = game_logic.host_object(truck_a).expect("a");
        assert!(a.is_disguised());
        assert_eq!(a.sensors.disguise.shown_template.as_deref(), Some("TestTank"));
        assert_eq!(a.sensors.disguise.shown_team, Some(Team::USA));
    }

    // B disguises as A (already disguised) → must copy TestTank/USA, not BombTruck/GLA.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DisguiseAsVehicle { target_id: truck_a },
        player_id: 2,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![truck_b],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[truck_b, truck_a], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    advance_disguise_halfpoint(&mut game_logic, &[truck_b, truck_a]);

    let b = game_logic.host_object(truck_b).expect("b after copy");
    assert!(b.is_disguised(), "B must disguise");
    assert_eq!(
        b.sensors.disguise.shown_template.as_deref(),
        Some("TestTank"),
        "must copy A's disguise template, not A's true bomb-truck name"
    );
    assert_eq!(b.sensors.disguise.shown_team, Some(Team::USA));
    assert!(
        game_logic.bomb_truck_disguise().disguise_copies >= 1,
        "disguise-copy residual counter must advance"
    );
}

#[test]
fn america_parachute_midair_death_free_fall_damages_rider() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::{
        free_fall_damage_amount, significantly_above_terrain_threshold,
    };
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ht = ThingTemplate::new("GLAInfantryHijacker");
    ht.add_kind_of(KindOf::Infantry);
    ht.set_health(100.0);
    let hid = ObjectId(5541);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o
    });
    // Ensure chute template.
    if !logic.definitions.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .definitions.templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    let thr = significantly_above_terrain_threshold();
    let high = thr + 80.0;
    let chute_id = logic
        .create_object(
            HIJACKER_PARACHUTE_NAME,
            Team::GLA,
            glam::Vec3::new(0.0, high, 0.0),
        )
        .expect("chute");
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        c.transit.passengers.max_transport = 1;
        let _ = c.enter_transport(hid);
        c.apply_eject_parachuting();
        c.set_status_parachute_open(true);
    }
    {
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(hid).unwrap();
        h.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_h);
        h.apply_eject_parachuting();
        h.set_status_parachute_open(true);
        h.set_position_with_partition_owner(
            glam::Vec3::new(0.0, high, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_h,
        );
        h.active_body_ledger.health.current = h.active_body_ledger.health.maximum;
    }
    let hp_before = logic.objects[&hid].active_body_ledger.health.current;
    let max_hp = logic.objects[&hid].active_body_ledger.health.maximum;

    assert!(
        logic.destroy_eject_parachute_midair(chute_id).unwrap(),
        "chute mid-air death must FreeFallDamage rider"
    );
    assert_eq!(logic.usa_pilot_registry().free_fall_damages, 1);
    let h = &logic.objects[&hid];
    assert!(h.transit.contained_by.is_none(), "removeAllContained on chute die");
    assert!(!h.is_parachute_open(), "chute closed residual");
    assert!(
        h.motion.physics_motion.is_in_freefall || !h.is_alive(),
        "setIsInFreeFall residual"
    );
    assert!(h.motion.physics_motion.allow_to_fall || !h.is_alive(), "setAllowToFall residual");
    let expected = free_fall_damage_amount(max_hp);
    assert!(
        (hp_before - h.active_body_ledger.health.current - expected).abs() < 0.1 || !h.is_alive(),
        "FreeFallDamagePercent residual dmg {}, hp {} → {}",
        expected,
        hp_before,
        h.active_body_ledger.health.current
    );
    assert!(
        logic.weapons.bombs.car_bomb.airborne_parachute_free_falls >= 1,
        "container FreeFallDamage counter"
    );
}

#[test]
fn america_parachute_land_releases_hijacker() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    admit_authored_hijacker_content(&mut logic);
    let hid = logic
        .create_object("GLAInfantryHijacker", Team::GLA, glam::Vec3::ZERO)
        .expect("authored hijacker");
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(5532);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(5.0, 120.0, 5.0));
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
    tick_hijacker_updates_with_bones(&mut logic);
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.status.destroyed = true;
        v.active_body_ledger.health.current = 0.0;
    }
    tick_hijacker_updates_with_bones(&mut logic);
    // C++ HijackerUpdate follows a retained (even effectively dead) target;
    // the eject happens once the destroy list removes it.
    logic.objects.remove(&vid);
    logic.partition_manager.unregister_object(vid.0);
    tick_hijacker_updates_with_bones(&mut logic);
    let chute_id = logic.objects[&hid]
        .transit.contained_by
        .expect("rider in AmericaParachute");
    assert_eq!(
        logic.objects[&chute_id].identity.template_name,
        HIJACKER_PARACHUTE_NAME
    );

    // Sink until ground collide (freefall + open + land).
    for _ in 0..200 {
        let _ = logic.tick_eject_parachute(chute_id);
        let _ = logic.tick_eject_parachute(hid);
        if !logic
            .objects
            .get(&chute_id)
            .map(|c| c.is_alive())
            .unwrap_or(false)
        {
            break;
        }
        if logic.objects[&hid].transit.contained_by.is_none() && !logic.objects[&hid].is_parachuting() {
            break;
        }
    }
    logic.process_destroy_list();

    let h = logic.objects.get(&hid).expect("hijacker survives land");
    assert!(h.is_alive());
    assert!(h.transit.contained_by.is_none(), "removeAllContained on land");
    assert!(!h.is_parachuting(), "rider clears parachuting on land");
    assert!(!h.status.masked);
    assert!(h.is_selectable() || !h.status.unselectable);
    assert!(
        (h.get_position().y).abs() < 0.5,
        "rider lands near ground y={}",
        h.get_position().y
    );
    assert!(
        logic.weapons.bombs.car_bomb.airborne_parachute_lands >= 1,
        "ParachuteContain onCollide land counter"
    );
    // Chute destroyed after land.
    let chute_gone = logic
        .objects
        .get(&chute_id)
        .map(|c| !c.is_alive() || c.status.destroyed)
        .unwrap_or(true);
    assert!(chute_gone, "AmericaParachute killed on ground collide");
}

#[test]
fn parachute_land_use_spawn_rally_point_walks_factory_exit() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::PARACHUTE_OPEN_DIST;
    use crate::game_logic::{
        AIState, BuildingData, BuildingType, KindOf, ProductionExitMetadata, ProductionExitStyle,
        Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    let mut factory_t = ThingTemplate::new("SpawnRallyFactory");
    factory_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    factory_t.construction.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Default,
        unit_create_point: [-10.0, -30.0, 0.0],
        natural_rally_point: [53.0, -30.0, 0.0],
        exit_delay_frames: 0,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: true,
        grant_temporary_stealth_frames: 0,
    });
    logic
        .definitions.templates
        .insert("SpawnRallyFactory".into(), factory_t);
    if !logic.definitions.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .definitions.templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    if !logic.definitions.templates.contains_key("AmericaInfantryRanger") {
        let mut rt = ThingTemplate::new("AmericaInfantryRanger");
        rt.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("AmericaInfantryRanger".into(), rt);
    }

    let factory_pos = glam::Vec3::new(100.0, 0.0, 100.0);
    let factory_id = logic
        .create_object("SpawnRallyFactory", Team::USA, factory_pos)
        .expect("factory");
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(factory_id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }

    let high = PARACHUTE_OPEN_DIST + 80.0;
    let lz = glam::Vec3::new(0.0, high, 0.0);
    let chute_id = logic
        .create_object(HIJACKER_PARACHUTE_NAME, Team::USA, lz)
        .expect("chute");
    let rider_id = logic
        .create_object("AmericaInfantryRanger", Team::USA, lz)
        .expect("rider");
    {
        let chute = logic.objects.get_mut(&chute_id).unwrap();
        chute.transit.passengers.max_transport = 1;
        chute.work.producer_id = Some(factory_id);
        chute.apply_eject_parachuting();
        if !chute.enter_transport(rider_id) && !chute.transit.occupants.contains(&rider_id) {
            chute.transit.occupants.push(rider_id);
        }
    }
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider_id).unwrap();
        r.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_r);
        r.work.producer_id = Some(chute_id);
        r.apply_eject_parachuting();
    }

    for _ in 0..200 {
        let _ = logic.tick_eject_parachute(chute_id);
        let _ = logic.tick_eject_parachute(rider_id);
        if logic
            .objects
            .get(&rider_id)
            .is_some_and(|r| r.transit.contained_by.is_none() && !r.is_parachuting())
        {
            break;
        }
    }

    let factory = logic.host_object(factory_id).expect("factory live");
    let exit = factory
        .thing()
        .template
        .construction.production_exit_metadata
        .expect("exit");
    let create =
        crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
            factory.get_position(),
            factory.thing().get_direction_vector(),
            (
                exit.unit_create_point[0],
                exit.unit_create_point[1],
                exit.unit_create_point[2],
            ),
        );
    let rider = logic.objects.get(&rider_id).expect("rider");
    assert!(rider.is_alive());
    assert!(
        (rider.get_position().x - create.x).abs() < 1.5
            && (rider.get_position().z - create.z).abs() < 1.5,
        "UseSpawnRallyPoint land must exit at UnitCreatePoint, pos={:?} create={:?}",
        rider.get_position(),
        create
    );
    assert!(
        matches!(rider.ai_state(), AIState::Moving)
            || rider.movement.target_position.is_some()
            || !rider.movement.path.is_empty(),
        "rider must follow factory exit/rally, ai={:?}",
        rider.ai_state()
    );
}

#[test]
fn parachute_land_without_spawn_rally_idles_at_lz() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::PARACHUTE_OPEN_DIST;
    use crate::game_logic::{
        AIState, BuildingData, BuildingType, KindOf, ProductionExitMetadata, ProductionExitStyle,
        Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    let mut factory_t = ThingTemplate::new("NoSpawnRallyFactory");
    factory_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    factory_t.construction.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Default,
        unit_create_point: [-10.0, -30.0, 0.0],
        natural_rally_point: [53.0, -30.0, 0.0],
        exit_delay_frames: 0,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic
        .definitions.templates
        .insert("NoSpawnRallyFactory".into(), factory_t);
    if !logic.definitions.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .definitions.templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    if !logic.definitions.templates.contains_key("AmericaInfantryRanger") {
        let mut rt = ThingTemplate::new("AmericaInfantryRanger");
        rt.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("AmericaInfantryRanger".into(), rt);
    }

    let factory_id = logic
        .create_object(
            "NoSpawnRallyFactory",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("factory");
    if let Some(o) = logic.host_object_mut(factory_id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
    }

    let high = PARACHUTE_OPEN_DIST + 80.0;
    let lz = glam::Vec3::new(12.0, high, -8.0);
    let chute_id = logic
        .create_object(HIJACKER_PARACHUTE_NAME, Team::USA, lz)
        .expect("chute");
    let rider_id = logic
        .create_object("AmericaInfantryRanger", Team::USA, lz)
        .expect("rider");
    {
        let chute = logic.objects.get_mut(&chute_id).unwrap();
        chute.transit.passengers.max_transport = 1;
        chute.work.producer_id = Some(factory_id);
        chute.apply_eject_parachuting();
        if !chute.enter_transport(rider_id) && !chute.transit.occupants.contains(&rider_id) {
            chute.transit.occupants.push(rider_id);
        }
    }
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider_id).unwrap();
        r.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_r);
        r.work.producer_id = Some(chute_id);
        r.apply_eject_parachuting();
    }

    for _ in 0..200 {
        let _ = logic.tick_eject_parachute(chute_id);
        let _ = logic.tick_eject_parachute(rider_id);
        if logic
            .objects
            .get(&rider_id)
            .is_some_and(|r| r.transit.contained_by.is_none() && !r.is_parachuting())
        {
            break;
        }
    }

    let rider = logic.objects.get(&rider_id).expect("rider");
    assert!(rider.is_alive());
    assert!(
        (rider.get_position().x - 12.0).abs() < 15.0 && (rider.get_position().z + 8.0).abs() < 15.0,
        "no UseSpawnRallyPoint must idle at LZ, pos={:?}",
        rider.get_position()
    );
    assert!(
        matches!(rider.ai_state(), AIState::Idle),
        "no UseSpawnRallyPoint must aiIdle, ai={:?}",
        rider.ai_state()
    );
}

#[test]
fn america_parachute_empty_dies_midair_after_rider_loss() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::{
        PARACHUTE_OPEN_DIST, significantly_above_terrain_threshold,
    };
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    if !logic.definitions.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .definitions.templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    let high = (PARACHUTE_OPEN_DIST + significantly_above_terrain_threshold()).max(180.0);
    let chute_id = logic
        .create_object(
            HIJACKER_PARACHUTE_NAME,
            Team::USA,
            glam::Vec3::new(0.0, high, 0.0),
        )
        .expect("chute");
    let mut rt = ThingTemplate::new("AmericaInfantryRanger");
    rt.add_kind_of(KindOf::Infantry).set_health(100.0);
    let hid = ObjectId(6621);
    logic.objects.insert(hid, Object::new(rt, hid, Team::USA));
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        c.transit.passengers.max_transport = 1;
        c.apply_eject_parachuting();
        if !c.enter_transport(hid) {
            if !c.transit.occupants.contains(&hid) {
                c.transit.occupants.push(hid);
            }
        }
    }
    {
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(hid).unwrap();
        h.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_h);
        h.apply_eject_parachuting();
        h.set_position_with_partition_owner(
            glam::Vec3::new(0.0, high, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_h,
        );
    }
    let _ = logic.tick_eject_parachute(chute_id);
    assert!(
        logic.objects[&chute_id].is_alive() && !logic.objects[&chute_id].status.destroyed,
        "occupied chute must stay alive mid-air"
    );

    // Shoot the rider, not the chute — C++ containCount==0 kill is altitude-independent.
    {
        let h = logic.objects.get_mut(&hid).unwrap();
        h.active_body_ledger.health.current = 0.0;
        h.status.destroyed = true;
        h.status.effectively_dead = true;
    }
    let _ = logic.tick_eject_parachute(chute_id);
    let chute_gone = logic
        .objects
        .get(&chute_id)
        .map(|c| !c.is_alive() || c.status.destroyed)
        .unwrap_or(true);
    assert!(
        chute_gone,
        "empty AmericaParachute must die mid-air after losing rider"
    );
    assert!(
        logic.objects[&chute_id].get_position().y > 1.0,
        "kill must not wait for ground contact"
    );
}
