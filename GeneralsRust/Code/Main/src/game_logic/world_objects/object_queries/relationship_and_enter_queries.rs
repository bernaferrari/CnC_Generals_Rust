use super::*;

fn matching_rider_change_row<'a, 'b>(
    rows: &'a [crate::game_logic::RiderChangeRiderMetadata],
    rider: &Object,
    mut resolve_template: impl FnMut(usize, &crate::game_logic::RiderChangeRiderMetadata) -> Option<&'b ThingTemplate>,
) -> Option<&'a crate::game_logic::RiderChangeRiderMetadata> {
    rows.iter().enumerate()
        .find(|(index, row)| {
            row.template_matches(&rider.identity.template_name)
                || resolve_template(*index, row)
                    .is_some_and(|wanted| wanted.is_equivalent_to(rider.get_template()))
        })
        .map(|(_, row)| row)
        .filter(|row| row.physical_enter_supported && row.active_locomotor_name.is_some())
}

/// Borrowed team identity for live objects and frozen weapon sources. Only
/// object-level queries include the transient undetected-defector override.
#[derive(Clone, Copy)]
pub(in crate::game_logic) struct Affiliation<'a> {
    pub(in crate::game_logic) owner: Option<u32>,
    pub(in crate::game_logic) team: Option<u32>,
    pub(in crate::game_logic) name: &'a str,
    pub(in crate::game_logic) defector: bool,
}

impl<'a> Affiliation<'a> {
    pub(in crate::game_logic) fn team(owner: Option<u32>, team: Option<u32>, name: &'a str) -> Self {
        Self {
            owner,
            team,
            name,
            defector: false,
        }
    }

    pub(in crate::game_logic) fn team_of(actor: &'a Object) -> Self {
        Self::team(
            actor.owner_player_id,
            actor.identity.team_instance_id,
            &actor.identity.team_instance_name,
        )
    }
}

impl<'a> From<&'a Object> for Affiliation<'a> {
    fn from(actor: &'a Object) -> Self {
        Self {
            defector: actor.is_undetected_defector(),
            ..Self::team_of(actor)
        }
    }
}

impl Affiliation<'_> {
    fn defector_override(
        self,
        other: Self,
    ) -> Option<game_engine::common::game_common::Relationship> {
        use game_engine::common::game_common::Relationship;
        if self.defector {
            Some(Relationship::Neutral)
        } else if other.defector {
            Some(Relationship::Allies)
        } else {
            None
        }
    }

    pub(in crate::game_logic) fn towards(
        self,
        world: &GameLogic,
        other: Self,
    ) -> game_engine::common::game_common::Relationship {
        self.towards_in(&world.team_factory, world.get_players(), other)
    }

    /// Splash resolution borrows the object store mutably, so the roster
    /// and team factory must also be usable without borrowing the world.
    pub(in crate::game_logic) fn towards_in(
        self,
        team_factory: &gamelogic::team::TeamFactoryHandle,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        other: Self,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;
        if let Some(rel) = self.defector_override(other) {
            return rel;
        }
        if (self.team.is_some() || !self.name.is_empty())
            && let Some(rel) = owned_source_team_override(
                team_factory,
                self.team,
                self.name,
                other.team,
                other.name,
                other.owner,
            )
        {
            return rel;
        }
        let Some(source) = self.owner else {
            return Relationship::Neutral;
        };
        let Some(player) = players.get(&source) else {
            return Relationship::Neutral;
        };
        if let Some(rel) = GameLogic::team_id_for_relationship(team_factory, other.team, other.name)
            .and_then(|id| player.team_relationship_override(id))
        {
            return rel;
        }
        let Some(target) = other.owner else {
            return Relationship::Neutral;
        };
        let Some(recipient) = players.get(&target) else {
            return Relationship::Neutral;
        };
        GameLogic::relationship_between_admitted_players(player, recipient, source, target)
    }
}

