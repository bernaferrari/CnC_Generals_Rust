//! Attack-move orders are observed on the production host object.
use super::*;

#[test]
fn launch_attack_installs_owned_attack_move_state_and_path() {
    // C++ AIAttackMoveToState / AIInternalMoveToState::onEnter (AIStates.cpp).
    // Observe the path request and attack-move state on the live host object.
    use crate::game_logic::{GameLogic, Team};
    use crate::skirmish_config::{apply_skirmish_config, golden_skirmish_config};

    // Opt into AI decision authority via GameLogic::set_ai_decision_authority(true)
    // (retired GENERALS_GAMEWORLD_AI_DECISION_AUTHORITY env).

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("AiSm");

    // Authored before NewGame: an armed walking USA infantry and the GLA
    // command center that anchors the enemy base center.
    crate::fixture_content::admit_fixture_content(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("AiSmU")
                .kind_of("INFANTRY")
                .health(100.0)
                .walker()
                .armed("AiSmGun"),
            crate::fixture_content::FixtureObject::new("AiSmE")
                .kind_of("STRUCTURE COMMANDCENTER")
                .health(100.0),
        ],
        &[crate::fixture_content::FixtureWeapon::new("AiSmGun")
            .damage(10.0)
            .range(100.0)],
    );
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    let usa_unit = logic
        .create_object("AiSmU", Team::USA, glam::Vec3::ZERO)
        .expect("usa unit");
    logic
        .create_object("AiSmE", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0))
        .expect("gla command center");
    let usa_id = logic
        .get_players()
        .iter()
        .find(|(_, p)| p.team == Team::USA)
        .map(|(id, _)| *id)
        .unwrap_or(0);
    let gla_id = logic
        .get_players()
        .iter()
        .find(|(_, p)| p.team == Team::GLA)
        .map(|(id, _)| *id);
    let mut ai = AIPlayer::new(usa_id, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = gla_id;
    ai.is_active = true;

    let destination = ai.find_enemy_base_center(&logic, gla_id.expect("GLA player"));
    assert_eq!(destination, glam::Vec3::new(80.0, 0.0, 0.0));
    ai.launch_attack(&mut logic, 1000.0);

    let unit = logic.host_object(usa_unit).expect("live attacking unit");
    assert_eq!(unit.ai_state(), AIState::AttackMoving);
    assert_eq!(unit.requested_destination, Some(destination));
    assert!(unit.is_attack_path);
    assert!(unit.status.moving);
    assert!(
        unit.waiting_for_path || !unit.movement.path.is_empty(),
        "attack-move must request or install a path on the live unit"
    );
}

#[test]
fn saved_ready_team_cannot_launch_another_raid_before_its_deadline() {
    use crate::game_logic::{GameLogic, Player, Team};
    let mut world = GameLogic::new();
    crate::fixture_content::admit_fixture_content(
        &mut world,
        &[
            crate::fixture_content::FixtureObject::new("ReadyInfantry")
                .kind_of("INFANTRY")
                .health(100.0)
                .walker()
                .armed("ReadyGun"),
            crate::fixture_content::FixtureObject::new("EnemyBase")
                .kind_of("STRUCTURE COMMANDCENTER")
                .health(100.0),
        ],
        &[crate::fixture_content::FixtureWeapon::new("ReadyGun")
            .damage(10.0)
            .range(100.0)],
    );
    world.add_player(Player::new(1, Team::GLA, "AI", false));
    world.add_player(Player::new(2, Team::USA, "Enemy", true));
    let unit = world
        .create_object("ReadyInfantry", Team::GLA, Vec3::ZERO)
        .unwrap();
    world
        .create_object("EnemyBase", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let mut source = AIManager::new();
    source.add_ai_player(1, Team::GLA, AIDifficulty::Medium);
    for active in [true, false] {
        let ai = source.ai_players.get_mut(&1).unwrap();
        ai.attack_in_progress = active;
        ai.last_attack_time = 70.25;
        let bytes = generals_save::codec::encode(&source.snapshot_players_for_save()).unwrap();
        let rows: Vec<crate::save_load::AIPlayerSnapshot> =
            generals_save::codec::decode_exact(&bytes).unwrap();
        let mut loaded = AIManager::new();
        loaded.restore_players_from_save(&rows, world.get_players());
        let restored = loaded.ai_players.get_mut(&1).unwrap();
        assert_eq!(restored.attack_in_progress, active);
        assert_eq!(restored.last_attack_time, 70.25);
        restored.enemy_player_id = Some(2);
        let mut order = AIWorkOrder::new("ReadyInfantry".into(), 1, 100);
        order.num_completed = 1;
        order.observed_unit_ids.push(unit);
        restored.team_ready_queue.push_back(AITeamQueue::new(
            "ReadyTeam".into(),
            vec![order],
            false,
            0,
        ));
        restored.evaluate_attack_opportunities(&mut world, 83.0);
        assert!(!restored.attack_in_progress);
        assert_eq!(restored.last_attack_time, 70.25);
        assert_ne!(
            world.host_object(unit).unwrap().ai_state(),
            AIState::AttackMoving
        );
        if !active {
            restored.evaluate_attack_opportunities(
                &mut world,
                70.25 + AIPlayer::ATTACK_RECHECK_SECONDS,
            );
            assert!(restored.attack_in_progress);
            assert_eq!(
                world.host_object(unit).unwrap().ai_state(),
                AIState::AttackMoving
            );
        }
    }
}
