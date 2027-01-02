//! Legacy `CaveSystem` port.
//!
//! Tracks tunnel network indices and provides shared contain lists for cave
//! entrances. Mirrors the C++ vector/index semantics so cave indices remain
//! stable across save/load and gameplay logic.

use crate::tunnel_tracker::TunnelTracker;
use std::sync::{Arc, RwLock};

// C++ `TheCaveSystem` is one subsystem per GameEngine/GameLogic. In Rust the
// physical CaveSystem is a plain field of each driving GameLogic; callers
// receive explicit borrows at construction, script, death/delete, and snapshot
// boundaries. There is deliberately no published-world accessor.

