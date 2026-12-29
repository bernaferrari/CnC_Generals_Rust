use super::*;

#[test]
fn authored_transport_held_updates_passenger_power_before_next_tick() {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};

    let fixture = || {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "Transport owner", true));
        admit_fixture_objects(
            &mut world,
            &[
                FixtureObject::new("TransportHoldCarrier")
                    .kind_of("VEHICLE")
                    .health(100.0)
                    .module("Behavior = TransportContain Contain\n Slots = 2\n AllowInsideKindOf = INFANTRY\nEnd"),
                FixtureObject::new("TransportHoldPassenger")
                    .kind_of("INFANTRY")
                    .health(100.0)
                    .field("TransportSlotCount = 1")
                    .field("EnergyProduction = 20")
                    .walker(),
            ],
        );
        let transport = world.create_object_for_player("TransportHoldCarrier", 1, Vec3::ZERO).unwrap();
        let passenger = world.create_object_for_player("TransportHoldPassenger", 1, Vec3::ZERO).unwrap();
        (world, transport, passenger)
    };
    let (mut owner, transport, passenger) = fixture();
    let (peer, peer_transport, peer_passenger) = fixture();
    assert_eq!((transport, passenger), (peer_transport, peer_passenger));
    assert_eq!(owner.roster.players[&1].power_produced, 20);
    assert!(owner.unit_command_order_enter(passenger, transport));
    owner.update_support_states(&[passenger], 1.0 / 30.0).unwrap();
    assert_eq!(owner.objects[&passenger].transit.contained_by, Some(transport));
    assert!(owner.objects[&passenger].is_held_disabled(), "TransportContain::onContaining");
    assert_eq!(owner.roster.players[&1].power_produced, 0, "boarding callback removes power immediately");
    assert!(owner.evacuate_container_now(transport, false).unwrap());
    assert_eq!(owner.objects[&passenger].ai_state(), AIState::Exiting);
    assert_eq!(owner.roster.players[&1].power_produced, 0, "still aboard until he climbs out");
    owner.update_ai(&[passenger], 1.0 / 30.0).unwrap();
    assert_eq!(owner.objects[&passenger].transit.contained_by, None);
    assert!(!owner.objects[&passenger].is_held_disabled(), "TransportContain::onRemoving");
    assert_eq!(owner.roster.players[&1].power_produced, 20, "unloading callback restores power immediately");
    assert_eq!(peer.roster.players[&1].power_produced, 20);
    assert_eq!(peer.objects[&passenger].transit.contained_by, None);
}

