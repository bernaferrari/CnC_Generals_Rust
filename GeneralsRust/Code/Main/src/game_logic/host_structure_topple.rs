//! Main bindings for StructureToppleUpdate authoring, and weapon lookup.

#[path = "host_structure_topple/definition.rs"]
pub(crate) mod definition;
#[path = "host_structure_topple/pose.rs"]
pub(crate) mod pose;

use generals_sim::structure_topple::StructureToppleEffects;
pub use generals_sim::structure_topple::{
    STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME, StructureToppleCrushSample, StructureToppleFxEvent,
    StructureToppleRuntime as HostStructureToppleData,
    StructureToppleState as HostStructureToppleState, TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE,
    TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS,
};

