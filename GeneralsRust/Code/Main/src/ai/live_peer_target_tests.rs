//! AISkirmishPlayer.cpp:473-515 reads live peer targets in numeric slot order.
use super::*;

fn world_with_enemy_objects(rows: &[(u32, Team, Vec3, bool)]) -> GameLogic {
    let mut world = GameLogic::new();
    for (name, kinds) in [
        ("PeerBarracks", vec![KindOf::Structure, KindOf::FSBarracks]),
        ("PeerInfantry", vec![KindOf::Infantry]),
    ] {
        let mut template = ThingTemplate::new(name);
        for kind in kinds {
            template.add_kind_of(kind);
        }
        world.definitions.templates.insert(name.into(), template);
    }
    // C++ ThingTemplate::isBuildFacility: the barracks is a build facility
    // because the infantry lists it as a prerequisite.
    let mut needs_barracks = game_engine::common::rts::ProductionPrerequisite::new();
    needs_barracks.add_unit_prereq("PeerBarracks".into(), false);
    world
        .definitions.templates
        .get_mut("PeerInfantry")
        .unwrap()
        .construction.production_prerequisites
        .push(needs_barracks);
    for &(id, team, center, units) in rows {
        // Distinct lobby teams: every slot is an enemy of the others.
        let mut player = Player::new(id, team, "Peer slot", false);
        player.alliance_team = id as i32;
        world.add_player(player);
        world
            .create_object_for_player("PeerBarracks", id, center)
            .unwrap();
        if units {
            world
                .create_object_for_player("PeerInfantry", id, center)
                .unwrap();
        }
    }
    world
}

fn add_assessing_ai(world: &mut GameLogic, id: u32, center: Vec3) {
    world.get_player_mut(id).unwrap().map_side.is_skirmish_ai = true;
    let team = world.get_player(id).unwrap().team;
    let mut ai =
        AIPlayer::new_with_team_factory(id, team, AIDifficulty::Medium, world.team_factory.clone());
    ai.base_center = center;
    ai.skirmish_new_map_applied = true;
    ai.next_building_time = f32::MAX;
    ai.next_team_time = f32::MAX;
    ai.next_team_queue_time = f32::MAX;
    world.behavior.ai_manager.ai_players.insert(id, ai);
}

fn live_peer_world() -> GameLogic {
    let centers = [Vec3::new(-100.0, 0.0, 50.0), Vec3::new(100.0, 0.0, 50.0)];
    let mut world = world_with_enemy_objects(&[
        (1, Team::USA, centers[0], true),
        (2, Team::China, centers[1], true),
        (3, Team::GLA, Vec3::new(0.0, 0.0, 50.0), true),
    ]);
    // Registration order differs from the C++ player-slot execution order.
    add_assessing_ai(&mut world, 2, centers[1]);
    add_assessing_ai(&mut world, 1, centers[0]);
    world
}

#[test]
fn owned_enemy_query_recurses_at_deadline_without_crossing_worlds() {
    let mut first = live_peer_world();
    let mut second = live_peer_world();
    assert_eq!(first.query_owned_ai_enemy(1), Some(2));
    assert_eq!(first.behavior.ai_manager.ai_players[&2].enemy_player_id, Some(3));
    assert_eq!(first.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 150);
    assert_eq!(first.behavior.ai_manager.ai_players[&2].frame_to_check_enemy, 150);
    assert_eq!(second.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 0);
    second.timing.frame = 149;
    assert_eq!(second.query_owned_ai_enemy(1), Some(2));
    assert_eq!(second.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 299);
    first.timing.frame = 149;
    first.query_owned_ai_enemy(1);
    assert_eq!(first.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 150);
    first.timing.frame = 150;
    first.query_owned_ai_enemy(1);
    assert_eq!(first.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 300);
}

/// AISkirmishPlayer.cpp:530-536 — getAiEnemy is query-triggered; the
/// per-update AI pass must not assess until a query site asks.
#[test]
fn ai_update_pass_leaves_enemy_stale_until_a_query_site() {
    let mut world = live_peer_world();
    let data = AiDataView::from_world(&world);
    world.timing.frame = 1;
    world.update_owned_ai_economy(1, 1.0, &data).unwrap();
    // No eager assessment: the deadline and cached enemy are untouched.
    assert_eq!(world.behavior.ai_manager.ai_players[&1].enemy_player_id, None);
    assert_eq!(world.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 0);
    // The first query still checks immediately.
    assert_eq!(world.query_owned_ai_enemy(1), Some(2));
    assert_eq!(world.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 151);
}

#[test]
fn existing_self_target_participates_when_both_enemies_are_crippled() {
    let mut world = world_with_enemy_objects(&[
        (1, Team::USA, Vec3::ZERO, true),
        (2, Team::China, Vec3::new(-100.0, 0.0, 50.0), false),
        (3, Team::GLA, Vec3::new(100.0, 0.0, 50.0), false),
    ]);
    add_assessing_ai(&mut world, 1, Vec3::ZERO);
    world
        .behavior.ai_manager
        .ai_players
        .get_mut(&1)
        .unwrap()
        .enemy_player_id = Some(2);
    world.query_owned_ai_enemy(1);
    // C++ skips peer k==candidate i, not the assessing AI itself. Both enemies
    // get HUGE_DIST^2/2, then our existing slot2 target receives the penalty.
    assert_eq!(world.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(3));
}

