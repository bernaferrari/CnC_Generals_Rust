//! Host objects `impl GameLogic` — `host_ops_writeback`.
//! commands, host unmapped damage, host_object, writeback. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

mod unit_voice;

mod payload;

impl GameLogic {
    /// Select objects for a player (full replace).
    ///
    /// C++ `GameLogic::selectObject` (`GameLogic.cpp:2595-2641`) has no owner
    /// filter — `playerMask` is the only player predicate. Host `player_id`
    /// maps to that mask bit (`1 << player_id`).
    pub fn select_objects(&mut self, player_id: u32, object_ids: Vec<ObjectId>) {
        if self.roster.players.get(&player_id).is_none() {
            return;
        }
        // C++ pickAndPlay VoiceSelect — queue_audio_event in select_object_list.
        self.select_object_list_ex(1u32 << player_id.min(31), object_ids, true, true);
    }

    /// C++ `MSG_CREATE_SELECTED_GROUP_NO_SOUND` / `MSG_ADD_TEAM` /
    /// `MSG_REMOVE_FROM_SELECTED_GROUP` — same select writeback, no VoiceSelect.
    pub fn select_objects_no_sound(&mut self, player_id: u32, object_ids: Vec<ObjectId>) {
        if self.roster.players.get(&player_id).is_none() {
            return;
        }
        self.select_object_list_ex(1u32 << player_id.min(31), object_ids, true, false);
    }

    /// C++ `GameLogic::selectObject` over a host id list.
    ///
    /// `create_new_selection` is C++ `createNewSelection`: false rejects
    /// `!isMassSelectable()` (`Object.cpp:3024`) and appends; true replaces
    /// each player in `player_mask`. No owner-player filter.
    pub fn select_object_list(
        &mut self,
        player_mask: u32,
        object_ids: Vec<ObjectId>,
        create_new_selection: bool,
    ) {
        self.select_object_list_ex(player_mask, object_ids, create_new_selection, true);
    }

    fn select_object_list_ex(
        &mut self,
        player_mask: u32,
        object_ids: Vec<ObjectId>,
        create_new_selection: bool,
        play_voice: bool,
    ) {
        if player_mask == 0 {
            return;
        }
        let mut player_ids: Vec<u32> = self
            .roster.players
            .keys()
            .copied()
            .filter(|&id| (player_mask & (1u32 << id.min(31))) != 0)
            .collect();
        if player_ids.is_empty() {
            return;
        }
        player_ids.sort_unstable();
        let any_local = player_ids
            .iter()
            .any(|id| self.is_local_selection_player(*id));

        let mut accepted: Vec<ObjectId> = Vec::new();
        for &object_id in &object_ids {
            if accepted.contains(&object_id) {
                continue;
            }
            let Some(obj) = self.objects.get(&object_id) else {
                continue;
            };
            if !obj.is_selectable() {
                continue;
            }
            // C++ GameLogic.cpp:2602-2606 — mass-selectable gate only on add.
            if !create_new_selection && !host_object_is_mass_selectable(obj) {
                continue;
            }
            accepted.push(object_id);
        }

        if create_new_selection {
            let mut previous: Vec<ObjectId> = Vec::new();
            for &pid in &player_ids {
                if let Some(player) = self.roster.players.get(&pid) {
                    for &old_id in &player.selected_objects {
                        if !previous.contains(&old_id) {
                            previous.push(old_id);
                        }
                    }
                }
            }
            for &old_id in &previous {
                if accepted.contains(&old_id) {
                    continue;
                }
                if let Some(obj) = self.objects.get_mut(&old_id) {
                    obj.deselect();
                }
                if any_local {
                    self.admit_local_drawable_deselected(old_id);
                }
            }
        }

        for &object_id in &accepted {
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.select();
                // C++ Drawable::flashAsSelected residual on select / create-team.
                obj.flash_as_selected();
            }
            if any_local {
                self.admit_local_drawable_selected(object_id);
            }
            // C++ Drawable::onSelected → contain->clientVisibleContainedFlashAsSelected.
            self.client_visible_contained_flash_as_selected(object_id);
        }

        for &pid in &player_ids {
            if let Some(player) = self.roster.players.get_mut(&pid) {
                if create_new_selection {
                    player.selected_objects = accepted.clone();
                } else {
                    for &id in &accepted {
                        if !player.selected_objects.contains(&id) {
                            player.selected_objects.push(id);
                        }
                    }
                }
            }
        }

        // C++ VoiceSelect from ThingTemplate INI (not `{template}VoiceSelect` / UnitVoiceSelect).
        // CommandXlat.cpp:3502-3516 weeds to isLocallyControlled before pickAndPlay.
        if play_voice && any_local {
            self.queue_create_selected_group_voice(&accepted);
        }

