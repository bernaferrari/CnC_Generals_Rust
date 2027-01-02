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
use crate::player::Player;
use crate::scripting::engine::with_script_engine_mut;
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

    /// Reset rank state to defaults (matches C++ Player::resetRank)
    pub(crate) fn reset_rank_impl(&mut self) {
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
                        let instance_lock = instance_arc;
                        if let Ok(instance) = instance_lock.write() {
                            for mut behavior in instance.get_behavior_modules() {
                                if let Ok(mut module_guard) = behavior.access()
                                    && let Some(module) =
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
            if let Ok(engine) = world.scripts().engine().read()
                && let Some(engine) = engine.as_ref() {
                    engine.notify_of_acquired_science(self.get_id() as usize, science);
                }
        } else {
            let _ = with_script_engine_mut(|engine| {
                engine.notify_of_acquired_science(self.get_id() as usize, science);
            });
        }

        true
    }

    fn reset_sciences_impl_for_world(&mut self, world: Option<&crate::system::engine_stores::WorldServices>, frame: u32) {
        // The constructor and template init both reset rank without a borrowed
        // world. Use the player's own receiver unless the caller lent one.
        let owner = world.is_none().then(|| self.owning_world_services()).flatten();
        let world = world.or(owner.as_deref());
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
            if world.is_some() {
                self.add_science_impl_for_world(science, world, frame);
            } else if science != SCIENCE_INVALID && !self.has_science(science) {
                // A detached rank catalog has no objects, UI or script engine.
                self.sciences.push(science);
            }
        }

        // C++ Player.cpp:2497-2498
        // Notify script engine of all acquired sciences
        if let Some(world) = world
            && let Ok(engine) = world.scripts().engine().read()
                && let Some(engine) = engine.as_ref() {
                    for &science in &self.sciences {
                        engine.notify_of_acquired_science(self.get_id() as usize, science);
                    }
                }
    }
}

