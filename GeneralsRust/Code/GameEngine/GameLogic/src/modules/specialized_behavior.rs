// SlowDeath/Spawn/Horde/Exit and module constants
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Spawn behavior interface
pub(crate) trait SpawnBehaviorInterface: Send + Sync {
    /// C++ `SpawnBehaviorInterface::orderSlavesDisabledUntil`.
    fn order_slaves_disabled_until(
        &mut self,
        _disabled_type: DisabledType,
        _frame: UnsignedInt,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    /// Order slaves to clear the specified disabled type
    fn order_slaves_to_clear_disabled(
        &mut self,
        _disabled_type: DisabledType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}


pub(crate) use game_engine::common::thing::module::RailedTransportDockUpdateInterface;

/// Disabled type enumeration (re-exported from common::types)
pub(crate) use crate::common::types::DisabledType;


// Module constants - using enum variants

// Disabled types

// Door constants
