// Regions, waypoints, body/bridge, and map scale
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.
//
// TeamMemberList, WaypointID/INVALID_WAYPOINT_ID, IRegion2D, Region3D, and
// LocomotorSurfaceTypeMask moved to `generals_game_domain::primitives` under
// hq-z1ahpj.1 (re-exported via `pub use` in `primitives.rs`). Only the
// sim-owned re-exports remain here — generals_game_domain sits below
// generals_sim in the dep graph, so these cannot live there.

pub use generals_sim::object::BodyDamageType;

pub use generals_sim::terrain::{BRIDGE_MAX_TOWERS, BridgeTowerType, Region2D};

/// Map dimensions and scaling constants (matching C++ definitions)
pub use generals_sim::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR};
