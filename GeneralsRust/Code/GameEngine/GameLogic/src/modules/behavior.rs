// BehaviorModule and related control interfaces
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

// Module interface traits matching C++ interfaces


/// Base interface for all behavior modules (matching C++ BehaviorModuleInterface)
pub(crate) trait BehaviorModuleInterface: Send + Sync + AsAny + Any + 'static {
    /// Get the module name key (used for module lookups by name)
    fn get_module_name_key(&self) -> NameKeyType {
        0
    }
    fn get_deletion_lifetime_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::DeletionLifetimeInterface> {
        None
    }
    /// Called when the object becomes disabled or re-enabled.
    fn on_disabled_edge(&mut self, now_disabled: bool) {
        let _ = now_disabled;
    }
    /// Called when the object is captured by a new owner.
    fn on_capture(
        &mut self,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) {
    }
    fn get_contain(&mut self) -> Option<&mut dyn ContainModuleInterface> {
        None
    }
    fn get_destroy(&mut self) -> Option<&mut dyn DestroyModuleInterface> {
        None
    }
    /// Explicit sleepy-update opt-in for behaviors hosted by the generic
    /// `ActiveBehaviorModule<T>` wrapper.
    ///
    /// C++ picks update dispatch by class inheritance (only classes deriving
    /// `UpdateModule` respond to the cast), which has no Rust equivalent for a
    /// generic container: overriding the container for all `T` would silently
    /// enrol every instantiation. Each instantiation opts in here instead, so
    /// the sleepy-update dispatch set stays identical to the previous
    /// type-test table.
    fn get_sleepy_update_interface(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        None
    }

    /// Initial wake frame for behaviors hosted by the generic
    /// `ActiveBehaviorModule<T>` wrapper. Opt-in for the same reason as
    /// `get_sleepy_update_interface`: only instantiations listed by the
    /// previous `initial_update_wake_frame` type-test chain participate.
    fn behavior_initial_wake_frame(&mut self) -> Option<u32> {
        None
    }

    /// Specialized behavior interfaces
    fn get_parking_place_behavior_interface(
        &mut self,
    ) -> Option<&mut dyn ParkingPlaceBehaviorInterface> {
        None
    }

    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerModuleInterface> {
        None
    }
    fn get_special_power_module_interface_const(&self) -> Option<&dyn SpecialPowerModuleInterface> {
        None
    }
    fn get_spawn_behavior_interface(&mut self) -> Option<&mut dyn SpawnBehaviorInterface> {
        None
    }
}

impl fmt::Debug for dyn BodyModuleInterface + Send + Sync {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BodyModuleInterface")
    }
}

