//! AIUpdate privateEnter/Exit/Evacuate through the actual borrowed script walk.
use super::named_command_test_support::{execute, named_infantry, world_with};
use crate::fixture_content::FixtureObject;
use super::*;
use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};
use generals_sim::scripting::program::ScriptActionType;

/// The named world plus this file's authored one-seat infantry transport and
/// a STEALTH_GARRISON passenger.
fn world() -> (GameLogic, ObjectId, ObjectId) {
    world_with(
        &[
            FixtureObject::new("OwnedExitTransport")
                .kind_of("VEHICLE")
                .health(300.0)
                .module("Behavior = AIUpdateInterface ModuleTag_AI\nEnd")
                .module(
                    "Behavior = TransportContain ModuleTag_Contain\n Slots = 1\n AllowInsideKindOf = INFANTRY\nEnd",
                ),
            FixtureObject::new("SlowDoorTransport")
                .kind_of("VEHICLE")
                .health(300.0)
                .module("Behavior = AIUpdateInterface ModuleTag_AI\nEnd")
                .module(
                    "Behavior = TransportContain ModuleTag_Contain\n Slots = 2\n AllowInsideKindOf = INFANTRY\n ExitDelay = 250\nEnd",
                ),
            named_infantry("HiddenExitPassenger").kind_of("STEALTH_GARRISON"),
        ],
        &[],
        "",
    )
}

fn transport(world: &mut GameLogic) -> ObjectId {
    let id = world
        .create_object_for_player("OwnedExitTransport", 1, Vec3::new(70.0, 0.0, 70.0))
        .unwrap();
    world.host_object_mut(id).unwrap().identity.name = "NamedTransport".into();
    id
}