#[test]
fn shared_passenger_hold_updates_power_for_both_admission_paths() {
    for module in ["TunnelContain", "CaveContain"] {
        let fixture = || {
            let source = format!(r#"
Object SharedHoldEntrance
 KindOf = STRUCTURE
 Behavior = {module} Contain
  ContainMax = 5
  AllowInsideKindOf = INFANTRY
 End
End
Object SharedHoldPassenger
 KindOf = INFANTRY
 TransportSlotCount = 1
 EnergyProduction = 20
End
"#);
            let mut world = GameLogic::new();
            world.add_player(Player::new(1, Team::GLA, "Shared owner", true));
            world.admit_object_ini_sources([("shared-held.ini".into(), source)]).unwrap();
            let a = world.create_object_for_player("SharedHoldEntrance", 1, Vec3::ZERO).unwrap();
            let b = world.create_object_for_player("SharedHoldEntrance", 1, Vec3::X * 50.0).unwrap();
            let id = world.create_object_for_player("SharedHoldPassenger", 1, Vec3::ZERO).unwrap();
            (world, a, b, id)
        };
        let (mut owner, entry, exit, rider) = fixture();
        let (mut peer, peer_entry, _, peer_rider) = fixture();
        assert_eq!((entry, rider), (peer_entry, peer_rider));
        assert_eq!(owner.roster.players[&1].power_produced, 20, "{module}");
        assert!(owner.unit_command_order_enter(rider, entry));
        owner.update_support_states(&[rider], 1.0 / 30.0).unwrap();
        assert_eq!(owner.objects[&rider].transit.contained_by, Some(entry), "{module}");
        assert!(owner.objects[&rider].is_held_disabled(), "{module} Enter");
        assert_eq!(owner.roster.players[&1].power_produced, 0, "{module} Enter");
        assert_eq!(peer.roster.players[&1].power_produced, 20, "{module} peer before collision");
        assert!(peer.unit_command_order_enter(rider, entry));
        peer.dispatch_host_collide_modules(rider, entry).unwrap();
        assert_eq!(peer.objects[&rider].transit.contained_by, Some(entry), "{module} collision");
        assert!(peer.objects[&rider].is_held_disabled(), "{module} collision");
        assert_eq!(peer.roster.players[&1].power_produced, 0, "{module} collision");

        let removed = if module == "CaveContain" {
            owner.exit_cave_unit(rider, exit)
        } else {
            owner.exit_tunnel_network_unit(rider, exit)
        };
        assert!(removed, "{module} cross-network exit");
        assert!(!owner.objects[&rider].is_held_disabled(), "{module} exit");
        assert_eq!(owner.roster.players[&1].power_produced, 20, "{module} exit");
        assert_eq!(peer.roster.players[&1].power_produced, 0, "{module} peer after exit");
    }
}

/// C++ NeutonBlastBehavior.cpp:124-127 — unmanned vehicles are aiIdle'd
/// and deselectObject'd so they do not stay selected or keep orders.
#[test]
fn neutron_unman_deselects_and_idles_ai() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(0, Player::new(0, Team::USA, "USA", true));

    use crate::fixture_content::{FixtureObject, admit_fixture_objects};

    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("NeutronUnmanTank")
            .kind_of("VEHICLE SELECTABLE CAN_ATTACK")
            .health(250.0)
            .module("Behavior = AIUpdateInterface TankAI\nEnd")],
    );

    let tank_id = logic
        .create_object("NeutronUnmanTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank");
    logic.select_objects(0, vec![tank_id]);
    {
        let obj = logic.host_object_mut(tank_id).expect("tank mut");
        obj.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let goal = Vec3::new(80.0, 0.0, 0.0);
        obj.unit_ai_runtime.set_machine_goal_position(goal);
        obj.unit_ai_runtime.enter_normal_move_body(goal);
        obj.set_status_moving(true);
        assert!(obj.status.selected);
        assert!(matches!(obj.ai_state(), AIState::Moving));
    }
    assert!(
        logic
            .roster.players
            .get(&0)
            .unwrap()
            .selected_objects
            .contains(&tank_id)
    );

    let (kills, unmanned, vehicle_kills) =
        logic.apply_neutron_blast_at(Vec3::ZERO, Team::China, None, true).unwrap();
    assert_eq!(kills, 0);
    assert_eq!(unmanned, 1);
    assert_eq!(vehicle_kills, 0);

    let obj = logic.host_object(tank_id).expect("husk");
    assert!(obj.is_unmanned(), "neutron must unman the vehicle");
    assert_eq!(obj.team, Team::Neutral);
    assert!(
        !obj.status.selected,
        "C++ deselectObject must clear drawable selection"
    );
    assert!(
        matches!(obj.ai_state(), AIState::Idle),
        "C++ aiIdle(CMD_FROM_AI) must idle the husk"
    );
    assert_eq!(
        obj.unit_ai_runtime.machine().goals.position,
        Vec3::ZERO,
        "idle unman must clear the state machine goal"
    );
    assert!(!obj.status.moving);
    assert_eq!(
        obj.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
    );
    assert!(
        !logic
            .roster.players
            .get(&0)
            .unwrap()
            .selected_objects
            .contains(&tank_id),
        "PLAYERMASK_ALL deselect must drop the husk from the player roster"
    );
    assert!(!logic.selection.selected_objects.contains(&tank_id));
}

/// C++ OverlordContain.cpp:553 — BattleBunker infantry fire from the tank.
#[test]
fn overlord_bunker_infantry_fire_without_helix_flag() {
    let mut logic = GameLogic::new();
    let mut overlord = ThingTemplate::new("ChinaTankOverlord");
    overlord
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1100.0);
    overlord.transport.contain_module.kind = ContainModuleKind::Transport;
    overlord.transport.contain_module.is_overlord_contain = true;
    overlord.transport.contain_module.passengers_allowed_to_fire = true;
    overlord.transport.contain_module.slots = Some(1);
    let mut bunker = ThingTemplate::new("AuthoredBunkerRider");
    bunker.add_kind_of(KindOf::PortableStructure).set_health(100.0);
    bunker.transport.contain_module.kind = ContainModuleKind::Transport;
    bunker.transport.contain_module.slots = Some(5);
    bunker.transport.contain_module.passengers_allowed_to_fire = true;
    logic.definitions.templates.insert(bunker.name.clone(), bunker);
    logic
        .definitions.templates
        .insert("ChinaTankOverlord".to_string(), overlord);
    let mut red = ThingTemplate::new("ChinaRedguard");
    red.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(120.0);
    logic.definitions.templates.insert("ChinaRedguard".to_string(), red);
    let mut enemy = ThingTemplate::new("UsaRanger");
    enemy
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    logic.definitions.templates.insert("UsaRanger".to_string(), enemy);

    let tank = logic
        .create_object("ChinaTankOverlord", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("overlord");
    let bunker = logic
        .create_object("AuthoredBunkerRider", Team::China, Vec3::ZERO)
        .expect("bunker");
    logic.attach_overlord_portable_occupant(tank, bunker);
    let rider = logic
        .create_object("ChinaRedguard", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("rider");
    {
        let o = logic.host_object_mut(bunker).unwrap();
        assert!(o.add_occupant(rider), "bunker must accept infantry");
    }
    {
        let r = logic.host_object_mut(rider).unwrap();
        r.transit.contained_by = Some(bunker);
        r.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 150.0,
                reload_time: 0.1,
                last_fire_time: -10.0,
                projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                ..crate::game_logic::Weapon::default()
            },
        );
    }
    let victim = logic
        .create_object("UsaRanger", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("victim");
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
        "bunker infantry must fire (before={hp_before} after={hp_after})"
    );
    assert!(
        logic.host_object(bunker).unwrap().transit.passengers.passengers_allowed_to_fire,
        "authored bunker allows passengers to fire"
    );
}

