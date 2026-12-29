//! Host objects `impl GameLogic` — `destroy_list_bounty`.
//! process_destroy_list and cash bounty. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::super::*;

#[cfg(test)]
#[path = "transport_movement_owner_tests.rs"]
mod transport_movement_owner_tests;

use crate::read_or_recover;

impl GameLogic {
    #[inline]
    pub fn has_pending_destroy_work(&self) -> bool {
        !self.objects_to_destroy.is_empty() || self.objects.failed_retirement_reason().is_some()
    }

    #[inline]
    pub fn process_destroy_list_if_needed(&mut self) {
        self.process_destroy_list_if_needed_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn process_destroy_list_if_needed_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.process_destroy_list_if_needed_with_effects_checked(presentation_effects)
            .expect("native physical Drawable retirement must complete")
    }

    pub(crate) fn process_destroy_list_if_needed_with_effects_checked(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.has_pending_destroy_work() {
            self.process_destroy_list_with_effects_checked(presentation_effects)?;
        }

        Ok(())
    }

    pub fn process_destroy_list(&mut self) {
        self.process_destroy_list_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn process_destroy_list_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.process_destroy_list_with_effects_checked(presentation_effects)
            .expect("native physical Drawable retirement must complete")
    }

    pub(crate) fn process_destroy_list_with_effects_checked(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.work.object_lifecycle_callback_depth += 1;
        let result = self.process_destroy_list_body_with_effects_checked(presentation_effects);
        self.work.object_lifecycle_callback_depth -= 1;
        result
    }

