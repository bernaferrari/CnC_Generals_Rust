//! A single decoded archive owns its logical and client payloads together.
//! No payload is published for a later load to take.
use crate::save_load::{snapshot::WorldSnapshot, SaveGameInfo};
use serde::{Deserialize, Serialize};

/// Admission requirement captured from the world that produced this archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapAdmissionIntent {
    Mapless,
    Authored,
}

#[derive(Debug)]
pub struct DecodedGameSave {
    pub snapshot: WorldSnapshot,
    /// Detached campaign payload; only this archive's successful admission
    /// may apply it. Failed or interleaved decodes never publish pending state.
    pub campaign_state: Option<game_engine::System::CampaignManagerXferState>,
    pub save_info: SaveGameInfo,
    pub map_admission_intent: MapAdmissionIntent,
    pub saved_game_mode: Option<i32>,
    /// Kept detached until the receiving host admits the candidate world.
    pub game_client_archive: Option<crate::save_load::snapshot::GameClientArchive>,
    /// Paired with this archive, never published for another restore to take.
    pub terrain_visual_archive: Option<crate::save_load::snapshot::TerrainVisualArchive>,
    /// Paired client particle system state, owned by this archive directly.
    pub particle_system_archive: Option<generals_particles::archive::ParticleSystemManagerArchive>,
}

/// Structured map admission payload. `map_bytes` remains raw because a `.map`
/// file is itself an asset payload, not a save-format structure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveMapArchive {
    pub save_game_map: String,
    pub portable_pristine_map_name: String,
    pub game_mode: i32,
    pub map_bytes: Vec<u8>,
    pub source_game_info: Option<game_engine::common::system::skirmish_game_info::SkirmishGameInfo>,
}

/// Drawable.cpp:5068-5074 stores elapsed logic frames. Early unmarked Rust
/// writers clipped absolute start frames to the duration, then later writers
/// stored elapsed frames under the same key. Both can produce identical bytes.
/// Preserve the existing elapsed interpretation for unmarked saves. A label
/// change must leave an unmarked save unmarked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum DrawableFadeClock {
    ElapsedLogicFrames,
}

/// Owned versioned save archive. Framing and format version are owned by
/// `generals_save`; ownership and field layout here are explicit.
#[derive(Debug, Deserialize)]
pub struct SaveArchive {
    pub save_info: SaveGameInfo,
    /// Keep the world out of the archive's by-value Serde decode frames.
    pub snapshot: Box<WorldSnapshot>,
    pub campaign_state: Option<game_engine::System::CampaignManagerXferState>,
    pub map_admission_intent: MapAdmissionIntent,
    pub saved_game_mode: Option<i32>,
    pub game_client_archive: Option<crate::save_load::snapshot::GameClientArchive>,
    pub terrain_visual_archive: Option<crate::save_load::snapshot::TerrainVisualArchive>,
    pub particle_system_archive: Option<generals_particles::archive::ParticleSystemManagerArchive>,
    pub map: Option<SaveMapArchive>,
    #[serde(default)]
    pub(super) drawable_fade_clock: Option<DrawableFadeClock>,
}

/// Borrowed serialization form avoids cloning a large world merely to wrap it
/// in an archive envelope.
#[derive(Serialize)]
pub struct SaveArchiveRef<'a> {
    pub save_info: &'a SaveGameInfo,
    pub snapshot: &'a WorldSnapshot,
    pub campaign_state: Option<&'a game_engine::System::CampaignManagerXferState>,
    pub map_admission_intent: MapAdmissionIntent,
    pub saved_game_mode: Option<i32>,
    pub game_client_archive: Option<&'a crate::save_load::snapshot::GameClientArchive>,
    pub terrain_visual_archive: Option<&'a crate::save_load::snapshot::TerrainVisualArchive>,
    pub particle_system_archive: Option<&'a generals_particles::archive::ParticleSystemManagerArchive>,
    pub map: Option<&'a SaveMapArchive>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) drawable_fade_clock: Option<DrawableFadeClock>,
}
