//! The live helipad state issues goals; the locomotor alone changes pose.
//! C++ JetAIUpdate.cpp:1030–1084 disables its old position interpolation and
//! advances each of the two legs at an inclusive three-unit 3D threshold.

use super::*;
use crate::command_executor::CommandExecutor;
use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
use glam::Vec3;
use generals_sim::helipad_motion::HelipadLeg;

// Authored locomotor definitions still use a process-owned catalog. Isolate
// that fixture dependency without resetting any other test's world or rules.
fn isolated(test: &str, run: impl FnOnce()) {
    isolated_at(module_path!(), test, run);
}

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::game_logic) fn isolated_at(module_path: &str, test: &str, run: impl FnOnce()) {
    use std::io::Read;
    use std::process::Stdio;

    const CHILD: &str = "GENERALS_HELIPAD_MOTION_CHILD";
    let module = module_path.split_once("::").unwrap().1;
    let exact = format!("{module}::{test}");
    if std::env::var(CHILD).ok().as_deref() == Some(exact.as_str()) {
        run();
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, &exact)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn exact helipad regression");
    // Drain both pipes while the child runs; verbose failure output must not
    // fill a pipe and turn an assertion into a misleading watchdog timeout.
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).expect("drain helipad child");
            bytes
        })
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll helipad child") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            timed_out = true;
            child.kill().expect("kill stalled helipad child");
            break child.wait().expect("reap stalled helipad child");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let output = readers.map(|reader| {
        String::from_utf8_lossy(&reader.join().expect("join helipad reader")).into_owned()
    });
    assert!(
        !timed_out,
        "helipad child {exact} exceeded 30 seconds: {output:?}"
    );
    assert!(
        status.success(),
        "helipad child {exact} failed: {status}: {output:?}"
    );
    assert!(
        output[0].contains("1 passed; 0 failed"),
        "exact child ran no regression: {exact}: {output:?}"
    );
}

#[cfg(target_arch = "wasm32")]
pub(in crate::game_logic) fn isolated_at(_: &str, _: &str, run: impl FnOnce()) {
    run();
}

pub(in crate::game_logic) fn authored_match() -> (GameLogic, ObjectId, ObjectId) {
    // C++ GameEngine::init loads Locomotor.ini into the world's
    // TheLocomotorStore before any Object template references it.
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    assert_eq!(locomotors.apply_source(
            r#"
Locomotor HqO7b46HoverLocomotor
  Surfaces = AIR
  Speed = 30
  SpeedDamaged = 30
  TurnRate = 180
  Acceleration = 100
  AccelerationDamaged = 100
  Braking = 100
  Lift = 300
  LiftDamaged = 300
  SpeedLimitZ = 3
  Appearance = HOVER
  PreferredHeight = 100
  AirborneTargetingHeight = 20
  PreferredHeightDamping = 1
  AllowAirborneMotiveForce = Yes
  ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
End
"#
        )
        .expect("authored hover locomotor"),
        1
    );
    let source = r#"
Object HqO7b46Helipad
  KindOf = STRUCTURE SELECTABLE FS_AIRFIELD
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = ParkingPlaceBehavior ModuleTag_Parking
    NumRows = 1
    NumCols = 1
    ApproachHeight = 37
    LandingDeckHeightOffset = 4
    HasRunways = No
    ParkInHangars = No
    HealAmountPerSecond = 10
  End
End
Object HqO7b46Helicopter
  KindOf = PRELOAD SELECTABLE VEHICLE AIRCRAFT PRODUCED_AT_HELIPAD
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
  Behavior = JetAIUpdate ModuleTag_AI
    NeedsRunway = No
  End
  Locomotor = SET_NORMAL HqO7b46HoverLocomotor
End
"#;
    let mut logic = GameLogic::new();
    logic
        .admit_locomotor_definitions(locomotors)
        .expect("authored locomotors admitted before Object content");
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "hq_o7b46_helipad.ini".to_owned(),
                source.to_owned(),
            )])
            .expect("authored paired helipad and helicopter"),
        )
        .expect("receiving helipad module owner");
    logic.add_player(Player::new(0, Team::USA, "HelipadOwner", true));
    let pad = logic
        .create_object("HqO7b46Helipad", Team::USA, Vec3::new(40.0, 0.0, 40.0))
        .expect("authored helipad");
    let heli = logic
        .create_object("HqO7b46Helicopter", Team::USA, Vec3::new(40.0, 100.0, 40.0))
        .expect("authored helicopter");
    let object = logic.objects.get_mut(&heli).unwrap();
    object.work.producer_id = Some(pad);
    assert_eq!(object.owner_player_id, Some(0));
    assert!(GameLogic::object_is_produced_at_helipad(object));
    assert_eq!(object.motion.locomotor.loco_appearance, LocomotorAppearance::Hover);
    assert!((object.movement.max_speed - 30.0).abs() < 0.001);
    assert!((object.motion.locomotor.speed_limit_z - 3.0 / 30.0).abs() < 0.0001);
    // C++ defaults this targeting classification to INT_MAX; the takeoff
    // fixture must author an air target height rather than rely on AI's
    // temporary launch flag surviving actual locomotor updates.
    assert_eq!(object.sensors.vision.airborne_targeting_height, 20);
    let command = GameCommand {
        command_type: CommandType::ReturnToBase,
        player_id: 0,
        command_id: 74_646,
        timestamp: std::time::SystemTime::UNIX_EPOCH,
        selected_units: vec![heli],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(
        CommandExecutor::new(&mut logic, 0)
            .execute_command(command)
            .unwrap() == CommandResult::Success);
    let state = logic.logistics.airfields.helipad_motion.motion(heli).unwrap();
    assert!(state.landing);
    assert_eq!(state.airfield_id, pad);
    assert_eq!(state.leg(), HelipadLeg::First);
    assert!((state.points()[0].y - state.points()[1].y - 41.0).abs() < 0.001);
    assert_eq!(
        logic.objects[&heli].movement.target_position,
        Some(state.points()[0])
    );
    (logic, pad, heli)
}