        log::debug!(
            "mask {:#x} selected {} objects (create_new={})",
            player_mask,
            accepted.len(),
            create_new_selection
        );
    }

    /// C++ `TheInGameUI->deselectDrawable` for one host object.
    pub fn deselect_drawable(&mut self, id: ObjectId) {
        if self.objects.get(&id).is_some_and(|o| o.status.selected)
            && let Some(obj) = self.objects.get_mut(&id)
        {
            obj.deselect();
        }
        self.admit_local_drawable_deselected(id);
        for player in self.roster.players.values_mut() {
            player.selected_objects.retain(|&x| x != id);
        }
    }

    /// Drain leftover `updateHiddenStatus` onto live player selection.
    pub fn drain_hidden_drawable_selection(&mut self) {
        let hidden: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, obj)| obj.drawable_is_effectively_hidden())
            .map(|(&id, _)| id)
            .collect();
        for id in hidden {
            self.deselect_drawable(id);
        }
    }

    /// Drain leftover `maskObject` deselect onto live player selection.
    pub fn drain_masked_object_selection(&mut self) {
        // Object-local mask changes already clear the drawable bit. Admit
        // only this session's actual selection, never another world's TLS log.
        let removed: Vec<_> = self
            .selection.selected_objects
            .iter()
            .copied()
            .filter(|id| self.objects.get(id).is_none_or(|object| !object.status.selected))
            .collect();
        for id in removed {
            self.deselect_drawable(id);
        }
    }

    /// C++ `Drawable::onSelected` → `contain->clientVisibleContainedFlashAsSelected`.
    /// `OpenContain` default is empty. Overlord walks contained
    /// `KINDOF_PORTABLE_STRUCTURE`; Helix flashes `getPortableStructure()`.
    pub(crate) fn client_visible_contained_flash_as_selected(&mut self, host_id: ObjectId) {
        let Some(host) = self.objects.get(&host_id) else {
            return;
        };
        if !host.is_overlord_style_container() && !host.transit.passengers.is_helix_transport {
            return;
        }
        let flash: Vec<ObjectId> = if host.transit.passengers.is_helix_transport {
            host.transit.passengers.overlord_portable_occupant.into_iter().collect()
        } else {
            host.transit.occupants.iter().copied().filter(|&id| {
                self.objects.get(&id)
                    .is_some_and(|occ| occ.is_kind_of(KindOf::PortableStructure))
            }).collect()
        };
        for id in flash {
            if let Some(occ) = self.objects.get_mut(&id) {
                occ.flash_as_selected();
            }
        }
    }

    /// C++ CommandXlat.cpp:3490-3516 `MSG_CREATE_SELECTED_GROUP` / `SELECT_TEAM`
    /// pickAndPlay after weeding to `isLocallyControlled()`.
    pub fn queue_create_selected_group_voice(&mut self, unit_ids: &[ObjectId]) {
        let voice_ids: Vec<ObjectId> = unit_ids
            .iter()
            .copied()
            .filter(|&id| self.is_object_locally_controlled(id))
            .collect();
        if voice_ids.is_empty() {
            return;
        }
        self.queue_picked_unit_voice(
            &voice_ids,
            crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Select,
        );
    }

    /// Issue move command to selected objects (with pathfinding)
    pub fn command_move(&mut self, player_id: u32, target_position: Vec3) {
        if let Some(player) = self.roster.players.get(&player_id) {
            let selected: Vec<ObjectId> = player
                .selected_objects
                .iter()
                .copied()
                .filter(|object_id| {
                    self.objects
                        .get(object_id)
                        .is_some_and(|obj| obj.owner_player_id == Some(player_id))
                })
                .collect();
            for &object_id in &selected {
                let is_mobile = self
                    .objects
                    .get(&object_id)
                    .map(|obj| obj.is_mobile())
                    .unwrap_or(false);
                if !is_mobile {
                    continue;
                }

                // Host pathfinding / move channel (default production path).
                self.move_object_with_pathfinding(object_id, target_position, None);
            }
            // C++ VoiceMove from ThingTemplate INI (not `{template}VoiceMove` / UnitVoiceMove).
            let local = self
                .roster.players
                .get(&player_id)
                .map(|p| self.is_local_player(player_id))
                .unwrap_or(false);
            if local {
                self.queue_picked_move_voice(&selected);
            }
            log::trace!(
                "{} commanded {} units to move to {:?}",
                player_id,
                selected.len(),
                target_position
            );
        }
    }

    /// Harness/test-only synchronous direct-order authority boundary.
    ///
    /// Product user input reaches these operations through queued commands in
    /// the logic-frame command phase; do not call this from real input paths.
    pub(crate) fn apply_direct_player_order_with_effects(
        &mut self,
        order: DirectPlayerOrder,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        match order {
            DirectPlayerOrder::Attack { player_id, target } => {
                self.command_attack_with_effects(player_id, target, effects);
            }
            DirectPlayerOrder::Stop { player_id } => {
                self.command_stop_with_effects(player_id, effects);
            }
            DirectPlayerOrder::Move { player_id, dest } => {
                self.command_move(player_id, dest);
            }
            DirectPlayerOrder::AttackMove { player_id, dest } => {
                self.command_attack_move_with_effects(player_id, dest, effects);
            }
        }
    }

    pub(crate) fn apply_object_lifecycle_op_with_effects(
        &mut self,
        op: ObjectLifecycleOp,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> ObjectLifecycleResult {
        match op {
            ObjectLifecycleOp::Create {
                name,
                team,
                spawn_at,
            } => ObjectLifecycleResult::Created(
                self.create_object_with_script_effects(&name, team, spawn_at, None, effects),
            ),
            ObjectLifecycleOp::Destroy { id } => {
                let _ = self.destroy_object_with_effects(id, effects);
                ObjectLifecycleResult::Destroyed
            }
            ObjectLifecycleOp::ForceCompleteConstruction { id } => {
                ObjectLifecycleResult::Bool(self.force_complete_construction(id))
            }
            ObjectLifecycleOp::ClearMovementPath { id } => ObjectLifecycleResult::Bool(
                self.clear_selected_movement_path(id, effects)
                    .unwrap_or_else(|error| {
                        log::error!("Could not clear movement for {id:?}: {error}");
                        false
                    }),
            ),
            ObjectLifecycleOp::AdjustGuardRadius { id, delta } => {
                ObjectLifecycleResult::Radius(self.adjust_unit_guard_radius(id, delta))
            }
            ObjectLifecycleOp::EnqueueProduction {
                producer,
                template_name,
            } => ObjectLifecycleResult::Bool(self.enqueue_production_with_effects(
                producer,
                template_name,
                effects,
            )),
            ObjectLifecycleOp::CancelProduction { id, template_name } => {
                ObjectLifecycleResult::Bool(self.cancel_production(id, template_name))
            }
            ObjectLifecycleOp::CancelProductionAtIndex { id, queue_index } => {
                ObjectLifecycleResult::Bool(self.cancel_production_at_index(id, queue_index))
            }
        }
    }

    #[inline]
    pub fn apply_command_pipeline_op(&mut self, op: CommandPipelineOp) -> bool {
        self.apply_command_pipeline_op_with_effects(op, &mut Default::default())
    }

    pub(crate) fn apply_command_pipeline_op_with_effects(
        &mut self,
        op: CommandPipelineOp,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        match op {
            CommandPipelineOp::Queue { command } => {
                self.queue_command(command);
                false
            }
            CommandPipelineOp::QueueAndProcess { command } => {
                self.queue_and_process_command_with_effects(command, ui)
            }
            CommandPipelineOp::ProcessIfNeeded => self.process_commands_if_needed_with_effects(ui),
        }
    }

    #[inline]
    pub fn apply_session_control_op(&mut self, op: SessionControlOp) -> Result<bool, String> {
        self.apply_session_control_op_with_effects(op, &mut Default::default())
    }

    pub(crate) fn apply_session_control_op_with_effects(
        &mut self,
        op: SessionControlOp,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<bool, String> {
        let mut success = true;
        match op {
            SessionControlOp::SelectObjects { player_id, ids } => {
                self.select_objects(player_id, ids);
            }
            SessionControlOp::SetPaused {
                paused,
                pause_music,
            } => {
                self.set_paused_with_music(paused, pause_music);
            }
            SessionControlOp::SetCameraFollow { id } => {
                self.set_camera_follow_object(id);
            }
            SessionControlOp::StartNewGameWithFaction {
                mode,
                player_id,
                faction_team,
                setup_skirmish_ai,
            } => {
                self.start_new_game_with_faction(mode, player_id, faction_team, setup_skirmish_ai)?;
            }
            SessionControlOp::StartNewGameWithPlayerTemplate {
                mode,
                player_id,
                player_template,
            } => {
                success = self.start_new_game_with_player_template(mode, player_id, player_template)?;
            }
            SessionControlOp::StartNewGameInCampaignSession {
                mode,
                player_id,
                faction_team,
                player_template,
                setup_skirmish_ai,
                is_campaign,
                is_challenge,
            } => {
                self.start_campaign_with_effects(mode, is_campaign, is_challenge, effects)?;
                if let Some(identity) = player_template {
                    if !self.bind_player_template_identity(player_id, identity) {
                        let removed_local = self.local_player_id() == Some(player_id);
                        self.roster.players.remove(&player_id);
                        if removed_local {
                            self.select_local_player(None);
                        }
                        self.definitions.player_setup.player_template_bindings.remove(&player_id);
                        success = false;
                    }
                } else {
                    let _ = self.set_player_team(player_id, faction_team);
                }
                if setup_skirmish_ai {
                    self.setup_skirmish_ai(player_id);
                }
            }
            SessionControlOp::Reset => {
                self.reset_with_effects_checked(effects).map_err(|error| error.to_string())?;
            }
            SessionControlOp::OverrideWorldSize { width, height } => {
                self.override_world_size_with_effects(width, height, effects);
            }
        }
        Ok(success)
    }

    #[inline]
    pub fn apply_host_support_op(&mut self, op: HostSupportOp) -> HostSupportResult {
        match op {
            HostSupportOp::EnsureBarracksBuildingData { id } => {
                HostSupportResult::Bool(self.ensure_barracks_building_data(id))
            }
            HostSupportOp::ForceEnsureBarracksBuildingData { id } => {
                HostSupportResult::Bool(self.force_ensure_barracks_building_data(id))
            }
            HostSupportOp::EnsurePlayerMinSupplies { player_id, floor } => {
                self.ensure_player_min_supplies(player_id, floor);
                HostSupportResult::Unit
            }
            HostSupportOp::UpdateShellWithBudget { dt, budget } => {
                HostSupportResult::Snapshot(self.update_shell_with_budget(dt, budget))
            }
            HostSupportOp::InsertThingTemplate { name, template } => {
                self.definitions.templates.insert(name, template);
                HostSupportResult::Unit
            }
        }
    }

    #[inline]
    pub fn apply_production_authority_op(
        &mut self,
        op: ProductionAuthorityOp,
    ) -> generals_sim::GameLogicResult<ProductionAuthorityResult> {
        self.apply_production_authority_op_with_effects(op, &mut Default::default())
    }

    pub(crate) fn apply_production_authority_op_with_effects(
        &mut self,
        op: ProductionAuthorityOp,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<ProductionAuthorityResult> {
        match op {
            ProductionAuthorityOp::SpawnUnit {
                template,
                team,
                owner_player_id,
                spawn_pos,
            } => {
                let team = match owner_player_id {
                    Some(owner) => match self.roster.players.get(&owner) {
                        Some(player) => player.team,
                        None => return Ok(ProductionAuthorityResult::Spawned(None)),
                    },
                    None => team,
                };
                Ok(ProductionAuthorityResult::Spawned(
                    self.host_spawn_production_unit_with_effects(
                        &template,
                        team,
                        owner_player_id,
                        spawn_pos,
                        ui,
                    ),
                ))
            }
            ProductionAuthorityOp::ApplySpawnReadyCompletions => {
                self.host_apply_production_spawn_ready_completions_with_effects(ui)?;
                Ok(ProductionAuthorityResult::Unit)
            }
        }
    }

    #[inline]
    pub fn apply_host_object_id_op(&mut self, op: HostObjectIdOp) -> HostObjectIdResult {
        self.apply_host_object_id_op_with_effects(op, &mut Default::default())
    }

    pub(crate) fn apply_host_object_id_op_with_effects(
        &mut self,
        op: HostObjectIdOp,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> HostObjectIdResult {
        match op {
            HostObjectIdOp::MarkForDestruction { id, team } => {
                let _ = self.mark_object_for_destruction_with_effects(id, team, effects);
                HostObjectIdResult::Unit
            }
            HostObjectIdOp::Create {
                template,
                team,
                spawn_at,
            } => HostObjectIdResult::Created(
                self.create_object_with_script_effects(&template, team, spawn_at, None, effects),
            ),
        }
    }

    #[inline]
    pub fn apply_host_mutation_op(&mut self, op: HostStateChange) {
        self.apply_host_mutation_op_with_effects(op, &mut Default::default())
    }

    pub(crate) fn apply_host_mutation_op_with_effects(
        &mut self,
        op: HostStateChange,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let frame = self.timing.frame;
        match op {
            HostStateChange::DestroyBomb { id, mark_destroy } => {
                if let Some(obj) = self.host_objects_mut().get_mut(&id) {
                    obj.internal_change_health(-obj.active_body_ledger.health.current);
                    obj.status.destroyed = true;
                }
                if mark_destroy {
                    let _ = self.mark_object_for_destruction_with_effects(id, None, effects);
                }
            }
            HostStateChange::SetModelConditionBits {
                id,
                bits,
                count_update: _,
            } => {
                if let Some(obj) = self.host_objects_mut().get_mut(&id) {
                    obj.model_condition_bits = bits;
                }
            }
            HostStateChange::PowerPlantRodsComplete {
                id,
                model_condition_bits,
            } => {
                let present = if let Some(obj) = self.host_objects_mut().get_mut(&id) {
                    obj.model_condition_bits = model_condition_bits;
                    true
                } else {
                    false
                };
                if present {
                    self.host_objects_mut().replace_power_plant_rods(
                        id,
                        Some(generals_sim::object::PowerPlantRods {
                            extended: true,
                            done_frame: 0,
                        }),
                    );
                }
                self.special_ops.tactical_powers.special_power_completion_log.record_rods_complete();
            }
            HostStateChange::SetWeaponBonusHorde {
                id,
                now_horde,
                was_horde,
                grant: _,
            } => {
                let draw_icon_ui = self.get_draw_icon_ui();
                if let Some(obj) = self.host_objects_mut().get_mut(&id) {
                    let was = obj.armament.bonuses.horde;
                    obj.apply_horde_terrain_decal(was, now_horde, draw_icon_ui);
                }

                let owner = self.objects.get(&id).and_then(|obj| obj.owner_player_id);
                let morale = self.owner_morale_upgrades(owner);
                self.apply_owned_horde_morale(id, now_horde, morale);
                if now_horde != was_horde || now_horde {
                    self.refresh_horde_weapon(id, false);
                }
            }
            HostStateChange::SetPosition {
                id,
                position,
                sticky_follow_tick,
            } => {
                self.set_owned_object_position_with_effects(id, position, frame, effects);
                if sticky_follow_tick {
                    #[cfg(test)] { self.observations.combat.sticky_bomb_follow_ticks = self.observations.combat.sticky_bomb_follow_ticks.saturating_add(1); }
                }
            }
            HostStateChange::ConfigureSpawnedPayload {
                id,
                producer,
                target,
                kind,
            } => {
                if let Some(obj) = self.host_objects_mut().get_mut(&id) {
                    obj.work.producer_id = Some(producer);
                    obj.release_payload(kind, target, glam::Vec3::ZERO);
                }
            }
        }
    }

    /// Borrow the canonical object for one synchronous mutation.
    /// Observation sessions cannot replace its fields or receive implicit writes.
    pub fn with_host_object_mut<R>(
        &mut self,
        id: ObjectId,
        f: impl FnOnce(&mut crate::game_logic::object::Object) -> R,
    ) -> Option<R> {
        let result = self.objects.get_mut(&id).map(f);
        self.admit_object_drawable_deselection(id);
        result
    }

    /// Current ammo on the receiving world's canonical primary weapon.
    pub fn host_authoritative_weapon_ammo(&self, id: ObjectId) -> Option<u32> {
        self.host_object(id)
            .and_then(|o| o.armament.weapon.as_ref())
            .and_then(|w| w.ammo)
    }

    /// Freeze the C++ `Drawable::updateDrawableClipStatus` arguments for all
    /// concrete host WeaponSet slots.
    ///
    /// Read each owned WeaponSet slot in C++ iteration order. Presentation
    /// freezes these facts without selecting a separate entity store.
    pub fn host_authoritative_projectile_clip_statuses(
        &self,
        id: ObjectId,
    ) -> [Option<(u32, u32)>; 3] {
        self.host_object(id)
            .map_or([None; 3], |object| object.drawable_projectile_clip_statuses())
    }

    /// Mutate attack substate via HashMap field borrow so `self.frame` stays readable.
    pub fn host_stamp_attack_substate_at_frame(
        &mut self,
        id: ObjectId,
        sub: crate::game_logic::AttackSubState,
    ) -> Option<u32> {
        let frame = self.timing.frame;
        let obj = self.objects.get_mut(&id)?;
        obj.set_attack_substate(sub);
        obj.set_approach_timestamp(frame);
        Some(frame)
    }

    /// AttackStateMachine substate on the receiving object.
    pub fn host_authoritative_attack_substate(&self, id: ObjectId) -> Option<u8> {
        self.host_object(id)
            .map(|o| o.attack_substate().to_ordinal())
    }

    /// Occupant/garrison count on the receiving world.
    /// TunnelContain redirects to the controlling player's TunnelTracker.
    pub fn host_authoritative_occupant_count(&self, id: ObjectId) -> Option<u16> {
        let outer = self.host_object(id)?;
        Some(self.occupant_count_at(self.redirected_containment_object(outer)))
    }

    pub(crate) fn occupant_count_at(&self, container: &Object) -> u16 {
        let count = if container.is_tunnel_network_style_container() {
            self.economy.infrastructure.tunnel_network.contain_count(container.tunnel_system_key())
        } else if container.is_cave_style_container() {
            self.economy.infrastructure.cave_system.contain_count(container.transit.passengers.cave_index)
        } else {
            container.contained_unit_ids().len()
        };
        count.min(u16::MAX as usize) as u16
    }

    /// Authoritative contained-unit list. Tunnels export the shared player pool
    /// so every entrance shows the same ControlBar inventory.
    pub fn host_authoritative_contained_units(&self, id: ObjectId) -> Vec<ObjectId> {
        let Some(outer) = self.host_object(id) else {
            return Vec::new();
        };
        self.contained_units_at(self.redirected_containment_object(outer))
    }

    pub(crate) fn contained_units_at(&self, container: &Object) -> Vec<ObjectId> {
        if container.is_tunnel_network_style_container() {
            return self
                .economy.infrastructure.tunnel_network
                .contained_for_player(container.tunnel_system_key());
        }
        if container.is_cave_style_container() {
            return self.economy.infrastructure.cave_system.contained_for_index(container.transit.passengers.cave_index);
        }
        container.contained_units()
    }

    /// Current move destination; None means the receiving object is stopped.
    pub fn host_authoritative_move_dest(&self, id: ObjectId) -> Option<[f32; 3]> {
        self.host_object(id)
            .and_then(|o| o.movement.target_position)
            .map(|p| p.to_array())
    }

    /// Current health of the receiving world's canonical body at every phase.
    pub fn host_authoritative_health(&self, id: ObjectId) -> Option<f32> {
        self.host_object(id).map(|o| o.active_body_ledger.health.current)
    }

    /// Authoritative construction: `(percent, under_construction)`.
    /// Fraction is 0–1; use `host_authoritative_construction_cpp` for 0–100.
    pub fn host_authoritative_construction(&self, id: ObjectId) -> Option<(f32, bool)> {
        self.host_object(id)
            .map(|o| (o.work.construction.percent, o.status.under_construction))
    }

    /// C++ construction percent (0–100, −1 complete, −50 sell). Converts at the GW 0–1 boundary.
    pub fn host_authoritative_construction_cpp(&self, id: ObjectId) -> Option<(i32, bool)> {
        let selling = self.host_object(id).map(|o| o.status.sold).unwrap_or(false);
        self.host_authoritative_construction(id).map(|(frac, uc)| {
            (
                crate::game_logic::host_production_buildable_command_residual::host_fraction_to_cpp_construction_percent(
                    frac, uc, selling,
                ),
                uc,
            )
        })
    }

    /// Pose of the receiving world's canonical object.
    pub fn host_authoritative_pose(&self, id: ObjectId) -> Option<[f32; 3]> {
        self.host_object(id).map(|o| o.get_position().to_array())
    }

    /// Cash owned by the receiving player.
    pub fn host_authoritative_cash(&self, player_id: u32) -> Option<u32> {
        self.get_player(player_id).map(|p| p.resources.supplies)
    }

    /// Target of the receiving object; None is an actual cleared target.
    pub fn host_authoritative_target(&self, id: ObjectId) -> Option<ObjectId> {
        self.host_object(id).and_then(|o| o.targeting.target)
    }

    /// The world owns these live values. A comparison session is an observer.
    #[inline]
    pub fn host_object(&self, id: ObjectId) -> Option<&crate::game_logic::object::Object> {
        self.objects.lookup(&id)
    }

    /// Host-authority object map borrow (command apply / AI / shadow).
    /// Presentation dual-read paths must use `PresentationFrame`, not this.
    ///
    /// ```compile_fail
    /// use generals_main::game_logic::GameLogic;
    /// let mut world = GameLogic::new();
    /// let _stolen_store = std::mem::take(&mut world.objects);
    /// ```
    #[inline]
    pub fn host_objects(&self) -> crate::game_logic::HostObjectRead<'_> {
        self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory)
    }

    /// Borrow one live object and this session's audio queue for one operation.
    pub fn with_host_object_audio<R>(
        &mut self,
        id: ObjectId,
        operation: impl FnOnce(&mut Object, &mut crate::game_logic::ObjectAudio<'_>) -> R,
    ) -> Option<R> {
        let object = self.objects.lookup_mut(&id)?;
        let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
        Some(operation(object, &mut audio))
    }

    pub(crate) fn has_unregistered_host_objects(&self) -> bool {
        self.objects.has_unregistered_lookup()
    }

    #[inline]
    pub(crate) fn host_objects_mut(&mut self) -> &mut HostObjectStore {
        &mut self.objects
    }

    #[inline]
    pub fn host_object_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut crate::game_logic::object::Object> {
        self.objects.lookup_mut(&id)
    }

    /// Internal stable storage access for an Object lifecycle callback.
    /// During C++-ordered reset teardown, ordinary ID lookup is empty while
    /// the still-linked Object values remain available to their destructors.
    pub(in crate::game_logic) fn teardown_object(
        &self,
        id: ObjectId,
    ) -> Option<&crate::game_logic::object::Object> {
        self.objects.get(&id)
    }

    pub(in crate::game_logic) fn teardown_object_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<&mut crate::game_logic::object::Object> {
        self.objects.get_mut(&id)
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_object_position(&mut self, id: ObjectId, position: Vec3) {
        let frame = self.timing.frame;
        let (object, partition, triggers) = self
            .host_object_partition_and_trigger_mut(id)
            .expect("fixture Object");
        object.set_position_with_partition_owner(
            position,
            frame,
            &mut crate::game_logic::ScriptPresentationEffects {
                pose_triggers: Some(triggers),
                ..Default::default()
            },
            partition,
        );
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_object_orientation(&mut self, id: ObjectId, angle: f32) {
        let (object, partition) = self
            .host_object_and_partition_mut(id)
            .expect("fixture Object");
        object.set_orientation_with_partition_owner(angle, partition);
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_object_contained_by(
        &mut self,
        id: ObjectId,
        container: Option<ObjectId>,
    ) {
        let (object, partition) = self
            .host_object_and_partition_mut(id)
            .expect("fixture Object");
        object.set_contained_by_with_partition_owner(container, true, partition);
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_object_geometry(
        &mut self,
        id: ObjectId,
        geometry: crate::game_logic::GeometryInfo,
    ) {
        let (object, partition) = self
            .host_object_and_partition_mut(id)
            .expect("fixture Object");
        object.set_geometry_info_with_partition_owner(geometry, partition);
    }

    /// CommandExecutor's non-AI fallback still belongs to this Object owner.
    /// Complete any aircraft takeoff transform before the caller observes success.
    pub(crate) fn set_owned_fallback_attack_target_with_effects(
        &mut self,
        id: ObjectId,
        target: ObjectId,
        forced: bool,
        max_shots: i32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let _ = self.host_object_mut(id);
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        if forced {
            object.set_force_attack(true);
        }
        object.set_target_with_operation(
            Some(target),
            &mut self.events.attack_events,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
        );
        if object.armament.selected_slot().is_some() {
            object.set_max_shots_to_fire(max_shots);
        }
        true
    }

    /// Split command services and the simulation owner for nested aircraft moves.
    pub(crate) fn host_object_attack_audio_partition_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut Object,
        &mut crate::game_logic::host_attack_log::AttackEvents,
        &mut crate::game_logic::SessionAudio,
        &mut crate::game_logic::partition_manager::PartitionManager,
    )> {
        let _ = self.host_object_mut(id)?;
        Some((
            self.objects.get_mut(&id)?,
            &mut self.events.attack_events,
            &mut self.queued_audio_events,
            &mut self.partition_manager,
        ))
    }

    pub(crate) fn host_object_movement_audio_partition_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut Object,
        crate::game_logic::movement_events::MovementEventWriter<'_>,
        &mut crate::game_logic::SessionAudio,
        &mut crate::game_logic::partition_manager::PartitionManager,
    )> {
        let _ = self.host_object_mut(id)?;
        Some((
            self.objects.get_mut(&id)?,
            self.feedback.movement_events.writer(self.timing.frame),
            &mut self.queued_audio_events,
            &mut self.partition_manager,
        ))
    }

    /// A short explicit loan for Object operations that change PartitionData.
    /// Preserve host_object_mut's named-unit observation before splitting fields.
    pub(crate) fn host_object_and_partition_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut Object,
        &mut crate::game_logic::partition_manager::PartitionManager,
    )> {
        let _ = self.host_object_mut(id)?;
        Some((self.objects.get_mut(&id)?, &mut self.partition_manager))
    }

    /// `host_object_and_partition_mut` plus the world's trigger-edge state, for
    /// pose changes that must report trigger edges to this world.
    #[cfg(test)]
    pub(crate) fn host_object_partition_and_trigger_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut Object,
        &mut crate::game_logic::partition_manager::PartitionManager,
        generals_sim::scripting::context::ObjectTriggerEdges<'_>,
    )> {
        let _ = self.host_object_mut(id)?;
        Some((
            self.objects.get_mut(&id)?,
            &mut self.partition_manager,
            generals_sim::scripting::context::ObjectTriggerEdges::new(
                &self.host_trigger_world,
                &self.team_factory,
            ),
        ))
    }

    /// Same named-unit observation as host_objects_mut, with a disjoint owner loan.
    #[cfg(test)]
    pub(crate) fn host_objects_and_partition_mut(
        &mut self,
    ) -> (
        &mut HostObjectStore,
        &mut crate::game_logic::partition_manager::PartitionManager,
    ) {
        let _ = self.host_objects_mut();
        (&mut self.objects, &mut self.partition_manager)
    }

    /// Split the canonical Object and this session's existing audio output.
    /// Preserve the same named-unit observation as host_object_mut.
    pub(crate) fn host_object_and_audio_events_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut crate::game_logic::object::Object,
        &mut crate::game_logic::SessionAudio,
    )> {
        self.objects
            .get_mut(&id)
            .map(|object| (object, &mut self.queued_audio_events))
    }

    /// Borrow the canonical subject and its receiving match's presentation
    /// output together. Preserve named-unit history exactly as host_object_mut.
    #[cfg(test)]
    pub(crate) fn host_object_attack_audio_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut crate::game_logic::Object,
        &mut crate::game_logic::host_attack_log::AttackEvents,
        &mut crate::game_logic::SessionAudio,
    )> {
        let _ = self.host_object_mut(id)?;
        Some((
            self.objects.get_mut(&id)?,
            &mut self.events.attack_events,
            &mut self.queued_audio_events,
        ))
    }

    pub(crate) fn host_object_movement_audio_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut crate::game_logic::Object,
        crate::game_logic::movement_events::MovementEventWriter<'_>,
        &mut crate::game_logic::SessionAudio,
    )> {
        let _ = self.host_object_mut(id)?;
        Some((
            self.objects.get_mut(&id)?,
            self.feedback.movement_events.writer(self.timing.frame),
            &mut self.queued_audio_events,
        ))
    }

    #[cfg(test)]
    pub(crate) fn host_object_and_attack_events_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut crate::game_logic::object::Object,
        &mut crate::game_logic::host_attack_log::AttackEvents,
    )> {
        self.objects
            .get_mut(&id)
            .map(|object| (object, &mut self.events.attack_events))
    }

    pub(crate) fn host_object_ownership_partition_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut Object,
        &mut crate::game_logic::host_owner_log::OwnershipEvents,
        &mut crate::game_logic::partition_manager::PartitionManager,
    )> {
        self.objects.get_mut(&id).map(|object| {
            (
                object,
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            )
        })
    }
    pub(crate) fn host_object_health_partition_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut Object,
        &mut crate::game_logic::HostHealthEvents,
        &mut crate::game_logic::partition_manager::PartitionManager,
    )> {
        self.objects
            .get_mut(&id)
            .map(|object| (object, &mut self.feedback.health_events, &mut self.partition_manager))
    }

    pub(crate) fn set_host_object_name(&mut self, id: ObjectId, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        object.identity.name = name.to_owned();

        true
    }

    /// Set an admitted object's immediate movement goal and record the change
    /// in this world's output. Existing velocity and path state are retained.
    pub fn move_object_to(&mut self, id: ObjectId, position: glam::Vec3) -> bool {
        let frame = self.timing.frame;
        let Some((object, mut movement_events, audio_events)) =
            self.host_object_movement_audio_mut(id)
        else {
            return false;
        };
        if !object.is_mobile() || !object.is_alive() {
            return false;
        }
        object.move_to_at_frame(
            position,
            frame,
            &mut movement_events,
            &mut crate::game_logic::ObjectAudio::queue(audio_events),
        );
        true
    }

    /// Borrow the admitted object and its world's ordered health transport.
    /// Split the owner borrow without selecting another world or copying fields.
    #[cfg(test)]
    pub(crate) fn host_object_and_health_events_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut crate::game_logic::object::Object,
        &mut crate::game_logic::HostHealthEvents,
    )> {
        self.objects
            .get_mut(&id)
            .map(|object| (object, &mut self.feedback.health_events))
    }

    /// Borrow an admitted object and a bounded recorder from the same owner.
    /// No object backlink or ambient selection participates in this operation.
    #[cfg(test)]
    pub(crate) fn host_object_and_movement_events_mut(
        &mut self,
        id: ObjectId,
    ) -> Option<(
        &mut crate::game_logic::object::Object,
        crate::game_logic::movement_events::MovementEventWriter<'_>,
    )> {
        self.objects
            .get_mut(&id)
            .map(|object| (object, self.feedback.movement_events.writer(self.timing.frame)))
    }

    /// Issue attack command to selected objects
    pub fn command_attack(&mut self, player_id: u32, target_id: ObjectId) {
        self.command_attack_with_effects(player_id, target_id, &mut Default::default())
    }

    pub(crate) fn command_attack_with_effects(
        &mut self,
        player_id: u32,
        target_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let frame = self.timing.frame;
        if let Some(player) = self.roster.players.get(&player_id) {
            if self.objects.get(&target_id).is_none() {
                return;
            }

            let selected: Vec<ObjectId> = player
                .selected_objects
                .iter()
                .copied()
                .filter(|object_id| {
                    self.objects
                        .get(object_id)
                        .is_some_and(|obj| obj.owner_player_id == Some(player_id))
                })
                .collect();
            let voice = self.attack_voice_slot(&selected, Some(target_id), false, false, None);
            let mut accepted_attackers = Vec::new();
            for &object_id in &selected {
                if self.flight_deck_ai_do_command_with_effects(
                    object_id,
                    crate::game_logic::host_flight_deck::HostFlightDeckCommand::AttackObject,
                    Some(target_id),
                    None,
                    effects,
                ) {
                    accepted_attackers.push(object_id);
                    continue;
                }

                // This is the default host-authority route used by actual
                // WND/right-click orders.  It must not bypass the same C++
                // WeaponSet legality used by the typed command executor:
                // MASKED/UNATTACKABLE, stealth, relationship, concrete
                // Weapon.ini Anti* mask, and range all apply before we stamp
                // a target or issue a movement path.
                if !matches!(
                    self.get_able_to_attack_specific_object(
                        object_id,
                        target_id,
                        AbleToAttackType::NewTarget,
                        true,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                ) {
                    continue;
                }
                accepted_attackers.push(object_id);

                // Host attack channel (default production path — host ObjectIds only).
                if let Some(obj_mut) = self.objects.get_mut(&object_id) {
                    obj_mut.set_force_attack(false);
                    obj_mut.attack_target_with_operation(
                        target_id,
                        &mut self.events.attack_events,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                        self.timing.frame,
                        &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                    );
                }
                // AIGroup issues the attack order; locomotion advances on later updates.
                if let Some(tpos) = self
                    .objects
                    .get(&target_id)
                    .map(|target| target.get_position())
                {
                    let _ = self.assign_unit_attack_path(object_id, Some(target_id), tpos);
                }
            }
            // C++ VoiceAttack / VoiceAttackAir from ThingTemplate INI (not UnitVoiceAttack).
            let local = self
                .roster.players
                .get(&player_id)
                .map(|p| self.is_local_player(player_id))
                .unwrap_or(false);
            if local {
                self.queue_picked_unit_voice(&accepted_attackers, voice);
            }
            log::trace!(
                "{} commanded {} units to attack object {}",
                player_id,
                accepted_attackers.len(),
                target_id
            );
        }
    }

}

/// C++ `Object::isMassSelectable` (`Object.cpp:3024-3026`):
/// `isSelectable() && !isKindOf(KINDOF_STRUCTURE)`.
fn host_object_is_mass_selectable(obj: &Object) -> bool {
    obj.is_selectable() && !obj.is_kind_of(KindOf::Structure)
}

#[cfg(test)]
mod select_object_cpp_parity_tests;
