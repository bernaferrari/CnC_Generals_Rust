//! Retail assets and static map projection shared by the Three.js host and
//! Generals Defense. Live skirmish orders and the simulation loop stay in the binary.
pub mod assets;
mod world;

pub use generals_three_transport::wire;
pub use world::build_wire_world;
