//! Structure selling lifecycle, container selling ejection, refunds, and snapshot list.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// C++ OpenContain::onSelling: eject containment passengers.
    /// ParkingPlace runs separately after the selling object enters AI idle.
    pub fn on_selling_container_residual(&mut self, structure_id: ObjectId) {
        self.on_selling_container_residual_with_effects(structure_id, &mut Default::default())
    }

    pub(crate) fn on_selling_container_residual_with_effects(
        &mut self,
        structure_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let Some(container) = self.objects.get(&structure_id) else {
            return;
        };
        // ParkingPlace's docked roster has a host containment projection, but
        // that does not install C++ OpenContain::onSelling on the airfield.
        if container.thing().template.contain_module.kind == ContainModuleKind::None {
            return;
        }
        if container.is_cave_style_container() {
            // CaveContain inherits OpenContain::onSelling, whose virtual
            // roster is the shared CaveIndex tracker. AIExit only enters its
            // state here; the exit update performs the actual removal.
            self.order_owned_passengers_to_exit_with_effects(
                structure_id,
                false,
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
                effects,
            );
            return;
        }
        let pos = container.get_position();
        // Snapshot occupants.
        let occupants: Vec<ObjectId> = self
            .objects
            .get(&structure_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();

        // Eject passengers around structure (OpenContain::onSelling).
        for (i, uid) in occupants.iter().copied().enumerate() {
            if self.objects.get(&structure_id).is_some_and(|container| {
                container.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
            }) {
                if self.objects.get(&uid).is_some_and(|rider| rider.has_ai_update_interface()) {
                    if let Some(config) = self.railed_dock_config(structure_id) {
                        self.railed_dock_unload(structure_id, config, false, effects)
                            .expect("rail selling exit requires its receiving services");
                    }
                }
                #[cfg(test)] { self.sell_passengers_ejected = self.sell_passengers_ejected.saturating_add(1); }
                continue;
            }
            self.remove_owned_occupant_with_bonus_callback(structure_id, uid, effects);
            // Eject residual.
            if let Some(unit) = self.objects.get_mut(&uid) {
                let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
                let offset = glam::Vec3::new(angle.p_cos(), 0.0, angle.p_sin()) * 10.0;
                unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                if !self.set_owned_object_position_with_effects(
                    uid,
                    pos + offset,
                    tree_move_frame,
                    effects,
                ) {
                    #[cfg(test)] { self.sell_passengers_ejected = self.sell_passengers_ejected.saturating_add(1); }
                    continue;
                }
                let unit = self
                    .objects
                    .get_mut(&uid)
                    .expect("position callback preserves this birth");
                unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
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
            #[cfg(test)] { self.sell_passengers_ejected = self.sell_passengers_ejected.saturating_add(1); }
        }

        // C++ TunnelContain::onSelling: last tunnel kicks shared pool passengers.
        let is_tunnel = self
            .objects
            .get(&structure_id)
            .map(|o| {
                o.is_tunnel_network_style_container()
            })
            .unwrap_or(false);
        if is_tunnel {
            let player_id = self
                .objects
                .get(&structure_id)
                .map(|o| o.tunnel_system_key());
            if let Some(player_id) = player_id {
                let tunnel_count = self
                    .objects
                    .registered_values()
                    .filter(|o| {
                        o.is_alive()
                            && o.tunnel_system_key() == player_id
                            && o.id != structure_id
                            && !o.status.sold
                            && (o.is_tunnel_network_style_container())
                    })
                    .count();
                // friend_getTunnelCount()==1 means this is the last (others already gone).
                // Count other live tunnels; if 0, we are last.
                if tunnel_count == 0 {
                    let units = self.tunnel_network.contained_for_player(player_id);
                    for (i, uid) in units.into_iter().enumerate() {
                        let Some(birth) = self.objects.get(&uid).map(|unit| unit.visual_object_generation)
                        else {
                            continue;
                        };
                        let epoch = self.visual_world_epoch;
                        if !self.exit_tunnel_network_unit_with_effects(uid, structure_id, effects) {
                            continue;
                        }
                        if !self.spawn_identity_matches(uid, birth, epoch) {
                            continue;
                        }

                        if let Some(unit) = self.objects.get_mut(&uid) {
                            let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
                            let offset = glam::Vec3::new(angle.p_cos(), 0.0, angle.p_sin()) * 10.0;
                            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ));
                            let _ = unit;
                            if !self.set_owned_object_position_with_effects(uid, pos + offset, tree_move_frame, effects) {
                                continue;
                            }
                            let Some(unit) = self.objects.get_mut(&uid) else { continue };
                            unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ));
                            unit.set_ai_state(
                                AIState::Idle,
                                self.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                            {}
                            unit.set_status_moving(false);
                            unit.set_status_attacking(false);
                        }
                        #[cfg(test)] {
                        self.sell_passengers_ejected =
                            self.sell_passengers_ejected.saturating_add(1);
                        }
                        #[cfg(test)] {
                        self.sell_tunnel_last_ejects =
                            self.sell_tunnel_last_ejects.saturating_add(1);
                        }
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub fn start_sell_object(&mut self, object_id: ObjectId) -> generals_sim::GameLogicResult<bool> {
        self.start_sell_object_with_effects(object_id, &mut Default::default())
    }

    pub(crate) fn start_sell_object_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(obj) = self.objects.get(&object_id) else {
            return Ok(false);
        };
        if !obj.is_alive() || !obj.is_kind_of(KindOf::Structure) {
            return Ok(false);
        }
        // C++ BuildAssistant::sellObject has no UNDER_CONSTRUCTION / RECONSTRUCTING
        // gate (BuildAssistant.cpp:1478-1500). Already-sold matches the sell-list
        // duplicate check.
        if obj.status.sold {
            return Ok(false);
        }
        if obj.is_script_unsellable() {
            return Ok(false);
        }
        if self.sell_list.contains(object_id) {
            return Ok(false);
        }
        let team = obj.team;
        let frame = self.frame;
        if let Some(obj) = self.objects.get_mut(&object_id) {
            // C++ setConstructionPercent(99.9f) on 0..100 scale → host 0.999
            obj.construction_percent = 0.999;

            obj.set_status_sold(true);
            obj.set_status_unselectable(true);
            obj.deselect();
            obj.apply_sell_scaffold_model_conditions();
        }
        // Deselect from all players.
        for p in self.players.values_mut() {
            p.selected_objects.retain(|&id| id != object_id);
        }
        self.admit_local_drawable_deselected(object_id);
        self.sell_list.enqueue(object_id, frame);
        #[cfg(test)] { self.sell_process_starts = self.sell_process_starts.saturating_add(1); }
        // BuildAssistant.cpp: callbacks observe the installed SOLD/list state.
        self.cancel_all_production(object_id);
        self.on_selling_container_residual_with_effects(object_id, effects);
        self.apply_owned_idle(
            object_id,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
        );
        let killed = self.kill_all_parked_units_with_effects(object_id, effects)?;
        #[cfg(test)] { self.sell_parked_units_killed = self.sell_parked_units_killed.saturating_add(killed); }
        // C++ sellObject: destroy mines owned by this structure (producerID).
        let mine_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if !o.is_alive() {
                    return None;
                }
                if o.mine_data.is_none() {
                    return None;
                }
                let producer = o
                    .producer_id
                    .or_else(|| o.mine_data.as_ref().and_then(|m| m.producer_id));
                if producer == Some(object_id) {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for mid in mine_ids {
            let _ = self.destroy_object_with_effects(mid, effects);
            #[cfg(test)] { self.sell_owned_mines_destroyed = self.sell_owned_mines_destroyed.saturating_add(1); }
        }
        let _ = team;
        Ok(true)
    }

    /// C++ BuildAssistant::update sell list residual.

    #[cfg(test)]
    pub(crate) fn update_sell_list(&mut self) {
        self.update_sell_list_with_effects(&mut Default::default())
    }

    pub(crate) fn update_sell_list_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let frame = self.frame;
        let objects = &mut self.objects;
        let finished = self.sell_list.advance(|sale| {
            let obj = objects.get_mut(&sale.object_id)?;
            if !obj.is_alive() {
                return None;
            }
            let step = sale.step(frame, obj.construction_percent);
            obj.construction_percent = step.construction_percent;
            if step.reached_ground {
                obj.apply_sold_model_condition();
            }
            Some(step)
        });
        for id in finished {
            // Refund structure sell value then destroy.
            let (team, owner_player_id, refund) = if let Some(obj) = self.objects.get(&id) {
                let owner_player_id = self.player_owner_for_host_object(obj);
                (
                    obj.team,
                    owner_player_id,
                    self.sell_refund_for_object(obj, owner_player_id),
                )
            } else {
                continue;
            };
            if refund > 0 {
                if let Some(player_id) = owner_player_id {
                    if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.apply_supply_gain(refund, economy_events);
                    }
                }
            }
            // Cancel any leftover production (C++ cancel again at finish).
            self.cancel_all_production(id);
            let _ = self.destroy_object_with_effects(id, effects);
            #[cfg(test)] { self.sell_process_finishes = self.sell_process_finishes.saturating_add(1); }
            let msg = crate::localization::localize("hud.sell.complete", "Structure sold");
            self.queue_radar_message_for_team(team, msg);
        }
    }

    /// C++ `BuildAssistant::update`: a non-zero Object INI `RefundValue`
    /// overrides the ordinary `calcCostToBuild(player) * SellPercentage`
    /// calculation.  The completion paths (normal host tick and coupled
    /// GameWorld writeback) deliberately share this one calculation.
    fn sell_refund_for_object(&self, object: &Object, owner_player_id: Option<u32>) -> u32 {
        let authored_refund = object.thing().template.refund_value;
        if authored_refund != 0 {
            return authored_refund as u32;
        }

        let build_cost = owner_player_id
            .map(|player_id| {
                self.modified_build_cost_supplies(
                    player_id,
                    &object.template_name,
                    object.thing().template.build_cost.supplies,
                )
            })
            .unwrap_or(object.thing().template.build_cost.supplies);
        ((build_cost as f32) * self.session_sell_percentage).max(0.0) as u32
    }

    pub fn is_object_being_sold(&self, id: ObjectId) -> bool {
        self.sell_list.contains(id)
            || self
                .objects
                .get(&id)
                .map(|o| o.status.sold)
                .unwrap_or(false)
    }

    /// C++ `BuildAssistant::xferTheSellList` capture (id + sell frame).
    pub fn sell_list_for_snapshot(&self) -> Vec<(ObjectId, u32)> {
        self.sell_list
            .pending()
            .iter()
            .map(|entry| (entry.object_id, entry.sell_frame))
            .collect()
    }

    /// Restore BuildAssistant sell list so mid-sell buildings keep tearing down.
    pub fn restore_sell_list_from_snapshot(&mut self, entries: &[(ObjectId, u32)]) {
        self.sell_list.restore(entries);
    }
}
