impl GameLogic {
    /// Transfer cash from the victim's controller to the caster's controller.
    pub(in super::super) fn steal_cash_between_players(
        &mut self,
        from_player_id: u32,
        to_player_id: u32,
        amount: u32,
    ) -> u32 {
        if amount == 0 || from_player_id == to_player_id {
            return 0;
        }
        let available = match self.players.get(&from_player_id) {
            Some(player) if player.is_alive && player.team != Team::Neutral => {
                player.resources.supplies
            }
            _ => return 0,
        };
        if !self
            .players
            .get(&to_player_id)
            .is_some_and(|player| player.is_alive && player.team != Team::Neutral)
        {
            return 0;
        }
        let stolen = amount.min(available);
        if stolen == 0 {
            return 0;
        }
        if let Some((source, economy_events)) = self.player_and_economy_events_mut(from_player_id) {
            source.apply_supply_spend_unchecked(stolen, economy_events);
        }
        if let Some((destination, economy_events)) =
            self.player_and_economy_events_mut(to_player_id)
        {
            destination.credit_supplies(stolen, economy_events);
        }
        stolen
    }

    /// Activate SpySatellite residual: temporary FOW reveal at `location`.
    ///
    /// Matches retail SpecialPowerSpySatellite / SpySatellitePing radius (300) and
    /// lifetime residual (13000 ms → 390 frames). Uses ShroudManager
    /// do_shroud_reveal + queue_undo_shroud_reveal so fog returns after duration.
    ///
    /// Fail-closed: not OCL object spawn / grow-shrink curve / stealth detector /
    /// CIA Intelligence SpyVisionUpdate setUnitsVisionSpied path.
    /// Activate SuperweaponCashHack residual: steal science-tier cash from richest enemy.
    ///
    /// Matches retail CashHackSpecialPower MoneyAmount residual:
    /// - SCIENCE_CashHack1 → 1000
    /// - SCIENCE_CashHack2 → 2000
    /// - SCIENCE_CashHack3 → 4000
    ///
    /// Fail-closed: steals from richest enemy player economy (not full victim object
    /// clamp path / multiplayer academy classification).
    /// Residual honesty: last SuperweaponCashHack requested science-tier amount.
    pub fn last_cash_hack_request_amount(&self) -> u32 {
        self.last_cash_hack_request_amount
    }

    /// Residual honesty: last SuperweaponCashHack stolen amount.
    pub fn last_cash_hack_stolen_amount(&self) -> u32 {
        self.last_cash_hack_stolen_amount
    }

    /// Residual honesty: last SuperweaponCrateDrop spawned crate count.
    pub fn last_crate_drop_spawned(&self) -> u32 {
        self.last_crate_drop_spawned
    }

