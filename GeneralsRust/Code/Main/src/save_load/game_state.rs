use crate::ai::AIManager;
use crate::command_system::{CommandSystem, GameCommand};
use crate::game_logic::*;
use crate::save_load::*;
use std::collections::HashMap;

/// Save and replay state for one standalone session.
pub struct GameStateManager {
    // Core components
    save_file_manager: SaveFileManager,
    replay_manager: ReplayManager,

    // Game systems to snapshot
    game_logic: Option<GameLogic>,
    command_system: Option<CommandSystem>,
    ai_system: Option<AIManager>,

    // State tracking
    in_load_operation: bool,
    last_save_info: Option<SaveGameInfo>,
    auto_save_enabled: bool,
    last_auto_save_seconds: f32,
}

impl GameStateManager {
    pub fn new() -> Self {
        Self::with_user_data_root(None)
    }

    fn with_user_data_root(root: Option<&std::path::Path>) -> Self {
        Self {
            save_file_manager: root
                .map(|root| SaveFileManager::with_save_directory(root.join("Save")))
                .unwrap_or_else(SaveFileManager::new),
            replay_manager: root
                .map(|root| ReplayManager::with_replay_directory(root.join("Save/Replays")))
                .unwrap_or_else(ReplayManager::new),
            game_logic: None,
            command_system: None,
            ai_system: None,

            in_load_operation: false,
            last_save_info: None,
            auto_save_enabled: true,
            last_auto_save_seconds: 0.0,
        }
    }

    /// Initialize the game state manager
    pub fn init(&mut self) -> SaveLoadResult<()> {
        // Initialize sub-managers
        self.save_file_manager.init()?;
        self.replay_manager.init()?;

        log::info!("Game state manager initialized");
        Ok(())
    }

    /// Register game systems for save/load operations
    pub fn register_systems(
        &mut self,
        game_logic: GameLogic,
        command_system: CommandSystem,
        ai_system: AIManager,
    ) {
        self.game_logic = Some(game_logic);
        // A real session is admitted now. Directory initialization above had
        // no recipient and must not select another world's Recorder/UI.
        self.game_logic
            .as_mut()
            .expect("just admitted real Logic")
            .replay_pending
            .initialize_admitted_replay_controls_owned();
        self.command_system = Some(command_system);
        self.ai_system = Some(ai_system);
    }

    /// Save game to named slot
    pub fn save_game(
        &mut self,
        slot_name: &str,
        description: &str,
        save_type: SaveFileType,
    ) -> SaveLoadResult<()> {
        let Some(game_logic) = self.game_logic.as_ref() else {
            return Err(SaveLoadError::InvalidFormat);
        };

        // Create save info
        let save_info = SaveGameInfo {
            pristine_map_name: None,
            filename: slot_name.to_string(),
            display_name: slot_name.to_string(),
            description: description.to_string(),
            map_name: game_logic.get_current_map_name().to_string(),
            campaign_side: self.get_campaign_side(),
            mission_number: self.get_mission_number(),
            save_date: save_wall_time(),
            game_version: env!("CARGO_PKG_VERSION").to_string(),
            play_time: std::time::Duration::from_secs_f32(game_logic.get_total_play_time()),
            difficulty: match game_logic.get_difficulty() {
                crate::ai::AIDifficulty::Easy => GameDifficulty::Easy,
                crate::ai::AIDifficulty::Medium => GameDifficulty::Medium,
                crate::ai::AIDifficulty::Hard => GameDifficulty::Hard,
            },
            save_type,
        };

        // Perform save operation
        self.save_file_manager
            .save_game(slot_name, game_logic, &save_info)?;

        // Record in replay if recording
        if save_type != SaveFileType::AutoSave && self.replay_manager.is_recording() {
            // Record save event in replay for synchronization
            let _ = self.replay_manager.record_event_with_player(
                ReplayEventType::DebugCommand,
                0,
                ReplayEventPayload::Debug(format!("save_game:{}", slot_name)),
            );
        }

        self.last_save_info = Some(save_info);

        log::info!("Game saved to slot: {}", slot_name);
        Ok(())
    }

    /// Load game from named slot
    pub fn load_game(&mut self, slot_name: &str) -> SaveLoadResult<()> {
        self.in_load_operation = true;

        let result = self.perform_load_game(slot_name);

        self.in_load_operation = false;

        result
    }

