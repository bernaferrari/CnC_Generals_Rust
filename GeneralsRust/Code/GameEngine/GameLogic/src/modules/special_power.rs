// Special power, stealth, and countermeasure interfaces
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Special Power module interface (matching C++ SpecialPowerModuleInterface)
pub(crate) trait SpecialPowerModuleInterface: Send + Sync {
    /// Get the frame when this power will be ready
    fn get_ready_frame(&self) -> u32;

    /// Check if the power is ready to fire
    fn is_ready(&self) -> bool;
    /// Get the special power template associated with this module
    fn get_special_power_template(&self) -> Option<Arc<dyn std::any::Any>>;

    /// Whether this power can only be triggered by scripts.
    ///
    /// C++ exposes this on `SpecialPowerModuleInterface` and shortcut-power
    /// roster scans use it to reject script-only modules before considering
    /// readiness. Powers that do not carry module data default to false.
    fn is_script_only(&self) -> bool {
        false
    }

    /// Get the special power template as a concrete type when possible.
    fn get_special_power_template_full(&self) -> Option<Arc<SpecialPowerTemplate>> {
        None
    }

    /// Force a ready frame (used by script-fired special powers).
    fn set_ready_frame(&mut self, _frame: u32) {}

    // New methods from special_power_module.rs for full functionality
    fn get_power_name(&self) -> String;
    fn pause_countdown(&mut self, pause: bool);

    fn on_special_power_creation(&mut self) {
        let _ = self.get_ready_frame();
    }
}

