use crate::game_logic::GameLogic;
use crate::save_load::*;
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_arch = "wasm32")]
#[path = "save_file/browser_slots.rs"]
mod browser_slots;
#[path = "save_file/decoded.rs"]
mod decoded;
#[path = "save_file/map_admission.rs"]
mod map_admission;
pub use decoded::{DecodedGameSave, MapAdmissionIntent};
pub(crate) use decoded::SaveArchive;
use decoded::{SaveArchiveRef, SaveMapArchive};

/// Production saves are a single versioned serde archive compressed with zstd.
/// The wire envelope (magic, `FORMAT_VERSION`, size field, zstd and named MessagePack codec)
/// is owned by the `generals_save` crate.
#[cfg(test)]
pub(crate) const VERSIONED_SAVE_MAGIC: &[u8; 8] = generals_save::SAVE_MAGIC;

/// Stored game-mode integers written by `GameStateMap::xfer` v2
/// (`GameLogic.h`, `GameStateMap.cpp:324-329`).
const SAVED_GAME_MODE_SINGLE_PLAYER: i32 = 0;
const SAVED_GAME_MODE_LAN: i32 = 1;
const SAVED_GAME_MODE_SKIRMISH: i32 = 2;
const SAVED_GAME_MODE_REPLAY: i32 = 3;
const SAVED_GAME_MODE_SHELL: i32 = 4;
const SAVED_GAME_MODE_INTERNET: i32 = 5;
const SAVED_GAME_MODE_NONE: i32 = 6;

fn encode_saved_game_mode(mode: crate::game_logic::GameMode) -> i32 {
    use crate::game_logic::GameMode;
    match mode {
        GameMode::SinglePlayer => SAVED_GAME_MODE_SINGLE_PLAYER,
        GameMode::Lan | GameMode::Multiplayer => SAVED_GAME_MODE_LAN,
        GameMode::Skirmish => SAVED_GAME_MODE_SKIRMISH,
        GameMode::Replay => SAVED_GAME_MODE_REPLAY,
        GameMode::Shell => SAVED_GAME_MODE_SHELL,
        GameMode::Internet => SAVED_GAME_MODE_INTERNET,
        GameMode::None => SAVED_GAME_MODE_NONE,
    }
}

pub fn decode_saved_game_mode(mode: i32) -> Option<crate::game_logic::GameMode> {
    use crate::game_logic::GameMode;
    match mode {
        SAVED_GAME_MODE_SINGLE_PLAYER => Some(GameMode::SinglePlayer),
        SAVED_GAME_MODE_LAN => Some(GameMode::Lan),
        SAVED_GAME_MODE_SKIRMISH => Some(GameMode::Skirmish),
        SAVED_GAME_MODE_REPLAY => Some(GameMode::Replay),
        SAVED_GAME_MODE_SHELL => Some(GameMode::Shell),
        SAVED_GAME_MODE_INTERNET => Some(GameMode::Internet),
        SAVED_GAME_MODE_NONE => Some(GameMode::None),
        _ => None,
    }
}

fn map_leaf_name(path: &str) -> String {
    path.replace('/', "\\")
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_string()
}

/// C++ has no persisted display-name field: `GameState::xfer` round-trips only
/// `SaveGameInfo::description`, and the save/load list derives its display
/// label from that description (falling back to the map label when empty).
fn cpp_display_label(info: &SaveGameInfo) -> String {
    if info.description.is_empty() {
        map_leaf_name(&info.map_name)
    } else {
        info.description.clone()
    }
}

pub(crate) fn campaign_state_requires_owner(
    state: &game_engine::System::CampaignManagerXferState,
) -> bool {
    !state.campaign.trim().is_empty() || !state.mission.trim().is_empty() || state.is_challenge
}

/// Test-only campaign owner. Production capture/apply goes through the receiving
/// `GameClient`; GameClient's `get_campaign_manager` is cfg(test) on that crate and
/// is configured out when Main depends on it, so Main keeps a local fixture.
#[cfg(test)]
mod campaign_test_fixture {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    static FIXTURE: OnceLock<Mutex<game_client::gui::campaign_manager::CampaignManager>> =
        OnceLock::new();

