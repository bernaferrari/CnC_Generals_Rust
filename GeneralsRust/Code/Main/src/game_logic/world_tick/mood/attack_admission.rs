//! Attack target admission, passenger firing rules, and apparent-controller relationships.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;

pub(super) fn to_sim_attack_type(
    attack_type: AbleToAttackType,
) -> game_engine::common::game_common::AbleToAttackType {
    match attack_type {
        AbleToAttackType::NewTarget => {
            game_engine::common::game_common::AbleToAttackType::NewTarget
        }
        AbleToAttackType::NewTargetForced => {
            game_engine::common::game_common::AbleToAttackType::NewTargetForced
        }
        AbleToAttackType::ContinuedTarget => {
            game_engine::common::game_common::AbleToAttackType::ContinuedTarget
        }
        AbleToAttackType::ContinuedTargetForced => {
            game_engine::common::game_common::AbleToAttackType::ContinuedTargetForced
        }
        AbleToAttackType::TunnelNetworkGuard => {
            game_engine::common::game_common::AbleToAttackType::TunnelNetworkGuard
        }
    }
}

struct AdmissionHost<'a> {
    logic: &'a GameLogic,
    source: &'a Object,
    victim: &'a Object,
}

impl generals_sim::weapon::AttackTargetAdmissionHost for AdmissionHost<'_> {
    fn disguised_controller_non_enemy(&mut self) -> bool {
        // The host residual records only team appearance. Its existing
        // targetability helper answers the inverse of the C++ block:
        // true means the apparent controller is an enemy.
        !crate::game_logic::host_bomb_truck_disguise::is_auto_targetable_as_enemy(
            self.victim.team,
            self.victim.sensors.disguise.shown_team,
            true,
            self.source.team,
        )
    }

    fn source_victim_relationship(&mut self) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;

        if self
            .logic
            .has_object_ownership_provenance(self.source, self.victim)
        {
            return self.logic.object_relationship(self.source, self.victim);
        }
        if self.source.team == self.victim.team {
            Relationship::Allies
        } else if self.source.team != Team::Neutral && self.victim.team != Team::Neutral {
            Relationship::Enemies
        } else {
            Relationship::Neutral
        }
    }

    fn victim_enclosed_by_container(&mut self) -> bool {
        self.victim.transit.contained_by.is_some_and(|container_id| {
            self.logic
                .objects
                .get(&container_id)
                .is_some_and(|container| container.is_enclosing_container_for(self.victim))
        })
    }

    fn apparent_controller_relationship(
        &mut self,
    ) -> Option<game_engine::common::game_common::Relationship> {
        self.logic
            .host_apparent_controller_relationship(self.source, self.victim)
    }
}

impl GameLogic {
    /// Object::isAbleToAttack delegates to the enclosing Contain interface.
    /// OpenContain forwards nested checks without a passenger ID, except that
    /// TransportContain delegates the original ID to an outer Overlord.
    pub(in crate::game_logic) fn passenger_allowed_to_fire(&self, passenger_id: ObjectId) -> bool {
        let Some(passenger) = self.objects.get(&passenger_id) else {
            return false;
        };
        let Some(mut container_id) = passenger.transit.contained_by else {
            return true;
        };
        let mut checked_passenger = Some(passenger_id);
        // A malformed containment cycle must not make attack admission loop.
        for _ in 0..self.objects.registered_len() {
            let Some(container) = self.objects.get(&container_id) else {
                return false;
            };
            if container.is_garrison_contain() {
                return !container.status.disabled.subdued;
            }
            let overlord = container.is_overlord_style_container();
            let helix = container.transit.passengers.is_helix_transport;
            let kind = container.get_template().transport.contain_module.kind;
            let transport = kind.is_mobile_container()
                || kind == crate::game_logic::ContainModuleKind::InternetHack;
            if (overlord || helix) && container.transit.contained_by.is_some() {
                return false;
            }
            if helix && checked_passenger.is_none() {
                return false;
            }
            if helix
                && checked_passenger.is_some()
                && checked_passenger == container.transit.passengers.overlord_portable_occupant
            {
                return true;
            }
            if let Some(id) = checked_passenger {
                let Some(rider) = self.objects.get(&id) else {
                    return false;
                };
                if helix && !rider.is_kind_of(KindOf::Infantry) {
                    return false;
                }
                if overlord {
                    if !rider.is_kind_of(KindOf::Infantry)
                        && !rider.is_kind_of(KindOf::PortableStructure)
                    {
                        return false;
                    }
                } else if transport && !rider.is_kind_of(KindOf::Infantry) {
                    return false;
                }
            }
            let Some(outer_id) = container.transit.contained_by else {
                return container.transit.passengers.passengers_allowed_to_fire;
            };
            let outer_is_overlord = self.objects.get(&outer_id).is_some_and(|outer| {
                outer.is_overlord_style_container() || outer.transit.passengers.is_helix_transport
            });
            if !transport || !outer_is_overlord {
                if !container.transit.passengers.passengers_allowed_to_fire {
                    return false;
                }
                checked_passenger = None;
            }
            container_id = outer_id;
        }
        false
    }

