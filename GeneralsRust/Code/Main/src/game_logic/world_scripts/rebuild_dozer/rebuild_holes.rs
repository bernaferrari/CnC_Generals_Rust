//! GLA rebuild-hole spawn, worker respawn, reconstruction restart, and bomb transfer.
use super::*;
use crate::game_logic::game_logic::world_objects::BuildSite;

use generals_sim::object_death::{
    ObjectDeathReconstructionFacts, ObjectDeathReconstructionHoleFacts,
    ObjectDeathReconstructionHost, ObjectDeathReconstructionOutcome,
};

struct OwnedObjectDeathReconstructionHost<'world, 'effects, 'presentation> {
    world: &'world mut GameLogic,
    effects: &'effects mut crate::game_logic::ScriptPresentationEffects<'presentation>,
    admission: Option<(u64, u64)>,
}

impl ObjectDeathReconstructionHost for OwnedObjectDeathReconstructionHost<'_, '_, '_> {
    fn object_death_reconstruction_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathReconstructionFacts> {
        let id = ObjectId(object_id);
        let object = self.world.objects.get(&id)?;
        let exact_instance_live = self
            .admission
            .is_none_or(|(birth, epoch)| self.world.spawn_identity_matches(id, birth, epoch));
        Some(ObjectDeathReconstructionFacts {
            exact_instance_live,
            // A direct boundary invocation is already the phase invocation; production
            // requires the actual Object::onDie receipt captured for this birth.
            on_die_started: self.admission.is_none() || object.status.death.started,
            reconstructing: object.status.reconstructing,
            producer_id: object.work.producer_id.map(|producer| producer.0),
            template_name: object.identity.template_name.clone(),
        })
    }

    fn object_death_reconstruction_hole_facts(
        &mut self,
        hole_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathReconstructionHoleFacts> {
        let hole = self.world.objects.get(&ObjectId(hole_id))?;
        Some(ObjectDeathReconstructionHoleFacts {
            rebuild_hole_behavior_present: hole.life.rebuild_hole.present,
            restart_base_frame: self.world.timing.frame.max(1),
            worker_respawn_delay: REBUILD_HOLE_WORKER_RESPAWN_FRAMES,
        })
    }

    fn restart_object_death_rebuild_process(
        &mut self,
        hole_id: generals_game_domain::primitives::ObjectID,
        template_name: &str,
        spawner_id: generals_game_domain::primitives::ObjectID,
        worker_due_frame: u32,
    ) -> generals_sim::GameLogicResult<()> {
        let hole_id = ObjectId(hole_id);
        // C++ startRebuildProcess → newWorkerRespawnProcess(existingWorker).
        self.world
            .destroy_rebuild_hole_worker_with_effects(hole_id, &mut *self.effects)?;
        let Some(hole) = self.world.objects.get_mut(&hole_id) else {
            return Ok(());
        };
        hole.life.rebuild_hole
            .begin_rebuild(template_name.to_owned(), ObjectId(spawner_id), worker_due_frame);
        hole.set_status_masked(false);
        hole.set_status_unselectable(false);
        Ok(())
    }

    fn object_death_attack_transfer_candidates(&mut self) -> Vec<generals_game_domain::primitives::ObjectID> {
        self.world
            .objects
            .ordered_ids()
            .iter()
            .map(|id| id.0)
            .collect()
    }

    fn transfer_object_death_attack(
        &mut self,
        candidate_id: generals_game_domain::primitives::ObjectID,
        dying_id: generals_game_domain::primitives::ObjectID,
        hole_id: generals_game_domain::primitives::ObjectID,
    ) {
        if self.world.transfer_attack_on_object(
            ObjectId(candidate_id),
            ObjectId(dying_id),
            ObjectId(hole_id),
        ) {
            #[cfg(test)] {
            self.world.observations.construction.rebuild_hole_attack_transfers = self
                .world
                .observations.construction.rebuild_hole_attack_transfers
                .saturating_add(1);
            }
        }
    }
}

