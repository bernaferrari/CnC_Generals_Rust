// Object status, special-power, and disabled masks
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

pub(crate) use generals_sim::object::ObjectStatusMaskType;

/// Disabled mask (matching C++ DisabledMaskType).
///
/// Definition and inherent helpers hoisted into `Common`
/// (`common::thing::update_module`) and re-exported here so the Common
/// `Module` trait can expose the typed `get_update_module_interface()`
/// accessor. Path kept stable for the existing call sites.
pub(crate) use game_engine::common::thing::update_module::DisabledMaskType;

