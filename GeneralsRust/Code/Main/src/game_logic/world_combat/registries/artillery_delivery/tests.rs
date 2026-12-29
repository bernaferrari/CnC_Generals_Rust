use super::*;
use crate::command_system::SpecialPowerType;
use crate::game_logic::special_power_strikes::HostStrikePhase;
use crate::save_load::snapshot::{ WorldSnapshot};
use crate::save_load::{SnapshotBuilder};
// Map admission owns neutral0 and the synthetic ReplayObserver at the low
// indices. Direct fixture participants use high valid indices, matching the
// established map-fixture convention.
const OWNER_PLAYER: u32 = 14;
const TARGET_PLAYER: u32 = 15;

fn world() -> GameLogic {
    world_with_delays(0, 0)
}

fn world_with_delays(door_delay_ms: u32, drop_delay_ms: u32) -> GameLogic {
    world_with_carrier(door_delay_ms, drop_delay_ms, None)
}

fn world_with_carrier(
    door_delay_ms: u32,
    drop_delay_ms: u32,
    start_at_max_speed: Option<bool>,
) -> GameLogic {
    world_with_delivery_carrier(door_delay_ms, drop_delay_ms, start_at_max_speed, "Yes")
}

fn world_with_delivery_carrier(
    door_delay_ms: u32,
    drop_delay_ms: u32,
    start_at_max_speed: Option<bool>,
    self_destruct: &str,
) -> GameLogic {
    use crate::assets::ini_template_loader::{
        WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
    };
    let (physics, altitude_settings, preferred_height) = if start_at_max_speed.is_some() {
        (
            "Behavior = PhysicsBehavior CarrierPhysics
 Mass = 2
 End",
            "MinSpeed = 150
 MinTurnSpeed = 70
 PreferredHeight = 500
 Lift = 120
 AllowAirborneMotiveForce = Yes
 ZAxisBehavior = SURFACE_RELATIVE_HEIGHT",
            "Yes",
        )
    } else {
        (
            "",
            "MinSpeed = 0.01
MinTurnSpeed = 0.01",
            "No",
        )
    };
    let inherit_velocity = if start_at_max_speed.is_some() {
        "Yes"
    } else {
        "No"
    };
    let max_speed = if start_at_max_speed == Some(true) {
        "Yes"
    } else {
        "No"
    };
    let mut world = GameLogic::new();
    world.override_world_size(1000.0, 1000.0);
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(&format!(
            "Locomotor TestPayloadFlight
 Surfaces = AIR
 Speed = 450
 MinSpeed = 0.01
 Acceleration = 600
 TurnRate = 360
 Appearance = THRUST
End
Locomotor TestArtilleryCarrierFlight
 Surfaces = AIR
 Speed = 150
 Acceleration = 80
 TurnRate = 200
 Appearance = WINGS
 {altitude_settings}
End"
        ))
        .unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world
        .admit_object_ini_sources([(
            "artillery-delivery.ini".into(),
            format!(
                "
Object TestArtilleryCaster
 KindOf = STRUCTURE
 Behavior = OCLSpecialPower Artillery
  SpecialPowerTemplate = SuperweaponArtilleryBarrage
  OCL = TestArtilleryDelivery
  CreateLocation = CREATE_AT_EDGE_FARTHEST_FROM_TARGET
 End
End
Object TestArtilleryCarrier
 KindOf = AIRCRAFT VEHICLE
 Locomotor = SET_NORMAL TestArtilleryCarrierFlight
 {physics}
 Behavior = DeliverPayloadAIUpdate Delivery
  DoorDelay = {door_delay_ms}
 End
 Draw = W3DModelDraw CarrierDraw
  DefaultConditionState
   Model = TestCarrier
  End
 End
 Body = ActiveBody CarrierBody
  MaxHealth = 600
  InitialHealth = 600
 End
End
Object TestArtilleryShell
 KindOf = PROJECTILE
 Body = ActiveBody ShellBody
  MaxHealth = 50
  InitialHealth = 50
 End
 Behavior = PhysicsBehavior ShellPhysics
  Mass = 1
 End
 Behavior = MissileAIUpdate ShellFlight
  FuelLifetime = 10000
  DetonateOnNoFuel = Yes
  InitialVelocity = 60
  DistanceToTargetBeforeDiving = 500
  DistanceToTargetForLock = 25
 End
 Locomotor = SET_NORMAL TestPayloadFlight
End
Object TestArtilleryFlightTower
 KindOf = STRUCTURE AIRCRAFT_PATH_AROUND
 Geometry = Cylinder
 GeometryIsSmall = No
 GeometryMajorRadius = 32
 GeometryMinorRadius = 32
 GeometryHeight = 100
 Body = ActiveBody TowerBody
  MaxHealth = 800
  InitialHealth = 800
 End
End
Object TestArtilleryVictim
 KindOf = VEHICLE
 Body = ActiveBody VictimBody
  MaxHealth = 500
  InitialHealth = 500
 End
End
"
            ),
        )])
        .unwrap();
    let mut weapons = Default::default();
    assert_eq!(
        parse_weapon_definitions_ini_into(
            &mut weapons,
            "
Weapon TestArtilleryWarhead
 PrimaryDamage = 105
 PrimaryDamageRadius = 50
 RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
 DamageType = EXPLOSION
 WeaponSpeed = 99999
End
",
            WeaponDefinitionLoadType::Normal
        ),
        1
    );
    world
        .admit_receiving_weapon_snapshot(weapons.into_iter().collect())
        .unwrap();
    world
        .admit_object_creation_list_sources([format!(
            "
ObjectCreationList TestArtilleryDelivery
 DeliverPayload
  Transport = TestArtilleryCarrier
  FormationSize = 1
  StartAtPreferredHeight = {preferred_height}
  StartAtMaxSpeed = {max_speed}
  DeliveryDistance = 100
  DropDelay = {drop_delay_ms}
  VisiblePayloadTemplateName = TestArtilleryShell
  VisiblePayloadWeaponTemplate = TestArtilleryWarhead
  VisibleSubObjectBaseName = Bomb
  VisibleNumBones = 1
  VisibleItemsDroppedPerInterval = 1
  InheritTransportVelocity = {inherit_velocity}
  SelfDestructObject = {self_destruct}
 End
End
"
        )])
        .unwrap();
    world.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
    world.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
    world
}