/// C++ TransportContain::isPassengerAllowedToFire — vehicles ride silent.
#[test]
fn combat_chinook_vehicle_rider_does_not_fire() {
    let mut logic = GameLogic::new();
    let mut chinook = ThingTemplate::new("AirF_AmericaVehicleChinook");
    chinook
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    crate::game_logic::host_combat_chinook::author_combat_chinook_contain(&mut chinook);
    logic
        .definitions.templates
        .insert("AirF_AmericaVehicleChinook".to_string(), chinook);
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(250.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".to_string(), humvee);
    let mut enemy = ThingTemplate::new("GLAVehicleTechnical");
    enemy
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("GLAVehicleTechnical".to_string(), enemy);

    let bird = logic
        .create_object(
            "AirF_AmericaVehicleChinook",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("chinook");
    {
        let frame = logic.get_current_frame() as u32;
        let c = logic.host_object_mut(bird).unwrap();
        c.install_combat_chinook_transport(frame);
    }
    let rider = logic
        .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee");
    {
        let o = logic.host_object_mut(bird).unwrap();
        assert!(o.add_occupant(rider), "Combat Chinook admits vehicles");
    }
    {
        let r = logic.host_object_mut(rider).unwrap();
        r.transit.contained_by = Some(bird);
        r.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            last_fire_time: -10.0,
            reload_time: 0.1,
            range: 150.0,
            damage: 40.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
    }
    let victim = logic
        .create_object("GLAVehicleTechnical", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("victim");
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
        (hp_after - hp_before).abs() < 0.01,
        "vehicle rider must not fire out of Combat Chinook (before={hp_before} after={hp_after})"
    );
}

/// C++ onSubdualChange → orderAllPassengersToIdle.
#[test]
fn subdued_transport_stops_passenger_fire() {
    let mut logic = GameLogic::new();
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(240.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".to_string(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(120.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".to_string(), ranger);
    let mut enemy = ThingTemplate::new("GLARebel");
    enemy
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    logic.definitions.templates.insert("GLARebel".to_string(), enemy);

    let truck = logic
        .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee");
    {
        let t = logic.host_object_mut(truck).unwrap();
        t.transit.passengers.passengers_allowed_to_fire = true;
    }
    let rider = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ranger");
    {
        let o = logic.host_object_mut(truck).unwrap();
        assert!(o.add_occupant(rider), "humvee must accept infantry");
    }
    {
        let r = logic.host_object_mut(rider).unwrap();
        r.transit.contained_by = Some(truck);
        r.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(
            r,
            crate::game_logic::Weapon {
            last_fire_time: -10.0,
            reload_time: 0.1,
            range: 150.0,
            damage: 10.0,
            projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
            ..crate::game_logic::Weapon::default()
        },
        );
    }
    let victim = logic
        .create_object("GLARebel", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("victim");
    let hp_before = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    logic.set_current_frame(30);
    logic
        .try_transport_passenger_fire_with_effects(
            rider,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("transport passenger fire");
    let hp_after_open = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after_open < hp_before - 0.01,
        "unjammed Humvee passengers must fire (before={hp_before} after={hp_after_open})"
    );

    {
        let (t, health_events) = logic.host_object_and_health_events_mut(truck).unwrap();
        t.set_disabled_subdued(
            true,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let r = logic.host_object_mut(rider).unwrap();
        if let Some(w) = r.armament.weapon.as_mut() {
            w.last_fire_time = -10.0;
        }
    }
    logic.set_current_frame(60);
    logic
        .try_transport_passenger_fire_with_effects(
            rider,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("transport passenger fire");
    let hp_after_jam = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    assert!(
        (hp_after_jam - hp_after_open).abs() < 0.01,
        "subdued Humvee must stop passenger fire (open={hp_after_open} jammed={hp_after_jam})"
    );
}
