//! Real command and owned-frame regressions for Chinook flight/locomotor ownership.

use super::flight_fixture::{authored_match, combat_drop};
use generals_sim::chinook::{ChinookAiState, ChinookFlightStatus};
use crate::command_executor::CommandExecutor;
use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
use crate::game_logic::{AIState, LocoGoalType, Team};
use glam::Vec3;

// The existing authored locomotor catalog is process-owned. Each regression
// owns a fresh child process, so its unique catalog definition never escapes
// into another test. Mutable match state below remains owned by GameLogic.
#[cfg(not(target_arch = "wasm32"))]
fn isolated(test: &str, run: impl FnOnce()) {
    isolated_in(module_path!(), test, run)
}

/// Run `test` from `module_path` in its own child process.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn isolated_in(module_path: &str, test: &str, run: impl FnOnce()) {
    const CHILD: &str = "GENERALS_CHINOOK_FLIGHT_CHILD";
    if std::env::var(CHILD).ok().as_deref() == Some(test) {
        // The child owns its process; bind one CommonServices for the run.
        let common = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, run);
        return;
    }
    let module = module_path.split_once("::").unwrap().1;
    let exact = format!("{module}::{test}");
    use std::io::Read;
    use std::process::Stdio;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn exact Chinook regression");
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).unwrap();
            bytes
        })
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll child") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            timed_out = true;
            let _ = child.kill();
            break child.wait().expect("reap stalled Chinook child");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let output = readers.map(|reader| {
        String::from_utf8_lossy(&reader.join().expect("drain child output")).into_owned()
    });
    assert!(
        !timed_out,
        "Chinook child {exact} exceeded 30 seconds: {output:?}"
    );
    assert!(
        status.success(),
        "Chinook child {exact} failed: {status}: {output:?}"
    );
    assert!(
        output[0].contains("1 passed; 0 failed"),
        "exact Chinook child must run one regression: {output:?}"
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn authored_combat_drop_full_frame_obeys_one_locomotor_step() {
    isolated(
        "authored_combat_drop_full_frame_obeys_one_locomotor_step",
        || {
            let (mut logic, transport, passenger) = authored_match();
            combat_drop(&mut logic, transport);
            let before = logic.host_object(transport).unwrap().get_position();
            let frame = logic.timing.frame;
            logic.update_with_dt(1.0 / 30.0);
            assert_eq!(logic.timing.frame, frame + 1, "actual full logic frame advanced");
            let object = logic.host_object(transport).unwrap();
            let after = object.get_position();
            let horizontal = Vec3::new(after.x - before.x, 0.0, after.z - before.z).length();
            assert!(
                horizontal <= 30.0 / 30.0 + 0.001,
                "one authored locomotor step, not a second hardcoded flight move: {before:?} -> {after:?}"
            );
            assert_eq!(
                logic.host_object(passenger).unwrap().transit.contained_by,
                Some(transport)
            );
            assert_eq!(
                object.aircraft.chinook_ai.as_ref().unwrap().state,
                ChinookAiState::MoveToCombatDrop
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_flight_callback_observes_pose_without_integrating_again() {
    isolated(
        "live_flight_callback_observes_pose_without_integrating_again",
        || {
            let (mut a, transport, passenger) = authored_match();
            let (mut b, other, _) = authored_match();
            assert_eq!(
                transport, other,
                "two matches intentionally reuse external IDs"
            );
            combat_drop(&mut a, transport);
            let before_a = a.host_object(transport).unwrap().get_position();
            let before_b = b.host_object(other).unwrap().get_position();
            a.tick_chinook_ai(1.0 / 30.0)
                .expect("receiving AI operation succeeds");
            b.tick_chinook_ai(1.0)
                .expect("receiving AI operation succeeds");
            a.tick_chinook_ai(0.0)
                .expect("receiving AI operation succeeds");
            let active = a.host_object(transport).unwrap();
            let idle = b.host_object(other).unwrap();
            assert_eq!(active.get_position(), before_a);
            assert_eq!(idle.get_position(), before_b);
            assert_eq!(
                active.aircraft.chinook_ai.as_ref().unwrap().state,
                ChinookAiState::MoveToCombatDrop
            );
            assert_eq!(idle.aircraft.chinook_ai.as_ref().unwrap().state, ChinookAiState::Idle);
            assert_eq!(
                a.host_object(passenger).unwrap().transit.contained_by,
                Some(transport)
            );
            drop(b);
            a.tick_chinook_ai(1.0 / 30.0)
                .expect("receiving AI operation succeeds");
            assert_eq!(a.host_object(transport).unwrap().get_position(), before_a);
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_takeoff_publishes_explicit_goal_and_preserves_pose() {
    isolated(
        "live_takeoff_publishes_explicit_goal_and_preserves_pose",
        || {
            let (mut logic, transport, _) = authored_match();
            let before = logic.host_object(transport).unwrap().get_position();
            let object = logic.host_object_mut(transport).unwrap();
            let ai = object.aircraft.chinook_ai.as_mut().unwrap();
            ai.state = ChinookAiState::TakingOff;
            ai.flight_status = ChinookFlightStatus::TakingOff;
            ai.dest = [before.x, before.z, before.y + 20.0];
            logic
                .tick_chinook_ai(1.0 / 30.0)
                .expect("receiving AI operation succeeds");
            let object = logic.host_object(transport).unwrap();
            assert_eq!(object.get_position(), before);
            assert_eq!(object.motion.locomotor.locomotor_goal_type, LocoGoalType::PositionExplicit);
            assert_eq!(
                object.movement.target_position,
                Some(before + Vec3::Y * 20.0)
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_takeoff_exit_arms_original_position_path_without_integrating() {
    isolated(
        "live_takeoff_exit_arms_original_position_path_without_integrating",
        || {
            let (mut logic, transport, _) = authored_match();
            let (object, partition) = logic.host_object_and_partition_mut(transport).unwrap();
            let ai = object.aircraft.chinook_ai.as_mut().unwrap();
            let original = [-40.0, 40.0, 100.0];
            ai.original_pos = original;
            ai.begin_takeoff_and_exit();
            // The real locomotor has reached the precise takeoff goal.
            // Retain its MOVING flag to check that the new state replaces the
            // old goal even before the movement phase clears that flag.
            let arrival = Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]);
            object.set_position_with_partition_owner(arrival, 0, &mut Default::default(), partition);
            object.status.moving = true;
            object.set_locomotor_goal_position_explicit(arrival);
            logic
                .tick_chinook_ai(1.0 / 30.0)
                .expect("receiving AI operation succeeds");
            let object = logic.host_object(transport).unwrap();
            assert_eq!(object.get_position(), arrival);
            assert_eq!(
                object.aircraft.chinook_ai.as_ref().unwrap().state,
                ChinookAiState::HeadOffMap
            );
            let goal = Vec3::new(original[0], original[2], original[1]);
            assert_eq!(object.movement.path.last(), Some(&goal));
            assert_eq!(object.movement.target_position, Some(goal));
            assert_eq!(object.motion.locomotor.locomotor_goal_type, LocoGoalType::PositionOnPath);
            assert!(object.motion.navigation.allow_invalid_position);
            assert!(!object.motion.locomotor.precise_z_pos && !object.motion.locomotor.ultra_accurate);
            logic
                .tick_chinook_ai(1.0)
                .expect("receiving AI operation succeeds");
            assert_eq!(
                logic.host_object(transport).unwrap().get_position(),
                arrival
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn authored_evacuation_retains_passenger_through_takeoff_and_landing() {
    isolated(
        "authored_evacuation_retains_passenger_through_takeoff_and_landing",
        || {
            let (mut logic, transport, passenger) = authored_match();
            let second = logic
                .create_object("Hq46k12Rappeller", Team::USA, Vec3::new(35.0, 0.0, 40.0))
                .unwrap();
            assert!(
                logic
                    .host_object_mut(transport)
                    .unwrap()
                    .add_occupant(second)
            );
            let frame = logic.timing.frame;
            let (rider, fixture_partition_rider) =
                logic.host_object_and_partition_mut(second).unwrap();
            rider.set_contained_by_with_partition_owner(
                Some(transport),
                true,
                fixture_partition_rider,
            );
            rider.set_ai_state(
                AIState::Docked,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            // The initial condition is a landed, loaded transport. Every
            // subsequent pose comes from the actual full-frame locomotor.
            let (object, partition) = logic.host_object_and_partition_mut(transport).unwrap();
            let landed = Vec3::new(40.0, 0.0, 40.0);
            object.set_position_with_partition_owner(landed, 0, &mut Default::default(), partition);
            // removeAllContained(FALSE) is immediate even when normal
            // passenger ExitBusy/ExitDelay streaming is unavailable.
            object.transit.passengers.frame_exit_not_busy = 10_000;
            let ai = object.aircraft.chinook_ai.as_mut().unwrap();
            ai.pos = [landed.x, landed.z, landed.y];
            ai.state = ChinookAiState::Idle;
            ai.flight_status = ChinookFlightStatus::Landed;
            let destination = Vec3::new(100.0, 0.0, 40.0);
            // Start broadside to the destination so forward flight cannot
            // satisfy the lateral departure check.
            object.set_orientation_with_partition_owner(std::f32::consts::FRAC_PI_2, partition);
            let initial_yaw = object.get_orientation();
            let command = GameCommand {
                command_type: CommandType::MoveToAndEvacuate {
                    destination,
                    and_exit: false,
                },
                player_id: 0,
                command_id: 46_013,
                timestamp: std::time::SystemTime::UNIX_EPOCH,
                selected_units: vec![transport],
                modifier_keys: ModifierKeys::default(),
            };
            assert!(
                CommandExecutor::new(&mut logic, 0)
                    .execute_command(command)
                    .unwrap() == CommandResult::Success);
            let ai = logic
                .host_object(transport)
                .unwrap()
                .aircraft.chinook_ai
                .as_ref()
                .unwrap();
            assert_eq!(ai.state, ChinookAiState::TakingOff);
            assert_eq!(
                ai.pending_command,
                Some(generals_sim::chinook::ChinookPendingCommand::MoveAndEvacuate {
                    dest: [destination.x, destination.z, destination.y],
                    and_exit: false,
                })
            );
            logic.update_with_dt(1.0 / 30.0);
            let object = logic.host_object(transport).unwrap();
            assert_eq!(
                object.aircraft.chinook_ai.as_ref().unwrap().state,
                ChinookAiState::TakingOff
            );
            assert_eq!(
                logic.host_object(passenger).unwrap().transit.contained_by,
                Some(transport)
            );

            let mut translated_while_climbing = false;
            let mut took_off = false;
            let mut landed_after_flight = false;
            let mut exited = false;
            let mut accepted_landing_destination = None;
            for _ in 0..480 {
                logic.update_with_dt(1.0 / 30.0);
                let object = logic.host_object(transport).unwrap();
                let ai = object.aircraft.chinook_ai.as_ref().unwrap();
                let y = object.get_position().y;
                if ai.state == ChinookAiState::LandAndEvac
                    && accepted_landing_destination.is_none()
                {
                    // The move state must reach the requested XZ first. C++
                    // landing onEnter may then choose a nearby clear landing
                    // position, so the final precise arrival uses that goal.
                    let p = object.get_position();
                    let horizontal =
                        Vec3::new(p.x - destination.x, 0.0, p.z - destination.z).length();
                    assert!(
                        horizontal <= 3.0,
                        "the evacuation approach must reach its requested destination: {p:?} -> {destination:?}"
                    );
                    accepted_landing_destination =
                        Some(Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]));
                }
                if !took_off && ai.state == ChinookAiState::TakingOff && y < 85.0 {
                    let p = object.get_position();
                    if y < 12.0 {
                        assert!((p.x - landed.x).abs() < 0.1, "drift on pad {p:?}");
                    }
                    if p.x > landed.x + 1. && object.movement.velocity.y > 0. {
                        assert!((object.get_orientation() - initial_yaw).abs() < 0.01);
                        translated_while_climbing = true;
                    }
                }
                took_off |= y >= 90.0;
                landed_after_flight |= took_off && y <= 3.0;
                if logic.host_object(passenger).unwrap().transit.contained_by.is_none() {
                    assert!(
                        logic.host_object(second).unwrap().transit.contained_by.is_none(),
                        "the same entry action removes every passenger"
                    );
                    assert!(object.contained_units().is_empty());
                    let p = object.get_position();
                    let landing_destination = accepted_landing_destination
                        .expect("actual flight must approach before precise landing and release");
                    let horizontal = Vec3::new(
                        p.x - landing_destination.x,
                        0.0,
                        p.z - landing_destination.z,
                    )
                    .length();
                    assert!(
                        horizontal <= 3.0,
                        "release must occur at the accepted precise landing destination: {p:?} -> {landing_destination:?}"
                    );
                    assert!(took_off, "passenger cannot exit before real takeoff");
                    assert!(
                        landed_after_flight,
                        "passenger cannot exit before real landing: {y}, {:?}",
                        ai.state
                    );
                    exited = true;
                    break;
                }
                assert_eq!(
                    logic.host_object(passenger).unwrap().transit.contained_by,
                    Some(transport)
                );
            }
            assert!(translated_while_climbing, "no horizontal travel during climb");
            assert!(
                took_off,
                "authored lift must move the owner to its takeoff height"
            );
            assert!(
                landed_after_flight,
                "the actual locomotor must return to the landing height"
            );
            assert!(exited, "the actual evacuation must release its passenger");
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn authored_explicit_vertical_goal_does_not_add_maintain_height_force() {
    isolated(
        "authored_explicit_vertical_goal_does_not_add_maintain_height_force",
        || {
            let (mut logic, transport, _) = authored_match();
            let (object, partition) = logic.host_object_and_partition_mut(transport).unwrap();
            let start = Vec3::new(40.0, 0.0, 40.0);
            object.set_position_with_partition_owner(start, 0, &mut Default::default(), partition);
            object.set_precise_z_and_ultra_accurate(true);
            object.set_locomotor_goal_position_explicit(start + Vec3::Y * 100.0);
            assert_eq!(object.motion.physics.pending_velocity_change.y, 0.0);
            // Exercise the real owned movement phase without a Chinook
            // callback. It already consumes lift/gravity in its height Euler
            // step, so a later maintain-position call must not add another
            // height force targeting the just-captured maintain pose.
            logic.update_movement_for_test(&[transport], 1.0 / 30.0);
            // The locomotor only applies force; PhysicsBehavior::update (the
            // world's physics phase) integrates it and zeroes the accumulator.
            logic
                .integrate_owned_physics_motion_with_effects(&mut Default::default())
                .unwrap();
            let object = logic.host_object(transport).unwrap();
            assert!(object.get_position().y > start.y);
            assert!(object.movement.velocity.y > 0.0);
            assert!(
                object.motion.physics.pending_velocity_change.y.abs() < 0.00001,
                "one explicit-goal height update must consume its force, without a second maintain-height force: {}",
                object.motion.physics.pending_velocity_change.y
            );
        },
    );
}

/// ChinookTakeoffOrLandingState::onEnter: findPositionAround clears the landing
/// spot of other objects. PartitionFilterWouldCollide gates on the vertical
/// interval, so only a Chinook already sitting on the ground blocks the spot
/// (airborne ones at another height do not, same as C++): the second Chinook
/// lands beside the first, not on it.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_host_chinooks_unstack_landing_dest() {
    isolated("live_host_chinooks_unstack_landing_dest", || {
        let (mut logic, landed, _) = authored_match();
        let air = logic.host_object(landed).unwrap().get_position();
        let ground = Vec3::new(air.x, 0.0, air.z);
        let (object, partition) = logic.host_object_and_partition_mut(landed).unwrap();
        object.set_position_with_partition_owner(ground, 0, &mut Default::default(), partition);
        let arriving = logic
            .create_object("Hq46k12CombatChinook", Team::USA, air)
            .expect("second authored Chinook");
        {
            let object = logic.host_object_mut(arriving).unwrap();
            assert!(object.motion.locomotor.cur_locomotor_name.is_some());
            object.unit_ai_runtime.update_transport_movement(|movement| {
                movement.pending_evacuate = true;
            });
        }
        // PartitionManager::update fills the cells that findPositionAround's
        // collision query reads (ChinookAIUpdate.cpp:236 picks a clear spot).
        logic
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        logic
            .tick_chinook_ai(1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        let object = logic.host_object(arriving).unwrap();
        let ai = object.aircraft.chinook_ai.as_ref().unwrap();
        assert_eq!(ai.flight_status, ChinookFlightStatus::Landing);
        assert_eq!(object.motion.locomotor.locomotor_goal_type, LocoGoalType::PositionExplicit);
        assert!(object.motion.locomotor.precise_z_pos && object.motion.locomotor.ultra_accurate);
        assert_eq!(
            object.movement.target_position,
            Some(Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]))
        );
        let dest = Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]);
        let blocker = logic.host_object(landed).unwrap();
        let probe = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Sphere,
            is_small: true,
            height: 5.0,
            major_radius: 5.0,
            minor_radius: 5.0,
            authored: true,
        };
        assert!(
            !crate::game_logic::partition_geometry::object_would_collide_2d(
                dest,
                &probe,
                0.0,
                blocker.get_position(),
                &blocker.geometry_info(),
                blocker.get_orientation(),
            ),
            "landing spot {dest:?} must clear the landed Chinook at {:?}",
            blocker.get_position()
        );
    });
}

#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
#[test]
fn near_ground_chinook_resolves_occupied_pad_after_ordered_cargo_loss() {
    use crate::fixture_content::supply_status::SupplyStatusRecorder;
    use crate::game_logic::ScriptPresentationEffects;

    isolated("near_ground_chinook_resolves_occupied_pad_after_ordered_cargo_loss", || {
        let (mut logic, blocker, _) = authored_match();
        let (object, partition) = logic.host_object_and_partition_mut(blocker).unwrap();
        let at = Vec3::new(40.0, 0.0, 40.0);
        object.set_position_with_partition_owner(at, 0, &mut Default::default(), partition);

        let close = at + Vec3::Y * 2.0;
        let arriving = logic
            .create_object("Hq46k12CombatChinook", Team::USA, close)
            .unwrap();
        let waiting = logic
            .create_object("Hq46k12Rappeller", Team::USA, at + Vec3::X * 30.0)
            .unwrap();
        assert!(logic.unit_command_set_order_target(waiting, Some(arriving)));
        let frame = logic.timing.frame;
        logic.host_object_mut(waiting).unwrap().set_ai_state(
            AIState::Entering,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let carrier = logic.host_object_mut(arriving).unwrap();
        carrier.set_carried_supply_boxes(3);
        assert_eq!(carrier.get_position(), close);
        assert_eq!(carrier.aircraft.chinook_ai.as_ref().unwrap().state, ChinookAiState::Idle);
        assert_eq!(carrier.aircraft.chinook_ai.as_ref().unwrap().flight_status, ChinookFlightStatus::Flying);
        logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();

        let one_pad_search = game_engine::common::random_value::SessionRandom::from_state(
            logic.timing.logic_random.snapshot(),
        );
        one_pad_search.next_u32();
        let after_entry_random = one_pad_search.snapshot();
        let mut view = SupplyStatusRecorder::default();
        for expected in [
            vec![(arriving, 8, 2), (arriving, 8, 1), (arriving, 8, 0)],
            Vec::new(),
        ] {
            logic.tick_chinook_ai_with_effects(
                1.0 / 30.0,
                &mut ScriptPresentationEffects { view: Some(&mut view), ..Default::default() },
            ).unwrap();
            let callbacks: Vec<_> = view.calls.drain(..).map(|call| {
                assert_eq!(call.draw_modules, 1);
                (call.object_id, call.maximum, call.current)
            }).collect();
            assert_eq!(callbacks, expected);
            assert_eq!(logic.timing.logic_random.snapshot(), after_entry_random);
            let carrier = logic.host_object(arriving).unwrap();
            let ai = carrier.aircraft.chinook_ai.as_ref().unwrap();
            assert_eq!(carrier.carried_supply_boxes(), 0);
            assert_eq!(ai.flight_status, ChinookFlightStatus::Landing);
            let target = Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]);
            assert!(target.distance(close) > 3.0);
            assert_eq!(carrier.motion.locomotor.locomotor_goal_type, LocoGoalType::PositionExplicit);
            assert_eq!(carrier.movement.target_position, Some(target));
            assert!(logic.host_object(waiting).unwrap().transit.contained_by.is_none());
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn chinook_contact_keeps_rider_attached_and_level_flight_clear() {
    isolated("chinook_contact_keeps_rider_attached_and_level_flight_clear", || {
        let (mut logic, first, rider) = authored_match();
        let start = logic.host_object(first).unwrap().get_position();
        let second = logic.create_object("Hq46k12CombatChinook", Team::USA, start)
            .expect("second authored Chinook");
        for _ in 0..16 {
            logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        }
        let a = logic.host_object(first).unwrap();
        let b = logic.host_object(second).unwrap();
        let (p, q) = (a.get_position(), b.get_position());
        assert_eq!(logic.host_object(rider).unwrap().transit.contained_by, Some(first));
        assert_eq!([p.y, q.y], [start.y, start.y]);
        assert!(p.distance(q) >= 13.98, "overlapping authored cabins {p:?} {q:?}");
    });
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_host_chinooks_pass_and_resume_opposing_routes() {
    isolated("live_host_chinooks_pass_and_resume_opposing_routes", || {
        let (mut logic, a, _) = authored_match();
        let start = logic.host_object(a).unwrap().get_position();
        let end = start + Vec3::X * 160.;
        let b = logic.create_object("Hq46k12CombatChinook", Team::USA, end).unwrap();
        let (peer, partition) = logic.host_object_and_partition_mut(b).unwrap();
        peer.set_orientation_with_partition_owner(std::f32::consts::PI, partition);
        logic.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        for (id, goal) in [(a, end), (b, start)] {
            logic.move_object_with_pathfinding_for_test(id, goal.with_y(0.), None);
        }
        let mut closest = f32::MAX;
        let mut lateral = 0.0_f32;
        let mut trace = Vec::new();
        for tick in 0..260 {
            logic.update_with_dt(1. / 30.);
            let [pa, pb] = [a, b].map(|id| logic.host_object(id).unwrap().get_position());
            closest = closest.min(pa.distance(pb));
            lateral = lateral.max((pa.z - pb.z).abs());
            if tick % 20 == 0 {
                trace.push((tick, pa, pb));
            }
            if pa.distance(end) < 8. && pb.distance(start) < 8. {
                assert!(lateral >= 14. && closest >= 14., "lateral={lateral} closest={closest} {trace:?}");
                return;
            }
        }
        panic!("aircraft failed to clear one another: {trace:?}");
    });
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn live_host_chinooks_cross_after_restore() {
    isolated("live_host_chinooks_cross_after_restore", || {
        use super::flight_fixture::flight_world;
        let mut world = flight_world();
        let start = Vec3::new(40., 100., 40.);
        let dx = Vec3::X * 160.;
        let dz = Vec3::Z * 160.;
        let starts = [start, start + dx + dz, start + dx, start + dz];
        let goals = [starts[1], starts[0], starts[3], starts[2]];
        let ids = starts.map(|pos| world.create_object("Hq46k12CombatChinook", Team::USA, pos).unwrap());
        for i in 0..4 {
            let travel = goals[i] - starts[i];
            let (actor, partition) = world.host_object_and_partition_mut(ids[i]).unwrap();
            actor.set_orientation_with_partition_owner(travel.z.atan2(travel.x), partition);
        }
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        for (id, goal) in ids.into_iter().zip(goals) {
            world.move_object_with_pathfinding_for_test(id, goal.with_y(0.), None);
        }
        for _ in 0..70 {
            world.update_with_dt(1. / 30.);
        }
        let dir = tempfile::TempDir::new().unwrap();
        let mut saves = crate::save_load::SaveFileManager::with_save_directory(dir.path());
        saves.init().unwrap();
        saves.quick_save(&world).unwrap();
        let save = saves.load_game_snapshot("quicksave").unwrap();
        let mut loaded = flight_world();
        saves.restore_game_snapshot(&save.snapshot, &mut loaded).unwrap();

        let positions = |w: &crate::game_logic::GameLogic| {
            ids.map(|id| w.host_object(id).unwrap().get_position())
        };
        let mut arrived = [false; 4];
        for tick in 70..480 {
            world.update_with_dt(1. / 30.);
            loaded.update_with_dt(1. / 30.);
            let p = positions(&world);
            let q = positions(&loaded);
            for i in 0..4 {
                assert!(p[i].distance(q[i]) < 0.01, "restore at {tick}: {p:?} {q:?}");
                for peer in &p[..i] {
                    assert!(peer.distance(p[i]) >= 13.98, "contact at {tick}: {p:?}");
                }
                arrived[i] |= p[i].distance(goals[i]) < 8.;
            }
            if arrived == [true; 4] {
                return;
            }
        }
        panic!("routes stalled: {arrived:?}, {:?}", positions(&world));
    });
}
