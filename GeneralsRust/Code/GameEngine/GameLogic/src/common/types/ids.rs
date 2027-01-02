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
pub(crate) fn geometry_type_to_u32(geometry_type: EngineGeometryType) -> u32 {
    match geometry_type {
        EngineGeometryType::Sphere => 0,
        EngineGeometryType::Cylinder => 1,
        EngineGeometryType::Box => 2,
    }
}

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
    pub(crate) fn bounds(&self) -> AABox {
        AABox {
            min: Coord3D::new(
                -self.shape.width,
                -self.shape.depth,
                -self.shape.get_max_height_below_position(),
            ),
            max: Coord3D::new(
                self.shape.width,
                self.shape.depth,
                self.shape.get_max_height_above_position(),
            ),
        }
    }
    pub(crate) fn get_geometry_type(&self) -> EngineGeometryType {
        self.shape.geometry_type
    }
    pub(crate) fn get_is_small(&self) -> bool {
        self.shape.is_small
    }
    pub(crate) fn get_bounding_sphere_radius(&self) -> Real {
        self.shape.bounding_sphere_radius
    }
    pub(crate) fn get_bounding_circle_radius(&self) -> Real {
        self.shape.bounding_circle_radius
    }
    pub(crate) fn get_major_radius(&self) -> Real {
        self.shape.width
    }
    pub(crate) fn get_minor_radius(&self) -> Real {
        self.shape.depth
    }
    pub(crate) fn get_max_height_above_position(&self) -> Real {
        self.shape.get_max_height_above_position()
    }
    pub(crate) fn get_max_height_below_position(&self) -> Real {
        self.shape.get_max_height_below_position()
    }
}
