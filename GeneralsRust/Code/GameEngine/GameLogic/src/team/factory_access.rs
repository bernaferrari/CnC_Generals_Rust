// TeamFactoryGuard, singleton, and TeamArcExt
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

pub type TeamFactoryGuard<'a> =
    generals_sim::team_factory_access::TeamFactoryGuard<'a, TeamFactory>;
pub type TeamFactoryMutex = generals_sim::team_factory_access::TeamFactoryMutex<TeamFactory>;

impl generals_sim::team_factory_access::TeamFactoryCallbacks for TeamFactory {
    type Batch = TeamFactoryDeferredEffects;

    fn take_callbacks(&mut self) -> Option<Self::Batch> {
        let create = self.drain_pending_create_action_scripts();
        let generic = self.drain_pending_generic_script_evals();
        if create.is_empty() && generic.is_empty() {
            return None;
        }
        Some(TeamFactoryDeferredEffects::new(create, generic))
    }

    fn dispatch_callbacks(batch: Self::Batch) {
        batch.execute_after_unlock();
    }
}

/// Cloneable access to one match's team factory. The handle is owned by the
/// driving game instance; cloning it gives a subsystem an explicit dependency
/// without selecting a process-global active factory.
#[derive(Clone, Debug)]
pub struct TeamFactoryHandle {
    inner: Arc<TeamFactoryMutex>,
    has_relationship_overrides: Arc<std::sync::atomic::AtomicBool>,
}

impl TeamFactoryHandle {
    /// Create an independent factory for a new match.
    pub fn new() -> Self {
        let factory = TeamFactory::new();
        let has_relationship_overrides = Arc::clone(&factory.has_relationship_overrides);
        Self {
            inner: Arc::new(TeamFactoryMutex::new(factory)),
            has_relationship_overrides,
        }
    }

    /// Lock-free instance-scoped fast-path: false while no team in this
    /// factory has received a script relationship override.
    #[inline]
    pub fn has_relationship_overrides(&self) -> bool {
        self.has_relationship_overrides
            .load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn lock(&self) -> LockResult<TeamFactoryGuard<'_>> {
        self.inner.lock()
    }

    /// ScriptEngine::checkConditionsForTeamNames treats one-instance prototypes as singletons.
    pub fn script_team_is_singleton(&self, name: &str) -> Option<bool> {
        let prototype = self.lock().ok()?.find_team_prototype(name)?;
        Some(prototype.is_singleton() || prototype.get_max_instances() < 2)
    }

