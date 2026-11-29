//! Team membership switching and defection effect ordering.
//!
//! Concrete object, roster, player-power, capture-module, containment,
//! production, radar, drawable, partition, and audio mutations remain host
//! effects. This module owns the C++ Object::setOrRestoreTeam/Object::defect
//! decision order and invokes those effects synchronously on one owning world.

use crate::GameLogicResult;
use crate::team::{AttitudeType, TeamID};
use generals_game_domain::Team;
use generals_game_domain::primitives::ObjectID;

/// Host-observed object membership facts before a team switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamMembershipObjectFacts {
    pub current_team: Option<TeamID>,
    pub owner: Option<u32>,
    pub faction: Team,
    pub has_ai_update_interface: bool,
}

/// Resolved AI profile carried by the destination Team prototype.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMembershipAiProfile {
    pub attitude: AttitudeType,
    pub attack_priority: Option<String>,
}

/// Validated destination facts needed for the committed object binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamMembershipDestination {
    pub team: TeamID,
    pub name: String,
    pub owner: u32,
    pub faction: Team,
    pub ai_profile: Option<TeamMembershipAiProfile>,
}

/// Result of the C++ Object::setTeam inactive-controller normalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamMembershipInactiveResolution {
    UseRequested,
    RedirectToNeutral(TeamID),
    Reject,
}

/// Owning-world effects needed by the membership-switch executor.
pub trait TeamMembershipHost {
    fn membership_object_facts(&mut self, object_id: ObjectID)
    -> Option<TeamMembershipObjectFacts>;

    fn team_controller(&mut self, team: TeamID) -> Option<u32>;

    fn inactive_controller_resolution(
        &mut self,
        controller: u32,
    ) -> TeamMembershipInactiveResolution;

    fn destination_facts(&mut self, team: TeamID) -> Option<TeamMembershipDestination>;

    fn team_instance_exists(&mut self, team: TeamID) -> bool;

    /// Compatibility cleanup rows for objects that have no object-to-team
    /// backpointer but still occur in stale Rust fixture rosters.
    fn unbound_cleanup_teams(&mut self, object_id: ObjectID, destination: TeamID) -> Vec<TeamID>;

    /// Remove one roster link. Returns whether the object was present.
    fn remove_roster_member(&mut self, object_id: ObjectID, team: TeamID) -> bool;

    /// C++ Player::becomingTeamMember. The host performs power, ownership,
    /// battle-plan, capture-bonus, and idle-worker effects.
    fn becoming_team_member(&mut self, object_id: ObjectID, entering: bool);

    fn bind_object_team(&mut self, object_id: ObjectID, destination: &TeamMembershipDestination);

    /// Prepend if absent, preserving an existing member's position. Returns
    /// whether this call newly admitted the object.
    fn prepend_roster_member(&mut self, object_id: ObjectID, team: TeamID) -> bool;

    fn apply_team_ai_profile(&mut self, object_id: ObjectID, profile: &TeamMembershipAiProfile);

    fn drawable_changed_team(&mut self, object_id: ObjectID);

    fn capture_fanout(
        &mut self,
        object_id: ObjectID,
        old: &TeamMembershipObjectFacts,
        destination: &TeamMembershipDestination,
    ) -> GameLogicResult<()>;

    /// Capture/containment effects may reenter membership or destroy the
    /// object. The host proves that the originally committed object birth is
    /// still bound to the same destination before radar/UI continuation.
    fn membership_transition_continues(&mut self, object_id: ObjectID, destination: TeamID)
    -> bool;

    fn has_radar_data(&mut self, object_id: ObjectID) -> bool;
    fn refresh_radar_membership(&mut self, object_id: ObjectID);

    fn record_membership_ownership_change(
        &mut self,
        object_id: ObjectID,
        destination: &TeamMembershipDestination,
    );
}

