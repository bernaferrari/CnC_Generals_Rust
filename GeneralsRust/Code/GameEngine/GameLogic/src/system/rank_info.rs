//! Direct translation of the legacy `RankInfo` subsystem.
//!
//! The original C++ implementation relied on the engine's override-aware
//! memory pools and INI parsing helpers.  Those systems are not yet available
//! in the Rust port, so this module focuses on faithfully modelling the data
//! structures and public API while providing lightweight override handling.

use crate::common::UnicodeString;
use game_engine::common::rts::ScienceType;
use game_engine::common::system::subsystem_interface::{ SubsystemState,
};

/// Handle to a world's projected rank store or a standalone fixture store.
#[derive(Clone)]
pub(crate) enum RankStoreHandle {
    Projected(
        game_engine::common::owned_lock::ProjectedRwLock<
            crate::system::engine_stores::WorldDefStores,
            RankInfoStore,
        >,
    ),
    Standalone(std::sync::Arc<parking_lot::RwLock<RankInfoStore>>),
}

impl Default for RankStoreHandle {
    fn default() -> Self {
        Self::Standalone(std::sync::Arc::new(parking_lot::RwLock::new(
            RankInfoStore::default(),
        )))
    }
}

/// Read guard over a [`RankStoreHandle`].
pub(crate) enum RankStoreReadGuard<'a> {
    Projected(parking_lot::MappedRwLockReadGuard<'a, RankInfoStore>),
    Standalone(parking_lot::RwLockReadGuard<'a, RankInfoStore>),
}

impl std::ops::Deref for RankStoreReadGuard<'_> {
    type Target = RankInfoStore;

    #[inline]
    fn deref(&self) -> &RankInfoStore {
        match self {
            Self::Projected(guard) => guard,
            Self::Standalone(guard) => guard,
        }
    }
}

impl RankStoreHandle {
    pub(crate) fn read(&self) -> RankStoreReadGuard<'_> {
        match self {
            Self::Projected(lock) => RankStoreReadGuard::Projected(lock.read()),
            Self::Standalone(lock) => RankStoreReadGuard::Standalone(lock.read()),
        }
    }

    fn write_with(&self, f: impl FnOnce(&mut RankInfoStore)) {
        match self {
            Self::Projected(lock) => {
                let mut guard = lock.write();
                f(&mut guard);
            }
            Self::Standalone(lock) => {
                let mut guard = lock.write();
                f(&mut guard);
            }
        }
    }
}

/// One world's rank catalog (C++ `TheRankInfoStore`): the world's authored
/// `Rank.ini` rows plus the GameLogic view derived from them. A Player holds
/// the catalog of the world that created it, so rank math never resolves a
/// catalog through whichever world is published on the current thread.
#[derive(Clone, Default)]
pub(crate) struct RankCatalog {
    authored: std::sync::Arc<parking_lot::RwLock<game_engine::common::ini_stores::GameplayIniDefs>>,
    store: RankStoreHandle,
}

impl std::fmt::Debug for RankCatalog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RankCatalog")
            .field("authored_levels", &self.authored.read().rank.get_rank_level_count())
            .finish()
    }
}

impl RankCatalog {
    /// The catalog owned by `world`.
    pub(crate) fn for_world(world: &crate::system::engine_stores::WorldServices) -> Self {
        Self {
            authored: std::sync::Arc::clone(&world.common().ini.gameplay_defs),
            store: RankStoreHandle::Projected(world.rank_info_store()),
        }
    }

    /// The rank rows, refreshed from this world's authored `Rank.ini`.
    pub(crate) fn store(&self) -> RankStoreHandle {
        sync_rank_store(&self.authored.read().rank, &self.store);
        self.store.clone()
    }
}

/// Synchronize the receiving world's effective INI rank definitions.
pub(crate) fn rank_info_store_for_world(
    world: &crate::system::engine_stores::WorldServices,
) -> RankStoreHandle {
    RankCatalog::for_world(world).store()
}

fn sync_rank_store(
    common: &game_engine::common::ini::ini_rank::RankInfoStore,
    store: &RankStoreHandle,
) {
    if common.is_empty() {
        return;
    }
    store.write_with(|dest| {
        dest.clear();
        let count = common.get_rank_level_count();
        for level in 1..=count {
            let Some(src) = common.get_rank_info(level) else {
                continue;
            };
            let definition = RankDefinition {
                rank: level as usize,
                rank_name: src.rank_name.clone(),
                skill_points_needed: src.skill_points_needed,
                science_purchase_points_granted: src.science_purchase_points_granted as i32,
                sciences_granted: src.sciences_granted.clone(),
                mode: RankDefinitionMode::Create,
            };
            let _ = dest.apply_rank_definition(definition);
        }
    });
}