fn load(world: &mut GameLogic, passenger: ObjectId, container: ObjectId) {
    assert!(
        world
            .host_object_mut(container)
            .unwrap()
            .add_occupant(passenger)
    );
    let frame = world.timing.frame;
    let (rider, fixture_partition_rider) = world.host_object_and_partition_mut(passenger).unwrap();
    rider.set_contained_by_with_partition_owner(Some(container), true, fixture_partition_rider);
    rider.set_ai_state(
        AIState::Garrisoned,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    rider.set_status_stealthed(true);
    rider.set_status_detected(false);
}

fn evacuate(world: &mut GameLogic) {
    assert_eq!(
        execute(
            world,
            &[(ScriptActionType::NamedExitAll, "NamedTransport", "")]
        ),
        1
    );
}

#[test]
fn enter_rejected_noncontainer_preserves_ai_after_script_preparation() {
    let (mut a, id, target) = world();
    let (b, foreign, _) = world();
    assert_eq!(id, foreign);
    let old = Vec3::new(250.0, 0.0, 250.0);
    let frame = a.timing.frame;
    let (unit, attack_events) = a.host_object_and_attack_events_mut(id).unwrap();
    unit.set_target(
        Some(target),
        frame,
        attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_ai_state(
        AIState::AttackMoving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.motion.navigation.pending_move = Some(old);
    unit.orders.last_command_source = 99;
    assert_eq!(
        execute(
            &mut a,
            &[(
                ScriptActionType::NamedEnterNamed,
                "NamedUnit",
                "NamedTarget"
            )]
        ),
        1
    );
    let unit = a.host_object(id).unwrap();
    assert_eq!(unit.ai_state(), AIState::AttackMoving);
    assert_eq!(unit.targeting.target, Some(target));
    assert_eq!(unit.motion.navigation.pending_move, Some(old));
    assert_eq!(unit.orders.last_command_source, 99);
    assert_eq!(unit.motion.navigation.formation_id, 19);
    assert_eq!(b.host_object(foreign).unwrap().motion.navigation.formation_id, 19);
}

#[test]
fn enter_command_ignores_capacity_but_arrival_rechecks_it() {
    let (mut a, original, _) = world();
    // CPP ThingTemplate defaults TransportSlotCount to zero. A normal
    // transport rider must explicitly author a positive slot count even when
    // the command bypasses the current capacity check.
    a.definitions.templates
        .get_mut("OwnedNamedInfantry")
        .unwrap()
        .transport.transport_slot_count = Some(1);
    a.host_object_mut(original).unwrap().identity.name.clear();
    let id = a
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    a.host_object_mut(id).unwrap().identity.name = "NamedUnit".into();
    let container = transport(&mut a);
    let occupant = a
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::ZERO)
        .unwrap();
    load(&mut a, occupant, container);
    assert!(!a.can_unit_enter_normal_target(id, container));
    assert!(a.can_unit_enter_script_target(id, container));
    assert_eq!(
        execute(
            &mut a,
            &[(
                ScriptActionType::NamedEnterNamed,
                "NamedUnit",
                "NamedTransport"
            )]
        ),
        1
    );
    assert_eq!(a.host_object(id).unwrap().ai_state(), AIState::Entering);
    a.set_fixture_object_position(id, Vec3::new(70.0, 0.0, 70.0));
    let _ = a.update_support_states(&[id], 1.0 / 30.0);
    assert_eq!(a.host_object(id).unwrap().transit.contained_by, None);
    assert_eq!(
        a.host_object(container).unwrap().contained_units(),
        vec![occupant]
    );
}

#[test]
fn false_evacuation_orders_passenger_without_detection_or_instant_unload() {
    let (mut a, id, _) = world();
    let (mut b, foreign, _) = world();
    let container = transport(&mut a);
    let foreign_container = transport(&mut b);
    assert_eq!(container, foreign_container);
    load(&mut a, id, container);
    load(&mut b, foreign, foreign_container);
    evacuate(&mut a);
    let rider = a.host_object(id).unwrap();
    assert_eq!(rider.ai_state(), AIState::Exiting);
    assert_eq!(rider.targeting.target, Some(container));
    assert_eq!(rider.transit.contained_by, Some(container));
    assert!(rider.status.stealthed);
    assert!(!rider.status.detected);
    assert_eq!(
        rider.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(
        b.host_object(foreign).unwrap().ai_state(),
        AIState::Garrisoned
    );
    let _ = a.update_support_states(&[id], 1.0 / 30.0);
    assert_eq!(a.host_object(id).unwrap().transit.contained_by, None);
    assert!(
        a.host_object(container)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert_eq!(
        b.host_object(foreign).unwrap().transit.contained_by,
        Some(foreign_container)
    );
}

#[test]
#[ignore = "requires an installed retail Zero Hour game via GENERALS_RETAIL_CONTENT_ROOT"]
fn retail_shell_chinook_unloads_all_four_riders_before_script_deletes_it() {
    use crate::parallel_harness::RetailWorldDefinitions;
    use std::collections::BTreeSet;

    let defs = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
    let mut world = defs.boot_skirmish_world().expect("fresh world with retail definitions");
    world
        .with_own_services_mut(|world| {
            world.start_new_game(GameMode::Shell)?;
            assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
            Ok::<_, String>(())
        })
        .unwrap();

    let mut aircraft = None;
    let mut boarded = BTreeSet::new();
    let mut unloaded = BTreeSet::new();
    let mut last = None::<Vec3>;
    let mut departure_distance = 0.;
    for _ in 0..1000 {
        world.with_own_services_mut(GameLogic::update);
        if aircraft.is_none() {
            aircraft = world.host_objects().registered().find_map(|(&id, object)| {
                (object.identity.name == "Chinook1").then_some(id)
            });
        }
        let Some(id) = aircraft else {
            continue;
        };
        let Some(chinook) = world.host_object(id) else {
            assert_eq!(boarded.len(), 4, "the retail reinforcement team boarded");
            assert_eq!(unloaded, boarded, "all riders exited before the authored deletion");
            assert!(departure_distance > 1., "no lateral climb after unload: {departure_distance}");
            eprintln!("Chinook translated {departure_distance} while climbing");
            eprintln!("ShellMapMD deleted the empty Chinook at logic frame {}", world.get_current_frame());
            return;
        };
        let pos = chinook.get_position();
        if let Some(previous) = last.replace(pos)
            && !unloaded.is_empty() && pos.y > previous.y
            && chinook.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                ai.flight_status == generals_sim::chinook::ChinookFlightStatus::TakingOff
            })
        {
            departure_distance += (pos.x - previous.x).hypot(pos.z - previous.z);
        }
        boarded.extend(chinook.contained_units());
        unloaded.extend(boarded.iter().copied().filter(|rider| {
            world.host_object(*rider).is_some_and(|rider| {
                rider.is_alive() && rider.transit.contained_by.is_none()
            })
        }));
    }
    panic!("retail ShellMapMD did not complete its scripted Chinook sequence");
}

#[test]
fn shell_named_move_replays_after_chinook_takeoff() {
    use generals_sim::chinook::{ChinookAi, ChinookAiState, ChinookFlightStatus};

    let (mut world, _, _) = world();
    let transport = transport(&mut world);
    let mut terrain = game_engine::map_data::MapData::new();
    terrain.width = 64;
    terrain.height = 64;
    terrain.heightmap = vec![0; 64 * 64];
    terrain.waypoints.push(game_engine::map_data::MapWaypoint {
        id: 7,
        name: "DropOffPoint".into(),
        location: Vec3::new(110.0, 120.0, 0.0),
        path_label1: String::new(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    world.services.world_services.terrain().write().unwrap().load_map_data(terrain);

    let mut ai = ChinookAi::new_vanilla([70.0, 70.0, 0.0]);
    ai.state = ChinookAiState::TakingOff;
    ai.flight_status = ChinookFlightStatus::TakingOff;
    ai.dest = [70.0, 70.0, 30.0];
    world.host_object_mut(transport).unwrap().aircraft.chinook_ai = Some(Box::new(ai));

    assert_eq!(
        execute(
            &mut world,
            &[(ScriptActionType::MoveNamedUnitTo, "NamedTransport", "DropOffPoint")]
        ),
        1
    );
    let unit = world.host_object(transport).unwrap();
    assert!(unit.movement.path.is_empty());
    assert_eq!(unit.motion.navigation.requested_destination, None);
    assert_eq!(unit.aircraft.chinook_ai.as_ref().unwrap().dest, [70.0, 70.0, 30.0]);

    // Arrival at the vertical takeoff target finishes before the saved
    // horizontal movement order is admitted on the next tick.
    world.set_fixture_object_position(transport, Vec3::new(70.0, 30.0, 70.0));
    world.tick_chinook_ai(1.0 / 30.0).unwrap();
    let unit = world.host_object(transport).unwrap();
    assert_eq!(unit.aircraft.chinook_ai.as_ref().unwrap().flight_status, ChinookFlightStatus::Flying);
    assert_eq!(unit.motion.navigation.requested_destination, None);
    world.tick_chinook_ai(1.0 / 30.0).unwrap();
    assert_eq!(
        world.host_object(transport).unwrap().motion.navigation.requested_destination,
        Some(Vec3::new(110.0, 0.0, 120.0))
    );
}

#[test]
fn shell_named_exit_orders_a_busy_airborne_chinook_to_land_before_riders_exit() {
    check_chinook_exit_after_restore(false);
    check_chinook_exit_after_restore(true);
}

fn check_chinook_exit_after_restore(occupied: bool) {
    use generals_sim::chinook::{ChinookAi, ChinookFlightStatus};

    let (mut receiving, rider, bystander) = world();
    // The named fixture spawns a second infantryman at the transport's exact
    // coordinates. AI loadPostProcess restores his idle ground reservation.
    if !occupied {
        receiving.set_fixture_object_position(bystander, Vec3::new(170., 0., 170.));
    }
    let transport = transport(&mut receiving);
    load(&mut receiving, rider, transport);
    receiving.set_fixture_object_position(transport, Vec3::new(70.0, 100.0, 70.0));
    {
        let object = receiving.host_object_mut(transport).unwrap();
        object.aircraft.chinook_ai = Some(Box::new(ChinookAi::new_vanilla([70.0, 70.0, 100.0])));
        object.status.moving = true;
        object.movement.set_path_coords(vec![
            Vec3::new(70.0, 100.0, 70.0),
            Vec3::new(90.0, 100.0, 90.0),
        ]);
    }

    // ShellMapMD's "Drop Off Guys 2" issues NAMED_EXIT_ALL regardless of
    // whether the Chinook finished its earlier MOVE_NAMED_UNIT_TO.
    evacuate(&mut receiving);
    let aircraft = receiving.host_object(transport).unwrap();
    assert_eq!(
        aircraft.aircraft.chinook_ai.as_ref().unwrap().flight_status,
        ChinookFlightStatus::Landing,
        "ChinookAIUpdate queues AICMD_EVACUATE and interrupts flight to land"
    );
    assert!(aircraft.movement.path.is_empty());
    assert_eq!(
        receiving.host_object(rider).unwrap().ai_state(),
        AIState::Garrisoned
    );

    // Save while the script command is still queued in the aircraft.
    let builder = SnapshotBuilder::new();
    let bytes =
        generals_save::codec::encode(&builder.create_world_snapshot(&receiving).unwrap()).unwrap();
    let snapshot: WorldSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    let (mut restored, _, _) = world();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();

    let dest = aircraft.aircraft.chinook_ai.as_ref().unwrap().dest;
    for (world, must_divert) in [(&mut receiving, false), (&mut restored, occupied)] {
        world.set_fixture_object_position(transport, Vec3::new(dest[0], dest[2], dest[1]));
        if must_divert {
            world.tick_chinook_ai(1.0 / 30.0).unwrap();
            let ai = world.host_object(transport).unwrap().aircraft.chinook_ai.as_ref().unwrap();
            assert_eq!(ai.flight_status, ChinookFlightStatus::Landing);
            assert_eq!(world.host_object(rider).unwrap().ai_state(), AIState::Garrisoned);
            assert!(ai.pad_search_applied);
            assert_ne!(ai.dest, dest);
            let [x, z, y] = ai.dest;
            world.set_fixture_object_position(transport, Vec3::new(x, y, z));
        }
        world.tick_chinook_ai(1.0 / 30.0).unwrap();
        assert_eq!(world.host_object(rider).unwrap().ai_state(), AIState::Garrisoned);
        world.tick_chinook_ai(1.0 / 30.0).unwrap();
        let passenger = world.host_object(rider).unwrap();
        assert_eq!(passenger.ai_state(), AIState::Exiting);
        assert_eq!(passenger.transit.contained_by, Some(transport));
        assert!(!passenger.status.detected);
        world.timing.frame += 1;
        let _ = world.update_support_states(&[rider], 1.0 / 30.0);
        assert_eq!(world.host_object(rider).unwrap().transit.contained_by, None);
    }
}

#[test]
fn subdued_and_missing_ai_passengers_do_not_receive_exit() {
    let (mut a, id, _) = world();
    let container = transport(&mut a);
    load(&mut a, id, container);
    a.host_object_mut(container)
        .unwrap()
        .set_status_disabled_subdued(true);
    evacuate(&mut a);
    assert_eq!(a.host_object(id).unwrap().ai_state(), AIState::Garrisoned);
    assert_eq!(a.host_object(id).unwrap().transit.contained_by, Some(container));
}

#[test]
fn pending_exit_survives_world_snapshot_and_busy_door() {
    let (mut a, id, _) = world();
    let container = transport(&mut a);
    load(&mut a, id, container);
    a.timing.frame = 10;
    a.host_object_mut(container).unwrap().transit.passengers.frame_exit_not_busy = 20;
    evacuate(&mut a);
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&a).unwrap();
    let (mut b, _, _) = world();
    transport(&mut b);
    builder.restore_from_snapshot(&snapshot, &mut b).unwrap();
    for owner in [&mut a, &mut b] {
        assert_eq!(owner.host_object(id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(owner.host_object(id).unwrap().targeting.target, Some(container));
        assert_eq!(
            owner.host_object(id).unwrap().orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
        );
        owner.timing.frame = 19;
        let _ = owner.update_support_states(&[id], 1.0 / 30.0);
        assert_eq!(owner.host_object(id).unwrap().transit.contained_by, Some(container));
        owner.timing.frame = 20;
        let _ = owner.update_support_states(&[id], 1.0 / 30.0);
        assert_eq!(owner.host_object(id).unwrap().transit.contained_by, None);
    }
    assert_eq!(
        a.host_object(id).unwrap().ai_state(),
        b.host_object(id).unwrap().ai_state()
    );
    assert_eq!(
        a.host_object(id).unwrap().get_position(),
        b.host_object(id).unwrap().get_position()
    );
}

#[test]
fn malformed_exit_goal_cannot_remove_a_different_containers_passenger() {
    let (mut a, id, _) = world();
    let container = transport(&mut a);
    load(&mut a, id, container);
    evacuate(&mut a);
    let frame = a.timing.frame;
    {
        let (object, attack_events) = a.host_object_and_attack_events_mut(id).unwrap();
        object.set_target(
            Some(id),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    };
    let _ = a.update_support_states(&[id], 1.0 / 30.0);
    assert_eq!(a.host_object(id).unwrap().transit.contained_by, Some(container));
    assert_eq!(
        a.host_object(container).unwrap().contained_units(),
        vec![id]
    );
}

#[test]
fn false_evacuation_preserves_stealth_garrison_detection_flags() {
    let (mut owner, _, _) = world();
    let container = transport(&mut owner);
    let rider = owner
        .create_object_for_player("HiddenExitPassenger", 1, Vec3::ZERO)
        .unwrap();
    load(&mut owner, rider, container);
    evacuate(&mut owner);
    let object = owner.host_object(rider).unwrap();
    assert!(object.status.stealthed);
    assert!(!object.status.detected);
    assert_eq!(object.ai_state(), AIState::Exiting);
}

#[test]
fn passenger_exit_waits_for_the_previous_riders_transport_door() {
    let (mut owner, first, _) = world();
    let container = owner
        .create_object_for_player("SlowDoorTransport", 1, Vec3::new(70.0, 0.0, 70.0))
        .unwrap();
    owner.host_object_mut(container).unwrap().identity.name = "NamedTransport".into();
    let second = owner
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::ZERO)
        .unwrap();
    load(&mut owner, first, container);
    load(&mut owner, second, container);
    evacuate(&mut owner);
    assert_eq!(
        owner.host_object(container).unwrap().contained_units(),
        vec![first, second]
    );
    owner.timing.frame = 10;
    let _ = owner.update_support_states(&[first, second], 1.0 / 30.0);
    assert_eq!(owner.host_object(first).unwrap().transit.contained_by, None);
    assert_eq!(
        owner.host_object(second).unwrap().transit.contained_by,
        Some(container)
    );
    assert_eq!(
        owner.host_object(second).unwrap().ai_state(),
        AIState::Exiting
    );
    let next = owner.host_object(container).unwrap().transit.passengers.frame_exit_not_busy;
    assert_eq!(next, 18, "a quarter second between passengers");
    owner.timing.frame = next;
    let _ = owner.update_support_states(&[second], 1.0 / 30.0);
    assert_eq!(owner.host_object(second).unwrap().transit.contained_by, None);
}

#[test]
fn named_exit_during_chinook_takeoff_waits_for_the_current_flight_transition() {
    use generals_sim::chinook::{ChinookAi, ChinookAiState, ChinookFlightStatus};

    let (mut world, rider, _) = world();
    let transport = transport(&mut world);
    load(&mut world, rider, transport);
    let at_takeoff_target = Vec3::new(70.0, 30.0, 70.0);
    world.set_fixture_object_position(transport, at_takeoff_target);
    let mut ai = ChinookAi::new_vanilla([70.0, 70.0, 0.0]);
    ai.state = ChinookAiState::TakingOff;
    ai.flight_status = ChinookFlightStatus::TakingOff;
    ai.dest = [70.0, 70.0, 30.0];
    world.host_object_mut(transport).unwrap().aircraft.chinook_ai = Some(Box::new(ai));

    evacuate(&mut world);
    let flight_state = |world: &GameLogic| {
        world.host_object(transport).unwrap().aircraft.chinook_ai.as_ref().unwrap().flight_status
    };
    assert_eq!(flight_state(&world), ChinookFlightStatus::TakingOff);
    world.tick_chinook_ai(1.0 / 30.0).unwrap();
    assert_eq!(flight_state(&world), ChinookFlightStatus::Flying);
    world.tick_chinook_ai(1.0 / 30.0).unwrap();
    assert_eq!(flight_state(&world), ChinookFlightStatus::Landing);
    assert_eq!(world.host_object(rider).unwrap().ai_state(), AIState::Garrisoned);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn enter_group_preparation_does_not_write_foreign_core_object_with_same_id() {
    super::sequential_actor_tests::isolated(
        module_path!(),
        "enter_group_preparation_does_not_write_foreign_core_object_with_same_id",
        || {
            let (mut world, id, _) = world();
            let mut foreign = gamelogic::object::Object::new_raw(
                std::sync::Arc::new(gamelogic::common::DefaultThingTemplate::new(
                    "ForeignCoreOwner".into(),
                )),
                id.0,
                generals_sim::object::ObjectStatusMaskType::NONE,
                None,
            );
            foreign.enter_group(&gamelogic::ai::AIGroup::new(913));
            let foreign = std::sync::Arc::new(std::sync::RwLock::new(foreign));
            gamelogic::object::registry::OBJECT_REGISTRY.register_object(id.0, &foreign);
            assert_eq!(
                execute(
                    &mut world,
                    &[(
                        ScriptActionType::NamedEnterNamed,
                        "NamedUnit",
                        "NamedTarget"
                    )]
                ),
                1
            );
            assert_eq!(world.host_object(id).unwrap().motion.navigation.formation_id, 19);
            assert_eq!(
                foreign.read().unwrap().get_group_id(),
                Some(913),
                "only the driving host owner leaves its group"
            );
            gamelogic::object::registry::OBJECT_REGISTRY.unregister_object(id.0);
        },
    );
}
