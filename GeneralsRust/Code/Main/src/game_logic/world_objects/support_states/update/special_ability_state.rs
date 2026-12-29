use super::*;
use generals_sim::crate_pickup::power_plant_sabotage::power_sabotage_deadline;

use crate::game_logic::host_hero_abilities as hero;
use generals_sim::GameLogicResult;

/// The support pass samples caster and target poses before any preparation,
/// sound or transfer callbacks run.
#[derive(Clone, Copy)]
struct AbilityContact {
    object_id: ObjectId,
    special_target_id: ObjectId,
    team: Team,
    target_position: Vec3,
}

enum Approach {
    Reject,
    Move(Vec3),
    ClearTarget,
    Ready(Vec3),
}

/// The two IDs can be reused independently by a team, name or rank callback.
struct VehicleTransfer {
    actor: ObjectId,
    target: ObjectId,
    actor_birth: std::sync::Weak<()>,
    target_birth: std::sync::Weak<()>,
}

impl VehicleTransfer {
    fn capture(world: &GameLogic, actor: ObjectId, target: ObjectId) -> Option<Self> {
        let birth = |id| {
            world
                .objects
                .get(&id)
                .map(|o| std::sync::Arc::downgrade(&o.display.visual_draw_identity_token))
        };
        Some(Self {
            actor,
            target,
            actor_birth: birth(actor)?,
            target_birth: birth(target)?,
        })
    }

    fn current(&self, world: &GameLogic) -> bool {
        same_live_object_birth(world, self.actor, &self.actor_birth)
            && same_live_object_birth(world, self.target, &self.target_birth)
    }
}

impl GameLogic {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tick_special_ability_support_state(
        &mut self,
        object_id: ObjectId,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        can_move: bool,
        selection_radius: f32,
        dt: f32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(ability) = self.special_ops.tactical_powers.pending_special_abilities.get(&object_id).copied() else {
            self.finish_inactive_ability(object_id);
            return Ok(());
        };
        use PendingSpecialAbility::*;
        let special_target_id = ability.target_id();
        // These channels own approach, timing and cancellation.
        match ability {
            HelixNapalmBomb { .. } => {
                return self
                    .update_helix_napalm_bomb_channel_with_effects(object_id, ability, effects);
            }
            HackerDisableBuilding { .. } => {
                return self.update_hacker_disable_building_channel_with_effects(
                    object_id,
                    special_target_id,
                    dt,
                    effects,
                );
            }
            _ => {}
        }
        let target_position =
            match self.special_approach(object_id, ability, position, selection_radius) {
                Approach::Ready(at) => at,
                Approach::Reject => return self.release_rejected_special(object_id, effects),
                Approach::Move(at) => {
                    if !can_move {
                        return self.release_rejected_special(object_id, effects);
                    }
                    self.move_for_ability(object_id, ability, at);
                    return Ok(());
                }
                Approach::ClearTarget => {
                    self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
                    if let Some(obj) = self.objects.get_mut(&object_id) {
                        obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                    }
                    return Ok(());
                }
            };
        let channel_kind = Self::special_ability_kind(ability);
        if let Some(kind) = channel_kind {
            match self.tick_special_ability_with_effects(
                object_id,
                special_target_id,
                kind,
                dt,
                effects,
            )? {
                SpecialAbilityTick::Waiting | SpecialAbilityTick::Finished => return Ok(()),
                SpecialAbilityTick::Trigger => {
                    self.special_ability_queue_trigger_sound(object_id, kind);
                }
            }
        }

        // SpecialAbilityUpdate.cpp:1301-1325,1413. Probe once at trigger
        // time, after preparation and sound, before creating any charge.
        if matches!(
            ability,
            PlantTimedDemoCharge { .. } | PlantRemoteDemoCharge { .. } | PlantBoobyTrap { .. }
        ) && self.probe_booby_at_target_with_effects(
            object_id,
            special_target_id,
            team,
            effects,
        )? {
            self.special_ops.unit_abilities.hero_abilities.take_ability_channel(object_id);
            self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
            return Ok(());
        }

        let contact = AbilityContact {
            object_id,
            special_target_id,
            team,
            target_position,
        };
        match ability {
            Hijack { .. } => {
                if !self.trigger_hijack(contact, owner_player_id, effects)? {
                    return Ok(());
                }
            }
            CarBomb { .. } => {
                if !self.trigger_car_bomb(contact, owner_player_id, effects)? {
                    return Ok(());
                }
            }
            Sabotage { .. } => {
                if !self.try_sabotage_structure(object_id, special_target_id, team, effects)? {
                    self.clear_special_target_and_stop(object_id);
                }
            }
            SnipeVehicle { .. } => self.trigger_snipe(contact, effects)?,
            PlantTimedDemoCharge { .. } => self.trigger_timed_charge(contact, effects),
            PlantRemoteDemoCharge { .. } => self.trigger_remote_charge(contact, effects),
            StealCashHack { .. } => self.trigger_cash_hack(contact, effects),
            DisableVehicleHack { .. } => self.trigger_disable_vehicle(contact, effects),
            DisguiseAsVehicle { .. } => self.trigger_disguise(contact, position, effects)?,
            PlantBoobyTrap { .. } => {
                if !self.trigger_booby_trap(contact, effects) {
                    return Ok(());
                }
            }
            HackerDisableBuilding { .. } | HelixNapalmBomb { .. } => {
                unreachable!("dedicated channels handled above")
            }
        }
        self.finish_ability_trigger(contact, channel_kind, effects)
    }

