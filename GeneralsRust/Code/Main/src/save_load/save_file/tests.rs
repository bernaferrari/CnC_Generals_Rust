//! Actual current named-chunk save routes.

mod camera_continuation;
mod camera_ownership;
mod client_candidate;
mod control_group_ownership;
#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
mod mission_checkpoint;
mod particle_candidate;
mod particle_capture_failure;
mod saved_power_first_frame;
mod script_candidate;
mod stealth_continuation;
mod terrain_candidate;
mod world_continuations;

use generals_sim::object::locomotor::FinalPosition;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
use super::*;
use generals_sim::object::lifetime::LifecycleDeadline;
use crate::game_logic::{
    HackerDisableChannelPhase, HackerDisableChannelState, KindOf, ObjectId, Player,
    SupplyTruckState, Team, ThingTemplate,
};
use glam::Vec3;
use std::time::{SystemTime, UNIX_EPOCH};

fn fixture_save_info() -> SaveGameInfo {
    SaveGameInfo {
        pristine_map_name: None,
        filename: "legacy_fixture".to_string(),
        display_name: "Legacy production fixture".to_string(),
        description: "v1 bincode production payload".to_string(),
        map_name: "LegacyMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: UNIX_EPOCH,
        game_version: "test".to_string(),
        play_time: std::time::Duration::from_secs(0),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    }
}

fn unique_fixture_directory() -> std::path::PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "generalsrust-legacy-production-{}-{nonce}",
        std::process::id()
    ))
}

fn decode_versioned_archive(bytes: &[u8]) -> SaveArchive {
    decode_versioned_save_archive(bytes).expect("decode versioned test archive")
}

fn encode_versioned_archive(archive: &SaveArchive) -> Vec<u8> {
    encode_existing_save(archive).expect("encode mutated versioned test archive")
}

fn encode_snapshot_archive(snapshot: &WorldSnapshot, save_info: &SaveGameInfo) -> Vec<u8> {
    encode_versioned_save_archive(&SaveArchiveRef {
        save_info,
        snapshot,
        campaign_state: Some(&game_engine::System::CampaignManagerXferState::default()),
        map_admission_intent: MapAdmissionIntent::Authored,
        saved_game_mode: Some(SAVED_GAME_MODE_SINGLE_PLAYER),
        game_client_archive: None,
        terrain_visual_archive: None,
        particle_system_archive: None,
        map: None,
    })
    .expect("encode snapshot test archive")
}

fn spawn_saved_crate(world: &mut GameLogic, name: &str) -> ObjectId {
    use crate::game_logic::{KindOf, ThingTemplate};
    let mut template = ThingTemplate::new(name);
    template.add_kind_of(KindOf::Crate);
    world.definitions.templates.insert(name.into(), template);
    world.create_object(name, Team::Neutral, Vec3::ZERO).unwrap()
}

mod slots_and_archives;
mod combat_continuations;
mod world_continuations_roundtrip;
mod object_roundtrip;
mod module_roundtrip;
mod runtime_roundtrip;