fn activate(world: &mut GameLogic, aim: Vec3) -> (u32, ObjectId, ObjectId) {
    let caster = world
        .create_object_for_player("TestArtilleryCaster", OWNER_PLAYER, Vec3::ZERO)
        .unwrap();
    let victim = world
        .create_object_for_player("TestArtilleryVictim", TARGET_PLAYER, aim)
        .unwrap();
    let strike = world
        .queue_special_power_strike(&SpecialPowerType::Artillery, caster, aim)
        .unwrap();
    let carrier = world
        .objects
        .registered()
        .find(|(_, object)| object.aircraft.flights.artillery_barrage_transport.is_some())
        .map(|(&id, _)| id)
        .expect("one carrier from the receiving OCL");
    assert_eq!(
        world.objects[&carrier].identity.template_name,
        "TestArtilleryCarrier"
    );
    (strike, carrier, victim)
}

#[test]
fn authored_artillery_release_follows_carrier_through_save_load_and_destruction() {
    let aim = Vec3::new(80.0, 0.0, 50.0);
    let mut world = world();
    let (strike, carrier, victim) = activate(&mut world, aim);
    let approach = world.objects[&carrier].get_position();
    assert!(approach.y >= 300.0);
    world.timing.frame = 30;
    world.update_artillery_barrage_flights().unwrap();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let decoded = WorldSnapshot::from_bytes(&bytes).unwrap();

    let mut restored = self::world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();

    let _ = world.mark_object_for_destruction(carrier, None);
    world.process_destroy_list();
    for frame in 31..420 {
        world.timing.frame = frame;
        world.update_special_power_strikes().unwrap();
        world.update_artillery_barrage_flights().unwrap();
    }
    assert!(world.weapons.combat_system.get_projectiles().is_empty());
    assert_eq!(world.objects[&victim].active_body_ledger.health.current, 500.0);
    assert_eq!(
        world.special_ops.special_power_strikes.get(strike).unwrap().phase,
        HostStrikePhase::Cancelled
    );

    let mut shell = None;
    for frame in 31..420 {
        restored.timing.frame = frame;
        restored.update_special_power_strikes().unwrap();
        assert_eq!(restored.objects[&victim].active_body_ledger.health.current, 500.0);
        restored.update_artillery_barrage_flights().unwrap();
        if let Some((&id, projectile)) = restored.weapons.combat_system.get_projectiles().iter().next() {
            assert_eq!(projectile.target_position, aim);
            assert_eq!(projectile.historic_weapon_key, "TestArtilleryWarhead");
            assert!(projectile.position.y >= 300.0);
            assert!(projectile.missile_motion.is_some());
            assert_eq!(restored.objects[&id].work.producer_id, Some(carrier));
            assert_eq!(restored.objects[&id].owner_player_id, Some(OWNER_PLAYER));
            assert!(
                restored.objects[&carrier]
                    .display.appearance.sub_object_visibility
                    .is_hidden("Bomb01")
            );
            shell = Some(id);
            break;
        }
    }
    let shell = shell.expect("restored carrier releases one authored missile");
    restored.timing.frame += 1;
    restored.update_artillery_barrage_flights().unwrap();
    restored.process_destroy_list();
    assert!(restored.objects.get(&carrier).is_none());
    assert!(
        restored
            .weapons.combat_system
            .get_projectiles()
            .contains_key(&shell)
    );
    for _ in 0..400 {
        restored.timing.frame += 1;
        restored
            .update_owned_projectile_impacts(1.0 / 30.0)
            .unwrap();
        restored.update_special_power_strikes().unwrap();
        restored.update_artillery_barrage_flights().unwrap();
    }
    let result = restored.special_ops.special_power_strikes.get(strike).unwrap();
    assert_eq!(result.phase, HostStrikePhase::Completed);
    assert_eq!(result.result.multi_strike_applied, 1);
    assert_eq!(restored.special_ops.deliveries.artillery_barrage.shells_dropped, 1);
    assert!(result.result.total_damage_applied <= 105.0);
}

#[test]
fn authored_delivery_waits_for_the_door_and_drop_interval_across_save() {
    use crate::game_logic::host_enum_table_residual::{
        door_1_closing_model_bit, door_1_opening_model_bit,
    };

    let aim = Vec3::new(80.0, 0.0, 50.0);
    let mut source = world_with_delays(70, 170);
    let (_, carrier, _) = activate(&mut source, aim);
    source.set_fixture_object_position(carrier, aim + Vec3::new(40.0, 300.0, 0.0));

    let opening = 1u128 << door_1_opening_model_bit();
    let closing = 1u128 << door_1_closing_model_bit();
    source.timing.frame = 60;
    source.update_artillery_barrage_flights().unwrap();
    assert_eq!(
        source.objects[&carrier].model_condition_bits & (opening | closing),
        opening
    );
    assert!(
        source.weapons.combat_system.get_projectiles().is_empty(),
        "Approach only enters Delivering"
    );

    source.timing.frame = 61;
    source.update_artillery_barrage_flights().unwrap();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let mut saved = WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = world_with_delays(70, 170);
    builder
        .restore_from_snapshot(&saved, &mut restored)
        .unwrap();

    for frame in 62..=71 {
        for world in [&mut source, &mut restored] {
            world.timing.frame = frame;
            world.update_artillery_barrage_flights().unwrap();
            let object = &world.objects[&carrier];
            assert_eq!(
                world.weapons.combat_system.get_projectiles().len(),
                usize::from(frame >= 64),
                "release on frame 64 after three waiting updates"
            );
            assert_eq!(
                object.model_condition_bits & (opening | closing),
                if frame < 71 { opening } else { closing },
                "door on frame {frame}"
            );
            assert_eq!(object.is_alive(), frame < 71, "carrier on frame {frame}");
            assert!(
                !object.status.on_die_started,
                "HeadOffMap destroys the carrier directly"
            );
        }
    }
    restored.process_destroy_list();
    assert!(!restored.objects.contains_key(&carrier));
    assert_eq!(restored.weapons.combat_system.get_projectiles().len(), 1);
}

fn flat_recovery_map(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("ArtilleryRecovery.map");
    let mut map = game_engine::common::system::DataChunkOutput::new();
    map.open_data_chunk("HeightMapData", 4);
    for field in [41, 41, 2, 1, 34, 36, 1681] {
        map.write_int(field);
    }
    for _ in 0..1681 {
        map.write_byte(32);
    }
    map.close_data_chunk();
    std::fs::write(&path, map.into_ckmp_bytes()).unwrap();
    path
}