    fn finish_ability_trigger(
        &mut self,
        contact: AbilityContact,
        channel_kind: Option<hero::SpecialAbilityKind>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            ..
        } = contact;
        if let Some(kind) = channel_kind {
            let (timings, variation) = self.ability_timings_for(object_id, kind);
            if timings.flee_range > 0.0 {
                self.flee_after_plant(
                    object_id,
                    special_target_id,
                    team,
                    timings.flee_range,
                    timings.flip_after_unpack,
                );
            } else {
                let pack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                    timings.pack_ms,
                    variation,
                    &self.timing.logic_random,
                );
                self.begin_packing_with_effects(
                    object_id,
                    special_target_id,
                    kind,
                    pack_ms,
                    effects,
                )?;
            }
        } else {
            self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
        }
        Ok(())
    }

    // A live channel (including Missile Defender laser prep) owns its
    // onExit. Forcing Idle here would cancel the channel on the next tick.
    fn finish_inactive_ability(&mut self, object_id: ObjectId) {
        if self.special_ops.unit_abilities.hero_abilities.ability_channel(object_id).is_some() {
            return;
        }
        if let Some(obj) = self.objects.get_mut(&object_id) {
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
            obj.stop_moving(&mut audio);
            obj.motion.blocking.ignored_obstacle_id = None;
            obj.abilities.interactions.hacker_disable_channel = None;
            obj.set_status_using_ability(false);
            obj.clear_target(&mut audio);
            obj.set_ai_state(AIState::Idle, self.timing.frame, &mut audio);
        }
    }

    fn special_approach(
        &self,
        object_id: ObjectId,
        ability: PendingSpecialAbility,
        position: Vec3,
        selection_radius: f32,
    ) -> Approach {
        let special_target_id = ability.target_id();
        // Snipe, disguise and car bomb recheck the same target rules used for
        // command admission. The other abilities have their own contact gates.
        use PendingSpecialAbility::*;
        let target = match ability {
            SnipeVehicle { .. } | DisguiseAsVehicle { .. } | CarBomb { .. } => {
                self.approach_target(ability)
            }
            _ => self.objects.get(&special_target_id),
        };
        let Some(target) = target else {
            return Approach::Reject;
        };
        let target_position = target.get_position();
        let channel_running = self.special_ops.unit_abilities.hero_abilities.ability_channel(object_id).is_some();
        let channel_kind = Self::special_ability_kind(ability);
        // Once a channel starts, preparation owns cancellation and pack timing.
        if !channel_running
            && channel_kind.is_some_and(|kind| {
                !self.special_ability_relationship_allows_target(object_id, special_target_id, kind)
            })
        {
            return Approach::Reject;
        }
        let out_of_start_range = match ability {
            // SpecialAbilityDisguiseAsVehicle has StartAbilityRange = 1e6.
            DisguiseAsVehicle { .. } => false,
            PlantTimedDemoCharge { .. } | PlantRemoteDemoCharge { .. } => !self
                .special_ability_within_start_range(
                    object_id,
                    special_target_id,
                    hero::PLANT_START_ABILITY_RANGE,
                ),
            StealCashHack { .. } | DisableVehicleHack { .. } => !self.lotus_within_start_range(
                object_id,
                special_target_id,
                hero::BLACK_LOTUS_START_ABILITY_RANGE,
            ),
            SnipeVehicle { .. } => {
                if !self.ability_target_is_enemy(object_id, special_target_id) {
                    return Approach::Reject;
                }
                let Some(range) = self
                    .objects
                    .get(&object_id)
                    .and_then(|unit| unit.pilot_snipe_range())
                else {
                    return Approach::Reject;
                };
                !hero::snipe_in_killpilot_range(
                    range,
                    position,
                    selection_radius,
                    target_position,
                    target.display.selection_radius,
                )
            }
            PlantBoobyTrap { .. } => {
                position.distance(target_position)
                    > crate::game_logic::host_booby_trap::BOOBY_START_ABILITY_RANGE
                        + selection_radius
                        + target.display.selection_radius
            }
            _ => {
                position.distance(target_position)
                    > selection_radius + target.display.selection_radius + SPECIAL_ABILITY_RANGE_PADDING
            }
        };

        if !channel_running && out_of_start_range {
            return Approach::Move(target_position);
        }
        self.ability_contact(object_id, ability, target, target_position)
    }

    fn move_for_ability(
        &mut self,
        object_id: ObjectId,
        ability: PendingSpecialAbility,
        target_position: Vec3,
    ) {
        let special_target_id = ability.target_id();
        // C++ SpecialAbilityUpdate::approachTarget ignores the object.
        // Snipe is the Jarmen weapon and Sabotage is a crate collide;
        // neither calls ignoreObstacle before the move.
        let sau_object_approach = matches!(
            ability,
            PendingSpecialAbility::Hijack { .. }
                | PendingSpecialAbility::PlantTimedDemoCharge { .. }
                | PendingSpecialAbility::PlantRemoteDemoCharge { .. }
                | PendingSpecialAbility::StealCashHack { .. }
                | PendingSpecialAbility::DisableVehicleHack { .. }
                | PendingSpecialAbility::PlantBoobyTrap { .. }
        );
        if sau_object_approach {
            self.path_approach_with_state_ignoring(
                object_id,
                target_position,
                AIState::SpecialAbility,
                Some(special_target_id),
            );
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.motion.blocking.ignored_obstacle_id = Some(special_target_id);
            }
        } else {
            self.path_approach_with_state(object_id, target_position, AIState::SpecialAbility);
        }
    }

    fn ability_contact(
        &self,
        object_id: ObjectId,
        ability: PendingSpecialAbility,
        target: &Object,
        target_position: Vec3,
    ) -> Approach {
        use PendingSpecialAbility::*;
        let special_target_id = ability.target_id();
        // A rejected crate contact or unmanned vehicle releases the whole
        // order. Hijack rechecks occupancy and allegiance here, but not fog.
        let release = match ability {
            Hijack { .. } => self.hijack_execution_target_rejected(object_id, target),
            // An existing hack may be refreshed.
            DisableVehicleHack { .. } => target.status.disabled.unmanned,
            Sabotage { .. } => {
                !target.is_kind_of(KindOf::Structure)
                    || !self.ability_target_is_enemy(object_id, special_target_id)
            }
            _ => false,
        };

        if release {
            return Approach::Reject;
        }
        // These failures only clear the pending target. The channel still
        // owns its exit, including the pack delay and any trigger objects.
        let contact_allowed = match ability {
            PlantTimedDemoCharge { .. } | PlantRemoteDemoCharge { .. } => {
                let vehicle = target.is_kind_of(KindOf::Vehicle);
                let structure = target.is_kind_of(KindOf::Structure);
                let airborne = target.is_kind_of(KindOf::Aircraft) || target.status.airborne_target;
                // ActionManager.cpp:1604-1609 permits Tank Hunter TNT on bridges.
                if self
                    .objects
                    .get(&object_id)
                    .is_some_and(|o| o.plays(crate::game_logic::Role::TankHunter))
                {
                    hero::tank_hunter_tnt_target_ok(target.is_alive(), structure, vehicle, airborne)
                } else {
                    hero::charge_plant_target_ok(
                        target.is_alive(),
                        target.is_kind_of(KindOf::Bridge),
                        target.is_kind_of(KindOf::BridgeTower),
                        structure,
                        vehicle && !airborne,
                    )
                }
            }
            StealCashHack { .. } => {
                target.is_kind_of(KindOf::Structure)
                    && hero::is_cash_hack_target(
                        &target.identity.template_name,
                        target.is_kind_of(KindOf::SupplyCenter),
                        target.is_kind_of(KindOf::FSSupplyCenter),
                        target.is_kind_of(KindOf::FSBlackMarket),
                        target.is_kind_of(KindOf::FSSupplyDropzone),
                    )
            }
            PlantBoobyTrap { .. } => {
                use game_engine::common::game_common::Relationship;
                let rel = self
                    .objects
                    .get(&object_id)
                    .filter(|src| self.has_object_ownership_provenance(src, target))
                    .map_or(Relationship::Neutral, |src| {
                        self.object_relationship(src, target)
                    });
                target.is_kind_of(KindOf::Structure)
                    && matches!(rel, Relationship::Neutral | Relationship::Allies)
            }
            _ => true,
        };

        if contact_allowed {
            Approach::Ready(target_position)
        } else {
            Approach::ClearTarget
        }
    }

    fn transfer_ability_vehicle(
        &mut self,
        transfer: &VehicleTransfer,
        owner_player_id: Option<u32>,
        team: Team,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if let Some(player) = owner_player_id {
            self.transfer_object_to_player_with_effects(transfer.target, player, effects)?;
        } else if let Some(target) = self.objects.get_mut(&transfer.target) {
            target.set_team_with_partition_owner(
                team,
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            );
        }
        if !transfer.current(self) {
            return Ok(false);
        }
        let _ = self.transfer_script_object_name(transfer.actor, transfer.target);
        Ok(transfer.current(self))
    }

    fn stop_ability_approach(&mut self, object_id: ObjectId) {
        if let Some(obj) = self.objects.get_mut(&object_id) {
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
            obj.stop_moving(&mut audio);
            obj.motion.blocking.ignored_obstacle_id = None;
            obj.clear_target(&mut audio);
        }
    }

    fn trigger_hijack(
        &mut self,
        contact: AbilityContact,
        owner_player_id: Option<u32>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            target_position,
        } = contact;
        let is_hijacker = self.objects.get(&object_id).is_some_and(|unit| {
            unit.thing()
                .template
                .authors_behavior_module("ConvertToHijackedVehicleCrateCollide")
        });
        if !is_hijacker {
            self.release_rejected_special(object_id, effects)?;
            return Ok(false);
        }
        let Some(transfer) = VehicleTransfer::capture(self, object_id, special_target_id) else {
            return Ok(false);
        };
        // C++ ConvertToHijackedVehicleCrateCollide:
        // walk → transfer team + OBJECT_STATUS_HIJACKED;
        // ride-hide (drawable + partition unRegister) or consume.
        // Endow MAX veterancy + hijacker vision/shroud + cancel dozer tasks.
        // C++ order: tryInfiltrationEvent → EVA_VehicleStolen → setTeam.
        self.try_infiltration_event(special_target_id);
        self.try_eva_vehicle_stolen(special_target_id);
        let donor_snap = self.objects.get(&object_id).cloned();
        if let Some(target) = self.objects.get_mut(&special_target_id) {
            target.apply_hijacked_from_before_veterancy(
                donor_snap.as_ref(),
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                &mut self.partition_manager,
            );
        }
        if !self.transfer_ability_vehicle(&transfer, owner_player_id, team, effects)? {
            return Ok(false);
        }
        // The C++ collision reads both ranks after the team
        // and script-name callbacks, which can change them.
        let Some((actor_level, target_level)) = self.objects.get(&object_id).and_then(|actor| {
            self.objects
                .get(&special_target_id)
                .map(|target| (actor.veterancy.experience.level, target.veterancy.experience.level))
        }) else {
            return Ok(false);
        };
        let level = if crate::game_logic::host_unit_training::veterancy_rank(actor_level)
            >= crate::game_logic::host_unit_training::veterancy_rank(target_level)
        {
            actor_level
        } else {
            target_level
        };

        for id in [object_id, special_target_id] {
            self.set_exact_veterancy_level_with_upgrade_callback_quiet(id, level, effects)?;
            if !transfer.current(self) {
                return Ok(false);
            }
        }
        self.weapons.bombs.car_bomb.record_hijack();
        self.queue_audio_event(
            AudioEventRequest::new(crate::game_logic::host_car_bomb::HIJACK_AUDIO)
                .with_object(special_target_id)
                .with_position(target_position)
                .with_priority(170),
        );
        let msg = localization::localize("hud.hijack.complete", "Vehicle hijacked");
        self.queue_radar_message_for_team(team, msg);
        // C++: if target has EjectPilotDie and hijacker is infantry
        // (HijackerUpdate) → hide in vehicle; else consume attacker.
        // Ride-hide only for infantry; non-infantry steal
        // destroys immediately. SlowDeath must not clear destroyed —
        // hijacker consume is same-frame (begin_slow_death clears the
        // destroyed flag for delayed peels).
        let hijacker_is_infantry = self
            .objects
            .get(&object_id)
            .map(|h| h.is_kind_of(KindOf::Infantry) || h.identity.object_type == ObjectType::Infantry)
            .unwrap_or(false);
        if hijacker_is_infantry && self.vehicle_supports_hijacker_ride(special_target_id) {
            self.begin_owned_hijacker_ride(object_id, special_target_id);
            self.admit_object_drawable_deselection(object_id);
        } else {
            // ConvertToHijackedVehicleCrateCollide.cpp:186-190: when the
            // target has no EjectPilotDie interface, C++ consumes the
            // hijacker through GameLogic::destroyObject and returns true.
            // That direct deletion is not Object::kill/onDie, so authored
            // death modules and slow-death peeling must stay inert.
            self.destroy_object_with_effects(object_id, effects)?;
        }
        Ok(true)
    }

    /// Apply both pulses in target-first order before testing either death.
    fn car_bomb_trap_stops_transfer(
        &mut self,
        transfer: &VehicleTransfer,
        team: Team,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let VehicleTransfer { actor, target, .. } = *transfer;
        if !self
            .objects
            .get(&target)
            .is_some_and(|o| o.status.booby_trapped)
        {
            return Ok(false);
        }
        let damage = crate::game_logic::combat::DamageType::Unresistable;
        for (victim, source) in [(target, actor), (actor, target)] {
            if let Some(obj) = self.objects.get(&victim) {
                let _ = self.apply_settled_damage_owned_with_effects(
                    obj.id,
                    obj.active_body_ledger.health.maximum.max(1.),
                    Some(source),
                    damage,
                    crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(damage),
                    None,
                    effects,
                );
            }
        }
        let dead = [target, actor].map(|id| {
            self.objects
                .get(&id)
                .is_none_or(|o| !o.is_alive() || o.status.destroyed)
        });
        for (id, killed) in [target, actor].into_iter().zip(dead) {
            if killed {
                self.mark_object_for_destruction_with_effects(id, Some(team), effects)?;
            }
        }
        Ok(dead.into_iter().any(|dead| dead))
    }

    fn trigger_car_bomb(
        &mut self,
        contact: AbilityContact,
        owner_player_id: Option<u32>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            target_position,
        } = contact;
        let is_terrorist = self
            .objects
            .get(&object_id)
            .is_some_and(|unit| unit.plays(crate::game_logic::Role::Terrorist));
        if !is_terrorist {
            self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
            return Ok(false);
        }
        let Some(transfer) = VehicleTransfer::capture(self, object_id, special_target_id) else {
            return Ok(false);
        };
        // C++ ConvertToCarBombCrateCollide:
        // vehicle defects to converter team, gains IS_CARBOMB +
        // SuicideCarBomb weapon residual. Converter is consumed.
        // Detonation happens later when the car bomb attacks.

        if self.car_bomb_trap_stops_transfer(&transfer, team, effects)? {
            return Ok(false);
        }
        // Snapshot donor (vision/vet) before consume.
        let donor_snap = self.objects.get(&object_id).cloned();
        let frame = self.timing.frame;
        self.with_object_veterancy_inputs(
            special_target_id,
            |target, audio, feedback, partition, _locomotors| {
                target.apply_convert_to_car_bomb_from_before_veterancy(
                    donor_snap.as_ref(),
                    audio,
                    feedback,
                    partition,
                    frame,
                );
            },
        );
        if !self.transfer_ability_vehicle(&transfer, owner_player_id, team, effects)? {
            return Ok(false);
        }
        let Some(level) = self
            .objects
            .get(&object_id)
            .map(|actor| actor.veterancy.experience.level)
        else {
            return Ok(false);
        };
        self.set_exact_veterancy_level_with_upgrade_callback(special_target_id, level, effects)?;

        if !transfer.current(self) {
            return Ok(false);
        }
        self.weapons.bombs.car_bomb.record_conversion();
        // C++ FXList::doFXObj(m_fxList, other) → FX_MakeCarBombSuccess
        // (Sound nugget TerroristCarBomb). Never play the FXList name.
        let fx = crate::game_logic::host_car_bomb::CAR_BOMB_CONVERT_FX_LIST;
        if !self.dispatch_fx_list_at_host_object_with_effects(
            fx,
            special_target_id,
            Some(object_id),
            effects,
        ) {
            #[cfg(feature = "game_client")]
            let sounds = self.fx_list_sound_names(fx);
            #[cfg(not(feature = "game_client"))]
            let sounds = crate::game_logic::sound_names_for_fx_list(fx);
            if sounds.is_empty() {
                self.queue_audio_event(
                    AudioEventRequest::new(
                        crate::game_logic::host_car_bomb::CAR_BOMB_CONVERT_FX_SOUND,
                    )
                    .with_object(special_target_id)
                    .with_position(target_position)
                    .with_priority(170),
                );
            } else {
                for sound in sounds {
                    self.queue_audio_event(
                        AudioEventRequest::new(&sound)
                            .with_object(special_target_id)
                            .with_position(target_position)
                            .with_priority(170),
                    );
                }
            }
        }
        let msg = localization::localize("hud.carbomb.converted", "Vehicle converted to car bomb");
        self.queue_radar_message_for_team(team, msg);
        // CrateCollide.cpp:97-106 / ConvertToCarBombCrateCollide.cpp:86-135:
        // successful conversion returns true and the base collide destroys the
        // mobile crate through GameLogic::destroyObject. Direct destruction runs
        // onDestroy/onDelete only; it is not Object::kill and never enters onDie.
        self.destroy_object_with_effects(object_id, effects)?;
        Ok(true)
    }

    fn trigger_snipe(
        &mut self,
        contact: AbilityContact,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            target_position,
        } = contact;
        // C++ DAMAGE_KILLPILOT: no HP damage; vehicle becomes
        // unmanned + Neutral so it can be recrewed/captured.
        // Object::setDisabled checks the template's CARBOMB set,
        // not the IS_CARBOMB status of the current vehicle.
        let target_birth = self
            .objects
            .get(&special_target_id)
            .map(|target| std::sync::Arc::downgrade(&target.display.visual_draw_identity_token));
        let is_bomb = self.objects.get(&special_target_id).is_some_and(|t| {
            !t.is_kind_of(crate::game_logic::KindOf::Drone) && t.authors_carbomb_weapon_set()
        });
        if is_bomb {
            let _ =
                self.maybe_detonate_carbomb_on_unmanned_with_effects(special_target_id, effects)?;
        } else if let Some(target) = self.objects.get_mut(&special_target_id) {
            target.apply_kill_pilot_unmanned_at_frame(
                &mut self.feedback.health_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
            );
        }
        self.finish_sniped_vehicle(special_target_id, target_birth.as_ref());
        self.special_ops.unit_abilities.hero_abilities.record_snipe();
        self.queue_audio_event(
            AudioEventRequest::new(hero::SNIPE_VEHICLE_AUDIO)
                .with_object(special_target_id)
                .with_position(target_position)
                .with_priority(170),
        );
        let msg = localization::localize("hud.snipe.vehicle_unmanned", "Vehicle unmanned");
        self.queue_radar_message_for_team(team, msg);
        self.clear_special_target_and_stop(object_id);
        Ok(())
    }

    fn trigger_timed_charge(
        &mut self,
        contact: AbilityContact,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            target_position,
        } = contact;
        // Burton / Tank Hunter TNT: plant sticky timed charge at target.
        let is_tank_hunter = self
            .objects
            .get(&object_id)
            .map(|o| o.plays(crate::game_logic::Role::TankHunter))
            .unwrap_or(false);
        let charge_id = self.place_timed_demo_charge_with_effects(
            team,
            target_position,
            Some(object_id),
            Some(special_target_id),
            None,
            effects,
        );
        if charge_id.is_some() {
            self.special_ops.unit_abilities.hero_abilities.record_timed_charge_plant();
            if is_tank_hunter {
                #[cfg(test)]
                {
                    self.observations.combat.tank_hunter_tnt_plants = self.observations.combat.tank_hunter_tnt_plants.saturating_add(1);
                }
                self.queue_audio_event(
                    AudioEventRequest::new(crate::game_logic::host_tank_hunter::TNT_INITIATE_AUDIO)
                        .with_object(object_id)
                        .with_position(target_position)
                        .with_priority(160),
                );
            }
            let msg = localization::localize("hud.demo_charge.planted", "Demo charge planted");
            self.queue_radar_message_for_team(team, msg);
        }
        self.clear_special_target_and_stop(object_id);
    }

    fn trigger_remote_charge(
        &mut self,
        contact: AbilityContact,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            target_position,
        } = contact;
        // Burton residual: plant sticky remote charge (no auto-timer).
        let charge_id = self.place_remote_demo_charge_with_effects(
            team,
            target_position,
            Some(object_id),
            Some(special_target_id),
            effects,
        );
        if charge_id.is_some() {
            self.special_ops.unit_abilities.hero_abilities.record_remote_charge_plant();
            let msg = localization::localize(
                "hud.remote_demo_charge.planted",
                "Remote demo charge planted",
            );
            self.queue_radar_message_for_team(team, msg);
        }
        self.clear_special_target_and_stop(object_id);
    }

    fn trigger_cash_hack(
        &mut self,
        contact: AbilityContact,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            ..
        } = contact;
        self.kill_special_objects_with_effects(object_id, effects);
        // C++ `triggerAbilityEffect` AwardXPForTriggering
        // (`SpecialAbilityUpdate.cpp:1248-1253`). Retail
        // `SpecialAbilityBlackLotusStealCashHack` = 20.
        self.award_ability_trigger_experience(object_id, hero::LOTUS_STEAL_AWARD_XP as i32);
        // Black Lotus: steal cash from enemy economy.
        // C++ SPECIAL_BLACKLOTUS_STEAL_CASH_HACK:
        // target->getControllingPlayer() / object->getControllingPlayer()
        // withdraw/deposit, scorekeeper money earned, EVA_CashStolen
        // when victim local, GUI:AddCash/LoseCash floating texts.
        // Never debit/credit the first same-faction player.
        let amount = hero::STEAL_CASH_DEFAULT_AMOUNT;
        let from_player_id = self
            .objects
            .get(&special_target_id)
            .and_then(|target| self.player_owner_for_host_object(target));
        let to_player_id = self
            .objects
            .get(&object_id)
            .and_then(|caster| self.player_owner_for_host_object(caster));
        let stolen = match (from_player_id, to_player_id) {
            (Some(from), Some(to)) => self.steal_cash_between_players(from, to, amount),
            _ => 0,
        };
        if stolen > 0 {
            self.special_ops.unit_abilities.hero_abilities.record_cash_steal(stolen);
            // C++ controller->getScoreKeeper()->addMoneyEarned(cash)
            if let Some(p) = to_player_id.and_then(|id| self.get_player_mut(id)) {
                p.add_money_earned(stolen);
            }
            self.try_eva_cash_stolen(special_target_id);
            self.spawn_sabotage_cash_floating_texts(object_id, special_target_id, stolen);
            let msg = localization::localize("hud.cash_hack.complete", "Cash stolen");

            self.queue_radar_message_for_team(team, msg);
        }
        self.clear_special_target_and_stop(object_id);
    }

    fn trigger_disable_vehicle(
        &mut self,
        contact: AbilityContact,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            ..
        } = contact;
        // C++ SpecialAbilityUpdate BLACKLOTUS_DISABLE_VEHICLE_HACK:
        // setDisabledUntil(DISABLED_HACKED, now + EffectDuration).
        let until = self
            .timing.frame
            .saturating_add(hero::DISABLE_VEHICLE_HACK_DURATION_FRAMES);
        self.apply_owned_hacked_disabled(special_target_id, until);
        let do_fx = self
            .special_ops.unit_abilities.hero_abilities
            .ability_channel(object_id)
            .map(|ch| ch.do_disable_fx_particles)
            .unwrap_or(true);
        let new_do_fx = self.spawn_disable_fx(
            object_id,
            special_target_id,
            hero::LOTUS_DISABLE_FX_PARTICLE,
            hero::DISABLE_VEHICLE_HACK_DURATION_FRAMES,
            do_fx,
            effects,
        );
        if let Some(mut ch) = self.special_ops.unit_abilities.hero_abilities.ability_channel(object_id).copied() {
            ch.do_disable_fx_particles = new_do_fx;
            self.special_ops.unit_abilities.hero_abilities.set_ability_channel(object_id, ch);
        }
        self.kill_special_objects_with_effects(object_id, effects);
        self.special_ops.unit_abilities.hero_abilities.record_vehicle_disable();
        let msg = localization::localize("hud.vehicle_hack.disabled", "Vehicle disabled");
        self.queue_radar_message_for_team(team, msg);
        self.stop_ability_approach(object_id);
    }

    fn trigger_disguise(
        &mut self,
        contact: AbilityContact,
        position: Vec3,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            ..
        } = contact;
        // C++ StealthUpdate::disguiseAsObject:
        // if target already disguised, copy *its* disguise
        // template + player; else copy target template + team.
        // set OBJECT_STATUS_DISGUISED + STEALTHED.
        let Some((tpl, as_team, as_player, copied_disguise)) =
            self.objects.get(&special_target_id).map(|t| {
                if t.status.disguised
                    && let (Some(dt), Some(dteam)) = (
                        t.sensors.disguise.shown_template.as_ref(),
                        t.sensors.disguise.shown_team,
                    )
                {
                    return (dt.clone(), dteam, t.sensors.disguise.shown_player_id, true);
                }
                (t.identity.template_name.clone(), t.team, t.owner_player_id, false)
            })
        else {
            return Ok(());
        };
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.apply_disguise(&tpl, as_team, as_player);
        }
        self.stop_ability_approach(object_id);
        self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
        self.special_ops.unit_abilities.bomb_truck_disguise.record_disguise(object_id, &tpl);
        self.special_ops.unit_abilities.bomb_truck_disguise.record_transition_start();
        if copied_disguise {
            self.special_ops.unit_abilities.bomb_truck_disguise.record_disguise_copy();
        }
        self.queue_audio_event(
            AudioEventRequest::new(
                crate::game_logic::host_bomb_truck_disguise::BOMB_TRUCK_DISGUISE_AUDIO,
            )
            .with_object(object_id)
            .with_position(position)
            .with_priority(160),
        );
        let msg = localization::localize("hud.bombtruck.disguised", "Bomb truck disguised");
        self.queue_radar_message_for_team(team, msg);
        Ok(())
    }

    fn trigger_booby_trap(
        &mut self,
        contact: AbilityContact,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let AbilityContact {
            object_id,
            special_target_id,
            team,
            ..
        } = contact;
        // An allied trap can survive the probe. Never double-plant.
        let still_trapped = self
            .objects
            .get(&special_target_id)
            .is_some_and(|target| target.status.booby_trapped);
        if still_trapped {
            self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
            self.stop_ability_approach(object_id);
            return false;
        }
        if self.object_may_plant_booby_trap(object_id)
            && self.weapons.bombs.booby_trap.plant_ready(object_id, self.timing.frame)
            && self.weapons.bombs.booby_trap.can_place_special_object(object_id)
        {
            let geom = self
                .objects
                .get(&special_target_id)
                .map_or(8.0, |target| target.display.selection_radius.max(8.0));
            // StickyBombUpdate owns attachment. A failed factory or a
            // replaced target must not consume the planter's reload.
            if let Some(charge) = self.spawn_booby_trap_special_object_with_effects(
                object_id,
                team,
                special_target_id,
                crate::game_logic::game_logic::StickyBombInitPosition::Target,
                effects,
            ) {
                self.weapons.bombs.booby_trap.install(
                    special_target_id,
                    object_id,
                    team,
                    self.timing.frame,
                    geom,
                    Some(charge),
                );
                let msg = localization::localize("hud.booby_trap.planted", "Booby trap planted");
                self.queue_radar_message_for_team(team, msg);
            }
        }
        self.clear_special_target_and_stop(object_id);
        true
    }

    /// Resolve the Sabotage*CrateCollide behaviors at contact. An unsupported
    /// target leaves the saboteur alive and the caller cancels its approach.
    fn try_sabotage_structure(
        &mut self,
        object_id: ObjectId,
        special_target_id: ObjectId,
        team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_saboteur::{
            SABOTEUR_INTERNET_DURATION_FRAMES, SABOTEUR_MILITARY_DURATION_FRAMES,
            SABOTEUR_STEAL_CASH_AMOUNT, SaboteurEffectKind, classify_sabotage_target,
        };
        let (Some(source), Some(target)) = (
            self.objects.get(&object_id),
            self.objects.get(&special_target_id),
        ) else {
            return Ok(false);
        };
        let Some(kind) = classify_sabotage_target(
            &target.identity.template_name,
            target.is_kind_of(KindOf::FSPower),
            target.is_kind_of(KindOf::PowerPlant),
            target.is_kind_of(KindOf::FSSupplyCenter),
            target.is_kind_of(KindOf::SupplyCenter),
            target.is_kind_of(KindOf::FSBarracks),
            target.is_kind_of(KindOf::FSWarFactory),
            target.is_kind_of(KindOf::FSAirfield),
            target.is_kind_of(KindOf::FSSuperweapon),
            target.is_kind_of(KindOf::FSStrategyCenter),
            target.is_kind_of(KindOf::CommandCenter),
            target.is_kind_of(KindOf::FSInternetCenter),
            target.is_kind_of(KindOf::FSFake),
            target.is_kind_of(KindOf::FSSupplyDropzone),
            target.plays(crate::game_logic::Role::AircraftCarrier),
        ) else {
            return Ok(false);
        };
        let mut cash_stolen = 0;
        match kind {
            SaboteurEffectKind::PowerPlant => {
                if source.status.no_collisions {
                    return Ok(false);
                }
                // Freeze the eligible modules before the first callback changes the world.
                let power_durations: Vec<_> = self
                    .power_plant_sabotage_durations(source, target)
                    .collect();
                if power_durations.is_empty() {
                    return Ok(false);
                }
                // Object.cpp:2369–2389 walks the behaviors in order.
                // Each eligible power crate can refresh the deadline.
                for duration in power_durations {
                    self.try_infiltration_event(special_target_id);
                    self.do_sabotage_feedback_fx(special_target_id, kind);
                    self.try_eva_building_sabotaged(special_target_id);
                    if let Some(owner) = self
                        .objects
                        .get(&special_target_id)
                        .and_then(|target| self.player_owner_for_host_object(target))
                    {
                        let deadline = power_sabotage_deadline(self.timing.frame, duration);
                        self.sabotage_player_power(owner, deadline);
                    }
                }
            }
            _ if !self.saboteur_supports_effect(source, kind) => return Ok(false),
            SaboteurEffectKind::SupplyCenter | SaboteurEffectKind::SupplyDropzone => {
                let steal_amount = match kind {
                    SaboteurEffectKind::SupplyDropzone => {
                        let amount = self.sabotage_supply_dropzone_steal_cash_amount(source);
                        // SabotageSupplyDropzoneCrateCollide.cpp:112-117 resets the OCL timer first.
                        self.economy.income.supply_drop_zones
                            .reset_timer(special_target_id, self.timing.frame);
                        amount
                    }
                    _ => self.sabotage_supply_center_steal_cash_amount(source),
                }
                .unwrap_or(SABOTEUR_STEAL_CASH_AMOUNT);
                // Same-faction players may have different controllers.
                if let (Some(from), Some(to)) = (
                    self.player_owner_for_host_object(target),
                    self.player_owner_for_host_object(source),
                ) {
                    cash_stolen = self.steal_cash_between_players(from, to, steal_amount);
                }
            }
            SaboteurEffectKind::MilitaryFactory => {
                let duration = self
                    .sabotage_military_factory_duration_frames(source)
                    .unwrap_or(SABOTEUR_MILITARY_DURATION_FRAMES);
                self.apply_owned_hacked_disabled(
                    special_target_id,
                    self.timing.frame.saturating_add(duration),
                );
            }
            SaboteurEffectKind::InternetCenter => {
                // Disable team spy vision, then the center and its contained hackers.
                let duration = self
                    .sabotage_internet_center_duration_frames(source)
                    .unwrap_or(SABOTEUR_INTERNET_DURATION_FRAMES);
                let until = self.timing.frame.saturating_add(duration);
                let target_team = target.team;
                let (centers, hackers) =
                    self.apply_internet_center_sabotage(special_target_id, target_team, until);
                self.special_ops.unit_abilities.saboteur
                    .record_internet_spy_vision_disable(centers, hackers);
            }
            SaboteurEffectKind::SuperweaponOrCommand => {
                // C++ SabotageSuperweaponCrateCollide: reset ALL
                // SpecialPowerModule interfaces via startPowerRecharge.
                // Host residual: object-level special power + strike
                // registry timers for this structure.
                let reset_ok = self.apply_superweapon_sabotage_recharge(special_target_id);
                if reset_ok {
                    self.special_ops.unit_abilities.saboteur.record_superweapon_power_reset();
                }
            }

            SaboteurEffectKind::FakeBuilding => {
                let max_hp = target.active_body_ledger.health.maximum.max(target.active_body_ledger.max_health).max(1.0);
                if self.apply_settled_damage_owned_with_effects(
                    special_target_id,
                    max_hp,
                    Some(object_id),
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Detonated,
                    None,
                    effects,
                )? {
                    self.mark_object_for_destruction_with_effects(
                        special_target_id,
                        Some(team),
                        effects,
                    )?;
                    self.special_ops.unit_abilities.saboteur.record_fake_detonated();
                }
            }
        }
        self.admit_host_radar_disabled_edges(special_target_id);
        self.special_ops.unit_abilities.saboteur.record(kind, cash_stolen);
        if kind != SaboteurEffectKind::PowerPlant {
            self.try_infiltration_event(special_target_id);
            // C++ TheEva alerts the local victim. A supply center
            // uses CashStolen when the saboteur took money.
            if kind.steals_cash() && cash_stolen > 0 {
                if let Some(player) = self
                    .objects
                    .get(&object_id)
                    .and_then(|caster| self.player_owner_for_host_object(caster))
                    .and_then(|id| self.get_player_mut(id))
                {
                    player.add_money_earned(cash_stolen);
                }
                self.try_eva_cash_stolen(special_target_id);
                self.spawn_sabotage_cash_floating_texts(object_id, special_target_id, cash_stolen);
            } else {
                self.try_eva_building_sabotaged(special_target_id);
            }
            self.do_sabotage_feedback_fx(special_target_id, kind);
        }
        let msg = localization::localize("hud.saboteur.complete", "Building sabotaged");
        self.queue_radar_message_for_team(team, msg);
        // C++ CrateCollide: destroy saboteur (mobile crate).
        self.mark_destroyed_authority_aware(object_id, None);
        self.mark_object_for_destruction_with_effects(object_id, Some(team), effects)?;
        self.special_ops.unit_abilities.saboteur.record_consumed();

        Ok(true)
    }

    fn clear_special_target_and_stop(&mut self, id: ObjectId) {
        if let Some(actor) = self.objects.get_mut(&id) {
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
            actor.clear_target(&mut audio);
            actor.stop_moving(&mut audio);
        }
    }

    /// Finish the original snipe after its synchronous death callbacks. A
    /// replacement at the same numeric ID is not the victim of that order.
    fn finish_sniped_vehicle(&mut self, id: ObjectId, birth: Option<&std::sync::Weak<()>>) {
        if let Some(target) = self.objects.get_mut(&id).filter(|target| {
            birth.is_some_and(|birth| std::sync::Weak::ptr_eq(
                birth, &std::sync::Arc::downgrade(&target.display.visual_draw_identity_token),
            ))
        }) {
            target.set_team_with_partition_owner(
                Team::Neutral,
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            );
            let sniped_vehicle = target.is_kind_of(crate::game_logic::KindOf::Vehicle);
            let _ = target;
            if sniped_vehicle {
                Self::record_neutral_vehicle_sniped(&mut self.roster.players);
            }
            self.admit_local_drawable_deselected(id);
            for player in self.roster.players.values_mut() {
                player.selected_objects.retain(|selected| *selected != id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_booby_trap_spawn_does_not_record_a_plant() {
        use crate::game_logic::Player;

        let mut world = GameLogic::new();
        let mut owner = Player::new(0, Team::GLA, "Owner", true);
        owner.add_completed_upgrade("Upgrade_TestBoobyTrap");
        let ini = r#"
Object Planter
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = SpecialAbilityUpdate AbilityTag
    SpecialPowerTemplate = SpecialAbilityBoobyTrap
  End
  Behavior = UnpauseSpecialPowerUpgrade UnpauseTag
    SpecialPowerTemplate = SpecialAbilityBoobyTrap
    TriggeredBy = Upgrade_TestBoobyTrap
  End
End
Object Shelter
  KindOf = STRUCTURE IMMOBILE SELECTABLE
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
End
Object BoobyTrap
  KindOf = IMMOBILE BOOBY_TRAP
  Body = ActiveBody BodyTag
    MaxHealth = 1
    InitialHealth = 1
  End
  Behavior = StickyBombUpdate Sticky
  End
End
"#;
        world
            .admit_object_ini_sources([("plant.ini".into(), ini.into())])
            .unwrap();
        world.add_player(owner);
        let actor = world
            .create_object_for_player("Planter", 0, Vec3::ZERO)
            .unwrap();
        let target_id = world
            .create_object_for_player("Shelter", 0, Vec3::X)
            .unwrap();
        assert!(world.object_may_plant_booby_trap(actor));
        let plant = |world: &mut GameLogic| {
            world
                .special_ops.tactical_powers.pending_special_abilities
                .insert(actor, PendingSpecialAbility::PlantBoobyTrap { target_id });
            world
                .tick_special_ability_support_state(
                    actor,
                    Team::GLA,
                    Some(0),
                    Vec3::ZERO,
                    true,
                    1.0,
                    1.0 / 30.0,
                    &mut Default::default(),
                )
                .unwrap();
        };

        // The actor and the module are admitted, but the factory has no charge.
        assert!(world.ensure_host_spawn_template("BoobyTrap"));
        let charge = world.definitions.templates.remove("BoobyTrap").unwrap();
        let message = world.last_radar_message_text().map(str::to_owned);
        plant(&mut world);
        assert!(!world.special_ops.tactical_powers.pending_special_abilities.contains_key(&actor));
        assert!(!world.objects.get(&target_id).unwrap().status.booby_trapped);
        assert_eq!(world.weapons.bombs.booby_trap.active_count(), 0);
        assert_eq!(world.weapons.bombs.booby_trap.plants_total, 0);
        assert!(world.weapons.bombs.booby_trap.plant_ready(actor, world.timing.frame));
        assert_eq!(world.last_radar_message_text(), message.as_deref());

        // Restore just the template and retry in the very same frame.
        world.definitions.templates.insert("BoobyTrap".into(), charge);
        plant(&mut world);
        let planted = world.weapons.bombs.booby_trap.plant(target_id).unwrap();
        assert!(planted.charge_object_id.is_some());
        assert!(world.objects.get(&target_id).unwrap().status.booby_trapped);
        assert_eq!(world.weapons.bombs.booby_trap.plants_total, 1);
        assert!(!world.weapons.bombs.booby_trap.plant_ready(actor, world.timing.frame));
    }

    #[test]
    fn snipe_completion_does_not_neutralize_replacement_or_other_world() {
        fn fixture() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            let mut template = crate::game_logic::ThingTemplate::new("SnipeBirthVehicle");
            template.add_kind_of(KindOf::Vehicle).set_health(100.0);
            world.definitions.templates.insert("SnipeBirthVehicle".into(), template);
            let id = world.create_object("SnipeBirthVehicle", Team::GLA, Vec3::ZERO).unwrap();
            (world, id)
        }
        let (mut owner, id) = fixture();
        let (mut peer, peer_id) = fixture();
        assert_eq!(id, peer_id);
        let old = std::sync::Arc::downgrade(&owner.objects.get(&id).unwrap().display.visual_draw_identity_token);
        let replacement = crate::game_logic::Object::new(
            owner.definitions.templates["SnipeBirthVehicle"].clone(), id, Team::China,
        );
        owner.objects.insert(id, replacement);
        owner.finish_sniped_vehicle(id, Some(&old));
        assert_eq!(owner.objects.get(&id).unwrap().team, Team::China);
        assert_eq!(peer.objects.get(&peer_id).unwrap().team, Team::GLA);

        let current = std::sync::Arc::downgrade(&peer.objects.get(&peer_id).unwrap().display.visual_draw_identity_token);
        peer.finish_sniped_vehicle(peer_id, Some(&current));
        assert_eq!(peer.objects.get(&peer_id).unwrap().team, Team::Neutral);
        assert_eq!(owner.objects.get(&id).unwrap().team, Team::China);
    }
}
