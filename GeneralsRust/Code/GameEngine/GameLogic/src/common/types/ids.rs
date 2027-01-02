//
// TeamId, PlayerId, GeometryExtentModType, AABox, Money/HealthPoints/Angle/
// Distance, and Percentage moved to `generals_game_domain::primitives` under
// hq-z1ahpj.1 (re-exported via `pub use` in `primitives.rs`). Only the
// engine-coupled geometry items remain here.

// Geometry and positioning

/// Original shape state is stored once, using Common's C++ GeometryInfo.
/// Position and angle are observations of the owning Thing, not shape dimensions.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GeometryInfo {
}

impl Default for GeometryInfo {
    fn default() -> Self {
        Self {
        }
    }
}
