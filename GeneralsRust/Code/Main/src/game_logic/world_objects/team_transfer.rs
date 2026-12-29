//! Receiving Object::setTeam and Object::defect. Team identity is session-local;
//! release the roster borrow before running capture and containment callbacks.
use super::super::*;

use crate::{lock_factory, read_or_recover, write_or_recover};

/// Owned continuation data: no Team guard survives into callbacks.
pub(super) struct HostNeutralTeam {
    pub(super) team: Team,
    pub(super) owner: u32,
    pub(super) name: String,
    pub(super) identity: u32,
}

/// The already committed team transition whose Object callbacks are running.
pub(in crate::game_logic) struct ObjectCapture {
    pub actor: generals_sim::object::ActorHandle,
    pub destination: u32,
    pub old_owner: Option<u32>,
    pub new_owner: u32,
}

/// Synchronous owning-world adapter for the sim membership executor. No team
/// or object guard is retained across capture/containment callbacks.
struct OwnedTeamMembershipHost<'w, 'e> {
    world: &'w mut GameLogic,
    effects: &'w mut crate::game_logic::ScriptPresentationEffects<'e>,
    // The executor finishes a switch before visiting the next produced mine.
    // A reentrant capture gets its own host, so one live birth is sufficient.
    member: Option<generals_sim::object::ActorHandle>,
    voice: Option<(String, Vec3)>,
}

impl<'w, 'e> OwnedTeamMembershipHost<'w, 'e> {
    fn new(
        world: &'w mut GameLogic,
        effects: &'w mut crate::game_logic::ScriptPresentationEffects<'e>,
    ) -> Self {
        Self {
            world,
            effects,
            member: None,
            voice: None,
        }
    }

    fn observe(&mut self, id: u32) -> Option<&Object> {
        if self.member.as_ref().is_none_or(|actor| actor.id().0 != id) {
            self.member = self.world.objects.handle(ObjectId(id));
        }
        self.world.objects.resolve(self.member.as_ref()?)
    }

    fn current(&self, id: u32) -> bool {
        self.member
            .as_ref()
            .is_some_and(|actor| actor.id().0 == id && self.world.objects.resolve(actor).is_some())
    }

    fn current_mut(&mut self, id: u32) -> Option<&mut Object> {
        let actor = self.member.as_ref().filter(|actor| actor.id().0 == id)?;
        self.world.objects.resolve_mut(actor)
    }
}

impl generals_sim::team_membership::TeamMembershipHost for OwnedTeamMembershipHost<'_, '_> {
    fn membership_object_facts(
        &mut self,
        object_id: u32,
    ) -> Option<generals_sim::team_membership::TeamMembershipObjectFacts> {
        let object = self.observe(object_id)?;
        Some(generals_sim::team_membership::TeamMembershipObjectFacts {
            current_team: object.identity.team_instance_id,
            owner: object.owner_player_id,
            faction: object.team,
            has_ai_update_interface: object.has_ai_update_interface(),
        })
    }

    fn team_controller(&mut self, team: u32) -> Option<u32> {
        let factory = lock_factory(&self.world.team_factory);
        factory
            .instances()
            .find_by_id(team)
            .and_then(|team| read_or_recover(&team).get_controlling_player_id())
    }

    fn inactive_controller_resolution(
        &mut self,
        controller: u32,
    ) -> generals_sim::team_membership::TeamMembershipInactiveResolution {
        use generals_sim::team_membership::TeamMembershipInactiveResolution as Resolution;
        match self.world.inactive_controller_neutral_team(controller) {
            Ok(Some(neutral)) => Resolution::RedirectToNeutral(neutral.identity),
            Ok(None) => Resolution::UseRequested,
            Err(error) => {
                log::error!("Cannot resolve receiving Team transfer: {error}");
                Resolution::Reject
            }
        }
    }