#[test]
fn peer_subtraction_clamps_before_later_slot_penalty() {
    let center = Vec3::new(-200.0, 0.0, -200.0);
    let distant = Vec3::new(200.0, 0.0, 200.0);
    let mut world = world_with_enemy_objects(&[
        (1, Team::China, distant, true),
        (2, Team::China, center, true),
        (3, Team::China, center, true),
        (4, Team::USA, center, true),
        (5, Team::GLA, Vec3::new(200.0, 0.0, 101.0), true),
    ]);
    // Slot 1 is a same-faction opponent targeting 2. Its own base is too
    // far away (distance squared 320000) to beat candidates 4 and 5.
    for id in [2, 3] {
        world.get_player_mut(id).unwrap().alliance_team = 10;
    }
    add_assessing_ai(&mut world, 3, center);
    add_assessing_ai(&mut world, 2, center);
    add_assessing_ai(&mut world, 1, distant);
    let low = world.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    low.enemy_player_id = Some(2);
    low.is_active = false;
    let high = world.behavior.ai_manager.ai_players.get_mut(&3).unwrap();
    high.enemy_player_id = Some(4);
    high.is_active = false;
    world.query_owned_ai_enemy(2);
    // Candidate4: max(0 - 625, 0) + 250000 = 250000.
    // Candidate5: 400^2 + 301^2 - 625 = 249976.
    // Reversing the peer slots would score candidate 4 at 249375 and select it.
    assert_eq!(world.behavior.ai_manager.ai_players[&2].enemy_player_id, Some(5));
    assert_eq!(world.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(2));
    assert_eq!(world.behavior.ai_manager.ai_players[&3].enemy_player_id, Some(4));
}

#[test]
fn cached_enemy_is_rechecked_when_a_player_becomes_allied_or_defeated() {
    let mut world = world_with_enemy_objects(&[
        (1, Team::China, Vec3::ZERO, true),
        (2, Team::China, Vec3::X * 40., true),
        (3, Team::USA, Vec3::X * 100., true),
    ]);
    add_assessing_ai(&mut world, 1, Vec3::ZERO);
    assert_eq!(world.query_owned_ai_enemy(1), Some(2));
    // The five-second assessment interval must not keep an invalid target alive.
    world.get_player_mut(2).unwrap().alliance_team = 1;
    assert_eq!(world.query_owned_ai_enemy(1), Some(3));
    world.get_player_mut(3).unwrap().is_alive = false;
    assert_eq!(world.query_owned_ai_enemy(1), None);
}

#[test]
fn campaign_ai_peer_does_not_affect_skirmish_target_scoring() {
    for (peer_is_skirmish, expected) in [(false, 3), (true, 4)] {
        let mut world = world_with_enemy_objects(&[
            (1, Team::USA, Vec3::ZERO, true),
            (2, Team::USA, Vec3::ZERO, true),
            (3, Team::China, Vec3::new(100.0, 0.0, 100.0), true),
            (4, Team::GLA, Vec3::new(200.0, 0.0, 100.0), true),
        ]);
        world.get_player_mut(2).unwrap().alliance_team = 1;
        add_assessing_ai(&mut world, 1, Vec3::ZERO);
        add_assessing_ai(&mut world, 2, Vec3::ZERO);
        world.get_player_mut(2).unwrap().map_side.is_skirmish_ai = peer_is_skirmish;
        let peer = world.behavior.ai_manager.ai_players.get_mut(&2).unwrap();
        peer.is_active = false;
        peer.enemy_player_id = Some(3);
        world.query_owned_ai_enemy(1);
        assert_eq!(
            world.behavior.ai_manager.ai_players[&1].enemy_player_id,
            Some(expected)
        );
    }
}

#[test]
fn restoring_ai_controllers_does_not_copy_runtime_enemy_state_between_worlds() {
    let rows = [
        (1, Team::USA, Vec3::ZERO, true),
        (2, Team::China, Vec3::new(100.0, 0.0, 50.0), true),
    ];
    let mut source = world_with_enemy_objects(&rows);
    let mut receiving = world_with_enemy_objects(&rows);
    add_assessing_ai(&mut source, 1, Vec3::ZERO);
    add_assessing_ai(&mut receiving, 1, Vec3::ZERO);

    // C++ AISkirmishPlayer::xfer omits both runtime fields. Loading creates
    // a fresh controller, while the source world's controller is untouched.
    let ai = source.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.enemy_player_id = Some(2);
    ai.frame_to_check_enemy = 301;
    let snapshot = source.snapshot_host_ai_players_for_save();
    let ai = receiving.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
    ai.enemy_player_id = Some(2);
    ai.frame_to_check_enemy = 999;
    receiving.restore_host_ai_players_from_save(&snapshot);

    assert_eq!(receiving.behavior.ai_manager.ai_players[&1].enemy_player_id, None);
    assert_eq!(receiving.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 0);
    assert_eq!(receiving.query_owned_ai_enemy(1), Some(2));
    assert_eq!(receiving.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 150);
    assert_eq!(source.behavior.ai_manager.ai_players[&1].enemy_player_id, Some(2));
    assert_eq!(source.behavior.ai_manager.ai_players[&1].frame_to_check_enemy, 301);
}
