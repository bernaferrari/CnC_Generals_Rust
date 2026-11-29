// Explicit player-roster adapter for team-prototype Xfer owner resolution.
//
// The snapshot block binds one receiving world's PlayerList when it is
// registered. Sim-owned fallback rules query this narrow port instead of the
// process-active compatibility PlayerList.

pub(crate) struct TeamXferPlayerListHost {
    players: Arc<RwLock<crate::player::PlayerList>>,
    common: Arc<game_engine::common::common_services::CommonServices>,
}

impl TeamXferPlayerListHost {
    pub(crate) fn new(
        players: Arc<RwLock<crate::player::PlayerList>>,
        common: Arc<game_engine::common::common_services::CommonServices>,
    ) -> Self {
        Self { players, common }
    }

    fn index_of(player: &Arc<RwLock<crate::player::Player>>) -> Option<Int> {
        player
            .read()
            .ok()
            .map(|player| player.get_player_index())
    }
}

impl TeamOwnerXferHost for TeamXferPlayerListHost {
    fn player_index_for_name(&mut self, player_name: &str) -> Option<Int> {
        let name_key = self
            .common
            .name_key_namespace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .name_to_key(player_name);
        let player = self
            .players
            .read()
            .ok()?
            .find_player_by_name_key(name_key)?;
        Self::index_of(&player)
    }

    fn neutral_player_index(&mut self) -> Option<Int> {
        let player = self.players.read().ok()?.get_neutral_player()?;
        Self::index_of(&player)
    }

    fn player_name_for_index(&mut self, player_index: Int) -> Option<String> {
        let player = {
            let players = self.players.read().ok()?;
            players.get_player(player_index).cloned()?
        };
        let name_key = player.read().ok()?.get_player_name_key();
        self.common
            .name_key_namespace
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .key_to_name(name_key)
    }
}
