//! Immutable allegiance-change observations owned by the receiving match.
//! Canonical transfer and callbacks stay synchronous; presentation only observes.

use super::{ObjectId, Team};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostOwnerEvent {
    pub object: ObjectId,
    pub team: Team,
    /// Exact controlling player when the transfer came through a player-aware
    /// host path. `None` preserves legacy team-only transfer semantics.
    pub owner_player_id: Option<u32>,
}

#[derive(Debug, Default)]
pub struct OwnershipEvents {
    pending: Vec<HostOwnerEvent>,
    completed: Vec<HostOwnerEvent>,
}
impl OwnershipEvents {
    pub fn record(&mut self, object: ObjectId, team: Team, owner_player_id: Option<u32>) {
        self.pending.push(HostOwnerEvent {
            object,
            team,
            owner_player_id,
        });
    }
    pub(crate) fn complete_boundary(&mut self) {
        self.completed.append(&mut self.pending);
    }
    pub(crate) fn take_completed(&mut self) -> Vec<HostOwnerEvent> {
        std::mem::take(&mut self.completed)
    }
    pub(crate) fn clear(&mut self) {
        self.pending.clear();
        self.completed.clear();
    }
}

#[cfg(test)]
mod owned_receipt_tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};
    use crate::presentation_frame::{PresentationEvent, PresentationFrame};
    use glam::Vec3;

    fn world() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Original", true));
        world.add_player(Player::new(1, Team::USA, "SameFaction", false));
        world.add_player(Player::new(2, Team::GLA, "Captured", false));
        let mut template = ThingTemplate::new("OwnershipReceiptInfantry");
        template
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Attackable)
            .set_health(100.0);
        world.definitions.templates.insert(template.name.clone(), template);
        let object = world
            .create_object_for_player("OwnershipReceiptInfantry", 0, Vec3::ZERO)
            .unwrap();
        (world, object)
    }
    #[test]
    fn actual_same_faction_and_enemy_transfers_keep_receiver_fifo_and_saved_allegiance() {
        let (mut owner, object) = world();
        let (mut peer, peer_object) = world();
        assert_eq!(object, peer_object);
        let initial = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
        let starting_actor = initial.objects.iter().find(|row| row.id == object).unwrap();
        assert_eq!(starting_actor.owner_player_id, Some(0));
        assert!(initial.is_owned_by_local(starting_actor));
        assert!(owner.transfer_object_to_player(object, 1).unwrap());
        assert_eq!(owner.host_object(object).unwrap().team, Team::USA);
        assert_eq!(owner.host_object(object).unwrap().owner_player_id, Some(1));
        owner.events.ownership_events.complete_boundary();
        assert!(peer.transfer_object_to_player(peer_object, 2).unwrap());
        peer.events.ownership_events.complete_boundary();
        assert_eq!(peer.events.ownership_events.take_completed().len(), 1);
        peer.reset();
        assert!(owner.transfer_object_to_player(object, 2).unwrap());
        assert_eq!(owner.host_object(object).unwrap().team, Team::GLA);
        assert_eq!(owner.host_object(object).unwrap().owner_player_id, Some(2));
        owner.events.ownership_events.complete_boundary();
        assert!(owner.transfer_object_to_player(object, 2).unwrap());
        owner.events.ownership_events.complete_boundary();
        let builder = crate::save_load::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&owner).unwrap();
        let (mut peer, peer_object) = world();
        assert!(peer.transfer_object_to_player(peer_object, 1).unwrap());
        builder.restore_from_snapshot(&snapshot, &mut peer).unwrap();
        assert!(peer.events.ownership_events.take_completed().is_empty());
        assert_eq!(peer.host_object(object).unwrap().owner_player_id, Some(2));
        assert_eq!(peer.host_object(object).unwrap().team, Team::GLA);
        let frame = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
        let adopted = frame.objects.iter().find(|row| row.id == object).unwrap();
        assert_eq!(adopted.owner_player_id, Some(2));
        assert!(!frame.is_owned_by_local(adopted));
        assert_eq!(starting_actor.owner_player_id, Some(0));
        let changes = frame
            .events
            .iter()
            .filter_map(|event| match event {
                PresentationEvent::OwnerChanged { id, team } => Some((*id, *team)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(changes, vec![(object, Team::USA), (object, Team::GLA)]);
        let next = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
        assert!(
            !next
                .events
                .iter()
                .any(|event| matches!(event, PresentationEvent::OwnerChanged { .. }))
        );
        assert!(peer.transfer_object_to_player(object, 0).unwrap());
        assert_eq!(peer.host_object(object).unwrap().owner_player_id, Some(0));
        assert_eq!(owner.host_object(object).unwrap().owner_player_id, Some(2));
    }
    #[test]
    fn team_only_transfer_publishes_faction_and_clears_controller() {
        let (mut world, id) = world();
        let before = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let (actor, events, partition) = world.host_object_ownership_partition_mut(id).unwrap();
        actor.set_team_with_partition_owner(Team::GLA, events, partition);
        assert_eq!(actor.owner_player_id, None);
        assert_eq!(actor.team, Team::GLA);

        world.complete_presentation_observations();
        let after = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let published = after.objects.iter().find(|row| row.id == id).unwrap();
        assert_eq!(published.owner_player_id, None);
        assert_eq!(published.team, Team::GLA);
        assert_eq!(before.objects[0].owner_player_id, Some(0));
        assert!(after.events.iter().any(|event| matches!(
            event, PresentationEvent::OwnerChanged { id: changed, team: Team::GLA }
                if *changed == id
        )));
        let repeated = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        assert!(repeated.events.iter().all(|event| !matches!(event, PresentationEvent::OwnerChanged { .. })));
    }

    #[test]
    fn kill_pilot_body_neutralization_admits_only_the_receiving_owner() {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_usa_pilot::HostDeathType;
        use crate::game_logic::object::DamageHitContext;
        let (mut owner, _) = world();
        let (mut peer, _) = world();
        let mut template = ThingTemplate::new("OwnershipReceiptTank");
        template.add_kind_of(KindOf::Vehicle).set_health(200.0);
        owner
            .definitions.templates
            .insert(template.name.clone(), template.clone());
        peer.definitions.templates.insert(template.name.clone(), template);
        let tank = owner
            .create_object_for_player("OwnershipReceiptTank", 0, Vec3::ZERO)
            .unwrap();
        let peer_tank = peer
            .create_object_for_player("OwnershipReceiptTank", 0, Vec3::ZERO)
            .unwrap();
        assert_eq!(tank, peer_tank);
        let result = owner
            .apply_owned_damage(
                tank,
                1.0,
                None,
                DamageType::KillPilot,
                HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
            .unwrap();
        assert!(!result.unwrap().destroyed);
        let vehicle = owner.host_object(tank).unwrap();
        assert!(vehicle.is_unmanned());
        assert_eq!(vehicle.active_body_ledger.health.current, 200.0);
        assert_eq!(vehicle.team, Team::Neutral);
        assert_eq!(vehicle.owner_player_id, None);
        assert_eq!(peer.host_object(peer_tank).unwrap().team, Team::USA);
        peer.events.ownership_events.complete_boundary();
        assert!(peer.events.ownership_events.take_completed().is_empty());
        owner.events.ownership_events.complete_boundary();
        assert_eq!(
            owner.events.ownership_events.take_completed(),
            vec![HostOwnerEvent {
                object: tank,
                team: Team::Neutral,
                owner_player_id: None
            }]
        );
        assert!(owner.events.ownership_events.take_completed().is_empty());
    }
}
