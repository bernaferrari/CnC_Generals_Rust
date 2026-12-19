//! Player Science Management System
//!
//! Complete implementation of the science/general powers system from C++ Player class.
//! This module handles:
//! - Science purchase point earning and spending
//! - Skill point accumulation and rank progression
//! - Science prerequisites and availability
//! - Rank-based science grants
//!
//! Matches C++ Player.cpp lines 2430-2700 (science and rank management)

use crate::common::*;
use crate::helpers::TheGameLogic;
use crate::player::{Player, ScienceVec};
use crate::scripting::engine::with_script_engine_mut;
use game_engine::common::rts::science::get_science_store;
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType};

impl Player {
    /// This Player's world rank catalog; a lending world, when supplied, wins.
    fn rank_store_for(
        &self,
        world: Option<&crate::system::engine_stores::WorldServices>,
    ) -> crate::system::rank_info::RankStoreHandle {
        match world {
            Some(world) => crate::system::rank_info::rank_info_store_for_world(world),
            None => self.rank_catalog.store(),
        }
    }

    /// The rank catalog of the world that created this Player.
    pub fn rank_catalog(&self) -> &crate::system::rank_info::RankCatalog {
        &self.rank_catalog
    }

    /// C++ `Player::getSkillPointsLevelUp` (Player.h:653).
    pub fn get_skill_points_level_up(&self) -> Int {
        self.level_up
    }

    /// C++ `Player::getSkillPointsLevelDown` (Player.h:654).
    pub fn get_skill_points_level_down(&self) -> Int {
        self.level_down
    }

    /// Reset rank state to defaults (matches C++ Player::resetRank)
    pub fn reset_rank_impl(&mut self) {
        self.reset_rank_impl_for_world(None, 0, None);
    }

    /// `general_name` is the receiving client's `SCIENCE:GeneralName`. A world
    /// reset with no client catalog lent (`None`) takes C++ Player.cpp:2648's
    /// no-TheGameText branch: the empty string. Never the ambient catalog.
    fn reset_rank_impl_for_world(
        &mut self,
        world: Option<&crate::system::engine_stores::WorldServices>,
        frame: u32,
        general_name: Option<&str>,
    ) {
        self.rank_level = 1;
        self.skill_points = 0;
        self.level_down = 0;
        self.level_up = Int::MAX;

        let intrinsic_points = self
            .get_player_template()
            .map(|template| template.get_intrinsic_science_purchase_points())
            .unwrap_or(0);
        self.science_purchase_points = intrinsic_points;

        let rank_arc = self.rank_store_for(world);
        {
            let rank_store = rank_arc.read();
            if let Some(next_rank) = rank_store.get_rank_info(2) {
                self.level_up = next_rank.skill_points_needed;
            }
            if let Some(cur_rank) = rank_store.get_rank_info(self.rank_level as usize) {
                self.science_purchase_points += cur_rank.science_purchase_points_granted;
            }
        }

        self.general_name = match general_name {
            Some(name) => name.to_string(),
            None => String::new(),
        };
        self.reset_sciences_impl_for_world(world, frame);
    }

    /// Set rank level and grant associated sciences (matches C++ Player::setRankLevel)
    ///
    /// This is called when:
    /// - Player levels up from experience
    /// - Rank is explicitly set by script/command
    /// - Loading from save game
    ///
    /// The C++ implementation is in Player.cpp lines 2656-2700.
    ///
    /// # Parameters
    /// - `new_level`: The new rank level (1-based)
    ///
    /// # Returns
    /// Returns true if the rank actually changed
    pub fn set_rank_level_impl(&mut self, new_level: Int, rank_level_limit: Int) -> Bool {
        self.set_rank_level_impl_for_world(new_level, rank_level_limit, None, 0, None)
    }

