// Object status, special-power, and disabled masks
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

pub use generals_sim::object::ObjectStatusMaskType;

/// Disabled mask (matching C++ DisabledMaskType).
///
/// Definition and inherent helpers hoisted into `Common`
/// (`common::thing::update_module`) and re-exported here so the Common
/// `Module` trait can expose the typed `get_update_module_interface()`
/// accessor. Path kept stable for the existing call sites.
pub use game_engine::common::thing::update_module::DisabledMaskType;

/// Type alias for backward compatibility with C++ naming
pub type DisabledMask = DisabledMaskType;

/// ID type for ThingTemplates
pub type ThingTemplateId = u32;

/// ID type for UpgradeTemplates
pub type UpgradeTemplateId = u32;

/// Production ID for tracking unit construction
pub type ProductionID = u32;

/// Invalid production ID constant
pub const PRODUCTIONID_INVALID: ProductionID = 0;
