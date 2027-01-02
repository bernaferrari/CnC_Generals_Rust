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

pub(crate) use generals_sim::object::BodyDamageType;


pub(crate) use generals_sim::terrain::MAP_XY_FACTOR;