/// Rank descriptor exported by the subsystem.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RankInfo {
    pub(crate) rank_name: UnicodeString,
    pub(crate) skill_points_needed: i32,
    pub(crate) science_purchase_points_granted: i32,
    pub(crate) sciences_granted: Vec<ScienceType>,
    is_override: bool,
    next_override: Option<Box<RankInfo>>,
}

impl RankInfo {
    /// Construct a rank descriptor using the legacy defaults.
    pub(crate) fn new() -> Self {
        Self {
            rank_name: UnicodeString::new(),
            skill_points_needed: 0,
            science_purchase_points_granted: 0,
            sciences_granted: Vec::new(),
            is_override: false,
            next_override: None,
        }
    }

    pub(crate) fn mark_as_override(&mut self) {
        self.is_override = true;
    }

    pub(crate) fn get_final_override(&self) -> &RankInfo {
        match &self.next_override {
            Some(next) => next.get_final_override(),
            None => self,
        }
    }

    fn get_final_override_mut(&mut self) -> &mut RankInfo {
        match self.next_override {
            Some(ref mut next) => next.get_final_override_mut(),
            None => self,
        }
    }
}

impl Default for RankInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// Load-mode flag indicating whether the incoming definition is a new entry or an override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RankDefinitionMode {
    /// Create a brand new rank (load type `INI_LOAD_NORMAL` in the original code).
    Create,
    /// Override an existing rank definition (`INI_LOAD_CREATE_OVERRIDES`).
    Override,
}

/// Data produced by INI parsing for a single rank definition.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RankDefinition {
    pub(crate) rank: usize,
    pub(crate) rank_name: UnicodeString,
    pub(crate) skill_points_needed: i32,
    pub(crate) science_purchase_points_granted: i32,
    pub(crate) sciences_granted: Vec<ScienceType>,
    pub(crate) mode: RankDefinitionMode,
}

impl RankDefinition {
}

/// Rank subsystem responsible for storing all defined ranks.
#[derive(Debug)]
pub struct RankInfoStore {
    rank_infos: Vec<RankInfo>,
    state: SubsystemState,
}

impl RankInfoStore {
    /// Create a fresh store with no ranks defined.
    pub(crate) fn new() -> Self {
        Self {
            rank_infos: Vec::new(),
            state: SubsystemState::Uninitialized,
        }
    }

    /// Reset the store, removing any overrides and definitions.
    pub(crate) fn clear(&mut self) {
        self.rank_infos.clear();
    }

    pub(crate) fn get_rank_info(&self, level: usize) -> Option<&RankInfo> {
        if level == 0 {
            return None;
        }
        self.rank_infos
            .get(level - 1)
            .map(RankInfo::get_final_override)
    }

    /// Apply a rank definition generated from INI parsing.
    ///
    /// This mirrors `RankInfoStore::friend_parseRankDefinition` from the C++ sources,
    /// enforcing the same monotonic creation rule and update semantics.
    pub(crate) fn apply_rank_definition(&mut self, definition: RankDefinition) -> Result<(), String> {
        match definition.mode {
            RankDefinitionMode::Create => self.apply_new_rank(definition),
            RankDefinitionMode::Override => self.apply_override(definition),
        }
    }

    fn apply_new_rank(&mut self, definition: RankDefinition) -> Result<(), String> {
        if definition.rank != self.rank_infos.len() + 1 {
            return Err(format!(
                "Ranks must increase monotonically: expected next rank {}, received {}",
                self.rank_infos.len() + 1,
                definition.rank
            ));
        }

        let mut info = RankInfo {
            rank_name: definition.rank_name,
            skill_points_needed: definition.skill_points_needed,
            science_purchase_points_granted: definition.science_purchase_points_granted,
            sciences_granted: definition.sciences_granted,
            is_override: false,
            next_override: None,
        };
        info.is_override = false;
        self.rank_infos.push(info);
        Ok(())
    }

    fn apply_override(&mut self, definition: RankDefinition) -> Result<(), String> {
        if definition.rank == 0 || definition.rank > self.rank_infos.len() {
            return Err(format!(
                "Rank {} not found when applying override",
                definition.rank
            ));
        }

        let index = definition.rank - 1;
        let mut stacked = self.rank_infos[index].get_final_override().clone();
        stacked.next_override = None;
        stacked.rank_name = definition.rank_name;
        stacked.skill_points_needed = definition.skill_points_needed;
        stacked.science_purchase_points_granted = definition.science_purchase_points_granted;
        stacked.sciences_granted = definition.sciences_granted;
        stacked.mark_as_override();
        self.rank_infos[index]
            .get_final_override_mut()
            .next_override = Some(Box::new(stacked));
        Ok(())
    }
}

impl Default for RankInfoStore {
    fn default() -> Self {
        Self::new()
    }
}