    fn process_destroy_list_body_with_effects_checked(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        let mut retired_path_blockers: Vec<Box<Object>> = Vec::new();
        let mut destroyed_bridge = false;
        let mut rubble_stamps: Vec<(glam::Vec3, i32)> = Vec::new();
        while let Some(event) = self.objects_to_destroy.pop_front() {
            if !event.needs_death_effects() {
                match self.finish_direct_object_removal_checked(event.id, presentation_effects) {
                    Ok(Some(obj)) => {
                        if obj.is_kind_of(KindOf::Bridge) || obj.is_kind_of(KindOf::BridgeTower) {
                            destroyed_bridge = true;
                        } else if obj.is_kind_of(KindOf::Structure)
                            || obj.thing().template.geometry.fence_width > 0.0
                        {
                            retired_path_blockers.push(obj);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        // Terminal failure retains the event for diagnostics,
                        // never replays callbacks or restores a live lookup.
                        self.objects_to_destroy.push_front(event);
                        return Err(error);
                    }
                }
                continue;
            }
            self.special_ops.tactical_powers.pending_special_abilities.remove(&event.id);
            self.special_ops.tactical_powers.pending_special_abilities
                .retain(|_, ability| ability.target_id() != event.id);

            self.cancel_all_production(event.id);
            // Authored Die callbacks already ran in module order. Physical
            // retirement, including after load, must not emit them again.
            if self.objects.get(&event.id).is_some_and(|object| {
                object.thing().template.modules.native_die_declarations.is_none()
            }) {
                self.maybe_apply_eject_pilot_die_with_effects(
                    event.id, None, None, presentation_effects,
                )?;
            }

            // C++ Object::onDie RECONSTRUCTING (lost rebuild → hole).
            let handled_recon =
                self.handle_reconstructing_death_with_effects(event.id, presentation_effects)?;
            // C++ RebuildHoleExposeDie residual. Primary peel is death-start
            // in mark_object_for_destruction; this is the snapshot fallback.
            // maybe_spawn_rebuild_hole is idempotent via rebuild_hole.spawner_id.
            if !handled_recon {
                let _ = self.maybe_spawn_rebuild_hole_with_effects(event.id, presentation_effects);
            }

            // Only detached template-only callers own the legacy drop path.
            let (crate_data, death_pos_pre, death_team_pre, last_src) =
                if let Some(o) = self.objects.get(&event.id).filter(|object| {
                    object.thing().template.modules.native_die_declarations.is_none()
                }) {
                    (
                        o.thing().template.destruction.create_crate_data.clone(),
                        o.get_position(),
                        o.team,
                        o.condition.damage.last_damage_source,
                    )
                } else {
                    (Vec::new(), glam::Vec3::ZERO, Team::Neutral, None)
                };
            if !crate_data.is_empty() {
                let _ = self.try_create_crates_on_die_with_effects(
                    event.id,
                    death_pos_pre,
                    death_team_pre,
                    &crate_data,
                    last_src,
                    presentation_effects,
                );
            }

            // C++ FireWeaponWhenDeadBehavior::onDie.
            self.apply_fire_weapon_when_dead_with_effects(event.id, presentation_effects)?;

            // Defensive admission for residual after-death queue producers;
            // ordinary onDie/onDelete already consumed this registered latch.
            let _ = self.unregister_tunnel_containment_with_effects(event.id, presentation_effects);
            self.finish_building_sound(event.id);
            if let Some(cid) = self
                .objects
                .get(&event.id)
                .and_then(|object| object.transit.contained_by)
                .filter(|cid| {
                    self.objects.get(cid).is_some_and(|container| {
                        container.thing().template.transport.contain_module.kind
                            == crate::game_logic::ContainModuleKind::RailedTransport
                    })
                })
                && let Err(error) =
                    self.railed_remove_contained_with_effects(cid, event.id, presentation_effects)
            {
                self.objects_to_destroy.push_front(event);
                return Err(generals_sim::GameLogicError::Configuration(error));
            }
            // CaveContain::removeFromContain runs while the dying rider is
            // still installed: onRemoving and onRemovedFrom need that object.
            if self
                .economy
                .infrastructure
                .cave_system
                .index_holding_unit(event.id)
                .is_some()
                && let Some((entrance, birth)) = self.objects.get(&event.id).and_then(|rider| {
                    rider.transit.contained_by.map(|entrance| {
                        (entrance, std::sync::Arc::downgrade(&rider.display.visual_draw_identity_token))
                    })
                })
            {
                if let Err(error) =
                    self.exit_cave_unit_with_effects(event.id, entrance, presentation_effects)
                {
                    self.objects_to_destroy.push_front(event);
                    return Err(error);
                }
                if !self.objects.get(&event.id).is_some_and(|rider| {
                    birth.ptr_eq(&std::sync::Arc::downgrade(
                        &rider.display.visual_draw_identity_token,
                    ))
                }) {
                    continue;
                }
            }
            let retired =
                match self.take_object_for_physical_retirement(event.id, presentation_effects) {
                    Ok(object) => object,
                    Err(error) => {
                        self.objects_to_destroy.push_front(event);
                        return Err(error);
                    }
                };
            if let Some(obj) = retired {
                // A DockUpdate queue is module-owned; discard it with the
                // owning dock Object rather than retaining a dead ObjectId.
                self.remove_host_dock_approach_queue(event.id, obj.work.docking.active_docker);
                // C++ contain onRemoving when the occupant dies: leave the
                // garrison list and free this unit's FIREPOINT/STATION slot.
                if let Some(cid) = obj.transit.contained_by {
                    let is_garrison = self
                        .objects
                        .get(&cid)
                        .is_some_and(|c| c.is_garrison_contain());
                    if let Some(container) = self.objects.get_mut(&cid) {
                        let _ = container.remove_occupant_with_partition_owner(
                            event.id,
                            &mut self.events.ownership_events,
                            &mut self.partition_manager,
                        );
                    }
                    if is_garrison {
                        self.recalc_garrison_apparent_controller_with_effects(cid, presentation_effects)?;
                    }
                }
                // C++ TunnelTracker::removeFromContain on occupant death.
                // Any non-container death (splash, scripts) must free the slot.
                if let Some(player_id) = self.economy.infrastructure.tunnel_network.player_holding_unit(event.id) {
                    let exit_at = obj.transit.contained_by.unwrap_or(event.id);
                    let _ = self
                        .economy.infrastructure.tunnel_network
                        .record_exit(player_id, event.id, exit_at);
                }
                // Combat particle: death → registry entry (explosion + smoke).
                // PresentationFrame / client can observe systems after the kill.
                let death_pos = obj.get_position();
                let is_structure = obj.is_kind_of(KindOf::Structure);
                let is_bridge =
                    obj.is_kind_of(KindOf::Bridge) || obj.is_kind_of(KindOf::BridgeTower);
                let is_fence = obj.thing().template.geometry.fence_width > 0.0;
                if is_bridge {
                    destroyed_bridge = true;
                } else if is_structure && !self.rules.motion_rules.enhanced() {
                    // Enhanced: nobody has to walk around a ruin.
                    let gs = self.pathfinding_system.grid.grid_size();
                    let r = ((obj.display.selection_radius / gs.max(1.0)).ceil() as i32)
                        .max(1)
                        .min(4);
                    rubble_stamps.push((death_pos, r));
                }
                let victim_team = obj.team;
                // C++ Object::onDie EVA/fake-radar loss notification ran at
                // death-start through the sim-owned post-team phase. Physical
                // retirement must not replay it for deferred or restored deaths.
                let frame = self.timing.frame;
                let death_type = obj.status.death.kind;
                let skip_generic_death_fx = obj
                    .life.slow_death
                    .as_ref()
                    .map(|s| s.has_authored_phase_fx())
                    .unwrap_or(false)
                    // C++ has no generic death explosion: an authored FXListDie
                    // module owns the death visual when present.
                    || obj.life.demise.fx_list_die.is_some();
                if !skip_generic_death_fx {
                    let _ = self.weapons.combat_particles.spawn_death_fx_for_type(
                        death_pos,
                        frame,
                        event.id,
                        is_structure,
                        victim_team,
                        death_type,
                    );
                }

                // C++ death audio is DamageFX + FXList Sound nuggets.
                // Never invent UnitDie / BuildingDie / UnitDieBurned.

                // Containment onDie completed while this object was installed.
                // Physical removal never replays passenger damage or teardown.

                // China Nuclear Tanks FireWeaponWhenDead: dual-radius + radiation.
                // Fail-closed: not full exclusive module / Nuclear*Locomotor visual matrix.
                {
                    use crate::game_logic::host_nuclear_tanks::{
                        has_nuclear_tanks_upgrade, is_nuclear_tanks_eligible,
                        is_nuke_general_nuclear_tanks,
                    };
                    if !obj.life.death_effects.fire_weapon_when_dead_fired
                        && obj.thing().template.modules.native_die_declarations.is_none()
                        && obj.plays(crate::game_logic::Role::NuclearTank)
                        && has_nuclear_tanks_upgrade(&obj.armament.upgrades.applied_upgrades)
                    {
                        let nuke_gen = obj.plays(crate::game_logic::Role::NukeGeneral);
                        self.apply_nuclear_tanks_death_detonation_at_with_effects(
                            event.id,
                            obj.team,
                            death_pos,
                            nuke_gen,
                            presentation_effects,
                        )?;
                    }
                }

                // GLA Rebel BoobyTrap: structure death detonates trap.
                // C++ Object::checkAndDetonateBoobyTrap(NULL) on die path.
                if obj.status.booby_trapped {
                    self.detonate_booby_trap_at_with_effects(
                        event.id,
                        death_pos,
                        None,
                        false,
                        true,
                        presentation_effects,
                    )?;
                }

                log::debug!(
                    "Destroyed object {} ({})",
                    event.id,
                    obj.get_template().name
                );

                self.clear_removed_object_references(event.id);
                if !is_bridge && (is_structure || is_fence) {
                    retired_path_blockers.push(obj);
                }
            }
        }

        if destroyed_bridge {
            // Bridge span retirement can alter reserved bridge layers; rebuild
            // the static path/LOS mask while preserving reserved bridge slots.
            self.sync_structure_path_blocks();
            for (pos, radius) in rubble_stamps {
                self.pathfinding_system.stamp_rubble_at_world(pos, radius);
            }
        } else if !retired_path_blockers.is_empty() {
            // C++ Pathfinder::removeObjectFromPathfindMap: incrementally clear
            // only each retired structure's own footprint cells (O(footprint))
            // rather than re-sampling every terrain/water cell on the map.
            let ground_owner = self.services.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            for obj in &retired_path_blockers {
                self.pathfinding_system
                    .unclassify_and_pinch_object(obj, &ground_source);
                if obj.is_kind_of(KindOf::DefensiveWall) {
                    self.pathfinding_system.remove_wall_from_object(obj);
                }
            }
            drop(ground_loan);
            for (pos, radius) in rubble_stamps {
                self.pathfinding_system.stamp_rubble_at_world(pos, radius);
            }
        }

        Ok(())
    }

    /// C++ Object::scoreTheKill playable-side + KINDOF_IGNORED_IN_GUI gate.
    pub(in super::super) fn score_the_kill_victim_counts(&self, victim: &Object) -> bool {
        if victim.is_kind_of(KindOf::IgnoredInGui) {
            return false;
        }
        if let Some(player_id) = self.player_owner_for_host_object(victim) {
            return self.player_is_playable_side(player_id);
        }
        // Unowned Neutral is civilian / observer leftover.
        victim.team != Team::Neutral
    }

    /// C++ `Player::isPlayableSide` — `PlayerTemplate::m_playableSide` only.
    /// Slot display names are never consulted.
    pub(in super::super) fn player_is_playable_side(&self, player_id: u32) -> bool {
        let Some(player) = self.roster.players.get(&player_id) else {
            return false;
        };
        if let Some(template) = self.resolved_player_template(player_id) {
            return template.is_playable_side();
        }
        if let Some(ident) = self.player_template_identity(player_id) {
            return crate::game_logic::host_faction_skirmish::find_player_template_info(
                &ident.template_name,
            )
            .map(|residual| residual.playable)
            .unwrap_or(false);
        }
        // Unbound host slot: C++ `Player::init` always has a template.
        // FactionAmerica/China/GLA are PlayableSide=Yes; Civilian is No.
        match player.team {
            Team::USA | Team::China | Team::GLA => true,
            Team::Neutral => false,
        }
    }

    /// Set cash bounty percent on a player (residual / tests).
    /// Raises percent only (C++ CashBountyPower set if higher).
    pub fn set_player_cash_bounty(&mut self, player_id: u32, percent: f32) -> bool {
        let Some(player) = self.roster.players.get_mut(&player_id) else {
            return false;
        };
        player.set_cash_bounty(percent);
        self.economy.income.cash_bounty
            .record_bounty_set(player.cash_bounty_percent);
        true
    }

    #[cfg(test)]
    /// Force-set cash bounty percent (tests / load restore).
    pub fn force_set_player_cash_bounty(&mut self, player_id: u32, percent: f32) -> bool {
        let Some(player) = self.roster.players.get_mut(&player_id) else {
            return false;
        };
        player.force_set_cash_bounty(percent);
        self.economy.income.cash_bounty
            .record_bounty_set(player.cash_bounty_percent);
        true
    }

    /// Authored `CashBountyPowerModuleData::m_defaultBounty` for one module
    /// (CashBountyPower.cpp:124-140 findBounty); `None` for other subclasses.
    fn cash_bounty_module_percent(
        module: &crate::game_logic::SpecialPowerModuleMetadata,
    ) -> Option<f32> {
        (module.module_kind == crate::game_logic::SpecialPowerModuleKind::CashBountyPower)
            .then(|| module.cash_bounty.unwrap_or(0.0))
    }

    /// C++ setCashBounty-if-higher shared by both CashBountyPower entry points
    /// (CashBountyPower.cpp:117-118, 152-153).
    fn raise_player_cash_bounty(&mut self, player_id: u32, bounty: f32) {
        let current = self
            .roster.players
            .get(&player_id)
            .map(|player| player.cash_bounty_percent);
        if current.is_some_and(|current| bounty > current) {
            self.set_player_cash_bounty(player_id, bounty);
        }
    }

    /// C++ Player::addScience (Player.cpp:2513-2540): every owned
    /// SpecialPowerModule whose RequiredScience is the added science runs
    /// onSpecialPowerCreation; CashBountyPower raises the player's bounty.
    pub fn apply_cash_bounty_for_added_science(&mut self, player_id: u32, science_name: &str) {
        let mut bounties = Vec::new();
        for object in self.objects.registered_values() {
            if !self.object_owned_by_player(object, player_id) {
                continue;
            }
            bounties.extend(
                object
                    .thing()
                    .template
                    .powers.special_power_modules
                    .iter()
                    .filter(|module| {
                        module
                            .required_science
                            .as_deref()
                            .is_some_and(|required| required.eq_ignore_ascii_case(science_name))
                    })
                    .filter_map(Self::cash_bounty_module_percent),
            );
        }
        for bounty in bounties {
            self.raise_player_cash_bounty(player_id, bounty);
        }
    }

    /// C++ CashBountyPower::onObjectCreated (CashBountyPower.cpp:111-120):
    /// this object's modules apply only if the controller already has the
    /// module's RequiredScience (SCIENCE_INVALID is never owned).
    pub fn apply_cash_bounty_on_object_created(&mut self, object_id: ObjectId) {
        let Some(object) = self.objects.get(&object_id) else {
            return;
        };
        let Some(player_id) = self.player_owner_for_host_object(object) else {
            return;
        };
        let Some(player) = self.roster.players.get(&player_id) else {
            return;
        };
        let bounties: Vec<f32> = object
            .thing()
            .template
            .powers.special_power_modules
            .iter()
            .filter(|module| {
                module.required_science.as_deref().is_some_and(|required| {
                    player
                        .unlocked_sciences
                        .iter()
                        .any(|owned| owned.eq_ignore_ascii_case(required))
                })
            })
            .filter_map(Self::cash_bounty_module_percent)
            .collect();
        for bounty in bounties {
            self.raise_player_cash_bounty(player_id, bounty);
        }
    }

    #[cfg(test)]
    /// Total residual cash credited via kill bounty (observability).
    pub fn cash_bounty_earned_total(&self) -> u32 {
        self.economy.income.cash_bounty.bounty_earned_total
    }

    pub fn cash_bounty_registry(
        &self,
    ) -> &crate::game_logic::host_cash_bounty::HostCashBountyRegistry {
        &self.economy.income.cash_bounty
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::game_logic::{
        GameLogic, KindOf, ObjectId, Player, PlayerTemplateIdentity, Team, ThingTemplate,
    };

    fn setup_two_tunnels_and_rider() -> (GameLogic, ObjectId, ObjectId, ObjectId, u32) {
        let mut logic = GameLogic::new();
        logic
            .roster.players
            .insert(0, Player::new(0, Team::GLA, "GLA", true));
        let mut tn = ThingTemplate::new("GLATunnelNetwork");
        // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
        tn.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
        tn.add_kind_of(KindOf::Structure).set_health(1000.0);
        tn.construction.build_cost.supplies = 800;
        logic.definitions.templates.insert("GLATunnelNetwork".into(), tn);
        let mut rebel = ThingTemplate::new("GLARebel");
        rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("GLARebel".into(), rebel);

        let t1 = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                glam::Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("t1");
        let t2 = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                glam::Vec3::new(80.0, 0.0, 0.0),
            )
            .expect("t2");
        let uid = logic
            .create_object("GLARebel", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
            .expect("rider");
        if let Some(o) = logic.host_object_mut(t1) {
            o.set_status_under_construction(false);
            o.work.construction.percent = 1.0;
            let _ = o.add_occupant(uid);
        }
        if let Some(o) = logic.host_object_mut(t2) {
            o.set_status_under_construction(false);
            o.work.construction.percent = 1.0;
        }
        if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(uid) {
            u.set_contained_by_with_partition_owner(Some(t1), true, fixture_partition_u);
        }
        // C++ TunnelContain uses the admitted controlling player's tracker.
        // A faction sentinel is a different pool from the actual owner.
        let key = logic
            .host_object(t1)
            .expect("admitted entrance")
            .tunnel_system_key();
        assert_eq!(logic.host_object(t2).unwrap().tunnel_system_key(), key);
        assert!(
            logic
                .host_object(t1)
                .unwrap()
                .is_tunnel_network_style_container()
        );
        assert!(
            logic
                .host_object(t2)
                .unwrap()
                .is_tunnel_network_style_container()
        );
        logic.economy.infrastructure.tunnel_network.on_tunnel_created(key, t1);
        logic.economy.infrastructure.tunnel_network.on_tunnel_created(key, t2);
        assert!(logic.economy.infrastructure.tunnel_network.record_enter(key, uid, t1));
        (logic, t1, t2, uid, key)
    }

    #[test]
    fn tunnel_on_die_keeps_shared_pool_when_another_entrance_lives() {
        // C++ TunnelContain.cpp:326 onDie — no OpenContain eject.
        let (mut logic, t1, t2, uid, key) = setup_two_tunnels_and_rider();
        let origin = logic
            .host_object(uid)
            .map(|o| o.get_position())
            .expect("pos");
        let _ = logic.mark_object_for_destruction(t1, None);
        logic.process_destroy_list();
        assert!(
            logic.economy.infrastructure.tunnel_network.is_in_network(key, uid),
            "occupant must stay in the shared pool"
        );
        let u = logic.host_object(uid).expect("rider lives");
        assert!(u.is_alive());
        assert!(!u.status.destroyed);
        assert_eq!(
            u.transit.contained_by,
            Some(t2),
            "ContainedBy remaps to remaining tunnel"
        );
        let p = u.get_position();
        assert!(
            (p.x - origin.x).abs() < 0.01 && (p.z - origin.z).abs() < 0.01,
            "must not spill at rubble"
        );
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 1);
    }

    #[test]
    fn tunnel_on_die_remaps_to_oldest_registered_entrance() {
        // C++ TunnelTracker.cpp:201 m_tunnelIDs.front() after remove.
        let (mut logic, t1, t2, uid, key) = setup_two_tunnels_and_rider();
        let t3 = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                glam::Vec3::new(160.0, 0.0, 0.0),
            )
            .expect("t3");
        if let Some(o) = logic.host_object_mut(t3) {
            o.set_status_under_construction(false);
            o.work.construction.percent = 1.0;
        }
        assert_eq!(logic.host_object(t3).unwrap().tunnel_system_key(), key);
        logic.economy.infrastructure.tunnel_network.on_tunnel_created(key, t3);
        let _ = logic.mark_object_for_destruction(t1, None);
        logic.process_destroy_list();
        let u = logic.host_object(uid).expect("rider lives");
        assert_eq!(
            u.transit.contained_by,
            Some(t2),
            "oldest surviving registered entrance, not later scan hit"
        );
        let _ = t3;
    }

