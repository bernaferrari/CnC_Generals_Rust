//! Unmanned reclaim/recrew, tunnel capture, object capture, and passenger ejection.
use super::*;

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn unmanned_reclaim_count_for_test(&self) -> u32 {
        self.unmanned_reclaims
    }

    #[cfg(test)]
    /// C++ PhysicsUpdate collision handoff into `VeterancyCrateCollide`
    /// `IsPilot` re-crew.
    ///
    /// Returns true when the pair was handled (vehicle recrewed, infantry destroyed).
    pub fn try_infantry_unmanned_reclaim(
        &mut self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
    ) -> bool {
        self.try_infantry_unmanned_reclaim_with_effects(
            infantry_id,
            vehicle_id,
            &mut Default::default(),
        ).expect("receiving infantry recrew must complete")
    }

    pub(crate) fn try_infantry_unmanned_reclaim_with_effects(
        &mut self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let (inf_team, inf_owner_player_id, inf_level, is_pilot) =
            match self.objects.get(&infantry_id) {
                Some(inf) => (
                    inf.team,
                    inf.owner_player_id,
                    inf.experience.level,
                    inf.is_alive()
                        && inf
                            .thing()
                            .template
                            .veterancy_crate_collide
                            .as_ref()
                            .is_some_and(|metadata| metadata.supports_pilot_recrew()),
                ),
                None => return Ok(false),
            };
        if is_pilot && self.can_execute_pilot_recrew(infantry_id, vehicle_id) {
            let health_bonus = self.veterancy_health_bonus;
            self.with_object_recrew_inputs(
                vehicle_id,
                |vehicle, ownership, audio, feedback, partition, locomotors| {
                    vehicle.apply_pilot_recrew_with_veterancy_rules(
                        inf_team,
                        inf_owner_player_id,
                        inf_level,
                        ownership,
                        audio,
                        feedback,
                        partition,
                        &health_bonus,
                        locomotors,
                    )
                },
            );
            self.admit_host_radar_disabled_edges(vehicle_id);
            let _ = self.transfer_script_object_name(infantry_id, vehicle_id);
            self.destroy_object_with_effects(infantry_id, effects)?;
            self.unmanned_reclaims = self.unmanned_reclaims.saturating_add(1);
            return Ok(true);
        }
        if !self.can_execute_infantry_unmanned_recrew(infantry_id, vehicle_id) {
            return Ok(false);
        }
        self.complete_infantry_unmanned_recrew(infantry_id, vehicle_id, effects)
    }

    /// PhysicsUpdate.cpp:1182-1205. The hull re-enables its original
    /// UNMANNED reason before defection and the infantry's direct deletion.
    pub(in crate::game_logic) fn complete_infantry_unmanned_recrew(
        &mut self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::object::TimedDisable;

        let Some(infantry) = self.objects.get(&infantry_id) else {
            return Ok(false);
        };
        let infantry_birth = std::sync::Arc::downgrade(&infantry.visual_draw_identity_token);
        let Some(hull) = self.objects.get(&vehicle_id).filter(|object| object.is_unmanned()) else {
            return Ok(false);
        };
        let hull_birth = std::sync::Arc::downgrade(&hull.visual_draw_identity_token);

        self.clear_owned_disabled(vehicle_id, TimedDisable::Unmanned);
        if !self.object_birth_matches(vehicle_id, &hull_birth)
            || !self.object_birth_matches(infantry_id, &infantry_birth)
        {
            return Ok(false);
        }
        // ClearDisabled callbacks may change the claimant's team, so read
        // the same installed infantry again at the defection boundary.
        let infantry = &self.objects[&infantry_id];
        let faction = infantry.team;
        let owner = infantry.owner_player_id;
        let team = infantry
            .team_instance_id
            .or_else(|| owner.and_then(|id| self.host_default_team_id(id)));
        let hull = self.objects.get_mut(&vehicle_id).expect("receiving hull birth");
        hull.status.unmanned_owner_team = None;
        hull.status.unmanned_owner_player_id = None;
        hull.set_private_captured(true);

        match team {
            Some(destination) if hull.owner_player_id.is_some() => {
                self.defect_host_object_with_effects(vehicle_id, destination, 0, effects)?;
            }
            Some(destination) => {
                self.set_host_object_team_with_effects(vehicle_id, destination, effects)?;
            }
            None => {
                hull.set_team_and_owner_with_partition_owner(
                    faction, owner, &mut self.ownership_events, &mut self.partition_manager,
                );
            }
        }
        if !self.object_birth_matches(vehicle_id, &hull_birth)
            || !self.object_birth_matches(infantry_id, &infantry_birth)
        {
            return Ok(false);
        }
        let _ = self.transfer_script_object_name(infantry_id, vehicle_id);
        self.destroy_object_with_effects(infantry_id, effects)?;
        self.unmanned_reclaims = self.unmanned_reclaims.saturating_add(1);
        Ok(true)
    }

    pub(crate) fn on_capture_tunnel_network_residual_with_effects(
        &mut self,
        tunnel_id: ObjectId,
        old_team: Team,
        new_team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let is_tunnel = self
            .objects
            .get(&tunnel_id)
            .map(|o| {
                o.is_tunnel_network_style_container()
            })
            .unwrap_or(false);
        if !is_tunnel {
            return;
        }

        let registered = self.tunnel_network.player_holding_tunnel(tunnel_id);
        let mut new_key = self
            .objects
            .get(&tunnel_id)
            .map(|o| o.tunnel_system_key())
            .unwrap_or_else(|| {
                crate::game_logic::host_tunnel_network::tunnel_system_key(None, new_team)
            });
        let old_key = registered
            .or_else(|| self.unique_player_id_for_team(old_team))
            .unwrap_or_else(|| {
                crate::game_logic::host_tunnel_network::tunnel_system_key(None, old_team)
            });
        if old_key == new_key {
            if old_team == new_team {
                return;
            }
            // `set_team` without owner flip (tests / stale writeback): still
            // rematch onto the new faction's controlling player.
            new_key = self.unique_player_id_for_team(new_team).unwrap_or_else(|| {
                crate::game_logic::host_tunnel_network::tunnel_system_key(None, new_team)
            });
            if old_key == new_key {
                return;
            }
        }

        let remaining_old: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(id, o)| {
                **id != tunnel_id
                    && o.tunnel_system_key() == old_key
                    && o.is_alive()
                    && !o.status.sold
                    && (o.is_tunnel_network_style_container())
            })
            .map(|(id, _)| *id)
            .collect();

        let outcome = self
            .tunnel_network
            .on_tunnel_destroyed(old_key, tunnel_id, &remaining_old);
        if outcome.cave_in {
            for uid in outcome.cave_in_units {
                if let Some(unit) = self.objects.get_mut(&uid) {
                    let containment_actor_id = unit.id;
                    Self::set_owned_containment_in_parts(
                        &mut self.objects,
                        &mut self.partition_manager,
                        &mut self.ai_groups,
                        &mut self.pathfinding_system,
                        containment_actor_id,
                        None,
                        true,
                    );
                    let unit = self
                        .objects
                        .get_mut(&containment_actor_id)
                        .expect("containment operation preserves this birth");
                    unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    unit.set_status_moving(false);
                    unit.set_status_attacking(false);
                    unit.status.destroyed = true;
                    unit.internal_change_health(-unit.health.current);
                }
                // C++ dying-object combat engagement clear goes through the
                // AI decision channel (Object::onDie → aiIdle family); the
                // cave-in eject must log StopAttack under decision authority.
                self.clear_target_decision_aware(uid);
                let _ = self.mark_object_for_destruction_with_effects(uid, Some(new_team), effects);
                self.capture_tunnel_last_ejects = self.capture_tunnel_last_ejects.saturating_add(1);
            }
        } else if let Some(valid) = outcome.remapped_to {
            let pool = self.tunnel_network.contained_for_player(old_key);
            let remapped: Vec<ObjectId> = pool
                .into_iter()
                .filter(|&uid| {
                    self.objects
                        .get(&uid)
                        .is_some_and(|u| u.contained_by == Some(tunnel_id))
                })
                .collect();
            for uid in remapped {
                if let Some(unit) = self.objects.get_mut(&uid) {
                    let containment_actor_id = unit.id;
                    Self::set_owned_containment_in_parts(
                        &mut self.objects,
                        &mut self.partition_manager,
                        &mut self.ai_groups,
                        &mut self.pathfinding_system,
                        containment_actor_id,
                        Some(valid),
                        true,
                    );
                    let unit = self
                        .objects
                        .get_mut(&containment_actor_id)
                        .expect("containment operation preserves this birth");
                }
                self.admit_object_drawable_deselection(uid);
                // C++ Object::onContainedBy restamps m_containedByFrame.
                self.tunnel_network
                    .stamp_contained_by_frame(uid, self.frame);
            }
        }

        self.tunnel_network.on_tunnel_created(new_key, tunnel_id);
        self.capture_tunnel_transfers = self.capture_tunnel_transfers.saturating_add(1);
        // C++ Object::onCapture → getAIUpdateInterface()->aiIdle(CMD_FROM_AI)
        // (Object.cpp:4512-4514): the captured entrance's AI decision flips
        // through the decision channel; GameWorld stays last-writer.
        {}
    }

    #[cfg(test)]
    /// C++ Object::onCapture residual (after ownership flip).
    ///
    /// - OpenContain/TransportContain: kick passengers (tunnels/caves skip)
    /// - AIUpdateInterface::aiIdle when owner changes
    /// - Skirmish AI sells captured faction structures
    /// - Deselect from former owners' selection lists
    pub fn on_capture_object_residual(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
    ) -> generals_sim::GameLogicResult<()> {
        self.on_capture_object_residual_with_effects(
            object_id,
            old_team,
            new_team,
            &mut Default::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn on_capture_object_residual_with_effects(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Compatibility entrypoint for callers that still identify owners by faction.
        self.on_capture_object_owned_with_effects(
            object_id,
            old_team,
            new_team,
            old_team != new_team,
            effects,
            None,
        )?;
        if old_team != new_team {
            // Object::defect owns this phase; retain it only for unmigrated callers.
            self.defect_all_parked_units_with_effects(object_id, effects)?;
            if let Some(object) = self.objects.get_mut(&object_id) {
                object.set_private_captured(true);
                object.deselect();
            }
            self.admit_local_drawable_deselected(object_id);
            for player in self.players.values_mut() {
                player.selected_objects.retain(|&id| id != object_id);
            }
        }
        Ok(())
    }

    #[cfg(test)]
    /// Receiving Object::onCapture callback after the exact team transition.
    /// `owner_changed` compares player identity, independently of faction.
    pub(in crate::game_logic) fn on_capture_object_owned(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
        owner_changed: bool,
    ) -> generals_sim::GameLogicResult<()> {
        self.on_capture_object_owned_with_effects(
            object_id,
            old_team,
            new_team,
            owner_changed,
            &mut Default::default(),
            None,
        )
    }

    pub(in crate::game_logic) fn on_capture_object_owned_with_effects(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
        owner_changed: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        capture_context: Option<ObjectCapture>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let captured_owner_player_id = self.player_owner_for_host_object(object);

        // Object.cpp:4514: aiIdle precedes score credit and module callbacks.
        if owner_changed && object.has_ai_update_interface() {
            if let Some(object) = self.objects.get_mut(&object_id) {
                object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                object.set_status_moving(false);
                object.set_status_attacking(false);
                object.set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            self.clear_target_decision_aware(object_id);
        }
        // ScoreKeeper.cpp:196–224 counts structures only, with scoring enabled.
        if self.is_scoring_enabled()
            && self
                .objects
                .get(&object_id)
                .is_some_and(|object| object.is_kind_of(KindOf::Structure))
        {
            let score_facts = self.objects.get(&object_id).map(|object| {
                (
                    object.template_name.clone(),
                    super::super::super::score_kind_of(object.get_template()),
                )
            });
            if let (Some((name, mask)), Some(player)) = (
                score_facts,
                captured_owner_player_id.and_then(|player_id| self.get_player_mut(player_id)),
            ) {
                player.statistics.record_captured(&name, &mask);
            }
        }

        if !self.run_object_capture_modules(
            object_id, old_team, new_team, owner_changed, capture_context.as_ref(), effects,
        )? {
            return Ok(());
        }

        // C++ Player::becomingTeamMember → awardInitialCaptureBonus always
        // resets depositOnFrame. Recapture must re-arm the 12s clock even
        // when InitialCaptureBonus was already paid.
        if crate::game_logic::host_oil_derrick::is_oil_derrick_template(
            self.objects
                .get(&object_id)
                .map(|o| o.template_name.as_str())
                .unwrap_or(""),
        ) {
            if new_team == Team::Neutral {
                self.oil_derricks.mark_neutral_owner(object_id);
            } else {
                let owner_key = captured_owner_player_id.unwrap_or(u32::MAX);
                if self
                    .oil_derricks
                    .note_non_neutral_gain(object_id, owner_key)
                {
                    let interval = self
                        .objects
                        .get(&object_id)
                        .map_or(
                            crate::game_logic::host_oil_derrick::LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
                            |object| {
                                crate::game_logic::host_oil_derrick::auto_deposit_values(
                                    object.get_template(),
                                    crate::game_logic::host_oil_derrick::LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
                                )
                            },
                        )
                        .deposit_interval_frames;
                    self.oil_derricks
                        .reschedule_after_capture(object_id, self.frame, interval);
                }
            }
        }

        // C++ TechBuildingBehavior MODELCONDITION_CAPTURED residual:
        // playable side owner → set CAPTURED; neutral → clear.
        let is_tech = self
            .objects
            .get(&object_id)
            .map(|o| {
                let n = o.template_name.to_ascii_lowercase();
                n.starts_with("tech")
                    || crate::game_logic::host_oil_derrick::is_oil_derrick_template(
                        &o.template_name,
                    )
                    || n.contains("oilrefinery")
                    || n.contains("hospital")
                    || n.contains("artilleryplatform")
                    || n.contains("reinforcementpad")
                    || n.contains("repairbay") && n.contains("tech")
            })
            .unwrap_or(false);
        if is_tech {
            let playable = new_team != Team::Neutral;
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.set_captured_model_condition(playable);
            }
            self.capture_tech_model_updates = self.capture_tech_model_updates.saturating_add(1);
        }

        // Object.cpp:4531-4538 follows all behavior callbacks.
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.handle_partition_cell_maintenance_with_partition_owner(
                &mut self.partition_manager,
            );
            object.set_script_unsellable(false);
        }

        // Skirmish AI sells captured faction structures (C++ isSkirmishAIPlayer residual).
        let new_owner_is_ai = captured_owner_player_id
            .and_then(|player_id| self.players.get(&player_id))
            .is_some_and(|player| self.ai_manager.ai_difficulty(player.id).is_some());
        let is_faction = self
            .objects
            .get(&object_id)
            .map(|o| o.is_faction_structure())
            .unwrap_or(false);
        if owner_changed && new_owner_is_ai && is_faction {
            // C++ TheBuildAssistant->sellObject(this)
            let _ = self.start_sell_object_with_effects(object_id, effects)?;
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ TransportContain::onCapture and the Helix/Overlord overrides.
    pub fn on_capture_kick_passengers(
        &mut self,
        container_id: ObjectId,
        old_team: Team,
        new_team: Team,
    ) {
        self.on_capture_kick_passengers_owned(container_id, old_team != new_team);
    }

    #[cfg(test)]
    /// Module capture handling uses concrete owner identity, independently of faction.
    pub(in crate::game_logic) fn on_capture_kick_passengers_owned(
        &mut self,
        container_id: ObjectId,
        owner_changed: bool,
    ) {
        self.on_capture_kick_passengers_owned_with_effects(
            container_id,
            owner_changed,
            &mut Default::default(),
        )
        .expect("capture passengers fixture requires a receiving Team");
    }

    pub(super) fn on_capture_kick_passengers_owned_with_effects(
        &mut self,
        container_id: ObjectId,
        owner_changed: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.objects.get(&container_id).is_some_and(|container| {
            container.is_helix_transport || container.is_overlord_style_container()
        }) {
            // Neither override calls TransportContain::onCapture for the hull.
            // The nested transfer may call it on the payload itself.
            return self.capture_overlord_helix_payload_with_effects(container_id, effects);
        }
        self.capture_passengers_owned_with_effects(container_id, owner_changed, false, effects);
        Ok(())
    }

    #[cfg(test)]
    /// Object::defect's post-voice removeAllContained(TRUE) phase, independent
    /// of whether the owners differ. The earlier onCapture already transferred
    /// any portable rider, so do not invoke that rider's capture callbacks again.
    pub(in crate::game_logic) fn on_defect_kick_passengers_owned(&mut self, container_id: ObjectId) {
        self.on_defect_kick_passengers_owned_with_effects(container_id, &mut Default::default());
    }

    pub(in crate::game_logic) fn on_defect_kick_passengers_owned_with_effects(
        &mut self,
        container_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.capture_passengers_owned_with_effects(container_id, true, true, effects);
    }

    pub(super) fn capture_passengers_owned_with_effects(
        &mut self,
        container_id: ObjectId,
        owner_changed: bool,
        immediate: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let Some(container) = self.objects.get(&container_id) else {
            return;
        };
        // C++ GarrisonContain inherits OpenContain's no-op `onCapture`; only
        // Object::defect's separate `isKickOutOnCapture` path removes occupants.
        // Do not turn an ordinary apparent-controller recalculation on the
        // first arriving rider into an immediate Garrison ejection.
        if !immediate && container.is_garrison_contain() {
            return;
        }
        // C++ TunnelContain/CaveContain isKickOutOnCapture = false.
        if container.is_tunnel_network_style_container()
            || container.is_cave_style_container()
        {
            return;
        }

        if !owner_changed {
            return;
        }

        let portable_id = container.overlord_portable_occupant;
        // C++ OverlordContain::isKickOutOnCapture: FALSE unless redirected bunker.
        let overlord_no_redirect = container.is_overlord_style_container()
            && !container.is_helix_transport
            && self.redirected_containment_owner(container_id) == container_id;
        if overlord_no_redirect {
            return;
        }

        let pos = container.get_position();
        let unmanned = container.status.disabled_unmanned;
        let is_garrison = container.is_garrison_contain();
        let uses_exit_busy = container.uses_transport_contain_exit_busy();
        let can_contain = container.can_contain();
        let template_lc = container.template_name.to_ascii_lowercase();
        let is_overlord_helix = container.is_overlord_style_container()
            || container.is_helix_transport
            || portable_id.is_some();
        let walk_exit = !immediate
            && !is_overlord_helix
            && !unmanned
            && !is_garrison
            && (uses_exit_busy || can_contain || {
                template_lc.contains("humvee")
                    || template_lc.contains("chinook")
                    || template_lc.contains("crawler")
                    || template_lc.contains("battlebus")
                    || template_lc.contains("technical")
                    || template_lc.contains("outpost")
                    || template_lc.contains("helix")
            });
        let mut occupants: Vec<ObjectId> = container
            .contained_units()
            .into_iter()
            .filter(|&id| Some(id) != portable_id)
            .collect();
        occupants.retain(|&id| {
            !self.objects.get(&id).is_some_and(|occ| {
                occ.is_kind_of(KindOf::PortableStructure)
            })
        });
        if let Some(pid) = portable_id {
            if let Some(addon) = self.objects.get(&pid) {
                occupants.extend(addon.contained_units());
            }
        }
        if occupants.is_empty() {
            return;
        }
        // C++ TransportContain::onCapture: unmanned → removeAllContained;
        // otherwise orderAllPassengersToExit (walk + ExitDelay).
        // Overlord/Helix infantry use Object.cpp:6187-6191 removeAllContained.
        if walk_exit {
            let n = occupants.len() as u32;
            if let Some(c) = self.objects.get_mut(&container_id) {
                c.unit_ai_runtime.update_transport_movement(|movement| {
                    movement.pending_evacuate = true;
                });
            }
            self.capture_kick_outs = self.capture_kick_outs.saturating_add(n);
            return;
        }
        for (i, uid) in occupants.into_iter().enumerate() {
            if self.objects.get(&container_id).is_some_and(|container| {
                container.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
            }) {
                self.railed_remove_contained_with_effects(container_id, uid, effects)
                    .expect("rail capture removal requires its receiving services");
                self.capture_kick_outs = self.capture_kick_outs.saturating_add(1);
                continue;
            }
            self.remove_owned_occupant_with_bonus_callback(container_id, uid, effects);
            if let Some(pid) = portable_id {
                self.remove_owned_occupant_with_bonus_callback(pid, uid, effects);
            }
            if let Some(unit) = self.objects.get_mut(&uid) {
                let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
                let offset = glam::Vec3::new(angle.cos(), 0.0, angle.sin()) * 10.0;
                unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                if !self.set_owned_object_position_with_effects(
                    uid,
                    pos + offset,
                    tree_move_frame,
                    effects,
                ) {
                    continue;
                }
                let unit = self
                    .objects
                    .get_mut(&uid)
                    .expect("position callback preserves this birth");
                unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                {}
                let containment_actor_id = unit.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let unit = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                unit.set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                {}
                unit.set_status_moving(false);
                unit.set_status_attacking(false);
            }
            self.capture_kick_outs = self.capture_kick_outs.saturating_add(1);
        }
    }
}
