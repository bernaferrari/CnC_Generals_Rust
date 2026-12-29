//! Host scripts `impl GameLogic` — `ambush_leaflet`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! paradrop / ambush / leaflet / sneak attack / unit queries
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    #[cfg(test)]
    /// Queue a host residual America Paradrop / Airborne mission from DoSpecialPower.
    /// Returns mission id when the power maps to a supported residual kind.
    /// Residual unit_count for a queued/completed host paradrop mission.
    pub fn paradrop_mission_unit_count(&self, mission_id: u32) -> Option<u32> {
        self.special_ops.deployments.host_paradrops.get(mission_id).map(|m| m.unit_count)
    }

    #[cfg(test)]
    pub fn queue_paradrop(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.queue_paradrop_with_effects(
            power,
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn queue_paradrop_with_effects(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use crate::game_logic::host_paradrop::{HostParadropKind, PARADROP_TEMPLATE};
        let kind = HostParadropKind::from_command_power(power)?;
        let (source_team, source_owner_player_id) = {
            let source = self.objects.get(&source_object)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        let frame = self.timing.frame;

        // Prefer the kind's authored template; Tank falls back to Crusader.
        // Infantry General keeps Infa_AmericaInfantryRanger (not USA Rangers).
        let preferred = kind.unit_template();
        let unit_template = if self.definitions.templates.contains_key(preferred) {
            preferred.to_string()
        } else if let Some(fallback) = kind
            .fallback_template()
            .filter(|name| self.definitions.templates.contains_key(*name))
        {
            fallback.to_string()
        } else {
            self.ensure_paradrop_kind_template(kind);
            preferred.to_string()
        };

        // C++ findOCL science UpgradeOCL: Tank 1/2/3 Crusaders, USA/Infa 5/10/20.
        let unit_count = {
            let sciences: Vec<&str> = source_owner_player_id
                .and_then(|player_id| self.roster.players.get(&player_id))
                .filter(|player| player.team == source_team)
                .into_iter()
                .flat_map(|player| {
                    player
                        .unlocked_sciences
                        .iter()
                        .map(|science| science.as_str())
                })
                .collect();
            kind.payload_count_from_sciences(sciences)
        };
        let id = self.special_ops.deployments.host_paradrops.queue_with_unit_count_for_owner(
            kind,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            frame,
            unit_template,
            unit_count,
        );

        let authored = self.has_authored_paradrop_parachute()
            && self.special_ops.deployments.host_paradrops.get(id).is_some_and(|mission| mission.is_tier_one_ranger_delivery());
        let plane = self.spawn_paradrop_cargo_plane_with_effects(
            source_object, target_position, authored, effects,
        );
        if authored {
            if let Some(transport) = plane {
                self.special_ops.deployments.host_paradrops.bind_tier_one_transport(id, transport);
            } else {
                self.special_ops.deployments.host_paradrops.cancel_drop(id);
            }
        } else {
            self.economy.income.host_deliver_payloads.queue_for_owner(
                crate::game_logic::host_deliver_payload::HostDeliverPayloadKind::AmericaParadrop,
                source_object,
                source_team,
                source_owner_player_id,
                target_position,
                frame,
                String::new(),
            );
        }

        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponMuzzleFlash,
            self.objects
                .get(&source_object)
                .map(|o| o.get_position())
                .unwrap_or(target_position),
            frame,
            Some(source_object),
            None,
        );
        Some(id)
    }

    /// Insert the kind's authored payload template when the store is empty.
    pub(in super::super) fn ensure_paradrop_kind_template(
        &mut self,
        kind: crate::game_logic::host_paradrop::HostParadropKind,
    ) {
        use crate::game_logic::host_paradrop::HostParadropKind;
        let name = kind.unit_template();
        if self.definitions.templates.contains_key(name) {
            return;
        }
        let mut t = ThingTemplate::new(name);
        match kind {
            HostParadropKind::TankParadrop => {
                t.add_kind_of(KindOf::Vehicle)
                    .add_kind_of(KindOf::Selectable)
                    .add_kind_of(KindOf::Attackable)
                    .set_health(400.0)
                    .set_cost(800, 0);
            }
            HostParadropKind::AmericaParadrop | HostParadropKind::InfantryParadrop => {
                t.add_kind_of(KindOf::Infantry)
                    .add_kind_of(KindOf::Selectable)
                    .add_kind_of(KindOf::Attackable)
                    .set_health(100.0)
                    .set_cost(100, 0);
            }
        }
        self.definitions.templates.insert(name.to_string(), t);
    }
    #[cfg(test)]
    /// Advance pending host paradrops to drop frame and spawn infantry near target.
    pub fn update_paradrops(&mut self) {
        self.update_paradrops_with_effects(&mut Default::default())
    }

    pub(crate) fn update_paradrops_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.special_ops.deployments.host_paradrops.clear_frame_events();

        let plans = self.special_ops.deployments.host_paradrops.plan_due_drops(self.timing.frame);
        for plan in plans {
            if plan.transport_object_id.is_some() {
                if let Err(error) = self.release_tier_one_ranger(&plan, effects) {
                    self.special_ops.deployments.host_paradrops.cancel_drop(plan.mission_id);
                    log::error!("Ranger paradrop {}: {error}", plan.mission_id);
                }
                continue;
            }
            if !self.definitions.templates.contains_key(&plan.unit_template) {
                self.ensure_paradrop_kind_template(plan.kind);
            }
            let template_name = if self.definitions.templates.contains_key(&plan.unit_template) {
                plan.unit_template.clone()
            } else {
                crate::game_logic::host_paradrop::PARADROP_TEMPLATE.to_string()
            };

            let mut spawned: Vec<ObjectId> = Vec::with_capacity(plan.spawn_positions.len());
            for pos in &plan.spawn_positions {
                if let Some(id) = self.create_object_for_owner_or_team_with_effects(
                    &template_name,
                    plan.source_team,
                    plan.source_owner_player_id,
                    *pos,
                    None,
                    effects,
                ) {
                    // C++ Paradrop PutInContainer AmericaParachute + ParachuteDirectly
                    // residual: elevated infantry freefall aiming at LZ.
                    if let Some(obj) = self.objects.get_mut(&id) {
                        // Elevate residual if spawn is near ground.
                        let mut p = obj.get_position();
                        if p.y < 80.0 {
                            p.y = 120.0;
                            let _ = obj;
                            if !self.set_owned_object_position_with_effects(id, p, self.timing.frame, effects) {
                                continue;
                            }
                        }
                        let Some(obj) = self.objects.get_mut(&id) else { continue };
                        obj.apply_eject_parachuting();
                    }
                    if self.set_parachute_override_destination(id, plan.target_position) {
                        self.economy.income.host_deliver_payloads
                            .record_parachute_directly_override();
                    }
                    spawned.push(id);
                }
            }

            self.queue_audio_event(
                AudioEventRequest::new(plan.kind.drop_audio())
                    .with_object(plan.source_object)
                    .with_position(plan.target_position)
                    .with_priority(190),
            );
            let _ = self.weapons.combat_particles.spawn(
                CombatParticleKind::DeathExplosion,
                plan.target_position,
                self.timing.frame,
                Some(plan.source_object),
                None,
            );

            let spawned_count = spawned.len();
            self.special_ops.deployments.host_paradrops
                .record_drop_complete(plan.mission_id, spawned);

            self.complete_paradrop_cargo(plan.source_object);

            log::info!(
                "Host paradrop {} mission {} completed at {:?} (spawned={}/{})",
                plan.kind.label(),
                plan.mission_id,
                plan.target_position,
                spawned_count,
                plan.spawn_positions.len()
            );
        }
    }

    pub(in crate::game_logic) fn has_authored_paradrop_parachute(&self) -> bool {
        use crate::game_logic::host_paradrop::PARADROP_PARACHUTE_CONTAINER;
        self.definitions.templates
            .get(PARADROP_PARACHUTE_CONTAINER)
            .is_some_and(|template| template.transport.contain_module.parachute.is_some())
    }

    fn release_tier_one_ranger(
        &mut self,
        plan: &crate::game_logic::host_paradrop::HostParadropDropPlan,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_paradrop::PARADROP_PARACHUTE_CONTAINER;
        use gamelogic::contain_module_overrides::ContainModuleDataKind;

        let Some(mission) = self.special_ops.deployments.host_paradrops.get(plan.mission_id) else {
            return Ok(());
        };
        let ordinal = mission.spawned_unit_ids.len();
        let transport = plan.transport_object_id.ok_or_else(|| {
            generals_sim::GameLogicError::Configuration("Ranger paradrop has no transport".into())
        })?;
        let Some(plane) = self.objects.get(&transport).filter(|plane| plane.is_alive()) else {
            return Err(generals_sim::GameLogicError::InvalidObject(transport.0));
        };
        let exit = plane.get_template().draw.receiving_client_template.as_ref().and_then(|template| {
            template.behavior_modules().iter().find_map(|entry| {
                let data = entry.data.read();
                let ContainModuleDataKind::Transport(data) =
                    ContainModuleDataKind::from_module_data(&*data)?
                else {
                    return None;
                };
                Some((
                    data.exit_bone.clone(),
                    data.orient_like_container_on_exit.then(|| plane.get_orientation()),
                    data.keep_container_velocity_on_exit.then_some(plane.movement.velocity),
                    data.exit_pitch_rate,
                ))
            })
        });
        let mut exit_position = plane.get_position();
        if let Some((bone, _, _, _)) = exit.as_ref().filter(|(bone, ..)| !bone.is_empty()) {
            let assets = self.application_assets();
            let mut bone_effects = effects.reborrow();
            if bone_effects.pristine_bones.is_none() {
                bone_effects.pristine_bones = assets.as_deref().map(|assets| assets as _);
            }
            // With no drawable/content recipient, TransportContain keeps the hull position.
            if bone_effects.pristine_bones.is_some() || bone_effects.view.is_some() {
                if let Some(local) = self
                    .containment_pristine_bone_local_optional(transport, bone, &mut bone_effects)
                    .map_err(generals_sim::GameLogicError::Configuration)?
                {
                    exit_position = plane.get_transform_matrix().transform_point3(local);
                }
            }
        }
        // DeliveringState applies the authored DropOffset Z:-10 to the exiting item.
        let position = exit_position - Vec3::Y * 10.0;
        let mut created = Vec::with_capacity(2);
        let result = (|| {
            let rider = self.spawn_paradrop_object(plan, &plan.unit_template, position, &mut created, effects)?;
            let (rider_id, (rider_generation, rider_epoch)) = rider;
            if !self.spawn_identity_matches(rider_id, rider_generation, rider_epoch) {
                return Err(generals_sim::GameLogicError::InvalidObject(rider_id.0));
            }
            let (chute_id, (chute_generation, chute_epoch)) = self.spawn_paradrop_object(
                plan, PARADROP_PARACHUTE_CONTAINER, position, &mut created, effects,
            )?;
            if !self.spawn_identity_matches(rider_id, rider_generation, rider_epoch)
                || !self.spawn_identity_matches(chute_id, chute_generation, chute_epoch)
                || !self.parachute_can_contain(chute_id, rider_id)
                || !self.attach_parachute_rider_owned(chute_id, rider_id, effects)?
            {
                return Err(generals_sim::GameLogicError::Configuration(
                    "Ranger could not enter its paradrop parachute".into(),
                ));
            }
            if let Some(chute) = self.objects.get_mut(&chute_id) {
                chute.note_producer(transport);
                chute.set_parachute_override_destination(plan.target_position);
                // TransportContain::onRemoving transfers heading and applies the
                // parent's velocity as a mass-scaled motive force to the chute.
                if let Some((_, heading, velocity, pitch_rate)) = exit {
                    if let Some(heading) = heading {
                        chute.set_orientation_with_partition_owner(heading, &mut self.partition_manager);
                    }
                    if let Some(velocity) = velocity {
                        chute.apply_motive_force(velocity * chute.physics_get_mass(), self.timing.frame);
                        chute.motion.shock.pitch_rate = chute.motion.physics.center_of_mass_offset * pitch_rate;
                    }
                }
            }
            if let Some(rider) = self.objects.get_mut(&rider_id) {
                rider.note_producer(transport);
            }
            self.special_ops.deployments.host_paradrops.parachutes_dropped =
                self.special_ops.deployments.host_paradrops.parachutes_dropped.saturating_add(1);
            Ok(rider_id)
        })();
        let rider = match result {
            Ok(id) => id,
            Err(error) => {
                for (id, (generation, epoch)) in created.into_iter().rev() {
                    if self.spawn_identity_matches(id, generation, epoch) {
                        self.destroy_object_with_effects(id, effects)?;
                    }
                }
                return Err(error);
            }
        };
        if ordinal == 0 {
            self.queue_audio_event(
                AudioEventRequest::new(plan.kind.drop_audio())
                    .with_object(plan.source_object)
                    .with_position(plan.target_position)
                    .with_priority(190),
            );
        }
        self.special_ops.deployments.host_paradrops.record_tier_one_ranger_release(plan.mission_id, self.timing.frame, rider);
        Ok(())
    }

    fn spawn_paradrop_object(
        &mut self,
        plan: &crate::game_logic::host_paradrop::HostParadropDropPlan,
        template: &str,
        position: Vec3,
        created: &mut Vec<(ObjectId, (u64, u64))>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(ObjectId, (u64, u64))> {
        match self.create_object_for_owner_or_team_with_birth_checked(
            template,
            plan.source_team,
            plan.source_owner_player_id,
            position,
            None,
            effects,
        ) {
            Ok(Some(birth)) => {
                created.push(birth);
                Ok(birth)
            }
            Ok(None) => Err(generals_sim::GameLogicError::Configuration(format!(
                "could not create paradrop object {template}"
            ))),
            Err(error) => {
                created.extend(error.committed);
                Err(error.error)
            }
        }
    }

    fn complete_paradrop_cargo(&mut self, source: ObjectId) {
        use crate::game_logic::host_deliver_payload::HostDeliverPayloadKind;
        for cargo in self.economy.income.host_deliver_payloads.plan_due_drops(self.timing.frame) {
            if cargo.kind == HostDeliverPayloadKind::AmericaParadrop && cargo.source_object == source {
                self.economy.income.host_deliver_payloads.record_drop_complete(cargo.mission_id, Vec::new(), 0);
            }
        }
    }

    #[cfg(test)]
    /// Residual unit_count for a queued/completed host ambush mission.
    pub fn ambush_mission_unit_count(&self, mission_id: u32) -> Option<u32> {
        self.special_ops.deployments.host_ambushes.get(mission_id).map(|m| m.unit_count)
    }

    #[cfg(test)]
    /// Queue a host residual GLA Rebel Ambush mission from DoSpecialPower.
    /// Returns mission id when the power maps to a supported residual kind.
    pub fn queue_ambush(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.queue_ambush_with_effects(
            power,
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn queue_ambush_with_effects(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use crate::game_logic::host_ambush::{HostAmbushKind, resolve_ambush_ocl_payload};
        let kind = HostAmbushKind::from_command_power(power)?;
        let (source_team, source_owner_player_id) = {
            let source = self.objects.get(&source_object)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        let frame = self.timing.frame;

        // C++ OCLSpecialPower::findOCL: controlling player's sciences only.
        let sciences: Vec<&str> = source_owner_player_id
            .and_then(|player_id| self.roster.players.get(&player_id))
            .filter(|player| player.team == source_team)
            .into_iter()
            .flat_map(|player| {
                player
                    .unlocked_sciences
                    .iter()
                    .map(|science| science.as_str())
            })
            .collect();
        let payload = resolve_ambush_ocl_payload(sciences);
        self.ensure_ambush_unit_template(&payload.unit_template);
        let unit_template = if self.definitions.templates.contains_key(&payload.unit_template) {
            payload.unit_template
        } else {
            self.ensure_ambush_infantry_template();
            crate::game_logic::host_ambush::AMBUSH_TEMPLATE.to_string()
        };

        let id = self.special_ops.deployments.host_ambushes.queue_with_unit_count_for_owner(
            kind,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            frame,
            unit_template,
            payload.unit_count,
        );

        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponMuzzleFlash,
            self.objects
                .get(&source_object)
                .map(|o| o.get_position())
                .unwrap_or(target_position),
            frame,
            Some(source_object),
            None,
        );
        // C++ ObjectCreationList::create is synchronous in doSpecialPowerAtLocation.
        self.spawn_due_ambushes_with_effects(effects);
        Some(id)
    }

    /// Ensure the leftover OCL CreateObject template exists (Chem/Demo/Slth/base).
    pub(in super::super) fn ensure_ambush_unit_template(&mut self, name: &str) {
        if name.is_empty() || self.definitions.templates.contains_key(name) {
            return;
        }
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(100.0)
            .set_cost(100, 0);
        self.definitions.templates.insert(name.to_string(), t);
    }

    /// Ensure residual infantry template used by GLA Ambush spawn path.
    pub(in super::super) fn ensure_ambush_infantry_template(&mut self) {
        use crate::game_logic::host_ambush::AMBUSH_TEMPLATE;
        self.ensure_ambush_unit_template(AMBUSH_TEMPLATE);
    }

    #[cfg(test)]
    /// Advance pending host ambushes to spawn frame and create infantry near target.
    pub fn update_ambushes(&mut self) {
        self.update_ambushes_with_effects(&mut Default::default())
    }

    pub(crate) fn update_ambushes_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.special_ops.deployments.host_ambushes.clear_frame_events();

        // C++ FadeIn: clear STEALTHED after FadeTime frames.
        let fade_due = self.special_ops.deployments.host_ambushes.take_due_fade_clears(self.timing.frame);
        for id in fade_due {
            if let Some(o) = self.objects.get_mut(&id) {
                if o.display.appearance.ambush_fade_in {
                    o.set_status_stealthed(false);
                    o.display.appearance.ambush_fade_in = false;
                }
            }
        }

        self.spawn_due_ambushes_with_effects(effects);
    }

    fn spawn_due_ambushes_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let plans = self.special_ops.deployments.host_ambushes.plan_due_spawns(self.timing.frame);
        for plan in plans {
            if !self.definitions.templates.contains_key(&plan.unit_template) {
                self.ensure_ambush_infantry_template();
            }
            let template_name = if self.definitions.templates.contains_key(&plan.unit_template) {
                plan.unit_template.clone()
            } else {
                crate::game_logic::host_ambush::AMBUSH_TEMPLATE.to_string()
            };

            let mut spawned: Vec<ObjectId> = Vec::with_capacity(plan.spawn_positions.len());
            for pos in &plan.spawn_positions {
                if let Some(id) = self.create_object_for_owner_or_team_with_effects(
                    &template_name,
                    plan.source_team,
                    plan.source_owner_player_id,
                    *pos,
                    None,
                    effects,
                ) {
                    // C++ CreateObject FadeIn: STEALTHED until FadeTime.
                    if crate::game_logic::host_ambush::AMBUSH_FADE_IN {
                        if let Some(o) = self.objects.get_mut(&id) {
                            o.set_status_stealthed(true);
                            o.display.appearance.ambush_fade_in = true;
                        }
                        self.special_ops.deployments.host_ambushes.schedule_fade_in(id, self.timing.frame);
                    }
                    // C++ DiesOnBadLand: drown on water/cliff spawn cell.
                    if crate::game_logic::host_ambush::AMBUSH_DIES_ON_BAD_LAND {
                        let (cliff, water) = self.sample_stun_surface_at(*pos);
                        if water || cliff {
                            if let Some(o) = self.objects.get_mut(&id) {
                                o.motion.surface.cell_is_underwater = water;
                                {
                                    o.internal_change_health(-o.active_body_ledger.health.current);
                                }
                                o.status.destroyed = true;
                                o.status.effectively_dead = true;
                                o.display.appearance.ambush_fade_in = false;
                                o.set_status_stealthed(false);
                            }
                            self.special_ops.deployments.host_ambushes.record_dies_on_bad_land_kill();
                            let _ = self.mark_object_for_destruction_with_effects(id, None, effects);
                            // Do not count drowned residual as successful spawn.
                            continue;
                        }
                    }
                    spawned.push(id);
                }
            }

            self.queue_audio_event(
                AudioEventRequest::new(plan.kind.spawn_audio())
                    .with_object(plan.source_object)
                    .with_position(plan.target_position)
                    .with_priority(190),
            );
            let _ = self.weapons.combat_particles.spawn(
                CombatParticleKind::DeathExplosion,
                plan.target_position,
                self.timing.frame,
                Some(plan.source_object),
                None,
            );

            let spawned_count = spawned.len();
            self.special_ops.deployments.host_ambushes
                .record_spawn_complete(plan.mission_id, spawned);

            log::info!(
                "Host ambush {} mission {} completed at {:?} (spawned={}/{})",
                plan.kind.label(),
                plan.mission_id,
                plan.target_position,
                spawned_count,
                plan.spawn_positions.len()
            );
        }
    }

    /// Queue a host residual USA Leaflet Drop mission from DoSpecialPower.
    /// Returns mission id when the power maps to a supported residual kind.
    pub fn queue_leaflet_drop(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.queue_leaflet_drop_with_effects(
            power,
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn queue_leaflet_drop_with_effects(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use crate::game_logic::host_leaflet_drop::HostLeafletDropKind;
        let kind = HostLeafletDropKind::from_command_power(power)?;
        let source_team = self
            .objects
            .get(&source_object)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let frame = self.timing.frame;

        let id =
            self.special_ops.deployments.host_leaflet_drops
                .queue(kind, source_object, source_team, target_position, frame);

        // C++ OCLSpecialPower::doSpecialPowerAtLocation → one DeliverPayload
        // AmericaJetB52. Dedicated spawn_leaflet_b52_flight owns that transport
        // (same as A10/Daisy skip execute_ocl). LeafletDropBehavior disable
        // stays host-owned via host_leaflet_drops.queue.
        let _ = self.spawn_leaflet_b52_flight_with_effects(source_object, target_position, effects);
        // C++ SpecialPowerModule::triggerSpecialPower createViewObject
        // SuperweaponLeafletDrop ViewObjectRange 250 / Duration 30000ms.
        let _ = self.create_special_power_view_object_at_with_effects(
            source_object,
            target_position,
            crate::game_logic::host_leaflet_drop::LEAFLET_VIEW_OBJECT_RANGE,
            crate::game_logic::host_leaflet_drop::LEAFLET_VIEW_OBJECT_DURATION_FRAMES,
            effects,
        );

        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponMuzzleFlash,
            self.objects
                .get(&source_object)
                .map(|o| o.get_position())
                .unwrap_or(target_position),
            frame,
            Some(source_object),
            None,
        );
        Some(id)
    }

    /// C++ `LeafletDropBehavior::onDie`: apply exactly one area disable pulse
    /// from the dying LeafletContainer. This runs for HeightDie ground contact
    /// and for any other damage death; direct object deletion is not a death.
    pub(crate) fn apply_leaflet_drop_die_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_leaflet_drop::{
            in_leaflet_radius_bounding_sphere_3d, is_legal_leaflet_disable_target,
            leaflet_behavior_tuning, retail_leaflet_container_tuning,
        };

        let Some(container) = self.objects.get(&id) else {
            return;
        };
        let authored_tuning = leaflet_behavior_tuning(&container.thing().template);
        if !container.effects.payload.leaflet_container && authored_tuning.is_none() {
            return;
        }
        let tuning = authored_tuning.unwrap_or_else(retail_leaflet_container_tuning);
        if tuning.radius <= 0.0 {
            return;
        }
        let center = container.get_position();
        let producer = container.work.producer_id;

        // C++ doDisableAttack asks the partition for victims around the
        // container position using FROM_BOUNDINGSPHERE_3D, then checks only
        // self / INFANTRY|VEHICLE / victim.getRelationship(container)==ENEMIES.
        let candidates: Vec<ObjectId> = {
            let Some(source) = self.objects.get(&id) else {
                return;
            };
            self.objects
                .registered()
                .filter_map(|(victim_id, victim)| {
                    if *victim_id == id {
                        return None;
                    }
                    let geometry = victim.geometry_info();
                    if !in_leaflet_radius_bounding_sphere_3d(
                        center,
                        victim.get_position(),
                        geometry.center_height(),
                        geometry.bounding_sphere_radius(),
                        tuning.radius,
                    ) {
                        return None;
                    }
                    let legal = is_legal_leaflet_disable_target(
                        victim.is_kind_of(KindOf::Infantry),
                        victim.is_kind_of(KindOf::Vehicle),
                        self.object_relationship(victim, source)
                            == game_engine::common::game_common::Relationship::Enemies,
                    );
                    legal.then_some(*victim_id)
                })
                .collect()
        };

        let disable_until_frame = self.timing.frame.saturating_add(tuning.disabled_duration_frames);
        let mut disables = 0_u32;
        for victim_id in candidates {
            self.apply_owned_emp_disabled(victim_id, disable_until_frame);
            disables = disables.saturating_add(1);
        }

        // The behavior itself is object-local. Complete the host power mission
        // only as bookkeeping/presentation; gameplay does not depend on it.
        let mission = self
            .special_ops.deployments.host_leaflet_drops
            .missions_snapshot()
            .into_iter()
            .filter(|mission| {
                mission.phase == crate::game_logic::host_leaflet_drop::HostLeafletDropPhase::Queued
            })
            .filter(|mission| Some(mission.source_object) == producer)
            .min_by_key(|mission| mission.id)
            .or_else(|| {
                self.special_ops.deployments.host_leaflet_drops
                    .missions_snapshot()
                    .into_iter()
                    .filter(|mission| {
                        mission.phase
                            == crate::game_logic::host_leaflet_drop::HostLeafletDropPhase::Queued
                            && mission.source_team
                                == self
                                    .objects
                                    .get(&id)
                                    .map(|object| object.team)
                                    .unwrap_or(Team::Neutral)
                            && (mission.target_position.x - center.x).powi(2)
                                + (mission.target_position.z - center.z).powi(2)
                                < 4.0
                    })
                    .min_by_key(|mission| mission.id)
            });
        if let Some(mission) = mission {
            self.queue_audio_event(
                AudioEventRequest::new(mission.kind.impact_audio())
                    .with_object(mission.source_object)
                    .with_position(center)
                    .with_priority(190),
            );
            let _ = self.weapons.combat_particles.spawn(
                CombatParticleKind::WeaponImpact,
                center,
                self.timing.frame,
                Some(id),
                None,
            );
            log::info!(
                "Host leaflet drop {} mission {} completed at {:?} (disables={})",
                mission.kind.label(),
                mission.id,
                center,
                disables
            );
            self.special_ops.deployments.host_leaflet_drops
                .record_impact_complete(mission.id, disables);
        }
    }

    /// Leaflet missions do not emit time-based clouds. Retail LeafletContainer
    /// dies through HeightDieUpdate, and LeafletDropBehavior's only reachable
    /// area effect is its synchronous `onDie` pulse. The behavior's pre-start
    /// update returns `UPDATE_SLEEP_FOREVER` (EMPUpdate.cpp:440-447), so Delay
    /// never creates a later walk-in cloud. Keep this tick only as the frame
    /// event boundary for the mission registry used by command/save code.
    pub fn update_leaflet_drops(&mut self) {
        self.special_ops.deployments.host_leaflet_drops.clear_frame_events();
    }

    #[cfg(test)]
    /// Queue a host residual GLA Sneak Attack mission from DoSpecialPower.
    /// Returns mission id when the power maps to a supported residual kind.
    pub fn queue_sneak_attack(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.queue_sneak_attack_with_effects(
            power,
            source_object,
            target_position,
            &mut Default::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn queue_sneak_attack_with_effects(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        self.queue_sneak_attack_facing_with_effects(
            power,
            source_object,
            target_position,
            0.0,
            effects,
        )
    }

    #[cfg(test)]
    /// Same as [`queue_sneak_attack`] with C++ PlaceEvent placement angle.
    pub fn queue_sneak_attack_facing(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        placement_angle: f32,
    ) -> Option<u32> {
        self.queue_sneak_attack_facing_with_effects(
            power,
            source_object,
            target_position,
            placement_angle,
            &mut Default::default(),
        )
    }

    pub(crate) fn queue_sneak_attack_facing_with_effects(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        source_object: ObjectId,
        target_position: Vec3,
        placement_angle: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use generals_sim::sneak_attack::{
            HostSneakAttackKind, SNEAK_ATTACK_RESIDUAL_TEMPLATE,
        };
        let kind = HostSneakAttackKind::from_command_power(power)?;
        let (source_team, source_owner_player_id) = {
            let source = self.objects.get(&source_object)?;
            let owner_player_id = if source.owner_player_id.is_some() {
                Some(self.player_owner_for_host_object(source)?)
            } else {
                None
            };
            (source.team, owner_player_id)
        };
        let frame = self.timing.frame;

        // Prefer retail tunnel template when loaded; otherwise residual TestSneakTunnel.
        let preferred = kind.tunnel_template();
        let tunnel_template = if self.definitions.templates.contains_key(preferred) {
            preferred.to_string()
        } else {
            self.ensure_sneak_tunnel_template();
            SNEAK_ATTACK_RESIDUAL_TEMPLATE.to_string()
        };

        let id = self.special_ops.deployments.host_sneak_attacks.queue_for_owner(
            kind,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            frame,
            tunnel_template,
            placement_angle,
        );

        // C++ GLASneakAttackTunnelNetworkStart FireWeaponUpdate multi-pulse
        // residual (Small + 2× Big).  Scheduled here, at the production
        // queue site, so the raw registry insert stays Xfer-pure and save/
        // load round trips persist exactly the caller-visible pending list.
        self.special_ops.deployments.host_sneak_attacks.schedule_shockwave_pulses(
            id,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            frame,
        );
        // C++ OCL_CreateSneakAttackTunnelStart (Start object, Lifetime 5000ms).
        let _ = self.spawn_sneak_attack_tunnel_start_with_effects(
            id,
            source_team,
            source_owner_player_id,
            target_position,
            placement_angle,
            effects,
        );

        // C++ SuperweaponLaunched Sneak Attack EVA.
        self.try_eva_special_launched_misc_owned(source_owner_player_id, source_team, "sneak");

        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponMuzzleFlash,
            self.objects
                .get(&source_object)
                .map(|o| o.get_position())
                .unwrap_or(target_position),
            frame,
            Some(source_object),
            None,
        );
        Some(id)
    }

    /// Ensure residual tunnel structure template used by GLA Sneak Attack spawn path.
    pub(in super::super) fn ensure_sneak_tunnel_template(&mut self) {
        use generals_sim::sneak_attack::SNEAK_ATTACK_RESIDUAL_TEMPLATE;
        if self.definitions.templates.contains_key(SNEAK_ATTACK_RESIDUAL_TEMPLATE) {
            return;
        }
        let mut t = ThingTemplate::new(SNEAK_ATTACK_RESIDUAL_TEMPLATE);
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(1000.0)
            .set_cost(0, 0);
        self.definitions.templates
            .insert(SNEAK_ATTACK_RESIDUAL_TEMPLATE.to_string(), t);
    }

    #[cfg(test)]
    /// Advance pending host sneak attacks to spawn frame: create tunnel + shockwave.
    ///
    /// Matches residual SuperweaponSneakAttack → Start Lifetime 5000ms → tunnel:
    /// - Spawn delay residual 150 frames
    /// - Shockwave residual SneakAttackShockwaveWeaponBig (50 dmg / radius 50)
    /// - Tunnel template GLASneakAttackTunnelNetwork or residual TestSneakTunnel
    pub fn update_sneak_attacks(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_sneak_attacks_with_effects(&mut Default::default())
    }

    pub(crate) fn update_sneak_attacks_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use generals_sim::sneak_attack::{
            SNEAK_ATTACK_RESIDUAL_TEMPLATE, in_sneak_shockwave_radius_2d,
        };

        self.special_ops.deployments.host_sneak_attacks.clear_frame_events();

        // C++ Start FireWeaponUpdate multi-pulse (Small + 2× Big).
        let due_pulses = self.special_ops.deployments.host_sneak_attacks.take_due_shockwaves(self.timing.frame);
        for pulse in due_pulses {
            let center = (pulse.target_position.x, pulse.target_position.z);
            let candidates: Vec<ObjectId> = self
                .objects
                .registered()
                .filter_map(|(id, obj)| {
                    if !obj.is_alive() {
                        return None;
                    }
                    let pos = obj.get_position();
                    if !in_sneak_shockwave_radius_2d(center, (pos.x, pos.z), pulse.radius) {
                        return None;
                    }
                    // C++ `Object::attemptDamage` has no under-construction gate:
                    // structures still being built take the shockwave damage.
                    Some(*id)
                })
                .collect();

            let mut hits: u32 = 0;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            for id in candidates {
                let Some(target) = self.objects.get_mut(&id) else {
                    continue;
                };
                if !target.is_alive() {
                    continue;
                }
                let destroyed = {
                    let owned_victim_id = target.id;
                    let owned_damage_type = crate::game_logic::combat::DamageType::Unresistable;
                    self.apply_settled_damage_owned_with_effects(
                        owned_victim_id,
                        pulse.damage,
                        Some(pulse.source_object),
                        owned_damage_type,
                        crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                            owned_damage_type,
                        ),
                        None,
                        effects,
                    )
                }?;
                hits = hits.saturating_add(1);
                if destroyed {
                    destroy_ids.push((id, pulse.source_team));
                }
            }
            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }
            if hits > 0 || pulse.pulse_index == 0 {
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    pulse.target_position,
                    self.timing.frame,
                    Some(pulse.source_object),
                    None,
                );
            }
            self.special_ops.deployments.host_sneak_attacks.record_multi_pulse_apply(hits);
            if let Some(m) = self.special_ops.deployments.host_sneak_attacks.get_mut(pulse.mission_id) {
                m.shockwave_hits = m.shockwave_hits.saturating_add(hits);
                m.shockwave_damage_total += pulse.damage * hits as f32;
            }
        }

        let plans = self.special_ops.deployments.host_sneak_attacks.plan_due_spawns(self.timing.frame);
        for plan in plans {
            if !self.definitions.templates.contains_key(&plan.tunnel_template) {
                self.ensure_sneak_tunnel_template();
            }
            let template_name = if self.definitions.templates.contains_key(&plan.tunnel_template) {
                plan.tunnel_template.clone()
            } else {
                SNEAK_ATTACK_RESIDUAL_TEMPLATE.to_string()
            };

            // C++ CreateObjectDie on Start → destroy Start, spawn real tunnel.
            if let Some(start_id) = self
                .special_ops.deployments.host_sneak_attacks
                .get(plan.mission_id)
                .and_then(|m| m.tunnel_start_object)
            {
                let _ = self.mark_object_for_destruction_with_effects(start_id, None, effects);
            }

            let tunnel_id = self.create_object_for_owner_or_team_with_effects(
                &template_name,
                plan.source_team,
                plan.source_owner_player_id,
                plan.target_position,
                None,
                effects,
            );
            if let Some(id) = tunnel_id {
                if let Some(o) = self.objects.get_mut(&id) {
                    o.set_orientation_with_partition_owner(
                        plan.placement_angle,
                        &mut self.partition_manager,
                    );
                }
            }

            // Shockwave damage is multi-pulse residual (applied above); tunnel spawn
            // only creates the structure + audio residual.
            let shockwave_hits = self
                .special_ops.deployments.host_sneak_attacks
                .get(plan.mission_id)
                .map(|m| m.shockwave_hits)
                .unwrap_or(0);
            let shockwave_damage_total = self
                .special_ops.deployments.host_sneak_attacks
                .get(plan.mission_id)
                .map(|m| m.shockwave_damage_total)
                .unwrap_or(0.0);

            self.queue_audio_event(
                AudioEventRequest::new(plan.kind.spawn_audio())
                    .with_object(plan.source_object)
                    .with_position(plan.target_position)
                    .with_priority(190),
            );
            let _ = self.weapons.combat_particles.spawn(
                CombatParticleKind::DeathExplosion,
                plan.target_position,
                self.timing.frame,
                Some(plan.source_object),
                None,
            );

            self.special_ops.deployments.host_sneak_attacks.record_spawn_complete(
                plan.mission_id,
                tunnel_id,
                shockwave_hits,
                shockwave_damage_total,
            );

            log::info!(
                "Host sneak attack {} mission {} completed at {:?} (tunnel={:?}, shock_hits={})",
                plan.kind.label(),
                plan.mission_id,
                plan.target_position,
                tunnel_id,
                shockwave_hits
            );
        }
        Ok(())
    }

    pub fn get_frame(&self) -> u32 {
        self.timing.frame
    }

    /// Single residual snapshot for host stamp after logic ticks.
    #[inline]
    pub fn sim_timing_snapshot(&self) -> SimTimingSnapshot {
        let d = self.work.last_fixed_step_diagnostics;
        SimTimingSnapshot {
            frame: self.timing.frame,
            steps_run: d.steps_run,
            budget_hit: d.budget_hit,
            accumulated_time_seconds: d.accumulated_time_seconds,
        }
    }

    /// Apply skirmish match rules from UI configuration.
    pub fn set_skirmish_rules(
        &mut self,
        fog_of_war: bool,
        crates_enabled: bool,
        limit_superweapons: bool,
        allow_tech_buildings: bool,
        game_speed: f32,
    ) {
        self.rules.match_rules.skirmish_rules = SkirmishRulesState {
            starting_cash: self.rules.match_rules.skirmish_rules.starting_cash,
            starting_cash_default: self.rules.match_rules.skirmish_rules.starting_cash_default,
            fog_of_war,
            crates_enabled,
            limit_superweapons,
            allow_tech_buildings,
            game_speed: game_speed.clamp(0.1, 4.0),
            extras: self.rules.match_rules.skirmish_rules.extras,
        };
    }

    /// Turn the added skirmish rules on or off for this match.
    pub fn set_match_extras(
        &mut self,
        extras: game_engine::common::system::skirmish_game_info::MatchExtras,
    ) {
        self.rules.match_rules.skirmish_rules.extras = extras;
    }

    /// Read-only skirmish rules snapshot.
    pub fn skirmish_rules(&self) -> &SkirmishRulesState {
        &self.rules.match_rules.skirmish_rules
    }

    /// Capture GameInfo/default cash once at the driving session's admission
    /// boundary. Neither another world nor a changed wallet can reseed it.
    pub(crate) fn set_session_starting_cash(&mut self, cash: u32) {
        self.rules.match_rules.skirmish_rules.starting_cash = cash;
        self.rules.match_rules.skirmish_rules.starting_cash_default = None;
    }

    /// C++ `GameLogic::xfer` v10 `m_superweaponRestriction` live cap.
    pub fn set_limit_superweapons(&mut self, limited: bool) {
        self.rules.match_rules.skirmish_rules.limit_superweapons = limited;
    }

    /// Restore the receiving world's tracker and run TunnelTracker postload
    /// against its installed objects, never an ambient compatibility world.
    pub fn restore_cave_system(
        &mut self,
        system: generals_sim::cave::CaveSystem,
    ) -> Result<(), String> {
        self.install_saved_cave_system(system);
        self.finish_cave_system_postload()
    }

    pub(crate) fn install_saved_cave_system(
        &mut self,
        system: generals_sim::cave::CaveSystem,
    ) {
        for object in self.objects.registered_values_mut() {
            if let Some(index) = system.index_of(object.id) {
                object.transit.passengers.cave_index = index;
            }
        }
        self.economy.infrastructure.cave_system.restore_from(system);
    }

    pub(crate) fn finish_cave_system_postload(&mut self) -> Result<(), String> {
        self.economy.infrastructure.cave_system
            .validate_postload_objects(|id| self.objects.get(&id).is_some())?;
        for id in self.economy.infrastructure.cave_system.postload_passengers_in_index_order() {
            self.restore_shared_tracker_passenger_world_membership(id);
        }
        Ok(())
    }

    /// Mutable CaveSystem for snapshot tests / restore helpers.
    pub fn cave_networks_mut(&mut self) -> &mut generals_sim::cave::CaveSystem {
        &mut self.economy.infrastructure.cave_system
    }

    /// Replace the live per-player TunnelTracker pool from a snapshot tail.
    pub fn restore_tunnel_network(
        &mut self,
        network: crate::game_logic::HostTunnelNetworkRegistry,
    ) {
        let capacity = self.economy.infrastructure.tunnel_network.capacity();
        self.economy.infrastructure.tunnel_network = network;
        self.economy.infrastructure.tunnel_network.set_capacity(capacity);
    }

    pub(crate) fn finish_tunnel_network_postload(&mut self) -> Result<(), String> {
        self.economy.infrastructure.tunnel_network
            .validate_postload_objects(|id| self.objects.get(&id).is_some())?;
        for id in self.economy.infrastructure.tunnel_network.postload_passengers_in_player_order() {
            self.restore_shared_tracker_passenger_world_membership(id);
        }
        Ok(())
    }

    /// Mutable tunnel pool for snapshot tests.
    pub fn tunnel_network_mut(
        &mut self,
    ) -> &mut crate::game_logic::HostTunnelNetworkRegistry {
        &mut self.economy.infrastructure.tunnel_network
    }

    /// Get the current map name
    pub fn get_current_map_name(&self) -> &str {
        &self.scenario.map_load.map_name
    }

    /// Get total play time for this game session
    pub fn get_total_play_time(&self) -> f32 {
        self.timing.simulation_clock.elapsed_seconds()
    }

    /// C++ `Player::getPlayerDifficulty` (Player.cpp:1519-1525) plus
    /// `GameLogic::prepareNewGame` (GameLogicDispatch.cpp:295): after NewGame
    /// the session difficulty is ScriptEngine / MSG_NEW_GAME arg 1, not the
    /// AI-manager default Medium.
    pub(crate) fn admit_session_difficulty(&mut self, code: i32) {
        self.scenario.scripting.session_difficulty =
            generals_sim::scripting::continuation::difficulty_from_wire(code);
    }

    pub fn get_difficulty(&self) -> AIDifficulty {
        self.scenario.scripting.session_difficulty
            .or_else(|| self.behavior.ai_manager.dominant_difficulty())
            .unwrap_or(AIDifficulty::Medium)
    }

    /// True when the skirmish/AI manager owns this player id.
    #[inline]
    pub fn ai_manager_contains_player(&self, player_id: u32) -> bool {
        self.behavior.ai_manager.ai_players.contains_key(&player_id)
    }

    // Command system compatibility methods

    /// Legacy alias — prefer [`Self::host_object`] at authority boundaries.
    #[inline]
    pub fn get_object(&self, id: ObjectId) -> Option<&Object> {
        self.host_object(id)
    }

    /// Legacy alias — prefer [`Self::host_object_mut`] at authority boundaries.
    #[inline]
    pub fn get_object_mut(&mut self, id: ObjectId) -> Option<&mut Object> {
        self.host_object_mut(id)
    }

    /// Command-system unit mutation APIs (authority owned by GameLogic).
    #[inline]
    pub fn unit_can_move(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| o.can_move())
    }

    #[inline]
    pub fn unit_can_attack(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| o.can_attack())
    }

    /// Team probe without exposing `&Object`.
    #[inline]
    pub fn unit_team(&self, id: ObjectId) -> Option<Team> {
        self.objects.get(&id).map(|o| o.team)
    }

    /// Alive probe without exposing `&Object`.
    #[inline]
    pub fn unit_is_alive(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| o.is_alive())
    }

    /// C++ ActionManager service actions reject either endpoint while it is
    /// contained by another object. Keep this as an authority probe instead
    /// of inferring containment from movement or a template role.
    #[inline]
    pub fn unit_is_contained(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| o.transit.contained_by.is_some())
    }

    /// C++ construction/structure-repair authority is `KINDOF_DOZER`, not
    /// the host's broader legacy worker presentation category.
    #[inline]
    pub fn unit_is_dozer(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| o.is_kind_of(KindOf::Dozer))
    }

    /// C++ `Object::isAboveTerrain` gate used by aircraft repair requests.
    /// `airborne_target` is the retained authoritative flight state; when it
    /// is unavailable, accept only a sourced terrain sample showing a strictly
    /// elevated position.  Missing terrain/state fails closed.
    #[inline]
    pub fn unit_is_above_terrain(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| {
            o.status.airborne_target
                || (o.motion.surface.ground_height_from_terrain && o.get_position().y > o.motion.surface.ground_height + 0.01)
        })
    }

    /// C++ `KINDOF_HARVESTER` probe used by the Gather authority path.
    /// Keep it distinct from the builder/worker probe above: a Dozer can
    /// construct or repair without being allowed to collect resources.
    #[inline]
    pub fn unit_is_resource_collector(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| o.is_resource_collector())
    }

    /// Exact target DockUpdate family for command classification.  This is a
    /// template field parsed from Object INI Behavior declarations, rather
    /// than a name/containment heuristic.
    #[inline]
    pub fn unit_dock_kind(&self, id: ObjectId) -> DockKind {
        self.objects
            .get(&id)
            .map(|o| o.thing().template.docking.dock_kind)
            .unwrap_or(DockKind::None)
    }

    pub(crate) fn unit_supply_carrier_has_cargo(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(Object::supply_carrier_has_cargo)
    }

    pub(crate) fn unit_warehouse_has_stock(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|object| object.warehouse_boxes() != 0)
    }

    /// Repair/dozer probe without exposing `&Object`.
    #[inline]
    pub fn unit_can_repair(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| o.can_repair())
    }

    /// Hero probe without exposing `&Object`.
    /// C++ `Object::isHero` includes contained KINDOF_HERO occupants.
    #[inline]
    pub fn unit_is_hero(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| self.host_object_is_hero(o))
    }

    /// leftover `Object::is_hero` plus live occupant KindOf residual.
    pub(crate) fn host_object_is_hero(&self, o: &crate::game_logic::object::Object) -> bool {
        o.is_hero()
            || o.contained_unit_ids().iter().any(|oid| {
                self.objects
                    .get(oid)
                    .is_some_and(|u| u.is_kind_of(KindOf::Hero))
            })
    }

    /// KindOf probe without exposing `&Object`.
    #[inline]
    pub fn unit_is_kind_of(&self, id: ObjectId, kind: KindOf) -> bool {
        self.objects.get(&id).is_some_and(|o| o.is_kind_of(kind))
    }

    /// Template name probe without exposing `&Object`.
    #[inline]
    pub fn unit_template_name(&self, id: ObjectId) -> Option<String> {
        self.objects.get(&id).map(|o| o.identity.template_name.clone())
    }

    /// Existence probe without exposing `&Object`.
    #[inline]
    pub fn unit_exists(&self, id: ObjectId) -> bool {
        self.objects.contains_key(&id)
    }

    /// Under-construction status without exposing `&Object`.
    #[inline]
    pub fn unit_under_construction(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| o.status.under_construction)
    }

    /// Damaged/injured probe without exposing `&Object`.
    #[inline]
    pub fn unit_needs_service(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| o.active_body_ledger.health.current + 0.01 < o.active_body_ledger.health.maximum)
    }

    /// Dead probe without exposing `&Object`.
    #[inline]
    pub fn unit_is_dead(&self, id: ObjectId) -> bool {
        self.objects
            .get(&id)
            .is_some_and(|o| o.active_body_ledger.health.current <= 0.0)
    }

    /// Sold status without exposing `&Object`.
    #[inline]
    pub fn unit_is_sold(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| o.status.sold)
    }

    /// Resource/harvestable probe without exposing `&Object`.
    #[inline]
    pub fn unit_is_resource_target(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| {
            o.is_kind_of(KindOf::SupplySource)
                || o.is_kind_of(KindOf::Harvestable)
                || o.is_kind_of(KindOf::Resource)
                || o.identity.object_type == ObjectType::Supply
        })
    }

    /// Container has space for one more without exposing `&Object`.
    #[inline]
    pub fn unit_has_capacity_for(&self, id: ObjectId, count: usize) -> bool {
        self.objects.get(&id).is_some_and(|object| {
            if object.is_cave_style_container() {
                return usize::try_from(self.economy.infrastructure.cave_system.capacity()).is_ok_and(|capacity| {
                    self.economy.infrastructure.cave_system
                        .contain_count(object.transit.passengers.cave_index)
                        .checked_add(count)
                        .is_some_and(|total| total <= capacity)
                });
            }
            if object.is_tunnel_network_style_container() {
                return usize::try_from(self.economy.infrastructure.tunnel_network.capacity()).is_ok_and(|capacity| {
                    self.economy.infrastructure.tunnel_network
                        .contain_count(object.tunnel_system_key())
                        .checked_add(count)
                        .is_some_and(|total| total <= capacity)
                });
            }
            object.has_capacity_for(count)
        })
    }

    /// C++ `Object::getTransportSlotCount`, including parachute passengers.
    #[inline]
    pub fn unit_transport_slot_count(&self, id: ObjectId) -> usize {
        self.effective_transport_slot_count(id).unwrap_or(0)
    }

    /// Object-type probe without exposing `&Object`.
    #[inline]
    pub fn unit_object_type(&self, id: ObjectId) -> Option<ObjectType> {
        self.objects.get(&id).map(|o| o.identity.object_type)
    }

    /// Position probe without exposing `&Object`.
    #[inline]
    pub fn unit_position(&self, id: ObjectId) -> Option<glam::Vec3> {
        self.objects.get(&id).map(|o| o.get_position())
    }

    /// Selectable similar-unit ids (select-similar boot residual).
    pub fn selectable_similar_unit_ids(
        &self,
        team: Team,
        template_name: &str,
        object_type: ObjectType,
        match_object_type: bool,
    ) -> Vec<ObjectId> {
        self.objects
            .registered()
            .filter_map(|(&id, obj)| {
                if obj.team == team
                    && obj.is_selectable()
                    && (obj.identity.template_name == template_name
                        || (match_object_type && obj.identity.object_type == object_type))
                {
                    Some(id)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Player-owned selectable ids in world XZ bounds.  This is the command
    /// path counterpart to `select_objects`: faction alone is ambiguous in a
    /// same-faction skirmish.
    pub fn selectable_unit_ids_in_bounds_for_player(
        &self,
        player_id: u32,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
    ) -> Vec<ObjectId> {
        self.objects
            .registered()
            .filter_map(|(&id, obj)| {
                if obj.owner_player_id != Some(player_id) || !obj.is_selectable() {
                    return None;
                }
                let p = obj.get_position();
                (p.x >= min_x && p.x <= max_x && p.z >= min_z && p.z <= max_z).then_some(id)
            })
            .collect()
    }

    /// Exact-player variant used by live input selection. The team-based
    /// probe remains for legacy/script callers that truly have no player id.
    pub fn selectable_unit_ids_for_player_where(
        &self,
        player_id: u32,
        mut predicate: impl FnMut(ObjectId) -> bool,
    ) -> Vec<ObjectId> {
        self.objects
            .registered()
            .filter_map(|(&id, obj)| {
                (obj.owner_player_id == Some(player_id) && obj.is_selectable() && predicate(id))
                    .then_some(id)
            })
            .collect()
    }

}