    #[test]
    fn tunnel_on_die_remap_restarts_time_for_full_heal() {
        // C++ Object::onContainedBy restamps m_containedByFrame.
        let (mut logic, t1, _t2, uid, _key) = setup_two_tunnels_and_rider();
        logic.economy.infrastructure.tunnel_network.stamp_contained_by_frame(uid, 0);
        logic.timing.frame = 40;
        let _ = logic.mark_object_for_destruction(t1, None);
        logic.process_destroy_list();
        assert_eq!(
            logic.economy.infrastructure.tunnel_network.contained_by_frame(uid),
            Some(40),
            "remap must restart TimeForFullHeal"
        );
    }

    #[test]
    fn last_tunnel_die_cave_in_kills_pool() {
        // C++ TunnelTracker.cpp:192-197 last tunnel destroyObject all contained.
        let (mut logic, t1, t2, uid, key) = setup_two_tunnels_and_rider();
        let _ = logic.mark_object_for_destruction(t1, None);
        logic.process_destroy_list();
        assert!(logic.economy.infrastructure.tunnel_network.is_in_network(key, uid));
        let _ = logic.mark_object_for_destruction(t2, None);
        logic.process_destroy_list();
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 0);
        assert_eq!(logic.economy.infrastructure.tunnel_network.cave_ins, 1);
        assert_eq!(logic.economy.infrastructure.tunnel_network.cave_in_kills, 1);
        let dead = logic.host_object(uid);
        assert!(
            dead.is_none() || dead.is_some_and(|o| o.status.destroyed || !o.is_alive()),
            "cave-in must kill remaining pool"
        );
    }

    #[test]
    fn bunker_buster_record_exit_removes_tunnel_pool() {
        // C++ TunnelContain.cpp:95 harmAndForceExitAllContained + record_exit.
        let (mut logic, t1, _t2, uid, key) = setup_two_tunnels_and_rider();
        let (kills, _, _) = logic.apply_bunker_buster_to_target(t1, Team::USA, 100.0, None).unwrap();
        assert!(kills >= 1);
        assert!(
            !logic.economy.infrastructure.tunnel_network.is_in_network(key, uid),
            "bunker-buster must record_exit the shared pool occupant"
        );
    }

    #[test]
    fn bunker_buster_uses_the_receiving_occupant_damage_weapon() {
        use crate::game_logic::host_bunker_buster::BUNKER_BUSTER_OCCUPANT_WEAPON;
        use generals_sim::{damage::DamageType, weapon::WeaponDefinition};

        let (mut armed, target, _, rider, key) = setup_two_tunnels_and_rider();
        let (mut unarmed, peer_target, _, peer_rider, peer_key) = setup_two_tunnels_and_rider();
        assert_eq!((target, rider, key), (peer_target, peer_rider, peer_key));
        for world in [&mut armed, &mut unarmed] {
            let body = &mut world.host_object_mut(rider).unwrap().active_body_ledger.health;
            body.maximum = 250.0;
            body.current = 250.0;
        }
        let mut weapon = WeaponDefinition::new(BUNKER_BUSTER_OCCUPANT_WEAPON.into());
        weapon.damage_type = DamageType::Unresistable;
        armed.admit_weapon_content_snapshot(vec![(weapon.name.clone(), weapon)], &[]).unwrap();

        let (kills, _, _) = unarmed.with_own_services(|| {
            armed.apply_bunker_buster_to_target(target, Team::USA, 100.0, None)
        }).unwrap();
        assert_eq!(kills, 0);
        assert!(armed.host_object(rider).unwrap().is_alive());
        assert!(!armed.economy.infrastructure.tunnel_network.is_in_network(key, rider));
        assert!(unarmed.economy.infrastructure.tunnel_network.is_in_network(key, rider));

        let (kills, _, _) = armed.with_own_services(|| {
            unarmed.apply_bunker_buster_to_target(target, Team::USA, 100.0, None)
        }).unwrap();
        assert_eq!(kills, 1);
        assert!(!unarmed.economy.infrastructure.tunnel_network.is_in_network(key, rider));
    }

    #[test]
    fn tunnel_occupant_immune_to_entrance_splash() {
        // C++ Weapon.cpp dealDamageInternal partition-world only.
        let (mut logic, t1, _t2, uid, key) = setup_two_tunnels_and_rider();
        logic
            .roster.players
            .insert(1, Player::new(1, Team::USA, "USA", true));
        let mut gun = ThingTemplate::new("SplashGun");
        gun.add_kind_of(KindOf::Vehicle).set_health(100.0);
        logic.definitions.templates.insert("SplashGun".into(), gun);
        let gun_id = logic
            .create_object("SplashGun", Team::USA, glam::Vec3::new(-80.0, 0.0, 0.0))
            .expect("gun");
        let hp_before = logic.host_object(uid).unwrap().active_body_ledger.health.current;
        let _hits = logic.apply_instant_hit_splash_at(
            glam::Vec3::new(0.0, 0.0, 0.0),
            500.0,
            500.0,
            50.0,
            80.0,
            gun_id,
            Team::USA,
            t1,
            None,
        ).unwrap();
        let rider = logic.host_object(uid).expect("rider lives");
        assert!(
            rider.is_alive(),
            "tunnel occupant must survive entrance splash"
        );
        assert_eq!(rider.active_body_ledger.health.current, hp_before);
        assert!(logic.economy.infrastructure.tunnel_network.is_in_network(key, uid));
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 1);
    }

    #[test]
    fn tunnel_occupant_death_frees_shared_slot() {
        // C++ removeFromContain → TunnelTracker::removeFromContain.
        let (mut logic, _t1, _t2, uid, key) = setup_two_tunnels_and_rider();
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 1);
        let _ = logic.mark_object_for_destruction(uid, None);
        logic.process_destroy_list();
        assert!(
            !logic.economy.infrastructure.tunnel_network.is_in_network(key, uid),
            "dead occupant must leave the shared MaxTunnelCapacity pool"
        );
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 0);
    }

    #[test]
    fn tunnel_death_callback_precedes_deferred_removal_and_is_once_only() {
        let (mut logic, first, second, rider, key) = setup_two_tunnels_and_rider();
        logic.timing.frame = 40;
        // Explicitly admit a supported owner-local death continuation. The
        // callback phase must not depend on guessed name/kind topple admission.
        for entrance in [first, second] {
            let mut continuation =
                crate::game_logic::host_structure_topple::HostStructureToppleData::default();
            let mut client_random =
                game_engine::common::random_value::RandomState::default();
            continuation.begin(40, 1.0, 0.0, 0, &mut client_random);
            logic
                .host_object_mut(entrance)
                .unwrap()
                .display.collapse.structure_topple_data = Some(Box::new(continuation));
        }
        let before = logic.economy.infrastructure.tunnel_network.tunnels_destroyed;
        let _ = logic.mark_object_for_destruction(first, None);
        let dying = logic
            .host_object(first)
            .expect("entrance stays installed during onDie");
        assert!(dying.status.death.started);
        // The explicitly admitted continuation retains the entrance, while
        // its synchronous TunnelContain callback has already completed.
        assert!(
            dying
                .display.collapse.structure_topple_data
                .as_ref()
                .is_some_and(|data| data.is_active())
        );
        assert!(!logic.economy.infrastructure.tunnel_network.tunnel_ids_for(key).contains(&first));
        assert_eq!(logic.economy.infrastructure.tunnel_network.tunnel_ids_for(key), &[second]);
        assert_eq!(logic.host_object(rider).unwrap().transit.contained_by, Some(second));
        assert_eq!(logic.economy.infrastructure.tunnel_network.contained_by_frame(rider), Some(40));
        assert_eq!(logic.economy.infrastructure.tunnel_network.tunnels_destroyed, before + 1);
        logic.process_destroy_list();
        assert!(
            logic.host_object(first).is_some(),
            "callbacks must precede deferred physical removal"
        );
        let _ = logic.mark_object_for_destruction(first, None);
        let _ = logic.destroy_object(first);
        logic.process_destroy_list();
        assert!(logic.host_object(first).is_none());
        assert_eq!(logic.economy.infrastructure.tunnel_network.tunnels_destroyed, before + 1);
        assert_eq!(logic.economy.infrastructure.tunnel_network.cave_ins, 0);
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 1);

        let _ = logic.mark_object_for_destruction(second, None);
        assert!(logic.host_object(second).unwrap().status.death.started);
        assert!(logic.economy.infrastructure.tunnel_network.tunnel_ids_for(key).is_empty());
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 0);
        assert_eq!(logic.economy.infrastructure.tunnel_network.tunnels_destroyed, before + 2);
        assert_eq!(logic.economy.infrastructure.tunnel_network.cave_ins, 1);
        // C++ TunnelTracker::destroyObject calls destroyObject, not body damage.
        let child = logic
            .host_object(rider)
            .expect("queued child stays installed until removal");
        assert!(child.status.destroyed);
        assert!(!child.status.death.started);
        assert_eq!(child.transit.contained_by, None);
        let _ = logic.mark_object_for_destruction(second, None);
        let _ = logic.destroy_object(second);
        logic.process_destroy_list();
        assert!(logic.host_object(second).is_none());
        assert!(logic.host_object(rider).is_none());
        assert_eq!(logic.economy.infrastructure.tunnel_network.tunnels_destroyed, before + 2);
        assert_eq!(logic.economy.infrastructure.tunnel_network.cave_ins, 1);
        assert_eq!(logic.economy.infrastructure.tunnel_network.contain_count(key), 0);
    }

    #[test]
    fn bounty_uses_victim_calc_cost_to_build_and_money_earned() {
        // C++ Player.cpp:2409-2416 calcCostToBuild + addMoneyEarned.
        let mut logic = GameLogic::new();
        let mut killer = Player::new(0, Team::USA, "USA", true);
        killer.cash_bounty_percent = 0.20;
        killer.resources.supplies = 1_000;
        logic.add_player(killer);
        let mut victim = Player::new(2, Team::GLA, "GLA", true);
        victim.map_side.handicap_build_cost_generic = 0.80;
        logic.add_player(victim);
        let mut tank = ThingTemplate::new("TestTank");
        tank.add_kind_of(KindOf::Vehicle).set_health(100.0);
        tank.construction.build_cost.supplies = 600;
        logic.definitions.templates.insert("TestTank".into(), tank);

        let cost = logic.modified_build_cost_supplies(2, "TestTank", 600);
        assert_eq!(cost, 480, "handicap 0.8 * 600");
        let bounty = {
            let (player, economy_events) = logic.player_and_economy_events_mut(0).unwrap();
            player.do_bounty_for_kill(cost, economy_events)
        };
        // Player.cpp:2410 REAL_TO_INT_CEIL(480 * 0.2f): the retail PC24
        // fast_float_ceil (BaseType.h) lands one above the integral 96.
        assert_eq!(bounty, 97);
        let usa = logic.get_player(0).expect("usa");
        assert_eq!(usa.statistics.money_earned(), 97);
        assert_eq!(usa.resources.supplies, 1_097);
        assert_eq!(usa.calculate_score() as u32, 97);
    }

    pub(super) fn setup_zero_damage_transport(
        airborne: bool,
        hull: glam::Vec3,
    ) -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        crate::game_logic::containment_audio_test_support::admit(
            &mut logic,
            r#"
Object TestAmphibTransport
 KindOf = VEHICLE
 SoundExit = ScatterExit
 Behavior = TransportContain ContainTag
  Slots = 5
 End
 Body = ActiveBody BodyTag
  MaxHealth = 200
  InitialHealth = 200
 End
End
Object TestInfantry
 KindOf = INFANTRY
 SoundFallingFromPlane = ScatterFalling
 Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
 End
End
"#,
        );
        let mut t = logic.definitions.templates.remove("TestAmphibTransport").unwrap();
        t.add_kind_of(KindOf::Vehicle).set_health(200.0);
        t.transport.contain_module = crate::game_logic::ContainModuleMetadata {
            kind: crate::game_logic::ContainModuleKind::Transport,
            slots: Some(5),
            ..Default::default()
        };
        logic.definitions.templates.insert("TestAmphibTransport".into(), t);
        let mut p = logic.definitions.templates.remove("TestInfantry").unwrap();
        p.add_kind_of(KindOf::Infantry).set_health(100.0);
        p.set_authored_ai_update_interface(Some(true));
        p.locomotion.authored_locomotor_sets =
            Some(
                vec![crate::game_logic::host_upgrade_module::AuthoredLocomotorSet {
            kind: crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Normal,
            members: vec!["BasicHumanLocomotor".into()],
        }],
            );
        logic.definitions.templates.insert("TestInfantry".into(), p);

        let transport = logic
            .create_object("TestAmphibTransport", Team::USA, hull)
            .expect("transport");
        if let Some(c) = logic.host_object_mut(transport) {
            c.status.airborne_target = airborne;
            if airborne {
                c.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
            }
        }
        let rider = logic
            .create_object(
                "TestInfantry",
                Team::USA,
                hull + glam::Vec3::new(1.0, 0.0, 0.0),
            )
            .expect("rider");
        if let Some((r, fixture_partition_r)) = logic.host_object_and_partition_mut(rider) {
            r.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
            r.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_r);
        }
        assert!(
            logic
                .host_object_mut(transport)
                .unwrap()
                .add_occupant(rider)
        );
        (logic, transport, rider)
    }

    #[test]
    fn transport_death_kills_riders_not_free_to_exit() {
        // Amphibious / out-of-grid hull — infantry cannot stand → kill.
        let (mut logic, transport, rider) =
            setup_zero_damage_transport(false, glam::Vec3::new(10_000.0, 0.0, 10_000.0));
        let _ = logic.mark_object_for_destruction(transport, None);
        logic.process_destroy_list();
        let r = logic.host_object(rider);
        let dead = r.is_none() || r.is_some_and(|o| !o.is_alive() || o.status.destroyed);
        assert!(
            dead,
            "invalid-terrain transport death must kill riders, not dump them alive"
        );
    }

    #[test]
    fn airborne_transport_death_ejects_riders_alive() {
        // C++ isSpecificRiderFreeToExit: airborne hull always returns TRUE.
        let (mut logic, transport, rider) =
            setup_zero_damage_transport(true, glam::Vec3::new(10_000.0, 40.0, 10_000.0));
        let _ = logic.mark_object_for_destruction(transport, None);
        logic.process_destroy_list();
        let r = logic.host_object(rider).expect("rider stays in world");
        assert!(r.is_alive(), "airborne hull must eject living riders");
        assert!(!r.status.destroyed);
        assert!(r.transit.contained_by.is_none());
    }

    #[test]
    fn transport_death_scatters_survivors_when_damage_percent_below_100() {
        // Technical-style 10% DamagePercentToUnits
        // survivors use leftover scatterToNearbyPosition, not the Idle 8-unit ring.
        let hull = glam::Vec3::new(10_000.0, 40.0, 10_000.0);
        let (mut logic, transport, rider) = setup_zero_damage_transport(true, hull);
        use crate::game_logic::containment_audio_test_support as audio;
        let mut output = audio::manager(&["ScatterExit", "ScatterFalling"]);
        logic.timing.frame = 42;
        if let Some(c) = logic.host_object_mut(transport) {
            c.transit.passengers.is_technical_transport = true;
        }
        // OpenContain uses the live container GeometryInfo, not its immutable
        // template defaults. Install the intended cylinder on that actor.
        logic.set_fixture_object_geometry(
            transport,
            crate::game_logic::HostGeometryInfo {
                geom_type: crate::game_logic::HostGeometryType::Cylinder,
                is_small: false,
                height: 10.0,
                major_radius: 10.0,
                minor_radius: 10.0,
                authored: true,
            }
            .to_host_geometry(),
        );
        if let Some(r) = logic.host_object_mut(rider) {
            r.active_body_ledger.health.current = 100.0;
            r.active_body_ledger.max_health = 100.0;
            r.orders.next_mood_check_time = 9999;
            r.orders.randomly_offset_mood_check = false;
        }
        let _ = logic.mark_object_for_destruction_with_effects(
            transport,
            None,
            &mut crate::game_logic::ScriptPresentationEffects {
                audio: Some(&mut output),
                ..Default::default()
},
        );
        logic.process_destroy_list_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects {
                audio: Some(&mut output),
                ..Default::default()
},
        );
        let r = logic.host_object(rider).expect("survivor stays in world");
        assert!(
            r.is_alive(),
            "10% DamagePercentToUnits must leave a survivor"
        );
        assert!(!r.status.destroyed);
        assert!(r.transit.contained_by.is_none());
        // TransportContain.cpp389-393 scatters with aiMoveToPosition
        // (AI_MOVE_TO, AIUpdate.cpp:2864-2894); wakeUpAndAttemptToTarget only
        // resets an idle rider's mood timer.
        assert_eq!(r.ai_state(), crate::game_logic::AIState::Moving);
        assert_eq!(r.motion.blocking.ignored_obstacle_id, Some(transport));
        assert_eq!(r.motion.collision.collision_interaction.ignore_collisions_with, Some(transport));
        let pos = r.get_position();
        assert!(
            (pos - hull).length() < 0.01,
            "scatter places the rider at the wreck, not an Idle ring offset; got {pos:?}"
        );
        let dest = r.movement.path.last().copied().or_else(|| {
            logic.snapshot_pending_host_paths().into_iter()
                .find(|p| p.unit_id == rider)
                .map(|p| p.destination)
        });
        let dest = dest.expect("aiMoveToPosition dest");
        let dx = dest.x - hull.x;
        let dz = dest.z - hull.z;
        let dist = (dx * dx + dz * dz).sqrt();
        assert!(
            dist >= 10.0 - 0.01 && dist <= 15.0 + 0.01,
            "scatter dest must sit on the 1.0–1.5× bounding-radius ring, got {dist}"
        );
        let angle = dz.atan2(dx);
        assert!(
            (r.get_orientation() - angle).abs() < 0.05
                || (r.get_orientation() - angle).abs() > std::f32::consts::TAU - 0.05,
            "orientation must match the leftover scatter angle"
        );
        assert_eq!(
            r.orders.next_mood_check_time, 9999,
            "death scatter starts movement before the idle-only mood wake"
        );
        assert!(!r.orders.randomly_offset_mood_check);
        audio::assert_events(
            &output,
            &[("ScatterExit", transport), ("ScatterFalling", rider)],
        );
    }

    #[test]
    fn score_the_kill_gates_destroy_and_lost_counters() {
        // C++ Object::scoreTheKill — lost only with a killer + playable
        // victim; destroyed only for ENEMIES and not self.
        let mut logic = GameLogic::new();
        let mut usa = Player::new(0, Team::USA, "USA", true);
        usa.alliance_team = 1;
        logic.add_player(usa);
        let mut china = Player::new(1, Team::China, "China", false);
        china.alliance_team = 1;
        logic.add_player(china);
        let mut gla = Player::new(2, Team::GLA, "GLA", false);
        gla.alliance_team = 2;
        logic.add_player(gla);

        let mut tank = ThingTemplate::new("ScoreTank");
        tank.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Score)
            .set_health(10.0);
        logic.definitions.templates.insert("ScoreTank".into(), tank);
        let mut decoy = ThingTemplate::new("ScoreDecoy");
        decoy
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::IgnoredInGui)
            .set_health(10.0);
        logic.definitions.templates.insert("ScoreDecoy".into(), decoy);

        let killer = logic
            .create_object("ScoreTank", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("killer");
        let enemy = logic
            .create_object("ScoreTank", Team::GLA, glam::Vec3::new(10.0, 0.0, 0.0))
            .expect("enemy");
        let ally = logic
            .create_object("ScoreTank", Team::China, glam::Vec3::new(20.0, 0.0, 0.0))
            .expect("ally");
        let sold = logic
            .create_object("ScoreTank", Team::GLA, glam::Vec3::new(30.0, 0.0, 0.0))
            .expect("sold");
        let ignored = logic
            .create_object("ScoreDecoy", Team::GLA, glam::Vec3::new(40.0, 0.0, 0.0))
            .expect("ignored");

        if let Some(v) = logic.host_object_mut(enemy) {
            v.condition.damage.last_damage_source = Some(killer);
        }
        logic
            .apply_owned_damage(
                enemy,
                1.0e9,
                Some(killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(logic.get_player(0).unwrap().statistics.units_destroyed(), 1);
        assert_eq!(logic.get_player(2).unwrap().statistics.units_lost(), 1);

        if let Some(v) = logic.host_object_mut(ally) {
            v.condition.damage.last_damage_source = Some(killer);
        }
        logic
            .apply_owned_damage(
                ally,
                1.0e9,
                Some(killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(
            logic.get_player(0).unwrap().statistics.units_destroyed(),
            1,
            "allied friendly-fire must not add Destroyed"
        );
        assert_eq!(logic.get_player(1).unwrap().statistics.units_lost(), 1);

        let gla_lost = logic.get_player(2).unwrap().statistics.units_lost();
        let _ = logic.mark_object_for_destruction(sold, None);
        logic.process_destroy_list();
        assert_eq!(
            logic.get_player(2).unwrap().statistics.units_lost(),
            gla_lost,
            "killer-less sell/script destroy must not add Lost"
        );

        if let Some(v) = logic.host_object_mut(ignored) {
            v.condition.damage.last_damage_source = Some(killer);
        }
        logic
            .apply_owned_damage(
                ignored,
                1.0e9,
                Some(killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(logic.get_player(0).unwrap().statistics.units_destroyed(), 1);
        assert_eq!(
            logic.get_player(2).unwrap().statistics.units_lost(),
            gla_lost
        );
    }

    fn bind_score_template_identity(logic: &mut GameLogic, player_id: u32, template_name: &str) {
        logic.definitions.player_setup.player_template_bindings.insert(
            player_id,
            PlayerTemplateIdentity {
                template_name: template_name.to_string(),
                template_index: None,
            },
        );
    }

    fn insert_score_unit_template(logic: &mut GameLogic, name: &str, cost: u32, skill: i32) {
        let mut tank = ThingTemplate::new(name);
        tank.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Score)
            .set_health(10.0);
        tank.construction.build_cost.supplies = cost;
        tank.veterancy.experience_value = skill as f32;
        tank.veterancy.experience_values = [skill as f32; 4];
        tank.veterancy.skill_point_values = [skill; 4];
        logic.definitions.templates.insert(name.into(), tank);
    }

    #[test]
    fn score_the_kill_playable_side_uses_player_template_not_name() {
        // C++ Player::isPlayableSide is PlayerTemplate.PlayableSide only.
        let mut logic = GameLogic::new();
        let mut usa = Player::new(0, Team::USA, "Civilian", true);
        usa.alliance_team = 1;
        usa.cash_bounty_percent = 0.20;
        logic.add_player(usa);
        bind_score_template_identity(&mut logic, 0, "FactionAmerica");
        let mut gla = Player::new(2, Team::GLA, "Bob", false);
        gla.alliance_team = 2;
        gla.cash_bounty_percent = 0.20;
        logic.add_player(gla);
        bind_score_template_identity(&mut logic, 2, "FactionCivilian");

        assert!(
            logic.player_is_playable_side(0),
            "playable FactionAmerica slot named Civilian must still count"
        );
        assert!(
            !logic.player_is_playable_side(2),
            "FactionCivilian PlayableSide=No must not count even if name is Bob"
        );

        insert_score_unit_template(&mut logic, "ScoreSideTank", 500, 25);
        let gla_killer = logic
            .create_object("ScoreSideTank", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("gla killer");
        let usa_victim = logic
            .create_object("ScoreSideTank", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
            .expect("usa victim");
        let usa_killer = logic
            .create_object("ScoreSideTank", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
            .expect("usa killer");
        let gla_victim = logic
            .create_object("ScoreSideTank", Team::GLA, glam::Vec3::new(30.0, 0.0, 0.0))
            .expect("gla victim");

        if let Some(v) = logic.host_object_mut(usa_victim) {
            v.condition.damage.last_damage_source = Some(gla_killer);
        }
        logic
            .apply_owned_damage(
                usa_victim,
                1.0e9,
                Some(gla_killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(logic.get_player(2).unwrap().statistics.units_destroyed(), 1);
        assert_eq!(logic.get_player(0).unwrap().statistics.units_lost(), 1);
        assert!(
            logic.get_player(2).unwrap().statistics.money_earned() > 0,
            "bounty still awards when the named-Civilian victim is playable"
        );

        let usa_destroyed = logic.get_player(0).unwrap().statistics.units_destroyed();
        let gla_lost = logic.get_player(2).unwrap().statistics.units_lost();
        let usa_money = logic.get_player(0).unwrap().statistics.money_earned();
        if let Some(v) = logic.host_object_mut(gla_victim) {
            v.condition.damage.last_damage_source = Some(usa_killer);
        }
        logic
            .apply_owned_damage(
                gla_victim,
                1.0e9,
                Some(usa_killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(
            logic.get_player(0).unwrap().statistics.units_destroyed(),
            usa_destroyed,
            "non-playable template victim must not increment Destroyed"
        );
        assert_eq!(
            logic.get_player(2).unwrap().statistics.units_lost(),
            gla_lost,
            "non-playable template victim must not increment Lost"
        );
        assert_eq!(
            logic.get_player(0).unwrap().statistics.money_earned(),
            usa_money,
            "non-playable template victim must not award bounty"
        );
    }

    #[test]
    fn destroy_lost_counters_honor_scoring_enabled() {
        let mut logic = GameLogic::new();
        let mut usa = Player::new(0, Team::USA, "USA", true);
        usa.alliance_team = 1;
        usa.cash_bounty_percent = 0.20;
        logic.add_player(usa);
        let mut gla = Player::new(2, Team::GLA, "GLA", false);
        gla.alliance_team = 2;
        logic.add_player(gla);
        insert_score_unit_template(&mut logic, "ScoreFlagTank", 500, 25);

        let killer = logic
            .create_object("ScoreFlagTank", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("killer");
        let off_victim = logic
            .create_object("ScoreFlagTank", Team::GLA, glam::Vec3::new(10.0, 0.0, 0.0))
            .expect("off victim");
        let on_victim = logic
            .create_object("ScoreFlagTank", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
            .expect("on victim");

        logic.execute_scoring_script_for_test(false);
        if let Some(v) = logic.host_object_mut(off_victim) {
            v.condition.damage.last_damage_source = Some(killer);
        }
        logic
            .apply_owned_damage(
                off_victim,
                1.0e9,
                Some(killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(logic.get_player(0).unwrap().statistics.units_destroyed(), 0);
        assert_eq!(logic.get_player(2).unwrap().statistics.units_lost(), 0);
        assert!(
            logic.get_player(0).unwrap().statistics.money_earned() > 0,
            "DISABLE_SCORING must still award bounty"
        );
        assert!(
            logic.get_player(0).unwrap().skill_points > 0,
            "DISABLE_SCORING must still award skill points"
        );

        logic.execute_scoring_script_for_test(true);
        if let Some(v) = logic.host_object_mut(on_victim) {
            v.condition.damage.last_damage_source = Some(killer);
        }
        logic
            .apply_owned_damage(
                on_victim,
                1.0e9,
                Some(killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .unwrap();
        logic.process_destroy_list();
        assert_eq!(logic.get_player(0).unwrap().statistics.units_destroyed(), 1);
        assert_eq!(logic.get_player(2).unwrap().statistics.units_lost(), 1);
    }

    /// CPP ActiveBody646–653 scores a live killing source before onDie;
    /// GameLogic::processDestroyList only performs the later physical cleanup.
    #[test]
    fn owned_lethal_damage_scores_before_destroy_drain() {
        let mut logic = GameLogic::new();

        let mut usa = Player::new(0, Team::USA, "USA", true);
        usa.alliance_team = 1;
        logic.add_player(usa);
        let mut gla = Player::new(2, Team::GLA, "GLA", true);
        gla.alliance_team = 2;
        logic.add_player(gla);

        let mut tank = ThingTemplate::new("DrainXpTank");
        tank.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Score)
            .set_health(10.0);
        tank.construction.build_cost.supplies = 500;
        tank.veterancy.experience_value = 25.0;
        tank.veterancy.experience_values = [25.0, 25.0, 25.0, 25.0];
        tank.veterancy.skill_point_values = [25, 25, 25, 25];
        tank.veterancy.is_trainable = true;
        logic.definitions.templates.insert("DrainXpTank".into(), tank);

        let killer = logic
            .create_object("DrainXpTank", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("killer");
        let victim = logic
            .create_object("DrainXpTank", Team::GLA, glam::Vec3::new(10.0, 0.0, 0.0))
            .expect("victim");

        logic.timing.frame = 42;
        for id in [killer, victim] {
            let object = logic.host_object(id).unwrap();
            assert_eq!((object.active_body_ledger.health.current, object.active_body_ledger.health.maximum), (10.0, 10.0));
            assert!(object.is_alive());
        }
        let result = logic
            .apply_owned_damage(
                victim,
                1.0e9,
                Some(killer),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .expect("receiving owned Body").expect("victim exists");
        assert!(result.destroyed(), "lethal blow must destroy the victim");
        assert_eq!(
            logic.host_object(killer).unwrap().veterancy.experience.current,
            25.0,
            "CPP awards kill experience before physical destruction"
        );
        assert!(logic.host_object(victim).unwrap().status.death.started);
        assert_eq!(
            logic.host_object(victim).map(|o| o.condition.damage.last_damage_source),
            Some(Some(killer)),
            "killing blow source must be stamped for killer credit"
        );

        // Canonical lethal damage already queued this receiving owner for removal.

        logic.process_destroy_list();

        assert!(
            logic.host_object(victim).is_none(),
            "canonical lethal damage must destroy the victim"
        );
        assert_eq!(
            logic.host_object(killer).unwrap().veterancy.experience.current,
            25.0,
            "kill awards the victim ExperienceValue to the canonical killer immediately"
        );
        assert_eq!(
            logic.get_player(0).unwrap().statistics.units_destroyed(),
            1,
            "canonical kill must credit the killer team's score keeper"
        );
        assert_eq!(logic.get_player(2).unwrap().statistics.units_lost(), 1);
        assert!(
            logic.get_player(0).unwrap().skill_points > 0,
            "C++ scoreTheKill adds SkillPointValue for the killer's owner"
        );
    }
}

impl GameLogic {
    /// Enhanced: a collapsing structure stops blocking routes and leaves
    /// rubble cells as it comes down. Removal later repeats the same
    /// idempotent clear and stamp.
    /// Only fall back to the attacker when there is no support history.
    pub(crate) fn collapse_fall_direction(&self, id: ObjectId) -> Option<[f32; 2]> {
        let obj = self.objects.get(&id)?;
        if obj.condition.damage.section_damage.iter().any(|&d| d > 0.) {
            return obj.broken_side();
        }
        let from = self.objects.get(&obj.condition.damage.last_damage_source?)?.get_position();
        let at = obj.get_position();
        let away = glam::Vec2::new(at.x - from.x, at.z - from.z);
        (away.length() > 1.0).then(|| away.normalize().to_array())
    }

    /// Re-release every footprint an Enhanced collapse already opened, in id
    /// order, after a load has rebuilt the grid from standing footprints.
    pub(crate) fn reopen_collapses_after_load(&mut self) {
        let mut fallen: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.display.collapse.structure_collapse_data.as_ref().is_some_and(|d| d.nav_released))
            .map(|(id, _)| *id)
            .collect();
        fallen.sort_unstable();
        for id in fallen {
            self.release_collapsing_footprint(id);
        }
    }

    pub(in crate::game_logic) fn release_collapsing_footprint(&mut self, id: ObjectId) {
        let Some(obj) = self.objects.get(&id) else { return };
        let ground_owner = self.services.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system.unclassify_and_pinch_object(obj, &ground_source);
    }
}
