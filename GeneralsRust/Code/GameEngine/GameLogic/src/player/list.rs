use super::*;

/// Per-world player roster lives on [`crate::system::engine_stores::WorldServices`].
/// Player list management (matching C++ PlayerList functionality)
#[derive(Debug)]
pub struct PlayerList {
    // C++ PlayerList.cpp:43-47 fixes identity to m_players[index]. Player's
    // index is constructor-only, so admission is the only time it is read.
    players: [Option<Arc<RwLock<Player>>>; MAX_PLAYER_COUNT],
    pub(super) local_player_index: PlayerIndex,
    /// C++ `GameLogic::m_rankLevelLimit` for the world owning this roster.
    /// Held beside the Players so every rank/skill mutation reads the cap
    /// from the same owner that lent it the Player; never mirrored elsewhere.
    rank_level_limit: Int,
}

pub(crate) use generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT;

impl PlayerList {
    pub fn new() -> Self {
        Self {
            players: std::array::from_fn(|_| None),
            local_player_index: PLAYER_INDEX_INVALID,
            rank_level_limit: DEFAULT_RANK_LEVEL_LIMIT,
        }
    }

    pub fn add_player(&mut self, player: Arc<RwLock<Player>>) {
        let index = match player.read() {
            Ok(player) => player.get_player_index(),
            Err(_) => {
                log::warn!("PlayerList rejected a player with a poisoned lock");
                return;
            }
        };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let Some(slot) = self.players.get_mut(index) else {
            return;
        };
        // C++ has one Player per fixed index. Keep the admitted identity on
        // duplicate insertion, matching the old lookup's first-match result.
        if slot.is_none() {
            *slot = Some(player);
        }
    }

    pub fn get_player(&self, index: PlayerIndex) -> Option<&Arc<RwLock<Player>>> {
        // C++ PlayerList::getNthPlayer (PlayerList.cpp:66-75): indexing never
        // reads Player state, including while that Player is already borrowed.
        self.players.get(usize::try_from(index).ok()?)?.as_ref()
    }

    pub(crate) fn get_player_count(&self) -> usize {
        self.iter().count()
    }

    pub fn set_local_player_index(&mut self, index: PlayerIndex) {
        self.local_player_index = index;
        // C++ MessageStream.cpp:38: new GameMessages are stamped with
        // ThePlayerList->getLocalPlayer()->getPlayerIndex(); publish the local
        // index to the Common message constructor.
        game_engine::common::message_stream::set_message_local_player_index(index);
    }

    /// MessageStream.cpp:38 stamps outgoing messages on the application
    /// channel that owns this roster, even while a different game is active.
    pub(crate) fn select_local_player_in(
        &mut self,
        index: PlayerIndex,
        application: &game_engine::common::common_services::ApplicationChannels,
    ) {
        self.local_player_index = index;
        application
            .message_local_player_index
            .store(index, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn get_local_player_index(&self) -> PlayerIndex {
        self.local_player_index
    }

    pub fn get_local_player(&self) -> Option<&Arc<RwLock<Player>>> {
        if self.local_player_index != PLAYER_INDEX_INVALID {
            self.get_player(self.local_player_index)
        } else {
            None
        }
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = &Arc<RwLock<Player>>> {
        // C++ PlayerList walks m_players in index order, independent of the
        // order Rust's sparse compatibility roster admitted the players.
        self.players.iter().filter_map(Option::as_ref)
    }

    pub(crate) fn get_neutral_player(&self) -> Option<Arc<RwLock<Player>>> {
        self.iter().find_map(|player| {
            let guard = player.read().ok()?;
            if guard.get_player_type() == PlayerType::Neutral {
                Some(Arc::clone(player))
            } else {
                None
            }
        })
    }

    /// Find a player by name key (from player name)
    /// Matches C++ PlayerList::findPlayerWithNameKey()
    pub fn find_player_by_name(&self, name: &str) -> Option<Arc<RwLock<Player>>> {
        self.find_player_by_name_key(NameKeyGenerator::name_to_key(name))
    }

    pub(crate) fn find_player_by_name_key(&self, key: NameKeyType) -> Option<Arc<RwLock<Player>>> {
        self.iter().find_map(|player| {
            let guard = player.read().ok()?;
            if guard.get_player_name_key() == key {
                Some(Arc::clone(player))
            } else {
                None
            }
        })
    }
}

impl Default for PlayerList {
    fn default() -> Self {
        Self::new()
    }
}

// Provide PlayerManager operations directly on PlayerList for systems that hold the list lock.

/// Global access to player list (matching C++ ThePlayerList)
pub fn player_list() -> std::sync::Arc<RwLock<PlayerList>> {
    std::sync::Arc::clone(crate::system::engine_stores::active_services().players())
}

/// PlayerList when a world/core is published; None if unbound on this thread.
pub(crate) fn try_player_list() -> Option<std::sync::Arc<RwLock<PlayerList>>> {
    crate::system::engine_stores::try_active_services()
        .map(|services| std::sync::Arc::clone(services.players()))
}

/// Convenience alias for C++ compatibility
pub use player_list as ThePlayerList;

/// Address accepted by [`with_player`] / [`with_player_mut`]: either a player
/// index into the shared list or an already-resolved player handle.
pub(crate) trait PlayerLookup {
    fn resolve_player(self) -> Option<Arc<RwLock<Player>>>;
}

impl PlayerLookup for Int {
    fn resolve_player(self) -> Option<Arc<RwLock<Player>>> {
        let __player_list_arc = player_list();
        let list = __player_list_arc.read().ok()?;
        list.get_player(self).cloned()
    }
}

impl PlayerLookup for Arc<RwLock<Player>> {
    fn resolve_player(self) -> Option<Arc<RwLock<Player>>> {
        Some(self)
    }
}

/// Run `f` with shared access to the addressed player.
///
/// Returns `None` when the player does not exist or its lock is poisoned.
pub(crate) fn with_player<R>(player: impl PlayerLookup, f: impl FnOnce(&Player) -> R) -> Option<R> {
    let player = player.resolve_player()?;
    let guard = player.read().ok()?;
    Some(f(&guard))
}

impl Player {
}
