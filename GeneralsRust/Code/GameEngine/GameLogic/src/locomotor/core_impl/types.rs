const LOCO_BIGNUM: Real = 99999.0;
const LOCO_DEFAULT_SPEED_LIMIT_Z: Real = 999999.0;

pub(crate) type LocomotorSurfaceTypeMask = u32;

pub(crate) use generals_sim::object::locomotor_definition::LocomotorAppearance;
pub(crate) use generals_sim::object::locomotor_definition::LocomotorBehaviorZ;
pub(crate) use generals_sim::object::BodyDamageType;
pub(crate) use generals_sim::pathfinding::SURFACE_AIR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocomotorPriority {
    Back = 0,
    Middle = 1,
    Front = 2,
}