    fn destination_facts(
        &mut self,
        team: u32,
    ) -> Option<generals_sim::team_membership::TeamMembershipDestination> {
        let factory = lock_factory(&self.world.team_factory);
        let team_handle = factory.instances().find_by_id(team)?;
        let selected = read_or_recover(&team_handle);
        let name = selected.get_name().as_str().to_owned();
        let owner = selected.get_controlling_player_id()?;
        let player = self.world.roster.players.get(&owner)?;
        let prototype = factory.find_team_prototype(&name)?;
        let priority = prototype.get_attack_priority_name().as_str();
        let attack_priority =
            if !priority.is_empty() && self.world.rules.combat_priorities.contains_key(priority) {
                Some(priority.to_owned())
            } else {
                None
            };
        Some(generals_sim::team_membership::TeamMembershipDestination {
            team,
            name,
            owner,
            faction: player.team,
            ai_profile: Some(generals_sim::team_membership::TeamMembershipAiProfile {
                attitude: prototype.get_initial_team_attitude(),
                attack_priority,
            }),
        })
    }

    fn team_instance_exists(&mut self, team: u32) -> bool {
        let factory = lock_factory(&self.world.team_factory);
        factory.instances().find_by_id(team).is_some()
    }

    fn unbound_cleanup_teams(&mut self, _object_id: u32, destination: u32) -> Vec<u32> {
        let factory = lock_factory(&self.world.team_factory);
        factory
            .instances()
            .snapshot()
            .into_iter()
            .filter_map(|team| {
                let id = read_or_recover(&team).get_id();
                (id != destination).then_some(id)
            })
            .collect()
    }

    fn remove_roster_member(&mut self, object_id: u32, team: u32) -> bool {
        let factory = lock_factory(&self.world.team_factory);
        let Some(team) = factory.instances().find_by_id(team) else {
            return false;
        };
        let mut team = write_or_recover(&team);
        let present = team.has_member(object_id);
        team.remove_member(object_id);
        present
    }

    fn becoming_team_member(&mut self, object_id: u32, entering: bool) {
        self.world
            .adjust_object_team_energy(ObjectId(object_id), entering);
        // C++ Player::becomingTeamMember (Player.cpp:1050-1061): power is
        // adjusted first, then active battle-plan bonuses are added on entry
        // or inverted/removed on departure.
        if entering {
            // Player.cpp:1039-1048 runs before battle-plan bonuses. Even a
            // new team with the same controller restarts the deposit clock.
            self.world.auto_deposit_joined_team(ObjectId(object_id));
            self.world
                .apply_battle_plan_bonuses_for_object(ObjectId(object_id));
        } else {
            self.world
                .remove_battle_plan_bonuses_for_object(ObjectId(object_id));
        }
    }

    fn bind_object_team(
        &mut self,
        object_id: u32,
        destination: &generals_sim::team_membership::TeamMembershipDestination,
    ) {
        let Some(object) = self.current_mut(object_id) else {
            return;
        };
        object.identity.team_instance_id = Some(destination.team);
        object.identity.team_instance_name = destination.name.clone();
        object.team = destination.faction;
        object.display.appearance.team_color = destination.faction.get_color();
        object.owner_player_id = Some(destination.owner);
    }

    fn prepend_roster_member(&mut self, object_id: u32, team: u32) -> bool {
        let factory = lock_factory(&self.world.team_factory);
        let Some(team) = factory.instances().find_by_id(team) else {
            return false;
        };
        let mut team = write_or_recover(&team);
        let joined = !team.has_member(object_id);
        team.add_member(object_id);
        joined
    }

    fn apply_team_ai_profile(
        &mut self,
        object_id: u32,
        profile: &generals_sim::team_membership::TeamMembershipAiProfile,
    ) {
        let Some(object) = self.current_mut(object_id) else {
            return;
        };
        if object.has_ai_update_interface() {
            object.set_ai_attitude_i8(profile.attitude as i8);
            if let Some(priority) = profile.attack_priority.as_ref() {
                object.orders.attack_priority_set = Some(priority.clone());
            }
        }
    }

    fn drawable_changed_team(&mut self, object_id: u32) {
        if let Some(object) = self.current_mut(object_id) {
            object.apply_fake_building_terrain_decal();
        }
    }

