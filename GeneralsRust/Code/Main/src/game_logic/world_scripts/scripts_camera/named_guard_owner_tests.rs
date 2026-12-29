//! CPP ScriptActions.cpp1861 / AIUpdate.cpp4014: Guard belongs to its session.
use super::named_command_test_support::{execute, world};
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::ScriptActionType;

fn guard(world: &mut GameLogic, name: &str) {
    assert_eq!(
        execute(world, &[(ScriptActionType::NamedGuard, name, "")]),
        1
    );
}

#[derive(Debug, PartialEq)]
struct GuardObservation {
    state: AIState,
    anchor: Option<Vec3>,
    guard_target: Option<ObjectId>,
    mode: GuardMode,
    source: u32,
    scan_deadline: Option<u32>,
    attack_target: Option<ObjectId>,
    position: Vec3,
    moving: bool,
}

fn projection(world: &GameLogic, id: ObjectId) -> GuardObservation {
    let unit = world.host_object(id).unwrap();
    GuardObservation {
        state: unit.ai_state().clone(),
        anchor: unit.guard_position(),
        guard_target: unit.active_guard_target(),
        mode: unit.orders.guard_mode,
        source: unit.orders.last_command_source,
        scan_deadline: unit.unit_ai_runtime.guard_scan_deadline(),
        attack_target: unit.targeting.target,
        position: unit.get_position(),
        moving: unit.status.moving,
    }
}

#[test]
fn guard_action_walk_calibration() {
    let (mut world, _, _) = world();
    assert_eq!(execute(&mut world, &[]), 1);
}