    pub fn try_lock(&self) -> TryLockResult<TeamFactoryGuard<'_>> {
        self.inner.try_lock()
    }

    pub fn begin_save_stage(
        &self,
    ) -> Option<generals_sim::team_factory_access::TeamCallbackStage<TeamFactory>> {
        self.inner.begin_stage()
    }

    pub fn save_stage_active(&self) -> bool {
        self.inner.stage_active()
    }

    /// Inspect this factory without draining its deferred callbacks. Ordinary
    /// `lock` owns a callback boundary; an observation must not create one.
    pub fn with_read_without_flushing<R>(
        &self,
        read: impl FnOnce(&TeamFactory) -> R,
    ) -> LockResult<R> {
        self.inner.with_unflushed(|factory| match factory {
            Ok(factory) => Ok(read(factory)),
            Err(error) => Err(PoisonError::new(read(error.into_inner()))),
        })
    }

    /// Change a receiving prototype's controller without flushing unrelated
    /// factory callbacks between that change and the caller's member updates.
    /// Team::setControllingPlayer itself does not deliver those callbacks.
    pub fn transfer_prototype_controller_without_flushing(
        &self,
        team_id: TeamID,
        controller: u32,
    ) -> Result<Option<TeamPrototypeControllerTransfer>, String> {
        self.inner.with_unflushed(|factory| {
            let factory = factory.map_err(|_| "receiving TeamFactory lock poisoned".to_string())?;
            Ok(factory.transfer_team_prototype_controller(team_id, controller))
        })
    }

    /// Zero-allocation check: true iff any live team instance owned by
    /// `controller` still has a non-zero generic script attempt mask.
    pub fn has_pending_generic_scripts_for_controller(&self, controller: u32) -> bool {
        self.with_read_without_flushing(|factory| {
            let mut pending = false;
            factory.visit_owned_prototype_names(Some(controller), |name| {
                let mut cursor = factory.instances().condition_after(name, None);
                while let Some(team_id) = cursor {
                    if let Some(team) = factory.instances().find_by_id(team_id) {
                        let guard = team
                            .read()
                            .unwrap_or_else(|error| error.into_inner());
                        if (0..MAX_GENERIC_SCRIPTS)
                            .any(|slot| guard.should_attempt_generic_script(slot))
                        {
                            pending = true;
                            return false;
                        }
                    }
                    cursor = factory.instances().condition_after(name, Some(team_id));
                }
                true
            });
            pending
        })
        .unwrap_or_else(|error| error.into_inner())
    }

    /// Whether an admitted eligible slot has a non-empty definition and thus
    /// requires the receiving session's interpreter for its scheduled phase.
    pub fn generic_scripts_require_interpreter_for_controller(&self, controller: u32) -> bool {
        self.with_read_without_flushing(|factory| {
            factory
                .owned_team_generic_script_entries(controller)
                .into_iter()
                .any(|(prototype, team)| {
                    let team = match team.read() {
                        Ok(team) => team,
                        Err(error) => error.into_inner(),
                    };
                    (0..MAX_GENERIC_SCRIPTS).any(|index| {
                        team.should_attempt_generic_script(index)
                            && prototype
                                .get_generic_script(index)
                                .is_some_and(|name| !name.is_empty())
                    })
                })
        })
        .unwrap_or_else(|error| error.into_inner())
    }

    /// Resolve a team without constructing `TeamFactoryGuard`: its Drop
    /// intentionally drains queued factory callbacks after unlocking.
    fn resolve_team_without_flushing(&self, team_id: TeamID) -> Option<Arc<RwLock<Team>>> {
        self.with_read_without_flushing(|factory| factory.instances().find_by_id(team_id))
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Mark a team's trigger-area edge flag without flushing factory callbacks.
    /// Returns false when the team ID is not present.
    pub fn mark_team_entered_exited(&self, team_id: TeamID) -> bool {
        let Some(team) = self.resolve_team_without_flushing(team_id) else {
            return false;
        };
        let mut team = match team.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        team.set_entered_exited();
        true
    }

    /// Read a team's trigger-area edge flag without flushing factory callbacks.
    pub fn team_entered_or_exited(&self, team_id: TeamID) -> Option<bool> {
        let team = self.resolve_team_without_flushing(team_id)?;
        let team = match team.read() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        Some(team.did_enter_or_exit())
    }

    /// Copy only real available definitions for a detached logical restore.
    /// This is a read, so it must not drain callbacks like TeamFactoryGuard.
    pub fn detached_definition_catalog(
        &self,
        names: Option<&[String]>,
    ) -> Result<TeamFactory, String> {
        self.inner.with_unflushed(|factory| {
            factory
                .map_err(|_| "team definition catalog poisoned")?
                .detached_definition_catalog(names)
        })
    }

    /// Replace contents only at an explicit whole-world boundary.
    pub fn replace_for_world_boundary(&self, mut next: TeamFactory) -> TeamFactory {
        next.rebind_relationship_override_flag(Arc::clone(&self.has_relationship_overrides));
        self.inner.replace_for_world_boundary(next)
    }
}

impl generals_sim::scripting::generic_team_scripts::GenericTeamScripts for TeamFactoryHandle {
    type Prototype = Arc<TeamPrototype>;
    type Team = Arc<RwLock<Team>>;