    /// Rank mutation against the explicitly receiving world's rank catalog.
    pub fn set_rank_level_impl_for_world(
        &mut self,
        new_level: Int,
        rank_level_limit: Int,
        world: Option<&crate::system::engine_stores::WorldServices>,
        frame: u32,
        general_name: Option<&str>,
    ) -> Bool {
        let mut new_level = new_level;
        let old_spp = self.science_purchase_points;
        let old_level = self.rank_level;

        // Clamp to valid range (C++ Player.cpp:2657-2662)
        if new_level < 1 {
            new_level = 1;
        }

        // Get rank count from the rank info store
        let rank_arc = self.rank_store_for(world);
        {
            let rank_store = rank_arc.read();
            let rank_count = rank_store.get_rank_level_count() as Int;
            // Empty store (unit fixtures) must not clamp every rank to 0.
            if rank_count > 0 && new_level > rank_count {
                new_level = rank_count;
            }
        }

        // Check against game logic rank limit
        // In C++: if (newLevel > TheGameLogic->getRankLevelLimit())
        if new_level > rank_level_limit {
            new_level = rank_level_limit;
        }

        if self.rank_level == new_level {
            return false; // No change
        }

        if new_level < self.rank_level {
            self.reset_rank_impl_for_world(world, frame, general_name);
        }

        // Update level-up threshold for next level (C++ Player.cpp:2665-2681)
        let rank_arc = self.rank_store_for(world);
        let sciences_to_grant = {
            let rank_store = rank_arc.read();
            let mut sciences_to_grant = Vec::new();
            // Set m_levelUp to the skill points needed for the next rank
            // If we're at max rank, set to INT_MAX
            if let Some(next_rank) = rank_store.get_rank_info((new_level + 1) as usize) {
                self.level_up = next_rank.skill_points_needed;
            } else {
                self.level_up = Int::MAX;
            }

            // If we gained levels, grant sciences for the new rank
            if new_level > self.rank_level {
                for level in (self.rank_level + 1)..=new_level {
                    if let Some(rank_info) = rank_store.get_rank_info(level as usize) {
                        // Grant science purchase points (C++ Player.cpp:2683)
                        self.science_purchase_points += rank_info.science_purchase_points_granted;
                        if self.science_purchase_points < 0 {
                            self.science_purchase_points = 0;
                        }

                        // Ensure skill points are at least this rank's threshold
                        if self.skill_points < rank_info.skill_points_needed {
                            self.skill_points = rank_info.skill_points_needed;
                        }
                        self.level_down = rank_info.skill_points_needed;

                        // Collect sciences before dropping the grouped def_stores lock.
                        sciences_to_grant.extend_from_slice(&rank_info.sciences_granted);
                    }
                }
            }
            sciences_to_grant
        };
        // Grant all sciences for this rank (C++ Player.cpp:2685-2691)
        for science in sciences_to_grant {
            self.add_science_impl_for_world(science, world, frame);
        }

        self.rank_level = new_level;
        if let Some(world) = world {
            // This entry point is called with the exact local player lent by
            // the receiving roster, not an identity inferred from an active world.
            if self.level_up != 0 {
                if let Ok(mut eva) = world.eva().lock() {
                    eva.queued.push(crate::helpers::EvaEvent::GeneralLevelUp);
                }
            }
            let hooks = world.control_bar_ui_hooks().lock().ok().and_then(|hooks| hooks.clone());
            if let Some(hooks) = hooks {
                hooks.on_player_rank_changed(self.player_index, self.rank_level, self.science_purchase_points);
                if old_spp != self.science_purchase_points {
                    hooks.on_player_science_purchase_points_changed(self.player_index, self.science_purchase_points);
                }
            }
        } else if let Some(world) = self.owning_world_services().filter(|_| self.is_local_player()) {
            // No lent world: the Player's own world (C++ TheEva/TheControlBar
            // of its GameEngine). A Player of no world plays and marks nothing.
            if self.level_up != 0 {
                let _ = crate::helpers::TheEva::set_should_play_in(&world, crate::helpers::EvaEvent::GeneralLevelUp);
            }
            let hooks = world.control_bar_ui_hooks().lock().ok().and_then(|hooks| hooks.clone());
            if let Some(hooks) = hooks {
                hooks.on_player_rank_changed(self.player_index, self.rank_level, self.science_purchase_points);
                if old_spp != self.science_purchase_points {
                    hooks.on_player_science_purchase_points_changed(self.player_index, self.science_purchase_points);
                }
            }
        }
        true
    }