#[test]
fn guard_enters_driving_object_at_current_position_with_normal_script_order() {
    let (mut first, id, _) = world();
    let (mut second, second_id, _) = world();
    assert_eq!(id, second_id);
    let position = first.host_object(id).unwrap().get_position();
    first
        .host_object_mut(id)
        .unwrap()
        .set_guard_mode(GuardMode::WithoutPursuit);
    guard(&mut first, "NamedUnit");
    let unit = first.host_object(id).unwrap();
    assert_eq!(unit.motion.navigation.formation_id, 19);
    assert_eq!(unit.motion.navigation.formation_offset, glam::Vec2::new(4.0, 6.0));
    assert_eq!(
        unit.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("BasicHumanLocomotor")
    );
    assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
    assert_eq!(unit.guard_position(), Some(position));
    assert_eq!(unit.active_guard_target(), None);
    assert_eq!(unit.orders.guard_mode, GuardMode::Normal);
    assert_eq!(unit.ai_state(), AIState::GuardingArea);
    assert_eq!(
        unit.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(second.host_object(id).unwrap().motion.navigation.formation_id, 19);
    assert_eq!(
        second.host_object(id).unwrap().active_guard_position(),
        None
    );
    second.reset();
    assert_eq!(
        first.host_object(id).unwrap().active_guard_position(),
        Some(position)
    );
}

#[test]
fn guard_reentry_replaces_previous_object_area_and_route() {
    let (mut world, id, target) = world();
    guard(&mut world, "NamedUnit");
    let frame = world.timing.frame;
    let (unit, attack_events) = world.host_object_and_attack_events_mut(id).unwrap();
    unit.set_guard_target(
        Some(target),
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_guard_area_trigger(Some("PreviousArea".into()));
    unit.set_guard_mode(GuardMode::FlyingUnitsOnly);
    unit.set_target(
        Some(target),
        frame,
        attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_target_location(
        Some(Vec3::splat(400.0)),
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_force_attack(true);
    unit.motion.navigation.pending_move = Some(Vec3::splat(300.0));
    unit.motion.navigation.requested_destination = Some(Vec3::splat(300.0));
    unit.motion.navigation.waiting_for_path = true;
    unit.movement.set_path_coords(vec![Vec3::splat(300.0)]);
    unit.set_guard_chase_phase(GuardChasePhase::Inner);
    unit.set_guard_chase_give_up_frame(Some(999));
    unit.unit_ai_runtime.set_guard_scan_deadline(Some(900));
    unit.unit_ai_runtime
        .observe_guard_anchor(Vec3::splat(900.0));
    let position = Vec3::new(120.0, 7.0, 130.0);
    world.set_fixture_object_position(id, position);
    world.timing.frame = 100;
    guard(&mut world, "NamedUnit");
    let unit = world.host_object(id).unwrap();
    assert_eq!(unit.guard_position(), Some(position));
    assert_eq!(unit.active_guard_target(), None);
    assert_eq!(unit.active_guard_area(), None);
    assert_eq!(unit.orders.guard_mode, GuardMode::Normal);
    assert_eq!(unit.targeting.target, None);
    assert_eq!(unit.targeting.target_location, None);
    assert!(!unit.targeting.force_attack);
    assert_eq!(unit.motion.navigation.pending_move, None);
    assert_ne!(unit.motion.navigation.requested_destination, Some(Vec3::splat(300.0)));
    assert!(!unit.movement.path.iter().any(|point| *point == Vec3::splat(300.0)));
    assert_eq!(unit.guard_chase_phase(), GuardChasePhase::None);
    assert_eq!(unit.guard_chase_give_up_frame(), None);
    assert_eq!(unit.unit_ai_runtime.guard_anchor(), None);
    assert!(
        unit.unit_ai_runtime
            .guard_scan_deadline()
            .is_some_and(|frame| (100..=160).contains(&frame))
    );
}

#[test]
fn guard_snapshot_continues_without_a_reissued_command() {
    use super::guard_return_rate_control_tests::authored_rates;
    let (mut source, id, target) = world();
    // An unconfigured guard has zero vision and zero scan modifier. Give
    // both sessions the same AIData and save a guard that can see its enemy.
    authored_rates(&mut source, 30, 15);
    source.host_object_mut(id).unwrap().sensors.vision.vision_range = 100.;
    let distance = source.host_object(id).unwrap().get_position()
        .distance(source.host_object(target).unwrap().get_position());
    assert!(source.host_std_guard_ranges(id).0 > distance);
    // Different factions do not imply hostility: map admission owns diplomacy.
    source
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    guard(&mut source, "NamedUnit");
    let saved = projection(&source, id);
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let (mut restored, _, _) = world();
    authored_rates(&mut restored, 30, 15);
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(projection(&restored, id), saved);
    assert_eq!(saved.mode, GuardMode::Normal);
    assert_eq!(
        saved.source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    let mut acquired = false;
    for frame in 1..90 {
        for world in [&mut source, &mut restored] {
            world.timing.frame = frame;
            world
                .update_ai(&[id], 1.0 / 30.0)
                .expect("receiving AI operation succeeds");
        }
        acquired |= source.host_object(id).unwrap().targeting.target.is_some();
        assert_eq!(
            projection(&restored, id),
            projection(&source, id),
            "continuation frame {frame}"
        );
    }
    assert!(
        acquired,
        "saved Guard must acquire a real enemy through the AI phase"
    );
    let continued = projection(&restored, id);
    source.reset();
    assert_eq!(projection(&restored, id), continued);
}

#[test]
fn guard_missing_exact_name_and_absent_ai_are_inert() {
    let (mut world, id, _) = world();
    for name in ["Absent", "namedunit", ""] {
        guard(&mut world, name);
    }
    world
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(false));
    guard(&mut world, "NamedUnit");
    let unit = world.host_object(id).unwrap();
    assert_eq!(unit.motion.navigation.formation_id, 19);
    assert_eq!(unit.guard_position(), None);
    assert_eq!(
        unit.motion.locomotor.cur_locomotor_name.as_deref(),
        Some("RedguardLocomotor")
    );
}

#[test]
fn guard_does_not_idle_passengers() {
    let (mut world, id, target) = world();
    let passenger = world
        .create_object_for_player("OwnedNamedInfantry", 1, Vec3::ZERO)
        .unwrap();
    let frame = world.timing.frame;
    {
        let (object, attack_events) = world.host_object_and_attack_events_mut(passenger).unwrap();
        object.set_target(
            Some(target),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    };
    world.host_object_mut(id).unwrap().transit.occupants.push(passenger);
    guard(&mut world, "NamedUnit");
    assert_eq!(world.host_object(passenger).unwrap().targeting.target, Some(target));
}

// Tests below additionally exercise command admission on the owned route.
#[test]
fn guard_rejected_admission_keeps_formation_and_selects_normal() {
    let setters: [fn(&mut Object); 5] = [
        |u| u.status.effectively_dead = true,
        |u| {
            u.active_body_ledger.health.current = 0.0;
        },
        |u| {
            u.template_mut().add_kind_of(KindOf::Immobile);
        },
        |u| {
            u.template_mut().add_kind_of(KindOf::Projectile);
        },
        |u| u.status.disabled.held = true,
    ];
    for reject in setters {
        let (mut world, id, _) = world();
        reject(world.host_object_mut(id).unwrap());
        guard(&mut world, "NamedUnit");
        let unit = world.host_object(id).unwrap();
        assert_eq!(unit.motion.navigation.formation_id, 19);
        assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
        assert_eq!(unit.guard_position(), None);
        assert_eq!(
            unit.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
        );
    }
}

#[test]
fn guard_sleep_gate_uses_controller_instead_of_locality() {
    for human in [false, true] {
        let (mut world, id, _) = world();
        world.roster.players.get_mut(&1).unwrap().is_human = human;
        assert!(world.select_local_player((!human).then_some(1)));
        world
            .host_object_mut(id)
            .unwrap()
            .set_ai_attitude(crate::game_logic::host_strategy_center::HostAiAttitude::Sleep);
        guard(&mut world, "NamedUnit");
        let unit = world.host_object(id).unwrap();
        assert_eq!(unit.motion.navigation.formation_id, 19);
        assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
        assert_eq!(unit.guard_position().is_some(), human);
    }
}

#[test]
fn guard_exits_old_hunt_and_attack_submachine() {
    let (mut world, id, target) = world();
    assert!(world.unit_command_patrol(id));
    let frame = world.timing.frame;
    let (unit, attack_events) = world.host_object_and_attack_events_mut(id).unwrap();
    unit.set_ai_state(
        AIState::Attacking,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_target(
        Some(target),
        frame,
        attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.status.weapon.firing = true;
    unit.status.weapon.aiming = true;
    unit.status.attacking = true;
    unit.status.weapon.ignoring_stealth = true;
    unit.armament.firing.leech_range_active_primary = true;
    unit.turrets.turret_ai.turret_enabled = true;
    unit.set_turret_target_object(Some(target), true);
    guard(&mut world, "NamedUnit");
    let unit = world.host_object(id).unwrap();
    assert!(!unit.is_hunting());
    assert_eq!(unit.unit_ai_runtime.hunt_scan_deadline(), None);
    assert!(!unit.status.weapon.firing);
    assert!(!unit.status.weapon.aiming);
    assert!(!unit.status.attacking);
    assert!(!unit.status.weapon.ignoring_stealth);
    assert!(!unit.armament.firing.leech_range_active_primary);
    assert_eq!(unit.turrets.turret_ai.turret_target_id, None);
}

#[test]
fn guard_this_object_uses_only_the_supplied_owned_id() {
    use generals_sim::scripting::driver::ScriptExecutionDriver;
    use generals_sim::scripting::world::ScriptNamedCommand;
    let (mut world, id, other) = world();
    for supplied in [None, Some(u32::MAX)] {
        HostScriptExecutionDriver::new(&mut world)
            .named_command(
                ScriptNamedCommand::Guard {
                    unit: generals_sim::scripting::program::THIS_OBJECT,
                },
                supplied,
            )
            .unwrap()
            .unwrap();
        assert_eq!(world.host_object(id).unwrap().active_guard_position(), None);
    }
    HostScriptExecutionDriver::new(&mut world)
        .named_command(
            ScriptNamedCommand::Guard {
                unit: generals_sim::scripting::program::THIS_OBJECT,
            },
            Some(id.0),
        )
        .unwrap()
        .unwrap();
    assert!(
        world
            .host_object(id)
            .unwrap()
            .guard_position()
            .is_some()
    );
    assert_eq!(
        world.host_object(other).unwrap().active_guard_position(),
        None
    );
}

#[test]
fn guard_script_anchor_is_not_clipped_to_playable_bounds() {
    let (mut world, id, _) = world();
    let position = Vec3::new(-25.0, 7.0, 1050.0);
    world.set_fixture_object_position(id, position);
    guard(&mut world, "NamedUnit");
    assert_eq!(
        world.host_object(id).unwrap().active_guard_position(),
        Some(position)
    );
}

#[test]
fn guard_reentry_clears_only_its_own_inner_common_target() {
    let (mut first, id, target) = world();
    let (mut other, _, _) = world();
    for world in [&mut first, &mut other] {
        let unit = world.host_object_mut(id).unwrap();
        unit.identity.team_instance_name = "OwnedGuardTeam".into();
        unit.set_guard_chase_phase(GuardChasePhase::Inner);
        world.bind_common_target_fixture(id, "OwnedGuardTeam");
        world.set_fixture_common_target(id, target);
    }
    guard(&mut first, "NamedUnit");
    assert_eq!(first.fixture_common_target(id), None);
    assert_eq!(other.fixture_common_target(id), Some(target));
}

#[test]
fn guard_disabled_masks_reject_after_script_preparation() {
    let setters: [fn(&mut ObjectStatus); 11] = [
        |s| s.disabled.underpowered = true,
        |s| s.disabled.unmanned = true,
        |s| s.disabled.hacked = true,
        |s| s.disabled.emp = true,
        |s| s.disabled.paralyzed = true,
        |s| s.disabled.subdued = true,
        |s| s.disabled.freefall = true,
        |s| s.disabled.default = true,
        |s| s.disabled.script_disabled = true,
        |s| s.disabled.script_underpowered = true,
        |s| s.disabled.held = true,
    ];
    for reject in setters {
        let (mut world, id, _) = world();
        reject(&mut world.host_object_mut(id).unwrap().status);
        guard(&mut world, "NamedUnit");
        let unit = world.host_object(id).unwrap();
        assert_eq!(unit.motion.navigation.formation_id, 19);
        assert_eq!(unit.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_NORMAL"));
        assert_eq!(unit.guard_position(), None);
        assert_eq!(
            unit.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
        );
    }
}

#[test]
fn guard_movement_save_and_presentation_keep_the_receiving_world() {
    use generals_sim::object::ai::GuardPhase;
    use crate::presentation_frame::PresentationFrame;
    let (mut owner, id) = super::guard_return_rate_control_tests::unfinished_return();
    let (mut peer, peer_id, _) = world();
    assert_eq!(id, peer_id);
    owner
        .host_object_mut(id)
        .unwrap()
        .unit_ai_runtime
        .set_guard_scan_deadline(Some(500));
    let start = owner.host_object(id).unwrap().get_position();
    peer.set_fixture_object_position(peer_id, Vec3::new(900.0, 0.0, 900.0));
    guard(&mut peer, "NamedUnit");
    let peer_before = projection(&peer, peer_id);
    let frozen_peer = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    let peer_actor = frozen_peer
        .objects
        .iter()
        .find(|row| row.id == peer_id)
        .unwrap();
    assert_eq!(peer_actor.orders.guard_position, peer_before.anchor);
    assert_ne!(
        peer_actor.orders.guard_position,
        owner.host_object(id).unwrap().active_guard_position()
    );
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&owner).unwrap();
    // Restore into the same authored map/player definitions, not a bare world.
    let (mut restored, _, _) = world();
    // C++ loads AIData.ini before any load; the receiving world carries the
    // same guard scan rates, which bound each drawn scan deadline.
    super::guard_return_rate_control_tests::authored_rates(&mut restored, 60, 7);
    restored.definitions.templates = owner.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    for frame in 100..250 {
        for receiving in [&mut owner, &mut restored] {
            receiving.timing.frame = frame;
            receiving.tick_host_guard_states(&[id]);
            if receiving
                .host_object(id)
                .unwrap()
                .unit_ai_runtime
                .guard_phase()
                != Some(GuardPhase::Idle)
            {
                receiving.update_movement_for_test(&[id], 1.0 / 30.0);
            }
        }
        assert_eq!(
            projection(&owner, id),
            projection(&restored, id),
            "saved guard continuation frame {frame}"
        );
        assert_eq!(projection(&peer, peer_id), peer_before);
        if owner.host_object(id).unwrap().unit_ai_runtime.guard_phase() == Some(GuardPhase::Idle) {
            break;
        }
    }
    assert_eq!(
        owner.host_object(id).unwrap().unit_ai_runtime.guard_phase(),
        Some(GuardPhase::Idle)
    );
    assert_ne!(owner.host_object(id).unwrap().get_position(), start);
    assert!(!owner.host_object(id).unwrap().status.moving);
    let anchor = owner.host_object(id).unwrap().active_guard_position();
    let frame = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    let actor = frame.objects.iter().find(|row| row.id == id).unwrap();
    assert_eq!(actor.orders.guard_position, anchor);
    assert_eq!(
        actor.orders.guard_target,
        owner.host_object(id).unwrap().active_guard_target()
    );
    assert_eq!(peer_actor.orders.guard_position, peer_before.anchor);
    peer.reset();
    drop(peer);
    assert_eq!(
        owner.host_object(id).unwrap().active_guard_position(),
        anchor
    );
}

#[test]
fn guarded_target_lifetime_uses_driving_session_even_with_same_ids() {
    let (mut owner, id, target) = world();
    let (peer, peer_id, peer_target) = world();
    assert_eq!((id, target), (peer_id, peer_target));
    assert!(owner.unit_command_guard_full(id, None, Some(target), 175.0, GuardMode::Normal));
    assert_eq!(
        owner.host_object(id).unwrap().ai_state(),
        AIState::GuardingObject
    );
    assert_eq!(
        owner.host_object(id).unwrap().active_guard_target(),
        Some(target)
    );
    assert!(
        owner
            .host_object(id)
            .unwrap()
            .motion.navigation.requested_destination
            .is_some()
            || !owner.host_object(id).unwrap().movement.path.is_empty()
    );
    let peer_before = projection(&peer, peer_id);
    owner.host_object_mut(target).unwrap().active_body_ledger.health.current = 0.0;
    owner.timing.frame = 11;
    owner
        .host_object_mut(id)
        .unwrap()
        .unit_ai_runtime
        .set_guard_scan_deadline(Some(11));
    owner.tick_host_guard_states(&[id]);
    assert_eq!(owner.host_object(id).unwrap().active_guard_target(), None);
    assert_eq!(peer.host_object(peer_target).unwrap().active_body_ledger.health.current, 100.0);
    assert_eq!(projection(&peer, peer_id), peer_before);
    let before = projection(&owner, id);
    assert!(!owner.unit_command_guard_full(id, None, Some(target), 175.0, GuardMode::Normal));
    assert_eq!(
        projection(&owner, id),
        before,
        "dead target admission cannot install another session's same-ID target"
    );
}