/// Execute the team-to-team portion of C++ Object::setOrRestoreTeam.
///
/// The executor deliberately interleaves host effects instead of freezing a
/// batch plan: capture and containment callbacks may reenter membership. The
/// destination is validated before the first roster mutation, matching the
/// existing receiving-world admission contract.
pub fn execute_team_membership_switch<H>(
    host: &mut H,
    object_id: ObjectID,
    requested: TeamID,
    restoring: bool,
) -> GameLogicResult<bool>
where
    H: TeamMembershipHost + ?Sized,
{
    let Some(object) = host.membership_object_facts(object_id) else {
        return Ok(false);
    };
    let Some(requested_controller) = host.team_controller(requested) else {
        return Ok(false);
    };
    let destination_id = match host.inactive_controller_resolution(requested_controller) {
        TeamMembershipInactiveResolution::UseRequested => requested,
        TeamMembershipInactiveResolution::RedirectToNeutral(neutral) => neutral,
        TeamMembershipInactiveResolution::Reject => return Ok(false),
    };
    if object.current_team == Some(destination_id) {
        return Ok(true);
    }
    let Some(destination) = host.destination_facts(destination_id) else {
        return Ok(false);
    };

    let departure_teams = if let Some(old_team) = object.current_team {
        if host.team_instance_exists(old_team) {
            vec![old_team]
        } else {
            Vec::new()
        }
    } else {
        host.unbound_cleanup_teams(object_id, destination_id)
    };

    let mut left_previous = false;
    for team in departure_teams {
        left_previous |= host.remove_roster_member(object_id, team);
    }
    if left_previous && object.current_team.is_some() {
        host.becoming_team_member(object_id, false);
    }

    host.bind_object_team(object_id, &destination);
    let joined = host.prepend_roster_member(object_id, destination_id);
    if joined {
        host.becoming_team_member(object_id, true);
    }

    if object.has_ai_update_interface {
        if let Some(profile) = destination.ai_profile.as_ref() {
            host.apply_team_ai_profile(object_id, profile);
        }
    }
    host.drawable_changed_team(object_id);

    if object.current_team.is_some() && !restoring {
        host.capture_fanout(object_id, &object, &destination)?;
        if !host.membership_transition_continues(object_id, destination_id) {
            return Ok(true);
        }
    }

    if host.has_radar_data(object_id) {
        host.refresh_radar_membership(object_id);
    }
    if object.owner != Some(destination.owner) || object.faction != destination.faction {
        host.record_membership_ownership_change(object_id, &destination);
    }
    Ok(true)
}

/// Host-observed defection admission facts. Voice content itself stays host
/// data; the bool only records whether C++ would queue the template voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamDefectionObjectFacts {
    pub contained: bool,
    pub under_construction: bool,
    pub sold: bool,
    pub owner: Option<u32>,
    pub has_voice_defect: bool,
}

/// Owning-world effects needed by Object::defect in addition to the nested
/// membership switch.
pub trait TeamDefectionHost: TeamMembershipHost {
    fn defection_object_facts(&mut self, object_id: ObjectID) -> Option<TeamDefectionObjectFacts>;
    fn default_team_for_player(&mut self, player: u32) -> Option<TeamID>;
    fn player_exists(&mut self, player: u32) -> bool;
    fn cancel_and_refund_all_production(&mut self, object_id: ObjectID);
    fn player_is_playable_side(&mut self, player: u32) -> bool;
    fn try_infiltration_event(&mut self, object_id: ObjectID);
    fn begin_undetected_defection(&mut self, object_id: ObjectID, frames: u32);

    /// Maintain partition cells after the switch and report whether the live
    /// object has an AI interface at that point.
    fn maintain_partition_after_defection(&mut self, object_id: ObjectID) -> bool;
    fn stop_defection_movement(&mut self, object_id: ObjectID);
    fn defect_ai_idle(&mut self, object_id: ObjectID) -> GameLogicResult<()>;
    fn stop_defection_attack(&mut self, object_id: ObjectID);
    fn clear_defection_target(&mut self, object_id: ObjectID);

    fn queue_defection_voice(&mut self, object_id: ObjectID);
    fn defection_drawable_available(&mut self, object_id: ObjectID) -> bool;
    fn present_defection_flash(&mut self, object_id: ObjectID);
    fn kick_out_capture_passengers(&mut self, object_id: ObjectID);
    fn defect_parked_units(
        &mut self,
        object_id: ObjectID,
        destination: TeamID,
        frames: u32,
    ) -> GameLogicResult<()>;

    fn ordered_object_ids(&mut self) -> Vec<ObjectID>;
    fn object_is_produced_mine(&mut self, object_id: ObjectID, producer: ObjectID) -> bool;
}