#[test]
fn authored_artillery_recovers_at_the_active_edge_after_loading_off_map() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "authored_artillery_recovers_at_the_active_edge_after_loading_off_map",
        || {
            use crate::save_load::SaveFileManager;
            let temp = tempfile::tempdir().unwrap();
            let path = flat_recovery_map(temp.path());

            let prepare = |path: &str| {
                let mut world = world();
                assert!(world.load_map(path));
                world.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
                world.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
                world
            };
            let mut source = prepare(path.to_str().unwrap());
            let aim = Vec3::new(80.0, 0.0, 82.0);
            let (_, carrier, _) = activate(&mut source, aim);
            let mut peer = prepare(path.to_str().unwrap());
            let (_, peer_carrier, _) = activate(&mut peer, aim);
            assert_eq!(peer_carrier, carrier);
            let peer_position = peer.objects[&carrier].get_position();

            // Active edge x=340, original full CKMP border edge x=390.
            // The first failed drop is still inside the full border.
            source.timing.frame = 60;
            source.set_fixture_object_position(carrier, aim + Vec3::new(40.0, 300.0, 0.0));
            source.update_artillery_barrage_flights().unwrap();
            source.timing.frame = 61;
            source.set_fixture_object_position(carrier, Vec3::new(370.0, 300.0, 82.0));
            source.update_artillery_barrage_flights().unwrap();
            assert!(!source.objects[&carrier].display.appearance.drawable_hidden);
            assert!(source.partition_manager.is_registered(carrier.0));
            assert!(source.weapons.combat_system.get_projectiles().is_empty());

            // Region3D::isInRegionNoZ excludes points on the full border.
            source.timing.frame = 62;
            let outside = Vec3::new(390.0, 300.0, 82.0);
            source.set_fixture_object_position(carrier, outside);
            source.apply_player_drawable_selection(OWNER_PLAYER, &[carrier], true);
            source.objects.get_mut(&carrier).unwrap().motion.physics.pending_velocity_change = Vec3::Y;
            source.update_artillery_barrage_flights().unwrap();
            let carrier_object = &source.objects[&carrier];
            assert!(
                carrier_object.display.appearance.drawable_hidden,
                "missed delivery withdraws off-map carrier"
            );
            assert!(!carrier_object.status.selected);
            assert!(!source.roster.players[&OWNER_PLAYER].selected_objects.contains(&carrier));
            assert!(!source.partition_manager.is_registered(carrier.0));
            assert_eq!(carrier_object.motion.physics.pending_velocity_change, Vec3::ZERO);
            assert_eq!(carrier_object.movement.velocity, Vec3::ZERO);
            assert_eq!(carrier_object.get_position(), outside);
            // ObjectCreationList.cpp pushes the launch origin back by
            // 1.5 times DeliveryDistance along the ray from aim to corner.
            let corner = glam::Vec2::new(340.0, 360.0);
            let launch = corner + (corner - glam::Vec2::new(aim.x, aim.z)).normalize() * 150.0;
            let actual = glam::Vec2::new(peer_position.x, peer_position.z);
            assert!(
                actual.abs_diff_eq(launch, 1e-3),
                "authored launch uses the active far corner: {actual:?}"
            );

            let mut saves = SaveFileManager::with_save_directory(temp.path().join("saves"));
            saves.init().unwrap();
            saves.quick_save(&source).unwrap();
            let decoded = saves.load_game_snapshot("quicksave").unwrap();
            let mut restored = prepare(&decoded.save_info.map_name);
            saves
                .restore_game_snapshot(&decoded.snapshot, &mut restored)
                .unwrap();
            assert!(restored.objects[&carrier].display.appearance.drawable_hidden);
            assert!(!restored.partition_manager.is_registered(carrier.0));

            let foreign = gamelogic::system::engine_stores::new_for_world();
            let _foreign_ai = foreign.ai().write().unwrap();
            gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                // At 200 degrees/sec, ceil(1 / radians-per-logic-frame) = 9.
                for frame in 63..=71 {
                    for world in [&mut source, &mut restored] {
                        world.timing.frame = frame;
                        world.update_artillery_barrage_flights().unwrap();
                        let object = &world.objects[&carrier];
                        assert_eq!(object.display.appearance.drawable_hidden, frame < 71, "frame {frame}");
                        assert_eq!(
                            world.partition_manager.is_registered(carrier.0),
                            frame == 71
                        );
                        assert_eq!(object.movement.velocity, Vec3::ZERO);
                        assert_eq!(
                            object.get_position(),
                            if frame < 71 {
                                outside
                            } else {
                                Vec3::new(340.0, 300.0, 82.0)
                            }
                        );
                        assert!(world.weapons.combat_system.get_projectiles().is_empty());
                    }
                }
            });
            for world in [&mut source, &mut restored] {
                assert!(
                    (world.objects[&carrier].get_orientation().abs() - std::f32::consts::PI).abs()
                        < 1e-5
                );
                world
                    .update_owned_partition_with_effects(&mut Default::default())
                    .unwrap();
                assert!(
                    world
                        .partition_manager
                        .ids_in_radius(340.0, 82.0, 1.0)
                        .contains(&carrier.0)
                );
                for frame in 72..180 {
                    world.timing.frame = frame;
                    world.update_artillery_barrage_flights().unwrap();
                    if !world.weapons.combat_system.get_projectiles().is_empty() {
                        break;
                    }
                }
                assert_eq!(world.weapons.combat_system.get_projectiles().len(), 1);
            }
            assert_eq!(source.timing.frame, restored.timing.frame);
            assert_eq!(peer.objects[&carrier].get_position(), peer_position);
            assert!(!peer.objects[&carrier].display.appearance.drawable_hidden);
            assert!(peer.partition_manager.is_registered(carrier.0));
        },
    );
}

#[test]
fn authored_artillery_uses_the_aircraft_quick_path_at_launch() {
    let aim = Vec3::new(700.0, 0.0, 500.0);
    let mut clear = world_with_carrier(0, 0, Some(true));
    let (_, carrier, _) = activate(&mut clear, aim);
    let object = &clear.objects[&carrier];
    let goal = object.aircraft.flights.artillery_barrage_transport.as_ref().unwrap().target;
    let start = object.get_position();
    let blocker = start.lerp(goal, 0.5).with_y(0.0);
    let inbound = (goal - start).with_y(0.0).normalize();
    assert_eq!(object.movement.path.len(), 2);

    let mut blocked = world_with_carrier(0, 0, Some(true));
    let tower = blocked
        .create_object_for_player("TestArtilleryFlightTower", TARGET_PLAYER, blocker)
        .unwrap();
    assert!(blocked.objects[&tower].is_kind_of(KindOf::AircraftPathAround));
    let (_, carrier, _) = activate(&mut blocked, aim);
    let object = &blocked.objects[&carrier];
    assert_eq!(object.motion.navigation.requested_destination, Some(goal));
    assert!(object.movement.path.len() > 2);
    assert!(object.movement.path.iter().any(|point| {
        let offset = (*point - blocker).with_y(0.0);
        (offset - inbound * offset.dot(inbound)).length() > 20.0
    }));

    let result = blocked.update_simulation(SECONDS_PER_LOGICFRAME_REAL);
    assert_eq!(format!("{result:?}"), "Advanced");
    assert_ne!(
        blocked.objects[&carrier].movement.target_position,
        Some(goal)
    );
}

