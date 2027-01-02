// Team/player IDs, money, health, and percentage helpers
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.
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
    pub(crate) position: Coord3D,
    pub(crate) angle: Real,
    pub(crate) height_above_terrain: Real,
    pub(crate) shape: game_engine::common::system::GeometryInfo,
}

impl Default for GeometryInfo {
    fn default() -> Self {
        Self {
            position: Coord3D::origin(),
            angle: 0.0,
            height_above_terrain: 0.0,
            shape: game_engine::common::system::GeometryInfo::new(
                EngineGeometryType::Box,
                false,
                0.0,
                0.0,
                0.0,
            ),
        }
    }
}

impl GeometryInfo {
}