    fn lock() -> std::sync::MutexGuard<'static, game_client::gui::campaign_manager::CampaignManager>
    {
        FIXTURE
            .get_or_init(|| Mutex::new(game_client::gui::campaign_manager::CampaignManager::new()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn apply(state: game_engine::System::CampaignManagerXferState) {
        lock().apply_logic_chunk_state(state);
    }

    pub(super) fn capture() -> game_engine::System::CampaignManagerXferState {
        lock().capture_logic_chunk_state()
    }
}

#[cfg(test)]
fn apply_campaign_manager_state(state: game_engine::System::CampaignManagerXferState) {
    campaign_test_fixture::apply(state);
}

#[cfg(test)]
pub(crate) fn capture_live_campaign_state() -> game_engine::System::CampaignManagerXferState {
    campaign_test_fixture::capture()
}

/// Apply only the payload belonging to the admitted archive. Decoding another
/// archive cannot replace or discard it.
#[cfg(test)]
pub(crate) fn commit_campaign_state(state: Option<game_engine::System::CampaignManagerXferState>) {
    if let Some(state) = state {
        apply_campaign_manager_state(state);
    }
}

/// C++ `GameState::loadGame` clearGameData on xfer/loadPostProcess failure.
#[cfg(test)]
fn rollback_campaign_after_failed_load(prior: game_engine::System::CampaignManagerXferState) {
    apply_campaign_manager_state(prior);
}

fn campaign_difficulty(state: &game_engine::System::CampaignManagerXferState) -> GameDifficulty {
    match state.difficulty {
        0 => GameDifficulty::Easy,
        2 => GameDifficulty::Hard,
        _ => GameDifficulty::Medium,
    }
}

#[cfg(test)]
pub(crate) fn rewrite_versioned_save_archive(
    path: &Path,
    change: impl FnOnce(&mut SaveArchive),
) {
    let input = std::fs::read(path).expect("read archive to mutate");
    let mut archive = decode_versioned_save_archive(&input).expect("decode archive to mutate");
    change(&mut archive);
    let encoded = encode_existing_save(&archive).expect("encode mutated archive");
    std::fs::write(path, encoded).expect("write mutated archive");
}

// Re-encode the detached archive as-is. Loading a world to change its label
// would extract scratch maps and modify the running game's state.
fn encode_existing_save(archive: &SaveArchive) -> SaveLoadResult<Vec<u8>> {
    encode_versioned_save_archive(&SaveArchiveRef {
        save_info: &archive.save_info,
        snapshot: &archive.snapshot,
        campaign_state: archive.campaign_state.as_ref(),
        map_admission_intent: archive.map_admission_intent,
        saved_game_mode: archive.saved_game_mode,
        game_client_archive: archive.game_client_archive.as_ref(),
        terrain_visual_archive: archive.terrain_visual_archive.as_ref(),
        particle_system_archive: archive.particle_system_archive.as_ref(),
        map: archive.map.as_ref(),
    })
}

// A mapless snapshot may carry an explicit file. An authored match needs
// its exact terrain again when the receiver stages the world.
struct SaveMapSource {
    intent: MapAdmissionIntent,
    file: Option<(PathBuf, Vec<u8>)>,
}

impl SaveMapSource {
    fn capture(world: &GameLogic, info: &mut SaveGameInfo) -> SaveLoadResult<Self> {
        use crate::game_logic::script_loader;
        let intent = if world.scenario.map_load.map_definition_source.is_some() {
            info.map_name = world.get_current_map_name().to_owned();
            MapAdmissionIntent::Authored
        } else {
            MapAdmissionIntent::Mapless
        };
        let name = &info.map_name;
        if info.save_type == SaveFileType::Mission
            || (name.is_empty() && intent == MapAdmissionIntent::Mapless)
        {
            return Ok(Self { intent, file: None });
        }
        // GameStateMap.cpp:59 reads through the same mounts as the running map.
        let file = if let Some(assets) = world.application_assets() {
            let mut assets = crate::lock_or_recover(&assets);
            script_loader::read_owned_map_source(assets.archive_file_system_mut(), name)
        } else {
            world.with_own_services(|| script_loader::read_map_source(name))
        }
        .map_err(|err| {
            SaveLoadError::Serialization(format!("cannot read map '{name}' for save: {err}"))
        })?;
        #[cfg(not(target_arch = "wasm32"))]
        if intent == MapAdmissionIntent::Authored
            && file.as_ref().is_none_or(|(_, bytes)| bytes.is_empty())
        {
            return Err(SaveLoadError::Serialization(format!(
                "cannot save without the active map '{name}'"
            )));
        }
        Ok(Self { intent, file })
    }
}

fn capture_save_map_archive(
    save_info: &SaveGameInfo,
    save_directory: &Path,
    source: Option<&game_engine::common::system::skirmish_game_info::SkirmishGameInfo>,
    game_mode: i32,
    map_source: Option<(PathBuf, Vec<u8>)>,
) -> SaveMapArchive {
    let mut leaf = map_leaf_name(&save_info.map_name);
    let pristine_source = save_info
        .pristine_map_name
        .as_deref()
        .unwrap_or(&save_info.map_name);
    let user_data = game_engine::common::global_data::read()
        .get_user_data_dir()
        .to_string();
    let portable_pristine =
        super::map_paths::to_portable(pristine_source, save_directory, &user_data);
    let map_bytes = match map_source {
        Some((path, bytes)) => {
            if !is_archived_map_leaf(&leaf) {
                leaf = path
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .filter(|name| is_archived_map_leaf(name))
                    .unwrap_or("embedded.map")
                    .to_owned();
            }
            bytes
        }
        None => Vec::new(),
    };
    let source_game_info = source.map(|source| {
        let mut source = source.clone();
        source.map_name =
            super::map_paths::to_portable(&source.map_name, save_directory, &user_data);
        source
    });
    SaveMapArchive {
        save_game_map: format!("Save\\{leaf}"),
        portable_pristine_map_name: portable_pristine,
        game_mode,
        map_bytes,
        source_game_info,
    }
}

// The running world reads its map again on the next save. A decode may be
// rejected later, or belong to another live world sharing the same profile.
// Keep the authored leaf, but give each distinct map its own stable path.
#[cfg(not(target_arch = "wasm32"))]
fn extract_archived_map(
    map: &SaveMapArchive,
    save_dir: &Path,
    user_data: &str,
) -> SaveLoadResult<Option<(PathBuf, String)>> {
    let Some(leaf) = archived_map_filename(map)? else {
        return Ok(None);
    };
    let pristine =
        super::map_paths::from_portable(&map.portable_pristine_map_name, save_dir, user_data);
    let key = crate::assets::cache_key(&map.map_bytes);
    let directory = save_dir.join(".maps").join(key);
    let dest = directory.join(leaf);
    // Verify warm entries without allocating a second map. A missing or
    // damaged entry is published by atomic rename, even for concurrent loads.
    let mut buffer = [0u8; 8192];
    let cached = File::open(&dest).is_ok_and(|mut file| {
        file.metadata()
            .is_ok_and(|m| m.is_file() && m.len() == map.map_bytes.len() as u64)
            && map.map_bytes.chunks(buffer.len()).all(|chunk| {
                let part = &mut buffer[..chunk.len()];
                file.read_exact(part).is_ok() && part == chunk
            })
    });
    if !cached {
        std::fs::create_dir_all(&directory)?;
        super::replace_save_file(&dest, &map.map_bytes)?;
    }
    Ok(Some((dest, pristine)))
}

fn archived_map_filename(map: &SaveMapArchive) -> SaveLoadResult<Option<&str>> {
    if map.map_bytes.is_empty() {
        return Ok(None);
    }
    let name = map
        .save_game_map
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    if !is_archived_map_leaf(name) {
        return Err(SaveLoadError::Corrupted(
            "embedded map requires a .map scratch filename".into(),
        ));
    }
    Ok(Some(name))
}

fn is_archived_map_leaf(name: &str) -> bool {
    !name.contains(['/', '\\', ':', '\0'])
        && Path::new(name)
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("map"))
}

fn encode_versioned_save_archive(archive: &SaveArchiveRef<'_>) -> SaveLoadResult<Vec<u8>> {
    let metadata = archive_info(archive.save_info.clone(), archive.campaign_state);
    generals_save::encode_with_metadata(archive, &metadata).map_err(SaveLoadError::from)
}

fn archive_info(
    mut info: SaveGameInfo,
    campaign: Option<&game_engine::System::CampaignManagerXferState>,
) -> SaveGameInfo {
    if let Some(campaign) = campaign {
        info.difficulty = campaign_difficulty(campaign);
    }
    info
}

#[cfg(test)]
fn decode_versioned_save_archive(data: &[u8]) -> SaveLoadResult<SaveArchive> {
    let archive: SaveArchive = generals_save::decode(data)?;
    validate_decoded_archive(archive)
}

fn read_versioned_save_archive(file: impl Read) -> SaveLoadResult<SaveArchive> {
    let archive = super::load_profile::decode_archive(file)?;
    let mut profile = super::load_profile::LoadProfile::start();
    let validated = validate_decoded_archive(archive)?;
    profile.mark("archive_validate");
    Ok(validated)
}

fn validate_decoded_archive(archive: SaveArchive) -> SaveLoadResult<SaveArchive> {
    if let Some(map) = &archive.map {
        archived_map_filename(map)?;
    }
    crate::save_load::snapshot::validate_decoded_world_snapshot(&archive.snapshot)?;
    if let Some(ghosts) = archive.snapshot.w3d_ghost_archive.as_ref() {
        decode_w3d_ghost_archive(ghosts)?;
    }
    Ok(archive)
}

/// Parameters for one save operation. Replaces the telescoping
/// `save_game_with_*` wrapper family with a single explicit request builder.
pub struct SaveRequest<'a> {
    pub filename: &'a str,
    pub game_logic: &'a GameLogic,
    pub save_info: &'a SaveGameInfo,
    pub client_drawables: ClientDrawableWorldSnapshot,
    pub session_state: crate::save_load::snapshot::ClientSaveState,
    #[cfg(feature = "game_client")]
    pub client: Option<&'a mut game_client::core::game_client::GameClient>,
    #[cfg(feature = "game_client")]
    pub terrain: Option<&'a game_client::terrain::terrain_visual::TerrainVisualImpl>,
    pub scorches: Option<&'a [generals_game_domain::terrain::ScorchMark]>,
}

impl<'a> SaveRequest<'a> {
    pub fn new(
        filename: &'a str,
        game_logic: &'a GameLogic,
        save_info: &'a SaveGameInfo,
    ) -> Self {
        Self {
            filename,
            game_logic,
            save_info,
            client_drawables: ClientDrawableWorldSnapshot::default(),
            session_state: crate::save_load::snapshot::ClientSaveState::default(),
            #[cfg(feature = "game_client")]
            client: None,
            #[cfg(feature = "game_client")]
            terrain: None,
            scorches: None,
        }
    }