#[test]
fn authored_artillery_reserves_adjusted_approach_destinations_in_its_world() {
    use crate::save_load::SaveFileManager;

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "authored_artillery_reserves_adjusted_approach_destinations_in_its_world",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = flat_recovery_map(temp.path());
            let prepare = || {
                let mut world = world_with_carrier(0, 0, Some(true));
                assert!(world.load_map(path.to_str().unwrap()));
                world.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
                world.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
                world
            };
            let mut claimed = prepare();
            let mut clear = prepare();
            let aim = Vec3::new(82.0, 0.0, 82.0);
            let seed = Vec3::new(85.0, 20.0, 85.0);
            let next_cell = Vec3::new(95.0, 20.0, 85.0);
            let mut blocker = None;
            for world in [&mut claimed, &mut clear] {
                let aircraft = world
                    .create_object_for_player(
                        "TestArtilleryCarrier",
                        OWNER_PLAYER,
                        Vec3::new(180.0, 160.0, 140.0),
                    )
                    .unwrap();
                assert_eq!(*blocker.get_or_insert(aircraft), aircraft);
            }
            let blocker = blocker.unwrap();
            assert!(claimed.unit_command_script_move_to(blocker, seed));
            claimed.register_path_goal(blocker, seed);
            let seed_cell = claimed.pathfinding_system.grid.world_to_grid(seed);
            let next_cell_index = claimed.pathfinding_system.grid.world_to_grid(next_cell);
            assert_eq!(claimed.pathfinding_aircraft_goal(seed_cell), Some(blocker));
            assert_eq!(clear.pathfinding_aircraft_goal(seed_cell), None);

            let (_, carrier, _) = activate(&mut claimed, aim);
            let (_, peer, _) = activate(&mut clear, aim);
            assert_eq!(carrier, peer);
            for (world, expected) in [(&claimed, next_cell), (&clear, seed)] {
                let aircraft = &world.objects[&carrier];
                assert_eq!(
                    aircraft.motion.navigation.requested_destination,
                    Some(expected),
                    "AIMoveTo changes the XZ cell and takes receiving terrain height"
                );
                let cell = world.pathfinding_system.grid.world_to_grid(expected);
                assert_eq!(world.pathfinding_aircraft_goal(cell), Some(carrier));
                assert_eq!(aircraft.movement.path.last().copied(), Some(expected));
            }
            assert_eq!(claimed.pathfinding_aircraft_goal(seed_cell), Some(blocker));
            assert_eq!(clear.pathfinding_aircraft_goal(next_cell_index), None);

            let mut saves = SaveFileManager::with_save_directory(temp.path().join("goals"));
            saves.init().unwrap();
            saves.quick_save(&claimed).unwrap();
            let decoded = saves.load_game_snapshot("quicksave").unwrap();
            let mut resumed = prepare();
            saves
                .restore_game_snapshot(&decoded.snapshot, &mut resumed)
                .unwrap();
            for world in [&mut resumed, &mut claimed] {
                assert_eq!(world.pathfinding_aircraft_goal(seed_cell), Some(blocker));
                assert_eq!(
                    world.pathfinding_aircraft_goal(next_cell_index),
                    Some(carrier)
                );
                let issued = world.objects[&carrier].motion.navigation.path_timestamp;
                world.timing.frame = 60;
                world.update_artillery_barrage_flights().unwrap();
                assert_eq!(
                    world.objects[&carrier].motion.navigation.requested_destination,
                    Some(next_cell)
                );
                assert_eq!(world.objects[&carrier].motion.navigation.path_timestamp, issued);
            }

            // AIMoveTo initially claims the adjusted destination. The next
            // base update switches the claim if Wings detours the last node.
            let mut detouring = prepare();
            let aim = Vec3::new(182.0, 0.0, 182.0);
            let entry_goal = Vec3::new(185.0, 20.0, 185.0);
            detouring
                .create_object_for_player(
                    "TestArtilleryFlightTower",
                    TARGET_PLAYER,
                    Vec3::new(185.0, 20.0, 165.0),
                )
                .unwrap();
            let (_, carrier, _) = activate(&mut detouring, aim);
            let grid = &detouring.pathfinding_system.grid;
            let entry_cell = grid.world_to_grid(entry_goal);
            let route_end = *detouring.objects[&carrier].movement.path.last().unwrap();
            let route_cell = grid.world_to_grid(route_end);
            assert_ne!(route_cell, entry_cell);
            assert!(grid.is_valid_pos(route_cell));
            assert_eq!(
                detouring.pathfinding_aircraft_goal(entry_cell),
                Some(carrier)
            );
            assert_eq!(detouring.pathfinding_aircraft_goal(route_cell), None);
            detouring.timing.frame = 60;
            detouring.update_artillery_barrage_flights().unwrap();
            assert_eq!(detouring.pathfinding_aircraft_goal(entry_cell), None);
            assert_eq!(
                detouring.pathfinding_aircraft_goal(route_cell),
                Some(carrier)
            );
            assert_eq!(
                detouring.objects[&carrier].motion.navigation.requested_destination,
                Some(entry_goal)
            );
        },
    );
}