    /// Add skill points and auto-level up (matches C++ Player::addSkillPoints)
    ///
    /// Skill points are earned from:
    /// - Killing enemy units (based on unit cost and veterancy)
    /// - Mission objectives
    /// - Script awards
    ///
    /// C++ implementation is in Player.cpp lines 2437-2458.
    ///
    /// # Parameters
    /// - `delta`: Skill points to add (can be negative)
    ///
    /// # Returns
    /// Returns true if the player gained or lost levels as a result
    pub fn add_skill_points_impl(&mut self, delta: Int, rank_level_limit: Int) -> Bool {
        // Apply skill points modifier (from upgrades, difficulty, etc.)
        // C++ Player.cpp:2439 - REAL_TO_INT_CEIL(m_skillPointsModifier * INT_TO_REAL(delta))
        let delta = game_engine::base_type::real_to_int_ceil(self.skill_points_modifier * delta as Real);

        if delta == 0 {
            return false;
        }

        // Get level cap from rank info store and game logic (C++ Player.cpp:2444-2445)
        // The read guard ends with this block: set_rank_level below refreshes
        // the same catalog under a write lock.
        let rank_arc = self.rank_catalog.store();
        let rank_store_guard = rank_arc.read();
        let point_cap = {
            let rank_store = &*rank_store_guard;
            // Cap at the lowest point of cap level, not highest
            let rank_count = rank_store.get_rank_level_count() as Int;
            let cap_level = rank_count.min(rank_level_limit);

            // Get the skill points needed for the cap level
            if let Some(cap_rank) = rank_store.get_rank_info(cap_level as usize) {
                cap_rank.skill_points_needed
            } else {
                Int::MAX
            }
        };

        drop(rank_store_guard);

        // Add skill points, clamped to cap (C++ Player.cpp:2448)
        let mut level_gained = false;
        self.skill_points = (self.skill_points + delta).min(point_cap);

        // C++ Player.cpp:2449 — while skill points reach m_levelUp.
        // setRankLevel raises m_levelUp, or sets INT_MAX when there is no next rank.
        loop {
            if self.skill_points < self.level_up {
                break;
            }
            if !self.set_rank_level(self.rank_level + 1, rank_level_limit) {
                break;
            }
            level_gained = true;
        }

        level_gained
    }

    /// Add skill points for killing an object (matches C++ Player::addSkillPointsForKill)
    ///
    /// C++ implementation is in Player.cpp lines 2462-2475.
    ///
    /// # Parameters
    /// - `_killer`: The object that got the kill (reserved for future use)
    /// - `victim_level`: The veterancy level of the victim
    /// - `victim_skill_value`: The skill point value of the victim
    ///
    /// # Returns
    /// Returns true if the player gained levels as a result
    pub fn add_skill_points_for_kill_impl(
        &mut self,
        _killer: Option<ObjectID>,
        victim_under_construction: bool,
        victim_skill_value: Int,
        rank_level_limit: Int,
    ) -> Bool {
        if _killer.is_none() || victim_under_construction {
            return false;
        }

        // C++ Player.cpp:2471-2474
        // Int skillValue = victim->getTemplate()->getSkillPointValue(victimLevel);
        self.add_skill_points(victim_skill_value, rank_level_limit)
    }

    /// Add science purchase points (matches C++ Player::addSciencePurchasePoints)
    ///
    /// Science purchase points are earned from:
    /// - Ranking up (see RankInfo::m_sciencePurchasePointsGranted)
    /// - Special crates
    /// - Mission rewards
    ///
    /// C++ implementation is in Player.cpp lines 2555-2566.
    ///
    /// # Parameters
    /// - `delta`: Points to add (can be negative when purchasing)
    pub fn add_science_purchase_points_impl(&mut self, delta: Int) {
        self.add_science_purchase_points_impl_for_world(delta, None);
    }

    /// Add points to the local player lent by the receiving world.
    pub fn add_science_purchase_points_impl_for_world(
        &mut self,
        delta: Int,
        world: Option<&crate::system::engine_stores::WorldServices>,
    ) {
        // C++ Player.cpp:2557-2561
        let old_spp = self.science_purchase_points;
        self.science_purchase_points += delta;
        if self.science_purchase_points < 0 {
            self.science_purchase_points = 0;
        }

        if old_spp != self.science_purchase_points {
            if let Some(world) = world {
                let hooks = world.control_bar_ui_hooks().lock().ok().and_then(|hooks| hooks.clone());
                if let Some(hooks) = hooks {
                    hooks.on_player_science_purchase_points_changed(self.player_index, self.science_purchase_points);
                }
            } else if let Some(world) = self.owning_world_services().filter(|_| self.is_local_player()) {
                let hooks = world.control_bar_ui_hooks().lock().ok().and_then(|hooks| hooks.clone());
                if let Some(hooks) = hooks {
                    hooks.on_player_science_purchase_points_changed(self.player_index, self.science_purchase_points);
                }
            }
        }
    }

    /// Copy native purchase points to the fallback roster used by the ControlBar.
    /// Only the receiving roster's local player may send a HUD notification.
    pub fn project_native_science_purchase_points(
        &mut self,
        points: Int,
        local_world: Option<&crate::system::engine_stores::WorldServices>,
    ) {
        let points = points.max(0);
        if self.science_purchase_points == points {
            return;
        }
        self.science_purchase_points = points;
        if let Some(hooks) = local_world.and_then(|world| {
            world.control_bar_ui_hooks().lock().ok().and_then(|hooks| hooks.clone())
        }) {
            hooks.on_player_science_purchase_points_changed(self.player_index, points);
        }
    }

