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

    /// Execute the standalone frame with the legacy facades available to its
    /// callbacks. The native host lends its own program driver directly.
    pub fn update_with_driver(
        &self,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()> {
        self.with_active(|| {
            self.with_script_program(context, driver, |runtime, frame, program| {
                runtime.advance_frame(frame, program)
            })
        })
    }

    /// Original first-UPDATE cache phase, shared with explicit receiving startup
    /// fixtures. No timers, team state or script actions advance in this phase.
    pub fn initialize_named_cache_on_first_update(&self, driver: &mut dyn ScriptExecutionDriver) {
        let first_update = self.runtime.frame_mut().take_first_update();
        if first_update {
            generals_sim::scripting::receiving_program::initialize_named_cache(driver, || {
                self.create_named_cache();
            });
        }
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