impl GameLogic {
    fn destroy_rebuild_hole_worker_with_effects(
        &mut self,
        hole_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(wid) = self
            .objects
            .get(&hole_id)
            .and_then(|h| h.life.rebuild_hole.worker_id)
        else {
            return Ok(());
        };
        if self.objects.contains_key(&wid) {
            self.destroy_object_with_effects(wid, effects)?;
        }
        if let Some(h) = self.objects.get_mut(&hole_id) {
            h.life.rebuild_hole.worker_id = None;
        }
        Ok(())
    }

    /// Owning-world adapter for the sim-owned Object::onDie reconstruction
    /// phase. `None` admission is the legacy direct-boundary invocation used by
    /// focused callers; production carries the birth/epoch captured before Die callbacks.
    fn reconstruction_death_receipt_present(&self, destroyed_id: ObjectId) -> bool {
        let Some(producer) = self.objects.get(&destroyed_id).and_then(|o| o.work.producer_id) else {
            return false;
        };
        self.objects
            .get(&producer)
            .is_some_and(|hole| hole.life.rebuild_hole.spawner_id == Some(destroyed_id))
    }

    /// Execute the reconstruction phase through its sim decision owner.
    pub(crate) fn execute_owned_object_death_reconstruction_restart(
        &mut self,
        destroyed_id: ObjectId,
        birth: u64,
        epoch: u64,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.reconstruction_death_receipt_present(destroyed_id) {
            return Ok(());
        }
        let mut host = OwnedObjectDeathReconstructionHost {
            world: self,
            effects,
            admission: Some((birth, epoch)),
        };
        let outcome = generals_sim::object_death::execute_object_death_reconstruction_restart(
            &mut host,
            destroyed_id.0,
        )?;
        if matches!(
            outcome,
            ObjectDeathReconstructionOutcome::HoleNotified { .. }
        ) {
            #[cfg(test)] { self.observations.construction.rebuild_hole_recon_deaths = self.observations.construction.rebuild_hole_recon_deaths.saturating_add(1); }
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ Object::onDie RECONSTRUCTING residual — transfer attackers back to hole
    /// and restart RebuildHole worker spawn process.
    pub fn handle_reconstructing_death(
        &mut self,
        destroyed_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.handle_reconstructing_death_with_effects(destroyed_id, &mut Default::default())
    }

    pub(crate) fn handle_reconstructing_death_with_effects(
        &mut self,
        destroyed_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if self.reconstruction_death_receipt_present(destroyed_id) {
            return Ok(false);
        }
        let mut host = OwnedObjectDeathReconstructionHost {
            world: self,
            effects,
            admission: None,
        };
        let outcome = generals_sim::object_death::execute_object_death_reconstruction_restart(
            &mut host,
            destroyed_id.0,
        )?;
        let handled = matches!(
            outcome,
            ObjectDeathReconstructionOutcome::HoleNotified { .. }
        );
        if handled {
            #[cfg(test)] { self.observations.construction.rebuild_hole_recon_deaths = self.observations.construction.rebuild_hole_recon_deaths.saturating_add(1); }
        }
        Ok(handled)
    }

    /// C++ RebuildHoleBehavior::transferBombs.
    ///
    /// Sticky bombs / mines attached to `from_id` retarget to `to_id`.
    pub fn transfer_bombs(&mut self, from_id: ObjectId, to_id: ObjectId) -> usize {
        if from_id == to_id {
            return 0;
        }
        if !self.objects.contains_key(&to_id) {
            return 0;
        }
        let mut n = 0usize;
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for id in ids {
            if id == from_id || id == to_id {
                continue;
            }
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            // StickyBombUpdate target residual stored as mine_data.attached_to.
            if let Some(md) = obj.effects.mine_data.as_mut()
                && md.attached_to == Some(from_id)
            {
                md.attached_to = Some(to_id);
                n = n.saturating_add(1);
            }
            // Also retarget if attacking the old host as sticky residual.
            // Fail-closed: only mine-kind objects (mine_data present).
        }
        if n > 0 {
            #[cfg(test)] {
            self.observations.construction.rebuild_hole_bomb_transfers =
                self.observations.construction.rebuild_hole_bomb_transfers.saturating_add(n as u32);
            }
        }
        n
    }

    #[cfg(test)]
    /// C++ RebuildHoleExposeDie::onDie residual — spawn hole for authored
    /// RebuildHoleExposeDie templates. Gate is Neutral / isPlayerActive /
    /// UNDER_CONSTRUCTION, not faction (captured GLA still exposes a hole).
    pub fn maybe_spawn_rebuild_hole(&mut self, destroyed_id: ObjectId) -> Option<ObjectId> {
        self.maybe_spawn_rebuild_hole_with_effects(destroyed_id, &mut Default::default())
    }

    pub(crate) fn maybe_spawn_rebuild_hole_with_effects(
        &mut self,
        destroyed_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let (
            team,
            owner_player_id,
            pos,
            orient,
            template_name,
            under_construction,
            is_structure,
            is_hole,
            script_name,
            dying_geometry,
            dying_selection_radius,
            expose,
        ) = {
            let o = self.objects.get(&destroyed_id)?;
            (
                o.team,
                self.player_owner_for_host_object(o),
                o.get_position(),
                o.get_orientation(),
                o.identity.template_name.clone(),
                o.status.under_construction,
                o.is_kind_of(KindOf::Structure),
                o.life.rebuild_hole.present,
                o.identity.name.clone(),
                o.thing().geometry.clone(),
                o.display.selection_radius,
                o.thing().template.destruction.rebuild_hole_expose.clone(),
            )
        };
        // C++ RebuildHoleBehavior::onDie: hole death destroys the generated worker.
        if is_hole {
            let _ = self.destroy_rebuild_hole_worker_with_effects(destroyed_id, effects);
            return None;
        }
        // Death-start peel + destroy-list fallback: do not spawn a second crater.
        if self
            .objects
            .registered_values()
            .any(|o| o.life.rebuild_hole.present && o.life.rebuild_hole.spawner_id == Some(destroyed_id))
        {
            return None;
        }
        if !is_structure || under_construction {
            return None;
        }
        // C++ RebuildHoleExposeDie.cpp:108-110: controlling player != Neutral
        // && isPlayerActive() && !UNDER_CONSTRUCTION. No KINDOF_GLA / team==GLA test.
        if matches!(team, Team::Neutral) || owner_player_id.is_none() {
            return None;
        }
        let expose = expose.filter(|m| !m.hole_name.is_empty())?;
        let hole_name = expose.hole_name.clone();
        if !self.definitions.templates.contains_key(&hole_name) {
            let mut ht = ThingTemplate::new(&hole_name);
            ht.add_kind_of(KindOf::Structure)
                .set_health(REBUILD_HOLE_MAX_HEALTH);
            self.definitions.templates.insert(hole_name.clone(), ht);
        }
        // C++ setMaxHealth(modData->m_holeMaxHealth) when authored; else hole
        // template ActiveBody / residual 500.
        let hole_max_health = if expose.hole_max_health > 0.0 {
            expose.hole_max_health
        } else {
            self.definitions.templates
                .get(&hole_name)
                .map(|t| t.body.max_health)
                .filter(|&h| h > 0.0)
                .unwrap_or(REBUILD_HOLE_MAX_HEALTH)
        };
        // C++ RebuildHoleExposeDie::onDie calls ActiveBody::setMaxHealth with
        // SAME_CURRENTHEALTH. A newly created hole keeps its template HP unless
        // the authored cap clips it (GLAHoleCommandCenter: 10,000,000 -> 500).
        let hole_initial_health = self
            .definitions.templates
            .get(&hole_name)
            .map(|t| t.body.max_health)
            .unwrap_or(hole_max_health)
            .min(hole_max_health);
        let hole_id = self.host_spawn_rebuild_object_with_effects(
            &hole_name,
            team,
            owner_player_id,
            pos,
            effects,
        )?;
        if let Some(h) = self.objects.get_mut(&hole_id) {
            // A rebuild hole is a continuation of the destroyed building, not
            // a new team-level object.  Preserve exact ownership for the
            // later worker and reconstruction spawn chain.
            h.set_team_and_owner_with_partition_owner(
                team,
                owner_player_id,
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            );
            h.set_orientation_with_partition_owner(orient, &mut self.partition_manager);
        }
        self.set_object_under_construction_with_effects(hole_id, false, effects);
        // C++ startRebuildProcess restarts the worker clock from the current
        // frame; frame is immutable across the mutation block below.
        let worker_due = generals_sim::rebuild_hole::RebuildHoleState::worker_due_frame(
            self.timing.frame,
            REBUILD_HOLE_WORKER_RESPAWN_FRAMES,
        );
        if let Some(h) = self.objects.get_mut(&hole_id) {
            // Defer percent only when shadow sole-ticks construction; host-only
            // must set percent immediately or rebuild holes stay incomplete forever.

            h.work.construction.percent = 1.0;

            // This is initial state, before the hole can take damage. Match
            // setMaxHealth's max and clipped current HP on both host and shadow.
            h.set_body_max_health(hole_max_health);
            // C++ RebuildHoleExposeDie.cpp:151 rhbi->startRebuildProcess(template, id).
            h.life.rebuild_hole.begin_rebuild(template_name, destroyed_id, worker_due);
            // C++ RebuildHoleExposeDie.cpp:126 hole->setGeometryInfo(us->getGeometryInfo()).
            // Preserve the dying pad's collision / selection / pathfind footprint.
            h.set_geometry_info_with_partition_owner(dying_geometry, &mut self.partition_manager);
            h.display.selection_radius = dying_selection_radius;
        }
        #[cfg(test)] { self.observations.construction.rebuild_hole_spawns = self.observations.construction.rebuild_hole_spawns.saturating_add(1); }
        // C++ RebuildHoleExposeDie.cpp:131 TheScriptEngine->transferObjectName.
        if !script_name.is_empty() {
            let _ = self.transfer_script_object_name(destroyed_id, hole_id);
        }

        // C++ RebuildHoleExposeDie TransferAttackers (default true).
        if expose.transfer_attackers {
            let n = self.transfer_attack(destroyed_id, hole_id);
            if n > 0 {
                #[cfg(test)] {
                self.observations.construction.rebuild_hole_attack_transfers =
                    self.observations.construction.rebuild_hole_attack_transfers.saturating_add(n as u32);
                }
            }
        }
        Some(hole_id)
    }