#[test]
fn inbound_artillery_keeps_an_external_move_and_retries_after_idle() {
    let mut world = world_with_carrier(0, 0, Some(true));
    let aim = Vec3::new(80.0, 0.0, 82.0);
    let (_, carrier, _) = activate(&mut world, aim);
    let position = Vec3::new(300.0, 300.0, 300.0);
    world.set_fixture_object_position(carrier, position);
    world.timing.frame = 60;
    let diversion = Vec3::new(520.0, 0.0, 280.0);
    assert!(world.unit_command_script_move_to(carrier, diversion));
    let alternative_goal = world.objects[&carrier].motion.navigation.requested_destination;
    assert!(alternative_goal.is_some());
    let alternative_path = world.objects[&carrier].movement.path.clone();
    assert!(!alternative_path.is_empty());
    world.update_artillery_barrage_flights().unwrap();
    assert_eq!(
        world.objects[&carrier].motion.navigation.requested_destination, alternative_goal,
        "the delivery AI must keep an active external MoveTo"
    );
    assert_eq!(world.objects[&carrier].movement.path, alternative_path);

    assert!(world.unit_command_stop(carrier).unwrap());
    world.set_fixture_object_position(carrier, position);
    world
        .objects
        .get_mut(&carrier)
        .unwrap()
        .set_orientation_with_partition_owner(0.0, &mut world.partition_manager);
    world.timing.frame = 61;
    world.update_artillery_barrage_flights().unwrap();
    let retry = position.with_y(0.0) + Vec3::X * (2.2 * 150.0 / 200.0_f32.to_radians());
    let goal = world.objects[&carrier].motion.navigation.requested_destination.unwrap();
    assert!(
        goal.abs_diff_eq(retry, 1e-4),
        "an external Idle triggers the missed-approach retry: {goal:?}"
    );
}

#[test]
fn authored_artillery_retries_after_the_base_ai_crosses_its_flight_segment() {
    let aim = Vec3::new(80.0, 0.0, 82.0);
    let mut world = world_with_carrier(0, 0, Some(true));
    let (_, carrier, _) = activate(&mut world, aim);
    let approach_goal = world.objects[&carrier]
        .aircraft.flights.artillery_barrage_transport
        .as_ref()
        .unwrap()
        .target;

    world.timing.frame = 60;
    world.set_fixture_object_position(carrier, aim + Vec3::new(40.0, 300.0, 0.0));
    world.update_artillery_barrage_flights().unwrap();
    world.timing.frame = 61;
    world.set_fixture_object_position(carrier, Vec3::new(200.0, 300.0, 82.0));
    world
        .objects
        .get_mut(&carrier)
        .unwrap()
        .set_orientation_with_partition_owner(0.0, &mut world.partition_manager);
    world.update_artillery_barrage_flights().unwrap();
    let retry_distance = 2.2 * (150.0 / 200.0_f32.to_radians());
    let retry_goal = Vec3::new(200.0 + retry_distance, 0.0, 82.0);
    let object = &world.objects[&carrier];
    // The fixture has passed the delivery band. The new move is the
    // forward retry leg away from the aim, at authored ground Z.
    assert!(
        object
            .motion.navigation.requested_destination
            .is_some_and(|goal| goal.abs_diff_eq(retry_goal, 1e-4))
    );

    let crossed = retry_goal + Vec3::new(7.0, 300.0, 58.0);
    world.timing.frame = 62;
    world.set_fixture_object_position(carrier, crossed);
    world.update_artillery_barrage_flights().unwrap();
    let object = &world.objects[&carrier];
    assert!(
        object.movement.path.is_empty(),
        "the base AI completed the projected leg"
    );
    assert!(
        object
            .motion.navigation.requested_destination
            .is_some_and(|goal| goal.abs_diff_eq(retry_goal, 1e-4))
    );
    assert_eq!(object.motion.locomotor.maintain_pos, Some(crossed));

    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let mut decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = world_with_carrier(0, 0, Some(true));
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();

    // The outer delivery state sees base arrival at its next update.
    for candidate in [&mut world, &mut restored] {
        candidate.timing.frame = 63;
        candidate.update_artillery_barrage_flights().unwrap();
        let object = &candidate.objects[&carrier];
        assert_eq!(object.motion.navigation.requested_destination, Some(approach_goal));
        assert!(!object.movement.path.is_empty());
        assert!(!object.motion.locomotor.maintain_pos_valid);
        assert!(candidate.weapons.combat_system.get_projectiles().is_empty());
    }
    assert_eq!(
        world.objects[&carrier].movement.path,
        restored.objects[&carrier].movement.path
    );
}

#[test]
fn artillery_departure_uses_saved_3d_facing_and_kills_only_while_turning() {
    use crate::game_logic::PhysicsTurningType;
    use crate::save_load::SaveFileManager;

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "artillery_departure_uses_saved_3d_facing_and_kills_only_while_turning",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = flat_recovery_map(temp.path());
            let prepare = |path: &str| {
                let mut world = world_with_delivery_carrier(0, 0, Some(true), "No");
                assert!(world.load_map(path));
                world.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
                world.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
                world
            };
            let mut world = prepare(path.to_str().unwrap());
            let aim = Vec3::new(80.0, 0.0, 82.0);
            let (_, carrier, _) = activate(&mut world, aim);
            let delivery_position = aim + Vec3::new(40.0, 300.0, 0.0);
            world.set_fixture_object_position(carrier, delivery_position);
            for frame in [60, 61] {
                world.timing.frame = frame;
                world.update_artillery_barrage_flights().unwrap();
            }
            assert_eq!(world.weapons.combat_system.get_projectiles().len(), 1);

            let pitch = |world: &mut GameLogic, position: Vec3, angle: f32, turning| {
                let mut transform = glam::Mat4::from_rotation_z(angle);
                transform.w_axis = position.extend(1.0);
                assert!(world.set_registered_object_transform(carrier, transform));
                world.objects.get_mut(&carrier).unwrap().motion.physics.physics_turning = turning;
            };
            let departure_pitch = 60.0_f32.to_radians();
            world.timing.frame = 62;
            pitch(
                &mut world,
                delivery_position,
                departure_pitch,
                PhysicsTurningType::TurnPositive,
            );
            world.update_artillery_barrage_flights().unwrap();
            assert!(world.objects[&carrier].is_alive());
            assert!(world.objects[&carrier].motion.locomotor.ultra_accurate);

            let mut saves = SaveFileManager::with_save_directory(temp.path().join("departure"));
            saves.init().unwrap();
            saves.quick_save(&world).unwrap();
            let decoded = saves.load_game_snapshot("quicksave").unwrap();
            let restore = || {
                let mut candidate = prepare(&decoded.save_info.map_name);
                saves
                    .restore_game_snapshot(&decoded.snapshot, &mut candidate)
                    .unwrap();
                candidate
            };
            let mut resumed = restore();
            let mut already_off_map = restore();
            for candidate in [&mut world, &mut resumed] {
                // Pitch alone can reverse the 3D dot while horizontal yaw
                // remains unchanged. Physics must also report a turn.
                candidate.timing.frame = 63;
                pitch(
                    candidate,
                    delivery_position,
                    -departure_pitch,
                    PhysicsTurningType::TurnNone,
                );
                candidate.update_artillery_barrage_flights().unwrap();
                assert!(candidate.objects[&carrier].is_alive());

                candidate.timing.frame = 64;
                pitch(
                    candidate,
                    delivery_position,
                    departure_pitch,
                    PhysicsTurningType::TurnPositive,
                );
                candidate.update_artillery_barrage_flights().unwrap();
                assert!(candidate.objects[&carrier].is_alive());

                candidate.timing.frame = 65;
                pitch(
                    candidate,
                    delivery_position,
                    -departure_pitch,
                    PhysicsTurningType::TurnPositive,
                );
                candidate.update_artillery_barrage_flights().unwrap();
                let object = &candidate.objects[&carrier];
                assert!(!object.is_alive(), "a turning carrier facing away must die");
                assert!(object.status.on_die_started, "the Body death path must run");
                assert_eq!(object.active_body_ledger.health.current, 0.0);
                assert_eq!(candidate.weapons.combat_system.get_projectiles().len(), 1);
            }

            already_off_map.timing.frame = 65;
            pitch(
                &mut already_off_map,
                Vec3::new(390.0, 300.0, 82.0),
                -departure_pitch,
                PhysicsTurningType::TurnPositive,
            );
            already_off_map.update_artillery_barrage_flights().unwrap();
            assert!(!already_off_map.objects[&carrier].status.on_die_started);
            already_off_map.process_destroy_list();
            assert!(!already_off_map.objects.contains_key(&carrier));
        },
    );
}