    /// Internal helper to add a science without validation (used by setRankLevel)
    ///
    /// This is not exposed in the C++ Player class but is used internally
    /// by resetSciences (C++ Player.cpp:2492).
    fn add_science_internal(&mut self, science: ScienceType) -> Bool {
        if science == SCIENCE_INVALID || self.sciences.contains(&science) {
            return false;
        }

        self.sciences.push(science);
        true
    }

    /// Add a science to the player (matches C++ Player::addScience)
    ///
    /// This is the main entry point for granting sciences, whether purchased or granted.
    /// Handles:
    /// - Adding science to player's list
    /// - Activating special powers that require this science
    /// - Notifying script engine
    /// - Updating UI
    ///
    /// C++ implementation is in Player.cpp lines 2503-2552.
    ///
    /// # Parameters
    /// - `science`: The science to add
    ///
    /// # Returns
    /// Returns true if the science was added (false if already had it)
    pub fn add_science_impl(&mut self, science: ScienceType) -> Bool {
        self.add_science_impl_for_world(science, None, 0)
    }

    pub fn add_science_impl_for_world(
        &mut self,
        science: ScienceType,
        world: Option<&crate::system::engine_stores::WorldServices>,
        frame: u32,
    ) -> Bool {
        if science == SCIENCE_INVALID {
            return false;
        }

        // C++ Player.cpp:2505-2506
        if self.has_science(science) {
            return false;
        }

        // C++ Player.cpp:2510 - add to sciences vector
        self.sciences.push(science);

        // C++ Player.cpp:2512-2543
        // 'wake up' any special powers controlled by this science
        //
        // The full C++ logic iterates team prototypes, teams, and objects. In the Rust port we
        // currently have direct ownership tracking (`Player::owned_objects`) and a central
        // `ObjectManager`, so we can implement the essential behavior: re-activate any update
        // modules that were sleeping forever while the prerequisite science was missing.
        //
        // This is intentionally conservative: it only wakes modules sleeping forever so we don't
        // disturb modules that are intentionally sleeping for timing/performance reasons.
        {
            use crate::helpers::TheGameLogic;
            use crate::object_manager::get_object_manager;

            let current_frame = if world.is_some() { frame } else { TheGameLogic::get_frame() };
            let obj_mgr = world.map(|world| std::sync::Arc::clone(world.objects()))
                .unwrap_or_else(get_object_manager);
            let obj_mgr_lock = &*obj_mgr;
            if let Ok(manager) = obj_mgr_lock.read() {
                let owned_ids =
                    manager.get_objects_owned_by_player(self.player_index as UnsignedInt);
                for object_id in owned_ids {
                    if let Some(instance_arc) = manager.get_object(object_id) {
                        let instance_lock = &*instance_arc;
                        if let Ok(mut instance) = instance_lock.write() {
                            for mut behavior in instance.get_behavior_modules() {
                                if let Ok(mut module_guard) = behavior.access() {
                                    if let Some(module) =
                                        module_guard.get_special_power_module_interface()
                                    {
                                        let required_science = module
                                            .get_special_power_template_full()
                                            .map(|template| template.get_required_science())
                                            .unwrap_or(SCIENCE_INVALID);
                                        if required_science == science {
                                            module.on_special_power_creation();
                                            // C++ Player.cpp:2536-2538 — instantly ready.
                                            module.set_ready_frame(current_frame);
                                        }
                                    }
                                }
                            }
                        };
                    }
                }
            };
        }

        if !self.player_team_prototypes.is_empty() {
            if let Some(world) = world {
                let hooks = world.control_bar_ui_hooks().lock().ok().and_then(|hooks| hooks.clone());
                if let Some(hooks) = hooks {
                    hooks.mark_ui_dirty();
                }
            } else {
                crate::control_bar::mark_ui_dirty_from(self.owning_world_services().as_ref());
            }
        }

        // Notify script engine
        if let Some(world) = world {
            if let Ok(engine) = world.scripts().engine().read() {
                if let Some(engine) = engine.as_ref() {
                    engine.notify_of_acquired_science(self.get_id() as usize, science);
                }
            }
        } else {
            let _ = with_script_engine_mut(|engine| {
                engine.notify_of_acquired_science(self.get_id() as usize, science);
            });
        }

        true
    }

