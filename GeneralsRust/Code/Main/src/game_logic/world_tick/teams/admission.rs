//! Receiving team identity, synchronous creation effects and membership lifetime.
//! C++ TeamFactory/ScriptActions/Object methods keep their original observation order.
use super::*;
use generals_sim::object_death::{
    ObjectDeathNotificationFacts, ObjectDeathNotificationHost, TeamObjectDeathScript,
};

/// Owning-world host effects for the sim-owned Object::onDie team notification
/// decision chain. Factory locking, interpreter loans, and script mutation stay here.
struct OwnedObjectDeathNotificationHost<'w, 'e, 'fx, 'x> {
    world: &'w mut GameLogic,
    interpreter: Option<crate::game_logic::ScriptExecution<'e>>,
    effects: &'fx mut crate::game_logic::ScriptPresentationEffects<'x>,
    admission: Option<(u64, u64)>,
}

impl ObjectDeathNotificationHost for OwnedObjectDeathNotificationHost<'_, '_, '_, '_> {
    fn object_death_notification_facts(
        &mut self,
        object_id: u32,
    ) -> Option<ObjectDeathNotificationFacts> {
        let object = self.world.objects.get(&ObjectId(object_id))?;
        let exact_instance_live = self.admission.is_none_or(|(birth, epoch)| {
            self.world
                .spawn_identity_matches(ObjectId(object_id), birth, epoch)
        });
        // A missing token is an explicit direct invocation of this boundary by
        // a regression caller. Production carries the birth captured before
        // reentrant Die/spawner callbacks.
        let direct_boundary = self.admission.is_none();
        Some(ObjectDeathNotificationFacts {
            current_team: object.team_instance_id,
            exact_instance_live,
            on_die_started: direct_boundary || object.status.on_die_started,
        })
    }

    fn team_object_death_script(&mut self, team_id: u32) -> Option<TeamObjectDeathScript> {
        let factory = self
            .world
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let team = factory.instances().find_by_id(team_id)?;
        let team = team.read().unwrap_or_else(|error| error.into_inner());
        Some(TeamObjectDeathScript {
            name: team.object_death_script().unwrap_or("").to_owned(),
            controlling_player: team.get_controlling_player_id(),
        })
    }

    fn run_team_object_death_script(
        &mut self,
        team_id: u32,
        script: &str,
        controlling_player: Option<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(execution) = self.interpreter.or(self.effects.script_events) {
            return self.world.run_owned_team_script_with_effects_checked(
                execution,
                script,
                team_id,
                controlling_player,
                self.effects,
            );
        }
        let effects = &mut *self.effects;
        self.world
            .with_script_execution(|engine, world| {
                world.run_owned_team_script_with_effects_checked(
                    engine,
                    script,
                    team_id,
                    controlling_player,
                    effects,
                )
            })
            .ok_or_else(|| {
                generals_sim::GameLogicError::Configuration(
                    "team death callback requires the receiving interpreter".into(),
                )
            })?
    }
}

impl GameLogic {
    /// C++ GameLogic.cpp:1888 `team->setActive()` when the team first has members.
    pub fn activate_leftover_team_for_host_object(&mut self, id: ObjectId) {
        self.activate_leftover_team_for_host_object_with_effects(id, &mut Default::default())
    }

    pub(crate) fn activate_leftover_team_for_host_object_with_effects(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.admit_team_for_host_object_with_effects(id, None, true, effects);
    }

    pub(crate) fn admit_team_for_host_object(
        &mut self,
        id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        activate: bool,
    ) {
        self.admit_team_for_host_object_with_effects(
            id,
            interpreter,
            activate,
            &mut Default::default(),
        )
    }

