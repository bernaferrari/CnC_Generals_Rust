//! Per-player score history and its owner identity.

use crate::game_logic::{GameLogic, Player};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::rts::score_keeper::{ScoreKeeper, ScoreKeeperSnapshot};
use serde::{Deserialize, Serialize};


/// Score history owned by the saved players.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScoreKeeperRecordSnapshot {
    pub players: Vec<ScoreKeeperPlayerSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScoreKeeperPlayerSnapshot {
    pub player_id: u32,
    pub history: ScoreKeeperSnapshot,
}

pub(crate) fn validate_typed_payload(
    payload: &ScoreKeeperRecordSnapshot,
) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    for row in &payload.players {
        if !ids.insert(row.player_id) {
            return Err(corrupted("duplicate ScoreKeeper player"));
        }
        if row.history.player_index != row.player_id as i32 {
            return Err(corrupted("ScoreKeeper player identity mismatch"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("score-keeper continuation: {error}"))
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<ScoreKeeperRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.players.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&ScoreKeeperRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(payload) = saved else {
        reset_score_counters(game_logic);
        return Ok(());
    };
    apply_payload(game_logic, payload)
}

fn capture(game_logic: &GameLogic) -> ScoreKeeperRecordSnapshot {
    let mut players: Vec<_> = game_logic
        .get_players()
        .values()
        .map(capture_player)
        .collect();
    players.sort_by_key(|entry| entry.player_id);
    ScoreKeeperRecordSnapshot { players }
}

fn capture_player(player: &Player) -> ScoreKeeperPlayerSnapshot {
    ScoreKeeperPlayerSnapshot {
        player_id: player.id,
        history: player.statistics.score_keeper().snapshot(),
    }
}

fn reset_score_counters(game_logic: &mut GameLogic) {
    for player in game_logic.get_players_mut().values_mut() {
        player
            .statistics
            .clear_unavailable_snapshot_score(player.id);
    }
}

fn apply_payload(
    game_logic: &mut GameLogic,
    payload: &ScoreKeeperRecordSnapshot,
) -> SaveLoadResult<()> {
    validate_typed_payload(payload)?;
    reset_score_counters(game_logic);
    for entry in &payload.players {
        if let Some(player) = game_logic.get_player_mut(entry.player_id) {
            let keeper = ScoreKeeper::from_snapshot(&entry.history);
            player
                .statistics
                .restore_score_keeper(keeper, entry.player_id)
                .map_err(corrupted)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;

    #[test]
    fn snapshot_round_trips_score_keeper_kills_and_money() {
        let mut source = GameLogic::new();
        let mut player = Player::new(0, Team::USA, "USA", true);
        player.record_unit_produced();
        player.record_structure_built();
        player.add_money_earned(5000);
        player.record_resources_spent(1250);
        player.record_unit_destroyed();
        player.record_test_self_destroyed(false);
        player.record_structure_destroyed();
        player.record_object_captured();
        let expected_score = player.calculate_score();
        source.add_player(player);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.score_keeper.is_some(),
            "score_keeper continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.get_player(0).expect("restored player");
        assert_eq!(loaded.statistics.money_earned(), 5000);
        assert_eq!(loaded.statistics.resources_spent(), 1250);
        assert_eq!(loaded.statistics.units_destroyed(), 2);
        assert_eq!(loaded.statistics.units_destroyed_self(), 1);
        assert_eq!(loaded.statistics.structures_destroyed(), 1);
        assert_eq!(loaded.statistics.objects_captured(), 1);
        assert_eq!(loaded.calculate_score(), expected_score);
        assert!(
            loaded.calculate_score() > 0,
            "score overlay must keep earned cash and enemy kills"
        );
    }

    #[test]
    fn absent_record_clears_stale_kills_and_money() {
        let mut logic = GameLogic::new();
        let mut player = Player::new(0, Team::USA, "USA", true);
        player.add_money_earned(900);
        player.record_unit_destroyed();
        player.record_object_captured();
        player.record_unit_produced();
        logic.add_player(player);

        apply(None, &mut logic).expect("apply");
        let loaded = logic.get_player(0).expect("player");
        assert_eq!(loaded.statistics.money_earned(), 0);
        assert_eq!(loaded.statistics.units_destroyed(), 0);
        assert_eq!(loaded.statistics.objects_captured(), 0);
        assert_eq!(
            loaded.statistics.units_built(),
            1,
            "an absent score record preserves snapshot-restored built counts"
        );
    }

    #[test]
    fn leftover_serialize_table_round_trips_through_leftover_api() {
        let mut player = Player::new(2, Team::China, "China", true);
        player.add_money_earned(250);
        player.record_test_self_destroyed(false);
        let keeper = ScoreKeeper::from_snapshot(&player.statistics.score_keeper().snapshot());
        assert_eq!(keeper.get_total_money_earned(), 250);
        assert_eq!(keeper.get_total_units_destroyed(), 1);
        assert_eq!(keeper.own_units_destroyed() as u32, 1);
        assert!(keeper.get_objects_built_map().is_empty());
    }
}

#[cfg(test)]
mod receiving_history_tests {
    use super::*;
    use crate::game_logic::Team;
    use game_engine::common::rts::score_keeper::{KindOf, KindOfMaskType};

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        let mut player = Player::new(0, Team::USA, "Own", true);
        let mut mask = KindOfMaskType::new();
        mask.set(KindOf::Vehicle);
        mask.set(KindOf::Score);
        player
            .statistics
            .record_built("ScoredVehicle", &mask);
        player.add_money_earned(123);
        world.add_player(player);
        world
    }

    fn restore(
        receiving: &mut GameLogic,
        payload: ScoreKeeperRecordSnapshot,
    ) -> SaveLoadResult<()> {
        validate_typed_payload(&payload)?;
        apply(Some(&payload), receiving)
    }

    #[test]
    fn receiving_score_restores_all_template_history() {
        let source = world();
        let mut target = GameLogic::new();
        target.add_player(Player::new(0, Team::USA, "Target", true));
        restore(&mut target, capture(&source)).unwrap();
        assert_eq!(
            target.get_player(0).unwrap().statistics.score_keeper().snapshot(),
            source.get_player(0).unwrap().statistics.score_keeper().snapshot(),
        );
    }

    #[test]
    fn invalid_score_history_preserves_the_receiving_player() {
        let mut receiving = world();
        let before = receiving.get_player(0).unwrap().statistics.score_keeper().snapshot();
        let mut duplicate = capture(&receiving);
        duplicate.players.push(duplicate.players[0].clone());
        let mut malformed = capture(&receiving);
        malformed.players[0].history.player_index += 1;
        for snapshot in [duplicate, malformed] {
            assert!(restore(&mut receiving, snapshot).is_err());
            assert_eq!(receiving.get_player(0).unwrap().statistics.score_keeper().snapshot(), before);
        }
    }
}