/// Execute C++ Object::defect around the nested full membership switch.
pub fn execute_team_defection<H>(
    host: &mut H,
    object_id: ObjectID,
    destination: TeamID,
    frames: u32,
) -> GameLogicResult<bool>
where
    H: TeamDefectionHost + ?Sized,
{
    let Some(object) = host.defection_object_facts(object_id) else {
        return Ok(false);
    };
    if object.contained || object.under_construction || object.sold {
        return Ok(false);
    }
    let Some(old_owner) = object.owner else {
        return Ok(false);
    };
    let Some(default_team) = host.default_team_for_player(old_owner) else {
        return Ok(false);
    };
    if default_team == destination {
        return Ok(false);
    }
    let Some(new_owner) = host
        .team_controller(destination)
        .filter(|owner| host.player_exists(*owner))
    else {
        return Ok(false);
    };

    host.cancel_and_refund_all_production(object_id);
    if host.player_is_playable_side(old_owner) && host.player_is_playable_side(new_owner) {
        host.try_infiltration_event(object_id);
    }
    host.begin_undetected_defection(object_id, frames);

    if !execute_team_membership_switch(host, object_id, destination, false)? {
        return Ok(false);
    }

    let has_ai = host.maintain_partition_after_defection(object_id);
    if has_ai {
        host.stop_defection_movement(object_id);
        host.defect_ai_idle(object_id)?;
        host.stop_defection_attack(object_id);
        host.clear_defection_target(object_id);
    }
    if object.has_voice_defect {
        host.queue_defection_voice(object_id);
    }
    if host.defection_drawable_available(object_id) {
        host.present_defection_flash(object_id);
    }
    host.kick_out_capture_passengers(object_id);
    host.defect_parked_units(object_id, destination, frames)?;

    for candidate in host.ordered_object_ids() {
        if host.object_is_produced_mine(candidate, object_id) {
            execute_team_membership_switch(host, candidate, destination, false)?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Facts(ObjectID),
        Controller(TeamID),
        Inactive(u32),
        Destination(TeamID),
        Exists(TeamID),
        Cleanup(ObjectID, TeamID),
        Remove(ObjectID, TeamID),
        Departing(ObjectID),
        Bind(ObjectID, TeamID),
        Prepend(ObjectID, TeamID),
        Arriving(ObjectID),
        Ai(ObjectID, i32, Option<String>),
        Drawable(ObjectID),
        Capture(ObjectID, TeamID),
        Continues(ObjectID, TeamID),
        RadarQuery(ObjectID),
        RadarRefresh(ObjectID),
        Ownership(ObjectID, u32),
        DefectFacts(ObjectID),
        DefaultTeam(u32),
        PlayerExists(u32),
        CancelProduction(ObjectID),
        Playable(u32),
        Infiltration(ObjectID),
        BeginDefection(ObjectID, u32),
        Partition(ObjectID),
        StopMove(ObjectID),
        AiIdle(ObjectID),
        StopAttack(ObjectID),
        ClearTarget(ObjectID),
        Voice(ObjectID),
        DrawableAvailable(ObjectID),
        Flash(ObjectID),
        Kick(ObjectID),
        Parked(ObjectID),
        OrderedIds,
        MineFact(ObjectID, ObjectID),
    }

    #[derive(Clone)]
    struct Row {
        facts: TeamMembershipObjectFacts,
        defect: TeamDefectionObjectFacts,
        mine_producer: Option<ObjectID>,
    }

    struct Host {
        rows: HashMap<ObjectID, Row>,
        controllers: HashMap<TeamID, u32>,
        factions: HashMap<TeamID, Team>,
        rosters: HashMap<TeamID, Vec<ObjectID>>,
        defaults: HashMap<u32, TeamID>,
        players: HashSet<u32>,
        playable: HashSet<u32>,
        inactive_redirects: HashMap<u32, TeamID>,
        radar: HashSet<ObjectID>,
        events: Vec<Event>,
        continue_transition: bool,
    }

    impl Host {
        fn new(object: ObjectID, old_team: TeamID, destination: TeamID) -> Self {
            let mut host = Self {
                rows: HashMap::from([(
                    object,
                    Row {
                        facts: TeamMembershipObjectFacts {
                            current_team: Some(old_team),
                            owner: Some(1),
                            faction: Team::USA,
                            has_ai_update_interface: true,
                        },
                        defect: TeamDefectionObjectFacts {
                            contained: false,
                            under_construction: false,
                            sold: false,
                            owner: Some(1),
                            has_voice_defect: true,
                        },
                        mine_producer: None,
                    },
                )]),
                controllers: HashMap::from([(old_team, 1), (destination, 2)]),
                factions: HashMap::from([(old_team, Team::USA), (destination, Team::China)]),
                rosters: HashMap::from([(old_team, vec![object]), (destination, Vec::new())]),
                defaults: HashMap::from([(1, old_team)]),
                players: HashSet::from([1, 2]),
                playable: HashSet::from([1, 2]),
                inactive_redirects: HashMap::new(),
                radar: HashSet::from([object]),
                events: Vec::new(),
                continue_transition: true,
            };
            host.rows.get_mut(&object).unwrap().facts.owner = Some(1);
            host
        }

        fn destination(&self, team: TeamID) -> Option<TeamMembershipDestination> {
            Some(TeamMembershipDestination {
                team,
                name: format!("team{team}"),
                owner: *self.controllers.get(&team)?,
                faction: *self.factions.get(&team)?,
                ai_profile: Some(TeamMembershipAiProfile {
                    attitude: AttitudeType::Aggressive,
                    attack_priority: Some("Priority".into()),
                }),
            })
        }
    }

    impl TeamMembershipHost for Host {
        fn membership_object_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<TeamMembershipObjectFacts> {
            self.events.push(Event::Facts(object_id));
            self.rows.get(&object_id).map(|row| row.facts)
        }

        fn team_controller(&mut self, team: TeamID) -> Option<u32> {
            self.events.push(Event::Controller(team));
            self.controllers.get(&team).copied()
        }

        fn inactive_controller_resolution(
            &mut self,
            controller: u32,
        ) -> TeamMembershipInactiveResolution {
            self.events.push(Event::Inactive(controller));
            self.inactive_redirects
                .get(&controller)
                .copied()
                .map(TeamMembershipInactiveResolution::RedirectToNeutral)
                .unwrap_or(TeamMembershipInactiveResolution::UseRequested)
        }

        fn destination_facts(&mut self, team: TeamID) -> Option<TeamMembershipDestination> {
            self.events.push(Event::Destination(team));
            self.destination(team)
        }

        fn team_instance_exists(&mut self, team: TeamID) -> bool {
            self.events.push(Event::Exists(team));
            self.rosters.contains_key(&team)
        }

        fn unbound_cleanup_teams(
            &mut self,
            object_id: ObjectID,
            destination: TeamID,
        ) -> Vec<TeamID> {
            self.events.push(Event::Cleanup(object_id, destination));
            self.rosters
                .keys()
                .copied()
                .filter(|team| *team != destination)
                .collect()
        }

        fn remove_roster_member(&mut self, object_id: ObjectID, team: TeamID) -> bool {
            self.events.push(Event::Remove(object_id, team));
            let roster = self.rosters.entry(team).or_default();
            let present = roster.contains(&object_id);
            roster.retain(|id| *id != object_id);
            present
        }

        fn becoming_team_member(&mut self, object_id: ObjectID, entering: bool) {
            self.events.push(if entering {
                Event::Arriving(object_id)
            } else {
                Event::Departing(object_id)
            });
        }

        fn bind_object_team(
            &mut self,
            object_id: ObjectID,
            destination: &TeamMembershipDestination,
        ) {
            self.events.push(Event::Bind(object_id, destination.team));
            if let Some(row) = self.rows.get_mut(&object_id) {
                row.facts.current_team = Some(destination.team);
                row.facts.owner = Some(destination.owner);
                row.facts.faction = destination.faction;
            }
        }

        fn prepend_roster_member(&mut self, object_id: ObjectID, team: TeamID) -> bool {
            self.events.push(Event::Prepend(object_id, team));
            let roster = self.rosters.entry(team).or_default();
            let joined = !roster.contains(&object_id);
            if joined {
                roster.insert(0, object_id);
            }
            joined
        }

        fn apply_team_ai_profile(
            &mut self,
            object_id: ObjectID,
            profile: &TeamMembershipAiProfile,
        ) {
            self.events.push(Event::Ai(
                object_id,
                profile.attitude as i32,
                profile.attack_priority.clone(),
            ));
        }

        fn drawable_changed_team(&mut self, object_id: ObjectID) {
            self.events.push(Event::Drawable(object_id));
        }

        fn capture_fanout(
            &mut self,
            object_id: ObjectID,
            _old: &TeamMembershipObjectFacts,
            destination: &TeamMembershipDestination,
        ) -> GameLogicResult<()> {
            self.events
                .push(Event::Capture(object_id, destination.team));
            Ok(())
        }

        fn membership_transition_continues(
            &mut self,
            object_id: ObjectID,
            destination: TeamID,
        ) -> bool {
            self.events.push(Event::Continues(object_id, destination));
            self.continue_transition
        }

        fn has_radar_data(&mut self, object_id: ObjectID) -> bool {
            self.events.push(Event::RadarQuery(object_id));
            self.radar.contains(&object_id)
        }

        fn refresh_radar_membership(&mut self, object_id: ObjectID) {
            self.events.push(Event::RadarRefresh(object_id));
        }

        fn record_membership_ownership_change(
            &mut self,
            object_id: ObjectID,
            destination: &TeamMembershipDestination,
        ) {
            self.events
                .push(Event::Ownership(object_id, destination.owner));
        }
    }

    impl TeamDefectionHost for Host {
        fn defection_object_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<TeamDefectionObjectFacts> {
            self.events.push(Event::DefectFacts(object_id));
            self.rows.get(&object_id).map(|row| row.defect)
        }

        fn default_team_for_player(&mut self, player: u32) -> Option<TeamID> {
            self.events.push(Event::DefaultTeam(player));
            self.defaults.get(&player).copied()
        }

        fn player_exists(&mut self, player: u32) -> bool {
            self.events.push(Event::PlayerExists(player));
            self.players.contains(&player)
        }

        fn cancel_and_refund_all_production(&mut self, object_id: ObjectID) {
            self.events.push(Event::CancelProduction(object_id));
        }

        fn player_is_playable_side(&mut self, player: u32) -> bool {
            self.events.push(Event::Playable(player));
            self.playable.contains(&player)
        }

        fn try_infiltration_event(&mut self, object_id: ObjectID) {
            self.events.push(Event::Infiltration(object_id));
        }

        fn begin_undetected_defection(&mut self, object_id: ObjectID, frames: u32) {
            self.events.push(Event::BeginDefection(object_id, frames));
        }

        fn maintain_partition_after_defection(&mut self, object_id: ObjectID) -> bool {
            self.events.push(Event::Partition(object_id));
            self.rows
                .get(&object_id)
                .is_some_and(|row| row.facts.has_ai_update_interface)
        }

        fn stop_defection_movement(&mut self, object_id: ObjectID) {
            self.events.push(Event::StopMove(object_id));
        }

        fn defect_ai_idle(&mut self, object_id: ObjectID) -> GameLogicResult<()> {
            self.events.push(Event::AiIdle(object_id));
            Ok(())
        }

        fn stop_defection_attack(&mut self, object_id: ObjectID) {
            self.events.push(Event::StopAttack(object_id));
        }

        fn clear_defection_target(&mut self, object_id: ObjectID) {
            self.events.push(Event::ClearTarget(object_id));
        }

        fn queue_defection_voice(&mut self, object_id: ObjectID) {
            self.events.push(Event::Voice(object_id));
        }

        fn defection_drawable_available(&mut self, object_id: ObjectID) -> bool {
            self.events.push(Event::DrawableAvailable(object_id));
            true
        }

        fn present_defection_flash(&mut self, object_id: ObjectID) {
            self.events.push(Event::Flash(object_id));
        }

        fn kick_out_capture_passengers(&mut self, object_id: ObjectID) {
            self.events.push(Event::Kick(object_id));
        }

        fn defect_parked_units(
            &mut self,
            object_id: ObjectID,
            _destination: TeamID,
            _frames: u32,
        ) -> GameLogicResult<()> {
            self.events.push(Event::Parked(object_id));
            Ok(())
        }

        fn ordered_object_ids(&mut self) -> Vec<ObjectID> {
            self.events.push(Event::OrderedIds);
            let mut ids: Vec<_> = self.rows.keys().copied().collect();
            ids.sort_unstable();
            ids
        }

        fn object_is_produced_mine(&mut self, object_id: ObjectID, producer: ObjectID) -> bool {
            self.events.push(Event::MineFact(object_id, producer));
            self.rows
                .get(&object_id)
                .is_some_and(|row| row.mine_producer == Some(producer))
        }
    }

    #[test]
    fn membership_switch_interleaves_roster_binding_capture_and_radar_in_cpp_order() {
        let mut host = Host::new(7, 11, 22);

        assert!(execute_team_membership_switch(&mut host, 7, 22, false).unwrap());

        let position = |needle: &Event| {
            host.events
                .iter()
                .position(|event| event == needle)
                .unwrap()
        };
        assert!(position(&Event::Remove(7, 11)) < position(&Event::Departing(7)));
        assert!(position(&Event::Departing(7)) < position(&Event::Bind(7, 22)));
        assert!(position(&Event::Bind(7, 22)) < position(&Event::Prepend(7, 22)));
        assert!(position(&Event::Prepend(7, 22)) < position(&Event::Arriving(7)));
        assert!(
            position(&Event::Arriving(7)) < position(&Event::Ai(7, 2, Some("Priority".into())))
        );
        assert!(
            position(&Event::Ai(7, 2, Some("Priority".into()))) < position(&Event::Drawable(7))
        );
        assert!(position(&Event::Drawable(7)) < position(&Event::Capture(7, 22)));
        assert!(position(&Event::Capture(7, 22)) < position(&Event::Continues(7, 22)));
        assert!(position(&Event::Continues(7, 22)) < position(&Event::RadarRefresh(7)));
        assert!(position(&Event::RadarRefresh(7)) < position(&Event::Ownership(7, 2)));
        assert_eq!(host.rosters[&11], Vec::<ObjectID>::new());
        assert_eq!(host.rosters[&22], vec![7]);
    }

    #[test]
    fn exact_team_is_a_noop_before_destination_validation_or_effects() {
        let mut host = Host::new(7, 11, 22);
        assert!(execute_team_membership_switch(&mut host, 7, 11, false).unwrap());
        assert!(
            !host
                .events
                .iter()
                .any(|event| matches!(event, Event::Destination(_)))
        );
        assert!(
            !host
                .events
                .iter()
                .any(|event| matches!(event, Event::Capture(_, _)))
        );
    }

    #[test]
    fn capture_reentry_skips_radar_and_ownership_continuation() {
        let mut host = Host::new(7, 11, 22);
        host.continue_transition = false;
        assert!(execute_team_membership_switch(&mut host, 7, 22, false).unwrap());
        assert!(host.events.contains(&Event::Capture(7, 22)));
        assert!(
            !host
                .events
                .iter()
                .any(|event| matches!(event, Event::RadarRefresh(_)))
        );
        assert!(
            !host
                .events
                .iter()
                .any(|event| matches!(event, Event::Ownership(_, _)))
        );
    }

    #[test]
    fn defection_requires_admission_before_production_refund() {
        let mut host = Host::new(7, 11, 22);
        host.players.remove(&2);
        assert!(!execute_team_defection(&mut host, 7, 22, 9).unwrap());
        assert!(
            !host
                .events
                .iter()
                .any(|event| matches!(event, Event::CancelProduction(_)))
        );
    }

    #[test]
    fn defection_wraps_membership_and_scans_produced_mines_after_capture_effects() {
        let mut host = Host::new(7, 11, 22);
        host.rows.insert(
            3,
            Row {
                facts: TeamMembershipObjectFacts {
                    current_team: Some(11),
                    owner: Some(1),
                    faction: Team::USA,
                    has_ai_update_interface: false,
                },
                defect: TeamDefectionObjectFacts {
                    contained: false,
                    under_construction: false,
                    sold: false,
                    owner: Some(1),
                    has_voice_defect: false,
                },
                mine_producer: Some(7),
            },
        );
        host.rosters.get_mut(&11).unwrap().push(3);

        assert!(execute_team_defection(&mut host, 7, 22, 9).unwrap());

        let position = |needle: &Event| {
            host.events
                .iter()
                .position(|event| event == needle)
                .unwrap()
        };
        assert!(position(&Event::CancelProduction(7)) < position(&Event::Infiltration(7)));
        assert!(position(&Event::Infiltration(7)) < position(&Event::BeginDefection(7, 9)));
        assert!(position(&Event::BeginDefection(7, 9)) < position(&Event::Bind(7, 22)));
        assert!(position(&Event::Bind(7, 22)) < position(&Event::Partition(7)));
        assert!(position(&Event::Partition(7)) < position(&Event::AiIdle(7)));
        assert!(position(&Event::AiIdle(7)) < position(&Event::Voice(7)));
        assert!(position(&Event::Voice(7)) < position(&Event::Flash(7)));
        assert!(position(&Event::Flash(7)) < position(&Event::Kick(7)));
        assert!(position(&Event::Kick(7)) < position(&Event::Parked(7)));
        assert!(position(&Event::Parked(7)) < position(&Event::OrderedIds));
        assert!(position(&Event::MineFact(3, 7)) < position(&Event::Bind(3, 22)));
        assert_eq!(host.rosters[&22], vec![3, 7]);
    }
}