    fn prototypes(&self, controller: u32) -> Vec<Self::Prototype> {
        self.with_read_without_flushing(|factory| {
            factory.owned_team_prototypes_for_controller(controller)
        })
        .unwrap_or_else(PoisonError::into_inner)
    }

    fn live_prototypes_after(
        &self,
        controller: u32,
        after_ordinal: Option<usize>,
    ) -> Option<(u64, Vec<(usize, Self::Prototype)>)> {
        Some(
            self.with_read_without_flushing(|factory| {
                let mut out = Vec::new();
                let mut ordinal = 0usize;
                factory.visit_owned_prototype_names(Some(controller), |name| {
                    let after = after_ordinal.is_none_or(|prev| ordinal > prev);
                    if after && factory.instances().condition_after(name, None).is_some() {
                        if let Some(proto) = factory.find_team_prototype(name) {
                            out.push((ordinal, proto));
                        }
                    }
                    ordinal += 1;
                    true
                });
                (factory.instances().admission_epoch(), out)
            })
            .unwrap_or_else(PoisonError::into_inner),
        )
    }

    fn admission_epoch(&self) -> Option<u64> {
        Some(
            self.with_read_without_flushing(|factory| factory.instances().admission_epoch())
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    fn teams(&self, controller: u32, prototype: &Self::Prototype) -> Vec<Self::Team> {
        self.with_read_without_flushing(|factory| {
            factory.generic_script_teams_for_owned_prototype(controller, prototype)
        })
        .unwrap_or_else(PoisonError::into_inner)
    }

    fn owns_team(&self, prototype: &Self::Prototype, team: &Self::Team) -> bool {
        self.with_read_without_flushing(|factory| factory.owns_generic_instance(prototype, team))
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn team_id(&self, team: &Self::Team) -> u32 {
        team.read().unwrap_or_else(PoisonError::into_inner).get_id()
    }

    fn should_attempt(&self, team: &Self::Team, slot: usize) -> bool {
        team.read()
            .unwrap_or_else(PoisonError::into_inner)
            .should_attempt_generic_script(slot)
    }

    fn attempt_mask(&self, team: &Self::Team) -> u32 {
        let guard = team.read().unwrap_or_else(PoisonError::into_inner);
        let mut mask = 0u32;
        for slot in 0..generals_sim::team::MAX_GENERIC_SCRIPTS {
            if guard.should_attempt_generic_script(slot) {
                mask |= 1u32 << slot;
            }
        }
        mask
    }

    fn disable_attempt(&self, team: &Self::Team, slot: usize) {
        team.write()
            .unwrap_or_else(PoisonError::into_inner)
            .disable_generic_script_attempt(slot);
    }

    fn prototype_name<'a>(&self, prototype: &'a Self::Prototype) -> &'a str {
        prototype.get_name().as_str()
    }

    fn script_name<'a>(&self, prototype: &'a Self::Prototype, slot: usize) -> Option<&'a str> {
        prototype.get_generic_script(slot).map(AsciiString::as_str)
    }

    fn take_runtime(
        &self,
        prototype: &Self::Prototype,
        slot: usize,
        load: impl FnOnce() -> Option<Script>,
    ) -> crate::GameLogicResult<Option<impl DerefMut<Target = Script>>> {
        prototype
            .take_generic_script_runtime_with_loader(slot, load)
            .map_err(|GenericScriptRuntimeBusy::InFlight| {
                let name = self.script_name(prototype, slot).unwrap_or_default();
                crate::GameLogicError::Configuration(format!(
                    "Team generic script '{name}' was reentered while its runtime was active"
                ))
            })
    }
}

impl Default for TeamFactoryHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// Legacy Core callbacks produced by a TeamFactoryGuard. A staged native
/// factory retains these for preflight because native admission runs its
/// authored actions directly with the receiving interpreter.
#[derive(Debug)]
pub struct TeamFactoryDeferredEffects {
    create_action_scripts: Vec<String>,
    generic_script_evals: Vec<PendingTeamGenericScriptEval>,
}

