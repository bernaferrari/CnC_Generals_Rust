use super::*;

// A shot can enter and exit FIRE in the same tick. These fixtures
// start with fresh actors, so an accepted shot remains observable after exit.
fn has_fired(world: &GameLogic, actor: ObjectId) -> bool {
    world.host_object(actor).unwrap().weapon_discharge_marker().sequence != 0
}

#[test]
fn firing_publishes_a_team_target_without_overwriting_an_existing_one() {
    use generals_main::save_load::snapshot::{
        apply_pending_player_team_chunks, stamp_player_team_chunks,
    };

    let root = tempfile::tempdir().unwrap();
    let path = map_file_with_options(root.path(), 0, true);
    let (mut owner, first, _, _) = world_with_options(&path, false, true, false);
    let (mut peer, peer_first, _, _) = world_with_options(&path, false, true, false);
    assert_eq!(first, peer_first);
    fn admit_players(session: &mut GameLogic) -> u32 {
        let controller = session.get_player_mut(1).unwrap();
        controller.is_human = false;
        controller.alliance_team = 1;
        session.add_ai_opponent(1, Team::USA, generals_main::ai::AIDifficulty::Hard);
        add_enemy(session)
    }
    let enemy_id = admit_players(&mut owner);
    assert_eq!(admit_players(&mut peer), enemy_id);
    let victim = owner
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
        .unwrap();
    let other = owner
        .create_object_for_player("GroupUnit", enemy_id, Vec3::new(55.0, 0.0, 40.0))
        .unwrap();
    assert_eq!(
        victim,
        peer.create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
            .unwrap()
    );
    assert_eq!(
        other,
        peer.create_object_for_player("GroupUnit", enemy_id, Vec3::new(55.0, 0.0, 40.0))
            .unwrap()
    );
    // Team.cpp checks EFFECTIVELY_DEAD, not the host's broader is_alive().
    // A retained rubble object without that bit is still a Team target.
    peer.host_object_mut(other).unwrap().status.death.keep_as_rubble = true;
    assert!(!peer.host_object(other).unwrap().status.effectively_dead);
    owner
        .host_object_mut(other)
        .unwrap()
        .status
        .effectively_dead = true;
    let target = |world: &GameLogic| {
        stamp_player_team_chunks(world)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .find(|team| {
                team.members
                    .contains(&first.0)
            })
            .unwrap()
            .common_attack_target
    };
    for session in [&mut owner, &mut peer] {
        let mut chunks = stamp_player_team_chunks(session).unwrap();
        chunks
            .teams
            .as_mut()
            .unwrap()
            .teams
            .iter_mut()
            .find(|team| {
                team.members
                    .contains(&first.0)
            })
            .unwrap()
            .common_attack_target = Some(other.0);
        apply_pending_player_team_chunks(session, &chunks).unwrap();
    }
    assert!(owner.unit_command_attack(first, victim).unwrap());
    assert!(peer.unit_command_attack(first, victim).unwrap());
    assert_eq!(
        target(&owner),
        Some(other.0),
        "ordering an attack must not publish before the firing state"
    );
    for _ in 0..120 {
        owner.tick_logic_frame(1.0 / 30.0, None, Some(1));
        peer.tick_logic_frame(1.0 / 30.0, None, Some(1));
        if target(&owner) == Some(victim.0) && has_fired(&peer, peer_first) {
            break;
        }
    }
    assert!(owner.host_object(other).unwrap().status.effectively_dead);
    assert_eq!(target(&owner), Some(victim.0));
    assert!(has_fired(&peer, peer_first));
    assert_eq!(
        target(&peer),
        Some(other.0),
        "a valid existing Team target must not be overwritten"
    );
}

#[test]
fn team_common_target_respects_controller_difficulty_and_peer_reset() {
    use generals_main::ai::AIDifficulty;
    use generals_main::save_load::snapshot::stamp_player_team_chunks;

    fn setup(
        path: &std::path::Path,
        human: bool,
        difficulty: AIDifficulty,
    ) -> (GameLogic, ObjectId, ObjectId) {
        let (mut world, actor, _, _) = world_with_options(path, false, true, false);
        let player = world.get_player_mut(1).unwrap();
        player.is_human = human;
        player.alliance_team = 1;
        world.add_ai_opponent(1, Team::USA, difficulty);
        let enemy_id = add_enemy(&mut world);
        let victim = world
            .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
            .unwrap();
        assert!(world.unit_command_attack(actor, victim).unwrap());
        (world, actor, victim)
    }
    fn team_target(world: &GameLogic, actor: ObjectId) -> Option<u32> {
        stamp_player_team_chunks(world)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .find(|team| {
                team.members
                    .contains(&actor.0)
            })
            .expect("receiving Team")
            .common_attack_target
    }
    let root = tempfile::tempdir().unwrap();
    let path = map_file_with_options(root.path(), 0, true);
    let (mut hard, actor, victim) = setup(&path, false, AIDifficulty::Hard);
    let (mut easy, easy_actor, easy_victim) = setup(&path, false, AIDifficulty::Easy);
    let (mut human, human_actor, human_victim) = setup(&path, true, AIDifficulty::Hard);
    assert_eq!((actor, victim), (easy_actor, easy_victim));
    assert_eq!((actor, victim), (human_actor, human_victim));
    let mut fired = [false; 3];
    for _ in 0..120 {
        for (i, session) in [&mut hard, &mut easy, &mut human].into_iter().enumerate() {
            session.tick_logic_frame(1.0 / 30.0, None, Some(1));
            fired[i] = has_fired(session, actor);
        }
        if fired.iter().all(|value| *value) {
            break;
        }
    }
    assert_eq!(fired, [true; 3], "all three attacks must reach firing");
    assert_eq!(team_target(&hard, actor), Some(victim.0));
    assert_eq!(team_target(&easy, actor), None);
    assert_eq!(team_target(&human, actor), None);
    easy.reset();
    human.reset();
    assert_eq!(team_target(&hard, actor), Some(victim.0));
    hard.reset();
    assert!(hard.host_object(actor).is_none());
    assert!(
        stamp_player_team_chunks(&hard)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .iter()
            .all(|team| team.common_attack_target.is_none())
    );
}

