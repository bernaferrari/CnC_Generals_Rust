//! Main per-world `AI` subsystem coordinator.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AI.cpp` (`TheAI`).

use std::sync::{Arc, RwLock};


use super::config::AiData;
use super::{AiGroup, FormationId, NO_FORMATION_ID, Pathfinder};

/// Matches C++ AI.cpp TheAI singleton
#[derive(Debug)]
pub(crate) struct AI {
    pathfinder: Option<Arc<RwLock<Pathfinder>>>,
    group_list: Vec<Arc<RwLock<AiGroup>>>,
    /// C++ `AI::aiData` — plain owned member state, exactly like the C++
    /// original: written only by `init()` (AIData.ini parse) and by explicit
    /// `&mut self` maintenance, read freely through the AI's shared lock.
    pub(super) ai_data: AiData,
    next_group_id: u32,
    next_formation_id: FormationId,
}

impl AI {
    /// Constructor - matches C++ AI::AI() at AI.cpp:286
    pub(crate) fn new() -> Self {
        let pathfinder = Arc::new(RwLock::new(Pathfinder::new(0, 0)));
        Self {
            pathfinder: Some(pathfinder),
            group_list: Vec::new(),
            ai_data: AiData::default(),
            next_group_id: 0,
            next_formation_id: NO_FORMATION_ID,
        }
    }

    pub(crate) fn pathfinder(&self) -> Option<Arc<RwLock<Pathfinder>>> {
        self.pathfinder.clone()
    }

    pub(crate) fn get_ai_data(&self) -> &AiData {
        &self.ai_data
    }

    pub(crate) fn find_group(&self, id: u32) -> Option<Arc<RwLock<AiGroup>>> {
        self.group_list
            .iter()
            .find(|g| g.read().is_ok_and(|group| group.get_id() == id))
            .cloned()
    }
}

impl Default for AI {
    fn default() -> Self {
        Self::new()
    }
}
