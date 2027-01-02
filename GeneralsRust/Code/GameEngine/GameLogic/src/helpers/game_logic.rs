// TheGameLogic singleton bridge
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

/// TheGameLogic singleton bridge - global game state access (matching C++ TheGameLogic)
pub struct TheGameLogic;

fn session() -> std::sync::Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

pub(crate) fn store_global_difficulty(difficulty: i32) {
    session().session_flags().global_difficulty.store(difficulty, Ordering::Relaxed);
}

impl TheGameLogic {

    /// Destroy object by id (mirrors C++ overload used by behavior modules)
    pub(crate) fn destroy_object_by_id(
        object_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if object_id == INVALID_ID {
            return Ok(());
        }

        let world = crate::system::engine_stores::try_active_services().ok_or("no live world")?;
        world.destroy_logic_object(object_id);
        Ok(())
    }

    /// Standalone object deletion adapter for C++ GameLogic.h:183.
    pub(crate) fn mark_objects_changed_trigger_areas() {
        if let Ok(mut logic) = crate::system::game_logic::get_game_logic().lock() {
            logic.update_objects_changed_trigger_areas();
        }
    }

    /// Get current frame number (mirrors C++ TheGameLogic::Get_Frame)
    pub fn get_frame() -> UnsignedInt {
        crate::system::game_logic::current_frame()
    }

    /// Get whether draw icon UI indicators are enabled.
    pub fn get_draw_icon_ui() -> Bool {
        crate::system::game_logic::try_get_game_logic()
            .as_ref()
            .and_then(|m| m.lock().ok())
            .map(|logic| logic.get_draw_icon_ui())
            .unwrap_or(true)
    }

    /// Get whether scoring is enabled.
    pub(crate) fn is_scoring_enabled() -> Bool {
        crate::system::game_logic::try_get_game_logic()
            .as_ref()
            .and_then(|m| m.lock().ok())
            .map(|logic| logic.is_scoring_enabled())
            .unwrap_or(true)
    }

    /// Set the paused state of the game (matches C++ TheGameLogic::setGamePaused).
    pub fn set_game_paused(paused: Bool, pause_music: Bool) {
        let world = session();
        let current = world.session_flags().game_paused.load(Ordering::Relaxed);
        if current == paused {
            return;
        }

        world.session_flags().game_paused.store(paused, Ordering::Relaxed);
        world.session_flags().game_pause_music.store(paused && pause_music, Ordering::Relaxed);

        if let Some(hooks) = game_pause_hooks() {
            hooks.on_game_pause_state_changed(paused);
        }

        // C++ GameLogic::setGamePaused pauses this engine's TheAudio.
        {
            let audio = TheAudio::of(&world);
            if paused {
                if pause_music {
                    audio.pause_audio(EngineAudioAffect::All);
                } else {
                    audio.pause_audio(EngineAudioAffect::Sound);
                    audio.pause_audio(EngineAudioAffect::Sound3D);
                    audio.pause_audio(EngineAudioAffect::Speech);
                }
            } else if pause_music {
                audio.resume_audio(EngineAudioAffect::All);
            } else {
                audio.resume_audio(EngineAudioAffect::Sound);
                audio.resume_audio(EngineAudioAffect::Sound3D);
                audio.resume_audio(EngineAudioAffect::Speech);
            }
        }
    }

    /// Return the paused state of the game.
    pub fn is_game_paused() -> Bool {
        session().session_flags().game_paused.load(Ordering::Relaxed)
    }

    /// Return whether the game has entered any mode (matches C++ GameLogic::isInGame()).
    pub(crate) fn is_in_game() -> Bool {
        let mode = Self::get_game_mode();
        mode != crate::system::game_logic::GAME_NONE
    }

    /// Get the current game mode.
    pub fn get_game_mode() -> Int {
        crate::system::game_logic::get_game_logic()
            .lock()
            .map(|logic| logic.get_game_mode())
            .unwrap_or(crate::system::game_logic::GAME_NONE)
    }

    /// Prepare for a new game (matches C++ GameLogic::prepareNewGame).
    /// Data-only headless preparation has no presentation capability.
    pub(crate) fn prepare_new_game(game_mode: Int, difficulty: Int, rank_points: Int) {
        Self::begin_preparation(difficulty);
        Self::configure_game_mode(game_mode, rank_points);
    }

    fn begin_preparation(difficulty: Int) {
        TheScriptEngine::set_global_difficulty(difficulty);
        Self::clear_start_new_game_request();
    }

    fn configure_game_mode(game_mode: Int, rank_points: Int) {
        if let Ok(mut logic) = crate::system::game_logic::get_game_logic().lock() {
            logic.set_game_mode(game_mode);
        }
        if let Some(data) = get_engine_global_data() {
            let mut data = data.write();
            if !data.pending_file.is_empty() {
                data.files.map_name = data.pending_file.clone();
                data.pending_file.clear();
            }
        }
        Self::set_rank_points_to_add_at_game_start(rank_points);
    }

    /// Clear any staged new-game start request.
    pub(crate) fn clear_start_new_game_request() {
        session().session_flags().start_new_game_requested.store(false, Ordering::Relaxed);
    }

    /// Reset game logic state (matches C++ TheGameLogic::clearGameData).
    pub(crate) fn clear_game_data() -> Result<(), String> {
        if !Self::is_in_game() {
            return Err("clear_game_data called while not in game".to_string());
        }

        // C++ parity: GameLogic::clearGameData() performs an engine reset, then forces
        // GAME_NONE and conditionally marks the engine quitting for initial-file startup.
        if let Some(engine) = get_game_engine() {
            let mut guard = engine.lock();
            let _ = futures::executor::block_on(guard.reset());
        }

        crate::system::game_logic::reset_game_logic()?;

        if let Ok(mut logic) = crate::system::game_logic::get_game_logic().lock() {
            logic.set_game_mode(crate::system::game_logic::GAME_NONE);
        }

        let has_initial_file = get_engine_global_data()
            .map(|data| !data.read().files.initial_file.is_empty())
            .unwrap_or(false);
        if has_initial_file
            && let Some(engine) = get_game_engine() {
                engine.lock().set_quitting(true);
            }

        Ok(())
    }

    /// Set rank points used at game start.
    pub(crate) fn set_rank_points_to_add_at_game_start(points: Int) {
        session().session_flags().game_start_rank_points.store(points, Ordering::Relaxed);
    }

    /// Find object by ID using the global registry (mirrors C++ TheGameLogic::findObjectByID).
    pub(crate) fn find_object_by_id(
        id: ObjectID,
    ) -> Option<std::sync::Arc<std::sync::RwLock<crate::object::Object>>> {
        // Wave 281: dual_world_registry_unavailable no longer forces None;
        // try OBJECT_REGISTRY then GameLogic.objects via try_lock.
        if let Some(obj) = OBJECT_REGISTRY.get_object(id) {
            return Some(obj);
        }
        // Host path: objects live on GameLogic.objects. try_lock avoids deadlock
        // if we are already inside GameLogic::update.
        crate::system::game_logic::get_game_logic()
            .try_lock()
            .ok()
            .and_then(|logic| logic.find_object_by_id(id))
    }

    pub(crate) fn unregister_update_module(
        object_id: ObjectID,
        module: UpdateModulePtr,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let world = crate::system::engine_stores::try_active_services().ok_or("no live world")?;
        crate::system::game_logic::Schedule::unregister(&world.schedule, object_id, module);
        Ok(())
    }
}