#[test]
fn departing_artillery_refuses_external_ai_orders_across_save_load() {
    use crate::command_executor::CommandExecutor;
    use crate::game_logic::host_command_button_hunt::{HUNT_CMD_FROM_AI, HUNT_CMD_FROM_SCRIPT};
    use crate::save_load::SaveFileManager;

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "departing_artillery_refuses_external_ai_orders_across_save_load",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = flat_recovery_map(temp.path());
            let prepare = || {
                let mut world = world_with_delivery_carrier(0, 0, Some(true), "No");
                assert!(world.load_map(path.to_str().unwrap()));
                world.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
                world.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
                world
            };
            let aim = Vec3::new(80.0, 0.0, 82.0);
            let diversion = Vec3::new(50.0, 0.0, 210.0);
            let mut incoming = prepare();
            let (_, incoming_id, _) = activate(&mut incoming, aim);
            let mut departing = prepare();
            let (_, carrier, victim) = activate(&mut departing, aim);
            assert_eq!(incoming_id, carrier);
            departing.set_fixture_object_position(carrier, aim + Vec3::new(40.0, 300.0, 0.0));
            for frame in [60, 61, 62] {
                departing.timing.frame = frame;
                departing.update_artillery_barrage_flights().unwrap();
            }
            assert!(departing.objects[&carrier].motion.locomotor.ultra_accurate);
            assert_eq!(departing.weapons.combat_system.get_projectiles().len(), 1);

            let mut saves = SaveFileManager::with_save_directory(temp.path().join("orders"));
            saves.init().unwrap();
            saves.quick_save(&departing).unwrap();
            let decoded = saves.load_game_snapshot("quicksave").unwrap();
            let mut restored = prepare();
            saves
                .restore_game_snapshot(&decoded.snapshot, &mut restored)
                .unwrap();

            for world in [&mut departing, &mut restored] {
                let aircraft = &world.objects[&carrier];
                let route = aircraft.movement.path.clone();
                let waypoint = aircraft.movement.target_position;
                let destination = aircraft.motion.navigation.requested_destination;
                let source = aircraft.orders.last_command_source;
                assert!(!route.is_empty());
                assert!(destination.is_some());

                assert!(
                    !world.unit_command_stop(carrier).unwrap(),
                    "idle must not clear the departure route"
                );
                assert!(!world.unit_command_script_move_to(carrier, diversion));
                assert!(!world.unit_command_ai_move_to(carrier, diversion));
                assert!(!world.unit_command_move_to(carrier, diversion));
                assert!(!world.unit_command_force_move_to(carrier, diversion));
                assert!(!world.unit_command_move_to_waypoints(carrier, diversion, &[aim]));
                assert!(!world.unit_command_guard_position(carrier, diversion));
                assert!(!world.unit_command_patrol(carrier));
                assert!(!world.unit_command_script_attack(carrier, victim).unwrap());
                world.apply_owned_idle(carrier, HUNT_CMD_FROM_SCRIPT);
                let mut commands = CommandExecutor::new(world, OWNER_PLAYER);
                commands
                    .execute_script_team_move(&[carrier], diversion)
                    .unwrap();
                commands
                    .execute_follow_waypoint_path(&[carrier], &[aim, diversion], true, true)
                    .unwrap();
                commands.execute_add_waypoint(&[carrier], diversion);

                let aircraft = &world.objects[&carrier];
                assert_eq!(aircraft.movement.path, route);
                assert_eq!(aircraft.movement.target_position, waypoint);
                assert_eq!(aircraft.motion.navigation.requested_destination, destination);
                assert_eq!(aircraft.orders.last_command_source, source);
                world.timing.frame = 63;
                world.update_artillery_barrage_flights().unwrap();
                assert!(world.objects[&carrier].is_alive());
                assert_eq!(world.objects[&carrier].motion.navigation.requested_destination, destination);
            }

            assert!(incoming.unit_command_ai_move_to(carrier, diversion));
            assert_eq!(
                incoming.objects[&carrier].orders.last_command_source,
                HUNT_CMD_FROM_AI
            );
            assert!(incoming.unit_command_stop(carrier).unwrap());
        },
    );
}