    #[cfg(test)]
    /// Activate SuperweaponCrateDrop: AmericaJetCargoPlane DeliverPayload.
    ///
    /// C++ `OCLSpecialPower` CREATE_AT_EDGE_NEAR_SOURCE + `SUPERWEAPON_CrateDrop`
    /// (`200DollarCrate` × 10, DropDelay 300ms). Crates spawn from the inbound
    /// cargo plane via `update_deliver_payloads`, not instantly in a line.
    pub fn activate_crate_drop(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> u32 {
        self.activate_crate_drop_with_effects(
            player_id,
            location,
            caster_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn activate_crate_drop_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_deliver_payload::{
            CARGO_PLANE_PREFERRED_HEIGHT, HostDeliverPayloadKind, SUPPLY_DROP_CARGO_APPROACH_AUDIO,
            SUPPLY_DROP_CARGO_TRANSPORT, create_at_edge_spawn_residual,
        };
        use crate::game_logic::host_money_crate::{
            SUPERWEAPON_CRATE_DROP_COUNT, SUPERWEAPON_CRATE_DROP_SPECIAL_POWER,
        };

        let (team, owner_player_id) = match caster_id.and_then(|caster| self.objects.get(&caster)) {
            Some(caster) => {
                let owner_player_id = if caster.owner_player_id.is_some() {
                    let Some(owner_player_id) = self.player_owner_for_host_object(caster) else {
                        return 0;
                    };
                    Some(owner_player_id)
                } else {
                    self.players
                        .get(&player_id)
                        .filter(|player| player.is_alive && player.team == caster.team)
                        .map(|player| player.id)
                };
                (caster.team, owner_player_id)
            }
            None => self
                .players
                .get(&player_id)
                .filter(|player| player.is_alive)
                .map(|player| (player.team, Some(player.id)))
                .unwrap_or((Team::Neutral, None)),
        };

        let tpl_name = HostDeliverPayloadKind::SuperweaponCrateDrop.payload_template();
        if !self.templates.contains_key(tpl_name) {
            let mut t = ThingTemplate::new(tpl_name);
            t.add_kind_of(KindOf::Resource)
                .add_kind_of(KindOf::Selectable)
                .set_health(1.0)
                .set_cost(0, 0);
            self.templates.insert(tpl_name.to_string(), t);
        }

        // C++ EDGE_NEAR_SOURCE cargo plane. Prefer the live OCL transport spawn.
        let transport_id =
            if let Some(caster) = caster_id.filter(|id| self.objects.contains_key(id)) {
                self.execute_ocl_special_power_with_effects(
                    SUPERWEAPON_CRATE_DROP_SPECIAL_POWER,
                    caster,
                    location,
                    effects,
                )
            } else {
                if !self.templates.contains_key(SUPPLY_DROP_CARGO_TRANSPORT) {
                    let mut t = ThingTemplate::new(SUPPLY_DROP_CARGO_TRANSPORT);
                    t.add_kind_of(KindOf::Aircraft)
                        .add_kind_of(KindOf::Vehicle)
                        .set_health(800.0);
                    self.templates
                        .insert(SUPPLY_DROP_CARGO_TRANSPORT.to_string(), t);
                }
                let mut edge = create_at_edge_spawn_residual(location);
                edge.y = CARGO_PLANE_PREFERRED_HEIGHT;
                self.create_object_for_owner_or_team_with_effects(
                    SUPPLY_DROP_CARGO_TRANSPORT,
                    team,
                    owner_player_id,
                    edge,
                    None,
                    effects,
                )
            };

        let source_id = caster_id.unwrap_or(ObjectId(0));
        let mission_id = self.host_deliver_payloads.queue_for_owner(
            HostDeliverPayloadKind::SuperweaponCrateDrop,
            source_id,
            team,
            owner_player_id,
            location,
            self.frame,
            tpl_name,
        );

        if let Some(tid) = transport_id {
            if let Some(t) = self.objects.get_mut(&tid) {
                if let Some(caster) = caster_id {
                    t.producer_id = Some(caster);
                    t.bind_special_power_completion_creator(caster.0);
                }
            }
            let plane_pos = self.objects.get(&tid).map(|o| o.get_position());
            if let Some(m) = self.host_deliver_payloads.get_mut(mission_id) {
                m.transport_object_id = Some(tid);
                m.transport_template = SUPPLY_DROP_CARGO_TRANSPORT.to_string();
            }
            if let (Some(pos), Some(flight)) = (
                plane_pos,
                self.host_deliver_payloads.cargo_flight_mut(mission_id),
            ) {
                flight.transport_template = SUPPLY_DROP_CARGO_TRANSPORT.to_string();
                flight.edge_spawn_pos = pos;
                flight.current_pos = pos;
                flight.delivery_distance =
                    HostDeliverPayloadKind::SuperweaponCrateDrop.delivery_distance();
                let dx = location.x - pos.x;
                let dz = location.z - pos.z;
                let dlen = (dx * dx + dz * dz).sqrt().max(0.001);
                flight.dir_x = dx / dlen;
                flight.dir_z = dz / dlen;
                if let Some(t) = self.objects.get_mut(&tid) {
                    t.set_orientation_with_partition_owner(
                        flight.dir_z.atan2(flight.dir_x),
                        &mut self.partition_manager,
                    );
                }
            }
        }

        self.queue_audio_event(
            AudioEventRequest::new(SUPPLY_DROP_CARGO_APPROACH_AUDIO)
                .with_position(location)
                .with_priority(160),
        );
        let planned = SUPERWEAPON_CRATE_DROP_COUNT.max(1);
        self.last_crate_drop_spawned = planned;
        planned
    }

    pub fn activate_cash_hack(
        &mut self,
        player_id: u32,
        caster_id: Option<ObjectId>,
        victim_id: Option<ObjectId>,
    ) -> Option<u32> {
        use crate::game_logic::host_hero_abilities::{
            CASH_HACK_ACTIVATE_AUDIO, cash_hack_money_from_authored_table,
            cash_hack_money_from_sciences,
        };

        let requested_owner_player_id = self
            .players
            .get(&player_id)
            .filter(|player| player.is_alive && player.team != Team::Neutral)
            .map(|player| player.id);
        // The live caster's ownership is authoritative.  An ownerless legacy
        // caster can still use the explicit command player (or a uniquely
        // resolved team owner), but a stale concrete owner fails closed.
        let caster_owner_player_id = match caster_id.and_then(|id| self.objects.get(&id)) {
            Some(caster) if !caster.is_alive() => None,
            Some(caster) if caster.owner_player_id.is_some() => {
                self.player_owner_for_host_object(caster)
            }
            Some(caster) => requested_owner_player_id
                .filter(|requested| {
                    self.players
                        .get(requested)
                        .is_some_and(|player| player.team == caster.team)
                })
                .or_else(|| self.player_owner_for_event(None, caster.team)),
            None => requested_owner_player_id,
        };

        let sciences: Vec<String> = caster_owner_player_id
            .and_then(|owner_player_id| self.players.get(&owner_player_id))
            .map(|p| p.unlocked_sciences.iter().cloned().collect())
            .unwrap_or_default();
        let amount = caster_id
            .and_then(|id| self.objects.get(&id))
            .and_then(|caster| {
                self.templates
                    .get(&caster.template_name)
                    .or_else(|| {
                        self.templates
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&caster.template_name))
                            .map(|(_, v)| v)
                    })
            })
            .and_then(|template| template.cash_hack_module.as_ref())
            .map(|module| {
                cash_hack_money_from_authored_table(
                    module.default_amount_to_steal,
                    &module.upgrades,
                    sciences.iter().map(|s| s.as_str()),
                )
            })
            .unwrap_or_else(|| cash_hack_money_from_sciences(sciences.iter().map(|s| s.as_str())));

        // C++ CashHackSpecialPower::doSpecialPowerAtLocation is a no-op.
        // ActionManager.cpp:1652-1672 SPECIAL_CASH_HACK is object-only:
        // STRUCTURE + ENEMIES + CAPTURABLE + CASH_GENERATOR, not REBUILD_HOLE,
        // not UNDER_CONSTRUCTION / SOLD.
        let Some(victim_id) = victim_id else {
            return None;
        };
        let caster_team = caster_id
            .and_then(|id| self.objects.get(&id).map(|o| o.team))
            .or_else(|| {
                caster_owner_player_id.and_then(|id| self.players.get(&id).map(|p| p.team))
            });
        let Some(victim) = self.objects.get(&victim_id) else {
            return None;
        };
        if !is_legal_superweapon_cash_hack_victim(victim, caster_team) {
            return None;
        }
        let victim_team = victim.team;
        let victim_owner = victim.owner_player_id;
        let victim_player_id = self.player_owner_for_event(victim_owner, victim_team);

        let stolen = match (caster_owner_player_id, victim_player_id) {
            (Some(to_player_id), Some(from_player_id)) => {
                self.steal_cash_between_players(from_player_id, to_player_id, amount)
            }
            _ => 0,
        };
        if stolen > 0 {
            if let Some(p) = caster_owner_player_id.and_then(|id| self.get_player_mut(id)) {
                p.add_money_earned(stolen);
            }
            self.hero_abilities.record_cash_steal(stolen);
        }
        if let Some(cid) = caster_id {
            let pos = self
                .objects
                .get(&cid)
                .map(|o| o.get_position())
                .unwrap_or(Vec3::ZERO);
            self.queue_audio_event(
                AudioEventRequest::new(CASH_HACK_ACTIVATE_AUDIO)
                    .with_object(cid)
                    .with_position(pos)
                    .with_priority(180),
            );
            if stolen > 0 {
                // C++ GUI:AddCash over self (z+20 green), GUI:LoseCash over victim (z+30 red).
                self.spawn_sabotage_cash_floating_texts(cid, victim_id, stolen);
            }
        }
        // Honesty residual: last requested science-tier amount.
        self.last_cash_hack_request_amount = amount;
        self.last_cash_hack_stolen_amount = stolen;
        Some(stolen)
    }
}