    /// Quick save to slot 0
    pub fn quick_save(&mut self) -> SaveLoadResult<()> {
        self.save_game("quicksave", "Quick Save", SaveFileType::QuickSave)
    }

    /// Quick load from slot 0
    pub fn quick_load(&mut self) -> SaveLoadResult<()> {
        self.load_game("quicksave")
    }

    /// Delete a save file
    pub fn delete_save(&mut self, slot_name: &str) -> SaveLoadResult<()> {
        self.save_file_manager.delete_save(slot_name)
    }

    /// Check if save exists
    pub fn save_exists(&self, slot_name: &str) -> bool {
        self.save_file_manager.save_exists(slot_name)
    }

    /// Get save file information
    pub fn get_save_info(&self, slot_name: &str) -> SaveLoadResult<SaveGameInfo> {
        self.save_file_manager.get_save_info(slot_name)
    }

    /// List all available saves
    pub fn list_saves(&self) -> SaveLoadResult<Vec<AvailableGameInfo>> {
        self.save_file_manager.list_saves()
    }

    /// Start recording a replay
    pub fn start_replay_recording(
        &mut self,
        map_name: &str,
        game_mode: crate::game_logic::GameMode,
        difficulty: GameDifficulty,
        players: &[ReplayPlayerInfo],
        teams: &[ReplayTeamInfo],
    ) -> SaveLoadResult<()> {
        let game_logic = self.game_logic.as_mut().ok_or_else(|| {
            SaveLoadError::Unknown(
                "replay recording requires registered receiving GameLogic".into(),
            )
        })?;
        let replay_manager = &mut self.replay_manager;
        let replay_game_mode = match game_mode {
            crate::game_logic::GameMode::Skirmish => crate::save_load::replay::GameMode::Skirmish,
            crate::game_logic::GameMode::SinglePlayer => {
                crate::save_load::replay::GameMode::Campaign
            }
            crate::game_logic::GameMode::Multiplayer => {
                crate::save_load::replay::GameMode::Multiplayer
            }
            _ => crate::save_load::replay::GameMode::Skirmish, // Default to Skirmish
        };
        replay_manager.start_recording(
            map_name,
            replay_game_mode,
            difficulty,
            players,
            teams,
            &mut game_logic.replay_pending,
        )
    }

    /// Stop recording replay
    pub fn stop_replay_recording(&mut self) -> SaveLoadResult<()> {
        self.replay_manager.stop_recording()
    }

    /// Record a command in replay
    pub fn record_command(&mut self, command: &GameCommand) -> SaveLoadResult<()> {
        self.replay_manager.record_command(command)
    }

    /// Create a complete CRC of game state for validation
    pub fn calculate_game_state_crc(&self) -> SaveLoadResult<u32> {
        let Some(game_logic) = self.game_logic.as_ref() else {
            return Ok(0);
        };

        // Create a snapshot and calculate CRC
        let snapshot_builder = SnapshotBuilder::new();
        let world_snapshot = snapshot_builder.create_world_snapshot(game_logic)?;

        let serialized = generals_save::codec::encode(&world_snapshot)?;

        Ok(crc32fast::hash(&serialized))
    }

    // Private implementation methods

    fn perform_load_game(&mut self, slot_name: &str) -> SaveLoadResult<()> {
        // Stop any ongoing replay first
        if self.replay_manager.is_recording() {
            self.stop_replay_recording()?;
        }

        let Some(game_logic) = self.game_logic.as_mut() else {
            return Err(SaveLoadError::InvalidFormat);
        };

        // Load from file
        let save_info = self.save_file_manager.load_game(slot_name, game_logic)?;

        // Update AI system if needed
        if let Some(ai) = self.ai_system.as_mut() {
            ai.on_game_loaded();
        }

        // Update command system
        if let Some(commands) = self.command_system.as_mut() {
            commands.clear_queue();
        }

        self.last_save_info = Some(save_info);

        log::info!("Game loaded from slot: {}", slot_name);
        Ok(())
    }

    fn get_campaign_side(&self) -> Option<String> {
        None
    }

    fn get_mission_number(&self) -> Option<u32> {
        None
    }

}

