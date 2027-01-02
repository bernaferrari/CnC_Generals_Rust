// Counters, flags, timers, named reveals, and named object trackers
//
// Split from `scripting/engine.rs` for module-size parity.
// Observable behavior is unchanged.

impl ScriptEngine {

    fn destroy_standalone_win_lose_window(&self) -> GameLogicResult<()> {
        if let Some(handler) = self.action_handler() {
            self.with_active(|| handler.destroy_win_lose_window())
        } else {
            Err(crate::GameLogicError::Configuration(
                "script window destruction requires receiving UI or an explicit headless driver"
                    .into(),
            ))
        }
    }

    /// Check if game is ending
    pub(crate) fn is_game_ending(&self) -> bool {
        self.runtime.frame().mission_timers.end_game_active()
    }

    /// Check if time is frozen by script
    pub(crate) fn is_time_frozen_script(&self) -> bool {
        self.runtime.frame().freeze_by_script
    }

    /// Check if time is frozen by debug controls.
    pub(crate) fn is_time_frozen_debug(&self) -> bool {
        self.runtime.frame().freeze_by_debug
    }

    /// Check if time is frozen by any mechanism (script or debug).
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3603-3604
    /// C++: `freezeTime = TheTacticalView->isTimeFrozen() ||
    ///        TheScriptEngine->isTimeFrozenDebug() ||
    ///        TheScriptEngine->isTimeFrozenScript();`
    pub(crate) fn is_time_frozen(&self) -> bool {
        self.is_time_frozen_debug() || self.is_time_frozen_script()
    }

    /// Get breeze info (owned snapshot — never a borrow into `UnsafeCell`).
    pub fn get_breeze_info(&self) -> BreezeInfo {
        self.runtime.frame().breeze_info.clone()
    }

    /// Get fade type
    pub fn get_fade(&self) -> TFade {
        self.runtime.frame().fade.mode
    }

    pub(crate) fn set_global_difficulty(&self, difficulty: crate::player::GameDifficulty) {
        self.runtime.frame_mut().difficulty = difficulty.into();
    }

    pub(crate) fn get_global_difficulty(&self) -> crate::player::GameDifficulty {
        self.runtime.frame().difficulty.into()
    }

    /// Signal UI interaction
    pub(crate) fn signal_ui_interact(&self, hook_name: &str) {
        self.runtime.frame_mut().ui_interactions.push(hook_name.to_string());
        log::debug!("UI interaction: {}", hook_name);
    }

    /// Get statistics string
    #[cfg(feature = "script_profiling")]
    pub(crate) fn get_stats(&self) -> String {
        let stats = self.runtime.stats();
        let avg_time = if stats.num_frames > 0.0 {
            stats.total_update_time / stats.num_frames
        } else {
            0.0
        };

        format!(
            "ScriptEngine Stats: Frames: {:.0}, Total Time: {:.6}s, Avg Time: {:.6}s, Max Time: {:.6}s, Current: {:.6}s",
            stats.num_frames,
            stats.total_update_time,
            avg_time,
            stats.max_update_time,
            stats.cur_update_time
        )
    }

    pub(crate) fn action_handler(&self) -> Option<Arc<dyn ScriptActionHandler>> {
        self.runtime.presentation().action_handler()
    }
    // =========================================================================
    // MISSING METHODS PORTED FROM C++ ScriptEngine
    // =========================================================================

    // PARITY_NOTE: C++ ScriptEngine::notifyOfObjectDestruction
    pub(crate) fn notify_of_object_destruction(&mut self, object_id: ObjectID) {
        let tracker = get_named_object_tracker();
        self.notify_of_object_destruction_in(object_id, &tracker);
    }

    pub(crate) fn notify_of_object_destruction_in(
        &mut self,
        object_id: ObjectID,
        tracker: &crate::scripting::events::NamedObjectTracker,
    ) {
        let name = tracker.get_object_name(object_id).ok().flatten();
        if let Some(name) = name
            && !name.is_empty() {
                let _ = tracker.unregister_object(object_id);
            }

        self.clear_destroyed_object_references(object_id);
    }

    fn clear_destroyed_object_references(&self, object_id: ObjectID) {
        self.runtime.clear_destroyed_object(object_id);
    }

    // PARITY_NOTE: C++ ScriptEngine::notifyOfTeamDestruction
    pub(crate) fn notify_of_team_destruction(&self, team_id: TeamID) {
        self.runtime.notify_team_destruction(team_id);
    }

    // PARITY_NOTE: C++ ScriptEngine::forceUnfreezeTime

    // PARITY_NOTE: C++ ScriptEngine::clearFlag

    // PARITY_NOTE: C++ ScriptEngine::clearTeamFlags

    pub(crate) fn run_standalone_team_script_at_frame(
        &self,
        script_name: &str,
        team_id: Option<TeamID>,
        frame: u32,
    ) {
        if script_name.is_empty() || script_name == "<none>" {
            return;
        }
        let controller = team_id.and_then(|id| self.standalone_team_player(id));
        let _ = self.with_script_program(
            ScriptContext::at_frame(frame),
            &mut CanonicalScriptExecutionDriver,
            |runtime, frame, program| {
                runtime.run_team_subroutine(
                    script_name,
                    team_id,
                    controller.as_deref(),
                    frame,
                    program,
                )
            },
        );
    }

    // PARITY_NOTE: C++ ScriptEngine::evaluateConditions

    // PARITY_NOTE: C++ ScriptEngine::removeSequentialScript (empty body in C++)

    // PARITY_NOTE: C++ ScriptEngine::getStats

    // PARITY_NOTE: C++ ScriptEngine::removeObjectFromCache

    // PARITY_NOTE: C++ ScriptEngine::restartTimer (only restarts if value > 0)

    // PARITY_NOTE: C++ always returns FALSE (no case in switch)

    // PARITY_NOTE: C++ always returns FALSE (no case in switch)
}