    /// Passengers share the normal enemy and target checks. Their weapon
    /// range is measured separately from the hull or assigned window.
    pub(in crate::game_logic) fn passenger_can_target(&self, source: &Object, victim: &Object) -> bool {
        victim.is_alive()
            && victim.id != source.id
            && Some(victim.id) != source.container_id()
            && !victim.is_eject_invulnerable()
            && !victim.is_effectively_stealthed()
            && !victim.plays(crate::game_logic::Role::AngryMob)
            && generals_sim::target_acquisition::combat_target_kind(
                victim.is_kind_of(KindOf::Attackable),
                victim.is_kind_of(KindOf::Structure),
                victim.is_kind_of(KindOf::Infantry),
                victim.is_kind_of(KindOf::Vehicle),
                victim.is_kind_of(KindOf::Aircraft),
            )
            && (victim.team != Team::Neutral || self.has_object_ownership_provenance(source, victim))
            && self.candidate_is_enemy(source, source.team, victim)
            && !self.screened(source, victim)
            && self.admit_attack_victim(source, victim, AbleToAttackType::NewTarget, false)
                == CanAttackResult::Possible
    }

    fn admit_attack_victim(
        &self,
        source: &Object,
        victim: &Object,
        attack_type: AbleToAttackType,
        from_player: bool,
    ) -> CanAttackResult {
        let same_controlling_player = match (
            self.host_controlling_player_id(source),
            self.host_controlling_player_id(victim),
        ) {
            (Some(source_player), Some(victim_player)) => source_player == victim_player,
            _ => source.team == victim.team,
        };
        let facts = generals_sim::weapon::AttackTargetAdmissionFacts {
            source_effectively_dead: !source.is_alive(),
            victim_effectively_dead: !victim.is_alive(),
            source_destroyed: source.status.destroyed,
            victim_destroyed: victim.status.destroyed,
            same_object: source.id == victim.id,
            same_controlling_player,
            victim_masked: victim.status.masked,
            victim_unattackable: victim.is_kind_of(KindOf::Unattackable),
            victim_no_attack_from_ai: victim.has_object_status_bit("NO_ATTACK_FROM_AI"),
            source_ignoring_stealth: source.status.weapon.ignoring_stealth,
            victim_disguiser_kind: victim.is_kind_of(KindOf::Disguiser),
            victim_disguised: victim.status.disguised,
            victim_stealthed: victim.status.stealthed,
            victim_detected: victim.status.detected,
            victim_mine: victim.is_kind_of(KindOf::Mine),
            victim_script_targetable: victim.is_script_targetable(),
        };
        // This host API historically exposes only a player/non-player split;
        // every false caller is an AI/mood/retaliation path, so it maps to
        // CMD_FROM_AI rather than inventing a script source.
        let command_source = if from_player {
            game_engine::common::game_common::CommandSourceType::FromPlayer
        } else {
            game_engine::common::game_common::CommandSourceType::FromAi
        };
        let mut host = AdmissionHost {
            logic: self,
            source,
            victim,
        };
        generals_sim::weapon::admit_attack_target(
            facts,
            to_sim_attack_type(attack_type),
            command_source,
            &mut host,
        )
    }

