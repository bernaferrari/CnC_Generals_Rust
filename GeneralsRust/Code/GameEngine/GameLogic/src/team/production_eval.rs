// Legacy host adapter for simulation-owned team production conditions.
//
// The behavior is the original C++ service boundary, but the adapter is a
// small explicit seam: sim code receives it instead of resolving script and
// player services itself.


/// Legacy script-engine loader surface for simulation-owned generic script leases.
pub(crate) trait TeamPrototypeGenericRuntimeExt {

    fn take_or_load_generic_script_runtime_checked(
        &self,
        index: usize,
        script_engine: &crate::scripting::engine::ScriptEngineHandle,
    ) -> Result<Option<GenericScriptRuntimeLease>, GenericScriptRuntimeBusy>;
}

impl TeamPrototypeGenericRuntimeExt for TeamPrototype {

    fn take_or_load_generic_script_runtime_checked(
        &self,
        index: usize,
        script_engine: &crate::scripting::engine::ScriptEngineHandle,
    ) -> Result<Option<GenericScriptRuntimeLease>, GenericScriptRuntimeBusy> {
        let Some(script_name) = self.get_generic_script(index).map(ToString::to_string) else {
            return Ok(None);
        };
        if script_name.is_empty() {
            return Ok(None);
        }
        self.take_generic_script_runtime_with_loader(index, || {
            script_engine.read().ok().and_then(|engine_guard| {
                engine_guard
                    .as_ref()
                    .and_then(|engine| engine.find_script_duplicate_by_name(&script_name))
            })
        })
    }
}