    /// Grant a science for free (matches C++ Player::grantScience)
    ///
    /// This is used by:
    /// - Crates
    /// - Scripts
    /// - Rank-ups (via addScience)
    ///
    /// C++ implementation is in Player.cpp lines 2592-2601.
    ///
    /// # Parameters
    /// - `science`: The science to grant
    ///
    /// # Returns
    /// Returns true if the science was granted successfully
    pub fn grant_science_impl(&mut self, science: ScienceType) -> Bool {
        use game_engine::common::rts::science::get_science_store;

        // C++ Player.cpp:2594-2598
        // Check if science is grantable
        if let Some(science_store) = get_science_store() {
            if !science_store.is_science_grantable(science) {
                // Not grantable, can't grant it even via this method
                // C++ would DEBUG_CRASH here
                return false;
            }
        } else {
            // No science store, can't validate
            return false;
        }

        // C++ Player.cpp:2600
        self.add_science(science)
    }

    /// Attempt to purchase a science with science purchase points (matches C++ Player::attemptToPurchaseScience)
    ///
    /// C++ implementation is in Player.cpp lines 2569-2589.
    ///
    /// # Parameters
    /// - `science`: The science to purchase
    ///
    /// # Returns
    /// Returns true if the purchase succeeded
    pub fn attempt_to_purchase_science_impl(&mut self, science: ScienceType) -> Bool {
        use game_engine::common::rts::science::get_science_store;

        // C++ Player.cpp:2571-2575
        if !self.is_capable_of_purchasing_science(science) {
            // C++ would DEBUG_CRASH here with a message
            return false;
        }

        // C++ Player.cpp:2577 - get cost
        let cost = if let Some(science_store) = get_science_store() {
            science_store.get_science_purchase_cost(science)
        } else {
            return false;
        };

        self.add_science_purchase_points(-cost);
        let _ = self.add_science(science);

        self.get_academy_stats_mut()
            .record_generals_points_spent(cost);

        if self.is_local_player() {
            crate::control_bar::mark_ui_dirty_from(self.owning_world_services().as_ref());
        }

        true
    }

    /// Check if player can purchase a specific science (matches C++ Player::isCapableOfPurchasingScience)
    ///
    /// Checks (in order, matching C++ Player.cpp:2604-2632):
    /// 1. Science is valid
    /// 2. Player doesn't already have it
    /// 3. Science is not disabled or hidden
    /// 4. Player has all prerequisites
    /// 5. Science has non-zero cost (0 = not purchasable)
    /// 6. Player has enough science purchase points
    ///
    /// C++ implementation is in Player.cpp lines 2604-2632.
    ///
    /// # Parameters
    /// - `science`: The science to check
    ///
    /// # Returns
    /// Returns true if the player can purchase this science right now
    pub fn is_capable_of_purchasing_science_impl(&self, science: ScienceType) -> Bool {
        use game_engine::common::rts::science::get_science_store;

        // C++ Player.cpp:2606-2609
        if science == SCIENCE_INVALID {
            return false;
        }

        // C++ Player.cpp:2611-2614
        if self.has_science(science) {
            return false;
        }

        // C++ Player.cpp:2616-2619
        if self.is_science_disabled(science) || self.is_science_hidden(science) {
            return false;
        }

        // C++ Player.cpp:2621-2624
        if !self.has_prereqs_for_science(science) {
            return false;
        }

        // C++ Player.cpp:2626-2632 expects TheScienceStore to be initialized.
        let Some(science_store) = get_science_store() else {
            debug_assert!(false, "ScienceStore not initialized");
            return false;
        };
        let cost = science_store.get_science_purchase_cost(science);

        // Cost of 0 means "not purchasable"
        if cost == 0 || cost > self.science_purchase_points {
            return false;
        }

        true
    }

    /// Check if player has prerequisites for a science (matches C++ Player::hasPrereqsForScience)
    ///
    /// C++ implementation is in Player.cpp lines 2430-2433.
    ///
    /// # Parameters
    /// - `science`: The science to check
    ///
    /// # Returns
    /// Returns true if player has all prerequisite sciences
    pub fn has_prereqs_for_science_impl(&self, science: ScienceType) -> Bool {
        use game_engine::common::rts::science::get_science_store;

        // C++ Player.cpp:2432 expects TheScienceStore to be initialized.
        let science_store = get_science_store().expect("ScienceStore not initialized");
        science_store.player_has_prereqs_for_science(self, science)
    }

