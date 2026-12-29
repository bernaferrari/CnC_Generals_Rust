//! Combat Chinook counters, armed riders, listening outpost and troop crawler flows.
//! The per-frame Chinook flight controller lives in `chinook_controller`.

use generals_game_domain::math::PortableMath as _;
use super::*;

#[derive(Clone, Copy)]
pub(super) enum InfantryPayload {
    TankHunters,
    RedGuards,
}

impl InfantryPayload {
    fn passengers(self, world: &mut GameLogic) -> (&'static str, usize) {
        use crate::game_logic::{host_listening_outpost as outpost, host_troop_crawler as crawler};
        let templates = &mut world.definitions.templates;
        let (existing, fallback, health, cost, count) = match self {
            Self::TankHunters => (
                outpost::preferred_payload_template(
                    templates.contains_key(outpost::LISTENING_OUTPOST_PAYLOAD_TEMPLATE),
                    templates.contains_key(outpost::LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT),
                ),
                outpost::LISTENING_OUTPOST_PAYLOAD_TEMPLATE_ALT,
                70.0,
                110,
                outpost::LISTENING_OUTPOST_INITIAL_PAYLOAD_COUNT,
            ),
            Self::RedGuards => (
                crawler::resolve_payload_template_name(|name| templates.contains_key(name)),
                crawler::TROOP_CRAWLER_PAYLOAD_TEMPLATE_ALIAS,
                55.0,
                70,
                crawler::TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT,
            ),
        };
        if let Some(name) = existing {
            return (name, count);
        }

        let mut infantry = ThingTemplate::new(fallback);
        infantry
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Attackable)
            .set_health(health)
            .set_cost(cost, 0);
        match self {
            Self::TankHunters => {
                // ChinaInfantry.ini SET_NORMAL. The exit-door terrain check
                // requires a ground locomotor even with a synthetic template.
                infantry.set_locomotor_name(
                    crate::game_logic::locomotor_bootstrap::MISSILE_DEFENDER_LOCOMOTOR,
                );
            }
            Self::RedGuards => {
                infantry.set_primary_weapon_name(
                    crate::game_logic::weapon_bootstrap::REDGUARD_PRIMARY_WEAPON,
                );
            }
        }
        templates.insert(fallback.to_owned(), infantry);
        (fallback, count)
    }

    fn arm(self, unit: &mut Object) {
        let weapon = &mut unit.armament.weapon;
        match self {
            Self::TankHunters if weapon.as_ref().is_none_or(|w| w.damage < 1.0) => {
                *weapon =
                    Some(crate::game_logic::host_listening_outpost::tank_hunter_missile_weapon());
            }
            Self::RedGuards if weapon.is_none() => {
                *weapon = Some(Weapon {
                    damage: 15.0,
                    range: 100.0,
                    reload_time: 1.0,
                    last_fire_time: 0.0,
                    ..Weapon::default()
                });
            }
            _ => {}
        }
    }
}

impl GameLogic {
    #[cfg(test)]
    /// Residual Combat Chinook honesty: successful load count.
    pub fn combat_chinook_loads(&self) -> u32 {
        self.logistics.transports.combat_chinook.loads
    }

    #[cfg(test)]
    /// Residual Combat Chinook honesty: successful unload/evacuate count.
    pub fn combat_chinook_unloads(&self) -> u32 {
        self.logistics.transports.combat_chinook.unloads
    }

    #[cfg(test)]
    /// Residual Combat Chinook honesty: passenger fire-from-chinook shots.
    pub fn combat_chinook_passenger_fires(&self) -> u32 {
        self.logistics.transports.combat_chinook.passenger_fires
    }

    #[cfg(test)]
    /// Residual Combat Chinook honesty: armed-riders weapon-set upgrades.
    pub fn combat_chinook_weapon_set_upgrades(&self) -> u32 {
        self.logistics.transports.combat_chinook.weapon_set_upgrades
    }

    /// Record a residual Combat Chinook load (tests / host path).
    pub fn record_combat_chinook_load(&mut self) {
        self.logistics.transports.combat_chinook.record_load();
    }

    /// Record a residual Combat Chinook unload/evacuate (tests / host path).
    pub fn record_combat_chinook_unload(&mut self) {
        self.logistics.transports.combat_chinook.record_unload();
    }