#[test]
fn recovering_artillery_runs_wing_hold_and_restarts_approach_in_the_fixed_tick() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "recovering_artillery_runs_wing_hold_and_restarts_approach_in_the_fixed_tick",
        || {
            let temp = tempfile::tempdir().unwrap();
            let path = flat_recovery_map(temp.path());
            let mut world = world_with_carrier(0, 0, Some(true));
            assert!(world.load_map(path.to_str().unwrap()));
            world.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
            world.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
            let aim = Vec3::new(80.0, 0.0, 82.0);
            let (_, carrier, _) = activate(&mut world, aim);
            world.timing.frame = 60;
            world.set_fixture_object_position(carrier, aim + Vec3::new(40.0, 300.0, 0.0));
            world.update_artillery_barrage_flights().unwrap();

            let outside = Vec3::new(390.0, 300.0, 82.0);
            world.set_fixture_object_position(carrier, outside);
            let object = world.objects.get_mut(&carrier).unwrap();
            object.set_orientation_with_partition_owner(0.0, &mut world.partition_manager);
            object.set_velocity_per_tick(Vec3::X * 9.0);

            world.timing.frame = 61;
            let result = world.update_simulation(SECONDS_PER_LOGICFRAME_REAL);
            assert_eq!(format!("{result:?}"), "Advanced");
            let object = &world.objects[&carrier];
            assert!(object.display.appearance.drawable_hidden);
            assert!(!world.partition_manager.is_registered(carrier.0));
            assert_eq!(object.motion.locomotor.maintain_pos, Some(outside));
            let max_turn = 200.0_f32.to_radians() * SECONDS_PER_LOGICFRAME_REAL;
            assert!((object.get_orientation() + max_turn).abs() < 1e-5);
            let velocity = object.movement.velocity;
            let first_x = 80.0 * SECONDS_PER_LOGICFRAME_REAL;
            assert!((velocity.x - first_x).abs() < 1e-5, "{velocity:?}");
            assert!(velocity.z.abs() < 1e-5);
            assert!(object.motion.physics.last_velocity_change.y > 0.0);
            assert!((object.get_position().x - outside.x - first_x * SECONDS_PER_LOGICFRAME_REAL).abs() < 1e-4);

            let mut saves = crate::save_load::SaveFileManager::with_save_directory(
                temp.path().join("wing-saves"),
            );
            saves.init().unwrap();
            saves.quick_save(&world).unwrap();
            let decoded = saves.load_game_snapshot("quicksave").unwrap();
            let mut restored = world_with_carrier(0, 0, Some(true));
            assert!(restored.load_map(&decoded.save_info.map_name));
            restored.add_player(Player::new(OWNER_PLAYER, Team::China, "Owner", true));
            restored.add_player(Player::new(TARGET_PLAYER, Team::GLA, "Target", false));
            saves
                .restore_game_snapshot(&decoded.snapshot, &mut restored)
                .unwrap();
            let loaded = &restored.objects[&carrier];
            assert_eq!(loaded.get_position(), object.get_position());
            assert_eq!(loaded.movement.velocity, velocity);
            assert_eq!(loaded.motion.locomotor.maintain_pos, Some(outside));

            // Recovery at 61 uses ceil(1 / turn rate per frame) = 9.
            for frame in 62..=70 {
                for candidate in [&mut world, &mut restored] {
                    candidate.timing.frame = frame;
                    let result = candidate.update_simulation(SECONDS_PER_LOGICFRAME_REAL);
                    assert_eq!(format!("{result:?}"), "Advanced");
                    let object = &candidate.objects[&carrier];
                    assert_eq!(object.display.appearance.drawable_hidden, frame < 70);
                    assert_eq!(
                        candidate.partition_manager.is_registered(carrier.0),
                        frame == 70
                    );
                    assert!(candidate.weapons.combat_system.get_projectiles().is_empty());
                }
                let live = &world.objects[&carrier];
                let loaded = &restored.objects[&carrier];
                assert_eq!(loaded.get_position(), live.get_position(), "frame {frame}");
                assert_eq!(
                    loaded.get_orientation(),
                    live.get_orientation(),
                    "frame {frame}"
                );
                assert_eq!(
                    loaded.movement.velocity, live.movement.velocity,
                    "frame {frame}"
                );
            }
            let object = &world.objects[&carrier];
            assert!(!object.motion.locomotor.maintain_pos_valid);
            assert!(object.get_position().x < 340.0);
            let horizontal_speed = object.movement.velocity.with_y(0.0).length();
            assert!((horizontal_speed - first_x).abs() < 1e-5);
        },
    );
}

#[test]
fn authored_artillery_carrier_has_one_physics_step_with_the_authored_launch_force() {
    let aim = Vec3::new(80.0, 0.0, 50.0);
    let mut boosted = world_with_carrier(0, 0, Some(true));
    let (_, carrier, _) = activate(&mut boosted, aim);
    let mut unboosted = world_with_carrier(0, 0, Some(false));
    let (_, peer, _) = activate(&mut unboosted, aim);
    assert_eq!(carrier, peer);

    let pose = boosted.objects[&carrier].get_position();
    assert_eq!(pose.y, 500.0, "post-creation preferred height");
    assert_eq!(unboosted.objects[&peer].get_position(), pose);
    let direction = (aim - pose).with_y(0.0).normalize();
    let launch_acceleration = boosted.objects[&carrier].motion.physics.pending_velocity_change;
    let peer_acceleration = unboosted.objects[&peer].motion.physics.pending_velocity_change;
    assert_eq!(boosted.objects[&carrier].physics_get_mass(), 2.0);
    assert_eq!(boosted.objects[&carrier].movement.velocity, Vec3::ZERO);
    assert_eq!(peer_acceleration, Vec3::ZERO);
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&boosted).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let mut decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = world_with_carrier(0, 0, Some(true));
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(
        restored.objects[&carrier].motion.physics.pending_velocity_change,
        launch_acceleration
    );

    for world in [&mut boosted, &mut unboosted, &mut restored] {
        let result = world.update_simulation(SECONDS_PER_LOGICFRAME_REAL);
        assert_eq!(format!("{result:?}"), "Advanced");
        assert!(world.weapons.combat_system.get_projectiles().is_empty());
    }

    let boosted_delta = (boosted.objects[&carrier].get_position() - pose).with_y(0.0);
    let unboosted_delta = (unboosted.objects[&peer].get_position() - pose).with_y(0.0);
    assert!(
        launch_acceleration.abs_diff_eq(direction * 150.0, 1e-4),
        "StartAtMaxSpeed is an accumulated motive impulse; got {launch_acceleration:?}, first fixed step travelled {boosted_delta:?}"
    );
    let drive_accel = 80.0 / 900.0;
    assert!(
        boosted_delta.abs_diff_eq(direction * (5.0 + drive_accel), 1e-3),
        "{boosted_delta:?}"
    );
    assert!(
        unboosted_delta.abs_diff_eq(direction * drive_accel, 1e-3),
        "{unboosted_delta:?}"
    );
    assert_eq!(
        restored.objects[&carrier].get_position(),
        boosted.objects[&carrier].get_position()
    );
    assert_eq!(
        restored.objects[&carrier].movement.velocity,
        boosted.objects[&carrier].movement.velocity
    );

    // On a turn, the shared pivot rotates the carrier while this frame's
    // motive force still follows the heading on entry to the locomotor.
    for world in [&mut boosted, &mut restored] {
        let object = &world.objects[&carrier];
        let position = object.get_position();
        let heading = object.get_orientation();
        let velocity = object.movement.velocity;
        let destination = position + Vec3::new(0.0, 0.0, 700.0);
        assert!(world.unit_command_script_move_to(carrier, destination));
        world.update_artillery_barrage_flights().unwrap();
        let object = &world.objects[&carrier];
        assert_ne!(object.get_orientation(), heading);
        assert_eq!(object.get_position(), position);
        assert_eq!(object.movement.velocity, velocity);
        assert!(object.motion.physics.pending_velocity_change.x * direction.x < 0.0);
        assert!(object.motion.physics.pending_velocity_change.z.abs() < 1e-5);
    }
    assert_eq!(
        restored.objects[&carrier].get_orientation(),
        boosted.objects[&carrier].get_orientation()
    );
    assert_eq!(
        restored.objects[&carrier].motion.physics.pending_velocity_change,
        boosted.objects[&carrier].motion.physics.pending_velocity_change
    );
}

