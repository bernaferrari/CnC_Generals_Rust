//! Native SCKP capsule for this Player's actual C++-shaped ScoreKeeper table.
//! Preserve detailed template maps and victim-player arrays from the canonical
//! receiving value. This capsule is a Rust lifecycle extension, not evidence
//! that the original C++ archive importer is complete.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, Player};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::rts::score_keeper::ScoreKeeper;
use serde::{Deserialize, Serialize};

const SCKP_MAGIC: &[u8; 4] = b"SCKP";
const SCKP_VERSION: u32 = 1;

/// Schema-109 typed SCKP continuation. `leftover_bytes` is the nested C++
/// ScoreKeeper xfer payload owned by Common; the SCKP row itself is typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScoreKeeperRecordSnapshot {
    pub players: Vec<ScoreKeeperPlayerSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ScoreKeeperPlayerSnapshot {
    pub player_id: u32,
    pub leftover_bytes: Vec<u8>,
    pub money_earned: u32,
    pub money_spent: u32,
    pub units_destroyed: u32,
    pub units_destroyed_self: u32,
    pub units_built: u32,
    pub units_lost: u32,
    pub structures_destroyed: u32,
    pub structures_destroyed_self: u32,
    pub structures_built: u32,
    pub structures_lost: u32,
    pub objects_captured: u32,
    pub current_score: i32,
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &ScoreKeeperRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != SCKP_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown SCKP suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn validate_rows(payload: &ScoreKeeperRecordSnapshot) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    for row in &payload.players {
        if !ids.insert(row.player_id) {
            return Err(corrupted("duplicate ScoreKeeper player"));
        }
        let keeper = ScoreKeeper::deserialize(&row.leftover_bytes)
            .map_err(|e| corrupted(format!("ScoreKeeper history: {e}")))?;
        if keeper.player_index() != row.player_id as i32 {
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
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.players.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(SCKP_VERSION, &payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::score_keepers(
        SCKP_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(SCKP_MAGIC) else {
        reset_score_counters(game_logic);
        return Ok(());
    };
    let Some(LifecycleRecordPayload::ScoreKeepers(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed score-keeper representation"));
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
    let leftover_bytes = leftover_bytes_from_live(player);
    let keeper = player.statistics.score_keeper();
    ScoreKeeperPlayerSnapshot {
        player_id: player.id,
        leftover_bytes,
        money_earned: player.statistics.money_earned(),
        money_spent: player.statistics.resources_spent(),
        units_destroyed: player.statistics.units_destroyed(),
        units_destroyed_self: player.statistics.units_destroyed_self(),
        units_built: player.statistics.units_built(),
        units_lost: player.statistics.units_lost(),
        structures_destroyed: player.statistics.structures_destroyed(),
        structures_destroyed_self: player.statistics.structures_destroyed_self(),
        structures_built: player.statistics.structures_built(),
        structures_lost: player.statistics.structures_lost(),
        objects_captured: player.statistics.objects_captured(),
        current_score: keeper.get_current_score(),
    }
}

fn leftover_bytes_from_live(player: &Player) -> Vec<u8> {
    player.statistics.score_keeper().serialize()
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
    let mut seen = std::collections::HashSet::new();
    let prepared = payload
        .players
        .iter()
        .map(|entry| {
            if !seen.insert(entry.player_id) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate ScoreKeeper player".into(),
                ));
            }
            let keeper = ScoreKeeper::deserialize(&entry.leftover_bytes)
                .map_err(|e| SaveLoadError::Corrupted(format!("ScoreKeeper history: {e}")))?;
            if keeper.player_index() != entry.player_id as i32 {
                return Err(SaveLoadError::Corrupted(
                    "ScoreKeeper player identity mismatch".into(),
                ));
            }
            Ok((entry.player_id, keeper))
        })
        .collect::<SaveLoadResult<Vec<_>>>()?;
    reset_score_counters(game_logic);
    for (id, keeper) in prepared {
        if let Some(player) = game_logic.get_player_mut(id) {
            player
                .statistics
                .restore_score_keeper(keeper, id)
                .map_err(|e| SaveLoadError::Corrupted(e.into()))?;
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
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(SCKP_MAGIC)
                .is_some(),
            "the snapshot must capture the score history"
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

        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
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
        let bytes = leftover_bytes_from_live(&player);
        let keeper = ScoreKeeper::deserialize(&bytes).expect("leftover deserialize");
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
    use crate::save_load::snapshot::lifecycle_records::LifecycleRecordSnapshots;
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
        version: u32,
        payload: ScoreKeeperRecordSnapshot,
    ) -> SaveLoadResult<()> {
        let snapshots = LifecycleRecordSnapshots {
            score_keeper: Some(super::super::LifecycleRecordSnapshot::score_keepers(
                version, payload,
            )),
            ..Default::default()
        };
        apply(&LifecycleRecords::from_typed(&snapshots)?, receiving)
    }

    #[test]
    fn receiving_score_restores_all_template_history() {
        let source = world();
        let mut target = GameLogic::new();
        target.add_player(Player::new(0, Team::USA, "Target", true));
        restore(&mut target, SCKP_VERSION, capture(&source)).unwrap();
        assert_eq!(
            leftover_bytes_from_live(target.get_player(0).unwrap()),
            leftover_bytes_from_live(source.get_player(0).unwrap()),
        );
    }

    #[test]
    fn invalid_score_history_preserves_the_receiving_player() {
        let mut receiving = world();
        let before = leftover_bytes_from_live(receiving.get_player(0).unwrap());
        let mut duplicate = capture(&receiving);
        duplicate.players.push(duplicate.players[0].clone());
        let mut malformed = capture(&receiving);
        malformed.players[0].leftover_bytes.push(0);
        for (version, snapshot) in [
            (SCKP_VERSION, duplicate),
            (SCKP_VERSION, malformed),
            (SCKP_VERSION + 1, capture(&receiving)),
        ] {
            assert!(restore(&mut receiving, version, snapshot).is_err());
            assert_eq!(leftover_bytes_from_live(receiving.get_player(0).unwrap()), before);
        }
    }
}