#[test]
fn authored_helipad_callback_issues_goal_without_integrating_pose() {
    isolated(
        "authored_helipad_callback_issues_goal_without_integrating_pose",
        || {
            let (mut logic, _, heli) = authored_match();
            let before = logic.objects[&heli].get_position();
            let goal = logic.logistics.airfields.helipad_motion.motion(heli).unwrap().points()[0];
            let _ = logic.tick_airfield_parking_heal();
            let object = &logic.objects[&heli];
            assert_eq!(
                object.get_position(),
                before,
                "AI callback must not move its owner"
            );
            assert_eq!(object.movement.target_position, Some(goal));
            assert!(object.motion.locomotor.precise_z_pos && object.motion.locomotor.ultra_accurate);
            assert_eq!(object.motion.locomotor.locomotor_goal_type, LocoGoalType::PositionExplicit);
            assert!(object.transit.contained_by.is_none());
        },
    );
}

#[test]
fn authored_helipad_leg_threshold_is_inclusive_3d_without_pose_snap() {
    isolated(
        "authored_helipad_leg_threshold_is_inclusive_3d_without_pose_snap",
        || {
            let (mut logic, _, heli) = authored_match();
            let path = logic.logistics.airfields.helipad_motion.motion(heli).unwrap().points();
            let outside = path[0] + Vec3::new(0.0, 3.01, 0.0);
            logic.set_fixture_object_position(heli, outside);
            logic
                .step_heli_takeoff_or_landing(heli, &mut Default::default())
                .unwrap();
            assert_eq!(logic.logistics.airfields.helipad_motion.motion(heli).unwrap().leg(), HelipadLeg::First);
            assert_eq!(logic.objects[&heli].get_position(), outside);
            let boundary = path[0] + Vec3::new(0.0, 3.0, 0.0);
            logic.set_fixture_object_position(heli, boundary);
            logic
                .step_heli_takeoff_or_landing(heli, &mut Default::default())
                .unwrap();
            assert_eq!(logic.logistics.airfields.helipad_motion.motion(heli).unwrap().leg(), HelipadLeg::Second);
            assert_eq!(
                logic.objects[&heli].get_position(),
                boundary,
                "leg transition is not a pose snap"
            );
            assert!(logic.objects[&heli].transit.contained_by.is_none());
            assert_eq!(logic.objects[&heli].movement.target_position, Some(path[0]));
            let settled = path[1] + Vec3::new(0.0, 3.0, 0.0);
            logic.set_fixture_object_position(heli, settled);
            logic
                .step_heli_takeoff_or_landing(heli, &mut Default::default())
                .unwrap();
            assert!(logic.logistics.airfields.helipad_motion.motion(heli).is_none());
            assert_eq!(logic.objects[&heli].ai_state(), AIState::Docked);
            assert_eq!(
                logic.objects[&heli].get_position(),
                settled,
                "landing completion preserves observed pose"
            );
            assert!(!logic.objects[&heli].motion.locomotor.precise_z_pos);
        },
    );
}