    /// Get purchasable sciences for this player (matches C++ ScienceStore::getPurchasableSciences)
    ///
    /// This delegates to the ScienceStore which implements the logic from
    /// Science.cpp lines 301-329.
    ///
    /// # Returns
    /// Returns (purchasable_now, potentially_purchasable_later)
    /// - purchasable_now: Sciences the player can purchase right now (has prereqs and points)
    /// - potentially_purchasable_later: Sciences the player has root prereqs for but lacks immediate prereqs or points
    pub fn get_purchasable_sciences_impl(&self) -> (ScienceVec, ScienceVec) {
        use game_engine::common::rts::science::get_science_store;

        let science_store = get_science_store().expect("ScienceStore not initialized");
        science_store.get_purchasable_sciences(self)
    }

    /// Reset sciences to intrinsic + rank-granted sciences (matches C++ Player::resetSciences)
    ///
    /// This is called when:
    /// - Loading a saved game
    /// - Changing player template
    /// - Resetting player state
    ///
    /// C++ implementation is in Player.cpp lines 2478-2499.
    pub fn reset_sciences_impl(&mut self) {
        self.reset_sciences_impl_for_world(None, 0);
    }

    fn reset_sciences_impl_for_world(&mut self, world: Option<&crate::system::engine_stores::WorldServices>, frame: u32) {
        // C++ Player.cpp:2480 - clear all sciences
        self.sciences.clear();

        // C++ Player.cpp:2482-2483 - add intrinsic sciences from player template
        if let Some(player_template) = self.get_player_template() {
            self.sciences = player_template.get_intrinsic_sciences().clone();
        }

        // C++ Player.cpp:2485-2495
        // Add sciences granted by all ranks up to current level
        let rank_arc = self.rank_store_for(world);
        let sciences_to_grant = {
            let rank_store = rank_arc.read();
            let mut sciences_to_grant = Vec::new();
            for level in 1..=self.rank_level {
                if let Some(rank_info) = rank_store.get_rank_info(level as usize) {
                    sciences_to_grant.extend_from_slice(&rank_info.sciences_granted);
                }
            }
            sciences_to_grant
        };
        for science in sciences_to_grant {
            self.add_science_impl_for_world(science, world, frame);
        }

        // C++ Player.cpp:2497-2498
        // Notify script engine of all acquired sciences
        if let Some(world) = world {
            if let Ok(engine) = world.scripts().engine().read() {
                if let Some(engine) = engine.as_ref() {
                    for &science in &self.sciences {
                        engine.notify_of_acquired_science(self.get_id() as usize, science);
                    }
                }
            }
        } else {
            let _ = with_script_engine_mut(|engine| {
                for &science in &self.sciences {
                    engine.notify_of_acquired_science(self.get_id() as usize, science);
                }
            });
        }
    }

    /// Get all sciences currently available to this player
    ///
    /// This is a helper method not in the C++ version, but useful for UI display.
    ///
    /// # Returns
    /// Returns a reference to the player's science vector
    pub fn get_sciences(&self) -> &ScienceVec {
        &self.sciences
    }

    /// Get count of sciences the player has
    ///
    /// Helper method for UI and statistics.
    pub fn get_science_count(&self) -> usize {
        self.sciences.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Player, PlayerIndex};

    #[test]
    fn rank_reset_general_name_comes_only_from_the_lent_client_text() {
        let mut player = Player::new(0 as PlayerIndex);
        assert_eq!(player.get_general_name(), "", "no client catalog: C++ empty-string branch");

        player.set_general_name("Stale".into());
        let _ = player.set_rank_level_impl_for_world(3, 5, None, 0, None);
        assert!(player.set_rank_level_impl_for_world(2, 5, None, 0, Some("Owned General")));
        assert_eq!(player.get_general_name(), "Owned General");

        assert!(player.set_rank_level_impl_for_world(1, 5, None, 0, None));
        assert_eq!(player.get_general_name(), "");
    }

    #[test]
    fn test_skill_points_addition() {
        let mut player = Player::new(0 as PlayerIndex);

        // Start with no skill points
        assert_eq!(player.get_skill_points(), 0);
        assert_eq!(player.get_rank_level(), 1);

        // Add some skill points (not enough to level)
        player.add_skill_points(50, crate::player::DEFAULT_RANK_LEVEL_LIMIT);
        assert_eq!(player.get_skill_points(), 51);
        assert_eq!(player.get_rank_level(), 1); // Should still be rank 1
    }

