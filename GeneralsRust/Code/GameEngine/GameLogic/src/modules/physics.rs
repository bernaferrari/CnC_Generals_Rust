// PhysicsBehavior interface and canonical-state access extension
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Physics behavior interface (matching C++ PhysicsBehavior)
pub(crate) trait PhysicsBehavior: Send + Sync + std::fmt::Debug {
}

