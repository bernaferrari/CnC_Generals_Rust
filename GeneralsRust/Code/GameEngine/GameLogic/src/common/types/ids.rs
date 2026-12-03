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

pub(crate) fn geometry_type_from_u32(value: u32) -> EngineGeometryType {
    match value {
        0 => EngineGeometryType::Sphere,
        1 => EngineGeometryType::Cylinder,
        2 => EngineGeometryType::Box,
        _ => EngineGeometryType::Box,
    }
}

/// Original shape state is stored once, using Common's C++ GeometryInfo.
/// Position and angle are observations of the owning Thing, not shape dimensions.
#[derive(Debug, Clone, Copy)]
pub struct GeometryInfo {
    pub position: Coord3D,
    pub angle: Real,
    pub height_above_terrain: Real,
    pub shape: game_engine::common::system::GeometryInfo,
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
    pub fn bounds(&self) -> AABox {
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
    /// Admission of an old bounds adapter into the one canonical shape.
    pub fn set_bounds(&mut self, bounds: AABox) {
        self.shape.set(
            self.shape.geometry_type,
            self.shape.is_small,
            bounds.max.z,
            (bounds.max.x - bounds.min.x) * 0.5,
            (bounds.max.y - bounds.min.y) * 0.5,
        );
    }
    pub fn get_geometry_type(&self) -> EngineGeometryType {
        self.shape.geometry_type
    }
    pub fn set_geometry_type(&mut self, value: EngineGeometryType) {
        self.shape.geometry_type = value;
        self.shape.calc_bounding_stuff();
    }
    pub fn get_is_small(&self) -> bool {
        self.shape.is_small
    }
    pub fn set_is_small(&mut self, value: bool) {
        self.shape.is_small = value;
    }
    pub fn get_bounding_sphere_radius(&self) -> Real {
        self.shape.bounding_sphere_radius
    }
    pub fn get_bounding_circle_radius(&self) -> Real {
        self.shape.bounding_circle_radius
    }
    pub fn get_z_delta_to_center_position(&self) -> Real {
        self.shape.get_z_delta_to_center_position()
    }
    pub fn get_major_radius(&self) -> Real {
        self.shape.width
    }
    pub fn get_minor_radius(&self) -> Real {
        self.shape.depth
    }
    pub fn get_footprint_area(&self) -> Real {
        self.shape.get_footprint_area()
    }
    pub fn get_max_height_above_position(&self) -> Real {
        self.shape.get_max_height_above_position()
    }
    pub fn set_max_height_above_position(&mut self, z: Real) {
        self.shape.set_max_height_above_position(z);
    }
    pub fn get_max_height_below_position(&self) -> Real {
        self.shape.get_max_height_below_position()
    }
    pub fn get_center_position(&self, pos: &Coord3D) -> Coord3D {
        Coord3D::new(
            pos.x,
            pos.y,
            pos.z + self.shape.get_z_delta_to_center_position(),
        )
    }
    pub fn calc_pitches(
        &self,
        this_pos: &Coord3D,
        that: &GeometryInfo,
        that_pos: &Coord3D,
    ) -> (Real, Real) {
        generals_sim::weapon::calc_target_pitches(
            generals_sim::weapon::WeaponPitchPoint::new(this_pos.x, this_pos.y, this_pos.z),
            self.shape.get_z_delta_to_center_position(),
            generals_sim::weapon::WeaponPitchPoint::new(that_pos.x, that_pos.y, that_pos.z),
            that.get_max_height_above_position(),
            that.get_max_height_below_position(),
        )
    }
    pub fn tweak_extents(&mut self, kind: GeometryExtentModType, amount: Real) {
        match kind {
            GeometryExtentModType::Major => self.shape.width += amount,
            GeometryExtentModType::Minor => self.shape.depth += amount,
            GeometryExtentModType::Height => self.shape.height += amount,
            GeometryExtentModType::Type => {
                self.shape.geometry_type = match self.shape.geometry_type {
                    EngineGeometryType::Sphere => EngineGeometryType::Cylinder,
                    EngineGeometryType::Cylinder => EngineGeometryType::Box,
                    EngineGeometryType::Box => EngineGeometryType::Sphere,
                }
            }
        }
        self.shape.calc_bounding_stuff();
        self.shape.is_small = false;
    }
    pub fn get_descriptive_string(&self) -> String {
        format!(
            "{}/{}({} {} {})",
            geometry_type_to_u32(self.shape.geometry_type),
            self.shape.is_small as u32,
            self.shape.width,
            self.shape.depth,
            self.shape.get_max_height_above_position()
        )
    }
}