    pub fn with_client_drawables(
        mut self,
        client_drawables: ClientDrawableWorldSnapshot,
    ) -> Self {
        self.client_drawables = client_drawables;
        self
    }

    pub fn with_session_state(
        mut self,
        session_state: crate::save_load::snapshot::ClientSaveState,
    ) -> Self {
        self.session_state = session_state;
        self
    }

    pub fn with_camera(
        mut self,
        camera: crate::save_load::snapshot::CameraPersist,
    ) -> Self {
        self.session_state.camera = Some(camera);
        self
    }

    #[cfg(feature = "game_client")]
    pub fn with_client(
        mut self,
        client: &'a mut game_client::core::game_client::GameClient,
    ) -> Self {
        self.client = Some(client);
        self
    }

    #[cfg(feature = "game_client")]
    pub fn with_terrain(
        mut self,
        visual: Option<&'a game_client::terrain::terrain_visual::TerrainVisualImpl>,
    ) -> Self {
        self.terrain = visual;
        self.scorches = visual.map(|terrain| terrain.scorch_marks());
        self
    }

}

/// All world, renderer, map and profile reads are complete before this
/// value leaves the host. Encoding only borrows the frozen archive.
pub(crate) struct CapturedSave {
    pub(crate) path: PathBuf,
    archive: Box<SaveArchive>,
}

impl CapturedSave {
    pub(crate) fn encode(&self) -> SaveLoadResult<Vec<u8>> {
        encode_existing_save(&self.archive)
    }

    pub(crate) fn write(self) -> SaveLoadResult<()> {
        let encoded = self.encode()?;
        write_encoded_save(&self.path, &encoded)?;
        log::info!("Game saved successfully to: {}", self.path.display());
        Ok(())
    }
}

fn write_encoded_save(path: &Path, encoded: &[u8]) -> SaveLoadResult<()> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        super::replace_save_file(path, encoded)?;
        // Only discard the previous preview after the new archive is durable.
        crate::cnc_game_engine::save_preview::remove(path);
    }
    #[cfg(target_arch = "wasm32")]
    browser_slots::write(path, encoded)?;
    Ok(())
}

/// Save file manager
pub struct SaveFileManager {
    save_directory: PathBuf,
    rejected_logical_worlds: Vec<Box<GameLogic>>,
}

fn logical_save_campaign_state(
    game_logic: &GameLogic,
) -> SaveLoadResult<game_engine::System::CampaignManagerXferState> {
    if game_logic.has_campaign_session() {
        return Err(SaveLoadError::Serialization(
            "active campaign save has no receiving campaign owner".into(),
        ));
    }
    Ok(game_engine::System::CampaignManagerXferState::default())
}

