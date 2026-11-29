//! Live team instance resolution at object/team boundaries.
//!
//! Concrete Team instances and object admission effects remain host-owned. This
//! module owns only the C++ identity rules for resolving a serialized or
//! type-erased team reference against the host's owning world.

use crate::team::TeamID;
use game_engine::common::thing::thing_factory::Team as ThingFactoryTeam;
use generals_game_domain::primitives::ObjectID;
use std::collections::HashSet;
use std::sync::Arc;

/// Read-only live-team lookup bound to one owning world.
///
/// Implementations answer with the exact live Team handle admitted in that
/// world. They must not resolve through a process-active compatibility factory.
pub trait TeamInstanceLookupHost {
    type LiveTeam;

    fn find_live_team_by_id(&self, team_id: TeamID) -> Option<Self::LiveTeam>;
}

/// C++ `ThingFactory::newObject` carries an optional type-erased team. Only a
/// present serialized identity is resolved; absent handles and absent identities
/// both mean "no team" before object creation begins.
pub fn resolve_object_creation_team<H>(
    team: Option<Arc<dyn ThingFactoryTeam>>,
    host: &H,
) -> Option<H::LiveTeam>
where
    H: TeamInstanceLookupHost + ?Sized,
{
    let team = team?;
    let team_id = team.team_id()?;
    host.find_live_team_by_id(team_id)
}

/// Read-only object admission queries needed by `Team::loadPostProcess`.
///
/// The implementation is bound to the receiving object table and exact Team
/// handle. It answers whether the object was already admitted to that exact
/// instance by object xfer/restore; it does not join the object to a team.
pub trait TeamRosterValidationHost {
    fn object_is_admitted_to_restored_team(&self, object_id: ObjectID) -> bool;
}

/// Pending member identities read by `Team::xfer` until object restore has
/// reconstructed the live roster (C++ `Team::m_xferMemberIDList`).
#[derive(Debug, Clone, Default)]
pub struct TeamRosterXfer {
    saved_member_ids: Vec<ObjectID>,
}

impl TeamRosterXfer {
    /// Replace the pending list after a Team xfer load. Save order and
    /// duplicates are wire data and are preserved verbatim until validation.
    pub fn replace_saved_member_ids(&mut self, saved_member_ids: Vec<ObjectID>) {
        self.saved_member_ids = saved_member_ids;
    }

    pub fn saved_member_ids(&self) -> &[ObjectID] {
        &self.saved_member_ids
    }

    /// C++ `Team::loadPostProcess` membership validation. Object restore owns
    /// admission; this only proves every saved ID is present in the live roster
    /// and admitted to the exact receiving Team. The pending list is cleared
    /// only after every saved identity validates.
    pub fn validate_restored_members(
        &mut self,
        team_id: TeamID,
        live_members: &[ObjectID],
        host: &dyn TeamRosterValidationHost,
    ) -> Result<(), String> {
        if self.saved_member_ids.is_empty() {
            return Ok(());
        }
        let members: HashSet<_> = live_members.iter().copied().collect();
        for &id in &self.saved_member_ids {
            if !members.contains(&id) || !host.object_is_admitted_to_restored_team(id) {
                return Err(format!("saved Object {id} is missing from Team {team_id}"));
            }
        }
        self.saved_member_ids.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::any::Any;
    use std::cell::RefCell;
    use std::collections::HashMap;

    struct WireTeam {
        id: Option<TeamID>,
    }

    impl ThingFactoryTeam for WireTeam {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn team_id(&self) -> Option<u32> {
            self.id
        }
    }

    #[derive(Default)]
    struct LookupHost {
        teams: HashMap<TeamID, usize>,
        calls: RefCell<Vec<TeamID>>,
    }

    impl TeamInstanceLookupHost for LookupHost {
        type LiveTeam = usize;

        fn find_live_team_by_id(&self, team_id: TeamID) -> Option<Self::LiveTeam> {
            self.calls.borrow_mut().push(team_id);
            self.teams.get(&team_id).copied()
        }
    }

    #[test]
    fn object_creation_team_resolution_only_looks_up_present_identity() {
        let host = LookupHost {
            teams: HashMap::from([(42, 7)]),
            calls: RefCell::new(Vec::new()),
        };

        assert_eq!(resolve_object_creation_team(None, &host), None);
        assert!(host.calls.borrow().is_empty());

        let idless = Arc::new(WireTeam { id: None });
        assert_eq!(resolve_object_creation_team(Some(idless), &host), None);
        assert!(host.calls.borrow().is_empty());

        let unknown = Arc::new(WireTeam { id: Some(9) });
        assert_eq!(resolve_object_creation_team(Some(unknown), &host), None);
        assert_eq!(*host.calls.borrow(), [9]);

        let known = Arc::new(WireTeam { id: Some(42) });
        assert_eq!(resolve_object_creation_team(Some(known), &host), Some(7));
        assert_eq!(*host.calls.borrow(), [9, 42]);
    }

    #[derive(Default)]
    struct AdmissionHost {
        admitted: HashSet<ObjectID>,
        calls: RefCell<Vec<ObjectID>>,
    }

    impl TeamRosterValidationHost for AdmissionHost {
        fn object_is_admitted_to_restored_team(&self, object_id: ObjectID) -> bool {
            self.calls.borrow_mut().push(object_id);
            self.admitted.contains(&object_id)
        }
    }

    #[test]
    fn roster_validation_preserves_saved_order_duplicates_and_clears_on_success() {
        let mut roster = TeamRosterXfer::default();
        roster.replace_saved_member_ids(vec![7, 8, 7]);
        let host = AdmissionHost {
            admitted: HashSet::from([7, 8]),
            calls: RefCell::new(Vec::new()),
        };

        roster
            .validate_restored_members(42, &[8, 7], &host)
            .unwrap();

        assert_eq!(*host.calls.borrow(), [7, 8, 7]);
        assert!(roster.saved_member_ids().is_empty());
    }

    #[test]
    fn roster_validation_rejects_unadmitted_or_missing_members_without_clearing() {
        let mut roster = TeamRosterXfer::default();
        roster.replace_saved_member_ids(vec![9, 7]);
        let host = AdmissionHost {
            admitted: HashSet::from([7]),
            calls: RefCell::new(Vec::new()),
        };

        let error = roster
            .validate_restored_members(42, &[7], &host)
            .unwrap_err();

        assert_eq!(error, "saved Object 9 is missing from Team 42");
        assert!(host.calls.borrow().is_empty());
        assert_eq!(roster.saved_member_ids(), [9, 7]);

        roster.replace_saved_member_ids(vec![7]);
        let error = roster
            .validate_restored_members(42, &[7], &AdmissionHost::default())
            .unwrap_err();
        assert_eq!(error, "saved Object 7 is missing from Team 42");
        assert_eq!(roster.saved_member_ids(), [7]);
    }
}
