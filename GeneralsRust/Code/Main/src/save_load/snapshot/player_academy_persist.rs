//! Save Academy counters by player ID.
use super::lifecycle_footers::PlayerAcademyFooterSnapshot;
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};

fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid saved Academy roster".into())
}

pub(super) fn capture(world: &GameLogic) -> PlayerAcademyFooterSnapshot {
    let mut players: Vec<_> = world
        .get_players()
        .iter()
        .map(|(&id, player)| (id, player.academy_stats.snapshot()))
        .collect();
    players.sort_unstable_by_key(|(id, _)| *id);
    PlayerAcademyFooterSnapshot { players }
}

pub(super) fn validate(saved: &PlayerAcademyFooterSnapshot) -> SaveLoadResult<()> {
    if !saved
        .players
        .is_sorted_by(|first, second| first.0 < second.0)
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn apply_from_snapshot(
    snapshot: &super::WorldSnapshot,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(saved) = &snapshot.lifecycle_footers.player_academy else {
        return Ok(());
    };
    validate(saved)?;
    if saved.players.len() != world.get_players().len()
        || saved
            .players
            .iter()
            .any(|(id, _)| world.get_player(*id).is_none())
    {
        return Err(invalid());
    }
    for (id, state) in &saved.players {
        world
            .get_player_mut(*id)
            .expect("validated Academy roster")
            .academy_stats = state.snapshot();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};
    use crate::save_load::WorldSnapshot;
    use game_engine::common::system::kind_of::KindOfMask;

    #[test]
    fn academy_owner_restore_validates_the_whole_roster_before_applying() {
        let mut source = GameLogic::new();
        source.add_player(Player::new(0, Team::USA, "source", true));
        source
            .get_player_mut(0)
            .unwrap()
            .academy_stats
            .record_production_at(KindOfMask::FS_SUPPLY_CENTER.bits(), false, 9000);
        let mut snapshot = WorldSnapshot::default();
        snapshot.lifecycle_footers.player_academy = Some(capture(&source));
        let bytes = generals_save::encode(&snapshot).unwrap();
        let mut decoded: WorldSnapshot = generals_save::decode(&bytes).unwrap();
        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "restored", true));
        apply_from_snapshot(&decoded, &mut restored).unwrap();
        let stats = &restored.get_player(0).unwrap().academy_stats;
        assert!(stats.had_a_supply_center());
        assert_eq!(
            stats.serialize(),
            source.get_player(0).unwrap().academy_stats.serialize()
        );

        let expected = stats.clone();
        decoded
            .lifecycle_footers
            .player_academy
            .as_mut()
            .unwrap()
            .players[0]
            .0 = 7;
        assert!(apply_from_snapshot(&decoded, &mut restored).is_err());
        assert_eq!(restored.get_player(0).unwrap().academy_stats, expected);
    }
}
