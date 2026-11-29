//! Object death notification decisions that are independent of object storage.
//!
//! Concrete team lookup, interpreter loans, script execution, and every object
//! mutation remain host effects. This module owns the portable C++
//! `Object::onDie` → `Team::notifyTeamOfObjectDeath` decision order: the dying
//! object must still be the admitted death instance, its exact resident team
//! must resolve, and only a non-empty executable script name is run
//! synchronously for that team.

use crate::GameLogicResult;
use crate::team::TeamID;
use generals_game_domain::primitives::ObjectID;

/// Host-observed death and membership facts for the object entering onDie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectDeathNotificationFacts {
    /// Exact team instance bound to the object at the notification boundary.
    pub current_team: Option<TeamID>,
    /// The object birth whose death started is still the installed object.
    ///
    /// C++ uses object pointers, so replacement under the same numeric ID is
    /// impossible. Rust hosts prove this pointer-equivalent admission fact
    /// explicitly after reentrant Die/spawner callbacks.
    pub exact_instance_live: bool,
    /// The admitted Object::onDie callback has started for this birth.
    pub on_die_started: bool,
}

/// Host-resolved script callback facts for one exact team instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamObjectDeathScript {
    pub name: String,
    pub controlling_player: Option<u32>,
}

/// Owning-world surface for the synchronous object-death team notification.
pub trait ObjectDeathNotificationHost {
    /// Read the dying object's current exact membership without retargeting or
    /// creating a same-name team.
    fn object_death_notification_facts(
        &mut self,
        object_id: ObjectID,
    ) -> Option<ObjectDeathNotificationFacts>;

    /// Resolve the script configured on this exact team instance. `None`
    /// means the instance no longer exists; an empty name means its template
    /// has no unit-destroyed script.
    fn team_object_death_script(&mut self, team: TeamID) -> Option<TeamObjectDeathScript>;

    /// Execute the script synchronously with the exact team as its calling
    /// team and the team controller as its current player. Interpreter borrowing
    /// and all script actions are host effects.
    fn run_team_object_death_script(
        &mut self,
        team: TeamID,
        script: &str,
        controlling_player: Option<u32>,
    ) -> GameLogicResult<()>;
}

/// C++ script lookup performs no work for an empty string or `"<none>"`.
pub fn executable_team_object_death_script(name: &str) -> bool {
    !name.is_empty() && name != "<none>"
}

/// Execute the portable portion of C++ `Object::onDie` team notification.
///
/// Returns true only when the synchronous script invocation was admitted. The
/// caller remains responsible for placing this phase after Die modules,
/// radar/decal cleanup, spawner notification, and partition maintenance, and
/// before EVA, idle-worker, and reconstruction notifications.
pub fn execute_object_death_team_notification<H>(
    host: &mut H,
    object_id: ObjectID,
) -> GameLogicResult<bool>
where
    H: ObjectDeathNotificationHost + ?Sized,
{
    let Some(facts) = host.object_death_notification_facts(object_id) else {
        return Ok(false);
    };
    if !facts.exact_instance_live || !facts.on_die_started {
        return Ok(false);
    }
    let Some(team) = facts.current_team else {
        return Ok(false);
    };
    let Some(script) = host.team_object_death_script(team) else {
        return Ok(false);
    };
    if !executable_team_object_death_script(&script.name) {
        return Ok(false);
    }
    host.run_team_object_death_script(team, &script.name, script.controlling_player)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        ObjectFacts(ObjectID),
        TeamFacts(TeamID),
        Run(TeamID, String, Option<u32>),
    }

    struct Host {
        objects: HashMap<ObjectID, ObjectDeathNotificationFacts>,
        scripts: HashMap<TeamID, Option<TeamObjectDeathScript>>,
        events: Vec<Event>,
    }

    impl Host {
        fn member(script: &str) -> Self {
            let mut objects = HashMap::new();
            objects.insert(
                11,
                ObjectDeathNotificationFacts {
                    current_team: Some(7),
                    exact_instance_live: true,
                    on_die_started: true,
                },
            );
            let mut scripts = HashMap::new();
            scripts.insert(
                7,
                Some(TeamObjectDeathScript {
                    name: script.into(),
                    controlling_player: Some(3),
                }),
            );
            Self {
                objects,
                scripts,
                events: Vec::new(),
            }
        }
    }

    impl ObjectDeathNotificationHost for Host {
        fn object_death_notification_facts(
            &mut self,
            object_id: ObjectID,
        ) -> Option<ObjectDeathNotificationFacts> {
            self.events.push(Event::ObjectFacts(object_id));
            self.objects.get(&object_id).copied()
        }

        fn team_object_death_script(&mut self, team: TeamID) -> Option<TeamObjectDeathScript> {
            self.events.push(Event::TeamFacts(team));
            self.scripts.get(&team).cloned().flatten()
        }

        fn run_team_object_death_script(
            &mut self,
            team: TeamID,
            script: &str,
            controlling_player: Option<u32>,
        ) -> GameLogicResult<()> {
            self.events
                .push(Event::Run(team, script.into(), controlling_player));
            Ok(())
        }
    }

    #[test]
    fn resident_team_script_runs_after_exact_object_and_team_resolution() {
        let mut host = Host::member("OnMemberDeath");

        assert!(execute_object_death_team_notification(&mut host, 11).unwrap());
        assert_eq!(
            host.events,
            [
                Event::ObjectFacts(11),
                Event::TeamFacts(7),
                Event::Run(7, "OnMemberDeath".into(), Some(3)),
            ]
        );
    }

    #[test]
    fn missing_or_incomplete_death_admission_never_resolves_the_team() {
        let mut host = Host::member("OnMemberDeath");
        assert!(!execute_object_death_team_notification(&mut host, 99).unwrap());
        assert_eq!(host.events, [Event::ObjectFacts(99)]);

        for (exact_instance_live, on_die_started) in [(false, true), (true, false)] {
            let mut host = Host::member("OnMemberDeath");
            host.objects.insert(
                11,
                ObjectDeathNotificationFacts {
                    current_team: Some(7),
                    exact_instance_live,
                    on_die_started,
                },
            );
            assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
            assert_eq!(host.events, [Event::ObjectFacts(11)]);
        }
    }

    #[test]
    fn empty_and_none_script_names_are_cpp_noops() {
        for name in ["", "<none>"] {
            let mut host = Host::member(name);
            assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
            assert_eq!(
                host.events,
                [Event::ObjectFacts(11), Event::TeamFacts(7)],
                "script name {name:?} must stop before execution"
            );
        }
        assert!(executable_team_object_death_script("OnMemberDeath"));
    }

    #[test]
    fn absent_team_or_absent_script_facts_do_not_execute() {
        let mut host = Host::member("OnMemberDeath");
        host.objects.insert(
            11,
            ObjectDeathNotificationFacts {
                current_team: None,
                exact_instance_live: true,
                on_die_started: true,
            },
        );
        assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
        assert_eq!(host.events, [Event::ObjectFacts(11)]);

        let mut host = Host::member("OnMemberDeath");
        host.scripts.insert(7, None);
        assert!(!execute_object_death_team_notification(&mut host, 11).unwrap());
        assert_eq!(host.events, [Event::ObjectFacts(11), Event::TeamFacts(7)]);
    }
}
