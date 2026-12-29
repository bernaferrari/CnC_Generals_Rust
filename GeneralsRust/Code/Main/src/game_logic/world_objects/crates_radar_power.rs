//! Host objects `impl GameLogic` — `crates_radar_power`.
//! crates, parachute, radar, power. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::super::*;

impl GameLogic {
    /// Cargo, parachutists and empty hulls cannot collect or contest prizes.
    /// A newly deployed unit may not have its terrain height stamped yet.
    pub(in crate::game_logic) fn can_collect_ground_prize(&self, picker: &Object) -> bool {
        if !picker.is_alive()
            || picker.status.no_collisions
            || picker.is_unmanned()
            || picker.is_contained()
            || picker.is_physics_held()
            || picker.is_parachuting()
            || picker.is_rappelling()
            || picker.is_freefall_disabled()
        {
            return false;
        }
        if !picker.is_significantly_above_terrain() {
            return true;
        }
        let at = picker.get_position();
        self.terrain_height_at(at)
            .is_some_and(|ground| !picker.height_treats_as_airborne(at.y - ground))
    }

    /// Use the same terrain or bridge deck for descent and both pickup paths.
    pub(in crate::game_logic) fn crate_is_in_flight(&self, object: &Object) -> bool {
        let at = object.get_position();
        object.is_parachuting()
            || object.is_physics_held()
            || host_deliver_payload::crate_is_above_terrain(
                at.y,
                self.terrain_height_at(at).unwrap_or(object.motion.surface.ground_height),
            )
    }

    pub(crate) fn presentation_crate_flags(&self, object: &Object) -> (bool, bool) {
        let legacy = self.economy.income.host_money_crates.get(object.id);
        let is_salvage = object
            .authored_crate_collides()
            .is_some_and(|collides| collides.iter().any(|collide| collide.is_salvage()))
            || (object.get_template().draw.receiving_client_template.is_none()
                && legacy.is_some_and(|entry| entry.is_salvage));
        (
            is_salvage || object.is_kind_of(KindOf::Crate) || legacy.is_some(),
            is_salvage,
        )
    }

    #[cfg(test)]
    /// Advance pending DeliverPayload cargo missions with DropDelay stagger.
    ///
    /// Spawns one payload item per due frame (DoorDelay before first item, then
    /// DropDelay between items). Registers residual MoneyCrateCollide entries and
    /// AmericaCrateParachute fall-physics (elevated spawn → OpenDist open
    /// → sink). BuildingPickup residual cash is applied on mission complete
    /// (zone bulk residual) and/or via [`Self::update_money_crate_collides`].
    ///
    /// Fail-closed: not full cargo-plane Object flight / full container Object.
    pub fn update_deliver_payloads(&mut self) {
        self.update_deliver_payloads_with_effects(&mut Default::default())
    }

    pub(crate) fn update_deliver_payloads_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_deliver_payload::SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE;
        use crate::game_logic::host_money_crate::HostMoneyCrateRegistry;
        use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;

        self.economy.income.host_deliver_payloads.clear_frame_events();
        // C++ death interaction: the payload is inside (or visibly racked on)
        // the delivery aircraft until its individual drop tick. If that aircraft
        // dies before or mid-delivery, undropped payload dies with it; already
        // exited objects remain live world objects. Completed missions are only
        // history here, so later loss of the egressing transport cannot revoke
        // an already-delivered payload. DeliverPayloadAIUpdate.cpp:671-814 and
        // CleanUpState destruction semantics.
        let transports = self.economy.income.host_deliver_payloads.active_transports();
        for &(id, plane) in &transports {
            if !self.objects.get(&plane).is_some_and(Object::is_alive) {
                // Hand motion to the normal crash sequence immediately.
                self.economy.income.host_deliver_payloads.lose_transport(id);
            }
        }
        self.economy.income.host_deliver_payloads.advance_cargo_flights(Some(self.world_bounds()));
        for (id, tid) in transports {
            let Some(flight) = self.economy.income.host_deliver_payloads.cargo_flight(id) else { continue };
            if !self.objects.get(&tid).is_some_and(Object::is_alive) {
                self.economy.income.host_deliver_payloads.lose_transport(id);
                continue;
            }
            if flight.phase == crate::game_logic::host_deliver_payload::HostCargoPlaneFlightPhase::Complete {
                self.economy.income.host_deliver_payloads.lose_transport(id);
                let _ = self.destroy_object_with_effects(tid, effects);
                continue;
            }
            let pos = flight.current_pos;
            let yaw = flight.dir_z.p_atan2(flight.dir_x);
            if !self.set_owned_object_position_with_effects(tid, pos, self.timing.frame, effects) {
                continue;
            }
            if let Some(o) = self.objects.get_mut(&tid) {
                o.status.airborne_target = true;
                o.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            }
        }
        // AmericaParadrop cargo bookkeeping is completed from update_paradrops
        // (infantry spawn ownership). Only spawn-capable kinds resolve here.
        let item_plans: Vec<_> = self
            .economy.income.host_deliver_payloads
            .plan_due_item_spawns(self.timing.frame)
            .into_iter()
            .filter(|p| p.kind.spawns_payload_objects())
            .collect();

