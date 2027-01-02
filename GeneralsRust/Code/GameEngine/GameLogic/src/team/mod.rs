//! Team system - Complete Rust conversion of C++ Team class
//!
//! Teams manage groups of objects that work together, handle ownership,
//! relationships, and provide team-level functionality. This includes both
//! individual Team instances and TeamPrototypes for creating new teams.
//!
//! Split into focused submodules by team concern.

use crate::common::*;
use crate::player::{PLAYER_INDEX_INVALID, player_list};
use generals_sim::scripting::program::Script;
use crate::waypoint::WaypointId;
use std::any::Any;
use std::collections::HashMap;
use std::ops::DerefMut;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{
    Arc, LockResult, Mutex, MutexGuard, RwLock,
};

include!("team_struct.rs");
include!("team_identity.rs");
include!("team_state.rs");
mod state_owned;
use generals_sim::scripting::team_scripts::{TeamScriptHooks, TeamScriptState};
use generals_sim::team_catalog::{TeamCatalogHost, TeamIdAllocator, TeamPrototypeCatalog};
use generals_sim::team_instance::TeamInstanceRoster;
pub use generals_sim::team::*;
pub(crate) use generals_sim::scripting::team_scripts::TeamStateObservation;
pub(crate) use generals_sim::scripting::team_scripts::TeamStateStep;
include!("team_members.rs");
include!("team_actions.rs");
include!("catalog_host.rs");
include!("factory.rs");
include!("factory_access.rs");
mod roster_restore;
