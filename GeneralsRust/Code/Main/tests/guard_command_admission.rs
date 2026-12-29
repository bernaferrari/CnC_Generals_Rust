//! AIUpdate.cpp privateGuardPosition/Object reject immobile or projectile actors.
use generals_main::game_logic::{AIState, GameLogic, GuardChasePhase, KindOf, Team, ThingTemplate};
use glam::Vec3;

fn make_world(kind: KindOf) -> GameLogic {
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("GuardAdmission");
    template.add_kind_of(KindOf::Vehicle).add_kind_of(kind);
    world.definitions.templates.insert("GuardAdmission".into(), template);
    world
}

fn bind_team_target(world: &mut GameLogic, id: generals_main::game_logic::ObjectId) {
    use generals_main::game_logic::Player;
    use generals_main::save_load::snapshot::{
        apply_pending_player_team_chunks, stamp_player_team_chunks,
    };
    world.add_player(Player::new(1, Team::USA, "Local", true));
    let mut chunks = stamp_player_team_chunks(world).unwrap();
    let team = chunks
        .teams
        .as_mut()
        .unwrap()
        .teams
        .iter_mut()
        .find(|team| team.controller == Some(1))
        .unwrap();
    team.members = vec![id.0];
    team.common_attack_target = Some(id.0);
    apply_pending_player_team_chunks(world, &chunks).unwrap();
}
fn team_target(world: &GameLogic, id: generals_main::game_logic::ObjectId) -> Option<u32> {
    generals_main::save_load::snapshot::stamp_player_team_chunks(world)
        .unwrap()
        .teams
        .unwrap()
        .teams
        .into_iter()
        .find(|team| {
            team.members
                .contains(&id.0)
        })
        .expect("actor's real receiving Team")
        .common_attack_target
}

#[test]
fn ordinary_guard_commands_reject_ineligible_actor_without_changing_peer() {
    for kind in [KindOf::Immobile, KindOf::Projectile] {
        let mut world = make_world(kind);
        let mut peer = make_world(KindOf::Selectable);
        let id = world
            .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
            .unwrap();
        let peer_id = peer
            .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
            .unwrap();
        assert_eq!(id, peer_id);
        let before = world.host_object(id).unwrap().ai_state();
        let old_source = world.host_object(id).unwrap().orders.last_command_source;
        assert!(!world.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
        assert!(!world.unit_command_guard_object(id, id));
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.ai_state(), before);
        assert_eq!(actor.orders.last_command_source, old_source);
        assert_eq!(actor.guard_position(), None);
        assert_eq!(actor.guard_target(), None);
        assert!(peer.unit_command_guard_position(peer_id, Vec3::new(30., 0., 40.)));
        assert_eq!(
            peer.host_object(peer_id).unwrap().ai_state(),
            AIState::GuardingArea
        );
        assert_eq!(
            peer.host_object(peer_id).unwrap().guard_position(),
            Some(Vec3::new(30., 0., 40.))
        );
        assert!(peer.unit_command_guard_object(peer_id, peer_id));
        assert_eq!(
            peer.host_object(peer_id).unwrap().guard_target(),
            Some(peer_id)
        );
    }
}

#[test]
fn disabled_actor_cannot_enter_either_guard_order() {
    let mut world = make_world(KindOf::Selectable);
    let id = world
        .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
        .unwrap();
    world.host_object_mut(id).unwrap().status.disabled_emp = true;
    let before = world.host_object(id).unwrap().ai_state();
    assert!(!world.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
    assert!(!world.unit_command_guard_object(id, id));
    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.ai_state(), before);
    assert_eq!(actor.guard_position(), None);
    assert_eq!(actor.guard_target(), None);
}

#[test]
fn guard_retaliation_exits_before_ineligible_guard_order_is_rejected() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio};
    let mut world = make_world(KindOf::Selectable);
    let id = world
        .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut audio = SessionAudio::default();
    let frame = world.get_frame();
    let actor = world.host_object_mut(id).unwrap();
    actor.set_ai_state(
        AIState::GuardRetaliating,
        frame,
        &mut ObjectAudio::queue(&mut audio),
    );
    actor.status.disabled_emp = true;
    assert!(!world.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
    let actor = world.host_object(id).unwrap();
    assert_ne!(actor.ai_state(), AIState::GuardRetaliating);
    assert_eq!(actor.guard_position(), None);
}

