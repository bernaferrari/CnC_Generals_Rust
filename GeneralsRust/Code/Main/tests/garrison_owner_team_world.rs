use game_engine::common::dict::Dict;
use game_engine::common::ini::ini_locomotor::LocomotorStore;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::DataChunkOutput;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use generals_main::game_logic::ScriptInterpreter;
use generals_main::command_executor::CommandExecutor;
use generals_main::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
use generals_main::game_logic::{AIState, GameLogic, GameMode, ObjectId, Player, Team};
use generals_main::save_load::{SnapshotBuilder, WorldSnapshot};
use glam::Vec3;

#[path = "common/player_slots.rs"]
mod player_slots;

#[derive(Clone, Copy)]
struct GarrisonPlayers {
    host: u32,
    rider: u32,
    other: u32,
}

fn map_file(root: &std::path::Path) -> std::path::PathBuf {
    let mut out = DataChunkOutput::new();
    out.open_data_chunk("HeightMapData", 3);
    for value in [41, 41, 1, 1681] {
        out.write_int(value);
    }
    for _ in 0..1681 {
        out.write_byte(0);
    }
    out.close_data_chunk();
    out.open_data_chunk("ObjectsList", 3);
    out.open_data_chunk("Object", 3);
    for value in [50.0, 50.0, 0.0, 0.0] {
        out.write_real(value);
    }
    out.write_int(0);
    out.write_ascii_string("Waypoint");
    let mut properties = Dict::new();
    properties.set_int(NameKeyGenerator::name_to_key("waypointID"), 701);
    properties.set_ascii_string(
        NameKeyGenerator::name_to_key("waypointName"),
        "GarrisonOwner",
    );
    out.write_dict(&properties);
    out.close_data_chunk();
    out.close_data_chunk();
    let path = root.join("GarrisonOwner.map");
    std::fs::write(&path, out.into_ckmp_bytes()).unwrap();
    path
}

fn rider_controller(id: u32) -> Player {
    Player::new(id, Team::USA, "GarrisonRider", true).with_script_identity("GarrisonRider")
}

fn admit_rider_after_reload(world: &mut GameLogic) -> u32 {
    let [id] = player_slots::free_player_ids(world);
    world.add_player(rider_controller(id));
    id
}

fn world(
    map: &std::path::Path,
    reverse_players: bool,
) -> (GameLogic, ObjectId, ObjectId, GarrisonPlayers) {
    world_with_tunnel_capacity(map, reverse_players, None)
}