    /// C++ TransportContain armed-riders weapon-set.
    /// When `armed_riders_upgrade_weapon_set` and any infantry rider has a non-contact
    /// damage weapon in any installed slot, set WEAPONSET_PLAYER_UPGRADE and bind the passenger
    /// dummy weapon. Clears the flag when no armed riders remain.
    /// Battle Bus binds BattleBusPassengerDummyWeapon; Combat Chinook and
    /// Listening Outpost bind ListeningOutpostUpgradedDummyWeapon.
    pub fn refresh_battle_bus_armed_riders_weapon_set(&mut self, container_id: ObjectId) {
        let Some(container) = self.objects.get(&container_id) else {
            return;
        };
        if !container.transit.passengers.armed_riders_upgrade_weapon_set {
            return;
        }
        let is_combat_chinook = container.is_combat_chinook_style_container();
        let is_listening_outpost = container.is_listening_outpost_style_container();
        let is_battle_bus = container.is_battle_bus_style_container();
        let occupant_ids = container.contained_unit_ids();
        let was_upgraded = container.test_weapon_condition(3);

        let any_armed = occupant_ids.iter().any(|id| {
            self.objects.get(id).is_some_and(|rider| {
                generals_sim::weapon::transport_rider_arms_weapon_set(
                    rider.is_kind_of(KindOf::Infantry),
                    |slot| {
                        let Some(weapon) = rider.armament.slot(slot) else {
                            return false;
                        };
                        rider.borrow_selected_native_weapon_rule(slot).map_or_else(
                            || !generals_sim::weapon::is_contact_weapon(weapon.range) && weapon.damage > 0.0,
                            |rule| !rule.is_contact_weapon() && rule.is_damage_weapon(),
                        )
                    },
                )
            })
        });

        let mut newly_upgraded = false;
        if let Some(container) = self.objects.get_mut(&container_id) {
            let receiving = container.thing().template.has_receiving_weapon_sets();
            container.set_weapon_condition_at_frame(3, any_armed, self.timing.frame);
            if any_armed && !receiving {
                // Bind residual dummy weapon when primary is empty or still a
                // passenger dummy (PLAYER_UPGRADE weapon set residual).
                let need_dummy = match container.armament.weapon.as_ref() {
                    None => true,
                    Some(w) => {
                        crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(w)
                            || w.damage < 0.01
                    }
                };
                if need_dummy {
                    // Combat Chinook + Listening Outpost share ListeningOutpost dummy.
                    let _ = container.replace_weapon_set_slot(
                        0,
                        Some(if is_combat_chinook || is_listening_outpost {
                            crate::game_logic::host_combat_chinook::listening_outpost_upgraded_dummy_weapon(
                            )
                        } else {
                            crate::game_logic::host_battle_bus::battle_bus_passenger_dummy_weapon()
                        }),
                    );
                }
            }
            if any_armed {
                newly_upgraded = !was_upgraded;
            } else if was_upgraded && !receiving {
                // Clear dummy primary when no armed riders remain.
                if container
                    .armament.weapon
                    .as_ref()
                    .map(|w| {
                        crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(w)
                            || w.damage < 0.01
                    })
                    .unwrap_or(false)
                {
                    let _ = container.replace_weapon_set_slot(0, None);
                }
            }
        }
        if newly_upgraded {
            if is_listening_outpost {
                self.logistics.transports.listening_outpost.record_weapon_set_upgrade();
            } else if is_combat_chinook {
                self.logistics.transports.combat_chinook.record_weapon_set_upgrade();
            } else if is_battle_bus {
                self.logistics.transports.battle_bus.record_weapon_set_upgrade();
            }
        }
    }

    #[cfg(test)]
    /// Residual Listening Outpost honesty: successful infantry load count.
    pub fn listening_outpost_loads(&self) -> u32 {
        self.logistics.transports.listening_outpost.loads
    }

    #[cfg(test)]
    /// Residual Listening Outpost honesty: successful unload/evacuate count.
    pub fn listening_outpost_unloads(&self) -> u32 {
        self.logistics.transports.listening_outpost.unloads
    }

