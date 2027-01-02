// Body/behavior/experience/stealth/flammable extensions
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Extension trait for Arc<Mutex<dyn BodyModuleInterface>> to provide convenient methods
pub(crate) trait BodyModuleInterfaceExt {
    fn get_max_health(&self) -> f32;
    fn get_health(&self) -> f32;
}

impl BodyModuleInterfaceExt for Arc<Mutex<dyn BodyModuleInterface>> {

    fn get_max_health(&self) -> f32 {
        if let Ok(guard) = self.try_lock() {
            guard.get_max_health()
        } else {
            0.0
        }
    }



    fn get_health(&self) -> f32 {
        if let Ok(guard) = self.try_lock() {
            guard.get_health()
        } else {
            0.0
        }
    }




}