#[test]
fn authored_helipad_takeoff_completion_enters_owned_idle() {
    isolated(
        "authored_helipad_takeoff_completion_enters_owned_idle",
        || {
            let (mut logic, pad, heli) = authored_match();
            let parking = Vec3::new(40.0, 100.0, 40.0);
            let approach = Vec3::new(50.0, 100.0, 40.0);
            let frame = logic.timing.frame;
            logic.host_object_mut(heli).unwrap().set_ai_state(
                AIState::Attacking,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            logic.begin_heli_takeoff_or_landing(heli, pad, parking, approach, false);
            logic
                .step_heli_takeoff_or_landing(heli, &mut Default::default())
                .unwrap();
            assert_eq!(logic.logistics.airfields.helipad_motion.motion(heli).unwrap().leg(), HelipadLeg::Second);
            logic.set_fixture_object_position(heli, approach);
            logic
                .step_heli_takeoff_or_landing(heli, &mut Default::default())
                .unwrap();

            let jet = logic.host_object(heli).unwrap();
            assert_eq!(jet.ai_state(), AIState::Idle);
            assert!(!jet.orders.idle_mood_reset_pending);
            assert!(jet.status.airborne_target);
            assert!(!jet.motion.locomotor.precise_z_pos);
        },
    );
}

#[test]
fn authored_helipad_full_frame_has_only_the_driving_locomotor_motion() {
    isolated(
        "authored_helipad_full_frame_has_only_the_driving_locomotor_motion",
        || {
            let (mut actual, _, heli) = authored_match();
            let (mut control, _, control_heli) = authored_match();
            assert_eq!(heli, control_heli);
            // Both matches retain the real command's authored target, flags,
            // locomotor and pose. Consume the already-installed RTB request
            // in both, so the control cannot reconstruct the callback while
            // isolating the second integration from ordinary full-frame work.
            actual
                .objects
                .get_mut(&heli)
                .unwrap()
                .aircraft.flights.return_to_base_requested = false;
            control
                .objects
                .get_mut(&heli)
                .unwrap()
                .aircraft.flights.return_to_base_requested = false;
            control.logistics.airfields.helipad_motion.remove(heli);
            let before = actual.objects[&heli].get_position();
            for _ in 0..2 {
                let frame = actual.timing.frame;
                actual.update_with_dt(LOGIC_FRAME_TIMESTEP);
                control.update_with_dt(LOGIC_FRAME_TIMESTEP);
                assert_eq!(actual.timing.frame, frame + 1);
                assert_eq!(control.timing.frame, actual.timing.frame);
                assert_eq!(
                    actual.objects[&heli].get_position(),
                    control.objects[&heli].get_position(),
                    "same locomotor input must not gain a second movement in the later AI callback"
                );
            }
            assert_ne!(
                actual.objects[&heli].get_position(),
                before,
                "actual owned frame-1 movement must progress vertically"
            );
        },
    );
}

#[test]
fn authored_helipad_callbacks_use_the_driving_same_id_owner() {
    isolated(
        "authored_helipad_callbacks_use_the_driving_same_id_owner",
        || {
            let (mut first, _, heli) = authored_match();
            let (mut second, _, other) = authored_match();
            assert_eq!(heli, other);
            let first_goal = first.logistics.airfields.helipad_motion.motion(heli).unwrap().points()[0];
            let second_goal = second.logistics.airfields.helipad_motion.motion(other).unwrap().points()[0];
            let first_pose = first_goal + Vec3::new(0.0, 3.0, 0.0);
            let second_pose = second_goal + Vec3::new(0.0, 40.0, 0.0);
            first.set_fixture_object_position(heli, first_pose);
            second.set_fixture_object_position(other, second_pose);
            first
                .step_heli_takeoff_or_landing(heli, &mut Default::default())
                .unwrap();
            assert_eq!(first.logistics.airfields.helipad_motion.motion(heli).unwrap().leg(), HelipadLeg::Second);
            assert_eq!(second.logistics.airfields.helipad_motion.motion(other).unwrap().leg(), HelipadLeg::First);
            assert_eq!(second.objects[&other].get_position(), second_pose);
            second
                .step_heli_takeoff_or_landing(other, &mut Default::default())
                .unwrap();
            assert_eq!(first.objects[&heli].get_position(), first_pose);
            assert_eq!(second.objects[&other].get_position(), second_pose);
            assert_eq!(first.logistics.airfields.helipad_motion.motion(heli).unwrap().leg(), HelipadLeg::Second);
            assert_eq!(second.logistics.airfields.helipad_motion.motion(other).unwrap().leg(), HelipadLeg::First);
        },
    );
}

#[test]
fn airfield_return_after_reload_targets_the_destroyed_producer() {
    isolated(
        "airfield_return_after_reload_targets_the_destroyed_producer",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::WorldSnapshot};

            let (mut source, pad, aircraft) = authored_match();
            let wreck = source.host_object(pad).unwrap().get_position();
            assert_eq!(
                source.host_object(aircraft).unwrap().jet_producer_location_vec(),
                Some(wreck)
            );
            source.logistics.airfields.helipad_motion.remove(aircraft);
            source.release_airfield_parking_space_for_jet(aircraft);
            source.set_fixture_object_position(aircraft, Vec3::new(135.0, 120.0, 170.0));
            source.destroy_object(pad).unwrap();
            source.process_destroy_list();
            assert!(source.host_object(pad).is_none());
            assert!(source.host_object(aircraft).unwrap().is_alive());

            let builder = SnapshotBuilder::new();
            let bytes = builder
                .create_world_snapshot(&source)
                .unwrap()
                .to_bytes()
                .unwrap();
            let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
            let (mut restored, restored_pad, restored_aircraft) = authored_match();
            assert_eq!((restored_pad, restored_aircraft), (pad, aircraft));
            let peer = restored.host_object_mut(aircraft).unwrap();
            peer.aircraft.jet_ai.producer_location = Some([75.0, 0.0, 95.0]).into();
            builder.restore_from_snapshot(&saved, &mut restored).unwrap();
            assert!(restored.host_object(pad).is_none());

            for world in [&mut source, &mut restored] {
                world.enter_jet_dead_airfield_return_owned(aircraft);
                let jet = world.host_object(aircraft).unwrap();
                assert_eq!(jet.retained_ai_root_state(), AIState::JetReturnToDeadAirfield);
                assert_eq!(jet.capture_base_ai_continuation().goals.position, wreck);
            }
        },
    );
}