fn world_with_tunnel_capacity(
    map: &std::path::Path,
    reverse_players: bool,
    capacity: Option<i32>,
) -> (GameLogic, ObjectId, ObjectId, GarrisonPlayers) {
    let mut world = GameLogic::new();
    if let Some(capacity) = capacity {
        world
            .admit_tunnel_capacity_ini_sources([format!(
                "GameData\n MaxTunnelCapacity = {capacity}\nEnd\n"
            )])
            .unwrap();
    }
    let mut locomotors = LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor BasicHumanLocomotor\n\
             Surfaces = GROUND\n\
             Speed = 20\n\
             Acceleration = 100\n\
             TurnRate = 500\n\
             Appearance = TWO_LEGS\n\
             WanderWidthFactor = 1.0\n\
             WanderLengthFactor = 1.0\n\
             SpeedDamaged = 10\n\
             AccelerationDamaged = 50\n\
             End\n",
        )
        .expect("admit authored infantry locomotor");
    world
        .admit_locomotor_definitions(locomotors)
        .expect("admit receiving locomotor definitions");
    world
        .admit_object_ini_sources([(
            "GarrisonOwner.ini".into(),
            "Object OwnedGarrison\n\
 KindOf = STRUCTURE SELECTABLE ALWAYS_VISIBLE\n\
 Geometry = BOX\n\
 GeometryMajorRadius = 20\n\
 GeometryMinorRadius = 10\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = GarrisonContain GarrisonTag\n\
  ContainMax = 4\n\
 End\n\
End\n\
Object OwnedGarrisonRider\n\
 KindOf = INFANTRY SELECTABLE\n\
 TransportSlotCount = 1\n\
 Locomotor = SET_NORMAL BasicHumanLocomotor\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = AIUpdateInterface Brain\n\
 End\n\
End\n\
Object StealthGarrisonRider\n\
 KindOf = INFANTRY STEALTH_GARRISON SELECTABLE\n\
 TransportSlotCount = 1\n\
 Locomotor = SET_NORMAL BasicHumanLocomotor\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = AIUpdateInterface Brain\n\
 End\n\
End\n\
Object BlockedGarrisonRider\n\
 KindOf = INFANTRY SELECTABLE NO_GARRISON\n\
 TransportSlotCount = 1\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = AIUpdateInterface Brain\n\
 End\n\
End\n\
Object HeavyTransportRider\n\
 KindOf = INFANTRY SELECTABLE\n\
 TransportSlotCount = 4\n\
 Locomotor = SET_NORMAL BasicHumanLocomotor\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = AIUpdateInterface Brain\n\
 End\n\
End\n\
Object PlainNonContainer\n\
 KindOf = STRUCTURE SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
End\n\
Object OwnedTunnel\n\
 KindOf = STRUCTURE SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = TunnelContain TunnelTag\n\
  ContainMax = 10\n\
 End\n\
End\n\
Object OwnedCave\n\
 KindOf = STRUCTURE SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = CaveContain CaveTag\n\
  CaveIndex = 7\n\
 End\n\
End\n\
Object RestrictedTunnel\n\
 KindOf = STRUCTURE SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = TunnelContain TunnelTag\n\
  AllowInsideKindOf = VEHICLE\n\
  ForbidInsideKindOf = INFANTRY\n\
  AllowAlliesInside = No\n\
 End\n\
End\n\
Object FactionCave\n\
 KindOf = STRUCTURE FS_BARRACKS SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = CaveContain CaveTag\n\
  CaveIndex = 9\n\
 End\n\
End\n\
Object FactionTunnel\n\
 KindOf = STRUCTURE FS_BARRACKS SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = TunnelContain TunnelTag\n\
 End\n\
End\n\
Object RestrictedCave\n\
 KindOf = STRUCTURE SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = CaveContain CaveTag\n\
  CaveIndex = 8\n\
  AllowInsideKindOf = VEHICLE\n\
  ForbidInsideKindOf = INFANTRY\n\
  AllowAlliesInside = No\n\
 End\n\
End\n\
Object TunnelAircraft\n\
 KindOf = AIRCRAFT VEHICLE SELECTABLE\n\
 TransportSlotCount = 1\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = AIUpdateInterface Brain\n\
 End\n\
End\n\
Object AuthoredParachute\n\
 KindOf = PARACHUTE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = ParachuteContain ChuteTag\n\
  AllowInsideKindOf = INFANTRY\n\
  ParachuteOpenDist = 100\n\
 End\n\
End\n\
Object EnteringParachute\n\
 KindOf = PARACHUTE SELECTABLE\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 100\n\
  InitialHealth = 100\n\
 End\n\
 Behavior = ParachuteContain ChuteTag\n\
  AllowInsideKindOf = INFANTRY\n\
  ParachuteOpenDist = 100\n\
 End\n\
 Behavior = AIUpdateInterface Brain\n\
 End\n\
End\n\
Object SnapshotDoorTransport\n\
 KindOf = VEHICLE TRANSPORT SELECTABLE\n\
 Geometry = BOX\n\
 GeometryMajorRadius = 20\n\
 GeometryMinorRadius = 10\n\
 Body = ActiveBody BodyTag\n\
  MaxHealth = 1000\n\
  InitialHealth = 1000\n\
 End\n\
 Behavior = TransportContain ContainTag\n\
  ContainMax = 4\n\
  Slots = 4\n\
  AllowInsideKindOf = INFANTRY\n\
  DoorOpenTime = 100\n\
 End\n\
End\n"
                .into(),
        )])
        .expect("admit authored Garrison definitions");
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    assert!(world.load_map(map.to_str().unwrap()));
    // Choose IDs before either admission. Reversing admission should change Team
    // allocation without changing which player controls the host or the rider.
    let [host, rider, other] = player_slots::free_player_ids(&world);
    let players = GarrisonPlayers { host, rider, other };
    let mut host_player = Player::new(players.host, Team::USA, "GarrisonHost", true)
        .with_script_identity("GarrisonHost");
    let mut rider_player = rider_controller(players.rider);
    host_player.alliance_team = 0;
    rider_player.alliance_team = 0;
    if reverse_players {
        world.add_player(rider_player);
        world.add_player(host_player);
    } else {
        world.add_player(host_player);
        world.add_player(rider_player);
    }
    let host = world
        .create_object_for_player("OwnedGarrison", players.host, Vec3::new(50.0, 0.0, 50.0))
        .expect("create receiving Garrison");
    let rider = world
        .create_object_for_player("OwnedGarrisonRider", players.rider, Vec3::new(50.0, 0.0, 50.0))
        .expect("create receiving rider");
    (world, host, rider, players)
}

