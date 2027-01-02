// PhysicsBehavior interface and canonical-state access extension
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Physics behavior interface (matching C++ PhysicsBehavior)
pub(crate) trait PhysicsBehavior: Send + Sync + std::fmt::Debug {
    /// Get current velocity
    fn get_velocity(&self) -> Vec3D;

    /// Get current turning rate
    fn get_turning(&self) -> Real {
        // Default implementation - return zero
        0.0
    }

    /// C++ `PhysicsBehavior::isMotive`: motive force still inside its expiry frame.
    fn is_motive(&self) -> bool {
        false
    }

    /// C++ `getAcceleration` returns last frame's acceleration (`m_prevAccel`).
    fn get_acceleration(&self) -> crate::common::Coord3D {
        crate::common::Coord3D::ZERO
    }
}