#[test]
fn helipad_save_continues_landing_and_takeoff_from_the_saved_leg() {
    isolated(
        "helipad_save_continues_landing_and_takeoff_from_the_saved_leg",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::WorldSnapshot};

            for landing in [true, false] {
                let (mut source, pad, heli) = authored_match();
                let [approach, parking] = source
                    .logistics.airfields.helipad_motion
                    .motion(heli)
                    .unwrap()
                    .points();
                if !landing {
                    source.begin_heli_takeoff_or_landing(heli, pad, parking, approach, false);
                    source.set_fixture_object_position(heli, parking);
                    source
                        .step_heli_takeoff_or_landing(heli, &mut Default::default())
                        .unwrap();
                }
                source
                    .host_object_mut(heli)
                    .unwrap()
                    .aircraft.flights.return_to_base_requested = false;
                let motion = source.logistics.airfields.helipad_motion.motion(heli).unwrap();
                let builder = SnapshotBuilder::new();
                let bytes = builder
                    .create_world_snapshot(&source)
                    .unwrap()
                    .to_bytes()
                    .unwrap();
                let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
                let (mut restored, restored_pad, restored_heli) = authored_match();
                assert_eq!((restored_pad, restored_heli), (pad, heli));
                builder
                    .restore_from_snapshot(&saved, &mut restored)
                    .unwrap();
                assert_eq!(restored.logistics.airfields.helipad_motion.motion(heli), Some(motion));

                for goal in motion.points().into_iter().skip(usize::from(!landing)) {
                    for world in [&mut source, &mut restored] {
                        world.set_fixture_object_position(heli, goal);
                        world
                            .step_heli_takeoff_or_landing(heli, &mut Default::default())
                            .unwrap();
                    }
                    assert_eq!(
                        source.logistics.airfields.helipad_motion.motion(heli),
                        restored.logistics.airfields.helipad_motion.motion(heli),
                    );
                    let expected = source.host_object(heli).unwrap();
                    let actual = restored.host_object(heli).unwrap();
                    assert_eq!(
                        actual.movement.target_position,
                        expected.movement.target_position
                    );
                    assert_eq!(actual.transit.contained_by, expected.transit.contained_by);
                    assert_eq!(actual.ai_state(), expected.ai_state());
                }

                assert!(restored.logistics.airfields.helipad_motion.motion(heli).is_none());
                assert_eq!(
                    restored.host_object(heli).unwrap().transit.contained_by,
                    landing.then_some(pad)
                );
            }
        },
    );
}
