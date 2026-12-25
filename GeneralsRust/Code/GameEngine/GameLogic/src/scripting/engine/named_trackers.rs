// Counters, flags, timers, named reveals, and named object trackers
//
// Split from `scripting/engine.rs` for module-size parity.
// Observable behavior is unchanged.

impl ScriptEngine {
    pub fn allocate_counter(&self, name: &str) -> GameLogicResult<usize> {
        self.runtime.frame_mut().variables.allocate_counter(name)
    }

    pub fn allocate_flag(&self, name: &str) -> GameLogicResult<usize> {
        self.runtime.frame_mut().variables.allocate_flag(name)
    }

    pub fn get_counter(&self, name: &str) -> Option<TCounter> {
        self.runtime.frame().variables.counter(name).cloned()
    }

    pub fn get_flag(&self, name: &str) -> Option<TFlag> {
        self.runtime.frame().variables.flag(name).cloned()
    }

    pub fn set_counter(&self, name: &str, value: i32) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables.set_counter(name, value)
    }

    pub fn set_flag(&self, name: &str, value: bool) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables.set_flag(name, value)
    }

    /// C++ `ScriptEngine::xfer` counter/flag tables.
    pub fn snapshot_named_trackers(&self) -> NamedTrackersSnapshot {
        self.runtime.frame().variables.snapshot()
    }

    pub fn restore_named_trackers(
        &self,
        counters: &[(String, i32, bool)],
        flags: &[(String, bool)],
    ) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables.restore(counters, flags)
    }

    /// C++ ScriptEngine::xfer writes each sequential script head.
    pub fn snapshot_sequential_scripts(&self) -> Vec<SequentialScriptSnapshot> {
        self.runtime.sequential().snapshot_heads()
    }

    pub fn restore_sequential_scripts(&self, scripts: &[SequentialScriptSnapshot]) {
        self.runtime.restore_sequence_heads(scripts);
    }

    pub fn increment_counter(&self, name: &str, amount: i32) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables
            .increment_counter(name, amount)
    }

    pub fn decrement_counter(&self, name: &str, amount: i32) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables
            .decrement_counter(name, amount)
    }

    pub fn set_timer(&self, name: &str, frames: i32) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables.set_timer(name, frames)
    }

    pub fn set_timer_millisecond_script_seconds(
        &self,
        name: &str,
        seconds: f32,
    ) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables
            .set_timer_millisecond_script_seconds(name, seconds)
    }

    pub fn stop_timer(&self, name: &str) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables.stop_timer(name)
    }

    pub fn restart_timer(&self, name: &str) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables.restart_timer(name)
    }

    pub fn add_to_timer_millisecond_script_seconds(
        &self,
        name: &str,
        seconds: f32,
    ) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables
            .add_to_timer_millisecond_script_seconds(name, seconds)
    }

    pub fn subtract_from_timer_millisecond_script_seconds(
        &self,
        name: &str,
        seconds: f32,
    ) -> GameLogicResult<()> {
        self.runtime.frame_mut().variables
            .subtract_from_timer_millisecond_script_seconds(name, seconds)
    }

    /// Start the normal win/lose timer.
    ///
    /// C++ `FRAMES_TO_SHOW_WIN_LOSE_MESSAGE` is 120 logic frames.  This is
    /// interior state so script actions can start the timer while the active
    /// engine is lexically scoped, without trying to lock the global engine
    /// again.
    pub fn start_end_game_timer(&self) {
        self.runtime.frame_mut().mission_timers.start_end_game();
        log::info!("End game timer started");
    }

    /// C++ ScriptActions::closeWindows ScriptActions.cpp:156-163.
    pub fn close_windows(&self, suppress_new_windows: bool) {
        self.runtime
            .presentation()
            .close_windows(suppress_new_windows);
    }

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

    /// C++ GameLogic::closeWindows GameLogicDispatch.cpp:202-219.
    pub fn close_game_windows(&self) {
        self.runtime.presentation().close_game_windows();
    }

    /// C++ ScriptActions.cpp:196-205 / 220-229 / 244-247 winCreateFromScript.
    pub fn create_win_lose_window(&self, layout_filename: &str) {
        if !self.runtime.presentation().record_window_open(layout_filename) {
            return;
        }
        if let Some(handler) = self.action_handler() {
            let _ = handler.create_win_lose_window(layout_filename);
        }
    }

    pub fn current_win_lose_window(&self) -> Option<String> {
        self.runtime.presentation().win_lose_window()
    }

    /// Set whether the multiplayer local defeat window has been shown.
    pub fn set_shown_mp_local_defeat_window(&self, shown: bool) {
        self.runtime.presentation().set_shown_mp_local_defeat_window(shown);
    }

    /// Return whether the multiplayer local defeat window has been shown.
    pub fn has_shown_mp_local_defeat_window(&self) -> bool {
        self.runtime.presentation().has_shown_mp_local_defeat_window()
    }

    /// C++ ScriptActions.cpp:174/208/232/250 TheCampaignManager->SetVictorious.
    pub fn set_campaign_victorious(&self, victorious: bool) {
        self.runtime.presentation().set_campaign_victorious(victorious);
    }

    /// Live campaign victory flag last set by doVictory/doDefeat.
    pub fn is_campaign_victorious(&self) -> bool {
        self.runtime.presentation().campaign_victorious()
    }

    /// Check if game is ending
    pub fn is_game_ending(&self) -> bool {
        self.runtime.frame().mission_timers.end_game_active()
    }

    /// Freeze time
    pub fn do_freeze_time(&self) {
        self.runtime.frame_mut().freeze_by_script = true;
        log::info!("Time frozen by script");
    }

    /// Unfreeze time
    pub fn do_unfreeze_time(&self) {
        self.runtime.frame_mut().freeze_by_script = false;
        log::info!("Time unfrozen by script");
    }

    /// Check if time is frozen by script
    pub fn is_time_frozen_script(&self) -> bool {
        self.runtime.frame().freeze_by_script
    }

    /// Set debug freeze state.
    pub fn set_time_frozen_debug(&mut self, frozen: bool) {
        self.runtime.frame_mut().freeze_by_debug = frozen;
    }

    /// Check if time is frozen by debug controls.
    pub fn is_time_frozen_debug(&self) -> bool {
        self.runtime.frame().freeze_by_debug
    }

    /// Check if time is frozen by any mechanism (script or debug).
    ///
    /// ## C++ Reference: GameLogic.cpp lines 3603-3604
    /// C++: `freezeTime = TheTacticalView->isTimeFrozen() ||
    ///        TheScriptEngine->isTimeFrozenDebug() ||
    ///        TheScriptEngine->isTimeFrozenScript();`
    pub fn is_time_frozen(&self) -> bool {
        self.is_time_frozen_debug() || self.is_time_frozen_script()
    }

    /// Get breeze info (owned snapshot — never a borrow into `UnsafeCell`).
    pub fn get_breeze_info(&self) -> BreezeInfo {
        self.runtime.frame().breeze_info.clone()
    }

    /// Mirrors C++ ScriptEngine::setSway.
    pub fn set_breeze_info(
        &self,
        direction: f32,
        intensity: f32,
        lean: f32,
        breeze_period: i32,
        randomness: f32,
    ) {
        self.runtime.frame_mut().breeze_info.set_sway(
            direction, intensity, lean, breeze_period, randomness,
        );
    }

    /// Mirrors C++ ScriptEngine::setFade.
    pub fn set_fade_parameters(
        &self,
        fade: TFade,
        min_fade: f32,
        max_fade: f32,
        fade_frames_increase: i32,
        fade_frames_hold: i32,
        fade_frames_decrease: i32,
    ) {
        self.runtime.frame_mut().fade = ScriptFade::start(
            fade, min_fade, max_fade, fade_frames_increase, fade_frames_hold, fade_frames_decrease,
        );
    }

    /// Get fade type
    pub fn get_fade(&self) -> TFade {
        self.runtime.frame().fade.mode
    }

    /// Get fade value
    pub fn get_fade_value(&self) -> f32 {
        self.runtime.frame().fade.value
    }

    /// Read the receiving interpreter's tracked music name.
    pub fn get_current_track_name(&self) -> String {
        self.runtime.current_track_name()
    }

    /// Set current track name
    pub fn set_current_track_name(&self, name: String) {
        self.runtime.set_current_track_name(name);
    }

    pub fn set_global_difficulty(&self, difficulty: crate::player::GameDifficulty) {
        self.runtime.frame_mut().difficulty = difficulty.into();
    }

    pub fn get_global_difficulty(&self) -> crate::player::GameDifficulty {
        self.runtime.frame().difficulty.into()
    }

    pub fn set_objects_should_receive_difficulty_bonus(&self, enable: bool) {
        // ScriptActions.cpp:6339–6350 updates existing objects before
        // recording the policy used for subsequent object creation.
        for object_id in self.object_registry.get_all_object_ids() {
            if let Some(object) = self.object_registry.get_object(object_id)
                && let Ok(mut object) = object.write()
            {
                object.set_receiving_difficulty_bonus(enable);
            }
        }
        self.runtime.frame_mut().objects_should_receive_difficulty_bonus = enable;
    }

    /// C++ `getObjectsShouldReceiveDifficultyBonus` counterpart.
    pub fn get_objects_should_receive_difficulty_bonus(&self) -> bool {
        self.runtime.frame().objects_should_receive_difficulty_bonus
    }

    pub fn get_choose_victim_always_uses_normal(&self) -> bool {
        self.runtime.frame().choose_victim_always_uses_normal
    }

    /// Freeze only definition keys for one script read/write operation, in C++ enum order.
    pub fn script_template_lookup(&self) -> ScriptTemplateLookup {
        self.runtime.template_lookup()
    }

    pub fn get_action_template(&self, index: usize) -> Option<ActionTemplate> {
        self.runtime.templates().actions().get(index).cloned()
    }

    pub fn get_condition_template(&self, index: usize) -> Option<ConditionTemplate> {
        self.runtime.templates().conditions().get(index).cloned()
    }

    pub fn append_sequential_script(&self, script: SequentialScript) {
        self.runtime.sequential().append(script);
    }

    pub fn has_active_sequential_script_for_object(&self, object_id: ObjectID) -> bool {
        self.runtime.sequential().has_object(object_id)
    }

    pub fn has_active_sequential_script_for_team(&self, team_id: TeamID) -> bool {
        self.runtime.sequential().has_team(team_id)
    }

    /// Signal UI interaction
    pub fn signal_ui_interact(&self, hook_name: &str) {
        self.runtime.frame_mut().ui_interactions.push(hook_name.to_string());
        log::debug!("UI interaction: {}", hook_name);
    }

    pub fn snapshot_named_reveals(&self) -> Vec<(String, String, f32, String)> {
        self.runtime.snapshot_named_reveals()
    }

    pub fn restore_named_reveals(&self, reveals: &[(String, String, f32, String)]) {
        self.runtime.restore_named_reveals(reveals);
    }

    /// Set or clear a named topple direction for scripted objects.
    /// Matches C++ ScriptEngine::setToppleDirection.
    pub fn set_topple_direction(
        &self,
        object_name: &str,
        direction: Option<crate::common::Coord3D>,
    ) {
        self.runtime.set_topple_direction(object_name, direction);
    }

    /// Name-keyed lookup for live host `begin_structure_topple`.
    pub fn topple_direction_for_name(&self, object_name: &str) -> Option<crate::common::Coord3D> {
        self.runtime.topple_direction_for_name(object_name)
    }

    /// Get statistics string
    #[cfg(feature = "script_profiling")]
    pub fn get_stats(&self) -> String {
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

    /// Get statistics (no profiling version)
    #[cfg(not(feature = "script_profiling"))]
    pub fn get_stats(&self) -> String {
        "ScriptEngine Stats: Profiling disabled".to_string()
    }

    pub fn set_action_handler(&mut self, handler: Option<Arc<dyn ScriptActionHandler>>) {
        self.runtime.set_action_handler(handler);
    }

    pub fn action_handler(&self) -> Option<Arc<dyn ScriptActionHandler>> {
        self.runtime.presentation().action_handler()
    }
    // =========================================================================
    // MISSING METHODS PORTED FROM C++ ScriptEngine
    // =========================================================================

    // PARITY_NOTE: C++ ScriptEngine::notifyOfObjectDestruction
    pub fn notify_of_object_destruction(&mut self, object_id: ObjectID) {
        let tracker = get_named_object_tracker();
        self.notify_of_object_destruction_in(object_id, &tracker);
    }

    pub(crate) fn notify_of_object_destruction_in(
        &mut self,
        object_id: ObjectID,
        tracker: &crate::scripting::events::NamedObjectTracker,
    ) {
        let name = tracker.get_object_name(object_id).ok().flatten();
        if let Some(name) = name {
            if !name.is_empty() {
                let _ = tracker.unregister_object(object_id);
            }
        }

        self.clear_destroyed_object_references(object_id);
    }

    fn clear_destroyed_object_references(&self, object_id: ObjectID) {
        self.runtime.clear_destroyed_object(object_id);
    }

    // PARITY_NOTE: C++ ScriptEngine::notifyOfTeamDestruction
    pub fn notify_of_team_destruction(&self, team_id: TeamID) {
        self.runtime.notify_team_destruction(team_id);
    }

    // PARITY_NOTE: C++ ScriptEngine::forceUnfreezeTime

    // PARITY_NOTE: C++ ScriptEngine::clearFlag
    pub fn clear_flag(&self, name: &str) {
        self.runtime.frame_mut().variables
            .clear_flag(name, Self::MAX_PLAYER_COUNT);
    }

    // PARITY_NOTE: C++ ScriptEngine::clearTeamFlags
    pub fn clear_team_flags(&self) {
        self.runtime
            .frame_mut()
            .variables
            .clear_team_flags(Self::MAX_PLAYER_COUNT);
    }

    /// C++ ScriptEngine::runScript, using this interpreter's team and clock.
    pub fn run_script(&mut self, script_name: &str, team_id: Option<TeamID>) {
        if script_name.is_empty() || script_name == "<none>" {
            return;
        }
        let frame = self.owning_logic_frame();
        self.run_standalone_team_script_at_frame(script_name, team_id, frame);
    }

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

    /// Run an attached object's subroutine against the explicit driving owner.
    /// Calling-object identity remains visible across immediate nested effects.
    pub fn run_object_script_with_driver(
        &self,
        script_name: &str,
        object_id: ObjectID,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<bool> {
        self.with_script_program(context, driver, |runtime, frame, program| {
            runtime.run_object_subroutine(script_name, object_id, frame, program)
        })
    }

    // PARITY_NOTE: C++ ScriptEngine::evaluateConditions
    pub fn evaluate_conditions(
        &mut self,
        script: &mut Script,
        team_id: Option<TeamID>,
        player_name: Option<&str>,
        current_frame: u32,
    ) -> bool {
        self.evaluate_standalone_conditions_checked(script, team_id, player_name, current_frame)
            .unwrap_or(false)
    }

    // PARITY_NOTE: C++ ScriptEngine::removeSequentialScript (empty body in C++)

    // PARITY_NOTE: C++ ScriptEngine::getStats

    // PARITY_NOTE: C++ ScriptEngine::removeObjectFromCache

    // PARITY_NOTE: C++ ScriptEngine::restartTimer (only restarts if value > 0)

    // PARITY_NOTE: C++ always returns FALSE (no case in switch)

    // PARITY_NOTE: C++ always returns FALSE (no case in switch)

    /// C++ `ScriptEngine::xfer` tail after sequential/counters/flags.
    pub fn snapshot_xfer_tail(&self) -> ScriptEngineXferTail {
        let named_objects = self.named_objects
            .get_all_named_objects()
            .unwrap_or_default();
        self.runtime.capture_continuation(named_objects)
    }

    pub fn restore_xfer_tail(&self, tail: &ScriptEngineXferTail) {
        self.runtime.restore_archive_continuation(tail);
        let tracker = &self.named_objects;
        let _ = tracker.clear();
        for (name, object_id) in &tail.named_objects {
            if *object_id != crate::common::INVALID_ID && !name.is_empty() {
                let _ = tracker.register_named_object(name.clone(), *object_id);
            }
        }
    }
}
