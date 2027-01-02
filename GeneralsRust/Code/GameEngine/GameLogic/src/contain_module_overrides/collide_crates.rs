//! Collide and crate-collide module factories/wrappers.
//! Split from `contain_module_overrides.rs`. Factory names stay identical.

use super::*;

pub(crate) use generals_sim::crate_pickup::CrateCollideDataAdapter;

/// Keep strict admission data in the same adapter consumed by the real
/// registered crate module constructors. No module instance is constructed.
pub(super) fn adapted_crate_data<T>(data: T) -> Box<dyn ModuleData>
where
    T: Clone + Send + Sync + std::fmt::Debug + 'static,
{
    Box::new(CrateCollideDataAdapter::new(data))
}

