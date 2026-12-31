//! Authored object/locomotor fixture shared by owned Chinook flight regressions.

use generals_sim::chinook::ChinookAiState;
use crate::command_executor::CommandExecutor;
use crate::command_system::{CommandResult, CommandType, DropTarget, GameCommand, ModifierKeys};
use crate::game_logic::{AIState, GameLogic, ObjectId, Player, Team};
use glam::Vec3;

pub(super) fn flight_world() -> GameLogic {
    // C++ loads Locomotor.ini and Object INI as ordered startup content
    // (GameEngine.cpp:428-458) before any Object is created.
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "FlightOwner", true));
    logic.add_player(Player::new(1, Team::GLA, "Opponent", false));
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            r#"
Locomotor Hq46k12ChinookLocomotor
  Surfaces = AIR
  Speed = 30
  SpeedDamaged = 30
  TurnRate = 180
  Acceleration = 100
  AccelerationDamaged = 100
  Braking = 100
  Lift = 300
  LiftDamaged = 300
  SpeedLimitZ = 30
  Appearance = HOVER
  PreferredHeight = 100
  PreferredHeightDamping = 1
  AllowAirborneMotiveForce = Yes
  ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
End
Locomotor LightShuttleLocomotor
  Surfaces = AIR
  Speed = 42
  SpeedDamaged = 32
  TurnRate = 210
  Acceleration = 110
  AccelerationDamaged = 90
  Braking = 110
  Lift = 300
  LiftDamaged = 300
  SpeedLimitZ = 30
  Appearance = HOVER
  PreferredHeight = 106
  PreferredHeightDamping = 1
  AllowAirborneMotiveForce = Yes
  ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
End
"#,
        )
        .expect("authored locomotor");
    logic
        .admit_locomotor_definitions(locomotors)
        .expect("authored locomotor admitted before Object content");
    logic
        .admit_object_ini_sources([(
            "hq46k12_chinook.ini".to_string(),
            r#"
Object Hq46k12CombatChinook
  KindOf = PRELOAD SELECTABLE CAN_ATTACK VEHICLE AIRCRAFT TRANSPORT
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 350
    InitialHealth = 350
  End
  Geometry = BOX
  GeometryMajorRadius = 22.0
  GeometryMinorRadius = 7.0
  GeometryHeight = 10.0
  GeometryIsSmall = No
  Behavior = ChinookAIUpdate ModuleTag_AI
    MaxBoxes = 8
    NumRopes = 4
    MinDropHeight = 40
    RappelSpeed = 30
  End
  Behavior = TransportContain ModuleTag_Contain
    Slots = 2
    AllowInsideKindOf = INFANTRY
    PassengersAllowedToFire = Yes
  End
  Locomotor = SET_NORMAL Hq46k12ChinookLocomotor
  Draw = W3DModelDraw ModuleTag_Draw
    DefaultConditionState
      Model = NONE
    End
  End
End
Object LightShuttle
  KindOf = PRELOAD SELECTABLE VEHICLE AIRCRAFT TRANSPORT
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Geometry = BOX
  GeometryMajorRadius = 12.0
  GeometryMinorRadius = 5.0
  GeometryHeight = 8.0
  GeometryIsSmall = No
  Behavior = ChinookAIUpdate ModuleTag_AI
    MaxBoxes = 2
    NumRopes = 1
    MinDropHeight = 40
    RappelSpeed = 30
  End
  Locomotor = SET_NORMAL LightShuttleLocomotor
End
Object Hq46k12Rappeller
  KindOf = PRELOAD SELECTABLE INFANTRY CAN_RAPPEL
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#
                .to_string(),
        )])
        .expect("authored Object content admitted before NewGame");
    logic
}

pub(super) fn authored_match() -> (GameLogic, ObjectId, ObjectId) {
    let mut logic = flight_world();
    let transport = logic
        .create_object(
            "Hq46k12CombatChinook",
            Team::USA,
            Vec3::new(40.0, 100.0, 40.0),
        )
        .expect("authored transport");
    let passenger = logic
        .create_object("Hq46k12Rappeller", Team::USA, Vec3::new(35.0, 0.0, 40.0))
        .expect("authored passenger");
    let transport_object = logic.host_object_mut(transport).unwrap();
    // C++ ActiveBody initializes current health from InitialHealth, whose
    // omitted default is zero. These flight participants must begin alive.
    assert_eq!(transport_object.active_body_ledger.health.current, 350.0);
    assert!(
        transport_object.aircraft.chinook_ai.is_some(),
        "actual spawn installed flight runtime"
    );
    assert!(
        (transport_object.movement.max_speed - 30.0).abs() < 0.001,
        "authored locomotor reached its actual owner"
    );
    assert_eq!(
        transport_object.motion.locomotor.loco_appearance,
        crate::game_logic::LocomotorAppearance::Hover
    );
    assert_eq!(
        transport_object.motion.locomotor.loco_behavior_z,
        crate::game_logic::LocomotorBehaviorZ::SurfaceRelativeHeight
    );
    assert!((transport_object.max_lift_per_tick_squared() - 300.0 / 900.0).abs() < 0.0001);
    assert_eq!(
        transport_object.motion.locomotor.max_lift,
        crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_LIFT_CAP
    );
    assert!(
        (transport_object
            .motion
            .locomotor
            .selected_locomotor_definition
            .as_deref()
            .unwrap()
            .max_lift_damaged
            - 300.0 / 900.0)
            .abs()
            < 0.0001
    );
    // SpeedLimitZ = 30 units per second at 30 logic frames per second.
    assert!((transport_object.motion.locomotor.speed_limit_z - 1.0).abs() < 0.0001);
    assert!(transport_object.allows_airborne_motive_force());
    assert_ne!(
        transport_object.motion.locomotor.locomotor_surfaces & generals_sim::pathfinding::SURFACE_AIR,
        0
    );
    assert!(transport_object.add_occupant(passenger));
    // OpenContain::addOrRemoveObjFromWorld removes the enclosed rider's
    // PartitionData before Object::onContainedBy (OpenContain.cpp).
    let (passenger_object, partition) = logic.host_object_and_partition_mut(passenger).unwrap();
    assert_eq!(passenger_object.active_body_ledger.health.current, 100.0);
    passenger_object.set_contained_by_with_partition_owner(Some(transport), true, partition);
    let frame = logic.timing.frame;
    let (passenger_object, audio_events) =
        logic.host_object_and_audio_events_mut(passenger).unwrap();
    passenger_object.set_ai_state(
        AIState::Docked,
        frame,
        &mut crate::game_logic::ObjectAudio::queue(audio_events),
    );
    (logic, transport, passenger)
}

pub(super) fn combat_drop(logic: &mut GameLogic, transport: ObjectId) {
    let command = GameCommand {
        command_type: CommandType::CombatDrop {
            target: DropTarget::Location(Vec3::new(240.0, 0.0, 40.0)),
        },
        player_id: 0,
        command_id: 46_012,
        timestamp: std::time::SystemTime::UNIX_EPOCH,
        selected_units: vec![transport],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(
        CommandExecutor::new(logic, 0)
            .execute_command(command)
            .unwrap() == CommandResult::Success);
    let object = logic.host_object(transport).unwrap();
    assert_eq!(
        object.aircraft.chinook_ai.as_ref().unwrap().state,
        ChinookAiState::MoveToCombatDrop
    );
    assert!(
        !object.movement.path.is_empty(),
        "real command installed the locomotor path"
    );
}