#[test]
fn guard_orders_exit_the_receiving_attack_state() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio};
    for object_guard in [false, true] {
        let mut world = make_world(KindOf::Selectable);
        let id = world
            .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
            .unwrap();
        let mut peer = make_world(KindOf::Selectable);
        let peer_id = peer
            .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
            .unwrap();
        assert_eq!(id, peer_id);
        let mut audio = SessionAudio::default();
        for session in [&mut world, &mut peer] {
            let frame = session.get_frame();
            let actor = session.host_object_mut(id).unwrap();
            actor.set_ai_state(AIState::Attacking, frame, &mut ObjectAudio::queue(&mut audio));
            actor.targeting.target = Some(id);
            actor.set_status_attacking(true);
            actor.set_status_firing_weapon(true);
            actor.set_status_aiming_weapon(true);
        }
        if object_guard {
            assert!(world.unit_command_guard_object(id, id));
        } else {
            assert!(world.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
        }
        let actor = world.host_object(id).unwrap();
        assert!(
            !actor.status.attacking
                && !actor.status.is_firing_weapon
                && !actor.status.is_aiming_weapon
        );
        assert_eq!(actor.targeting.target, None);
        let foreign = peer.host_object(id).unwrap();
        assert_eq!(foreign.ai_state(), AIState::Attacking);
        assert!(
            foreign.status.attacking
                && foreign.status.is_firing_weapon
                && foreign.status.is_aiming_weapon
        );
        assert_eq!(foreign.targeting.target, Some(id));
    }
}

#[test]
fn replacing_retaliation_exits_its_active_attack_without_touching_peer() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio, host_attack_log::AttackEvents};
    let mut owner = make_world(KindOf::Selectable);
    let mut peer = make_world(KindOf::Selectable);
    let id = owner
        .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
        .unwrap();
    assert_eq!(
        id,
        peer.create_object("GuardAdmission", Team::USA, Vec3::ZERO)
            .unwrap()
    );
    let mut audio = SessionAudio::default();
    let mut attacks = AttackEvents::default();
    for world in [&mut owner, &mut peer] {
        let frame = world.get_frame();
        let actor = world.host_object_mut(id).unwrap();
        actor.begin_guard_retaliate(
            id,
            Some(Vec3::ZERO),
            None,
            frame,
            &mut attacks,
            &mut ObjectAudio::queue(&mut audio),
        );
        actor.set_status_firing_weapon(true);
        actor.set_status_aiming_weapon(true);
        assert_eq!(actor.ai_state(), AIState::GuardRetaliating);
        bind_team_target(world, id);
    }
    assert!(owner.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
    let actor = owner.host_object(id).unwrap();
    assert_eq!(actor.ai_state(), AIState::GuardingArea);
    assert_eq!(actor.guard_position(), Some(Vec3::new(10., 0., 20.)));
    assert_eq!(actor.guard_retaliate_victim(), None);
    assert_eq!(actor.guard_retaliate_anchor(), None);
    assert_eq!(actor.targeting.target, None);
    assert!(
        !actor.status.attacking && !actor.status.is_firing_weapon && !actor.status.is_aiming_weapon
    );
    let other = peer.host_object(id).unwrap();
    assert_eq!(other.ai_state(), AIState::GuardRetaliating);
    assert_eq!(other.guard_retaliate_victim(), Some(id));
    assert!(
        other.status.attacking && other.status.is_firing_weapon && other.status.is_aiming_weapon
    );
    assert_eq!(team_target(&owner, id), None);
    assert_eq!(team_target(&peer, id), Some(id.0));
}

#[test]
fn outer_retaliation_exit_keeps_the_team_common_target() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio, host_attack_log::AttackEvents};
    let mut world = make_world(KindOf::Selectable);
    let id = world
        .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut audio = SessionAudio::default();
    let mut attacks = AttackEvents::default();
    let frame = world.get_frame();
    let actor = world.host_object_mut(id).unwrap();
    actor.begin_guard_retaliate(
        id,
        Some(Vec3::ZERO),
        None,
        frame,
        &mut attacks,
        &mut ObjectAudio::queue(&mut audio),
    );
    actor.set_guard_chase_phase(GuardChasePhase::Outer);
    bind_team_target(&mut world, id);
    assert!(world.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
    assert_eq!(team_target(&world, id), Some(id.0));
    assert_eq!(world.host_object(id).unwrap().targeting.target, None);
}

#[test]
fn inner_retaliation_exit_clears_the_team_common_target() {
    use generals_main::game_logic::{ObjectAudio, SessionAudio, host_attack_log::AttackEvents};
    let mut world = make_world(KindOf::Selectable);
    let id = world
        .create_object("GuardAdmission", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut audio = SessionAudio::default();
    let mut attacks = AttackEvents::default();
    let frame = world.get_frame();
    let actor = world.host_object_mut(id).unwrap();
    actor.begin_guard_retaliate(
        id,
        Some(Vec3::ZERO),
        None,
        frame,
        &mut attacks,
        &mut ObjectAudio::queue(&mut audio),
    );
    actor.set_guard_chase_phase(GuardChasePhase::Inner);
    bind_team_target(&mut world, id);
    assert!(world.unit_command_guard_position(id, Vec3::new(10., 0., 20.)));
    assert_eq!(team_target(&world, id), None);
    assert_eq!(world.host_object(id).unwrap().targeting.target, None);
}
