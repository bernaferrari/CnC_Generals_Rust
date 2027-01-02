/// Exclusive access to one match's teams.
pub type TeamFactoryGuard<'a> = MutexGuard<'a, TeamFactory>;

/// Cloneable access to one match's team factory. The handle is owned by the
/// driving game instance; cloning it gives a subsystem an explicit dependency
/// without selecting a process-global active factory.
#[derive(Clone, Debug)]
pub struct TeamFactoryHandle {
    inner: Arc<Mutex<TeamFactory>>,
    has_relationship_overrides: Arc<std::sync::atomic::AtomicBool>,
}

impl TeamFactoryHandle {
    /// Create an independent factory for a new match.
    pub fn new() -> Self {
        let factory = TeamFactory::new();
        let has_relationship_overrides = Arc::clone(&factory.has_relationship_overrides);
        Self {
            inner: Arc::new(Mutex::new(factory)),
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

    /// Look at the teams without holding the factory afterwards.
    pub fn read<R>(&self, read: impl FnOnce(&TeamFactory) -> R) -> R {
        read(&crate::lock_or_recover(&self.inner))
    }

    /// C++ `Team::setControllingPlayer`: give a team's prototype a new controller.
    pub fn transfer_prototype_controller(
        &self,
        team_id: TeamID,
        controller: u32,
    ) -> Option<TeamPrototypeControllerTransfer> {
        crate::lock_or_recover(&self.inner).transfer_team_prototype_controller(team_id, controller)
    }

    /// Zero-allocation check: true iff any live team instance owned by
    /// `controller` still has a non-zero generic script attempt mask.
    pub fn has_pending_generic_scripts_for_controller(&self, controller: u32) -> bool {
        self.read(|factory| {
            let mut pending = false;
            factory.visit_owned_prototype_names(Some(controller), |name| {
                let mut cursor = factory.instances().condition_after(name, None);
                while let Some(team_id) = cursor {
                    if let Some(team) = factory.instances().find_by_id(team_id) {
                        let guard = crate::read_or_recover(&team);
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
    }

    /// Whether an admitted eligible slot has a non-empty definition and thus
    /// requires the receiving session's interpreter for its scheduled phase.
    pub fn generic_scripts_require_interpreter_for_controller(&self, controller: u32) -> bool {
        self.read(|factory| {
            factory
                .owned_team_generic_script_entries(controller)
                .into_iter()
                .any(|(prototype, team)| {
                    let team = crate::read_or_recover(&team);
                    (0..MAX_GENERIC_SCRIPTS).any(|index| {
                        team.should_attempt_generic_script(index)
                            && prototype
                                .get_generic_script(index)
                                .is_some_and(|name| !name.is_empty())
                    })
                })
        })
    }

    fn team_by_id(&self, team_id: TeamID) -> Option<Arc<RwLock<Team>>> {
        self.read(|factory| factory.instances().find_by_id(team_id))
    }

    /// Mark a team's trigger-area edge flag.
    /// Returns false when the team ID is not present.
    pub(crate) fn mark_team_entered_exited(&self, team_id: TeamID) -> bool {
        let Some(team) = self.team_by_id(team_id) else {
            return false;
        };
        let mut team = crate::write_or_recover(&team);
        team.set_entered_exited();
        true
    }

    /// Copy only real available definitions for a detached logical restore.
    pub fn detached_definition_catalog(
        &self,
        names: Option<&[String]>,
    ) -> Result<TeamFactory, String> {
        self.read(|factory| factory.detached_definition_catalog(names))
    }

    /// Replace contents only at an explicit whole-world boundary.
    pub fn replace_for_world_boundary(&self, mut next: TeamFactory) -> TeamFactory {
        next.rebind_relationship_override_flag(Arc::clone(&self.has_relationship_overrides));
        std::mem::replace(&mut *crate::lock_or_recover(&self.inner), next)
    }
}

impl generals_sim::scripting::generic_team_scripts::GenericTeamScripts for TeamFactoryHandle {
    type Prototype = Arc<TeamPrototype>;
    type Team = Arc<RwLock<Team>>;

    fn prototypes(&self, controller: u32) -> Vec<Self::Prototype> {
        self.read(|factory| {
            factory.owned_team_prototypes_for_controller(controller)
        })
    }

    fn live_prototypes_after(
        &self,
        controller: u32,
        after_ordinal: Option<usize>,
    ) -> Option<(u64, Vec<(usize, Self::Prototype)>)> {
        Some(self.read(|factory| {
                let mut out = Vec::new();
                let mut ordinal = 0usize;
                factory.visit_owned_prototype_names(Some(controller), |name| {
                    let after = after_ordinal.is_none_or(|prev| ordinal > prev);
                    if after && factory.instances().condition_after(name, None).is_some()
                        && let Some(proto) = factory.find_team_prototype(name) {
                            out.push((ordinal, proto));
                        }
                    ordinal += 1;
                    true
                });
                (factory.instances().admission_epoch(), out)
            }))
    }

    fn admission_epoch(&self) -> Option<u64> {
        Some(self.read(|factory| factory.instances().admission_epoch()))
    }

    fn teams(&self, controller: u32, prototype: &Self::Prototype) -> Vec<Self::Team> {
        self.read(|factory| {
            factory.generic_script_teams_for_owned_prototype(controller, prototype)
        })
    }

    fn owns_team(&self, prototype: &Self::Prototype, team: &Self::Team) -> bool {
        self.read(|factory| factory.owns_generic_instance(prototype, team))
    }

    fn team_id(&self, team: &Self::Team) -> u32 {
        crate::read_or_recover(team).get_id()
    }

    fn should_attempt(&self, team: &Self::Team, slot: usize) -> bool {
        crate::read_or_recover(team).should_attempt_generic_script(slot)
    }

    fn attempt_mask(&self, team: &Self::Team) -> u32 {
        let guard = crate::read_or_recover(team);
        let mut mask = 0u32;
        for slot in 0..generals_sim::team::MAX_GENERIC_SCRIPTS {
            if guard.should_attempt_generic_script(slot) {
                mask |= 1u32 << slot;
            }
        }
        mask
    }

    fn disable_attempt(&self, team: &Self::Team, slot: usize) {
        crate::write_or_recover(team).disable_generic_script_attempt(slot);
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

impl generals_sim::scripting::context::TeamTriggerEdges for TeamFactoryHandle {
    fn mark_team_trigger_edge(&self, team_id: TeamID) {
        self.mark_team_entered_exited(team_id);
    }
}
