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

pub use generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT;

impl PlayerList {
    pub fn new() -> Self {
        Self {
            players: std::array::from_fn(|_| None),
            local_player_index: PLAYER_INDEX_INVALID,
            rank_level_limit: DEFAULT_RANK_LEVEL_LIMIT,
        }
    }

    /// AI.cpp:332–342 / PlayerList.cpp:221–230. Visit the driving
    /// roster in slot order and release its loans before object callbacks.
    pub(crate) fn update_core_sabotage_at(
        world: &crate::system::engine_stores::WorldServices,
        frame: u32,
    ) {
        let roster = world.players().read().map(|list| list.players.clone()).unwrap_or_default();
        for player in roster.into_iter().flatten() {
            let change = player.write().ok().and_then(|mut player| {
                let brownout = player.expire_power_sabotage_at(frame)?;
                player.set_brownout_radar(brownout);
                Some((player.get_player_index(), brownout))
            });
            if let Some((index, brownout)) = change {
                Player::apply_power_brownout_in_object_manager(world.objects(), index, brownout);
            }
        }
    }

    /// C++ `GameLogic::getRankLevelLimit`.
    pub fn rank_level_limit(&self) -> Int {
        self.rank_level_limit
    }

    /// C++ `GameLogic::setRankLevelLimit` (GameLogic.h:206-209): clamps to 1.
    /// Changing the cap does not touch any Player's current rank.
    pub fn set_rank_level_limit(&mut self, level: Int) {
        self.rank_level_limit = level.max(1);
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

    pub fn get_player_count(&self) -> usize {
        self.iter().count()
    }

    pub fn set_local_player_index(&mut self, index: PlayerIndex) {
        self.local_player_index = index;
        // C++ MessageStream.cpp:38: new GameMessages are stamped with
        // ThePlayerList->getLocalPlayer()->getPlayerIndex(); publish the local
        // index to the Common message constructor.
        game_engine::common::message_stream::set_message_local_player_index(index);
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

    pub fn clear(&mut self) {
        for slot in &mut self.players {
            *slot = None;
        }
        self.local_player_index = PLAYER_INDEX_INVALID;
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Arc<RwLock<Player>>> {
        // C++ PlayerList walks m_players in index order, independent of the
        // order Rust's sparse compatibility roster admitted the players.
        self.players.iter().filter_map(Option::as_ref)
    }

    pub fn get_neutral_player(&self) -> Option<Arc<RwLock<Player>>> {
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

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;

// Provide PlayerManager operations directly on PlayerList for systems that hold the list lock.
impl crate::commands::command_processor::PlayerManager for PlayerList {
    fn get_player_resources(
        &self,
        player_id: Int,
    ) -> Option<crate::commands::command_processor::PlayerResources> {
        let player_arc = self.get_player(player_id).cloned()?;
        let player = player_arc.read().ok()?;
        Some(crate::commands::command_processor::PlayerResources {
            supplies: player.get_money().get_money(),
            power_available: player.get_energy().production(),
            power_used: player.get_energy().consumption(),
        })
    }

    fn modify_player_resources(&mut self, player_id: Int, supplies: Int, power: Int) {
        if let Some(player_arc) = self.get_player(player_id).cloned() {
            if let Ok(mut player) = player_arc.write() {
                let facts = crate::helpers::capture_player_audio_locality(&player, self);
                player
                    .get_money_mut_with_locality(facts)
                    .add_money(supplies);
                if power > 0 {
                    player.add_power_production(power);
                } else if power < 0 {
                    player.add_power_consumption(-power);
                }
            }
        }
    }

    fn can_player_afford(
        &self,
        player_id: Int,
        cost: &crate::commands::command_processor::ResourceCost,
    ) -> bool {
        if let Some(player_arc) = self.get_player(player_id).cloned() {
            if let Ok(player) = player_arc.read() {
                return player.get_money().can_afford(cost.supplies);
            }
        }
        false
    }
}

/// Global access to player list (matching C++ ThePlayerList)
pub fn player_list() -> std::sync::Arc<RwLock<PlayerList>> {
    std::sync::Arc::clone(crate::system::engine_stores::active_services().players())
}

/// PlayerList when a world/core is published; None if unbound on this thread.
pub fn try_player_list() -> Option<std::sync::Arc<RwLock<PlayerList>>> {
    crate::system::engine_stores::try_active_services()
        .map(|services| std::sync::Arc::clone(services.players()))
}

/// Convenience alias for C++ compatibility
pub use player_list as ThePlayerList;

/// Address accepted by [`with_player`] / [`with_player_mut`]: either a player
/// index into the shared list or an already-resolved player handle.
pub trait PlayerLookup {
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
pub fn with_player<R>(player: impl PlayerLookup, f: impl FnOnce(&Player) -> R) -> Option<R> {
    let player = player.resolve_player()?;
    let guard = player.read().ok()?;
    Some(f(&guard))
}

/// Lend player `index` of an explicit roster together with that roster's rank
/// cap. Rank and skill mutations take the cap of the world lending the Player
/// (C++ `TheGameLogic->getRankLevelLimit()`), so no second cap is consulted.
pub fn with_listed_player_mut<R>(
    list: &RwLock<PlayerList>,
    index: Int,
    f: impl FnOnce(&mut Player, Int) -> R,
) -> Option<R> {
    let (player, rank_level_limit) = {
        let list = list.read().ok()?;
        (list.get_player(index).cloned()?, list.rank_level_limit())
    };
    let mut guard = player.write().ok()?;
    Some(f(&mut guard, rank_level_limit))
}

/// Run `f` with exclusive access to the addressed player.
pub fn with_player_mut<R>(
    player: impl PlayerLookup,
    f: impl FnOnce(&mut Player) -> R,
) -> Option<R> {
    let player = player.resolve_player()?;
    let mut guard = player.write().ok()?;
    Some(f(&mut guard))
}
/// Extension trait for Arc<RwLock<Player>> to provide helper methods
pub trait PlayerArcExt {
    fn change_battle_plan(&self, plan_type: BattlePlanType, delta: Int, bonus: &BattlePlanBonuses);
    fn has_upgrade_complete(&self, upgrade_template: &UpgradeTemplate) -> Bool;
    fn has_upgrade_in_production(&self, upgrade_template: &UpgradeTemplate) -> Bool;
    fn add_upgrade(
        &self,
        upgrade_template: &UpgradeTemplate,
        status: crate::upgrade::UpgradeStatus,
        skip_object_id: Option<ObjectID>,
    );
    fn remove_upgrade(&self, upgrade_template: &UpgradeTemplate);
    fn iterate_objects<F>(&self, func: F) -> Result<(), GameError>
    where
        F: FnMut(Arc<RwLock<Object>>) -> Result<(), GameError>;
    fn iterate_object_ids<F>(&self, func: F) -> Result<(), GameError>
    where
        F: FnMut(ObjectID) -> Result<(), GameError>;
    fn get_player_template(&self) -> Option<Arc<PlayerTemplate>>;
    fn allowed_to_build(&self, template: &dyn crate::common::ThingTemplate) -> Bool;
}

impl PlayerArcExt for Arc<RwLock<Player>> {
    /// Change battle plan count for this player
    fn change_battle_plan(&self, plan_type: BattlePlanType, delta: Int, bonus: &BattlePlanBonuses) {
        if let Ok(mut guard) = self.write() {
            guard.change_battle_plan(plan_type, delta, bonus);
        }
    }

    /// Check if player has upgrade complete
    fn has_upgrade_complete(&self, upgrade_template: &UpgradeTemplate) -> Bool {
        if let Ok(guard) = self.read() {
            guard.has_upgrade_complete(upgrade_template)
        } else {
            false
        }
    }

    /// Check if upgrade is in production
    fn has_upgrade_in_production(&self, upgrade_template: &UpgradeTemplate) -> Bool {
        if let Ok(guard) = self.read() {
            guard.has_upgrade_in_production(upgrade_template)
        } else {
            false
        }
    }

    /// Add upgrade to player
    /// Matches C++ Player::addUpgrade
    fn add_upgrade(
        &self,
        upgrade_template: &UpgradeTemplate,
        status: crate::upgrade::UpgradeStatus,
        skip_object_id: Option<ObjectID>,
    ) {
        // Owned-object roster snapshot taken on completion, for the
        // C++ onUpgradeCompleted fan-out after the lock is released.
        let mut completed_roster: Vec<ObjectID> = Vec::new();
        if let Ok(mut guard) = self.write() {
            completed_roster = guard.record_upgrade_owned(upgrade_template, status);
        }

        // C++ Player.cpp:3038 — addUpgrade(COMPLETE) ends with
        // onUpgradeCompleted, re-checking UpgradeModules on every object the
        // player owns. Runs after the player write guard is dropped because
        // the per-object re-check reads this player again.
        if !completed_roster.is_empty() {
            on_upgrade_completed_fanout(completed_roster, skip_object_id);
        }
    }

    /// Remove upgrade from player
    /// Matches C++ Player::removeUpgrade
    fn remove_upgrade(&self, upgrade_template: &UpgradeTemplate) {
        if let Ok(mut guard) = self.write() {
            // Remove from upgrade list
            let upgrade_name = upgrade_template.get_name();
            guard
                .upgrade_list
                .retain(|u| u.get_template().get_name() != upgrade_name);

            // Clear from masks
            let mask_bit = UpgradeMaskType::from_bits_retain(
                crate::upgrade::upgrade_mask_for_name(upgrade_name.as_str()).bits(),
            );
            guard.upgrades_in_progress = guard.upgrades_in_progress & !mask_bit;
            guard.upgrades_completed = guard.upgrades_completed & !mask_bit;
        }
    }

    /// Iterate over the objects owned by this player
    fn iterate_objects<F>(&self, mut func: F) -> Result<(), GameError>
    where
        F: FnMut(Arc<RwLock<Object>>) -> Result<(), GameError>,
    {
        if let Ok(guard) = self.read() {
            // Get all objects owned by this player from the object manager
            let obj_manager = get_object_manager();
            if let Ok(manager) = obj_manager.read() {
                let object_ids =
                    manager.get_objects_owned_by_player(guard.player_index as UnsignedInt);

                // Iterate through each object and call the function
                for obj_id in object_ids {
                    if let Some(obj_arc) = manager.get_object(obj_id) {
                        // Call the function with the object
                        if let Ok(obj_instance) = obj_arc.read() {
                            let base_obj = obj_instance.base();
                            func(base_obj)?;
                        }
                    }
                }
            }
            Ok(())
        } else {
            Err(GameLogicError::LockError)
        }
    }

    fn iterate_object_ids<F>(&self, mut func: F) -> Result<(), GameError>
    where
        F: FnMut(ObjectID) -> Result<(), GameError>,
    {
        if let Ok(guard) = self.read() {
            guard.iterate_object_ids(func)
        } else {
            Ok(())
        }
    }

    /// Get the player template
    fn get_player_template(&self) -> Option<Arc<PlayerTemplate>> {
        if let Ok(guard) = self.read() {
            guard.get_player_template().cloned()
        } else {
            None
        }
    }

    /// Check if player is allowed to build the given template
    fn allowed_to_build(&self, template: &dyn crate::common::ThingTemplate) -> Bool {
        if let Ok(guard) = self.read() {
            guard.can_build_template(template)
        } else {
            false
        }
    }
}

/// C++ Player::onUpgradeCompleted (Player.cpp:3054-3081): an upgrade just
/// finished, tell all of the player's objects to re-check their
/// UpgradeModules (StatusBits/ReplaceObject/WeaponSet and friends).
///
/// `skip_object_id` is the object already mutably borrowed by a create hook.
/// Its init tail re-checks modules, and locking it again would deadlock.
fn on_upgrade_completed_fanout(object_ids: Vec<ObjectID>, skip_object_id: Option<ObjectID>) {
    for object_id in object_ids {
        if Some(object_id) == skip_object_id {
            continue;
        }
        let _ =
            crate::object::registry::OBJECT_REGISTRY.with_object_mut(object_id, |object_guard| {
                object_guard.update_upgrade_modules_from_player();
            });
    }
}

impl Player {
    /// Commit upgrade state and return the original roster for owned fan-out.
    /// The caller releases this Player borrow before touching its objects.
    pub(crate) fn record_upgrade_owned(
        &mut self,
        upgrade_template: &UpgradeTemplate,
        status: crate::upgrade::UpgradeStatus,
    ) -> Vec<ObjectID> {
        let mut completed_roster = Vec::new();
        // Create new upgrade instance
        let upgrade = Upgrade::new(Arc::new(upgrade_template.clone()));

        // Set the status
        let mut upgrade_mut = upgrade;
        upgrade_mut.set_status(status);

        // Get the upgrade mask bit for this upgrade
        let mask_bit = UpgradeMaskType::from_bits_retain(upgrade_template.get_mask().bits());
        // Update the appropriate mask based on status
        match status {
            crate::upgrade::UpgradeStatus::InProduction => {
                self.upgrades_in_progress = self.upgrades_in_progress | mask_bit;
            }
            crate::upgrade::UpgradeStatus::Complete => {
                self.upgrades_completed = self.upgrades_completed | mask_bit;
                // Remove from in-progress if it was there
                self.upgrades_in_progress = self.upgrades_in_progress & !mask_bit;
                // Live leftover add_upgrade notify (host upgrade complete).
                self.academy_stats.record_upgrade(upgrade_template, false);
                // Keep PlayerUpgradeManager.active_upgrades in sync: the
                // per-object re-check reads that mask (C++ reads the same
                // completed mask via Object::updateUpgradeModules).
                if let Some(manager) = self.get_upgrade_manager_mut() {
                    manager.add_completed_upgrade(
                        upgrade_template.get_name_key(),
                        upgrade_template.get_mask(),
                    );
                }
                completed_roster = self.get_all_objects();
            }
            crate::upgrade::UpgradeStatus::Invalid => {
                // Do nothing for invalid status
            }
        }

        // Add to upgrade list if not already present
        if !self
            .upgrade_list
            .iter()
            .any(|u| u.get_template().get_name() == upgrade_template.get_name())
        {
            self.upgrade_list.push(upgrade_mut);
        }
        completed_roster
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    use crate::system::engine_stores::{new_world_services, with_world_services};
    use std::sync::{Arc, Barrier, Mutex};
    use std::thread;

    #[test]
    fn parallel_worlds_keep_independent_player_lists() {
        // List identity is owned on Arc<WorldServices>. Player::new still needs a
        // published rank store; scope only that construction, then touch players()
        // directly (no ambient for the independence check).
        let barrier = Arc::new(Barrier::new(2));
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for seed in [0i32, 1i32] {
            let barrier = Arc::clone(&barrier);
            let results = Arc::clone(&results);
            handles.push(thread::spawn(move || {
                let services = new_world_services();
                let player = with_world_services(&services, || crate::player::Player::new(seed));
                {
                    let list_arc = Arc::clone(services.players());
                    let mut list = list_arc.write().unwrap();
                    list.add_player(Arc::new(std::sync::RwLock::new(player)));
                }
                barrier.wait();
                let list_arc = Arc::clone(services.players());
                let list = list_arc.read().unwrap();
                let mine = list.get_player(seed).is_some();
                let other = list.get_player(1 - seed).is_some();
                results.lock().unwrap().push((seed, mine, other));
                barrier.wait();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let mut got = results.lock().unwrap();
        got.sort_by_key(|(s, _, _)| *s);
        assert!(got[0].1 && !got[0].2);
        assert!(got[1].1 && !got[1].2);
    }

    #[test]
    fn parallel_worlds_keep_independent_object_managers() {
        let barrier = Arc::new(Barrier::new(2));
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for seed in [11u32, 22u32] {
            let barrier = Arc::clone(&barrier);
            let results = Arc::clone(&results);
            handles.push(thread::spawn(move || {
                let services = new_world_services();
                let a = Arc::clone(services.objects());
                barrier.wait();
                let b = Arc::clone(services.objects());
                let same = Arc::ptr_eq(&a, &b);
                results.lock().unwrap().push((seed, same, Arc::as_ptr(&a) as usize));
                barrier.wait();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let got = results.lock().unwrap();
        assert!(got[0].1 && got[1].1);
        assert_ne!(got[0].2, got[1].2);
    }
}
