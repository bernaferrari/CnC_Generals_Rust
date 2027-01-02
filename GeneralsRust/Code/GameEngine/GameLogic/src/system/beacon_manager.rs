//! Beacon Manager facade.
//!
//! The manager implementation now lives in `generals-sim`; this module keeps
//! the original import surface plus the per-instance singleton accessor and
//! convenience helpers bound to it.

pub use generals_sim::beacon::*;