        for plan in item_plans {
            if !self.definitions.templates.contains_key(&plan.payload_template) {
                self.ensure_supply_drop_crate_template();
            }
            let template_name = if self.definitions.templates.contains_key(&plan.payload_template) {
                plan.payload_template.clone()
            } else {
                SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string()
            };

            let authored_money_crate = plan.is_final_item
                && self.definitions.templates.get(&template_name).is_some_and(|template| {
                    template
                        .draw.receiving_client_template
                        .as_ref()
                        .is_some_and(|data| data.has_money_crate_collide())
                });

            // A deferred cargo mission must retain the player that initiated it:
            // using `source_team` here used to attach every USA payload to the
            // first USA player.  Genuinely unowned missions keep the legacy
            // team-only constructor and stay unowned when that team is ambiguous.
            let spawned_id = match plan.source_owner_player_id {
                Some(player_id) => self.create_object_for_player_with_effects(
                    &template_name,
                    player_id,
                    plan.spawn_position,
                    None,
                    effects,
                ),
                None => self.create_object_with_script_effects(
                    &template_name,
                    plan.source_team,
                    plan.spawn_position,
                    None,
                    effects,
                ),
            };
            if let Some(id) = spawned_id {
                if plan.kind
                    == crate::game_logic::host_deliver_payload::HostDeliverPayloadKind::SuperweaponOclBomb
                {
                    // OCL bomb/missile: course-home to target; no crate parachute.
                    if let Some(obj) = self.objects.get_mut(&id) {
                        if let Some(m) = self.economy.income.host_deliver_payloads.get(plan.mission_id) {
                            let _ = obj.set_smart_bomb_target(m.target_position);
                            if let Some(tid) = m.transport_object_id {
                                obj.work.producer_id = Some(tid);
                            }
                        }
                        // C++ CreateObjectDie + HeightDie on fuel-air / daisy payloads.
                        obj.ensure_create_object_die();
                        obj.ensure_height_die(self.timing.frame);
                    }
                    self.weapons.warheads.ocl_special_power_reg.record_payload_spawn();
                } else {
                // Residual MoneyCrateCollide registration.
                if plan.kind
                    == crate::game_logic::host_deliver_payload::HostDeliverPayloadKind::SuperweaponCrateDrop
                {
                    self.economy.income.host_money_crates.register(
                        id,
                        crate::game_logic::host_money_crate::SUPERWEAPON_CRATE_DROP_MONEY,
                        false,
                        0,
                    );
                } else {
                    self.economy.income.host_money_crates.register_supply_drop_crate(id);
                }
                if let Some(name) = self.objects.get(&id).map(|o| o.identity.template_name.clone()) {
                    let gates = crate::game_logic::host_money_crate::crate_collision_gates(&name);
                    self.economy.income.host_money_crates.apply_crate_collide_gates(id, gates);
                }
                // AmericaCrateParachute residual: freefall → OpenDist → open → land.
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.apply_crate_parachuting();
                }
                // C++ DeliverPayloadAIUpdate: m_isParachuteDirectly →
                // contain->setOverrideDestination(ai->getTargetPos()).
                if crate::game_logic::host_deliver_payload::SUPPLY_DROP_PARACHUTE_DIRECTLY {
                    if self.set_parachute_override_destination(id, plan.target_position) {
                        self.economy.income.host_deliver_payloads
                            .record_parachute_directly_override();
                    }
                }
                } // else crate path
            }
            self.economy.income.host_deliver_payloads
                .record_item_spawned(plan.mission_id, spawned_id);