#[test]
fn visible_artillery_shell_inherits_a_pending_motive_impulse() {
    let aim = Vec3::new(80.0, 0.0, 50.0);
    let mut world = world_with_carrier(0, 0, Some(true));
    let (_, carrier, _) = activate(&mut world, aim);
    let result = world.update_simulation(SECONDS_PER_LOGICFRAME_REAL);
    assert_eq!(format!("{result:?}"), "Advanced");

    world.set_fixture_object_position(carrier, aim + Vec3::new(40.0, 500.0, 0.0));
    world.timing.frame = 60;
    world.update_artillery_barrage_flights().unwrap();
    assert!(world.weapons.combat_system.get_projectiles().is_empty());
    let object = &world.objects[&carrier];
    let inherited = object.movement.velocity;
    assert!(inherited.with_y(0.0).length() > 150.0);
    let launch_position = object.get_position() - inherited * SECONDS_PER_LOGICFRAME_REAL;
    let direction = object.get_transform_matrix().x_axis.truncate().normalize();

    world.timing.frame = 61;
    world.update_artillery_barrage_flights().unwrap();
    let projectiles = world.weapons.combat_system.get_projectiles();
    assert_eq!(projectiles.len(), 1);
    let (&id, projectile) = projectiles.iter().next().unwrap();
    let shell = &world.objects[&id];
    assert!(projectile.position.abs_diff_eq(launch_position, 1e-4));
    assert!(shell.get_position().abs_diff_eq(launch_position, 1e-4));

    // DeliverPayloadAIUpdate queues the inherited velocity before MissileAI
    // queues InitialVelocity. Physics has run neither force yet.
    assert_eq!(shell.movement.velocity, Vec3::ZERO);
    assert_eq!(projectile.velocity, Vec3::ZERO);
    let expected = shell.motion.physics.pending_velocity_change;
    // The gun adds its own speed on top. No two shells leave quite alike.
    let launch = expected - inherited;
    assert!((launch.length() - 60.0).abs() < 0.01, "{launch:?}");
    assert!(launch.dot(direction) > 54.0, "{launch:?} along {direction:?}");

    let result = world.update_simulation(SECONDS_PER_LOGICFRAME_REAL);
    assert_eq!(format!("{result:?}"), "Advanced");
    let shell = &world.objects[&id];
    let travelled = (shell.get_position() - launch_position).with_y(0.0);
    let committed = shell.motion.physics.last_velocity_change.with_y(0.0);
    // With no preexisting velocity, the first horizontal displacement is
    // exactly the accumulated motive force, including any first-tick steering.
    assert!(travelled.abs_diff_eq(committed * SECONDS_PER_LOGICFRAME_REAL, 1e-4));
    assert!(travelled.dot(expected.with_y(0.0).normalize()) > 6.0);
}

#[test]
#[ignore = "requires mounted retail Zero Hour assets"]
fn retail_artillery_releases_authored_shells_and_damages_the_target() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let assets = crate::parallel_harness::SharedSkirmishAssets::load_retail().unwrap();
            let mut world = assets.prepare_skirmish(1234).unwrap();
            world.with_own_services_mut(|world| {
                world.update();
                let command_center = |name| {
                    world
                        .objects
                        .registered_values()
                        .find(|object| object.get_template().name == name)
                        .expect("Lone Eagle starting command center")
                };
                let start = command_center("AmericaCommandCenter").get_position();
                let victim = command_center("GLACommandCenter");
                let (victim_id, aim, initial_health) =
                    (victim.id, victim.get_position(), victim.active_body_ledger.health.current);
                let player = crate::parallel_harness::HumanOrders::PLAYER;
                let caster = world
                    .create_object_for_player(
                        "ChinaCommandCenter",
                        player,
                        start + Vec3::new(100.0, 0.0, 100.0),
                    )
                    .unwrap();
                world
                    .get_player_mut(player)
                    .unwrap()
                    .unlock_science("SCIENCE_ArtilleryBarrage1");
                world
                    .queue_special_power_strike(&SpecialPowerType::Artillery, caster, aim)
                    .unwrap();

                let carriers: std::collections::HashSet<_> = world
                    .objects
                    .registered()
                    .filter(|(_, object)| object.get_template().name == "ChinaArtilleryCannon")
                    .map(|(&id, object)| {
                        assert!(
                            object
                                .aircraft.flights.artillery_barrage_transport
                                .as_ref()
                                .unwrap()
                                .uses_wing_physics()
                        );
                        let position = object.get_position();
                        let ground = world.raw_terrain_ground_height_at(position);
                        assert!((position.y - ground - 500.0).abs() < 1e-4);
                        assert!((object.motion.physics.pending_velocity_change.with_y(0.0).length() - 150.0).abs() < 1e-4);
                        id
                    })
                    .collect();
                assert_eq!(carriers.len(), 12);

                let mut saw_shell = false;
                let damaged = (0..900).any(|_| {
                    world.update();
                    if !saw_shell
                        && let Some(shell) = world
                            .weapons.combat_system
                            .get_projectiles()
                            .values()
                            .find(|shell| carriers.contains(&shell.shooter_id))
                    {
                        assert_eq!(
                            world.objects[&shell.id].get_template().name,
                            "ChinaArtilleryBarrageShell"
                        );
                        saw_shell = true;
                    }
                    world
                        .objects
                        .get(&victim_id)
                        .is_none_or(|victim| victim.active_body_ledger.health.current < initial_health)
                });
                assert!(
                    saw_shell,
                    "the retail formation did not drop an authored shell"
                );
                assert!(damaged, "the retail shells did not damage the target");
            });
        })
        .unwrap()
        .join()
        .unwrap();
}