    #[cfg(test)]
    /// C++ RebuildHoleBehavior::update:
    /// - hole health regen while waiting
    /// - spawn unselectable worker after WorkerRespawnDelay
    /// - worker starts reconstruction; hole masked while reconstructing
    /// - when reconstruction completes, hole is destroyed
    pub fn update_rebuild_holes(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_rebuild_holes_with_effects(&mut Default::default())
    }

    pub(crate) fn update_rebuild_holes_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let now = self.timing.frame;
        let dt = 1.0 / 30.0;
        let heal_frac = REBUILD_HOLE_HEALTH_REGEN_PERCENT_PER_SEC * dt;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.life.rebuild_hole.present)
            .map(|(id, _)| *id)
            .collect();
        let mut holes_to_remove: Vec<ObjectId> = Vec::new();
        for hole_id in ids {
            // Hole health regen (always while hole alive).
            let heal_amount = self.objects.get(&hole_id).and_then(|h| {
                (h.active_body_ledger.health.current + 1e-3 < h.active_body_ledger.health.maximum).then_some(h.active_body_ledger.health.maximum * heal_frac)
            });
            if let Some(add) = heal_amount {
                #[cfg(test)] { self.observations.construction.rebuild_hole_heals = self.observations.construction.rebuild_hole_heals.saturating_add(1); }
                if self
                    .apply_owned_healing_with_effects(hole_id, add, Some(hole_id), effects)?
                    .is_none()
                {
                    // Do not continue this iteration with a replacement hole
                    // installed under the same ObjectId by a reentrant callback.
                    continue;
                }
            }

            // C++ newWorkerRespawnProcess: worker gone → restart delay residual.
            {
                let (worker_id, recon_id) = {
                    let Some(h) = self.objects.get(&hole_id) else {
                        continue;
                    };
                    (h.life.rebuild_hole.worker_id, h.life.rebuild_hole.reconstructing_id)
                };
                let worker_gone = match worker_id {
                    Some(wid) => self
                        .objects
                        .get(&wid)
                        .map(|w| !w.is_alive())
                        .unwrap_or(true),
                    None => false,
                };
                if worker_gone {
                    let recon_alive = match recon_id {
                        Some(rid) => self
                            .objects
                            .get(&rid)
                            .map(|b| b.is_alive())
                            .unwrap_or(false),
                        None => false,
                    };
                    if let Some(h) = self.objects.get_mut(&hole_id) {
                        h.life.rebuild_hole
                            .restart_worker_respawn(now, REBUILD_HOLE_WORKER_RESPAWN_FRAMES);
                        if !recon_alive {
                            h.life.rebuild_hole.reconstructing_id = None;
                        }
                        // C++ newWorkerRespawnProcess always maskObject(FALSE).
                        h.set_status_masked(false);
                        #[cfg(test)] {
                        self.observations.construction.rebuild_hole_worker_restarts =
                            self.observations.construction.rebuild_hole_worker_restarts.saturating_add(1);
                        }
                    }
                }
            }

            // If reconstructing building finished, destroy hole.// If reconstructing building finished, destroy hole.
            let recon_done = {
                let Some(h) = self.objects.get(&hole_id) else {
                    continue;
                };
                if let Some(rid) = h.life.rebuild_hole.reconstructing_id {
                    match self.objects.get(&rid) {
                        None => {
                            // Building gone — clear and respawn worker residual next cycle.
                            true // treat as need reset
                        }
                        Some(b) if b.is_alive() && !b.status.under_construction => true,
                        _ => false,
                    }
                } else {
                    false
                }
            };
            if recon_done {
                let finished = self
                    .objects
                    .get(&hole_id)
                    .and_then(|h| h.life.rebuild_hole.reconstructing_id)
                    .and_then(|rid| self.objects.get(&rid))
                    .map(|b| b.is_alive() && !b.status.under_construction)
                    .unwrap_or(false);
                if finished {
                    // C++ RebuildHoleBehavior.cpp:302 transferObjectName(hole, reconstructing).
                    if let Some(rid) = self
                        .objects
                        .get(&hole_id)
                        .and_then(|h| h.life.rebuild_hole.reconstructing_id)
                    {
                        let _ = self.transfer_script_object_name(hole_id, rid);
                        if let Some(b) = self.objects.get_mut(&rid) {
                            b.set_status_reconstructing(false);
                            b.set_status_masked(false);
                        }
                    }
                    // Destroy residual unselectable worker if still around.
                    if let Some(wid) = self
                        .objects
                        .get(&hole_id)
                        .and_then(|h| h.life.rebuild_hole.worker_id)
                    {
                        self.destroy_object_with_effects(wid, effects)?;
                    }
                    holes_to_remove.push(hole_id);
                    #[cfg(test)] { self.observations.construction.rebuild_hole_completes = self.observations.construction.rebuild_hole_completes.saturating_add(1); }
                    continue;
                } else {
                    // Reconstructing object died — C++ newWorkerRespawnProcess(worker).
                    self.destroy_rebuild_hole_worker_with_effects(hole_id, effects)?;
                    if let Some(h) = self.objects.get_mut(&hole_id) {
                        h.life.rebuild_hole.reconstructing_id = None;
                        h.life.rebuild_hole
                            .restart_worker_respawn(now, REBUILD_HOLE_WORKER_RESPAWN_FRAMES);
                        h.set_status_masked(false);
                    }
                    continue;
                }
            }

            let Some(h) = self.objects.get(&hole_id) else {
                continue;
            };
            // Already reconstructing with a live worker — keep masked.
            // Worker-gone keeps reconstructing_id so a later spawn can
            // aiResumeConstruction instead of creating a second scaffold.
            if h.life.rebuild_hole.reconstructing_id.is_some() && h.life.rebuild_hole.worker_id.is_some() {
                continue;
            }
            if !h.life.rebuild_hole.worker_due(now) {
                continue;
            }
            let team = h.team;
            let owner_player_id = self.player_owner_for_host_object(h);
            let pos = h.get_position();
            let orient = h.get_orientation();
            let rebuild_name = match h.life.rebuild_hole.template_name.clone() {
                Some(n) => n,
                None => continue,
            };

            // Original findTemplate resolves admitted content; do not fabricate
            // a classless Worker runtime when the authored template is absent.
            let worker_id = self.host_spawn_rebuild_object_with_effects_checked(
                REBUILD_HOLE_WORKER_TEMPLATE,
                team,
                owner_player_id,
                pos,
                effects,
            )?;
            let Some(worker_id) = worker_id else {
                continue;
            };
            if let Some(hole) = self.objects.get_mut(&hole_id) {
                hole.life.rebuild_hole.worker_id = Some(worker_id);
            }
            #[cfg(test)] { self.observations.construction.rebuild_hole_workers = self.observations.construction.rebuild_hole_workers.saturating_add(1); }

            // C++ ai->aiResumeConstruction when the scaffold is still standing.
            let existing_recon = self
                .objects
                .get(&hole_id)
                .and_then(|h| h.life.rebuild_hole.reconstructing_id)
                .filter(|&rid| {
                    self.objects
                        .get(&rid)
                        .map(|b| b.is_alive() && b.status.under_construction)
                        .unwrap_or(false)
                });
            if let Some(rid) = existing_recon {
                self.dozer_prepare_repair_or_resume_owned(worker_id)?;
                self.worker_exit_supply_for_dozer_task(worker_id);
                let _ = self.dozer_new_task_build(worker_id, rid)?;
                let n = self.transfer_attack(hole_id, rid);
                if n > 0 {
                    #[cfg(test)] {
                    self.observations.construction.rebuild_hole_attack_transfers =
                        self.observations.construction.rebuild_hole_attack_transfers.saturating_add(n as u32);
                    }
                }
                if let Some(o) = self.objects.get_mut(&rid) {
                    o.work.producer_id = Some(hole_id);
                }
                if let Some(worker) = self.objects.get_mut(&worker_id) {
                    worker.set_status_unselectable(true);
                }

                if let Some(h) = self.objects.get_mut(&hole_id) {
                    h.life.rebuild_hole.worker_id = Some(worker_id);
                    h.set_status_masked(true);
                    h.set_status_unselectable(true);
                }
                self.admit_object_drawable_deselection(hole_id);
                let _ = self.transfer_bombs(hole_id, rid);
                continue;
            }

            // The real construct factory supplies both status bits before onCreate,
            // skips rebuild payment, and admits the supplied worker task once.
            let Some(new_id) = self.create_rebuild_scaffold_with_effects(
                BuildSite::new(&rebuild_name, pos, orient),
                team,
                owner_player_id,
                worker_id,
                effects,
            )?
            else {
                self.destroy_object_with_effects(worker_id, effects)?;
                continue;
            };
            // RebuildHole keeps the hole as producer until the first actual piece.
            let n = self.transfer_attack(hole_id, new_id);
            if n > 0 {
                #[cfg(test)] {
                self.observations.construction.rebuild_hole_attack_transfers =
                    self.observations.construction.rebuild_hole_attack_transfers.saturating_add(n as u32);
                }
            }
            if let Some(site) = self.objects.get_mut(&new_id) {
                site.work.producer_id = Some(hole_id);
            }
            if let Some(worker) = self.objects.get_mut(&worker_id) {
                worker.set_status_unselectable(true);
            }
            if let Some(h) = self.objects.get_mut(&hole_id) {
                h.life.rebuild_hole.worker_id = Some(worker_id);
                h.life.rebuild_hole.reconstructing_id = Some(new_id);
                // C++ maskObject(TRUE) while reconstructing.
                h.set_status_masked(true);
                h.set_status_unselectable(true);
            }
            self.admit_object_drawable_deselection(hole_id);
            // C++ transferBombs(reconstructing).
            let _ = self.transfer_bombs(hole_id, new_id);
            #[cfg(test)] { self.observations.construction.rebuild_hole_reconstructs = self.observations.construction.rebuild_hole_reconstructs.saturating_add(1); }
        }
        for hid in holes_to_remove {
            // C++ RebuildHoleBehavior.cpp:309 TheGameLogic->destroyObject(hole).
            // Hashmap-remove left radar / pathfind / GameWorld crater ghosts.
            self.destroy_object_with_effects(hid, effects)?;
        }

        Ok(())
    }
}