    fn capture_fanout(
        &mut self,
        object_id: u32,
        old: &generals_sim::team_membership::TeamMembershipObjectFacts,
        destination: &generals_sim::team_membership::TeamMembershipDestination,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(actor) = self
            .member
            .as_ref()
            .filter(|actor| actor.id().0 == object_id)
        else {
            return Err(generals_sim::GameLogicError::InvalidObject(object_id));
        };
        self.world.on_capture_object_owned_with_effects(
            ObjectId(object_id),
            old.faction,
            destination.faction,
            old.owner != Some(destination.owner),
            &mut *self.effects,
            Some(ObjectCapture {
                actor: actor.clone(),
                destination: destination.team,
                old_owner: old.owner,
                new_owner: destination.owner,
            }),
        )
    }

    fn membership_transition_continues(&mut self, object_id: u32, destination: u32) -> bool {
        self.current_mut(object_id)
            .is_some_and(|object| object.identity.team_instance_id == Some(destination))
    }

    fn has_radar_data(&mut self, object_id: u32) -> bool {
        self.world.view.radar.contains_object(object_id)
    }

    fn refresh_radar_membership(&mut self, object_id: u32) {
        self.world.host_radar_remove_object(ObjectId(object_id));
        self.world
            .host_radar_add_object_with_effects(ObjectId(object_id), &mut *self.effects);
    }

    fn record_membership_ownership_change(
        &mut self,
        object_id: u32,
        destination: &generals_sim::team_membership::TeamMembershipDestination,
    ) {
        self.world.events.ownership_events.record(
            ObjectId(object_id),
            destination.faction,
            Some(destination.owner),
        );
    }
}

impl generals_sim::team_membership::TeamDefectionHost for OwnedTeamMembershipHost<'_, '_> {
    fn defection_object_facts(
        &mut self,
        object_id: u32,
    ) -> Option<generals_sim::team_membership::TeamDefectionObjectFacts> {
        let object = self.observe(object_id)?;
        let voice = object
            .thing()
            .template
            .audio
            .voice_defect
            .clone()
            .map(|event| (event, object.get_position()));
        let facts = generals_sim::team_membership::TeamDefectionObjectFacts {
            contained: object.transit.contained_by.is_some(),
            under_construction: object.status.under_construction,
            sold: object.status.sold,
            owner: object.owner_player_id,
            has_voice_defect: voice.is_some(),
        };
        self.voice = voice;
        Some(facts)
    }

    fn default_team_for_player(&mut self, player: u32) -> Option<u32> {
        self.world.host_default_team_id(player)
    }

    fn player_exists(&mut self, player: u32) -> bool {
        self.world.roster.players.contains_key(&player)
    }

    fn cancel_and_refund_all_production(&mut self, object_id: u32) {
        self.world.cancel_all_production(ObjectId(object_id));
    }

    fn player_is_playable_side(&mut self, player: u32) -> bool {
        self.world.player_is_playable_side(player)
    }

    fn try_infiltration_event(&mut self, object_id: u32) {
        self.world.try_infiltration_event(ObjectId(object_id));
    }

    fn begin_undetected_defection(&mut self, object_id: u32, frames: u32) {
        let now = self.world.timing.frame;
        if let Some(object) = self.current_mut(object_id) {
            object.begin_undetected_defection(now, frames, true);
        }
    }

    fn maintain_partition_after_defection(&mut self, object_id: u32) -> bool {
        if !self.current(object_id) {
            return false;
        }
        let Some(object) = self.world.objects.get_mut(&ObjectId(object_id)) else {
            return false;
        };
        object.handle_partition_cell_maintenance_with_partition_owner(
            &mut self.world.partition_manager,
        );
        object.has_ai_update_interface()
    }

