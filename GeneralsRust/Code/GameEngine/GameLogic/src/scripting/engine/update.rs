// Bind script-frame callbacks to the receiving interpreter and game.

impl ScriptEngine {
    /// Update script engine
    pub fn update(&self) -> GameLogicResult<()> {
        let mut driver = CanonicalScriptExecutionDriver;
        self.update_with_driver(
            ScriptContext::at_frame(self.owning_logic_frame()),
            &mut driver,
        )
    }

    /// Advance a script frame on its supplied world. Only standalone callers
    /// publish a compatibility engine for the duration of the walk.
    pub fn update_with_driver(
        &self,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()> {
        if driver.uses_receiving_script_bindings() {
            self.advance_bound_script_frame(context, driver)
        } else {
            self.with_active(|| self.advance_bound_script_frame(context, driver))
        }
    }

    /// Run a frame from a host that already provides its callback scope.
    pub fn advance_bound_script_frame(
        &self,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()> {
        #[cfg(feature = "script_profiling")]
        let started_at = Instant::now();
        let _completed = self.with_script_program(context, driver, |runtime, frame, program| {
            runtime.advance_frame(frame, program)
        })?;
        #[cfg(feature = "script_profiling")]
        if _completed {
            let elapsed = started_at.elapsed().as_secs_f64();
            let mut inner = self.lock_inner_mut();
            inner.stats.cur_update_time = elapsed;
            inner.stats.total_update_time += elapsed;
            inner.stats.num_frames += 1.0;
            inner.stats.max_update_time = inner.stats.max_update_time.max(elapsed);
        }
        Ok(())
    }

    /// Populate the NamedObjectTracker from currently registered objects.
    ///
    /// C++ Reference: `ScriptEngine::createNamedCache()`.
    fn create_named_cache(&self) {
        for obj_id in self.object_registry.get_all_object_ids() {
            let obj_arc = match self.object_registry.get_object(obj_id) {
                Some(v) => v,
                None => continue,
            };
            let Ok(obj) = obj_arc.read() else { continue };
            let name = obj.get_name();
            if name.is_empty() {
                continue;
            }
            let _ = self
                .named_objects
                .register_named_object(name.to_string(), obj.get_id());
        }
    }

    /// Notify the script engine that objects were created or destroyed.
    /// Mirrors C++ ScriptEngine::notifyOfObjectCreationOrDestruction().
    pub fn notify_of_object_creation_or_destruction(&self) {
        // ScriptEngine.cpp:7785-7788 records the frame only. Scanning live
        // objects here both changes cache timing and re-enters initializing
        // objects; createNamedCache belongs to the first script update.
        self.set_frame_object_count_changed(self.owning_logic_frame());
    }
}
