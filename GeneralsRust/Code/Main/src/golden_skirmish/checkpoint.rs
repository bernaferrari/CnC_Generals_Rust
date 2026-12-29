//! Disk and snapshot checkpoints replayed during the live skirmish.

use super::*;
use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
use std::time::SystemTime;

// Compare observable state at the same simulation frame, including both economies,
// unit identities, positions, hit points and active production outcomes.
pub(super) fn same_match_state(live: &GameLogic, restored: &GameLogic) -> bool {
    for player in [0, 1] {
        let expected = AuthorityProbe::capture_with_victory(live, player);
        let actual = AuthorityProbe::capture_with_victory(restored, player);
        if actual != expected || restored.get_player(player).is_none() {
            eprintln!("save continuation player {player}: {expected:?} vs {actual:?}");
            return false;
        }
    }
    for unit in live.host_objects().registered_values() {
        let Some(other) = restored.host_object(unit.id) else {
            eprintln!(
                "save continuation lost {:?} at {}",
                unit.id,
                live.get_frame()
            );
            return false;
        };
        if unit.identity.template_name != other.identity.template_name
            || unit.owner_player_id != other.owner_player_id
            || unit.is_alive() != other.is_alive()
            || unit.active_body_ledger.health.current != other.active_body_ledger.health.current
            || !other.get_position().is_finite()
            || unit.get_position() != other.get_position()
        {
            eprintln!(
                "save continuation mismatch at frame {} for {} {:?}: {:?} HP {} vs {:?} HP {}",
                live.get_frame(),
                unit.identity.template_name,
                unit.id,
                unit.get_position(),
                unit.active_body_ledger.health.current,
                other.get_position(),
                other.active_body_ledger.health.current
            );
            return false;
        }
    }
    true
}

pub(super) fn restore_mid_match(
    logic: &GameLogic,
    map_identity: &str,
    definitions: &RetailWorldDefinitions,
) -> Option<(GameLogic, GameLogic)> {
    // C++ GameState::loadGame runs in an engine that booted its INI
    // definitions (GameEngine::init) and loads the saved map before the
    // snapshot xfers, so the restore target boots exactly like the source.
    let booted_target = || {
        let mut dest = boot_definitions_world(definitions).ok()?;
        let cfg = definitions.skirmish_config(map_identity);
        apply_skirmish_config(&mut dest, &cfg).ok()?;
        Some(dest)
    };
    // GameState::loadGame loads the saved map with loadingSaveGame set, so
    // GameLogic::startNewGame skips PlayerList::newMap (GameLogic.cpp:2069-2071);
    // the snapshot then admits into that saved-map foundation.
    let map_loaded_target = || {
        let mut dest = booted_target()?;
        if let Err(error) = dest.begin_saved_snapshot_admission() {
            log::warn!("golden snapshot admission could not begin: {error}");
            return None;
        }
        if !dest.load_map(map_identity) {
            log::warn!("golden snapshot admission could not load {map_identity}");
            return None;
        }
        Some(dest)
    };
    let save_dir = tempfile::tempdir().ok()?;
    let mut mgr = SaveFileManager::with_save_directory(save_dir.path());
    let loaded = (|| {
        mgr.init().map_err(|error| error.to_string())?;
        let info = SaveGameInfo {
            pristine_map_name: logic.scenario.map_load.map_definition_source.clone(),
            filename: "golden_mid".into(),
            display_name: "Golden Mid".into(),
            description: "golden mid-match".into(),
            map_name: map_identity.to_string(),
            campaign_side: None,
            mission_number: None,
            save_date: SystemTime::now(),
            game_version: env!("CARGO_PKG_VERSION").into(),
            play_time: Duration::from_secs(5),
            difficulty: GameDifficulty::Medium,
            save_type: SaveFileType::Normal,
        };
        mgr.save_game("golden_mid", logic, &info)
            .map_err(|error| error.to_string())?;
        let mut restored = booted_target().ok_or("save target failed to boot")?;
        mgr.load_game("golden_mid", &mut restored)
            .map_err(|error| error.to_string())?;
        Ok::<_, String>(restored)
    })();
    let restored = loaded
        .map_err(|error| eprintln!("golden save file: {error}"))
        .ok()?;
    if !same_match_state(logic, &restored) {
        return None;
    }
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(logic)
        .map_err(|error| eprintln!("golden snapshot capture: {error}"))
        .ok()?;
    let mut snapshot_world = map_loaded_target()?;
    builder
        .restore_from_snapshot(&snapshot, &mut snapshot_world)
        .map_err(|error| eprintln!("golden snapshot restore: {error}"))
        .ok()?;
    snapshot_world
        .finish_saved_snapshot_admission()
        .map_err(|error| eprintln!("golden snapshot admission: {error}"))
        .ok()?;
    same_match_state(logic, &snapshot_world).then_some((restored, snapshot_world))
}
