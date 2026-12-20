//! Host objects `impl GameLogic` — `crates_radar_power`.
//! crates, parachute, radar, power. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    pub(crate) fn presentation_crate_flags(&self, object: &Object) -> (bool, bool) {
        let legacy = self.host_money_crates.get(object.id);
        let is_salvage = object
            .authored_crate_collides()
            .is_some_and(|collides| collides.iter().any(|collide| collide.is_salvage()))
            || (object.get_template().receiving_client_template.is_none()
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
    /// AmericaCrateParachute fall-physics residual (elevated spawn → OpenDist open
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
        use crate::game_logic::host_supply_drop_zone::{
            SUPPLY_DROP_ZONE_DROP_CASH, drop_cash_amount,
        };
        use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;

        self.host_deliver_payloads.clear_frame_events();
        // C++ death interaction: the payload is inside (or visibly racked on)
        // the delivery aircraft until its individual drop tick. If that aircraft
        // dies before or mid-delivery, undropped payload dies with it; already
        // exited objects remain live world objects. Completed missions are only
        // history here, so later loss of the egressing transport cannot revoke
        // an already-delivered payload. DeliverPayloadAIUpdate.cpp:671-814 and
        // CleanUpState destruction semantics.
        let dead_transport_missions: Vec<u32> = self
            .host_deliver_payloads
            .missions_snapshot()
            .into_iter()
            .filter(|mission| {
                matches!(
                    mission.phase,
                    crate::game_logic::host_deliver_payload::HostDeliverPayloadPhase::Queued
                        | crate::game_logic::host_deliver_payload::HostDeliverPayloadPhase::Dropping
                )
            })
            .filter_map(|mission| {
                let transport_id = mission.transport_object_id?;
                let transport_dead = self
                    .objects
                    .get(&transport_id)
                    .map(|object| !object.is_alive() || object.status.destroyed)
                    .unwrap_or(true);
                transport_dead.then_some(mission.id)
            })
            .collect();
        for mission_id in dead_transport_missions {
            self.host_deliver_payloads.cancel_mission(mission_id);
        }
        // CreateAtEdge cargo-plane flight residual presentation (approach band /
        // door open). Fail-closed: not full aircraft Object / locomotor.
        self.host_deliver_payloads.tick_cargo_flights();
        // Sync OCLSpecialPower transport objects to cargo-flight residual positions.
        let flight_sync: Vec<(ObjectId, Vec3, f32)> = self
            .host_deliver_payloads
            .missions_snapshot()
            .into_iter()
            .filter_map(|m| {
                let tid = m.transport_object_id?;
                let flight = self.host_deliver_payloads.cargo_flight(m.id)?;
                let yaw = flight.dir_z.atan2(flight.dir_x);
                Some((tid, flight.current_pos, yaw))
            })
            .collect();
        for (tid, pos, yaw) in flight_sync {
            if !self.set_owned_object_position_with_effects(tid, pos, self.frame, effects) {
                continue;
            }
            if let Some(o) = self.objects.get_mut(&tid) {
                o.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            }
        }
        // AmericaParadrop cargo bookkeeping is completed from update_paradrops
        // (infantry spawn ownership). Only spawn-capable kinds resolve here.
        let item_plans: Vec<_> = self
            .host_deliver_payloads
            .plan_due_item_spawns(self.frame)
            .into_iter()
            .filter(|p| p.kind.spawns_payload_objects())
            .collect();

        for plan in item_plans {
            if !self.templates.contains_key(&plan.payload_template) {
                self.ensure_residual_supply_drop_crate_template();
            }
            let template_name = if self.templates.contains_key(&plan.payload_template) {
                plan.payload_template.clone()
            } else {
                SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string()
            };

            let authored_money_crate = plan.is_final_item
                && self.templates.get(&template_name).is_some_and(|template| {
                    template
                        .receiving_client_template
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
                    // OCL bomb/missile residual: course-home to target; no crate parachute.
                    if let Some(obj) = self.objects.get_mut(&id) {
                        if let Some(m) = self.host_deliver_payloads.get(plan.mission_id) {
                            let _ = obj.set_smart_bomb_target(m.target_position);
                            if let Some(tid) = m.transport_object_id {
                                obj.producer_id = Some(tid);
                            }
                        }
                        // C++ CreateObjectDie + HeightDie on fuel-air / daisy payloads.
                        obj.ensure_create_object_die();
                        obj.ensure_height_die(self.frame);
                    }
                    self.ocl_special_power_reg.record_payload_spawn();
                } else {
                // Residual MoneyCrateCollide registration.
                if plan.kind
                    == crate::game_logic::host_deliver_payload::HostDeliverPayloadKind::SuperweaponCrateDrop
                {
                    self.host_money_crates.register(
                        id,
                        crate::game_logic::host_money_crate::SUPERWEAPON_CRATE_DROP_MONEY,
                        false,
                        0,
                    );
                } else {
                    self.host_money_crates.register_supply_drop_crate(id);
                }
                if let Some(name) = self.objects.get(&id).map(|o| o.template_name.clone()) {
                    let gates = crate::game_logic::host_money_crate::crate_collision_gates(&name);
                    self.host_money_crates.apply_crate_collide_gates(id, gates);
                }
                // AmericaCrateParachute residual: freefall → OpenDist → open → land.
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.apply_crate_parachuting();
                }
                // C++ DeliverPayloadAIUpdate: m_isParachuteDirectly →
                // contain->setOverrideDestination(ai->getTargetPos()).
                if crate::game_logic::host_deliver_payload::SUPPLY_DROP_PARACHUTE_DIRECTLY {
                    if self.set_parachute_override_destination(id, plan.target_position) {
                        self.host_deliver_payloads
                            .record_parachute_directly_override();
                    }
                }
                } // else crate path
            }
            self.host_deliver_payloads
                .record_item_spawned(plan.mission_id, spawned_id);

            // Drop audio / particle on first item of the mission.
            if plan.item_index == 0 {
                self.queue_audio_event(
                    AudioEventRequest::new(plan.kind.drop_audio())
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(130),
                );
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    plan.target_position,
                    self.frame,
                    Some(plan.source_object),
                    None,
                );
            }

            // BuildingPickup residual bulk cash when final item lands
            // (zone path; crates remain for unit MoneyCrateCollide residual
            // only if not marked paid — mark paid after bulk to avoid double).
            if plan.is_final_item
                && plan.kind.credits_building_pickup_cash()
                && !authored_money_crate
            {
                let owner_player_id =
                    self.player_owner_for_event(plan.source_owner_player_id, plan.source_team);
                let has_supply_lines = owner_player_id
                    .and_then(|player_id| self.players.get(&player_id))
                    .is_some_and(|player| {
                        player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
                    });
                let amount = drop_cash_amount(has_supply_lines);
                let boost = amount.saturating_sub(SUPPLY_DROP_ZONE_DROP_CASH);
                self.supply_drop_zones.record_payload_cash(amount, boost);
                if let Some(player_id) = owner_player_id {
                    if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.credit_supplies(amount, economy_events);
                    }
                }
                if boost > 0 {
                    #[cfg(test)] {
                    self.supply_lines_bonus_cash_total =
                        self.supply_lines_bonus_cash_total.saturating_add(boost);
                    }
                }
                self.host_deliver_payloads
                    .record_cash_credited(plan.mission_id, amount);

                // Prevent unit MoneyCrateCollide double-credit after zone bulk cash.
                if let Some(mission) = self.host_deliver_payloads.get(plan.mission_id) {
                    let ids: Vec<ObjectId> = mission.spawned_payload_ids.clone();
                    self.host_money_crates
                        .mark_building_pickup_residual_paid(&ids);
                }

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
    pub(crate) fn try_residual_crate_contact_with_effects(
        &mut self,
        crate_id: ObjectId,
        picker_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_deliver_payload::crate_is_above_terrain;
        use crate::game_logic::host_money_crate::{HostMoneyCrateRegistry, MONEY_CRATE_PICKUP_AUDIO};
        use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;

        if crate_id == picker_id {
            return false;
        }
        let Some(entry) = self.host_money_crates.get(crate_id).cloned() else {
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
                self.host_money_crates.forget(crate_id);
                return false;
            };
            if crate_obj.authored_crate_collides().is_some() {
                return false;
            }
            if !crate_obj.is_alive() || crate_obj.status.destroyed || crate_obj.status.no_collisions
            {
                if !crate_obj.is_alive() {
                    self.host_money_crates.forget(crate_id);
                }
                return false;
            }
            let Some(picker_obj) = self.objects.get(&picker_id) else {
                return false;
            };
            if !picker_obj.is_alive()
                || picker_obj.status.destroyed
                || picker_obj.status.no_collisions
            {
                return false;
            }

            let crate_pos = crate_obj.get_position();
            let picker_pos = picker_obj.get_position();
            let above = crate_obj.is_parachuting() || crate_is_above_terrain(crate_pos.y, 0.0);
            let template = crate_obj.template_name.as_str();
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
                || picker_obj.object_type == ObjectType::Building;
            let constructed =
                picker_obj.is_constructed() && !picker_obj.status.under_construction;
            let is_salvager = picker_obj.is_kind_of(KindOf::Salvager)
                || picker_obj.is_kind_of(KindOf::WeaponSalvager)
                || picker_obj.is_kind_of(KindOf::ArmorSalvager);
            let is_mine = picker_obj.is_kind_of(KindOf::Mine)
                || picker_obj.is_kind_of(KindOf::DemoTrap)
                || picker_obj.mine_data.is_some();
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
                .and_then(|pid| self.players.get(&pid))
                .is_some_and(|player| player.team == Team::Neutral);
        if picker_is_neutral {
            return false;
        }

        if !geom_overlaps {
            // Preserve airborne-unit rejection telemetry when a unit stands
            // beneath a descending crate.
            if above_terrain && !is_structure && horiz_overlaps {
                self.host_money_crates.record_above_terrain_unit_reject();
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
                .and_then(|pid| self.players.get(&pid))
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
            self.host_money_crates.record_forbidden_kindof_reject();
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
                self.host_money_crates.record_above_terrain_unit_reject();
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
            .and_then(|player_id| self.players.get(&player_id))
            .is_some_and(|player| player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));

        // C++ ShroudCrateCollide residual path.
        if entry.is_shroud_crate {
            let _ = self.execute_shroud_crate_behavior(picker_id);
            if !self
                .host_money_crates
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
                .host_money_crates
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
                .host_money_crates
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
                .host_money_crates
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
            .host_money_crates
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
            self.supply_lines_bonus_cash_total =
                self.supply_lines_bonus_cash_total.saturating_add(boost);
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
            // ExecuteAnimation MoneyPickUp residual (INI-authored money crates).
            let anim =
                HostMoneyCrateRegistry::money_pickup_anim(crate_id, picker_id, pos, self.frame);
            self.admit_money_pickup_animation(anim);
        }
        if salvage_money && amount > 0 {
            let player_color = owner_player_id
                .and_then(|player_id| self.players.get(&player_id))
                .map(|player| player.color_rgb)
                .unwrap_or((200, 200, 200));
            let floating = HostMoneyCrateRegistry::salvage_money_floating_text(
                crate_id,
                picker_id,
                pos,
                amount,
                self.frame,
                player_color,
            );
            self.host_money_crates.record_money_floating_text(floating);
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
        let mut crate_ids = self.host_money_crates.ids();
        if crate_ids.is_empty() {
            return;
        }
        crate_ids.sort_by_key(|id| id.0);

        for crate_id in crate_ids {
            let Some(crate_obj) = self.host_object(crate_id) else {
                self.host_money_crates.forget(crate_id);
                continue;
            };
            if crate_obj.authored_crate_collides().is_some() {
                // The native Collide module handles actual partition contacts.
                continue;
            }
            if !crate_obj.is_alive() {
                self.host_money_crates.forget(crate_id);
                continue;
            }

            // C++ CrateCollide::onCollide is driven by partition contacts in
            // contact order (not nearest-target distance). Walk COI neighbors
            // first; only fall back to unpartitioned registered objects when a
            // synthetic test bypassed partition registration.
            let mut candidates: Vec<ObjectId> = self
                .partition_manager
                .neighbor_ids_in_coi_order(crate_id.0)
                .into_iter()
                .map(ObjectId)
                .collect();
            if candidates.is_empty() {
                candidates = self
                    .objects
                    .registered()
                    .filter(|(id, obj)| **id != crate_id && obj.is_alive())
                    .map(|(id, _)| *id)
                    .collect();
            } else {
                let seen: std::collections::HashSet<u32> =
                    candidates.iter().map(|id| id.0).collect();
                for (id, obj) in self.objects.registered() {
                    if *id != crate_id
                        && obj.is_alive()
                        && !seen.contains(&id.0)
                        && !self.partition_manager.is_registered(id.0)
                    {
                        candidates.push(*id);
                    }
                }
            }

            for picker_id in candidates {
                if self.try_residual_crate_contact_with_effects(crate_id, picker_id, effects) {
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
    pub(crate) fn tick_crate_parachute_residual(&mut self, crate_id: ObjectId) {
        self.tick_crate_parachute_residual_with_effects(crate_id, &mut Default::default());
    }

    pub(crate) fn tick_crate_parachute_residual_with_effects(
        &mut self,
        crate_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_deliver_payload::{
            CRATE_PARACHUTE_LAND_AUDIO, CRATE_PARACHUTE_OPEN_AUDIO, should_open_crate_parachute,
            tick_crate_parachute_height,
        };

        // Only residual money crates use this path (pilot path is separate).
        if !self.host_money_crates.contains(crate_id) {
            return;
        }
        let (pos, chute_open, start_h, pitch, roll, landing_override) =
            match self.objects.get(&crate_id) {
                Some(obj) if obj.is_alive() && obj.is_parachuting() => (
                    obj.get_position(),
                    obj.is_parachute_open(),
                    obj.status.parachute_start_height,
                    obj.parachute_pitch(),
                    obj.parachute_roll(),
                    obj.parachute_landing_override(),
                ),
                _ => return,
            };
        let ground = 0.0_f32;
        let mut just_opened = false;
        let mut open = chute_open;
        if !open && should_open_crate_parachute(start_h, pos.y) {
            open = true;
            just_opened = true;
        }
        let (new_y, landed) = tick_crate_parachute_height(pos.y, ground, open);
        // ParachuteDirectly residual: open chute steers XZ to DeliverPayload target.
        let mut nx = pos.x;
        let mut nz = pos.z;
        let mut did_override_step = false;
        if open && !landed {
            if let Some(target) = landing_override {
                use crate::game_logic::host_usa_pilot::{
                    PARACHUTE_LANDING_OVERRIDE_SPEED, step_parachute_landing_override,
                };
                let (sx, sz, moved) = step_parachute_landing_override(
                    pos.x,
                    pos.z,
                    target.x,
                    target.z,
                    PARACHUTE_LANDING_OVERRIDE_SPEED,
                );
                if moved {
                    nx = sx;
                    nz = sz;
                    did_override_step = true;
                }
            }
        }
        if let Some(obj) = self.objects.get_mut(&crate_id) {
            if just_opened {
                obj.open_eject_parachute();
            }
            let mut p = obj.get_position();
            p.x = nx;
            p.z = nz;
            p.y = new_y;
            let _ = obj;
            if self.set_owned_object_position_with_effects(crate_id, p, self.frame, effects) {
                if landed {
                    if let Some(obj) = self.objects.get_mut(&crate_id) {
                        obj.clear_eject_parachuting();
                    }
                }
            }
        }
        if did_override_step {
            self.usa_pilot.record_landing_override_step();
            self.host_deliver_payloads.record_parachute_directly_step();
        }
        if just_opened {
            self.host_deliver_payloads.record_crate_parachute_open();
            self.queue_audio_event(
                AudioEventRequest::new(CRATE_PARACHUTE_OPEN_AUDIO)
                    .with_position(Vec3::new(pos.x, new_y, pos.z))
                    .with_priority(145),
            );
        }
        // AmericaCrateParachute bone attach residual presentation (open chute).
        if open && !landed {
            let _attach = self.host_deliver_payloads.build_crate_parachute_attach(
                (pos.x, new_y, pos.z),
                pitch,
                roll,
                true,
            );
        }
        if landed {
            self.host_deliver_payloads.record_crate_parachute_land();
            self.queue_audio_event(
                AudioEventRequest::new(CRATE_PARACHUTE_LAND_AUDIO)
                    .with_position(Vec3::new(pos.x, ground, pos.z))
                    .with_priority(140),
            );
        }
    }

    #[cfg(test)]
    /// CommandCenter / RadarVan radar-online residual (C++ Player::hasRadar).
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
        let has_providers = !self.host_radar.providers.is_empty();
        let mut radar_work_ids: Vec<ObjectId> = Vec::new();
        for (&id, object) in self.objects.registered() {
            let has_radar_work = !object.pending_radar_disabled_edges.is_empty()
                || object
                    .thing()
                    .template
                    .radar_upgrade_rules
                    .as_ref()
                    .is_some_and(|rules| {
                        !rules.is_empty()
                            || !object.radar_upgrade_executed.is_empty()
                            || !object.radar_upgrade_contributors.is_empty()
                    })
                || (has_providers && self.host_radar.providers.contains_key(&id));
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
        if !self.host_radar.providers.is_empty() {
            let mut removed: Vec<ObjectId> = Vec::new();
            for &id in self.host_radar.providers.keys() {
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
        for (&id, player) in &self.players {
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
            let Some(player) = self.players.get_mut(&id) else {
                continue;
            };
            let had = player.has_radar();
            let brownout = !player.has_sufficient_energy_at(self.frame);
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
            picker.experience.level,
            levels,
        )
    }

    /// Use this producer's own power at its update boundary. An earlier
    /// synchronous upgrade can change Energy within the same frame.
    pub(in super::super) fn production_power_factor_for_player(&self, id: u32) -> f32 {
        let Some(player) = self.players.get(&id) else {
            return 1.0;
        };
        let rules = self.production_energy_rules();
        generals_sim::production::build_cost::production_energy_rate(
            player.energy_supply_ratio_at(self.frame),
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
            if obj.body_damage_state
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
        let use_stack = self.players.len() <= players_stack.len();
        for (&id, player) in &self.players {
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
            if id < 32 && !self.players[&id].has_sufficient_energy_at(self.frame) {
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
                    || object.status.disabled_underpowered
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
                !self.players[&id].has_sufficient_energy_at(self.frame)
            };
            let needs_members = if id < 32 {
                (needs_member_mask & (1u32 << id)) != 0
            } else {
                any_high_owner
            };
            self.admit_player_energy_brownout_with_member_hint(id, brownout, Some(needs_members));
        }
        // C++ Eva::shouldPlayLowPower residual (local energy insufficient).
        self.update_eva_low_power();
    }

    pub(in super::super) fn check_bridge_disabled_statuses(&self) {
        // Dual-world OBJECT_REGISTRY status peel retired — host owns disabled state.
        let _ = self;
    }
}