    fn stop_defection_movement(&mut self, object_id: u32) {
        if let Some(object) = self.world.objects.get_mut(&ObjectId(object_id)) {
            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.world.queued_audio_events,
            ));
            object.set_status_moving(false);
            object.set_status_attacking(false);
        }
    }

    fn defect_ai_idle(&mut self, object_id: u32) -> generals_sim::GameLogicResult<()> {
        self.world
            .set_ai_state_decision_aware_with_effects(
                ObjectId(object_id),
                AIState::Idle,
                &mut *self.effects,
            )
            .map(|_| ())
    }

    fn stop_defection_attack(&mut self, object_id: u32) {
        if !self.current(object_id) {
            return;
        }
        self.world.stop_attack_decision_aware(ObjectId(object_id));
    }

    fn clear_defection_target(&mut self, object_id: u32) {
        if !self.current(object_id) {
            return;
        }
        self.world.clear_target_decision_aware(ObjectId(object_id));
    }

    fn queue_defection_voice(&mut self, object_id: u32) {
        if let Some((event, position)) = self.voice.take().filter(|_| self.current(object_id)) {
            self.world.queue_audio_event(
                AudioEventRequest::new(&event)
                    .with_object(ObjectId(object_id))
                    .with_position(position)
                    .with_priority(180),
            );
        }
    }

    fn defection_drawable_available(&mut self, object_id: u32) -> bool {
        self.current(object_id)
            && self
                .world
                .objects
                .get(&ObjectId(object_id))
                .is_some_and(|object| {
                    self.world
                        .receiving_drawable_available(object, &*self.effects)
                })
    }

    fn present_defection_flash(&mut self, object_id: u32) {
        self.world.present_defection_flash(
            ObjectId(object_id),
            crate::game_logic::host_defection_helper::DefectionFlash::Selected,
        );
    }

    fn kick_out_capture_passengers(&mut self, object_id: u32) {
        if !self.current(object_id) {
            return;
        }
        self.world
            .on_defect_kick_passengers_owned_with_effects(ObjectId(object_id), &mut *self.effects);
    }

    fn defect_parked_units(
        &mut self,
        object_id: u32,
        destination: u32,
        frames: u32,
    ) -> generals_sim::GameLogicResult<()> {
        if !self.current(object_id) {
            return Ok(());
        }
        self.world.defect_parked_units_owned_with_effects(
            ObjectId(object_id),
            destination,
            frames,
            &mut *self.effects,
        )
    }

    fn ordered_object_ids(&mut self) -> Vec<u32> {
        if !self
            .member
            .as_ref()
            .is_some_and(|actor| self.world.objects.resolve(actor).is_some())
        {
            return Vec::new();
        }
        self.world
            .objects
            .ordered_ids()
            .iter()
            .map(|id| id.0)
            .collect()
    }

    fn object_is_produced_mine(&mut self, object_id: u32, producer: u32) -> bool {
        self.world
            .objects
            .get(&ObjectId(object_id))
            .is_some_and(|mine| {
                mine.is_kind_of(KindOf::Mine) && mine.work.producer_id == Some(ObjectId(producer))
            })
    }
}

impl GameLogic {
    /// ScriptActions and NeutronBlastBehavior hand an unmanned object to the
    /// receiving Neutral Team after finishing their own disable callbacks.
    pub(in crate::game_logic) fn transfer_unmanned_to_neutral_team(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(neutral) = self
            .roster.players
            .values()
            .filter(|player| player.is_reserved_neutral())
            .map(|player| player.id)
            .min()
        {
            let team = self.host_default_team_id(neutral).ok_or_else(|| {
                generals_sim::GameLogicError::Configuration(
                    "Neutral player has no default Team".into(),
                )
            })?;
            self.set_host_object_team_with_effects(id, team, effects)?;
        } else if let Some(object) = self.objects.get_mut(&id) {
            // Detached fixtures can run before map-side Teams are admitted.
            object.set_team_with_partition_owner(
                Team::Neutral,
                &mut self.events.ownership_events,
                &mut self.partition_manager,
            );
        }
        Ok(())
    }

