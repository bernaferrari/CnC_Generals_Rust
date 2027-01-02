// Exact-world object/player/state operations used by the GameClient
// meta-event translator. This surface deliberately does not consult the
// process-active world; callers either pass the receiving world or get an
// inert ownerless result.

/// Borrowing meta-event access surface for one receiving world.
pub struct ClientMetaEventPort<'a> {
    stores: &'a crate::system::engine_stores::WorldServices,
}

impl<'a> ClientMetaEventPort<'a> {
    pub fn new(stores: &'a crate::system::engine_stores::WorldServices) -> Self {
        Self { stores }
    }

    fn with_logic<R>(&self, f: impl FnOnce(&crate::system::game_logic::GameLogic) -> R) -> Option<R> {
        let owner = self.stores.object_registry().owning_logic()?;
        let logic = owner.lock().ok()?;
        Some(f(&logic))
    }

    fn with_logic_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::system::game_logic::GameLogic) -> R,
    ) -> Option<R> {
        let owner = self.stores.object_registry().owning_logic()?;
        let mut logic = owner.lock().ok()?;
        Some(f(&mut logic))
    }

    pub fn is_multiplayer_game(&self) -> bool {
        self.with_logic(|logic| logic.is_in_multiplayer_game())
            .unwrap_or(false)
    }

    pub fn is_in_game(&self) -> bool {
        self.with_logic(|logic| logic.get_game_mode() != crate::system::game_logic::GAME_NONE)
            .unwrap_or(false)
    }

    pub fn is_replay_game(&self) -> bool {
        self.with_logic(|logic| logic.get_game_mode() == crate::system::game_logic::GAME_REPLAY)
            .unwrap_or(false)
    }

    pub fn number_sleepy_updates(&self) -> usize {
        crate::lock_or_recover(&self.stores.schedule).len()
    }

    pub fn local_player_index(&self) -> i32 {
        self.stores
            .players()
            .read()
            .ok()
            .map(|players| players.get_local_player_index())
            .unwrap_or(crate::player::PLAYER_INDEX_INVALID)
    }

    pub fn local_player_index_u32(&self) -> Option<u32> {
        let index = self.local_player_index();
        (index != crate::player::PLAYER_INDEX_INVALID).then_some(index as u32)
    }

    pub fn local_player_side_name(&self) -> Option<String> {
        let players = self.stores.players().read().ok()?;
        let player_arc = players.get_local_player()?.clone();
        drop(players);
        player_arc.read().ok().map(|player| player.get_side().to_string())
    }

    pub fn set_local_player_index(&self, index: i32) -> bool {
        self.stores.select_local_player(index);
        true
    }

    pub fn player_count(&self) -> usize {
        self.stores
            .players()
            .read()
            .map(|players| players.get_player_count())
            .unwrap_or(0)
    }

    pub fn local_player_team(&self) -> Option<std::sync::Arc<std::sync::RwLock<crate::team::Team>>> {
        let players = self.stores.players().read().ok()?;
        let player_arc = players.get_local_player()?.clone();
        drop(players);
        player_arc.read().ok()?.get_default_team()
    }

    pub fn set_player_defeated(&self, index: i32, defeated: bool) -> bool {
        let Some(player_arc) = self
            .stores
            .players()
            .read()
            .ok()
            .and_then(|players| players.get_player(index).cloned())
        else {
            return false;
        };
        player_arc
            .write()
            .map(|mut player| player.set_defeated(defeated))
            .is_ok()
    }

    pub fn set_local_player_defeated(&self, defeated: bool) -> bool {
        self.local_player_index_u32()
            .map(|index| self.set_player_defeated(index as i32, defeated))
            .unwrap_or(false)
    }

    pub fn selected_objects(&self, player_id: i32) -> Vec<ObjectID> {
        self.stores
            .selection()
            .read()
            .ok()
            .and_then(|manager| {
                manager
                    .get_player_selection_ref(player_id)
                    .map(|selection| selection.get_selected_objects())
            })
            .unwrap_or_default()
    }

    pub fn clear_selection(&self, player_id: i32) {
        if let Ok(mut manager) = self.stores.selection().write() {
            if manager.get_player_selection_ref(player_id).is_none() {
                manager.initialize_player(player_id);
            }
            if let Some(selection) = manager.get_player_selection(player_id) {
                selection.clear_selection();
            }
        }
    }

    pub fn local_player_is_active(&self) -> bool {
        let Some(player_arc) = self
            .stores
            .players()
            .read()
            .ok()
            .and_then(|players| players.get_local_player().cloned())
        else {
            return false;
        };
        player_arc
            .read()
            .map(|player| player.is_player_active())
            .unwrap_or(false)
    }

    pub fn run_script(&self, script_name: &str) -> bool {
        if let Ok(engine_guard) = self.stores.scripts().engine().read()
            && let Some(engine) = engine_guard.as_ref() {
                return engine.execute_subroutine_by_name(script_name).unwrap_or(false);
            }
        false
    }
}