            // Drop audio / particle on first item of the mission.
            if plan.item_index == 0 {
                self.queue_audio_event(
                    AudioEventRequest::new(plan.kind.drop_audio())
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(130),
                );
                let _ = self.weapons.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    plan.target_position,
                    self.timing.frame,
                    Some(plan.source_object),
                    None,
                );
            }

            // A pickup can happen between releases. Settle only crates that
            // still exist and have not paid anyone, including the final one.
            if plan.is_final_item
                && plan.kind.credits_building_pickup_cash()
                && !authored_money_crate
                && let Some(owner) =
                    self.player_owner_for_event(plan.source_owner_player_id, plan.source_team)
                && let Some(mission) = self.economy.income.host_deliver_payloads.get(plan.mission_id)
            {
                let has_supply_lines = self.roster.players.get(&owner)
                    .is_some_and(|p| p.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
                let (amount, boost) = mission.spawned_payload_ids.iter()
                    .filter(|id| self.objects.get(id).is_some_and(|o| !o.status.destroyed))
                    .filter_map(|id| self.economy.income.host_money_crates.get(*id))
                    .map(|entry| HostMoneyCrateRegistry::cash_for_pickup(entry, has_supply_lines))
                    .fold((0u32, 0u32), |(cash, bonus), (value, extra)| {
                        (cash.saturating_add(value), bonus.saturating_add(extra))
                    });
                self.economy.income.host_money_crates
                    .mark_building_pickup_residual_paid(&mission.spawned_payload_ids);
                self.economy.income.supply_drop_zones.record_payload_cash(amount, boost);
                if let Some((player, economy_events)) = self.player_and_economy_events_mut(owner) {
                    player.credit_supplies(amount, economy_events);
                    player.add_money_earned(amount);
                }
                #[cfg(test)]
                {
                    self.observations.support.supply_lines_bonus_cash_total =
                        self.observations.support.supply_lines_bonus_cash_total.saturating_add(boost);
                }
                self.economy.income.host_deliver_payloads
                    .record_cash_credited(plan.mission_id, amount);

                log::info!(
                    "Host DeliverPayload {} mission {} complete at {:?} (items={}, cash={})",
                    plan.kind.label(),
                    plan.mission_id,
                    plan.target_position,
                    plan.item_index + 1,
                    amount
                );
            } else {
                log::debug!(
                    "Host DeliverPayload {} mission {} item {} spawned at {:?}",
                    plan.kind.label(),
                    plan.mission_id,
                    plan.item_index,
                    plan.spawn_position
                );
            }
        }
    }

    /// Residual MoneyCrateCollide: unit + BuildingPickup cash collect.
    ///
    /// Supply Drop Zone cargo crates that already received bulk BuildingPickup
    /// residual cash are marked paid (no double-credit). Standalone residual
    /// crates (tests / future map crates) credit MoneyProvided on proximity.
    ///
    /// Residual gates (C++ CrateCollide::isValidToExecute subset):
    /// - RequiredKindOf / ForbiddenKindOf via isKindOfMulti
    /// - AIUpdateInterface required unless BuildingPickup (mines cannot scoop)
    /// - KINDOF_PARACHUTE pickers rejected
    /// - Above-terrain crates block unit path (BuildingPickup still allowed)
    ///
    /// Fail-closed: not full CollideModule partition pairs / Anim2D GPU / EVA text.

    #[cfg(test)]
    pub fn update_money_crate_collides(&mut self) {
        self.update_money_crate_collides_with_effects(&mut Default::default())
    }

    /// Attempt a single C++ `CrateCollide::onCollide` contact between a residual
    /// crate and a specific colliding picker. Uses real 3D geometry overlap
    /// (`host_geom_collides`) rather than fixed unit/building search radii.
    pub(crate) fn try_crate_contact_with_effects(
        &mut self,
        crate_id: ObjectId,
        picker_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_money_crate::{HostMoneyCrateRegistry, MONEY_CRATE_PICKUP_AUDIO};
        use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;

        if crate_id == picker_id || self.logistics.field_operations.air_drops.guards(crate_id) {
            return false;
        }
        let Some(entry) = self.economy.income.host_money_crates.get(crate_id).cloned() else {
            return false;
        };
        if entry.building_pickup_residual_paid {
            return false;
        }
        if entry.money_provided == 0
            && !entry.is_salvage
            && !entry.is_veterancy
            && !entry.is_unit_crate
            && !entry.is_heal_crate
            && !entry.is_shroud_crate
        {
            return false;
        }

        let (
            crate_owner,
            crate_human_only,
            crate_forbid_owner,
            required_science,
            above_terrain,
            team,
            picker_owner,
            is_structure,
            constructed,
            is_projectile,
            is_parachute_picker,
            is_salvager,
            has_ai,
            kind_mask,
            geom_overlaps,
            horiz_overlaps,
        ) = {
            let Some(crate_obj) = self.objects.get(&crate_id) else {
                self.economy.income.host_money_crates.forget(crate_id);
                return false;
            };
            if crate_obj.authored_crate_collides().is_some() {
                return false;
            }
            if !crate_obj.is_alive() || crate_obj.status.destroyed || crate_obj.status.no_collisions
            {
                if !crate_obj.is_alive() {
                    self.economy.income.host_money_crates.forget(crate_id);
                }
                return false;
            }
            let Some(picker_obj) = self.objects.get(&picker_id) else {
                return false;
            };
            if !self.can_collect_ground_prize(picker_obj) {
                return false;
            }

            let crate_pos = crate_obj.get_position();
            let picker_pos = picker_obj.get_position();
            let above = self.crate_is_in_flight(crate_obj);
            let template = crate_obj.identity.template_name.as_str();
            let crate_owner = crate_obj.owner_player_id;
            let human = entry.human_only
                || crate::game_logic::host_money_crate::crate_object_human_only(template);
            let forbid = entry.forbid_owner_player
                || crate::game_logic::host_money_crate::crate_object_forbid_owner(template);
            let required_science = entry.pickup_science.clone().or_else(|| {
                crate::game_logic::host_money_crate::crate_object_pickup_science(template)
            });

            let is_projectile = picker_obj.is_kind_of(KindOf::Projectile);
            // C++ rejects `other->isKindOf(KINDOF_PARACHUTE)`, not OBJECT_STATUS_PARACHUTING.
            let is_parachute_picker = picker_obj.is_kind_of(KindOf::Parachute);
            let is_structure = picker_obj.is_kind_of(KindOf::Structure)
                || picker_obj.identity.object_type == ObjectType::Building;
            let constructed =
                picker_obj.is_constructed() && !picker_obj.status.under_construction;
            let is_salvager = picker_obj.is_kind_of(KindOf::Salvager)
                || picker_obj.is_kind_of(KindOf::WeaponSalvager)
                || picker_obj.is_kind_of(KindOf::ArmorSalvager);
            let is_mine = picker_obj.is_kind_of(KindOf::Mine)
                || picker_obj.is_kind_of(KindOf::DemoTrap)
                || picker_obj.effects.mine_data.is_some();
            let is_crate = picker_obj.is_kind_of(KindOf::Crate);
            let has_ai = HostMoneyCrateRegistry::picker_has_ai_update(
                is_structure,
                is_mine,
                is_projectile,
                is_crate,
            );
            let geom_overlaps = host_geom_collides(crate_obj, picker_obj).is_some();
            let horiz_overlaps = if geom_overlaps {
                true
            } else {
                let crate_fp = host_object_footprint(crate_obj);
                let picker_fp = host_object_footprint(picker_obj);
                let reach = crate_fp.major_radius.max(crate_fp.minor_radius)
                    + picker_fp.major_radius.max(picker_fp.minor_radius);
                HostMoneyCrateRegistry::horizontal_distance(crate_pos, picker_pos) <= reach
            };

            (
                crate_owner,
                human,
                forbid,
                required_science,
                above,
                picker_obj.team,
                picker_obj.owner_player_id,
                is_structure,
                constructed,
                is_projectile,
                is_parachute_picker,
                is_salvager,
                has_ai,
                picker_obj.kind_of_cpp_mask(),
                geom_overlaps,
                horiz_overlaps,
            )
        };

        // C++ CrateCollide::isValidToExecute: isNeutralControlled rejects.
        let picker_is_neutral = team == Team::Neutral
            || picker_owner
                .and_then(|pid| self.roster.players.get(&pid))
                .is_some_and(|player| player.team == Team::Neutral);
        if picker_is_neutral {
            return false;
        }

        if !geom_overlaps {
            // Preserve airborne-unit rejection telemetry when a unit stands
            // beneath a descending crate.
            if above_terrain && !is_structure && horiz_overlaps {
                self.economy.income.host_money_crates.record_above_terrain_unit_reject();
            }
            return false;
        }

        // C++ SalvageCrateCollide::isValidToExecute — only SALVAGER units, never buildings.
        if entry.is_salvage && (!is_salvager || is_structure) {
            return false;
        }
        // C++ CrateCollide::isValidToExecute (CrateCollide.cpp:161-162):
        // enforce m_pickupScience for every crate type, not just Salvage.
        if let Some(required_science) = required_science.as_deref() {
            let picker_player = self.player_owner_for_event(picker_owner, team);
            let has_science = picker_player
                .and_then(|pid| self.roster.players.get(&pid))
                .is_some_and(|player| {
                    crate::game_logic::host_supply_gather::player_has_science(
                        player.unlocked_sciences.iter().map(|s| s.as_str()),
                        required_science,
                    )
                });
            if !has_science {
                return false;
            }
        }
        // C++ CrateCollide::isValidToExecute ForbidOwnerPlayer / HumanOnly.
        if crate_forbid_owner && crate_owner.is_some() && crate_owner == picker_owner {
            return false;
        }
        if crate_human_only {
            let picker_human = picker_owner.is_some_and(|pid| self.is_local_player(pid));
            if !picker_human {
                return false;
            }
        }
        // C++ isKindOfMulti(m_kindof, m_kindofnot) + KINDOF_PARACHUTE veto.
        if is_parachute_picker
            || !HostMoneyCrateRegistry::picker_matches_kindof(
                kind_mask,
                entry.required_kind_of,
                entry.forbidden_kind_of,
            )
        {
            self.economy.income.host_money_crates.record_forbidden_kindof_reject();
            return false;
        }
        if is_structure {
            if !HostMoneyCrateRegistry::is_legal_building_picker(
                true,
                picker_is_neutral,
                true,
                constructed,
                entry.building_pickup,
            ) {
                return false;
            }
        } else {
            if above_terrain {
                self.economy.income.host_money_crates.record_above_terrain_unit_reject();
                return false;
            }
            if !HostMoneyCrateRegistry::is_legal_unit_picker(
                true,
                picker_is_neutral,
                false,
                is_projectile,
                is_parachute_picker,
                above_terrain,
                has_ai,
            ) {
                return false;
            }
        }

        let owner_player_id = self.player_owner_for_event(picker_owner, team);
        let has_supply_lines = owner_player_id
            .and_then(|player_id| self.roster.players.get(&player_id))
            .is_some_and(|player| player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));

        // C++ ShroudCrateCollide residual path.
        if entry.is_shroud_crate {
            let _ = self.execute_shroud_crate_behavior(picker_id);
            if !self
                .economy.income.host_money_crates
                .record_pickup(crate_id, 1, 0, is_structure)
            {
                return false;
            }
            let pos = self
                .host_object(crate_id)
                .map(|o| o.get_position())
                .or_else(|| self.host_object(picker_id).map(|o| o.get_position()))
                .unwrap_or(glam::Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new("CrateShroud")
                    .with_object(picker_id)
                    .with_position(pos)
                    .with_priority(110),
            );
            let _ = self.destroy_object_with_effects(crate_id, effects);
            return true;
        }
        // C++ HealCrateCollide residual path.
        if entry.is_heal_crate {
            let _ = self.execute_heal_crate_behavior(picker_id);
            if !self
                .economy.income.host_money_crates
                .record_pickup(crate_id, 1, 0, is_structure)
            {
                return false;
            }
            let pos = self
                .host_object(crate_id)
                .map(|o| o.get_position())
                .or_else(|| self.host_object(picker_id).map(|o| o.get_position()))
                .unwrap_or(glam::Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new("CrateHeal")
                    .with_object(picker_id)
                    .with_position(pos)
                    .with_priority(110),
            );
            let _ = self.destroy_object_with_effects(crate_id, effects);
            return true;
        }
        // C++ UnitCrateCollide residual path.
        // UnitCrateCollide.cpp:35-40 returns FALSE on missing ThingTemplate so
        // CrateCollide::onCollide leaves the crate intact (count == 0 with a
        // valid template still returns TRUE and consumes the crate).
        if entry.is_unit_crate {
            let Some(_spawned) = self.execute_unit_crate_behavior_with_effects(
                picker_id,
                &entry.unit_crate_type,
                entry.unit_crate_count,
                effects,
            ) else {
                return false;
            };
            if !self
                .economy.income.host_money_crates
                .record_pickup(crate_id, 1, 0, is_structure)
            {
                return false;
            }
            let pos = self
                .host_object(crate_id)
                .map(|o| o.get_position())
                .or_else(|| self.host_object(picker_id).map(|o| o.get_position()))
                .unwrap_or(glam::Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new("CrateFreeUnit")
                    .with_object(picker_id)
                    .with_position(pos)
                    .with_priority(110),
            );
            let _ = self.destroy_object_with_effects(crate_id, effects);
            return true;
        }
        // C++ VeterancyCrateCollide residual path.
        if entry.is_veterancy {
            // C++ onCollide: isValidToExecute false leaves the crate.
            if !self.veterancy_crate_is_valid_to_execute(picker_id, entry.veterancy_levels) {
                return false;
            }
            // C++ executeCrateBehavior: crate AI goal must be the picker.
            if !self.veterancy_crate_ai_goal_matches(crate_id, picker_id) {
                return false;
            }
            let _ = self.execute_veterancy_crate_behavior(
                crate_id,
                picker_id,
                entry.veterancy_effect_range,
                entry.veterancy_levels,
            );

            if !self
                .economy.income.host_money_crates
                .record_pickup(crate_id, 1, 0, is_structure)
            {
                return false;
            }
            let pos = self
                .host_object(crate_id)
                .map(|o| o.get_position())
                .or_else(|| self.host_object(picker_id).map(|o| o.get_position()))
                .unwrap_or(glam::Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new("CratePromote")
                    .with_object(picker_id)
                    .with_position(pos)
                    .with_priority(110),
            );
            let _ = self.destroy_object_with_effects(crate_id, effects);
            return true;
        }
        // C++ SalvageCrateCollide / MoneyCrateCollide residual path.
        let (amount, boost, salvage_kind) = if entry.is_salvage {
            let (kind, money) =
                self.execute_salvage_crate_behavior(picker_id, entry.money_provided);
            (money, 0u32, Some(kind))
        } else {
            let (cash, extra) = HostMoneyCrateRegistry::cash_for_pickup(&entry, has_supply_lines);
            (cash, extra, None)
        };
        // Salvage may grant upgrade with 0 money — still consume crate.
        if amount == 0 && !entry.is_salvage {
            return false;
        }
        if !self
            .economy.income.host_money_crates
            .record_pickup(crate_id, amount.max(1), boost, is_structure)
        {
            return false;
        }
        if amount > 0 {
            if let Some(player_id) = owner_player_id {
                if let Some((player, economy_events)) =
                    self.player_and_economy_events_mut(player_id)
                {
                    player.credit_supplies(amount, economy_events);
                    // C++ ScoreKeeper::addMoneyEarned — crate cash is earned.
                    player.add_money_earned(amount);
                }
            }
        }
        if boost > 0 {
            #[cfg(test)] {
            self.observations.support.supply_lines_bonus_cash_total =
                self.observations.support.supply_lines_bonus_cash_total.saturating_add(boost);
            }
        }
        let pos = self
            .host_object(crate_id)
            .map(|o| o.get_position())
            .or_else(|| self.host_object(picker_id).map(|o| o.get_position()))
            .unwrap_or(Vec3::ZERO);
        // C++ SalvageCrateCollide::doMoney emits GUI:AddCash in player color.
        // C++ MoneyCrateCollide never addFloatingText (audio + optional INI anim).
        let salvage_upgrade = matches!(salvage_kind, Some("armor" | "weapon"));
        let salvage_money = matches!(salvage_kind, Some("money"));
        let money_crate = salvage_kind.is_none();
        if money_crate {
            // ExecuteAnimation MoneyPickUp (INI-authored money crates).
            let anim =
                HostMoneyCrateRegistry::money_pickup_anim(crate_id, picker_id, pos, self.timing.frame);
            self.admit_money_pickup_animation(anim);
        }
        if salvage_money && amount > 0 {
            let player_color = owner_player_id
                .and_then(|player_id| self.roster.players.get(&player_id))
                .map(|player| player.color_rgb)
                .unwrap_or((200, 200, 200));
            let floating = HostMoneyCrateRegistry::salvage_money_floating_text(
                crate_id,
                picker_id,
                pos,
                amount,
                self.timing.frame,
                player_color,
            );
            self.economy.income.host_money_crates.record_money_floating_text(floating);
        }
        let money_feedback = money_crate || salvage_money;

        let audio_name = if salvage_upgrade {
            "CrateSalvage"
        } else if money_feedback {
            MONEY_CRATE_PICKUP_AUDIO
        } else {
            // Level: C++ promotion audio is owned by gainExpForLevel.
            ""
        };
        if !audio_name.is_empty() {
            self.queue_audio_event(
                AudioEventRequest::new(audio_name)
                    .with_object(picker_id)
                    .with_position(pos)
                    .with_priority(110),
            );
        }
        let _ = self.destroy_object_with_effects(crate_id, effects);
        log::info!(
            "Host MoneyCrateCollide residual: crate {:?} → picker {:?} team={:?} amount={} building={}",
            crate_id,
            picker_id,
            team,
            amount,
            is_structure
        );
        true
    }

    pub(crate) fn update_money_crate_collides_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let mut crate_ids = self.economy.income.host_money_crates.ids();
        if crate_ids.is_empty() {
            return;
        }
        crate_ids.sort_by_key(|id| id.0);

        for crate_id in crate_ids {
            let Some(crate_obj) = self.host_object(crate_id) else {
                self.economy.income.host_money_crates.forget(crate_id);
                continue;
            };
            if crate_obj.authored_crate_collides().is_some() {
                // The native Collide module handles actual partition contacts.
                continue;
            }
            if !crate_obj.is_alive() {
                self.economy.income.host_money_crates.forget(crate_id);
                continue;
            }

            if self.logistics.field_operations.air_drops.guards(crate_id)
                || self
                    .economy.income.host_money_crates
                    .get(crate_id)
                    .is_some_and(|entry| entry.building_pickup_residual_paid)
            {
                continue;
            }

            // An empty cell is a valid result. Scanning the entire roster per
            // abandoned crate made untouched salvage the most expensive case.
            let partition = &self.partition_manager;
            let candidates = if partition.object_cell_bounds(crate_id.0).is_none()
                || partition.is_pending_cell_update(crate_id.0)
                || partition.registered_count() != self.objects.registered_len()
            {
                // New or moving crate. Include uncommitted footprints.
                self.impact_candidates(
                    crate_obj.get_position(),
                    crate_obj.geometry_info().bounding_circle_radius() + 0.02,
                )
            } else {
                // Settled crate. Preserve partition contact order.
                partition
                    .neighbor_ids_in_coi_order(crate_id.0)
                    .into_iter()
                    .map(ObjectId)
                    .collect()
            };

            for picker_id in candidates {
                if self.try_crate_contact_with_effects(crate_id, picker_id, effects) {
                    break;
                }
            }
        }
    }

    #[cfg(test)]
    /// AmericaCrateParachute residual: freefall → OpenDist open → sink to ground.
    ///
    /// Applied to residual money crates that spawned from DeliverPayload cargo
    /// (PutInContainer AmericaCrateParachute). Fail-closed: not full container
    /// Object / W3D bone / CrateParachuteLocomotor force matrix.
    pub(crate) fn tick_crate_parachute(&mut self, crate_id: ObjectId) {
        self.tick_crate_parachute_with_effects(crate_id, &mut Default::default());
    }

    pub(crate) fn tick_crate_parachute_with_effects(
        &mut self,
        crate_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_deliver_payload::{
            CRATE_PARACHUTE_LAND_AUDIO, CRATE_PARACHUTE_OPEN_AUDIO, should_open_crate_parachute,
            tick_crate_parachute_height,
        };

        // Only residual money crates use this path (pilot path is separate).
        if !self.economy.income.host_money_crates.contains(crate_id) {
            return;
        }
        let (pos, chute_open, start_h, pitch, roll, landing_override) =
            match self.objects.get(&crate_id) {
                Some(obj) if obj.is_alive() && obj.is_parachuting() => (
                    obj.get_position(),
                    obj.is_parachute_open(),
                    obj.status.parachute().start_height,
                    obj.parachute_pitch(),
                    obj.parachute_roll(),
                    obj.parachute_landing_override(),
                ),
                _ => return,
            };
        let just_opened = !chute_open && should_open_crate_parachute(start_h, pos.y);
        let open = chute_open || just_opened;
        let mut next = pos;
        let mut did_override_step = false;
        if open && let Some(target) = landing_override {
            use crate::game_logic::host_usa_pilot::{
                PARACHUTE_LANDING_OVERRIDE_SPEED, step_parachute_landing_override,
            };
            (next.x, next.z, did_override_step) = step_parachute_landing_override(
                pos.x,
                pos.z,
                target.x,
                target.z,
                PARACHUTE_LANDING_OVERRIDE_SPEED,
            );
        }
        // Sample at the proposed landing point, including the last steering
        // step. On a slope the previous position may be below the new floor.
        let ground = self.terrain_height_at(next).unwrap_or(0.);
        let (new_y, landed) = tick_crate_parachute_height(pos.y, ground, open);
        next.y = new_y;
        if just_opened && let Some(obj) = self.objects.get_mut(&crate_id) {
            obj.open_eject_parachute();
        }
        if !self.set_owned_object_position_with_effects(crate_id, next, self.timing.frame, effects) {
            return;
        }
        if landed && let Some(obj) = self.objects.get_mut(&crate_id) {
            obj.clear_eject_parachuting();
        }
        if did_override_step {
            self.special_ops.unit_abilities.usa_pilot.record_landing_override_step();
            self.economy.income.host_deliver_payloads.record_parachute_directly_step();
        }
        if just_opened {
            self.economy.income.host_deliver_payloads.record_crate_parachute_open();
            self.queue_audio_event(
                AudioEventRequest::new(CRATE_PARACHUTE_OPEN_AUDIO)
                    .with_position(next)
                    .with_priority(145),
            );
        }
        // AmericaCrateParachute bone attach residual presentation (open chute).
        if open && !landed {
            let _attach = self.economy.income.host_deliver_payloads.build_crate_parachute_attach(
                (next.x, next.y, next.z),
                pitch,
                roll,
                true,
            );
        }
        if landed {
            self.economy.income.host_deliver_payloads.record_crate_parachute_land();
            self.queue_audio_event(
                AudioEventRequest::new(CRATE_PARACHUTE_LAND_AUDIO)
                    .with_position(next)
                    .with_priority(140),
            );
        }
    }

    #[cfg(test)]
    /// CommandCenter / RadarVan radar-online (C++ Player::hasRadar).
    ///
    /// Retail: America CC GrantUpgradeCreate Upgrade_AmericaRadar + RadarUpgrade;
    /// China CC RadarUpgrade TriggeredBy Upgrade_ChinaRadar (researched);
    /// GLA RadarVan GrantUpgradeCreate Upgrade_GLARadar + RadarUpgrade DisableProof.
    pub(crate) fn update_player_radar(&mut self) {
        self.update_player_radar_with_effects(&mut Default::default())
    }

    pub(crate) fn update_player_radar_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let has_providers = !self.special_ops.recon.host_radar.providers.is_empty();
        let mut radar_work_ids: Vec<ObjectId> = Vec::new();
        for (&id, object) in self.objects.registered() {
            let has_radar_work = !object.armament.upgrades.applied_modules.pending_radar_disabled_edges.is_empty()
                || object
                    .thing()
                    .template
                    .vision.radar_upgrade_rules
                    .as_ref()
                    .is_some_and(|rules| {
                        !rules.is_empty()
                            || !object.armament.upgrades.applied_modules.radar_upgrade_executed.is_empty()
                            || !object.armament.upgrades.applied_modules.radar_upgrade_contributors.is_empty()
                    })
                || (has_providers && self.special_ops.recon.host_radar.providers.contains_key(&id));
            if has_radar_work {
                radar_work_ids.push(id);
            }
        }
        self.update_player_radar_for_ids_with_effects(&radar_work_ids, effects);
    }

    pub(in super::super) fn update_player_radar_for_ids_with_effects(
        &mut self,
        radar_work_ids: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        for &id in radar_work_ids {
            self.admit_host_radar_provider_with_effects(id, effects);
        }
        if !self.special_ops.recon.host_radar.providers.is_empty() {
            let mut removed: Vec<ObjectId> = Vec::new();
            for &id in self.special_ops.recon.host_radar.providers.keys() {
                if !self.objects.contains_key(&id) {
                    removed.push(id);
                }
            }
            for id in removed {
                self.remove_host_radar_provider(id);
            }
        }
        // The Player power callbacks own radar restriction for a sabotaged
        // grid. At deadline equality the Energy getter can recover while
        // Player::update still owes its expiry callback.
        let mut stack_player_ids = [0u32; 16];
        let mut stack_len = 0usize;
        let mut overflow_player_ids: Vec<u32> = Vec::new();
        for (&id, player) in &self.roster.players {
            if player.power_sabotaged_till_frame == 0 {
                if stack_len < stack_player_ids.len() {
                    stack_player_ids[stack_len] = id;
                    stack_len += 1;
                } else {
                    overflow_player_ids.push(id);
                }
            }
        }
        for &id in stack_player_ids[..stack_len]
            .iter()
            .chain(overflow_player_ids.iter())
        {
            let Some(player) = self.roster.players.get_mut(&id) else {
                continue;
            };
            let had = player.has_radar();
            let brownout = !player.has_sufficient_energy_at(self.timing.frame);
            if brownout {
                player.disable_radar();
            } else {
                player.enable_radar();
            }
            let count = player.radar_count.max(0) as u32;
            let has = player.has_radar();
            self.record_host_radar_transition(id, count, had, has);
        }
    }

    /// C++ VeterancyCrateCollide::isValidToExecute for the collider.
    /// Heroic / untrainable / levels<=0 / airborne leave the crate on the ground.
    fn veterancy_crate_is_valid_to_execute(&self, picker_id: ObjectId, levels: u8) -> bool {
        let Some(picker) = self.objects.get(&picker_id) else {
            return false;
        };
        if !picker.is_alive() || picker.status.destroyed {
            return false;
        }
        if levels == 0 {
            return false;
        }
        // C++ VeterancyCrateCollide.cpp:59-62 — flying / jumping pickers skip.
        if picker.is_significantly_above_terrain() {
            return false;
        }
        if !picker.is_trainable() {
            return false;
        }
        crate::game_logic::host_usa_pilot::vehicle_can_gain_exp_for_levels(
            picker.veterancy.experience.level,
            levels,
        )
    }

    /// Use this producer's own power at its update boundary. An earlier
    /// synchronous upgrade can change Energy within the same frame.
    pub(in super::super) fn production_power_factor_for_player(&self, id: u32) -> f32 {
        let Some(player) = self.roster.players.get(&id) else {
            return 1.0;
        };
        let rules = self.production_energy_rules();
        generals_sim::production::build_cost::production_energy_rate(
            player.energy_supply_ratio_at(self.timing.frame),
            rules.penalty,
            rules.min_speed,
            rules.max_speed,
        )
    }

    #[cfg(test)]
    /// C++ GarrisonContain::onBodyDamageStateChange: BODY_REALLYDAMAGED edge
    /// ejects occupants unless KINDOF_GARRISONABLE_UNTIL_DESTROYED.
    pub(in super::super) fn check_building_damage_states(&mut self, object_ids: &[ObjectId]) -> generals_sim::GameLogicResult<()> {
        self.check_building_damage_states_with_effects(
            object_ids,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn check_building_damage_states_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Collect garrison buildings that need evacuation (borrow-safe).
        let mut evacuate_ids: Vec<(ObjectId, Vec<ObjectId>)> = Vec::new();

        for &obj_id in object_ids {
            let Some(obj) = self.objects.get(&obj_id) else {
                continue;
            };
            if !obj.is_alive() || !obj.is_constructed() || !obj.is_garrison_contain() {
                continue;
            }
            if obj.is_kind_of(KindOf::GarrisonableUntilDestroyed) {
                continue;
            }
            if obj.active_body_ledger.body_damage_state
                != generals_sim::object::BodyDamageType::ReallyDamaged
            {
                continue;
            }
            let occupants = obj.contained_units();
            if occupants.is_empty() {
                continue;
            }
            evacuate_ids.push((obj_id, occupants));
        }

        // C++ orderAllPassengersToExit enters AI_EXIT; physical removal and
        // residual accounting occur after each passenger's door checks pass.
        for (cid, _) in evacuate_ids {
            self.evacuate_container_now_with_effects(cid, false, presentation_effects)?;
        }
        Ok(())
    }

    pub(in super::super) fn update_power_disabled_state(&mut self) {
        self.update_power_disabled_state_with_powered_hint(None);
    }

    pub(in super::super) fn update_power_disabled_state_with_powered_hint(
        &mut self,
        powered_hint: Option<(u32, bool)>,
    ) {
        // The compatibility grid refresh serves ordinary power. A sabotage
        // timer has explicit contact and Player::update callbacks, plus the
        // synchronous callbacks from any actual nonzero energy adjustment.
        let mut players_stack = [0u32; 16];
        let mut players_heap = Vec::new();
        let mut n = 0usize;
        let use_stack = self.roster.players.len() <= players_stack.len();
        for (&id, player) in &self.roster.players {
            if player.power_sabotaged_till_frame == 0 {
                if use_stack {
                    players_stack[n] = id;
                    n += 1;
                } else {
                    players_heap.push(id);
                }
            }
        }
        let players: &[u32] = if use_stack {
            players_stack[..n].sort_unstable();
            &players_stack[..n]
        } else {
            players_heap.sort_unstable();
            &players_heap
        };
        let mut brownout_mask = 0u32;
        for &id in players {
            if id < 32 && !self.roster.players[&id].has_sufficient_energy_at(self.timing.frame) {
                brownout_mask |= 1u32 << id;
            }
        }
        // Single pass over the object roster to determine which players have
        // any `KindOf::Powered` member needing brownout admission, instead of
        // scanning all objects once per player.
        let (needs_member_mask, any_high_owner) = if let Some(hint) = powered_hint {
            hint
        } else {
            let mut needs_member_mask = 0u32;
            let mut any_high_owner = false;
            for object in self.objects.registered_values() {
                if !object.is_kind_of(KindOf::Powered) {
                    continue;
                }
                let Some(owner) = object.owner_player_id else {
                    continue;
                };
                if owner >= 32 {
                    any_high_owner = true;
                    continue;
                }
                let bit = 1u32 << owner;
                if (brownout_mask & bit) != 0
                    || object.status.disabled.underpowered
                    || object.underpowered_disable_deadline() != 0
                {
                    needs_member_mask |= bit;
                }
            }
            (needs_member_mask, any_high_owner)
        };
        for &id in players {
            let brownout = if id < 32 {
                (brownout_mask & (1u32 << id)) != 0
            } else {
                !self.roster.players[&id].has_sufficient_energy_at(self.timing.frame)
            };
            let needs_members = if id < 32 {
                (needs_member_mask & (1u32 << id)) != 0
            } else {
                any_high_owner
            };
            self.admit_player_energy_brownout_with_member_hint(id, brownout, Some(needs_members));
        }
        // C++ Eva::shouldPlayLowPower (local energy insufficient).
        self.update_eva_low_power();
    }

    pub(in super::super) fn check_bridge_disabled_statuses(&self) {
        // Dual-world OBJECT_REGISTRY status peel retired — host owns disabled state.
        let _ = self;
    }
}