    #[cfg(test)]
    /// Residual Listening Outpost honesty: armed-riders weapon-set upgrades.
    pub fn listening_outpost_weapon_set_upgrades(&self) -> u32 {
        self.logistics.transports.listening_outpost.weapon_set_upgrades
    }

    #[cfg(test)]
    /// Residual Listening Outpost honesty: InitialPayload TankHunter docks.
    pub fn listening_outpost_initial_payload_docks(&self) -> u32 {
        self.logistics.transports.listening_outpost.initial_payload_docks
    }

    /// Record a residual Listening Outpost load (tests / host path).
    pub fn record_listening_outpost_load(&mut self) {
        self.logistics.transports.listening_outpost.record_load();
    }

    /// Record a residual Listening Outpost unload/evacuate (tests / host path).
    pub fn record_listening_outpost_unload(&mut self) {
        self.logistics.transports.listening_outpost.record_unload();
    }

    #[cfg(test)]
    /// Residual Troop Crawler counter accessors.
    pub fn troop_crawler_loads(&self) -> u32 {
        self.logistics.transports.troop_crawler.loads
    }
    #[cfg(test)]
    pub fn troop_crawler_unloads(&self) -> u32 {
        self.logistics.transports.troop_crawler.unloads
    }
    #[cfg(test)]
    pub fn troop_crawler_assault_deploys(&self) -> u32 {
        self.logistics.transports.troop_crawler.assault_deploys
    }
    #[cfg(test)]
    pub fn troop_crawler_initial_payloads(&self) -> u32 {
        self.logistics.transports.troop_crawler.initial_payloads
    }
    pub fn record_troop_crawler_load(&mut self) {
        self.logistics.transports.troop_crawler.record_load();
    }
    pub fn record_troop_crawler_unload(&mut self) {
        self.logistics.transports.troop_crawler.record_unload();
    }

    /// TransportContain creates passengers in order. Capacity and controller
    /// may change inside a birth callback, so sample both for every slot.
    pub(super) fn load_initial_infantry(
        &mut self,
        carrier: PayloadCarrier,
        kind: InfantryPayload,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(parent) = carrier.get(self) else {
            return Ok(());
        };
        let team = parent.team;
        let position = parent.get_position();
        let (template, count) = kind.passengers(self);
        for _ in 0..count {
            let Some(parent) = carrier.get(self).filter(|o| o.has_capacity_for(1)) else {
                break;
            };
            let Some(passenger) = self.create_object_for_owner_or_team_with_effects_checked(
                template,
                team,
                parent.owner_player_id,
                position,
                None,
                ui,
            )?
            else {
                break;
            };
            if carrier.get(self).is_none() {
                break;
            }
            let Some(unit) = self.objects.get_mut(&passenger) else {
                continue;
            };
            kind.arm(unit);
            self.enclose_passenger(passenger, carrier.id);
            let Some(unit) = self.objects.get_mut(&passenger) else {
                continue;
            };
            let mut audio = crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
            unit.set_ai_state(AIState::Docked, self.timing.frame, &mut audio);
            unit.stop_moving(&mut audio);
            unit.set_status_moving(false);
            unit.set_status_attacking(false);
            unit.targeting.target = None;
            if !self.set_owned_object_position_with_effects(
                passenger,
                position,
                self.timing.frame,
                ui,
            ) {
                continue;
            }
            let Some(parent) = carrier.get_mut(self) else {
                break;
            };
            parent.add_occupant(passenger);
            let transports = &mut self.logistics.transports;
            match kind {
                InfantryPayload::TankHunters => {
                    transports.listening_outpost.record_initial_payload_dock()
                }
                InfantryPayload::RedGuards => transports.troop_crawler.record_initial_payload(),
            }
        }
        if matches!(kind, InfantryPayload::TankHunters) && carrier.get(self).is_some() {
            self.refresh_battle_bus_armed_riders_weapon_set(carrier.id);
        }
        Ok(())
    }

