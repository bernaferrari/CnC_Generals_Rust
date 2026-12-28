//! Attack-move orders are observed on the production host object.
use super::*;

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