    #[test]
    fn test_science_purchase_points() {
        let mut player = Player::new(0 as PlayerIndex);

        assert_eq!(player.get_science_purchase_points(), 0);

        player.add_science_purchase_points(5);
        assert_eq!(player.get_science_purchase_points(), 5);

        player.add_science_purchase_points(-3);
        assert_eq!(player.get_science_purchase_points(), 2);

        // Should clamp to 0
        player.add_science_purchase_points(-10);
        assert_eq!(player.get_science_purchase_points(), 0);
    }

    #[test]
    fn test_science_addition() {
        let mut player = Player::new(0 as PlayerIndex);

        let test_science: ScienceType = 100;

        assert!(!player.has_science(test_science));
        assert_eq!(player.get_science_count(), 0);

        let added = player.add_science(test_science);
        assert!(added);
        assert!(player.has_science(test_science));
        assert_eq!(player.get_science_count(), 1);

        // Adding again should return false
        let added_again = player.add_science(test_science);
        assert!(!added_again);
        assert_eq!(player.get_science_count(), 1);
    }

    #[test]
    fn test_invalid_science() {
        let mut player = Player::new(0 as PlayerIndex);

        // Should not add invalid science
        let added = player.add_science(SCIENCE_INVALID);
        assert!(!added);
        assert_eq!(player.get_science_count(), 0);
    }

    #[test]
    fn test_skill_points_modifier() {
        let mut player = Player::new(0 as PlayerIndex);

        // Set a 2x modifier
        player.skill_points_modifier = 2.0;

        player.add_skill_points(100, crate::player::DEFAULT_RANK_LEVEL_LIMIT);

        // REAL_TO_INT_CEIL adds one at this positive integral boundary.
        assert_eq!(player.get_skill_points(), 201);
    }

    fn world_with_ranks(skill_points: &[i32]) -> std::sync::Arc<crate::system::engine_stores::WorldServices> {
        let world = crate::system::engine_stores::new_world_services();
        {
            let mut gameplay = world.common().ini.gameplay_defs.write();
            let ranks = &mut gameplay.rank;
            ranks.init();
            for &skill in skill_points {
                let mut rank = game_engine::common::ini::ini_rank::RankInfo::new();
                rank.skill_points_needed = skill;
                rank.science_purchase_points_granted = 1;
                ranks.add_rank(rank).unwrap();
            }
        }
        world
    }

    #[test]
    fn regular_and_owned_kill_awards_use_cpp_real_to_int_ceil() {
        // Player.cpp:2439 and BaseType.h's fast_float_ceil, not mathematical ceil.
        let world = world_with_ranks(&[0, 1000]);
        let cases = [(100, 1.0, 101), (3, 0.5, 2), (-3, 0.5, -1), (0, 1.0, 0)];
        for (delta, modifier, expected) in cases {
            let mut regular = Player::new_for_world(0, &world);
            let mut killed = Player::new_for_world(1, &world);
            regular.set_skill_points_modifier(modifier);
            killed.set_skill_points_modifier(modifier);

            assert!(!regular.add_skill_points(delta, crate::player::DEFAULT_RANK_LEVEL_LIMIT));
            let rank_store = killed.rank_catalog().store();
            let ranks = rank_store.read();
            let award = killed
                .prepare_owned_kill_skill_award(delta, &ranks, crate::player::DEFAULT_RANK_LEVEL_LIMIT)
                .unwrap();
            assert!(!killed.commit_owned_kill_skill_award(award));
            assert_eq!(regular.get_skill_points(), expected, "regular award {delta} * {modifier}");
            assert_eq!(killed.get_skill_points(), expected, "kill award {delta} * {modifier}");
        }
    }

    #[test]
    fn players_rank_against_their_own_worlds_rank_catalog() {
        // Player.cpp:2437-2458 / 2637-2715 read TheRankInfoStore. Each world's
        // Players read that world's Rank.ini; no world is published here, and
        // the same award on the same player index ranks differently per world.
        let first = world_with_ranks(&[0, 100, 200]);
        let second = world_with_ranks(&[0, 1000]);
        let mut a = Player::new_for_world(0, &first);
        let mut b = Player::new_for_world(0, &second);
        assert_eq!(a.get_skill_points_level_up(), 100);
        assert_eq!(b.get_skill_points_level_up(), 1000);

        assert!(a.add_skill_points(150, crate::player::DEFAULT_RANK_LEVEL_LIMIT));
        assert!(!b.add_skill_points(150, crate::player::DEFAULT_RANK_LEVEL_LIMIT));
        assert_eq!((a.get_rank_level(), a.get_skill_points_level_down(), a.get_skill_points_level_up()), (2, 100, 200));
        assert_eq!((b.get_rank_level(), b.get_skill_points()), (1, 151));

        // Second world caps at its last rank (Player.cpp:2444-2448).
        assert!(b.add_skill_points(5000, crate::player::DEFAULT_RANK_LEVEL_LIMIT));
        assert_eq!((b.get_rank_level(), b.get_skill_points(), b.get_skill_points_level_up()), (2, 1000, Int::MAX));
        assert!(a.add_skill_points(5000, crate::player::DEFAULT_RANK_LEVEL_LIMIT));
        assert_eq!((a.get_rank_level(), a.get_skill_points()), (3, 200));
    }