impl TeamFactoryDeferredEffects {
    fn new(
        create_action_scripts: Vec<String>,
        generic_script_evals: Vec<PendingTeamGenericScriptEval>,
    ) -> Self {
        Self {
            create_action_scripts,
            generic_script_evals,
        }
    }

    pub fn pending_callback_counts(&self) -> (usize, usize) {
        (
            self.create_action_scripts.len(),
            self.generic_script_evals.len(),
        )
    }

    fn execute_after_unlock(self) {
        execute_pending_team_create_action_scripts(self.create_action_scripts);
        execute_pending_team_generic_script_evals(self.generic_script_evals);
    }
}

/// C++ `TheTeamFactory`: the published world's own factory
/// (`WorldServices::team_factory`). There is no process-wide factory; a
/// caller outside a published world has no TeamFactory, as in C++ before
/// GameEngine::init creates the subsystem.
pub fn get_team_factory() -> Arc<TeamFactoryMutex> {
    Arc::clone(
        &crate::system::engine_stores::active_services()
            .team_factory()
            .inner,
    )
}

/// Convenience alias for C++ compatibility
pub use get_team_factory as TheTeamFactory;

/// Extension trait for Arc<RwLock<Team>> to provide helper methods
pub trait TeamArcExt {
    fn get_relationship(&self, that_team: &Team) -> Relationship;
}

impl TeamArcExt for Arc<RwLock<Team>> {
    /// Get relationship between this team and another team
    fn get_relationship(&self, that_team: &Team) -> Relationship {
        if let Ok(guard) = self.read() {
            guard.get_relationship(that_team)
        } else {
            Relationship::Neutral
        }
    }
}

/// Run `f` with exclusive access to the team addressed by `team_id`.
///
/// The team is resolved through the factory singleton; returns `None` when the
/// id is unknown or a lock is poisoned. The factory lock is released before
/// `f` runs so object creation under a team cannot re-enter it.
pub fn with_team<R>(team_id: TeamID, f: impl FnOnce(&mut Team) -> R) -> Option<R> {
    let published_team_factory = get_team_factory();
    let team = published_team_factory
        .lock()
        .ok()?
        .instances()
        .find_by_id(team_id)?;
    let mut guard = team.write().ok()?;
    Some(f(&mut guard))
}

/// Run `f` with exclusive access to an already-resolved team handle.
pub fn with_team_mut<R>(team: Arc<RwLock<Team>>, f: impl FnOnce(&mut Team) -> R) -> Option<R> {
    let mut guard = team.write().ok()?;
    Some(f(&mut guard))
}

#[cfg(test)]
mod detached_definition_tests {
    use super::*;
    #[test]
    fn definition_catalog_keeps_ids_order_controllers_without_runtime_aliases_or_callbacks() {
        let handle = TeamFactoryHandle::new();
        handle.inner.with_unflushed(|factory| {
            let factory = factory.unwrap();
            let mut definition = TeamPrototype::new("OwnedDefinition".into());
            definition.set_id(37);
            definition.set_owner_name("actual_owner".into());
            definition.set_production_condition_always_false(true);
            factory
                .catalog
                .admit_existing_prototype(Arc::new(definition));
            assert!(factory
                .catalog
                .restore_prototype_controller("OwnedDefinition", Some(4)));
            factory
                .pending_create_action_scripts
                .push("do_not_flush".into());
            factory.catalog.set_next_prototype_id(38);
        });
        let names = vec!["OwnedDefinition".to_string()];
        let detached = handle.detached_definition_catalog(Some(&names)).unwrap();
        handle
            .with_read_without_flushing(|original| {
                assert_eq!(original.pending_create_action_scripts, ["do_not_flush"]);
                assert!(detached.pending_create_action_scripts.is_empty());
                assert_eq!(detached.prototype_names(), original.prototype_names());
                assert_eq!(
                    detached.admitted_prototype_controller("OwnedDefinition"),
                    original.admitted_prototype_controller("OwnedDefinition")
                );
                assert_eq!(detached.get_next_team_prototype_id(), 38);
                assert!(detached.teams.is_empty());
                let before = original.find_team_prototype("OwnedDefinition").unwrap();
                let after = detached.find_team_prototype("OwnedDefinition").unwrap();
                assert_eq!(after.get_id(), before.get_id());
                assert_eq!(after.get_owner_name(), before.get_owner_name());
                assert!(before.production_condition_always_false());
                after.set_production_condition_always_false(false);
                assert!(before.production_condition_always_false());
                assert!(!after.production_condition_always_false());
            })
            .unwrap();
    }