#[test]
fn changed_sleep_mood_is_rechecked_on_firing_except_for_humans_and_mobs() {
    use generals_main::ai::AIDifficulty;
    use generals_main::game_logic::host_strategy_center::HostAiAttitude;
    use generals_main::save_load::snapshot::stamp_player_team_chunks;

    fn setup(path: &std::path::Path, human: bool, mob: bool) -> (GameLogic, ObjectId, ObjectId) {
        let (mut world, actor, _, _) = world_with_options(path, false, true, mob);
        let player = world.get_player_mut(1).unwrap();
        player.is_human = human;
        player.alliance_team = 1;
        world.add_ai_opponent(1, Team::USA, AIDifficulty::Hard);
        let enemy_id = add_enemy(&mut world);
        let victim = world
            .create_object_for_player("GroupUnit", enemy_id, Vec3::new(45.0, 0.0, 40.0))
            .unwrap();
        assert!(world.unit_command_attack(actor, victim).unwrap());
        world
            .host_object_mut(actor)
            .unwrap()
            .set_ai_attitude(HostAiAttitude::Sleep);
        (world, actor, victim)
    }
    fn common_target(world: &GameLogic, actor: ObjectId) -> Option<u32> {
        stamp_player_team_chunks(world)
            .unwrap()
            .teams
            .unwrap()
            .teams
            .into_iter()
            .find(|team| {
                team.members
                    .contains(&actor.0)
            })
            .expect("receiving Team")
            .common_attack_target
    }
    let root = tempfile::tempdir().unwrap();
    let path = map_file_with_options(root.path(), 0, true);
    let (mut ai, actor, victim) = setup(&path, false, false);
    let (mut human, human_actor, human_victim) = setup(&path, true, false);
    let (mut mob, mob_actor, mob_victim) = setup(&path, false, true);
    assert!(
        mob.host_object(mob_actor)
            .unwrap()
            .is_kind_of(generals_main::game_logic::KindOf::IgnoredInGui),
        "mob fixture must carry ignored-in-GUI kind"
    );
    assert_eq!((actor, victim), (human_actor, human_victim));
    assert_eq!((actor, victim), (mob_actor, mob_victim));
    let mut fired = [false; 3];
    for _ in 0..120 {
        for (i, world) in [&mut ai, &mut human, &mut mob].into_iter().enumerate() {
            world.tick_logic_frame(1.0 / 30.0, None, Some(1));
            fired[i] = has_fired(world, actor);
        }
        if fired[1] && fired[2] {
            break;
        }
    }
    assert_eq!(
        fired,
        [false, true, true],
        "only the sleeping non-mob AI must refuse firing"
    );
    assert_eq!(common_target(&ai, actor), None);
    assert_eq!(common_target(&mob, actor), Some(victim.0));
}

#[test]
fn move_mood_uses_the_controlling_player_not_the_local_player() {
    use generals_main::game_logic::{AIState, host_strategy_center::HostAiAttitude};
    let root = tempfile::tempdir().unwrap();
    let path = map_file(root.path());
    let (mut owner, _, _, _) = world(&path);
    let (mut peer, _, _, _) = world(&path);
    fn add_controllers(session: &mut GameLogic) -> (u32, u32) {
        let human = add_controller(session, Team::USA, "RemoteHuman", true, None);
        let computer = add_controller(session, Team::USA, "Computer", false, None);
        (human, computer)
    }
    let (remote_id, computer_id) = add_controllers(&mut owner);
    assert_eq!(add_controllers(&mut peer), (remote_id, computer_id));
    let human = owner
        .create_object_for_player("GroupUnit", remote_id, Vec3::ZERO)
        .unwrap();
    let computer = owner
        .create_object_for_player("GroupUnit", computer_id, Vec3::ZERO)
        .unwrap();
    assert_eq!(
        human,
        peer.create_object_for_player("GroupUnit", remote_id, Vec3::ZERO)
            .unwrap()
    );
    assert_eq!(
        computer,
        peer.create_object_for_player("GroupUnit", computer_id, Vec3::ZERO)
            .unwrap()
    );
    for session in [&mut owner, &mut peer] {
        for id in [human, computer] {
            session
                .host_object_mut(id)
                .unwrap()
                .set_ai_attitude(HostAiAttitude::Alert);
        }
    }
    assert_eq!(
        owner.mood_adjusted_move_state(human, AIState::Moving),
        AIState::Moving
    );
    assert_eq!(
        owner.mood_adjusted_move_state(computer, AIState::Moving),
        AIState::AttackMoving
    );
    peer.get_player_mut(remote_id).unwrap().is_human = false;
    assert_eq!(
        peer.mood_adjusted_move_state(human, AIState::Moving),
        AIState::AttackMoving
    );
    assert_eq!(
        owner.mood_adjusted_move_state(human, AIState::Moving),
        AIState::Moving
    );
}