    /// Validate the receiving-world team identities used by GarrisonContain's
    /// owner recalculation before OpenContain commits the occupant relationship.
    /// The actual transfer runs later, after GarrisonContain::onContaining has
    /// completed its station/pose work, preserving the C++ callback order.
    pub(in crate::game_logic) fn validate_garrison_owner_team_transfer(
        &self,
        container_id: ObjectId,
        arriving_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(container) = self.objects.get(&container_id) else {
            return Ok(());
        };
        if !container.is_garrison_contain() {
            return Ok(());
        }
        let controlling_unit = container
            .contained_unit_ids()
            .first()
            .copied()
            .unwrap_or(arriving_id);
        let Some(owner) = self
            .objects
            .get(&controlling_unit)
            .and_then(|object| object.owner_player_id)
        else {
            // C++ leaves the source Team unchanged when the first rider has no
            // controlling Player or default Team.
            return Ok(());
        };
        let invalid = |reason: &str| generals_sim::GameLogicError::Configuration(reason.into());
        // GarrisonContain::recalcApparentControllingPlayer only changes the
        // source Team when the controlling Player exposes a default Team.
        // A missing default is an authored/runtime no-switch case; a present
        // but unresolvable identity remains an invalid receiving-world state.
        if self
            .roster.players
            .get(&owner)
            .ok_or_else(|| invalid("Garrison rider controller is missing"))?
            .default_team_id
            .is_none()
        {
            return Ok(());
        }
        let default_team = self
            .host_default_team_id(owner)
            .ok_or_else(|| invalid("Garrison rider has no receiving default Team"))?;
        let destination = self
            .inactive_controller_neutral_team(owner)?
            .map(|neutral| neutral.identity)
            .unwrap_or(default_team);
        let factory = self
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
        let team = factory
            .instances()
            .find_by_id(destination)
            .ok_or_else(|| invalid("Garrison destination Team is absent from receiving factory"))?;
        let selected = team
            .read()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
        let name = selected.get_name().as_str();
        if factory.find_team_prototype(name).is_none()
            || selected
                .get_controlling_player_id()
                .is_none_or(|controller_id| !self.roster.players.contains_key(&controller_id))
        {
            return Err(invalid(
                "Garrison destination Team lacks receiving controller or prototype",
            ));
        }
        Ok(())
    }

    pub(super) fn inactive_controller_neutral_team(
        &self,
        owner: u32,
    ) -> generals_sim::GameLogicResult<Option<HostNeutralTeam>> {
        let invalid = |reason: &str| generals_sim::GameLogicError::Configuration(reason.into());
        let player = self
            .roster.players
            .get(&owner)
            .ok_or_else(|| invalid("requested Team controller is missing"))?;
        // Player.cpp:3923, shared by semantic birth and subsequent Team changes.
        if player.is_active() {
            return Ok(None);
        }
        let mut neutrals = self
            .roster.players
            .values()
            .filter(|player| player.is_reserved_neutral());
        let neutral = neutrals.next().ok_or_else(|| {
            invalid("inactive controller requires the receiving reserved neutral Player")
        })?;
        if neutrals.next().is_some() {
            return Err(invalid(
                "inactive controller has ambiguous reserved neutral Players",
            ));
        }
        let name = self.default_host_team_instance_name(Some(neutral.id), neutral.team);
        let factory = self
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
        let instance = factory
            .instances()
            .first_for_prototype(&name)
            .ok_or_else(|| {
                invalid("inactive controller requires an admitted neutral default Team")
            })?;
        let instance = instance
            .read()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
        if instance.get_name().as_str() != name
            || instance.get_controlling_player_id() != Some(neutral.id)
        {
            return Err(invalid(
                "neutral Team does not belong to the receiving neutral Player",
            ));
        }
        Ok(Some(HostNeutralTeam {
            team: neutral.team,
            owner: neutral.id,
            name,
            identity: instance.get_id(),
        }))
    }
    pub(crate) fn host_default_team_id(&self, player_id: u32) -> Option<u32> {
        let player = self.roster.players.get(&player_id)?;
        let identity = player.default_team_id?;
        let expected_name = self.default_host_team_instance_name(Some(player_id), player.team);
        let expected_owner = player.script_identity()?;
        let factory = lock_factory(&self.team_factory);
        let instance = factory.instances().find_by_id(identity)?;
        let instance = read_or_recover(&instance);
        if instance.get_name().as_str() != expected_name
            || instance.get_controlling_player_id() != Some(player_id)
        {
            return None;
        }
        let prototype = factory.find_team_prototype(&expected_name)?;
        let belongs_to_player = prototype.get_owner_name().as_str() == expected_owner
            && factory.controller_owns_prototype(player_id, &prototype);
        belongs_to_player.then_some(identity)
    }

