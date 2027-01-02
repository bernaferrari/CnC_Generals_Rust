//! Main per-world `AI` subsystem coordinator.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AI.cpp` (`TheAI`).

use std::sync::{Arc, RwLock};


use super::config::AiData;
use super::{AiGroup, FormationId, NO_FORMATION_ID, Pathfinder};