    /// Residual Troop Crawler assault deploy: unload docked infantry and order attack.
    ///
    /// C++ AssaultTransportAIUpdate::beginAssault + update exit/attack.
    /// Fail-closed: not wounded-retrieve / multi-exit stagger / heal matrix.
    pub(in super::super::super) fn apply_troop_crawler_assault_deploy_with_effects(
        &mut self,
        crawler_id: ObjectId,
        target_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_troop_crawler::{
            HostAssaultTransportState, TROOP_CRAWLER_DEPLOY_AUDIO, is_assault_member_wounded,
        };

        let Some(crawler) = self.objects.get(&crawler_id) else {
            return 0;
        };
        if !crawler.is_troop_crawler_style_container() {
            return 0;
        }
        let crawler_pos = crawler.get_position();
        let occupants = crawler.contained_unit_ids();
        if occupants.is_empty() {
            // Still record deploy attempt (weapon fired DEPLOY pulse).
            self.logistics.transports.troop_crawler.record_assault_deploy();
            return 0;
        }

        // C++ update ejects healthy contained members; wounded stay aboard to heal.
        let mut eject_ids: Vec<ObjectId> = Vec::new();
        for occ_id in occupants.iter().copied() {
            let wounded = self
                .objects
                .get(&occ_id)
                .map(|u| is_assault_member_wounded(u.active_body_ledger.health.current, u.active_body_ledger.health.maximum))
                .unwrap_or(false);
            if !wounded {
                eject_ids.push(occ_id);
            }
        }

        let mut ordered = 0u32;
        let mut outside_members: Vec<u32> = Vec::new();
        for (i, occ_id) in eject_ids.into_iter().enumerate() {
            // Remove from container.
            if let Some(crawler) = self.objects.get_mut(&crawler_id) {
                crawler.remove_occupant_with_partition_owner(
                    occ_id,
                    &mut self.events.ownership_events,
                    &mut self.partition_manager,
                );
            }
            // Drop near crawler and order attack.
            let angle = (occ_id.0 as f32 + i as f32 * 1.37).p_sin().p_atan2(1.0) + i as f32 * 0.7;
            let offset = Vec3::new(angle.p_cos(), 0.0, angle.p_sin()) * 8.0;
            if let Some(unit) = self.objects.get_mut(&occ_id) {
                unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                let _ = unit;
                if !self.set_owned_object_position_with_effects(occ_id, crawler_pos + offset, self.timing.frame, presentation_effects) {
                    continue;
                }
                self.release_enclosed_object(occ_id);
                let Some(unit) = self.objects.get_mut(&occ_id) else { continue };
                unit.set_status_moving(false);
            }
            // GoAggressiveOnExit residual: attack designated target.
            if self.apply_engagement_decision_aware(occ_id, target_id) {
                // The helper has already stored the legal target and attack
                // state.  Do not re-stamp it here: that used to bypass the
                // C++ WeaponSet gate for an incompatible assault passenger.
                if let Some(unit) = self.objects.get_mut(&occ_id) {
                    unit.set_status_attacking(true);
                }
            }
            outside_members.push(occ_id.0);
            ordered = ordered.saturating_add(1);
            self.logistics.transports.troop_crawler.record_deploy_attack_order();
            self.logistics.transports.troop_crawler.record_unload();
        }

        // Track assault members (outside + still-contained wounded) for retrieve.
        // Preserve Attack / AttackMove flags from the player's prior order.
        if let Some(crawler) = self.objects.get_mut(&crawler_id) {
            for occ in crawler.transit.occupants.iter() {
                if !outside_members.contains(&occ.0) {
                    outside_members.push(occ.0);
                }
            }
            let prev = crawler.transit.passengers.assault_transport.clone();
            crawler.transit.passengers.assault_transport = Some(Box::new(HostAssaultTransportState::begin_from(
                target_id.0,
                outside_members,
                prev.as_deref(),
            )));
        }

        self.logistics.transports.troop_crawler.record_assault_deploy();
        self.queue_audio_event(
            AudioEventRequest::new(TROOP_CRAWLER_DEPLOY_AUDIO)
                .with_object(crawler_id)
                .with_position(crawler_pos)
                .with_priority(140),
        );
        ordered
    }

    #[cfg(test)]
    pub fn apply_troop_crawler_assault_deploy_for_test(
        &mut self,
        crawler_id: ObjectId,
        target_id: ObjectId,
    ) -> u32 {
        self.apply_troop_crawler_assault_deploy_with_effects(
            crawler_id,
            target_id,
            &mut Default::default(),
        )
    }
}