    pub fn get_able_to_attack_specific_object(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        attack_type: AbleToAttackType,
        from_player: bool,
    ) -> CanAttackResult {
        let Some(source) = self.objects.get(&unit_id) else {
            return CanAttackResult::NotPossible;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return CanAttackResult::NotPossible;
        };
        // An explicit order can wait for a clear shot. Idle acquisition
        // can choose another visible enemy immediately.
        if !from_player && matches!(attack_type, AbleToAttackType::NewTarget)
            && self.screened(source, victim)
        {
            return CanAttackResult::NotPossible;
        }
        // A launch order asks whether the jet can attack *after* takeoff.
        // A parked jet is not a gunner firing from its enclosing building.
        let departing = from_player
            && matches!(attack_type, AbleToAttackType::NewTarget | AbleToAttackType::NewTargetForced)
            && self.needs_runway_departure(unit_id);
        if !departing && !self.passenger_allowed_to_fire(unit_id) {
            return CanAttackResult::NotPossible;
        }

        let admission = self.admit_attack_victim(source, victim, attack_type, from_player);
        if admission != CanAttackResult::Possible {
            return admission;
        }

        // Weapon legality / range.
        let result = self.weapon_eligibility_for_order(
            unit_id, Some(victim_id), None, attack_type, departing,
        );
        if departing && result == CanAttackResult::Possible {
            return CanAttackResult::PossibleAfterMoving;
        }
        // C++ ActionManager.cpp:740-748 — dozer DISARM InvalidShot → NOT_POSSIBLE.
        if result == CanAttackResult::InvalidShot && source.is_kind_of(KindOf::Dozer) {
            let disarm = source.slot_uses_disarm(source.armament.firing.active_weapon_slot)
                || source
                    .weapon_name_for_slot(source.armament.firing.active_weapon_slot)
                    .is_none();
            if disarm {
                return CanAttackResult::NotPossible;
            }
        }
        result
    }

    /// Relationship fact used by the sim-owned WeaponSet admission chain.
    fn host_apparent_controller_relationship(
        &self,
        source: &Object,
        victim: &Object,
    ) -> Option<game_engine::common::game_common::Relationship> {
        self.host_controlling_player_id(source)?;
        let apparent_team = self.host_contain_apparent_controller_team(source, victim)?;
        Some(self.host_source_team_to_apparent_default(source, apparent_team))
    }

    fn host_controlling_player_id(&self, obj: &Object) -> Option<u32> {
        obj.owner_player_id.or_else(|| {
            self.roster.players
                .values()
                .find(|p| p.team == obj.team)
                .map(|p| p.id)
        })
    }

    /// Leftover GarrisonContain / CaveContain `getApparentControllingPlayer`.
    /// OpenContain default is NULL.
    fn host_contain_apparent_controller_team(
        &self,
        source: &Object,
        victim: &Object,
    ) -> Option<Team> {
        let garrison = victim.is_garrison_contain();
        let cave = victim.is_cave_style_container();
        if !garrison && !cave {
            return None;
        }
        if garrison {
            let building_data = victim.work.building_data.as_ref();
            let hide = building_data.is_some_and(|bd| bd.hide_garrisoned_state);
            let original = building_data.and_then(|bd| bd.original_team);
            let current_to_observer = match (
                self.host_controlling_player_id(victim),
                self.host_controlling_player_id(source),
            ) {
                (Some(cur), Some(obs)) => self.player_relationship(cur, obs),
                _ => game_engine::common::game_common::Relationship::Neutral,
            };
            if generals_sim::garrison::hide_returns_original_controller(
                hide,
                original.is_some(),
                self.host_controlling_player_id(victim).is_some(),
                self.host_controlling_player_id(source).is_some(),
                current_to_observer,
            ) {
                return original;
            }
        }
        Some(victim.team)
    }

    /// C++ `source->getTeam()->getRelationship(apparent->getDefaultTeam())`.
    fn host_source_team_to_apparent_default(
        &self,
        source: &Object,
        apparent_team: Team,
    ) -> game_engine::common::game_common::Relationship {
        let apparent_owner = self
            .roster.players
            .values()
            .find(|p| p.team == apparent_team)
            .map(|p| p.id);
        match (self.host_controlling_player_id(source), apparent_owner) {
            (Some(src), Some(app)) => self.player_relationship(src, app),
            _ if source.team == apparent_team => {
                game_engine::common::game_common::Relationship::Allies
            }
            _ if source.team == Team::Neutral || apparent_team == Team::Neutral => {
                game_engine::common::game_common::Relationship::Neutral
            }
            _ => game_engine::common::game_common::Relationship::Enemies,
        }
    }
}