    #[test]
    fn worldless_player_has_no_rank_catalog() {
        let world = world_with_ranks(&[0, 10]);
        let mut player = crate::system::engine_stores::with_world_services(&world, || Player::new(0));
        // Even under a published world, a Player::new reads no catalog.
        assert_eq!(player.get_skill_points_level_up(), Int::MAX);
        assert!(!player.add_skill_points(50, crate::player::DEFAULT_RANK_LEVEL_LIMIT));
        assert_eq!(player.get_rank_level(), 1);
    }
}

/// Prepared rank ledger change against immutable definitions from its session.
/// Science grants remain explicit obligations, never omitted from a rank change.
pub(crate) struct OwnedKillSkillAward {
    skill_points: Int,
    rank_level: Int,
    level_up: Int,
    level_down: Int,
    science_purchase_points: Int,
}
impl Player {
    /// Initialize only this player's rank ledger from admitted content. The
    /// caller supplies intrinsic points at session startup; restore retains its
    /// saved ledger and must not replay initialization.
    pub(crate) fn initialize_owned_rank_ledger(
        &mut self,
        ranks: &crate::system::rank_info::RankInfoStore,
        intrinsic_points: Int,
    ) -> Result<(), String> {
        let first = ranks
            .get_rank_info(1)
            .ok_or("receiving initial rank definition absent")?;
        if !first.sciences_granted.is_empty() {
            return Err("native initial-rank science callbacks not admitted".into());
        }
        self.rank_level = 1;
        self.skill_points = 0;
        self.level_down = 0;
        self.level_up = ranks
            .get_rank_info(2)
            .map(|r| r.skill_points_needed)
            .unwrap_or(Int::MAX);
        self.science_purchase_points =
            intrinsic_points.wrapping_add(first.science_purchase_points_granted);
        Ok(())
    }

    pub(crate) fn prepare_owned_kill_skill_award(
        &self,
        delta: Int,
        ranks: &crate::system::rank_info::RankInfoStore,
        rank_limit: Int,
    ) -> Result<OwnedKillSkillAward, String> {
        let mut award = OwnedKillSkillAward {
            skill_points: self.skill_points,
            rank_level: self.rank_level,
            level_up: self.level_up,
            level_down: self.level_down,
            science_purchase_points: self.science_purchase_points,
        };
        let delta = game_engine::base_type::real_to_int_ceil(self.skill_points_modifier * delta as Real);
        if delta == 0 {
            return Ok(award);
        }
        let cap = rank_limit.min(ranks.get_rank_level_count() as Int);
        let cap_info = ranks
            .get_rank_info(cap as usize)
            .ok_or("receiving rank cap definition absent")?;
        award.skill_points = self
            .skill_points
            .wrapping_add(delta)
            .min(cap_info.skill_points_needed);
        while award.skill_points >= award.level_up {
            let next = (award.rank_level + 1).min(cap);
            if next <= award.rank_level {
                break;
            }
            let rank = ranks
                .get_rank_info(next as usize)
                .ok_or("receiving rank definition absent")?;
            if !rank.sciences_granted.is_empty() {
                return Err("native rank science-grant callbacks not admitted".into());
            }
            award.science_purchase_points = award
                .science_purchase_points
                .wrapping_add(rank.science_purchase_points_granted)
                .max(0);
            award.skill_points = award.skill_points.max(rank.skill_points_needed);
            award.level_down = rank.skill_points_needed;
            award.level_up = ranks
                .get_rank_info((next + 1) as usize)
                .map(|r| r.skill_points_needed)
                .unwrap_or(Int::MAX);
            award.rank_level = next;
        }
        Ok(award)
    }
    pub(crate) fn commit_owned_kill_skill_award(&mut self, award: OwnedKillSkillAward) -> bool {
        let changed = self.rank_level != award.rank_level;
        self.skill_points = award.skill_points;
        self.rank_level = award.rank_level;
        self.level_up = award.level_up;
        self.level_down = award.level_down;
        self.science_purchase_points = award.science_purchase_points;
        changed
    }
}
