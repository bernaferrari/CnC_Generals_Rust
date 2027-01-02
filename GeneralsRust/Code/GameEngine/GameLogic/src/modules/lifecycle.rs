// Update/damage/create/die/dock/production interfaces
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Upgrade module interface. Eligibility queries may initialize owned caches;
/// callers lend the same mutable module used to apply an upgrade.
pub(crate) trait UpgradeModuleInterface: Send + Sync {

    /// Notify module that its owning object is being deleted.
    fn on_delete(&mut self, object: &mut Object) {
        let _ = object;
    }

    /// Notify module that its owning object was captured by another player.
    fn on_capture(
        &mut self,
        _object: &mut Object,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) {
    }
}

/// Destroy module interface
pub(crate) trait DestroyModuleInterface: Send + Sync {
    fn on_destroy(&mut self, object_id: ObjectID);
}

pub(crate) use game_engine::common::thing::module::DockUpdateInterface;

/// Update module interface for general updates (matching C++ UpdateModuleInterface).
///
/// The trait is defined in `Common` (`common::thing::update_module`) and
/// re-exported here so the Common `Module` trait can expose the typed
/// `get_update_module_interface()` accessor — the Rust counterpart of the C++
/// `DynamicInterfaceCast(ModuleInterfaceType::UPDATE)` interface query. The
/// `crate::modules::UpdateModuleInterface` path is unchanged for callers.
pub(crate) use game_engine::common::thing::update_module::UpdateModuleInterface;
