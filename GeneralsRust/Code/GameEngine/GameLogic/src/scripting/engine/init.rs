// ScriptEngine construction, templates, script lists, and reset
//
// Split from `scripting/engine.rs` for module-size parity.
// Observable behavior is unchanged.

impl ScriptEngine {
    const MAX_PLAYER_COUNT: usize = crate::common::MAX_PLAYER_COUNT;

    /// The world that built this engine, while it lives.
    pub(crate) fn owning_world_services(
        &self,
    ) -> Option<Arc<crate::system::engine_stores::WorldServices>> {
        self.owner_world.upgrade()
    }

    fn owning_logic_frame(&self) -> u32 {
        self.owning_world_services().map_or(0, |world| world.logic_frame())
    }

    /// C++ this engine's host facts: the snapshot of the world that built it.
    pub(crate) fn host_query(&self) -> crate::scripting::HostScriptQuery {
        crate::scripting::HostScriptQuery::from_world(self.owning_world_services())
    }

    /// Fixture/probe convenience: build on the world published on this
    /// thread, or a private world keyed by the published Common names when
    /// none is. Gameplay code names its world with [`Self::new_with_services`].
    pub fn new_in_published_world() -> GameLogicResult<Self> {
        if let Some(services) = crate::system::engine_stores::try_active_services() {
            return Self::new_with_services(&services);
        }
        let services = crate::system::engine_stores::new_world_services();
        match game_engine::common::common_services::try_common_services() {
            Some(common) => {
                let mut names = crate::lock_or_recover(&common.name_key_namespace);
                Self::new_with_names(&services, &mut names)
            }
            None => Self::new_with_services(&services),
        }
    }

    /// Build on the specified world and its name namespace.
    pub(crate) fn new_with_services(
        services: &std::sync::Arc<crate::system::engine_stores::WorldServices>,
    ) -> GameLogicResult<Self> {
        let mut names = crate::lock_or_recover(&services.common().name_key_namespace);
        Self::new_with_names(services, &mut names)
    }

    fn new_with_names(
        services: &std::sync::Arc<crate::system::engine_stores::WorldServices>,
        names: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> GameLogicResult<Self> {
        Ok(Self::from_interpreter(
            services,
            ScriptInterpreter::new(Self::MAX_PLAYER_COUNT, names),
        ))
    }

    /// Attach the legacy callbacks to a session interpreter without resetting it.
    pub(crate) fn from_interpreter(
        services: &Arc<crate::system::engine_stores::WorldServices>,
        runtime: ScriptInterpreter,
    ) -> Self {
        Self {
            players: Arc::clone(services.players()),
            team_factory: services.team_factory().clone(),
            common: Arc::clone(services.common()),
            object_registry: Arc::clone(services.object_registry()),
            named_objects: Arc::clone(services.scripts().named_objects()),
            owner_world: Arc::downgrade(services),
            runtime,
        }
    }

    /// Owned snapshot — never a borrow into `UnsafeCell`.
    pub(crate) fn get_current_player_name(&self) -> Option<String> {
        self.runtime.current_player()
    }

    fn standalone_team_by_id(&self, id: TeamID) -> Option<Arc<RwLock<crate::team::Team>>> {
        self.team_factory.with_read_without_flushing(|factory| factory.instances().find_by_id(id))
            .ok().flatten()
    }

    fn standalone_team_player(&self, id: TeamID) -> Option<String> {
        let team = self.standalone_team_by_id(id)?;
        let player_id = team.read().ok()?.get_controlling_player_id()?;
        let player = self.players.read().ok()?.get_player(player_id as i32).cloned()?;
        let key = player.read().ok()?.get_player_name_key();
        crate::lock_or_recover(&self.common.name_key_namespace).key_to_name(key)
    }

    /// C++ friend_executeAction scopes the actual team and its controller,
    /// preserving conditionTeam. No borrow survives synchronous callbacks.
    pub(crate) fn friend_execute_action(&self, action: &ScriptAction, team_id: Option<TeamID>) {
        let mut driver = CanonicalScriptExecutionDriver;
        self.friend_execute_action_with_driver(
            action,
            team_id,
            ScriptContext::at_frame(self.owning_logic_frame()),
            &mut driver,
        );
    }

    pub(crate) fn friend_execute_action_with_driver(
        &self,
        action: &ScriptAction,
        team_id: Option<TeamID>,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
    ) {
        // Standalone callers keep their established reporting policy. Native
        // constructor callbacks use the checked entry and unwind on failure.
        if let Err(err) =
            self.friend_execute_action_with_driver_checked(action, team_id, context, driver)
        {
            log::warn!("friend_execute_action: {}", err);
        }
    }

    pub(crate) fn friend_execute_action_with_driver_checked(
        &self,
        action: &ScriptAction,
        team_id: Option<TeamID>,
        context: ScriptContext,
        driver: &mut dyn ScriptExecutionDriver,
    ) -> GameLogicResult<()> {
        self.with_script_program(context, driver, |_, frame, program| {
            program.execute_team_actions(action, team_id, frame)
        })
    }

    pub(crate) fn set_frame_object_count_changed(&self, frame: u32) {
        self.runtime.set_object_count_changed_frame(frame);
    }

    /// Set the script list for a player index (side).
    ///
    /// C++ Reference: `SideInfo::getScriptList()` (ScriptEngine::update loops sides and executes
    /// the side's ScriptList + ScriptGroups).
    pub fn set_script_list_for_player(
        &self,
        player_index: usize,
        script_list: Option<Box<ScriptList>>,
    ) -> GameLogicResult<()> {
        self.runtime.install_script_list(
            player_index,
            script_list,
            crate::helpers::get_game_logic_random_value,
            |name| self.team_factory.script_team_is_singleton(name),
        )
    }

    /// Find a script by name and return a clone (non-subroutine allowed).
    pub(crate) fn find_script_clone_by_name(&self, name: &str) -> Option<Script> {
        self.runtime.find_script_clone_by_name(name)
    }

    /// Initial TeamPrototype cache admission uses CPP Script::duplicate.
    pub(crate) fn find_script_duplicate_by_name(&self, name: &str) -> Option<Script> {
        self.runtime.sides().find_script(name, false, Script::duplicate_definition)
    }

    pub(crate) fn clear_object_attack_priority_set(&self, object_id: ObjectID) {
        self.runtime.attack_priorities_mut().remove_assignment(object_id);
    }
}