    /// Team.cpp:1447: exact self, team override, player override, receiving
    /// player's relationship. Never call Core's ambient PlayerList fallback.
    pub(in crate::game_logic) fn host_team_relationship(
        &self,
        source: u32,
        target: u32,
    ) -> Option<game_engine::common::game_common::Relationship> {
        let factory = lock_factory(&self.team_factory);
        let source_team = factory.instances().find_by_id(source)?;
        let target_team = factory.instances().find_by_id(target)?;
        drop(factory);
        let source_team = read_or_recover(&source_team);
        let (relation, target_owner) = if source == target {
            (
                source_team.override_relationship_with_team(&source_team),
                source_team.get_controlling_player_id()?,
            )
        } else {
            let target_team = read_or_recover(&target_team);
            (
                source_team.override_relationship_with_team(&target_team),
                target_team.get_controlling_player_id()?,
            )
        };
        if let Some(relation) = relation {
            return Some(relation);
        }
        let source_owner = source_team.get_controlling_player_id()?;
        drop(source_team);
        let player = self.roster.players.get(&source_owner)?;
        if let Some(relation) = player
            .team_relationship_override(target)
            .or_else(|| player.map_relationship(target_owner))
        {
            return Some(relation);
        }
        Some(self.player_relationship(source_owner, target_owner))
    }

    #[cfg(test)]
    /// Object.cpp:806–903. Membership is observable before onCapture. The
    /// numeric no-op keeps sibling instances distinct even with one controller.
    pub(in crate::game_logic) fn set_host_object_team(
        &mut self,
        id: ObjectId,
        requested: u32,
    ) -> generals_sim::GameLogicResult<bool> {
        self.set_host_object_team_with_effects(id, requested, &mut Default::default())
    }

    pub(crate) fn set_host_object_team_with_effects(
        &mut self,
        id: ObjectId,
        requested: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let mut host = OwnedTeamMembershipHost::new(self, effects);
        generals_sim::team_membership::execute_team_membership_switch(
            &mut host, id.0, requested, false,
        )
    }

    /// Object.cpp:6111–6220. Defect has stronger admission gates and before/
    /// after-switch effects than a direct team assignment.
    #[cfg(test)]
    pub(in crate::game_logic) fn defect_host_object(
        &mut self,
        id: ObjectId,
        destination: u32,
        frames: u32,
    ) -> bool {
        self.defect_host_object_with_effects(id, destination, frames, &mut Default::default())
            .expect("valid defect test fixture")
    }

    pub(in crate::game_logic) fn defect_host_object_with_effects(
        &mut self,
        id: ObjectId,
        destination: u32,
        frames: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let mut host = OwnedTeamMembershipHost::new(self, effects);
        generals_sim::team_membership::execute_team_defection(&mut host, id.0, destination, frames)
    }
}

#[cfg(test)]
mod membership_birth_tests {
    use super::*;
    use generals_sim::team_membership::TeamMembershipHost;

    #[test]
    fn replaced_subject_is_not_rebound_while_next_mine_gets_its_own_identity() {
        let mut world = GameLogic::new();
        let actor = ObjectId(41);
        let mine = ObjectId(42);
        let object = |id| Object::new(ThingTemplate::new("Transfer"), id, Team::USA);
        world.objects.insert(actor, object(actor));
        world.objects.insert(mine, object(mine));
        let mut effects = Default::default();
        let mut host = OwnedTeamMembershipHost::new(&mut world, &mut effects);
        assert!(host.membership_object_facts(actor.0).is_some());
        // Even putting the same object (and drawable) back starts a new lifetime.
        let previous = host.world.objects.remove(&actor).unwrap();
        host.world.objects.insert(actor, previous);
        assert!(host.current_mut(actor.0).is_none());
        assert!(host.membership_object_facts(actor.0).is_none());
        assert!(host.membership_object_facts(mine.0).is_some());
        assert!(host.current(mine.0));
    }
}