impl GameLogic {
    /// RiderChangeContain compares the authored roster template with the
    /// rider's actual template, including reskins and build variations.
    pub(in crate::game_logic) fn equivalent_rider_change_row<'a>(
        &self,
        container: &'a Object,
        rider: &Object,
    ) -> Option<&'a crate::game_logic::RiderChangeRiderMetadata> {
        let rows = &container.thing().template.transport.contain_module.rider_change_riders;
        matching_rider_change_row(rows, rider, |_, row| self.rider_change_template(row))
    }

    fn rider_change_template(
        &self,
        row: &crate::game_logic::RiderChangeRiderMetadata,
    ) -> Option<&ThingTemplate> {
        self.definitions.templates.get(&row.template_name).or_else(|| {
            self.definitions.templates
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&row.template_name))
                .map(|(_, template)| template)
        })
    }

    /// Freeze the live rider identities the same authority would admit.
    pub(crate) fn rider_change_presentation_templates(&self, container: &Object) -> Vec<String> {
        if !container.supports_authored_rider_change_normal_enter() {
            return Vec::new();
        }
        let rows = &container.thing().template.transport.contain_module.rider_change_riders;
        // Resolve the authored templates once while both catalogs are borrowed.
        // Every live rider then sees the same first matching row, including an
        // unsupported row that precedes another equivalent row.
        let templates: Vec<_> = rows.iter().map(|row| self.rider_change_template(row)).collect();
        let mut names: Vec<String> = rows.iter()
            .filter(|row| row.physical_enter_supported && row.active_locomotor_name.is_some())
            .map(|row| row.template_name.clone()).collect();
        for rider in self.host_objects().registered_values() {
            if !names.iter().any(|name| name.eq_ignore_ascii_case(&rider.identity.template_name))
                && matching_rider_change_row(rows, rider, |index, _| templates[index]).is_some()
            {
                names.push(rider.identity.template_name.clone());
            }
        }
        names
    }

    /// C++ `Player::getRelationship` / `PlayerList` relationship pass.
    /// Distinct players default Neutral (not Enemies). Map playerAllies /
    /// playerEnemies win. Skirmish lobby `alliance_team` still allies a slot
    /// team and treats two assigned-but-different teams as enemies.
    pub fn player_relationship(
        &self,
        source_player_id: u32,
        target_player_id: u32,
    ) -> game_engine::common::game_common::Relationship {
        Self::player_relationship_from_map(&self.roster.players, source_player_id, target_player_id)
    }

    /// C++ `Player::getRelationship` / `PlayerList` using an explicit roster.
    /// CombatSystem splash applies while `objects` is mutably borrowed, so the
    /// live host passes `&self.players` instead of `&self`.
    pub fn player_relationship_from_map(
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        source_player_id: u32,
        target_player_id: u32,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;

        let Some(source) = players.get(&source_player_id) else {
            return Relationship::Neutral;
        };
        let target = if source_player_id == target_player_id {
            source
        } else {
            let Some(target) = players.get(&target_player_id) else {
                return Relationship::Neutral;
            };
            target
        };
        Self::relationship_between_admitted_players(
            source,
            target,
            source_player_id,
            target_player_id,
        )
    }

    fn relationship_between_admitted_players(
        source: &crate::game_logic::Player,
        target: &crate::game_logic::Player,
        source_player_id: u32,
        target_player_id: u32,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;

        // Player::getRelationship reads the stored team/player relations even
        // after defeat; activity is a separate predicate at callers that need it.
        if let Some(rel) = source.map_relationship(target_player_id) {
            return rel;
        }
        if source_player_id == target_player_id {
            return Relationship::Allies;
        }
        if source.alliance_team >= 0 && source.alliance_team == target.alliance_team {
            Relationship::Allies
        } else if source.alliance_team >= 0 && target.alliance_team >= 0 {
            Relationship::Enemies
        } else {
            Relationship::Neutral
        }
    }

    /// Relationship inferred from persistent object ownership. Team-id
    /// overrides (C++ `Player::getRelationship(const Team*)`) win first so a
    /// named team can be allied while the rest of that player stays enemy.
    ///
    /// C++ `Object::getRelationship` (`Object.cpp:1548-1568`) applies
    /// undetected-defector overrides before the team map: self → Neutral
    /// (do not auto-acquire), that → Allies (treat flashing defector as own).
    pub fn object_relationship(
        &self,
        source: &Object,
        target: &Object,
    ) -> game_engine::common::game_common::Relationship {
        Self::object_relationship_with_world(&self.team_factory, &self.roster.players, source, target)
    }

    pub(crate) fn object_relationship_with_world(
        team_factory: &gamelogic::team::TeamFactoryHandle,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        source: &Object,
        target: &Object,
    ) -> game_engine::common::game_common::Relationship {
        Affiliation::from(source).towards_in(team_factory, players, Affiliation::from(target))
    }

    /// CPP ScriptConditions1029 -> Object1548 -> Team1447 -> Player542.
    /// Sighting observes explicit relationships even for defeated players;
    /// it cannot use the combat helper's ambient Core player-list fallback.
    pub(crate) fn script_sighting_relationship(
        &self,
        source: &Object,
        target: &Object,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;
        if let Some(rel) = Affiliation::from(source).defector_override(Affiliation::from(target)) {
            return rel;
        }
        // CPP Player763 defaults to "team" + authored playerName. Display
        // labels are not team identities when map metadata supplies a name.
        let team_name = |object: &Object| {
            if !object.identity.team_instance_name.is_empty() {
                return object.identity.team_instance_name.clone();
            }
            object
                .owner_player_id
                .and_then(|id| self.roster.players.get(&id))
                .map(|player| {
                    let name = if player.map_side.map_player_name.is_empty() {
                        &player.name
                    } else {
                        &player.map_side.map_player_name
                    };
                    format!("team{name}")
                })
                .unwrap_or_default()
        };
        let source_team = team_name(source);
        let target_team = team_name(target);
        if let Some(relationship) = owned_source_team_override(
            &self.team_factory,
            source.identity.team_instance_id,
            &source_team,
            target.identity.team_instance_id,
            &target_team,
            target.owner_player_id,
        ) {
            return relationship;
        }
        let Some(player) = source.owner_player_id.and_then(|id| self.roster.players.get(&id)) else {
            return Relationship::Neutral;
        };
        Self::team_id_for_relationship(&self.team_factory, target.identity.team_instance_id, &target_team)
            .and_then(|id| player.team_relationship_override(id))
            .or_else(|| {
                target
                    .owner_player_id
                    .and_then(|id| player.map_relationship(id))
            })
            .unwrap_or(Relationship::Neutral)
    }

    /// C++ `Object::getRelationship` from frozen owner ids (Weapon.cpp:1360).
    /// `source` is the viewer (`curVictim->getRelationship(source)` when the
    /// first pair is the victim).
    pub fn object_relationship_from_owners(
        team_factory: &gamelogic::team::TeamFactoryHandle,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        source_owner: Option<u32>,
        source_team_instance: &str,
        target_owner: Option<u32>,
        target_team_instance: &str,
    ) -> game_engine::common::game_common::Relationship {
        Affiliation::team(source_owner, None, source_team_instance).towards_in(
            team_factory,
            players,
            Affiliation::team(target_owner, None, target_team_instance),
        )
    }

    /// C++ `charge->getControllingPlayer()->getRelationship(victim->getTeam())`
    /// for a receiving Team identity. This deliberately omits both the source
    /// Object's Team overrides and the trigger Object's defector override.
    pub(crate) fn object_relationship_from_owner_to_team_identity(
        team_factory: &gamelogic::team::TeamFactoryHandle,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        source_owner: Option<u32>,
        target_owner: Option<u32>,
        target_team_id: Option<u32>,
        target_team_instance: &str,
    ) -> game_engine::common::game_common::Relationship {
        Affiliation::team(source_owner, None, "").towards_in(
            team_factory,
            players,
            Affiliation::team(target_owner, target_team_id, target_team_instance),
        )
    }

    /// C++ `sourcePlayer->getRelationship(observerPlayer->getDefaultTeam())`.
    /// The observer default Team identity preserves team-specific overrides;
    /// ordinary player relations still come from the two controlling players.
    pub(crate) fn owner_relationship_to_player_default_team(
        &self,
        source_owner: Option<u32>,
        observer_player_id: u32,
    ) -> game_engine::common::game_common::Relationship {
        let observer_team_id = self
            .roster.players
            .get(&observer_player_id)
            .and_then(|player| player.default_team_id);
        Self::object_relationship_from_owner_to_team_identity(
            &self.team_factory,
            &self.roster.players,
            source_owner,
            Some(observer_player_id),
            observer_team_id,
            "",
        )
    }

    /// Stamp pathfinder occupancy ALLIES bits from Player relationships.
    /// C++ checkForMovement uses getRelationship == ALLIES (AIPathfind.cpp:5037).
    pub fn refresh_pathfind_ally_masks(&mut self) {
        use game_engine::common::game_common::Relationship;
        let mut masks = [0u16; 16];
        let mut slots = [None; 16];
        for (&id, player) in &self.roster.players {
            if let Some(slot) = slots.get_mut(id as usize) {
                *slot = Some(player);
            }
        }
        let admitted = slots.iter().enumerate().filter_map(|(id, player)| {
            player.map(|player| (id, player))
        });
        for (a, source) in admitted.clone() {
            for (b, target) in admitted.clone() {
                if Self::relationship_between_admitted_players(
                    source, target, a as u32, b as u32,
                ) == Relationship::Allies
                {
                    masks[a] |= 1u16 << b;
                }
            }
        }
        self.pathfinding_system.set_player_ally_masks(masks);
    }

    /// C++ `ActionManager::canGetRepairedAt` / `canGetHealedAt` service
    /// relationship gate.  A repair bay or heal pad is usable only by
    /// `ALLIES`; faction equality is not ownership when two human slots chose
    /// the same faction.
    ///
    /// Live object ownership is authoritative and must resolve to an active
    /// player with the object's recorded faction.  The narrow compatibility
    /// fallback exists only for a wholly ownerless legacy/synthetic world,
    /// only for one unambiguous non-neutral faction (or a world with no
    /// player roster at all).  A mixed or ambiguous record is deliberately
    /// not upgraded into an alliance by its `Team` value.
    #[inline]
    pub fn service_relationship_is_allies(&self, source_id: ObjectId, target_id: ObjectId) -> bool {
        use game_engine::common::game_common::Relationship;

        if source_id == target_id {
            return false;
        }
        let Some(source) = self.host_object(source_id) else {
            return false;
        };
        let Some(target) = self.host_object(target_id) else {
            return false;
        };

        match (source.owner_player_id, target.owner_player_id) {
            (Some(source_player_id), Some(target_player_id))
                if self.player_owner_for_host_object(source) == Some(source_player_id)
                    && self.player_owner_for_host_object(target) == Some(target_player_id) =>
            {
                self.player_relationship(source_player_id, target_player_id) == Relationship::Allies
            }
            (None, None) if self.uses_legacy_team_ownership_fallback() => {
                source.team != Team::Neutral
                    && source.team == target.team
                    && (self.roster.players.is_empty()
                        || self.unique_player_id_for_team(source.team).is_some())
            }
            _ => false,
        }
    }

    /// C++ `ActionManager::canGetHealedAt` (ActionManager.cpp:307-355).
    ///
    /// This is only the heal-service gate.  `AIUpdateInterface::privateGetHealed`
    /// still forwards a successful unit through `aiEnter`, whose separate
    /// contain-module validation decides whether the order can physically begin.
    pub fn can_get_healed_at(&self, obj_id: ObjectId, heal_dest_id: ObjectId) -> bool {
        let Some(obj) = self.host_object(obj_id) else {
            return false;
        };
        let Some(heal_dest) = self.host_object(heal_dest_id) else {
            return false;
        };

        self.service_relationship_is_allies(obj_id, heal_dest_id)
            && heal_dest.is_alive()
            && !obj.status.under_construction
            && !heal_dest.status.under_construction
            && !heal_dest.status.sold
            && obj.is_kind_of(KindOf::Infantry)
            && heal_dest.is_kind_of(KindOf::HealPad)
            && !self.is_object_shrouded_for_action(obj, heal_dest)
            // C++ rejects only exact full health; healing is clamped, so `<`
            // is the representable injured state here.
            && obj.active_body_ledger.health.current < obj.active_body_ledger.health.maximum
    }

    /// C++ `ActionManager::canRepairObject` relationship gate.  Manual dozer
    /// repair is wider than service-dock use: it rejects enemies, while an
    /// ownerless neutral civilian structure remains a legal repair target.
    /// Exact player provenance still takes precedence over faction identity.
    #[inline]
    pub fn repair_relationship_is_not_enemy(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        use game_engine::common::game_common::Relationship;

        if source_id == target_id {
            return false;
        }
        let Some(source) = self.host_object(source_id) else {
            return false;
        };
        let Some(target) = self.host_object(target_id) else {
            return false;
        };

        match (source.owner_player_id, target.owner_player_id) {
            (Some(source_player_id), Some(target_player_id))
                if self.player_owner_for_host_object(source) == Some(source_player_id)
                    && self.player_owner_for_host_object(target) == Some(target_player_id) =>
            {
                self.player_relationship(source_player_id, target_player_id)
                    != Relationship::Enemies
            }
            // C++ explicitly allows a dozer to repair neutral civilian
            // buildings. A real player-owned source facing an ownerless
            // neutral map target is therefore a proven neutral relationship,
            // not an ambiguous faction fallback.
            (Some(source_player_id), None)
                if self.player_owner_for_host_object(source) == Some(source_player_id)
                    && target.team == Team::Neutral =>
            {
                true
            }
            (None, None) if self.uses_legacy_team_ownership_fallback() => {
                target.team == Team::Neutral
                    || (source.team != Team::Neutral
                        && source.team == target.team
                        && (self.roster.players.is_empty()
                            || self.unique_player_id_for_team(source.team).is_some()))
            }
            _ => false,
        }
    }

    /// Resolve the normal-Enter controlling-player check without ever treating
    /// a faction as a player.  Explicit owners must match exactly.  The old
    /// team fallback is retained only when *both* objects are genuinely
    /// ownerless and that faction identifies one live player; a half-proven
    /// or ambiguous same-faction pair fails closed.
    #[inline]
    pub fn normal_enter_controller_matches(&self, source: &Object, target: &Object) -> bool {
        match (source.owner_player_id, target.owner_player_id) {
            (Some(source_player_id), Some(target_player_id)) => {
                self.player_owner_for_host_object(source) == Some(source_player_id)
                    && self.player_owner_for_host_object(target) == Some(target_player_id)
                    && source_player_id == target_player_id
            }
            (None, None) if source.team == target.team => {
                self.unique_player_id_for_team(source.team).is_some()
            }
            _ => false,
        }
    }

    /// C++ `VeterancyCrateCollide::isValidToExecute` pilot ownership gate.
    ///
    /// A pilot is a crate-like collide source, not an allied transport rider:
    /// the destination must have the **same controlling player**, not merely
    /// an Allied relationship.  `DISABLED_UNMANNED` commonly neutralizes a
    /// vehicle, so `apply_kill_pilot_unmanned` snapshots its exact owner ID
    /// before the visible team transfer.  A stale ID, a mixed owner-aware
    /// world, or a generic neutral target all fail closed.
    #[inline]
    pub fn pilot_recrew_controller_matches(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        if source_id == target_id {
            return false;
        }
        let Some(source) = self.host_object(source_id) else {
            return false;
        };
        let Some(target) = self.host_object(target_id) else {
            return false;
        };

        let source_owner = self.player_owner_for_host_object(source);
        let target_owner = match target.owner_player_id {
            Some(_) => self.player_owner_for_host_object(target),
            None if target.is_unmanned() => {
                target.status.crew.player_id.filter(|player_id| {
                    target
                        .status
                        .crew.team
                        .and_then(|owner_team| {
                            self.roster.players
                                .get(player_id)
                                .map(|player| (player, owner_team))
                        })
                        .is_some_and(|(player, owner_team)| {
                            player.is_alive && player.team == owner_team
                        })
                })
            }
            None => None,
        };

        if let (Some(source_owner), Some(target_owner)) = (source_owner, target_owner) {
            return source_owner == target_owner;
        }

        // Compatibility only for an entirely ownerless legacy fixture or
        // snapshot.  A neutral target needs a pre-neutralization team record;
        // neutral itself must never become an implicit ally.
        source.owner_player_id.is_none()
            && target.owner_player_id.is_none()
            && target.status.crew.player_id.is_none()
            && self.uses_legacy_team_ownership_fallback()
            && source.team != Team::Neutral
            && (target.team == source.team
                || (target.is_unmanned()
                    && target.team == Team::Neutral
                    && target.status.crew.team == Some(source.team)))
            && (self.roster.players.is_empty() || self.unique_player_id_for_team(source.team).is_some())
    }

    pub fn can_execute_pilot_recrew(&self, pilot_id: ObjectId, vehicle_id: ObjectId) -> bool {
        self.host_object(pilot_id)
            .zip(self.host_object(vehicle_id))
            .is_some_and(|(pilot, vehicle)| {
                pilot_id != vehicle_id
                    && vehicle.is_unmanned()
                    && Self::pilot_offered_levels(pilot).is_some()
                    && Self::can_receive_pilot_veterancy(vehicle)
                    && self.pilot_recrew_controller_matches(pilot_id, vehicle_id)
                    && self.vehicle_is_grounded_for_pilot(vehicle)
            })
    }

    /// ActionManager admits the authored pilot collision before capacity.
    pub(crate) fn can_execute_pilot_promotion(
        &self,
        pilot_id: ObjectId,
        vehicle_id: ObjectId,
    ) -> bool {
        self.pilot_promotion_levels(pilot_id, vehicle_id).is_some()
    }

    pub(in crate::game_logic) fn pilot_promotion_levels(
        &self,
        pilot_id: ObjectId,
        vehicle_id: ObjectId,
    ) -> Option<u8> {
        if pilot_id == vehicle_id {
            return None;
        }
        let pilot = self.host_object(pilot_id)?;
        let levels = Self::pilot_offered_levels(pilot)?;
        let owner = self.active_grounded_pilot_owner(pilot)?;
        let vehicle = self.host_object(vehicle_id)?;
        if self.pilot_promotion_target_controller(vehicle) != Some(owner)
            || !self.vehicle_is_grounded_for_pilot(vehicle)
        {
            return None;
        }
        Some(levels)
    }

    fn pilot_offered_levels(pilot: &Object) -> Option<u8> {
        use crate::game_logic::host_usa_pilot::pilot_levels_to_gain;

        if !pilot
            .get_template()
            .destruction.veterancy_crate_collide
            .as_ref()
            .is_some_and(|metadata| metadata.supports_pilot_recrew())
            || !pilot.is_alive()
        {
            return None;
        }
        let levels = pilot_levels_to_gain(pilot.veterancy.experience.level);
        (levels > 0).then_some(levels)
    }

    fn can_receive_pilot_veterancy(vehicle: &Object) -> bool {
        vehicle.is_kind_of(KindOf::Vehicle)
            && !vehicle.is_kind_of(KindOf::Dozer)
            && vehicle.is_alive()
            && vehicle.is_trainable()
            && vehicle.veterancy.experience.level != crate::game_logic::VeterancyLevel::Heroic
            && !vehicle.selected_locomotor_is_airborne()
    }

    pub(in crate::game_logic) fn vehicle_is_grounded_for_pilot(&self, vehicle: &Object) -> bool {
        let position = vehicle.get_position();
        let terrain_y = self.terrain_height_at(position).unwrap_or(0.0);
        !crate::game_logic::host_usa_pilot::is_significantly_above_terrain(position.y - terrain_y)
    }

    pub(crate) fn pilot_promotion_source_owner(&self, pilot: &Object) -> Option<u32> {
        Self::pilot_offered_levels(pilot)?;
        self.active_grounded_pilot_owner(pilot)
    }

    fn active_grounded_pilot_owner(&self, pilot: &Object) -> Option<u32> {
        if !pilot.has_ai_update_interface() || pilot.is_above_terrain() {
            return None;
        }
        self.player_owner_for_host_object(pilot)
    }

    pub(in crate::game_logic) fn pilot_promotion_target_controller(
        &self,
        vehicle: &Object,
    ) -> Option<u32> {
        // VeterancyCrateCollide::isValidToExecute does not reject
        // DISABLED_UNMANNED/UNDER_CONSTRUCTION/SOLD/SUBDUED targets. Those
        // are ActionManager Enter gates, not scan or collision gates. Neutral
        // control follows the controlling Player, not the Team faction label.
        if !Self::can_receive_pilot_veterancy(vehicle)
            || vehicle.is_kind_of(KindOf::Parachute)
            || !vehicle.has_ai_update_interface()
        {
            return None;
        }
        let owner = self.player_owner_for_host_object(vehicle)?;
        if self.roster.players.get(&owner).is_some_and(crate::game_logic::Player::is_reserved_neutral) {
            return None;
        }
        Some(owner)
    }

    pub(crate) fn pilot_promotion_target_owner(
        &self,
        vehicle: &Object,
        terrain_y: f32,
    ) -> Option<u32> {
        let owner = self.pilot_promotion_target_controller(vehicle)?;
        let height = vehicle.get_position().y - terrain_y;
        (!crate::game_logic::host_usa_pilot::is_significantly_above_terrain(height)).then_some(owner)
    }

    /// C++ `ActionManager::canEnterObject` unmanned branch (`:552-560`):
    /// any infantry that is not `KINDOF_REJECT_UNMANNED` may Enter a
    /// `DISABLED_UNMANNED` husk even when it has no transport capacity.
    /// Distinct from USA Pilot `VeterancyCrateCollide IsPilot` recrew.
    #[inline]
    pub fn can_execute_infantry_unmanned_recrew(
        &self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
    ) -> bool {
        if infantry_id == vehicle_id {
            return false;
        }
        let Some(infantry) = self.host_object(infantry_id) else {
            return false;
        };
        let Some(vehicle) = self.host_object(vehicle_id) else {
            return false;
        };
        infantry.is_alive()
            && infantry.is_kind_of(KindOf::Infantry)
            && infantry.can_move()
            && !infantry.status.under_construction
            && !infantry.is_kind_of(crate::game_logic::KindOf::RejectUnmanned)
            && vehicle.is_alive()
            && vehicle.is_unmanned()
            && !vehicle.status.under_construction
            && !vehicle.status.sold
    }

    /// C++ `OpenContain` relationship for normal Enter.  Ownership provenance
    /// is authoritative.  Team behavior survives solely for an unambiguous
    /// pair of ownerless legacy objects.  A one-sided/stale owner stays
    /// Neutral instead of inheriting a same-faction relationship.
    #[inline]
    pub fn normal_enter_relationship(
        &self,
        source: &Object,
        target: &Object,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;

        match (source.owner_player_id, target.owner_player_id) {
            (Some(source_player_id), Some(target_player_id))
                if self.player_owner_for_host_object(source) == Some(source_player_id)
                    && self.player_owner_for_host_object(target) == Some(target_player_id) =>
            {
                self.player_relationship(source_player_id, target_player_id)
            }
            (None, None)
                if self.unique_player_id_for_team(source.team).is_some()
                    && self.unique_player_id_for_team(target.team).is_some() =>
            {
                if source.team == target.team {
                    Relationship::Allies
                } else if source.team == Team::Neutral || target.team == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            }
            _ => Relationship::Neutral,
        }
    }

    /// C++ `ContainModuleInterface::getStealthUnitsContained` recount:
    /// occupants with `KINDOF_STEALTH_GARRISON` vs everyone else.
    pub fn stealth_garrison_occupant_counts(&self, target: &Object) -> (usize, usize) {
        if target.is_cave_style_container() {
            // CaveContain stores the roster in its tracker; it never calls
            // OpenContain::addToContainList's stealth counter update.
            return (0, self.economy.infrastructure.cave_system.contain_count(target.transit.passengers.cave_index));
        }
        let occupants = target.contained_unit_ids();
        let stealth = occupants
            .iter()
            .filter(|id| {
                self.host_object(**id)
                    .is_some_and(|occupant| occupant.is_kind_of(KindOf::StealthGarrison))
            })
            .count();
        (stealth, occupants.len().saturating_sub(stealth))
    }

    /// TransportContain::isValidContainerFor checks the first passenger
    /// of a parachute, although the wrapper itself is added to the roster.
    /// The caller owns the capacity policy for the requested door.
    pub(in crate::game_logic) fn transport_entry_slots(
        &self, rider: &Object, carrier: &Object,
    ) -> Option<usize> {
        let module = &carrier.thing().template.transport.contain_module;
        let checked = if rider.thing().template.transport.contain_module.kind
            == crate::game_logic::ContainModuleKind::Parachute
            && let Some(&child) = rider.contained_unit_ids().first()
        {
            self.host_object(child)?
        } else {
            rider
        };
        if !module.kind_masks_admit(checked.kind_of_cpp_mask())
            || !carrier.allows_normal_enter_for_relationship(self.normal_enter_relationship(checked, carrier))
            || (carrier.normal_enter_requires_exact_controller()
                && !self.normal_enter_controller_matches(checked, carrier))
        {
            return None;
        }
        self.effective_transport_slot_count(checked.id).filter(|&slots| slots > 0)
    }

    /// C++ Object::getTransportSlotCount resolves special zero-slot
    /// containers through their passengers. Resolve IDs in this session and
    /// reject broken or cyclic containment rather than recursing indefinitely.
    pub(in crate::game_logic) fn effective_transport_slot_count(
        &self,
        object_id: ObjectId,
    ) -> Option<usize> {
        let object = self.host_object(object_id)?;
        if object.thing().template.transport.contain_module.kind
            != crate::game_logic::ContainModuleKind::Parachute
        {
            return Some(object.transport_slot_count());
        }

        let mut pending = vec![(object_id, false)];
        let mut active = std::collections::HashSet::new();
        let mut total = 0usize;
        while let Some((id, leaving)) = pending.pop() {
            if leaving {
                active.remove(&id);
                continue;
            }
            let object = self.host_object(id)?;
            if object.thing().template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::Parachute
            {
                if !active.insert(id) {
                    return None;
                }
                pending.push((id, true));
                pending.extend(
                    object
                        .contained_unit_ids()
                        .iter()
                        .map(|&child| (child, false)),
                );
            } else {
                total = total.checked_add(object.transport_slot_count())?;
            }
        }
        Some(total)
    }

    /// Remaining normal-Enter capacity before adding `unit_id`.
    ///
    /// Transports consume rider slots; garrisons and tunnels count bodies.
    /// Missing or invalid passengers are not silently treated as one slot.
    pub fn normal_enter_available_capacity_for(
        &self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> Option<usize> {
        let raw_target = target_id;
        let target_id = self.redirected_containment_owner(target_id);
        if raw_target == target_id
            && self
                .host_object(raw_target)
                .is_some_and(|object| object.is_overlord_style_container())
        {
            return None;
        }
        if unit_id == target_id {
            return None;
        }
        let unit = self.host_object(unit_id)?;
        let target = self.host_object(target_id)?;
        if !target.can_contain() || !target.supports_normal_enter() {
            return None;
        }

        if target.is_cave_style_container() {
            return Some(usize::from(
                self.economy.infrastructure.cave_system.has_capacity(target.transit.passengers.cave_index),
            ));
        }

        if target.is_tunnel_network_style_container() {
            // TunnelTracker::isValidContainerFor checks the shared count even
            // when this unit is already in the pool or a local roster is stale.
            return Some(usize::from(
                self.economy.infrastructure.tunnel_network.has_capacity(target.tunnel_system_key()),
            ));
        }

        if target.contained_unit_ids().contains(&unit_id) {
            // Retain the historical idempotent Enter behavior.  The caller
            // will not try to add the rider a second time.
            return Some(usize::MAX);
        }

        // RiderChangeContain deliberately does not price a replacement
        // against its occupied TransportContain slot.  C++ validates the
        // authored RiderN equivalence with CHECK_CAPACITY=false, ejects the
        // old rider, then boards the new one in one transaction.
        if target.supports_authored_rider_change_normal_enter() {
            return Some(if self.equivalent_rider_change_row(target, unit).is_some() {
                usize::MAX
            } else {
                0
            });
        }

        if target.normal_enter_uses_transport_slots() {
            let capacity = target.transport_capacity();
            if capacity == 0 {
                return None;
            }
            let mut slots_in_use = 0usize;
            for &occupant_id in target.contained_unit_ids() {
                let slots = self.effective_transport_slot_count(occupant_id)?;
                if slots == 0 {
                    return None;
                }
                slots_in_use = slots_in_use.checked_add(slots)?;
            }
            return capacity.checked_sub(slots_in_use);
        }

        // GarrisonContain uses body count, not passenger slot cost.
        let capacity = target.garrison_capacity();
        (capacity > 0)
            .then(|| capacity.checked_sub(target.contained_unit_ids().len()))
            .flatten()
    }

    /// C++ `isObjectShroudedForAction` (`ActionManager.cpp:76-102`).
    /// Human controlling player, impetus not `CMD_FROM_SCRIPT`, target
    /// `getShroudedStatus >= OBJECTSHROUD_FOGGED`. Live host is the player
    /// path, so command source is FromPlayer.
    pub(crate) fn is_object_shrouded_for_action(&self, source: &Object, target: &Object) -> bool {
        let Some(player_id) = self.player_owner_for_host_object(source) else {
            return false;
        };
        if !self.player_is_human(player_id) {
            return false;
        }
        // Leftover `Object::getShroudedStatus` (Object.cpp:1778-1788).
        if target.get_template().vision.always_visible || target.transit.contained_by.is_some() {
            return false;
        }
        let shroud_manager = self.services.world_services.shroud();
        let Ok(shroud) = shroud_manager.lock() else {
            return false;
        };
        match shroud.get_host_object_shroud_status(player_id, target.id.0) {
            Some(status) => (status as u8) >= (generals_sim::object::ObjectShroudStatus::Fogged as u8),
            None => false,
        }
    }

    /// ID wrapper so command-executor recrew can apply the same C++ gate.
    pub(crate) fn is_enter_target_shrouded_for_action(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        let Some(source) = self.host_object(source_id) else {
            return false;
        };
        let Some(target) = self.host_object(target_id) else {
            return false;
        };
        self.is_object_shrouded_for_action(source, target)
    }

    /// Resolve an enemy-only order against the current controllers, both at
    /// issue time and while approaching or preparing the ability.
    pub(crate) fn ability_target_is_enemy(&self, actor: ObjectId, target: ObjectId) -> bool {
        self.objects
            .get(&actor)
            .zip(self.objects.get(&target))
            .is_some_and(|(actor, target)| {
                self.ability_actor_target_relationship(actor, target)
                    == game_engine::common::game_common::Relationship::Enemies
            })
    }

    /// Shared by hijack, sabotage, and targeted special abilities.
    /// Live owned objects use the full Player/Team override chain through
    /// `object_relationship`; ownerless synthetic objects retain the historical
    /// faction-team fallback (same non-neutral team = allies, neutral = neutral,
    /// otherwise enemies).
    pub(crate) fn ability_actor_target_relationship(
        &self,
        actor: &Object,
        target: &Object,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;
        if actor.owner_player_id.is_some() && target.owner_player_id.is_some() {
            return self.object_relationship(actor, target);
        }
        if actor.team == target.team && actor.team != Team::Neutral {
            Relationship::Allies
        } else if actor.team == Team::Neutral || target.team == Team::Neutral {
            Relationship::Neutral
        } else {
            Relationship::Enemies
        }
    }

    /// Crate-collide execution gates that must still hold when the hijacker
    /// reaches the target. Unlike `canHijackVehicle`, the C++ collide path does
    /// not re-test fog/shroud here; visibility is an issue-time admission gate.
    pub(crate) fn hijack_execution_target_rejected(
        &self,
        hijacker_id: ObjectId,
        target: &Object,
    ) -> bool {
        let Some(hijacker) = self.objects.get(&hijacker_id) else {
            return true;
        };
        if !target.is_kind_of(KindOf::Vehicle) {
            return true;
        }
        if self.ability_actor_target_relationship(hijacker, target)
            != game_engine::common::game_common::Relationship::Enemies
        {
            return true;
        }
        crate::game_logic::host_car_bomb::hijack_target_rejected(target)
    }

    /// C++ `ActionManager::canHijackVehicle` (`ActionManager.cpp:829-887`):
    /// live, unshrouded, ENEMIES, KINDOF_VEHICLE, not AIRCRAFT/DRONE, and the
    /// `HijackedVehicleCrateCollide::wouldLikeToCollideWith` target vetoes.
    pub(crate) fn can_hijack_vehicle(&self, hijacker_id: ObjectId, target: &Object) -> bool {
        if !target.is_alive() {
            return false;
        }
        let Some(hijacker) = self.objects.get(&hijacker_id) else {
            return false;
        };
        // C++ ActionManager scans the actor's behavior modules for the
        // ConvertToHijackedVehicleCrateCollide collide module; the template
        // name is not part of the capability decision.
        if !hijacker
            .thing()
            .template
            .authors_behavior_module("ConvertToHijackedVehicleCrateCollide")
        {
            return false;
        }
        if self.is_object_shrouded_for_action(hijacker, target) {
            return false;
        }
        !self.hijack_execution_target_rejected(hijacker_id, target)
    }

    /// Authoritative C++ `ActionManager::canEnterObject(..., CHECK_CAPACITY)`
    /// subset used by normal player Enter.  Pilot recrew is intentionally
    /// handled by the specialized executor path before this generic container
    /// check.  Dock uses a different command path entirely.
    pub fn can_unit_enter_normal_target(&self, unit_id: ObjectId, target_id: ObjectId) -> bool {
        self.can_unit_enter_target_with_capacity(unit_id, target_id, true, false)
    }

    /// C++ `privateEnter`/`privateGetHealed` issue-time gate:
    /// `canEnterObject(..., DONT_CHECK_CAPACITY)` without script's shroud bypass.
    /// AIEnterState itself rechecks with `CHECK_CAPACITY` when the state opens.
    pub(crate) fn can_unit_enter_normal_target_without_capacity(
        &self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        self.can_unit_enter_target_with_capacity(unit_id, target_id, false, false)
    }

    /// SCRIPT privateEnter asks DONT_CHECK_CAPACITY and bypasses display shroud.
    pub(crate) fn can_unit_enter_script_target(
        &self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        self.can_unit_enter_target_with_capacity(unit_id, target_id, false, true)
    }

    pub(super) fn can_unit_enter_target_with_capacity(
        &self,
        unit_id: ObjectId,
        target_id: ObjectId,
        check_capacity: bool,
        from_script: bool,
    ) -> bool {
        if unit_id == target_id {
            return false;
        }
        let Some(unit) = self.host_object(unit_id) else {
            return false;
        };
        let Some(target) = self.host_object(target_id) else {
            return false;
        };

        // C++ ActionManager.cpp:519-521 — leftover can_enter_object.
        if !from_script && self.is_object_shrouded_for_action(unit, target) {
            return false;
        }

        // Admission still observes the requested outer object. Redirection
        // changes the contain interface, not the ActionManager target gates.
        if !target.is_alive()
            || target.status.under_construction
            || target.status.sold
            || target.is_subdued_disabled()
            || target.status.effectively_dead
        {
            return false;
        }
        let raw_target = target_id;
        let target_id = self.redirected_containment_owner(target_id);
        if raw_target == target_id
            && self
                .host_object(raw_target)
                .is_some_and(|object| object.is_overlord_style_container())
        {
            return false;
        }
        if unit_id == target_id {
            return false;
        }
        let Some(target) = self.host_object(target_id) else {
            return false;
        };

        // C++ GarrisonContain::isValidContainerFor — health <= 0 or
        // BODY_REALLYDAMAGED unless KINDOF_GARRISONABLE_UNTIL_DESTROYED.
        if target.is_garrison_contain() && !target.garrison_container_accepts_entry() {
            return false;
        }

        if !unit.is_alive()
            || !target.is_alive()
            || unit.status.under_construction
            || target.status.under_construction
            || unit.status.sold
            || target.status.sold
            || target.is_subdued_disabled()
            || unit.is_kind_of(KindOf::IgnoredInGui)
            || target.is_kind_of(KindOf::IgnoredInGui)
            || unit.is_kind_of(KindOf::Structure)
            || unit.is_kind_of(KindOf::Immobile)
            || ((check_capacity || target.normal_enter_uses_transport_slots())
                && unit.transport_slot_count() == 0)
            || unit.is_kind_of(KindOf::MobNexus)
            || target.status.effectively_dead
            || !target.can_contain()
            || !target.supports_normal_enter()
        {
            return false;
        }

        // C++ ActionManager.cpp:636-644 — HealContain is not a transport;
        // a unit at max health cannot enter barracks/hospital.
        if target
            .thing()
            .template
            .transport.contain_module
            .kind
            .is_heal_contain()
            && unit.active_body_ledger.health.current >= unit.active_body_ledger.health.maximum
        {
            return false;
        }

        let unit_in_tunnel = self.economy.infrastructure.tunnel_network.player_holding_unit(unit_id).is_some();
        if !unit.can_move() && !unit_in_tunnel {
            return false;
        }

        let is_cave = target.is_cave_style_container();
        let is_tunnel = target.is_tunnel_network_style_container();
        let relationship = self.normal_enter_relationship(unit, target);
        if !is_cave && !is_tunnel && !target.allows_normal_enter_for_relationship(relationship) {
            return false;
        }
        let same_controller = self.normal_enter_controller_matches(unit, target);
        if target.normal_enter_requires_exact_controller() && !same_controller {
            return false;
        }
        let mut skip_capacity_for_stealth_garrison = false;

        if is_cave {
            if unit.is_kind_of(KindOf::Aircraft)
                || (!same_controller
                    && (self.economy.infrastructure.cave_system.contain_count(target.transit.passengers.cave_index) > 0
                        || target.is_faction_structure()))
            {
                return false;
            }
        } else if is_tunnel {
            if unit.is_kind_of(KindOf::Aircraft)
                || (!same_controller
                    && (self
                        .economy.infrastructure.tunnel_network
                        .contain_count(target.tunnel_system_key())
                        > 0
                        || target.is_faction_structure()))
            {
                return false;
            }
        } else {
            match target.normal_enter_admission() {
                crate::game_logic::ContainAdmission::AnyMobile => {}
                crate::game_logic::ContainAdmission::InfantryOnly => {
                    if !unit.is_kind_of(KindOf::Infantry) && !self.host_object_is_hero(unit) {
                        return false;
                    }
                }

                crate::game_logic::ContainAdmission::InfantryOrVehicle => {
                    if unit.is_kind_of(KindOf::Aircraft) {
                        return false;
                    }
                }
                crate::game_logic::ContainAdmission::MoneyHackerOnly => {
                    if !unit.is_kind_of(KindOf::MoneyHacker) {
                        return false;
                    }
                }
                crate::game_logic::ContainAdmission::Unsupported => return false,
            }

            // Leftover OpenContain::is_valid_container_for KindOf algebra.
            // Forbid HUGE_VEHICLE rejects Overlord/Helix without fail-closing
            // infantry / ordinary vehicle Enter.
            if !target
                .thing()
                .template
                .transport.contain_module
                .kind_masks_admit(unit.kind_of_cpp_mask())
            {
                return false;
            }
            if target.is_combat_chinook_style_container()
                && !crate::game_logic::host_combat_chinook::combat_chinook_allows_rider(
                    unit.is_kind_of(KindOf::Infantry),
                    unit.is_kind_of(KindOf::Vehicle),
                    unit.is_kind_of(KindOf::Aircraft),
                    unit.is_kind_of(KindOf::HugeVehicle),
                )
            {
                return false;
            }

            // C++ ActionManager.cpp:656-675: a different player may Enter a
            // non-faction container when every occupant is KINDOF_STEALTH_GARRISON.
            // Mixed / regular occupants and faction structures still reject.
            // Stealth-only also skips CHECK_CAPACITY (kick-out happens on arrive).
            skip_capacity_for_stealth_garrison = false;

            if !same_controller {
                let (stealth, non_stealth) = self.stealth_garrison_occupant_counts(target);
                if non_stealth > 0 || target.is_faction_structure() {
                    return false;
                }
                if stealth > 0 && non_stealth == 0 {
                    skip_capacity_for_stealth_garrison = true;
                }
            }

            // C++ resolves each RiderN template and compares equivalence.
            if target.supports_authored_rider_change_normal_enter()
                && self.equivalent_rider_change_row(target, unit).is_none()
            {
                return false;
            }
        }
        if !check_capacity || skip_capacity_for_stealth_garrison {
            return true;
        }

        let Some(available) = self.normal_enter_available_capacity_for(unit_id, target_id) else {
            return false;
        };
        if available == usize::MAX {
            return true;
        }
        if target.normal_enter_uses_transport_slots() {
            available >= unit.transport_slot_count()
        } else {
            available > 0
        }
    }

    /// Whether both objects have exact player provenance. Only this condition
    /// may override a legacy faction relationship: a player-owned object facing
    /// a neutral/map object must retain its existing neutral handling.
    #[inline]
    pub fn has_object_ownership_provenance(&self, source: &Object, target: &Object) -> bool {
        source.owner_player_id.is_some() && target.owner_player_id.is_some()
    }

    /// Whether this host world is an old, wholly ownerless snapshot.  Faction
    /// may stand in for a controlling player only in this compatibility case;
    /// a mixed owner-aware world must never turn two same-faction slots into
    /// the same controller.
    #[inline]
    pub fn uses_legacy_team_ownership_fallback(&self) -> bool {
        self.objects
            .registered_values()
            .all(|object| object.owner_player_id.is_none())
    }

    /// C++ `PartitionFilterHordeMember::allow` AlliesOnly (`HordeUpdate.cpp:77-79`).
    /// Owned objects use `Player::getRelationship == ALLIES`. Ownerless synthetic
    /// worlds keep same-faction equality so existing residual tests still horde.
    pub fn horde_allies_only(
        &self,
        a_owner: Option<u32>,
        a_team: Team,
        b_owner: Option<u32>,
        b_team: Team,
    ) -> bool {
        use game_engine::common::game_common::Relationship;
        match (a_owner, b_owner) {
            (Some(a), Some(b)) => self.player_relationship(a, b) == Relationship::Allies,
            (None, None) if self.uses_legacy_team_ownership_fallback() => {
                a_team != Team::Neutral && a_team == b_team
            }
            _ => false,
        }
    }
}