    pub(crate) fn admit_team_for_host_object_with_effects(
        &mut self,
        id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        activate: bool,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) =
            self.admit_team_for_host_object_with_effects_checked(id, interpreter, activate, ui)
        {
            log::error!("{error}");
        }
    }

    pub(crate) fn run_team_creation_effects(
        &mut self,
        effects: Vec<String>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> generals_sim::GameLogicResult<()> {
        self.run_team_creation_effects_with_effects(effects, interpreter, &mut Default::default())
    }

    pub(crate) fn run_team_creation_effects_with_effects(
        &mut self,
        effects: Vec<String>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if effects.is_empty() {
            return Ok(());
        }
        if let Some(engine) = interpreter {
            for name in effects {
                self.execute_owned_ai_condition_with_effects_checked(engine, &name, None, ui)?;
            }
            Ok(())
        } else {
            self.with_script_execution(|engine, world| {
                for name in effects {
                    world
                        .execute_owned_ai_condition_with_effects_checked(engine, &name, None, ui)?;
                }
                Ok(())
            })
            .ok_or_else(|| {
                generals_sim::GameLogicError::Configuration(
                    "team creation requires the driving interpreter".into(),
                )
            })?
        }
    }

    /// C++ Object::onDie calls the resident Team's script synchronously after
    /// Die modules. Sim owns the exact-instance/script decision chain; the
    /// adapter above owns factory locking, interpreter loans, and execution.
    pub(crate) fn notify_owned_team_of_object_death_with_effects(
        &mut self,
        id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        admission: Option<(u64, u64)>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut host = OwnedObjectDeathNotificationHost {
            world: &mut *self,
            interpreter,
            effects,
            admission,
        };
        generals_sim::object_death::execute_object_death_team_notification(&mut host, id.0)?;
        Ok(())
    }

    /// C++ Object destructor unlinks only its retained resident team pointer.
    /// Return the actual controller if the Team contained the retiring Object.
    pub(in crate::game_logic) fn unlink_retiring_team_host_member(
        &self,
        id: ObjectId,
        identity: Option<u32>,
    ) -> Option<u32> {
        let team = self
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .instances()
            .find_by_id(identity?)?;
        let mut guard = team.write().unwrap_or_else(|error| error.into_inner());
        if !guard.has_member(id.0) {
            return None;
        }
        guard.remove_member(id.0);
        guard.get_controlling_player_id()
    }

    pub(crate) fn merge_owned_script_team(
        &mut self,
        source: &str,
        destination: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> generals_sim::GameLogicResult<()> {
        self.merge_owned_script_team_with_effects(
            source,
            destination,
            calling,
            condition,
            interpreter,
            &mut Default::default(),
        )
    }

    pub(crate) fn merge_owned_script_team_with_effects(
        &mut self,
        source: &str,
        destination: &str,
        calling: Option<u32>,
        condition: Option<u32>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if interpreter.is_none() && self.session_scripts.is_some() {
            return self
                .with_script_execution(|engine, world| {
                    world.merge_owned_script_team_with_effects(
                        source,
                        destination,
                        calling,
                        condition,
                        Some(engine),
                        ui,
                    )
                })
                .expect("installed interpreter taken synchronously");
        }
        // ScriptActions.cpp3137 resolves both operands before its null check.
        // A missing source must not suppress destination creation callbacks;
        // nor may a callback-created source replace the original null pointer.
        let source_selection = self
            .resolve_owned_script_team(source, calling, condition)?
            .and_then(|(id, _)| {
                self.team_factory
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .instances()
                    .find_by_id(id)
                    .map(|identity| (id, identity))
            });
        let destination_id =
            match self.resolve_owned_script_team(destination, calling, condition)? {
                Some((id, _)) => id,
                None => {
                    // Only the destination fallback calls TeamFactory::findTeam;
                    // singleton absence stays absent. Callback runs while inactive.
                    self.require_owned_team_creation_interpreter(destination, false, interpreter)?;
                    let found = self
                        .team_factory
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .find_team_with_owned_effects(destination);
                    let Some((team, effects)) = found else {
                        return Ok(());
                    };
                    let id = team
                        .read()
                        .unwrap_or_else(|error| error.into_inner())
                        .get_id();
                    self.run_owned_team_creation_actions(&team, effects, interpreter, ui)?;
                    let current = self
                        .team_factory
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .instances()
                        .find_by_id(id);
                    if current.is_none_or(|current| !std::sync::Arc::ptr_eq(&current, &team)) {
                        return Ok(());
                    }
                    id
                }
            };
        let Some((source_id, source_identity)) = source_selection else {
            return Ok(());
        };
        if source_id == destination_id {
            return Ok(());
        }
        // Create callbacks may alter either roster; re-read exact identities.
        let (source, destination) = {
            let factory = self
                .team_factory
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            (
                factory.instances().find_by_id(source_id),
                factory.instances().find_by_id(destination_id),
            )
        };
        let (Some(source), Some(destination)) = (source, destination) else {
            return Ok(());
        };
        if !std::sync::Arc::ptr_eq(&source_identity, &source) {
            return Ok(());
        }
        let members = source
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .get_members()
            .iter()
            .filter_map(|raw_id| {
                self.objects.get(&ObjectId(*raw_id)).map(|object| {
                    (
                        *raw_id,
                        std::sync::Arc::downgrade(&object.visual_draw_identity_token),
                    )
                })
            })
            .collect::<Vec<_>>();
        // ScriptActions.cpp:3149-3166 visits the first member twice: its
        // prefetched next pointer initially still points at that member.
        // setTeam is then a no-op, but updateTeamAndPlayerStuff still runs.
        let visits = members.first().cloned().into_iter().chain(members);
        let mut first_was_visited = false;
        for (index, (raw_id, birth)) in visits.enumerate() {
            let identities_match = self
                .team_factory
                .with_read_without_flushing(|factory| {
                    factory
                        .instances()
                        .find_by_id(source_id)
                        .is_some_and(|team| std::sync::Arc::ptr_eq(&team, &source))
                        && factory
                            .instances()
                            .find_by_id(destination_id)
                            .is_some_and(|team| std::sync::Arc::ptr_eq(&team, &destination))
                })
                .unwrap_or_else(|error| error.into_inner());
            if !identities_match {
                return Ok(());
            }
            let id = ObjectId(raw_id);
            if !self.object_birth_matches(id, &birth) {
                continue;
            }
            if index == 1 && !first_was_visited {
                continue;
            }
            // The second visit is the prefetched first member; earlier
            // callbacks may have moved it again. Other visits must still be
            // members of the source Team, as the original iterator requires.
            if index != 1
                && self
                    .objects
                    .get(&id)
                    .and_then(|object| object.team_instance_id)
                    != Some(source_id)
            {
                continue;
            }
            if !self.set_host_object_team_with_effects(id, destination_id, ui)? {
                return Err(generals_sim::GameLogicError::Configuration(
                    "team merge could not transfer its receiving member".into(),
                ));
            }
            if index == 0 {
                first_was_visited = true;
            }
            if self.object_birth_matches(id, &birth) {
                self.apply_researched_player_upgrades_to_object_with_interpreter(
                    id,
                    interpreter,
                    ui,
                );
            }
        }
        let source_is_same = self
            .team_factory
            .with_read_without_flushing(|factory| {
                factory
                    .instances()
                    .find_by_id(source_id)
                    .is_some_and(|team| std::sync::Arc::ptr_eq(&team, &source))
            })
            .unwrap_or_else(|error| error.into_inner());
        if !source_is_same {
            return Ok(());
        }
        // C++ retires source before activating destination. The existing owned
        // destruction path notifies the receiving interpreter/controllers.
        if let Some(engine) = interpreter {
            self.delete_canonical_ai_team_with_interpreter(source_id, engine.interpreter());
        } else {
            self.delete_canonical_ai_team(source_id);
        }
        if let Some(team) = self
            .team_factory
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .instances()
            .find_by_id(destination_id)
        {
            if std::sync::Arc::ptr_eq(&team, &destination) {
                team.write()
                    .unwrap_or_else(|error| error.into_inner())
                    .set_active();
            }
        }
        Ok(())
    }
}