fn enter(world: &mut GameLogic, host: ObjectId, rider: ObjectId) {
    assert!(world.can_unit_enter_normal_target(rider, host));
    assert!(
        world.host_object(host).unwrap().display.selection_radius > 0.0,
        "authored Geometry must provide a nonzero Enter radius: {:?}",
        world.host_object(host).unwrap().display.selection_radius
    );
    let rider_player = world.host_object(rider).unwrap().owner_player_id.unwrap();
    let result = CommandExecutor::new(world, rider_player)
        .execute_command(GameCommand {
            command_type: CommandType::Enter { target_id: host },
            player_id: rider_player,
            command_id: 1,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![rider],
            modifier_keys: ModifierKeys::default(),
        })
        .expect("production Enter command executes");
    assert_eq!(result, CommandResult::Success);
    assert_eq!(world.host_object(rider).unwrap().ai_state(), AIState::Entering);
    assert_eq!(world.host_object(rider).unwrap().targeting.target, Some(host));
    let mut trace = Vec::new();
    for _ in 0..120 {
        world.update_with_dt(1.0 / 30.0);
        if trace.len() < 4 {
            let rider_obj = world.host_object(rider).unwrap();
            trace.push((
                rider_obj.ai_state(),
                rider_obj.targeting.target,
                rider_obj.get_position(),
                world.host_object(host).unwrap().get_position(),
            ));
        }
        if world.host_object(rider).unwrap().transit.contained_by == Some(host) {
            return;
        }
    }
    panic!(
        "authored rider did not enter: rider={:?}, owner={:?}, target={:?}, host_occupants={:?}, trace={:?}",
        world.host_object(rider).map(|object| object.ai_state()),
        world
            .host_object(rider)
            .and_then(|object| object.owner_player_id),
        world.host_object(rider).and_then(|object| object.targeting.target),
        world
            .host_object(host)
            .map(|object| object.contained_units()),
        trace
    );
}

// Exit accepts the order immediately. The passenger remains in its original
// container until the next AI update takes it through the selected exit.
fn complete_ordered_exit(
    world: &mut GameLogic,
    rider: ObjectId,
    entrance: ObjectId,
    exit: ObjectId,
) {
    let passenger = world.host_object(rider).unwrap();
    assert_eq!(passenger.ai_state(), AIState::Exiting);
    assert_eq!(passenger.transit.contained_by, Some(entrance));
    assert_eq!(passenger.targeting.target, Some(exit));
    world.update();
    assert_eq!(world.host_object(rider).unwrap().transit.contained_by, None);
}

fn observe_building_entered(world: &mut GameLogic, player: &str) -> bool {
    let mut condition = Condition::new(ConditionType::BuildingEnteredByPlayer);
    condition
        .add_parameter(Parameter::with_string(ParameterType::Side, player.into()))
        .unwrap();
    condition
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            "EnteredHost".into(),
        ))
        .unwrap();
    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(condition)));
    let mut action = ScriptAction::new(ScriptActionType::IncrementCounter);
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 1))
        .unwrap();
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Counter,
            "ObservedEntry".into(),
        ))
        .unwrap();
    let mut script = Script::new();
    script.script_name = "ObserveOwnedEntry".into();
    script.is_one_shot = true;
    script.delay_evaluation_seconds = 0;
    script.condition = Some(Box::new(branch));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = world.with_own_services(ScriptEngine::new_in_published_world).unwrap();
    engine.frame_mut().variables.set_counter("ObservedEntry", 0).unwrap();
    engine
        .install_script_list(0, Some(Box::new(scripts)), |lo, _| lo, |_| None)
        .unwrap();
    world
        .advance_script_frame_with(&engine)
        .unwrap();
    engine.frame().variables.counter("ObservedEntry").unwrap().value == 1
}

fn clone_bincode_snapshot(snapshot: &WorldSnapshot) -> WorldSnapshot {
    let encoded = generals_save::codec::encode(snapshot).expect("encode snapshot clone");
    generals_save::codec::decode_exact(&encoded).expect("decode snapshot clone")
}

#[path = "garrison_owner_team_world/entry_and_transfer.rs"]
mod entry_and_transfer;
#[path = "garrison_owner_team_world/cave_travel.rs"]
mod cave_travel;
#[path = "garrison_owner_team_world/roster_roundtrip.rs"]
mod roster_roundtrip;
#[path = "garrison_owner_team_world/shared_capacity.rs"]
mod shared_capacity;