    #[test]
    fn edge_flag_access_does_not_flush_pending_factory_callbacks() {
        let handle = TeamFactoryHandle::new();
        let team_id = 17;
        handle.inner.with_unflushed(|factory| {
            let factory = factory.unwrap();
            let team = Arc::new(RwLock::new(Team::new("OwnedTeam".into(), team_id)));
            factory.admit_team_instance(team_id, Arc::clone(&team));
            factory
                .pending_create_action_scripts
                .push("pending create callback".into());
            factory
                .pending_generic_script_evals
                .push(PendingTeamGenericScriptEval {
                    team,
                    prototype: Arc::new(TeamPrototype::new("OwnedPrototype".into())),
                    team_name: "OwnedTeam".into(),
                    script_name: "PendingGeneric".into(),
                    script_index: 0,
                    current_player_name: None,
                });
        });

        assert_eq!(handle.team_entered_or_exited(team_id), Some(false));
        assert!(handle.mark_team_entered_exited(team_id));
        assert_eq!(handle.team_entered_or_exited(team_id), Some(true));
        assert_eq!(handle.team_entered_or_exited(team_id + 1), None);
        assert!(!handle.mark_team_entered_exited(team_id + 1));

        handle
            .with_read_without_flushing(|factory| {
                assert_eq!(
                    factory.pending_create_action_scripts,
                    ["pending create callback"]
                );
                assert_eq!(factory.pending_generic_script_evals.len(), 1);
                assert_eq!(
                    factory.pending_generic_script_evals[0].script_name,
                    "PendingGeneric"
                );
            })
            .unwrap();
    }
}

#[cfg(test)]
mod published_world_factory_tests {
    use super::*;
    use crate::system::engine_stores::{with_world_services, WorldServices};

    fn has_prototype(name: &str) -> bool {
        get_team_factory()
            .with_unflushed(|factory| factory.unwrap().catalog.contains_prototype(name))
    }

    #[test]
    fn the_team_factory_is_the_published_worlds_own_while_worlds_take_turns() {
        let a = Arc::new(WorldServices::new_for_world());
        let b = Arc::new(WorldServices::new_for_world());
        with_world_services(&a, || {
            assert!(Arc::ptr_eq(&get_team_factory(), &a.team_factory().inner));
            get_team_factory().with_unflushed(|factory| {
                factory
                    .unwrap()
                    .catalog
                    .admit_existing_prototype(Arc::new(TeamPrototype::new("OnlyInA".into())));
            });
        });
        for _ in 0..2 {
            with_world_services(&b, || {
                assert!(Arc::ptr_eq(&get_team_factory(), &b.team_factory().inner));
                assert!(
                    !has_prototype("OnlyInA"),
                    "B never sees A's team prototypes"
                );
            });
            with_world_services(&a, || {
                assert!(
                    has_prototype("OnlyInA"),
                    "A keeps its own factory between turns"
                );
            });
        }
    }
}

impl generals_sim::scripting::context::TeamTriggerEdges for TeamFactoryHandle {
    fn mark_team_trigger_edge(&self, team_id: TeamID) {
        self.mark_team_entered_exited(team_id);
    }
}