impl SaveFileManager {
    pub(crate) fn retain_rejected_logical_world(&mut self, world: Box<GameLogic>) {
        self.rejected_logical_worlds.push(world);
    }
    pub(crate) fn transfer_rejected_logical_worlds_to(&mut self, receiving: &mut Self) {
        receiving
            .rejected_logical_worlds
            .append(&mut self.rejected_logical_worlds);
    }
    pub(crate) fn validate_logical_restore_admission(&self) -> Result<(), String> {
        if self.rejected_logical_worlds.is_empty() {
            Ok(())
        } else {
            Err("terminal logical restore candidate retirement".into())
        }
    }

    pub fn new() -> Self {
        let save_dir = crate::subsystem_manager::resolve_save_directory();
        Self::with_save_directory(save_dir)
    }

    pub fn with_save_directory(save_directory: impl Into<PathBuf>) -> Self {
        let save_dir = save_directory.into();

        Self {
            save_directory: save_dir,
            rejected_logical_worlds: Vec::new(),
        }
    }

    /// Directory used for list/save/load. Default is `UserData/Save` (Popup + host).
    pub fn save_directory(&self) -> &Path {
        &self.save_directory
    }

    pub fn init(&mut self) -> SaveLoadResult<()> {
        // Native save slots are files. Browser startup has no native save directory.
        #[cfg(not(target_arch = "wasm32"))]
        std::fs::create_dir_all(&self.save_directory)?;
        Ok(())
    }