impl Default for GameStateManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod receiving_replay_owner_tests {
    use super::*;
    use game_engine::common::{
        ini::INILoadType, rts::player_template::PlayerTemplateStore, system::DataChunkOutput,
    };

    fn session(root: &std::path::Path, height: u8, frame: u64) -> GameStateManager {
        let mut map = DataChunkOutput::new();
        map.open_data_chunk("HeightMapData", 3);
        for value in [21, 21, 1, 441] {
            map.write_int(value);
        }
        for _ in 0..441 {
            map.write_byte(height);
        }
        map.close_data_chunk();
        map.open_data_chunk("SidesList", 2);
        map.write_int(0);
        map.write_int(0);
        map.close_data_chunk();
        map.open_data_chunk("ObjectsList", 3);
        map.close_data_chunk();
        let map_path = root.join("world.map");
        std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();

        let mut definitions = PlayerTemplateStore::new_owned();
        definitions.apply_source(
            "PlayerTemplate FactionCivilian\n Side = Civilian\nEnd\n",
            INILoadType::Overwrite,
        ).unwrap();
        let mut world = GameLogic::new();
        world.admit_player_template_definitions(definitions).unwrap();
        world.admit_object_ini_sources(std::iter::empty()).unwrap();
        world.start_new_game(crate::game_logic::GameMode::SinglePlayer).unwrap();
        assert!(world.load_map(map_path.to_str().unwrap()));
        world.set_current_frame(frame);
        let mut manager = GameStateManager::with_user_data_root(Some(root));
        manager.init().unwrap();
        manager.register_systems(world, CommandSystem::new(), AIManager::new());
        manager
    }

    #[test]
    fn independent_sessions_save_and_restore_their_own_worlds_and_roots() {
        // GameState.cpp:533-545 resolves the save under its save directory;
        // :650-688 loads that file before post-processing.
        let first_root = tempfile::tempdir().unwrap();
        let second_root = tempfile::tempdir().unwrap();
        let mut first = session(first_root.path(), 8, 123);
        let mut second = session(second_root.path(), 12, 456);
        first.quick_save().unwrap();
        assert!(first.save_exists("quicksave"));
        assert!(!second.save_exists("quicksave"));
        second.quick_save().unwrap();
        assert!(first_root.path().join("Save/quicksave.sav").exists());
        assert!(second_root.path().join("Save/quicksave.sav").exists());

        first.game_logic.as_mut().unwrap().set_current_frame(900);
        second.game_logic.as_mut().unwrap().set_current_frame(901);
        first.quick_load().unwrap();
        assert_eq!(first.game_logic.as_ref().unwrap().get_current_frame(), 123);
        assert_eq!(second.game_logic.as_ref().unwrap().get_current_frame(), 901);
        second.quick_load().unwrap();
        assert_eq!(second.game_logic.as_ref().unwrap().get_current_frame(), 456);
        assert_eq!(first.game_logic.as_ref().unwrap().get_current_frame(), 123);
    }

    #[test]
    fn missing_world_rejects_recording_before_any_record_file_or_mode_change() {
        let root = tempfile::tempdir().unwrap();
        let mut manager = GameStateManager::with_user_data_root(Some(root.path()));
        let result = manager.start_replay_recording(
            "map",
            crate::game_logic::GameMode::Skirmish,
            GameDifficulty::Medium,
            &[],
            &[],
        );
        assert!(
            matches!(result,Err(SaveLoadError::Unknown(ref message)) if message.contains("registered receiving GameLogic"))
        );
        assert_eq!(
            manager.replay_manager.get_mode(),
            crate::save_load::replay::RecorderMode::None
        );
        assert!(!root.path().join("Save/Replays").exists());
    }
    #[test]
    fn registered_world_gets_controls_effect_without_touching_peer() {
        let root = tempfile::tempdir().unwrap();
        let mut manager = GameStateManager::with_user_data_root(Some(root.path()));
        let mut peer = GameLogic::new();
        manager.register_systems(GameLogic::new(), CommandSystem::new(), AIManager::new());
        let world = manager.game_logic.as_mut().unwrap();
        assert_eq!(
            world
                .replay_pending
                .take_recorder_effects_owned()
                .controls_hidden,
            Some(true)
        );
        assert_eq!(
            peer.replay_pending
                .take_recorder_effects_owned()
                .controls_hidden,
            None
        );
    }
}
