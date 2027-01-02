// AIUpdateInterfaceExt and specialized AI helpers
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Extension trait for Arc<Mutex<dyn AIUpdateInterface>> to provide convenient methods
pub(crate) trait AIUpdateInterfaceExt {
    fn ai_idle(&self, cmd_source: CommandSourceType);
}

impl AIUpdateInterfaceExt for Arc<Mutex<dyn AIUpdateInterface>> {







    fn ai_idle(&self, cmd_source: CommandSourceType) {
        if let Ok(mut guard) = self.try_lock() {
            let params =
                crate::ai::AiCommandParams::new(crate::ai::AiCommandType::Idle, cmd_source);
            let _ = guard.execute_command(&params);
        }
    }






















































}