    /// Between missions only the campaign and header survive the outgoing world.
    pub(crate) fn save_campaign_checkpoint(
        &self,
        next_map: &str,
        description: &str,
        state: &game_engine::System::CampaignManagerXferState,
    ) -> (PathBuf, SaveLoadResult<()>) {
        let (campaign_side, mission_number) = campaign_header_from_campaign_manager(Some(state));
        let info = SaveGameInfo {
            filename: String::new(),
            display_name: description.to_owned(),
            description: description.to_owned(),
            map_name: next_map.to_owned(),
            pristine_map_name: None,
            campaign_side,
            mission_number,
            save_date: save_wall_time(),
            game_version: env!("CARGO_PKG_VERSION").to_owned(),
            play_time: std::time::Duration::ZERO,
            difficulty: campaign_difficulty(state),
            save_type: SaveFileType::Mission,
        };
        let mut destination = self.save_directory.clone();
        let result = (|| {
            let encoded = Self::encode_mission_checkpoint_bytes(&info, state)?;
            self.publish_numbered_checkpoint(&encoded, &mut destination)
        })();
        (destination, result)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn publish_numbered_checkpoint(
        &self,
        bytes: &[u8],
        destination: &mut PathBuf,
    ) -> SaveLoadResult<()> {
        std::fs::create_dir_all(&self.save_directory)?;
        let mut staged = tempfile::NamedTempFile::new_in(&self.save_directory)?;
        staged.write_all(bytes)?;
        staged.as_file().sync_all()?;
        // GameState.cpp:416-507 chooses the lowest free eight-digit save name.
        for number in 0..=99_999_999 {
            *destination = self.get_save_path(&format!("{number:08}"));
            match staged.persist_noclobber(&*destination) {
                Ok(_) => {
                    crate::cnc_game_engine::save_preview::remove(destination);
                    return Ok(());
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    staged = error.file;
                }
                Err(error) => return Err(error.error.into()),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "all numbered save slots are occupied",
        )
        .into())
    }

    #[cfg(target_arch = "wasm32")]
    fn publish_numbered_checkpoint(&self, bytes: &[u8], destination: &mut PathBuf) -> SaveLoadResult<()> {
        for number in 0..=99_999_999 {
            *destination = self.get_save_path(&format!("{number:08}"));
            if !browser_slots::exists(destination)? {
                return browser_slots::write(destination, bytes);
            }
        }
        Err(SaveLoadError::InsufficientSpace)
    }

    /// Save game to file (logic-only convenience wrapper around [`Self::save`]).
    pub fn save_game(
        &mut self,
        filename: &str,
        game_logic: &GameLogic,
        save_info: &SaveGameInfo,
    ) -> SaveLoadResult<()> {
        self.save(SaveRequest::new(filename, game_logic, save_info))
    }

    /// Save game state using an explicit [`SaveRequest`].
    pub fn save(&mut self, request: SaveRequest<'_>) -> SaveLoadResult<()> {
        self.capture_save(request)?.write()
    }

    pub(crate) fn capture_save(&self, request: SaveRequest<'_>) -> SaveLoadResult<CapturedSave> {
        let SaveRequest {
            filename,
            game_logic,
            save_info,
            client_drawables,
            session_state: state,
            #[cfg(feature = "game_client")]
            mut client,
            #[cfg(feature = "game_client")]
            terrain,
            scorches,
        } = request;
        let save_path = self.checked_slot_path(filename)?;
        if let Some(camera) = state.camera {
            camera.validate()?;
        }
        if let Some(groups) = &state.control_groups {
            groups.validate()?;
            for player_id in groups.players.keys() {
                let player_id = u32::try_from(*player_id).map_err(|_| {
                    SaveLoadError::Corrupted("invalid control-group owner identity".into())
                })?;
                if game_logic.get_player(player_id).is_none() {
                    return Err(SaveLoadError::Corrupted(format!(
                        "control-group owner {player_id} absent from receiving roster"
                    )));
                }
            }
        }
        let native_camera = state.camera_continuation;
        if let Some(camera) = &native_camera {
            camera.validate().map_err(SaveLoadError::Corrupted)?;
        }
        // Derive the world pose from the saved native camera when present.
        let camera = native_camera
            .as_ref()
            .map(|camera| camera.camera_persist())
            .or(state.camera);
        // Create snapshot of current game state
        let snapshot_builder = SnapshotBuilder::new();
        #[cfg(feature = "game_client")]
        let mut world_snapshot = match client.as_deref() {
            Some(client) => snapshot_builder.create_world_snapshot_with_client(game_logic, client)?,
            None => snapshot_builder.create_world_snapshot(game_logic)?,
        };
        #[cfg(not(feature = "game_client"))]
        let mut world_snapshot = snapshot_builder.create_world_snapshot(game_logic)?;
        world_snapshot.client_drawables = client_drawables;
        if let Some(camera) = camera {
            camera.write_to(&mut world_snapshot.world_runtime);
        }
        if let Some(groups) = &state.control_groups {
            world_snapshot.lifecycle_records.hotkey_squads = Some(
                crate::save_load::snapshot::typed_control_groups_record(groups)?,
            );
        }
        if let Some(camera) = native_camera {
            crate::save_load::snapshot::write_native_camera_continuation(
                &mut world_snapshot,
                camera,
            )?;
        }
        if save_info.save_type != SaveFileType::Mission {
            let persist = &mut world_snapshot.world_runtime;
            let (angle, target) = persist
                .camera
                .map_or((0.0, [0.0; 3]), |camera| (camera.angle, camera.target));
            persist.tactical_view_camera = Some(
                crate::save_load::snapshot::world_runtime_persist::TacticalViewPersist {
                    angle,
                    position: [target[0], target[2], target[1]],
                },
            );
        }
        #[cfg(feature = "game_client")]
        let (campaign_state, client_archive, particle_system_archive) =
            if let Some(client) = client.as_deref_mut() {
                let campaign_state = client.campaign_manager().capture_logic_chunk_state();
                if campaign_state_requires_owner(&campaign_state) != game_logic.has_campaign_session()
                {
                    return Err(SaveLoadError::Serialization(
                        "receiving campaign owner and admitted session kind disagree".into(),
                    ));
                }
                let client_archive =
                    crate::save_load::snapshot::capture_game_client_archive_excluding_owned(
                        client,
                        &game_logic.owned_jet_lockon_receipts(),
                    )?;
                let particles = if save_info.save_type != SaveFileType::Mission {
                    Some(client.particle_systems_mut().capture_archive())
                } else {
                    None
                };
                (campaign_state, Some(client_archive), particles)
            } else {
                (logical_save_campaign_state(game_logic)?, None, None)
            };
        #[cfg(not(feature = "game_client"))]
        let (campaign_state, client_archive, particle_system_archive) =
            (logical_save_campaign_state(game_logic)?, None, None);

        // GameState.cpp:534 creates the profile directory on the first save.
        #[cfg(not(target_arch = "wasm32"))]
        std::fs::create_dir_all(&self.save_directory)?;

        let mut effective_info = save_info.clone();
        if effective_info.pristine_map_name.is_none() {
            effective_info.pristine_map_name = game_logic.scenario.map_load.map_definition_source.clone();
        }
        let map_source = SaveMapSource::capture(game_logic, &mut effective_info)?;
        #[cfg(feature = "game_client")]
        let (native_water, tree_records) = match terrain {
            Some(visual) => (Some(visual.capture_water_state()), visual.capture_tree_records()),
            None => (None, Vec::new()),
        };
        #[cfg(not(feature = "game_client"))]
        let (native_water, tree_records) = (None, Vec::new());
        let terrain_visual_archive =
            crate::save_load::snapshot::capture_receiving_terrain_visual_archive(
                game_logic,
                native_water.as_ref(),
                scorches,
                tree_records,
            )?;
        effective_info.display_name = cpp_display_label(&effective_info);
        let mission = effective_info.save_type == SaveFileType::Mission;
        let map_admission_intent = map_source.intent;
        let (saved_game_mode, map) = self.prepare_archive_map(
            &world_snapshot,
            &effective_info,
            encode_saved_game_mode(game_logic.game_mode()),
            map_source,
        )?;
        Ok(CapturedSave {
            path: save_path,
            archive: Box::new(SaveArchive {
                save_info: effective_info,
                snapshot: if mission { Box::default() } else { Box::new(world_snapshot) },
                campaign_state: Some(campaign_state),
                map_admission_intent,
                saved_game_mode,
                game_client_archive: client_archive,
                terrain_visual_archive: Some(terrain_visual_archive),
                particle_system_archive: if mission { None } else { particle_system_archive },
                map,
            }),
        })
    }

    /// Load game from file
    /// Logical-only API. Native applications use the companion-aware route.
    pub fn load_game(
        &mut self,
        filename: &str,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<SaveGameInfo> {
        let (info, _native_effects) = self.load_game_with_terrain_visual(filename, game_logic)?;
        // Explicit absence of a native receiver: logical state only, matching
        // this API's existing omission of the GameClient companion.
        Ok(info)
    }

    pub fn load_game_with_terrain_visual(
        &mut self,
        filename: &str,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<(SaveGameInfo, Option<PreparedTerrainVisual>)> {
        self.validate_logical_restore_admission()
            .map_err(SaveLoadError::Serialization)?;
        let mut decoded = self.load_game_snapshot(filename)?;
        if decoded
            .campaign_state
            .as_ref()
            .is_some_and(campaign_state_requires_owner)
        {
            return Err(SaveLoadError::Serialization(
                "campaign save requires a receiving campaign owner".into(),
            ));
        }
        // Mission metadata launches a later mission-start operation, as before.
        if decoded.save_info.save_type == SaveFileType::Mission {
            // Logical-only API has no active campaign receiver. Its archive
            // payload remains detached and cannot mutate another application.
            decoded.campaign_state.take();
            return Ok((decoded.save_info, None));
        }
        match crate::cnc_game_engine::CnCGameEngine::restore_decoded_logical_save(
            self, filename, decoded, game_logic,
        )
        .map_err(SaveLoadError::Serialization)
        {
            Ok(restored) => Ok(restored),
            Err(error) => Err(error),
        }
    }

    /// Decode a save without mutating a live `GameLogic` instance.
    ///
    /// The runtime host uses this to load the saved map into a staging world
    /// before it restores the snapshot.  Keeping the decode separate from the
    /// restore means a bad/missing map or corrupted snapshot cannot partially
    /// overwrite the currently playable match.
    pub fn load_game_snapshot(&self, filename: &str) -> SaveLoadResult<DecodedGameSave> {
        let save_path = self.checked_slot_path(filename)?;
        #[cfg(not(target_arch = "wasm32"))]
        if !save_path.exists() {
            return Err(SaveLoadError::FileNotFound(filename.to_string()));
        }

        self.load_from_file(&save_path)
    }

    /// Restore a previously decoded snapshot into the supplied world.
    ///
    /// Callers that need transactional map identity handling should restore
    /// into a fresh staging world and install it only after this succeeds.
    pub fn restore_game_snapshot(
        &self,
        world_snapshot: &WorldSnapshot,
        game_logic: &mut GameLogic,
    ) -> SaveLoadResult<()> {
        let snapshot_builder = SnapshotBuilder::new();
        snapshot_builder.restore_from_snapshot(world_snapshot, game_logic)
    }

    /// Quick save to slot 0
    pub fn quick_save(&mut self, game_logic: &GameLogic) -> SaveLoadResult<()> {
        let save_info = SaveGameInfo {
            pristine_map_name: None,
            filename: "quicksave".to_string(),
            display_name: "Quick Save".to_string(),
            description: "Quick save".to_string(),
            map_name: game_logic
                .scenario.map_load.map_definition_source
                .clone()
                .unwrap_or_else(|| "Unknown".to_string()),
            campaign_side: None,
            mission_number: None,
            save_date: save_wall_time(),
            game_version: env!("CARGO_PKG_VERSION").to_string(),
            play_time: std::time::Duration::from_secs(0), // Would track actual play time
            difficulty: GameDifficulty::Medium,
            save_type: SaveFileType::QuickSave,
        };

        self.save_game("quicksave", game_logic, &save_info)
    }

    /// Auto save
    pub fn auto_save(&mut self, game_logic: &GameLogic) -> SaveLoadResult<()> {
        let timestamp = save_wall_time()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let save_info = SaveGameInfo {
            pristine_map_name: None,
            filename: format!("autosave_{}", timestamp),
            display_name: "Auto Save".to_string(),
            description: format!("Automatic save at {}", timestamp),
            map_name: game_logic
                .scenario.map_load.map_definition_source
                .clone()
                .unwrap_or_else(|| "Unknown".to_string()),
            campaign_side: None,
            mission_number: None,
            save_date: save_wall_time(),
            game_version: env!("CARGO_PKG_VERSION").to_string(),
            play_time: std::time::Duration::from_secs(0),
            difficulty: GameDifficulty::Medium,
            save_type: SaveFileType::AutoSave,
        };

        let filename = &save_info.filename;
        self.save_game(filename, game_logic, &save_info)?;

        Ok(())
    }

    /// Delete save file
    pub fn delete_save(&self, filename: &str) -> SaveLoadResult<()> {
        match self.delete_existing_save(filename) {
            Err(SaveLoadError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    fn checked_slot_path(&self, filename: &str) -> SaveLoadResult<PathBuf> {
        if !is_save_slot_name(filename) {
            return Err(SaveLoadError::InvalidFormat);
        }
        Ok(self.get_save_path(filename))
    }

    /// Rename the user-facing description in both the inventory metadata and
    /// the playable archive. Never change the slot, save time or preview.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn rename_save(&self, filename: &str, description: &str) -> SaveLoadResult<()> {
        let path = self.checked_slot_path(filename)?;
        let description = description.trim();
        // Match PopupSaveLoad.wnd:EntryDesc's input budget.
        if description.is_empty()
            || description.len() > 128
            || description.chars().any(char::is_control)
        {
            return Err(SaveLoadError::InvalidFormat);
        }
        if !path.symlink_metadata()?.is_file() {
            return Err(SaveLoadError::InvalidFormat);
        }
        let mut archive = Self::read_archive(&path)?;
        archive.save_info.description = description.to_owned();
        archive.save_info.display_name = description.to_owned();
        let encoded = encode_existing_save(&archive)?;
        super::replace_save_file(&path, &encoded)?;
        Ok(())
    }

    /// Delete a single save slot, reporting a missing file as a failure.
    pub fn delete_existing_save(&self, filename: &str) -> SaveLoadResult<()> {
        let save_path = self.checked_slot_path(filename)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::fs::remove_file(&save_path)?;
            crate::cnc_game_engine::save_preview::remove(&save_path);
        }
        #[cfg(target_arch = "wasm32")]
        browser_slots::remove(&save_path)?;
        log::info!("Deleted save file: {}", save_path.display());
        Ok(())
    }

    /// Check if save file exists
    pub fn save_exists(&self, filename: &str) -> bool {
        let Ok(path) = self.checked_slot_path(filename) else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        return path.exists();
        #[cfg(target_arch = "wasm32")]
        return browser_slots::exists(&path).unwrap_or(false);
    }

    /// Prefer an unused profile slot, then the oldest automatic checkpoint.
    /// A manual save made over an autosave is promoted to Normal and protected.
    /// Never assume an unreadable file is ours, or delete older slots on shrink.
    pub(crate) fn next_autosave_slot(&self, count: i32) -> Option<String> {
        let mut oldest = None;
        for number in 1..=count.clamp(1, 10) {
            let slot = format!("autosave_{number:02}");
            #[cfg(not(target_arch = "wasm32"))]
            match std::fs::symlink_metadata(self.get_save_path(&slot)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(slot),
                Ok(metadata) if metadata.is_file() => {}
                _ => continue,
            }
            #[cfg(target_arch = "wasm32")]
            if matches!(browser_slots::exists(&self.get_save_path(&slot)), Ok(false)) {
                return Some(slot);
            }
            if let Ok(info) = self.get_save_info(&slot)
                && info.save_type == SaveFileType::AutoSave
                && oldest.as_ref().is_none_or(|(date, _)| info.save_date < *date)
            {
                oldest = Some((info.save_date, slot));
            }
        }
        oldest.map(|(_, slot)| slot)
    }

    /// Get save file info without loading the entire file
    pub fn get_save_info(&self, filename: &str) -> SaveLoadResult<SaveGameInfo> {
        let save_path = self.checked_slot_path(filename)?;
        Self::get_save_info_from_path(&save_path)
    }

    pub(super) fn get_save_info_from_path(save_path: &Path) -> SaveLoadResult<SaveGameInfo> {
        #[cfg(not(target_arch = "wasm32"))]
        let file = File::open(save_path)?;
        #[cfg(target_arch = "wasm32")]
        let file = browser_slots::read(save_path)?;
        Self::get_save_info_from_reader(file)
    }

    fn get_save_info_from_reader(file: impl Read) -> SaveLoadResult<SaveGameInfo> {
        let mut info: SaveGameInfo = generals_save::read_metadata(file)?;
        info.display_name = cpp_display_label(&info);
        Ok(info)
    }

    /// List all available save files
    pub fn list_saves(&self) -> SaveLoadResult<Vec<AvailableGameInfo>> {
        let mut saves = Vec::new();

        #[cfg(not(target_arch = "wasm32"))]
        let entries = std::fs::read_dir(&self.save_directory)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        #[cfg(target_arch = "wasm32")]
        let entries = browser_slots::filenames(&self.save_directory)?
            .into_iter()
            .map(|name| self.save_directory.join(name))
            .collect::<Vec<_>>();

        for path in entries {
            #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
            if crate::cnc_game_engine::rewind::is_ours(&path) {
                continue;
            }
            if path.extension().is_some_and(|extension| extension == SAVE_EXTENSION)
                && let Some(filename) = path.file_stem().and_then(|name| name.to_str())
            {
                match Self::get_save_info_from_path(&path) {
                    Ok(save_info) => saves.push(AvailableGameInfo {
                        filename: filename.to_string(),
                        save_info,
                    }),
                    Err(error) => log::warn!("Failed to read save info from {}: {error}", path.display()),
                }
            }
        }

        // Keep WND row indices stable across scans even when two saves share
        // a timestamp and the filesystem changes its enumeration order.
        saves.sort_by(|a, b| {
            b.save_info.save_date.cmp(&a.save_info.save_date)
                .then_with(|| a.filename.cmp(&b.filename))
        });

        Ok(saves)
    }

    /// Resolve map ownership and validate cross-record references while
    /// the receiving application and its profile are still on this thread.
    fn prepare_archive_map(
        &self,
        world_snapshot: &WorldSnapshot,
        save_info: &SaveGameInfo,
        supplied_game_mode: i32,
        source: SaveMapSource,
    ) -> SaveLoadResult<(Option<i32>, Option<SaveMapArchive>)> {
        if save_info.save_type == SaveFileType::Mission {
            return Ok((None, None));
        }
        crate::save_load::snapshot::validate_world_path_links(world_snapshot)?;
        if let Some(ghosts) = world_snapshot.w3d_ghost_archive.as_ref() {
            decode_w3d_ghost_archive(ghosts)?;
        }
        let initial = crate::save_load::snapshot::initial_skirmish::read(world_snapshot)?;
        let source_game_info =
            crate::save_load::snapshot::initial_skirmish::source(world_snapshot)?;
        let mode = if initial.is_some() || source_game_info.is_some() {
            SAVED_GAME_MODE_SKIRMISH
        } else {
            supplied_game_mode
        };
        map_admission::validate_native(
            world_snapshot,
            mode,
            source_game_info.as_ref(),
            str::to_owned,
        )?;
        let player_team_chunks = player_team_chunks_from_world(world_snapshot)?;
        validate_host_alliances(world_snapshot, &player_team_chunks)?;
        let map = capture_save_map_archive(
            save_info,
            &self.save_directory,
            source_game_info.as_ref(),
            mode,
            source.file,
        );
        Ok((Some(mode), Some(map)))
    }

    /// Fixtures can write a deliberately modified borrowed snapshot.
    #[cfg(test)]
    fn save_to_file(
        &self,
        path: &Path,
        world_snapshot: &WorldSnapshot,
        save_info: &SaveGameInfo,
        client_archive: Option<&crate::save_load::snapshot::GameClientArchive>,
        terrain_visual_archive: Option<&crate::save_load::snapshot::TerrainVisualArchive>,
        particle_system_archive: Option<&generals_particles::archive::ParticleSystemManagerArchive>,
        supplied_game_mode: i32,
        campaign_state: &game_engine::System::CampaignManagerXferState,
        source: SaveMapSource,
    ) -> SaveLoadResult<()> {
        let mut normalized_save_info = save_info.clone();
        normalized_save_info.display_name = cpp_display_label(&normalized_save_info);
        let save_info = &normalized_save_info;
        let mission = save_info.save_type == SaveFileType::Mission;
        let map_admission_intent = source.intent;
        let (saved_game_mode, map_archive) = self.prepare_archive_map(
            world_snapshot, save_info, supplied_game_mode, source,
        )?;
        let empty_snapshot;
        let snapshot = if mission {
            empty_snapshot = WorldSnapshot::default();
            &empty_snapshot
        } else {
            world_snapshot
        };
        let archive = SaveArchiveRef {
            save_info,
            snapshot,
            campaign_state: Some(campaign_state),
            map_admission_intent,
            saved_game_mode,
            game_client_archive: client_archive,
            terrain_visual_archive,
            particle_system_archive: if mission { None } else { particle_system_archive },
            map: map_archive.as_ref(),
        };
        let encoded = encode_versioned_save_archive(&archive)?;
        write_encoded_save(path, &encoded)
    }

    /// Load the current versioned serde `.sav` container.
    fn load_from_file(&self, path: &Path) -> SaveLoadResult<DecodedGameSave> {
        let archive = Self::read_archive(path)?;
        let mut profile = super::load_profile::LoadProfile::start();
        let mut save_info = archive.save_info;
        if let Some(campaign) = archive.campaign_state.as_ref() {
            save_info.difficulty = campaign_difficulty(campaign);
            if !campaign.campaign.is_empty() {
                save_info.campaign_side = Some(campaign.campaign.clone());
            }
        }
        save_info.display_name = cpp_display_label(&save_info);

        let mut world_snapshot = archive.snapshot;
        let mut saved_game_mode = archive.saved_game_mode;
        let map_to_extract = if save_info.save_type != SaveFileType::Mission {
            let player_team_chunks = player_team_chunks_from_world(&world_snapshot)?;
            validate_host_alliances(&world_snapshot, &player_team_chunks)?;
            let map = archive.map.as_ref().ok_or_else(|| {
                SaveLoadError::Corrupted("structured save is missing map admission data".into())
            })?;
            map_admission::bind_original_if_needed(
                &mut world_snapshot,
                map.source_game_info.as_ref(),
            )?;
            let user_data = game_engine::common::global_data::read()
                .get_user_data_dir()
                .to_string();
            map_admission::validate_native(
                &world_snapshot,
                map.game_mode,
                map.source_game_info.as_ref(),
                |map_name| {
                    super::map_paths::to_portable(map_name, &self.save_directory, &user_data)
                },
            )?;
            saved_game_mode = saved_game_mode.or(Some(map.game_mode));
            Some((map, user_data))
        } else {
            None
        };

        profile.mark("archive_map_admission");
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((map, user_data)) = map_to_extract
            && let Some((extracted, pristine)) =
                extract_archived_map(map, &self.save_directory, &user_data)?
        {
            save_info.map_name = extracted.to_string_lossy().into_owned();
            save_info.pristine_map_name = (!pristine.is_empty()).then_some(pristine);
        }

        #[cfg(target_arch = "wasm32")]
        if map_to_extract.is_some_and(|(map, _)| !map.map_bytes.is_empty()) {
            return Err(SaveLoadError::IncompatibleSave(
                "Browser saves require a map from the mounted archives".into(),
            ));
        }

        profile.mark("archive_map_extraction");
        Ok(DecodedGameSave {
            snapshot: *world_snapshot,
            campaign_state: archive.campaign_state,
            save_info,
            map_admission_intent: archive.map_admission_intent,
            game_client_archive: archive.game_client_archive,
            terrain_visual_archive: archive.terrain_visual_archive,
            particle_system_archive: archive.particle_system_archive,
            saved_game_mode,
        })
    }

    fn encode_mission_checkpoint_bytes(
        save_info: &SaveGameInfo,
        campaign_state: &game_engine::System::CampaignManagerXferState,
    ) -> SaveLoadResult<Vec<u8>> {
        let empty_world = WorldSnapshot::default();
        let archive = SaveArchiveRef {
            save_info,
            snapshot: &empty_world,
            campaign_state: Some(campaign_state),
            map_admission_intent: MapAdmissionIntent::Authored,
            saved_game_mode: None,
            game_client_archive: None,
            terrain_visual_archive: None,
            particle_system_archive: None,
            map: None,
        };
        encode_versioned_save_archive(&archive)
    }

    pub(crate) fn read_mission_checkpoint(
        &self,
        filename: &str,
    ) -> SaveLoadResult<(SaveGameInfo, game_engine::System::CampaignManagerXferState)> {
        let archive = Self::read_archive(&self.checked_slot_path(filename)?)?;
        let mut info = archive.save_info;
        if info.save_type != SaveFileType::Mission || info.map_name.trim().is_empty() {
            return Err(SaveLoadError::Corrupted("mission checkpoint has no valid map".into()));
        }
        let state = archive.campaign_state
            .ok_or_else(|| SaveLoadError::Corrupted("campaign state missing from save".into()))?;
        info.filename = filename.to_owned();
        Ok((info, state))
    }

    fn read_archive(path: &Path) -> SaveLoadResult<SaveArchive> {
        let mut profile = super::load_profile::LoadProfile::start();
        #[cfg(not(target_arch = "wasm32"))]
        let file = File::open(path)?;
        #[cfg(target_arch = "wasm32")]
        let file = browser_slots::read(path)?;
        profile.mark("archive_open");
        read_versioned_save_archive(file)
    }

    pub fn get_save_path(&self, filename: &str) -> PathBuf {
        let mut path = self.save_directory.clone();
        path.push(format!("{}.{}", filename, SAVE_EXTENSION));
        path
    }
}

impl Default for SaveFileManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod rejected_logical_candidate_tests {
    use super::*;
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    #[test]
    fn terminal_logical_candidate_is_retained_and_blocks_load_before_decode() {
        let mut manager = SaveFileManager::with_save_directory("unused-terminal-candidate");
        let mut failed = GameLogic::new();
        failed.add_object(Object::new(
            ThingTemplate::new("FailedOwner"),
            ObjectId(7),
            Team::USA,
        ));
        failed.timing.frame = 91;
        let mut peer = GameLogic::new();
        peer.add_object(Object::new(
            ThingTemplate::new("Peer"),
            ObjectId(7),
            Team::USA,
        ));
        manager.retain_rejected_logical_world(Box::new(failed));
        let error = manager.load_game("not-decoded", &mut peer).unwrap_err();
        assert!(error
            .to_string()
            .contains("terminal logical restore candidate"));
        assert_eq!(manager.rejected_logical_worlds.len(), 1);
        assert_eq!(manager.rejected_logical_worlds[0].timing.frame, 91);
        assert!(manager.rejected_logical_worlds[0]
            .host_object(ObjectId(7))
            .is_some());
        assert!(peer.host_object(ObjectId(7)).is_some());
        assert_eq!(peer.timing.frame, 0);
    }
}
