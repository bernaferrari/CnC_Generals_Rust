// TeamFactory prototype/instance management
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

/// Team factory for managing team prototypes and instances (matching C++ TeamFactory)
#[derive(Debug)]
pub struct TeamFactory {
    catalog: TeamPrototypeCatalog,
    team_ids: TeamIdAllocator,
    teams: HashMap<TeamID, Arc<RwLock<Team>>>,
    /// CPP TeamInstanceList admission order; IDs do not encode list position.
    instance_order: Vec<TeamID>,
    /// The same admission order within each prototype, for script queries.
    instances_by_prototype: HashMap<String, Vec<TeamID>>,
    pending_create_action_scripts: Vec<String>,
    pending_generic_script_evals: Vec<PendingTeamGenericScriptEval>,
    /// Host `Player::preTeamDestroy` notes for this factory instance.
    /// Swapped with the world; not a process-wide queue.
    host_pre_team_destroy: Vec<(TeamID, String)>,
}

/// One still-visible team whose deletion is driven by an explicit Main owner.
/// The identity pin prevents callbacks from finalizing a replacement with the same ID.
#[derive(Debug)]
pub struct HostTeamDeletion {
    id: TeamID,
    name: String,
    members: Vec<ObjectID>,
    identity: Arc<RwLock<Team>>,
}

/// Effects of changing a shared TeamPrototype's controller. Effective owner
/// observations change for every sibling roster, while C++ transfer refreshes
/// partition and per-object upgrade/indicator work only on the selected Team.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TeamPrototypeControllerTransfer {
    pub all_member_ids: Vec<ObjectID>,
    pub selected_member_ids: Vec<ObjectID>,
}

impl HostTeamDeletion {
    pub fn id(&self) -> TeamID {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn members(&self) -> &[ObjectID] {
        &self.members
    }
}

impl TeamFactory {
    /// Create new team factory
    pub fn new() -> Self {
        Self {
            catalog: TeamPrototypeCatalog::new(),
            team_ids: TeamIdAllocator::new(),
            teams: HashMap::new(),
            instance_order: Vec::new(),
            instances_by_prototype: HashMap::new(),
            pending_create_action_scripts: Vec::new(),
            pending_generic_script_evals: Vec::new(),
            host_pre_team_destroy: Vec::new(),
        }
    }

    /// Definition admission for the existing mapless logical save API.
    /// Preserve authored identity/order/controller values without importing any
    /// live Team, callback queue, or mutable cached Script into the candidate.
    fn detached_definition_catalog(&self, names: Option<&[String]>) -> Result<Self, String> {
        let mut candidate = Self::new();
        candidate.catalog = self.catalog.detached_definition_catalog(names)?;
        Ok(candidate)
    }

    /// Initialize team factory
    pub fn init(&mut self) {
        let mut host = CompatibilityTeamCatalogHost;
        self.init_with_host(&mut host);
    }

    /// Initialize through the owning world's explicit catalog port.
    fn init_with_host(&mut self, host: &mut dyn TeamCatalogHost) {
        self.catalog.clear_with_host(host);
        self.teams.clear();
        self.instance_order.clear();
        self.instances_by_prototype.clear();
        self.team_ids.reset();
        self.pending_create_action_scripts.clear();
        self.pending_generic_script_evals.clear();
        self.host_pre_team_destroy.clear();
    }

    /// Reset team factory
    pub fn reset(&mut self) {
        let mut host = CompatibilityTeamCatalogHost;
        self.reset_with_host(&mut host);
    }

    /// Reset through the owning world's explicit catalog port.
    pub fn reset_with_host(&mut self, host: &mut dyn TeamCatalogHost) {
        self.catalog.clear_with_host(host);
        self.teams.clear();
        self.instance_order.clear();
        self.instances_by_prototype.clear();
        self.team_ids.reset();
        self.pending_create_action_scripts.clear();
        self.pending_generic_script_evals.clear();
        self.host_pre_team_destroy.clear();
    }

    /// Update team factory (called each frame)
    pub fn update(&mut self, q: &crate::scripting::HostScriptQuery) {
        // Update all teams
        for team_arc in self.teams.values() {
            if let Ok(mut team) = team_arc.write() {
                team.update_state(q);
            }
        }

        // Queue generic script evaluations (executed after factory unlock in guard drop).
        for team_arc in self.teams.values() {
            let (team_name, controlling_player_id) = match team_arc.read() {
                Ok(team_guard) => (
                    team_guard.get_name().to_string(),
                    team_guard.get_controlling_player_id(),
                ),
                Err(_) => continue,
            };

            let Some(prototype) = self.catalog.find_team_prototype(&team_name) else {
                continue;
            };

            let current_player_name = controlling_player_id.and_then(|player_id| {
                player_list()
                    .read()
                    .ok()
                    .and_then(|list| list.get_player(player_id as Int).cloned())
                    .and_then(|player_arc| {
                        player_arc
                            .read()
                            .ok()
                            .map(|player| player.get_player_name_key())
                    })
                    .and_then(NameKeyGenerator::key_to_name)
            });

            let Ok(mut team_guard) = team_arc.write() else {
                continue;
            };
            for idx in 0..MAX_GENERIC_SCRIPTS {
                if !team_guard.should_attempt_generic_script(idx) {
                    continue;
                }

                let script_name = prototype
                    .get_generic_script(idx)
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if script_name.is_empty() {
                    team_guard.disable_generic_script_attempt(idx);
                    continue;
                }

                self.pending_generic_script_evals
                    .push(PendingTeamGenericScriptEval {
                        team: team_arc.clone(),
                        prototype: prototype.clone(),
                        team_name: team_name.clone(),
                        script_name,
                        script_index: idx,
                        current_player_name: current_player_name.clone(),
                    });
            }
        }

        // C++ parity: remove empty active non-singleton teams that are not default teams.
        let mut teams_to_remove = Vec::new();
        for (team_id, team_arc) in &self.teams {
            let Ok(team_guard) = team_arc.read() else {
                continue;
            };
            if !team_guard.get_members().is_empty() {
                continue;
            }
            if !team_guard.is_active() || team_guard.is_default_team_for_controller() {
                continue;
            }

            let team_name = team_guard.get_name().to_string();
            if self
                .catalog
                .find_team_prototype(&team_name)
                .is_some_and(|prototype| prototype.is_singleton())
            {
                continue;
            }
            teams_to_remove.push(*team_id);
        }

        for team_id in teams_to_remove {
            self.team_about_to_be_deleted(team_id);
        }
    }

    /// CPP TeamPrototype1038: query the first eligible empty instance again
    /// after every synchronous deletion. Default identity is supplied by Player.
    pub fn empty_active_team_for_prototype(
        &self,
        prototype: &str,
        default_team: Option<TeamID>,
    ) -> Option<TeamID> {
        if self.find_team_prototype(prototype)?.is_singleton() {
            return None;
        }
        self.find_team_instances(prototype)
            .into_iter()
            .find_map(|team| {
                let team = team.read().ok()?;
                (team.is_active()
                    && team.get_members().is_empty()
                    && Some(team.get_id()) != default_team)
                    .then(|| team.get_id())
            })
    }

    /// Initialize a team from configuration
    pub fn init_team(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
    ) -> Option<Arc<TeamPrototype>> {
        let mut host = CompatibilityTeamCatalogHost;
        self.init_team_with_host(name, owner, is_singleton, dict, &mut host)
    }

    /// Initialize a compatibility definition through an explicit world port.
    fn init_team_with_host(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        host: &mut dyn TeamCatalogHost,
    ) -> Option<Arc<TeamPrototype>> {
        self.init_team_with_controller_and_host(name, owner, is_singleton, dict, None, None, host)
    }

    /// Map/session admission never publishes to the compatibility PlayerList.
    pub fn init_team_owned(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        controller: Option<u32>,
    ) -> Option<Arc<TeamPrototype>> {
        let mut host = CompatibilityTeamCatalogHost;
        self.init_team_owned_with_host(name, owner, is_singleton, dict, controller, &mut host)
    }

    /// Map/session admission through the owning world's explicit catalog port.
    fn init_team_owned_with_host(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        controller: Option<u32>,
        host: &mut dyn TeamCatalogHost,
    ) -> Option<Arc<TeamPrototype>> {
        self.init_team_with_controller_and_host(
            name,
            owner,
            is_singleton,
            dict,
            Some(controller),
            None,
            host,
        )
    }

    /// CPP initTeam singleton creation executes its null-team action before
    /// admitting the next definition. The caller owns that interpreter phase.
    pub fn init_team_owned_with_effects(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        controller: Option<u32>,
    ) -> Option<(Arc<TeamPrototype>, Vec<String>)> {
        let mut host = CompatibilityTeamCatalogHost;
        self.init_team_owned_with_effects_and_host(
            name,
            owner,
            is_singleton,
            dict,
            controller,
            &mut host,
        )
    }

    /// Owned-effect admission through the owning world's explicit catalog port.
    pub fn init_team_owned_with_effects_and_host(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        controller: Option<u32>,
        host: &mut dyn TeamCatalogHost,
    ) -> Option<(Arc<TeamPrototype>, Vec<String>)> {
        let mut effects = Vec::new();
        let prototype = self.init_team_with_controller_and_host(
            name,
            owner,
            is_singleton,
            dict,
            Some(controller),
            Some(&mut effects),
            host,
        )?;
        Some((prototype, effects))
    }

    fn init_team_with_controller_and_host(
        &mut self,
        name: AsciiString,
        owner: AsciiString,
        is_singleton: Bool,
        dict: Option<&Dict>,
        controller: Option<Option<u32>>,
        owned_effects: Option<&mut Vec<String>>,
        host: &mut dyn TeamCatalogHost,
    ) -> Option<Arc<TeamPrototype>> {
        let prototype = self
            .catalog
            .admit_definition(name.clone(), owner, is_singleton, dict, controller, host);
        if is_singleton {
            if let Some(effects) = owned_effects {
                let _ = self.create_inactive_team_collecting_effects(name.as_str(), effects);
            } else {
                let _ = self.create_inactive_team(name.as_str());
            }
        }
        Some(prototype)
    }

    /// Find team prototype by name
    pub fn find_team_prototype(&self, name: &str) -> Option<Arc<TeamPrototype>> {
        self.catalog.find_team_prototype(name)
    }

    /// CPP Team.cpp:1315 prepends newly constructed instances. Restoring an
    /// existing saved ID does not relink it (Team.cpp:1249-1258).
    fn admit_team_instance(&mut self, id: TeamID, team: Arc<RwLock<Team>>) {
        if self.teams.insert(id, team.clone()).is_none() {
            self.instance_order.insert(0, id);
            let guard = team.read().unwrap_or_else(|err| err.into_inner());
            self.instances_by_prototype
                .entry(guard.get_name().to_string())
                .or_default()
                .insert(0, id);
        } else {
            self.rebuild_prototype_instance_order();
        }
    }

    fn rebuild_prototype_instance_order(&mut self) {
        self.instances_by_prototype.clear();
        for &id in &self.instance_order {
            let team = self.teams[&id].read().unwrap_or_else(|err| err.into_inner());
            self.instances_by_prototype
                .entry(team.get_name().to_string())
                .or_default()
                .push(id);
        }
    }

    fn remove_team_instance(&mut self, id: TeamID) {
        let Some(team) = self.teams.remove(&id) else {
            return;
        };
        self.instance_order.retain(|admitted| *admitted != id);
        let team = team.read().unwrap_or_else(|err| err.into_inner());
        let name = team.get_name().as_str();
        if let std::collections::hash_map::Entry::Occupied(mut entry) =
            self.instances_by_prototype.entry(name.to_owned())
        {
            entry.get_mut().retain(|admitted| *admitted != id);
            if entry.get().is_empty() {
                entry.remove_entry();
            }
        }
    }

    /// CPP ScriptEngine.cpp:5933 resolves an existing team without creating it.
    /// Ordinary lookup uses the head of the prototype's admitted instance list,
    /// independently of numeric IDs. A uniquely named calling/condition team
    /// bypasses prototype and singleton activity checks; ambiguous context
    /// requires an instance ID.
    pub fn script_team_member_ids(
        &self,
        name: &str,
        contextual: bool,
    ) -> crate::GameLogicResult<Option<Vec<ObjectID>>> {
        let prototype = self.catalog.find_team_prototype(name);
        if !contextual && prototype.is_none() {
            return Ok(None);
        }
        let mut selected: Option<(bool, Vec<ObjectID>)> = None;
        for id in &self.instance_order {
            let team = self.teams.get(id).ok_or_else(|| {
                crate::GameLogicError::Configuration(format!(
                    "Script team instance order references missing instance {id}"
                ))
            })?;
            let team = team.read().map_err(|error| {
                crate::GameLogicError::Threading(format!(
                    "Cannot read script team instance {id}: {error}"
                ))
            })?;
            if team.get_name().as_str() != name {
                continue;
            }
            if contextual && selected.is_some() {
                return Err(crate::GameLogicError::Configuration(format!(
                    "Script team context '{name}' matches multiple instances; a contextual team ID is required"
                )));
            }
            if selected.is_none() {
                selected = Some((team.is_active(), team.get_members().to_vec()));
            }
            if !contextual {
                break;
            }
        }
        let Some((active, members)) = selected else {
            return Ok(None);
        };
        if !contextual && prototype.is_some_and(|prototype| prototype.is_singleton()) && !active {
            return Ok(None);
        }
        Ok(Some(members))
    }

    /// Script team prototype names declared on the map (C++ TeamFactory prototypes).
    pub fn prototype_names(&self) -> Vec<String> {
        self.catalog.prototype_names()
    }

    /// Find team prototype by ID
    pub fn find_team_prototype_by_id(&self, id: TeamPrototypeID) -> Option<Arc<TeamPrototype>> {
        self.catalog.find_team_prototype_by_id(id)
    }

    pub fn list_team_prototypes(&self) -> Vec<Arc<TeamPrototype>> {
        self.list_team_prototypes_in_admission_order()
    }

    pub fn list_team_prototypes_in_admission_order(&self) -> Vec<Arc<TeamPrototype>> {
        self.catalog.list_team_prototypes_in_admission_order()
    }

    /// Exact admitted controller identity, in original player-list visitation order.
    pub fn owned_team_prototypes_for_controller(&self, controller: u32) -> Vec<Arc<TeamPrototype>> {
        self.catalog.owned_team_prototypes_for_controller(controller)
    }

    /// Index of a prototype in the receiving Player's ordered team list.
    pub fn player_prototype_order_index(&self, controller: u32, name: &str) -> Option<u32> {
        self.catalog.player_prototype_order_index(controller, name)
    }

    /// Restore a complete saved owner visitation catalog. The input has
    /// already been validated against the archive's saved indices.
    pub fn restore_player_prototype_orders(&mut self, entries: &[(String, u32, u32)]) -> bool {
        self.catalog.restore_player_prototype_orders(entries)
    }

    /// CPP Player::iterateObjects: player prototype admission order, then each
    /// prototype's actual instance-list order. Member traversal remains live
    /// in the caller, which resolves each object at its callback point.
    pub fn owned_team_instances_for_controller(&self, controller: u32) -> Vec<Arc<RwLock<Team>>> {
        self.owned_team_prototypes_for_controller(controller)
            .into_iter()
            .flat_map(|prototype| self.find_team_instances(prototype.get_name().as_str()))
            .collect()
    }

    /// Return the receiving controller's prototype and live-instance pairs in
    /// C++ Player::iterateObjects order. The caller executes callbacks only
    /// after this detached list has been collected and the factory unlocked.
    pub(crate) fn owned_team_generic_script_entries(
        &self,
        controller: u32,
    ) -> Vec<(Arc<TeamPrototype>, Arc<RwLock<Team>>)> {
        self.owned_team_prototypes_for_controller(controller)
            .into_iter()
            .flat_map(|prototype| {
                self.find_team_instances(prototype.get_name().as_str())
                    .into_iter()
                    .map(move |team| (Arc::clone(&prototype), team))
            })
            .collect()
    }

    /// Snapshot one prototype's TeamInstanceList at the moment C++ Player::update
    /// reaches that prototype. A previous prototype's synchronous generic hook
    /// can create a team instance that the later prototype's live traversal sees.
    pub(crate) fn generic_script_teams_for_owned_prototype(
        &self,
        controller: u32,
        prototype: &Arc<TeamPrototype>,
    ) -> Vec<Arc<RwLock<Team>>> {
        let name = prototype.get_name().as_str();
        if self
            .catalog
            .owns_prototype_for_controller(controller, prototype)
        {
            self.find_team_instances(name)
        } else {
            Vec::new()
        }
    }

    /// Revalidate only the pending instance after a synchronous hook has run.
    pub(crate) fn owns_generic_instance(
        &self,
        prototype: &Arc<TeamPrototype>,
        team: &Arc<RwLock<Team>>,
    ) -> bool {
        let name = prototype.get_name().as_str();
        self.catalog.owns_prototype(prototype)
            && self
                .instance_order
                .iter()
                .filter_map(|id| self.teams.get(id))
                .any(|current| {
                    Arc::ptr_eq(current, team)
                        && current.read().is_ok_and(|team| team.get_name() == name)
                })
    }

    /// Restore the saved visitation sequence after validating every identity.
    /// Definitions not included in an older partial capsule retain their order.
    pub fn restore_prototype_admission_order(&mut self, names: &[String]) -> GameLogicResult<()> {
        self.catalog
            .restore_prototype_admission_order(names)
            .map_err(GameLogicError::Configuration)
    }

    /// Snapshot hook: next team instance ID allocator value.
    pub fn get_next_team_id(&self) -> TeamID {
        self.team_ids.next()
    }

    /// Snapshot hook: next team prototype ID allocator value.
    pub fn get_next_team_prototype_id(&self) -> TeamPrototypeID {
        self.catalog.next_prototype_id()
    }

    /// Snapshot hook: restore allocator state from save data.
    pub fn set_next_team_ids(
        &mut self,
        next_team_id: TeamID,
        next_team_prototype_id: TeamPrototypeID,
    ) {
        self.team_ids.set_next_at_least_one(next_team_id);
        self.catalog
            .set_next_prototype_id_at_least_one(next_team_prototype_id);
    }

    /// C++ `TeamFactory::xfer` only persists `m_uniqueTeamID`.
    pub fn set_next_team_id(&mut self, next_team_id: TeamID) {
        self.team_ids.set_next(next_team_id);
    }

    /// C++ `TheTeamFactory->createTeamOnPrototype` + `Team::setID`.
    pub fn create_team_on_prototype_with_id(
        &mut self,
        prototype: &TeamPrototype,
        team_id: TeamID,
    ) -> Option<Arc<RwLock<Team>>> {
        if let Some(existing) = self.find_team_by_id(team_id) {
            return Some(existing);
        }

        let name = prototype.get_name().to_string();
        let team = Arc::new(RwLock::new(Team::new(name.clone().into(), team_id)));
        if let Ok(mut team_guard) = team.write() {
            team_guard.set_prototype_recruitable(prototype.is_ai_recruitable());
            team_guard.apply_template_script_hooks(prototype);
        }
        let controller = self.controller_for_prototype(prototype);
        team.write().ok()?.set_controlling_player_id(controller);
        self.admit_team_instance(team_id, team.clone());
        self.team_ids.observe_in_use(team_id);
        Some(team)
    }

    /// Replace a prototype after xfer mutates template fields stored by value.
    pub fn replace_team_prototype(&mut self, prototype: TeamPrototype) {
        self.catalog.replace_team_prototype(prototype);
    }

    /// C++ `TeamFactory::loadPostProcess` — next IDs just over the highest in use.
    pub fn restore_unique_ids_after_load(&mut self) {
        self.catalog.restore_prototype_ids_after_load();
        self.team_ids.restore_after_load(self.teams.keys().copied());
    }

    /// Find team by ID
    pub fn find_team_by_id(&self, team_id: TeamID) -> Option<Arc<RwLock<Team>>> {
        self.teams.get(&team_id).cloned()
    }

    fn find_existing_team_by_name(&self, name: &str) -> Option<Arc<RwLock<Team>>> {
        self.instances_by_prototype
            .get(name)?
            .iter()
            .filter_map(|id| self.teams.get(id))
            .find(|team| !team.is_poisoned())
            .cloned()
    }

    /// Create team from prototype name
    pub fn create_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>> {
        let team = self.create_inactive_team(name)?;
        team.write().ok()?.set_active();
        Some(team)
    }

    /// Create inactive team
    pub fn create_inactive_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>> {
        let mut on_create = Vec::new();
        let team = self.create_inactive_team_collecting_effects(name, &mut on_create);
        self.pending_create_action_scripts.extend(on_create);
        team
    }

    /// The driving interpreter executes these original null-team callbacks
    /// after releasing the factory borrow, at the synchronous creation phase.
    pub fn create_inactive_team_with_owned_effects(
        &mut self,
        name: &str,
    ) -> Option<(Arc<RwLock<Team>>, Vec<String>)> {
        let mut on_create = Vec::new();
        let team = self.create_inactive_team_collecting_effects(name, &mut on_create)?;
        Some((team, on_create))
    }

    fn collect_create_effects(prototype: &TeamPrototype, on_create: &mut Vec<String>) {
        if prototype.get_execute_actions_on_create()
            && !prototype.get_production_condition().is_empty()
        {
            on_create.push(prototype.get_production_condition().to_string());
        }
    }

    fn create_inactive_team_collecting_effects(
        &mut self,
        name: &str,
        on_create: &mut Vec<String>,
    ) -> Option<Arc<RwLock<Team>>> {
        let prototype = self.find_team_prototype(name);
        if prototype.is_none() {
            return None;
        }
        if prototype.as_ref().is_some_and(|p| p.is_singleton()) {
            if let Some(existing) = self.find_existing_team_by_name(name) {
                if let Some(prototype) = prototype.as_deref() {
                    Self::collect_create_effects(prototype, on_create);
                }
                return Some(existing);
            }
        }

        let team_id = self.team_ids.mint();

        let team = Arc::new(RwLock::new(Team::new(name.to_string().into(), team_id)));
        if let Some(ref prototype) = prototype {
            if let Ok(mut team_guard) = team.write() {
                team_guard.set_prototype_recruitable(prototype.is_ai_recruitable());
                team_guard.apply_template_script_hooks(prototype);
            }
            let controller = self.controller_for_prototype(prototype);
            team.write().ok()?.set_controlling_player_id(controller);
        }

        self.admit_team_instance(team_id, team.clone());
        if let Some(prototype) = prototype.as_deref() {
            Self::collect_create_effects(prototype, on_create);
        }
        Some(team)
    }

    /// Find team by name
    pub fn find_team(&mut self, name: &str) -> Option<Arc<RwLock<Team>>> {
        let prototype = self.find_team_prototype(name)?;
        if let Some(team) = self.find_existing_team_by_name(name) {
            return Some(team);
        }
        if !prototype.is_singleton() {
            return self.create_inactive_team(name);
        }
        None
    }

    /// C++ findTeam: only an implicit non-singleton creation runs callbacks.
    /// The caller delivers them synchronously after releasing the factory.
    pub fn find_team_with_owned_effects(
        &mut self,
        name: &str,
    ) -> Option<(Arc<RwLock<Team>>, Vec<String>)> {
        let prototype = self.find_team_prototype(name)?;
        if let Some(team) = self.find_existing_team_by_name(name) {
            return Some((team, Vec::new()));
        }
        if prototype.is_singleton() {
            return None;
        }
        self.create_inactive_team_with_owned_effects(name)
    }

    /// Find all team instances that were created from the same prototype name.
    ///
    /// C++ Reference: `TeamPrototype::iterate_TeamInstanceList()` used by
    /// `ScriptEngine::executeScript()` when `conditionTeamName` is set.
    pub fn find_team_instances(&self, prototype_name: &str) -> Vec<Arc<RwLock<Team>>> {
        self.instances_by_prototype
            .get(prototype_name)
            .into_iter()
            .flatten()
            .filter_map(|id| self.teams.get(id))
            .filter(|team| !team.is_poisoned())
            .cloned()
            .collect()
    }

    /// C++ `Team::setControllingPlayer` changes the shared prototype's owner:
    /// remove it from the old Player list, append it to the destination list,
    /// and make every concrete instance observe the new controller. Return
    /// all sibling rosters for owner-cache refresh and the selected instance's
    /// roster separately for callbacks whose C++ iteration is selected-Team-only.
    pub fn transfer_team_prototype_controller(
        &mut self,
        team_id: TeamID,
        controller: u32,
    ) -> Option<TeamPrototypeControllerTransfer> {
        let team = self.teams.get(&team_id)?.clone();
        let name = match team.read() {
            Ok(team) => team.get_name().to_string(),
            Err(error) => error.into_inner().get_name().to_string(),
        };
        if !self.instance_order.contains(&team_id) {
            return None;
        }
        if !self.catalog.transfer_prototype_controller(&name, controller) {
            return None;
        }

        let mut selected_members = None;
        let mut all_member_ids = Vec::new();
        for id in self.instance_order.iter().copied() {
            let Some(instance) = self.teams.get(&id) else {
                continue;
            };
            let mut instance = match instance.write() {
                Ok(instance) => instance,
                Err(error) => error.into_inner(),
            };
            if instance.get_name().as_str() != name {
                continue;
            }
            let changed_members =
                instance.set_controlling_player_id_for_owned_members(Some(controller));
            let members = if changed_members.is_empty() {
                instance.get_members().to_vec()
            } else {
                changed_members
            };
            all_member_ids.extend(members.iter().copied());
            if id == team_id {
                selected_members = Some(members);
            }
        }
        Some(TeamPrototypeControllerTransfer {
            all_member_ids,
            selected_member_ids: selected_members.unwrap_or_default(),
        })
    }

    /// Return whether this session admitted an explicit prototype controller
    /// entry and its value (`Some(None)` is an admitted unowned prototype).
    pub fn admitted_prototype_controller(&self, name: &str) -> Option<Option<u32>> {
        self.catalog.admitted_prototype_controller(name)
    }

    /// Restore a saved prototype owner onto the receiving factory. The outer
    /// option distinguishes older saves that lack this field from a saved
    /// controller value of `None`.
    pub fn restore_prototype_controller(&mut self, name: &str, controller: Option<u32>) -> bool {
        self.catalog.restore_prototype_controller(name, controller)
    }

    /// C++ DLINK_ITERATOR rereads the current instance's next link after a
    /// synchronous script callback. Use the live admission order, without
    /// retaining a roster or team guard across that callback. A removed cursor
    /// ends the walk; it can never be rebound to another same-name instance.
    pub fn condition_team_after(
        &self,
        prototype_name: &str,
        after: Option<TeamID>,
    ) -> Option<TeamID> {
        let instances = self.instances_by_prototype.get(prototype_name)?;
        let start = match after {
            Some(id) => instances.iter().position(|live| *live == id)? + 1,
            None => 0,
        };
        instances.get(start).copied()
    }

    /// Return all live team instances.
    pub fn get_all_teams(&self) -> Vec<Arc<RwLock<Team>>> {
        self.instance_order
            .iter()
            .filter_map(|id| self.teams.get(id).cloned())
            .collect()
    }

    /// Adjust production priority for a team prototype at runtime.
    ///
    /// C++ parity: `TeamPrototype::increaseAIPriorityForSuccess` /
    /// `TeamPrototype::decreaseAIPriorityForFailure` mutate template runtime state.
    pub fn adjust_team_prototype_priority(
        &mut self,
        prototype_name: &str,
        delta: Int,
    ) -> Option<Int> {
        self.catalog
            .adjust_team_prototype_priority(prototype_name, delta)
    }

    pub fn increase_team_prototype_priority_for_success(
        &mut self,
        prototype_name: &str,
    ) -> Option<Int> {
        self.catalog
            .increase_team_prototype_priority_for_success(prototype_name)
    }

    pub fn decrease_team_prototype_priority_for_failure(
        &mut self,
        prototype_name: &str,
    ) -> Option<Int> {
        self.catalog
            .decrease_team_prototype_priority_for_failure(prototype_name)
    }

    /// Set runtime attack-priority set name for a team prototype.
    pub fn set_team_prototype_attack_priority_name(
        &mut self,
        prototype_name: &str,
        attack_priority_name: &str,
    ) -> bool {
        self.catalog
            .set_team_prototype_attack_priority_name(prototype_name, attack_priority_name)
    }

    /// Notify that team is about to be deleted
    pub fn team_about_to_be_deleted(&mut self, team_id: TeamID) {
        let team_arc = self.teams.get(&team_id).cloned();
        let team_name = team_arc
            .as_ref()
            .and_then(|arc| arc.read().ok().map(|team| team.get_name().to_string()));

        // C++ TeamFactory::teamAboutToBeDeleted — drop override relationships.
        for other in self.teams.values() {
            if let Ok(mut other_guard) = other.try_write() {
                let _ = other_guard.remove_override_team_relationship(team_id);
            }
        }
        if let (Some(team_arc), Ok(list)) = (&team_arc, player_list().read()) {
            if let Ok(team_guard) = team_arc.read() {
                for player_arc in list.iter() {
                    if let Ok(mut player) = player_arc.write() {
                        let _ = player.remove_team_relationship(&team_guard);
                    }
                }
            }
        }

        // C++ Team::~Team — notify scripts, then every Player::preTeamDestroy.
        if let Some(name) = &team_name {
            if let Ok(mut engine) = get_script_engine().write() {
                if let Some(engine) = engine.as_mut() {
                    engine.notify_of_team_destruction(team_id);
                }
            }
        }
        // Live host AIPlayer queues are not leftover IntegratedAiPlayer.
        // C++ Player::preTeamDestroy walks every player; drain on the host tick.
        self.host_pre_team_destroy
            .push((team_id, team_name.as_deref().unwrap_or("").to_string()));

        if let Some(team_arc) = &team_arc {
            let __player_list_arc = player_list();
        if let Ok(list) = __player_list_arc.read() {
                for player_arc in list.iter() {
                    let player_id = player_arc
                        .read()
                        .ok()
                        .map(|player| player.get_player_index() as u32);
                    let Some(player_id) = player_id else {
                        continue;
                    };
                    let _ = crate::ai::integration::with_ai_integration_mut(|manager| {
                        manager.with_ai_player_mut(player_id, |ai| match ai {
                            crate::ai::integration::IntegratedAiPlayer::Standard(player) => {
                                player.ai_pre_team_destroy(team_arc);
                            }
                            crate::ai::integration::IntegratedAiPlayer::Skirmish(player) => {
                                player.ai_pre_team_destroy(team_arc);
                            }
                        })
                    });
                }
            }

            let members = team_arc
                .read()
                .ok()
                .map(|team| team.get_members().to_vec())
                .unwrap_or_default();
            for object_id in members {
                let _ = OBJECT_REGISTRY.with_object_mut(object_id, |object| {
                    let _ = object.set_team(None);
                });
            }
        }

        self.remove_team_instance(team_id);
    }

    /// C++ TeamFactory::teamAboutToBeDeleted, restricted to this factory's metadata.
    /// Main supplies the player/script/member callbacks before finalization; this
    /// path never discovers a Core Player, AI controller, or Object registry.
    pub fn prepare_host_team_deletion(&mut self, team_id: TeamID) -> Option<HostTeamDeletion> {
        let identity = self.teams.get(&team_id)?.clone();
        let (name, members) = {
            let team = identity.read().unwrap_or_else(|e| e.into_inner());
            (team.get_name().to_string(), team.get_members().to_vec())
        };
        for other in self.teams.values() {
            other
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .remove_override_team_relationship(team_id);
        }
        Some(HostTeamDeletion {
            id: team_id,
            name,
            members,
            identity,
        })
    }

    /// Finish only the team prepared above, after synchronous owner callbacks.
    pub fn finalize_host_team_deletion(&mut self, deletion: HostTeamDeletion) -> bool {
        if !self
            .teams
            .get(&deletion.id)
            .is_some_and(|team| Arc::ptr_eq(team, &deletion.identity))
        {
            return false;
        }
        self.remove_team_instance(deletion.id);
        true
    }

    /// C++ TeamPrototype ctor/dtor + initTeam owner lookup (Team.cpp:216-223, 799-800).
    fn controller_for_prototype(&self, prototype: &TeamPrototype) -> Option<u32> {
        let mut host = CompatibilityTeamCatalogHost;
        self.catalog
            .controller_for_prototype_with_host(prototype, &mut host)
    }







    fn drain_pending_create_action_scripts(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_create_action_scripts)
    }

    fn drain_pending_generic_script_evals(&mut self) -> Vec<PendingTeamGenericScriptEval> {
        std::mem::take(&mut self.pending_generic_script_evals)
    }

    /// Drain host `Player::preTeamDestroy` notifications recorded on this factory.
    pub fn take_host_pre_team_destroy_requests(&mut self) -> Vec<(TeamID, String)> {
        std::mem::take(&mut self.host_pre_team_destroy)
    }
}

fn execute_pending_team_create_action_scripts(script_names: Vec<String>) {
    if script_names.is_empty() {
        return;
    }

    // C++ createInactiveTeam: friend_executeAction(action) with NULL team.
    let script_engine = get_script_engine();
    for script_name in script_names {
        let action = {
            let Ok(engine_guard) = script_engine.read() else {
                continue;
            };
            engine_guard
                .as_ref()
                .and_then(|engine| engine.find_script_clone_by_name(&script_name))
                .and_then(|script| script.get_action().cloned())
        };
        let Some(action) = action else {
            continue;
        };
        if let Ok(mut eng) = script_engine.write() {
            if let Some(e) = eng.as_mut() {
                e.friend_execute_action(&action, None);
            }
        }
    }
}

fn execute_pending_team_generic_script_evals(script_evals: Vec<PendingTeamGenericScriptEval>) {
    if script_evals.is_empty() {
        return;
    }
    execute_pending_team_generic_script_evals_with_engine(script_evals, &get_script_engine());
}

fn execute_pending_team_generic_script_evals_with_engine(
    script_evals: Vec<PendingTeamGenericScriptEval>,
    script_engine: &crate::scripting::engine::ScriptEngineHandle,
) {
    use crate::scripting::engine::CanonicalScriptExecutionDriver;
    use generals_sim::scripting::context::ScriptContext;

    if script_evals.is_empty() {
        return;
    }

    for pending in script_evals {
        let team_id = match pending.team.read() {
            Ok(team) if team.should_attempt_generic_script(pending.script_index) => team.get_id(),
            Ok(_) | Err(_) => continue,
        };
        let mut script = match pending
            .prototype
            .take_or_load_generic_script_runtime_checked(pending.script_index, script_engine)
        {
            Ok(Some(script)) => script,
            Err(GenericScriptRuntimeBusy::InFlight) => {
                log::warn!(
                    "Team generic script '{}' was reentered while its runtime was active",
                    pending.script_name
                );
                continue;
            }
            Ok(None) => {
                if let Ok(mut team_guard) = pending.team.write() {
                    team_guard.disable_generic_script_attempt(pending.script_index);
                }
                continue;
            }
        };

        // Take the runtime lease before locking the interpreter. A reentrant
        // attempt on this slot can reject the in-flight lease without waiting
        // on the same interpreter lock.
        let Ok(guard) = script_engine.read() else {
            continue;
        };
        let Some(engine) = guard.as_ref() else {
            continue;
        };
        let frame = engine
            .owning_world_services()
            .map_or(0, |world| world.logic_frame());
        // Team.cpp evaluates the generic conditions directly in the calling
        // team's scope, independent of root active/difficulty/periodic gates.
        let eval_result = engine.evaluate_standalone_conditions_checked(
            &mut script,
            Some(team_id),
            pending.current_player_name.as_deref(),
            frame,
        );

        match eval_result {
            Ok(true) => {
                // CPP Team.cpp:2519 consumes this Team's one-shot before
                // the synchronous action can observe or revisit the slot.
                if script.is_one_shot() {
                    if let Ok(mut team_guard) = pending.team.write() {
                        team_guard.disable_generic_script_attempt(pending.script_index);
                    }
                }
                if let Some(action) = script.get_action() {
                    // C++ friend_executeAction(action, this) — team-scoped.
                    engine.friend_execute_action_with_driver(
                        action,
                        Some(team_id),
                        ScriptContext::at_frame(frame),
                        &mut CanonicalScriptExecutionDriver,
                    );
                }
            }
            Ok(false) => {}
            Err(err) => {
                log::warn!(
                    "Team generic script '{}' evaluation failed for team '{}': {}",
                    pending.script_name,
                    pending.team_name,
                    err
                );
            }
        }
    }
}

#[cfg(test)]
mod canonical_find_order_tests {
    use super::*;

    fn team_id(team: &Arc<RwLock<Team>>) -> TeamID {
        team.read().unwrap().get_id()
    }

    #[test]
    fn find_team_uses_explicit_restored_prototype_head_not_hash_iteration() {
        let mut factory = TeamFactory::new();
        factory
            .init_team_owned("SharedName".into(), "Owner".into(), false, None, Some(7))
            .unwrap();
        // Restore through the session-owned API; each insertion becomes the
        // prototype-list head, matching TeamPrototype's prepend behavior.
        for id in [11, 17, 29] {
            factory
                .restore_owned_team_instance("SharedName", id, Some(7))
                .unwrap();
        }
        assert_eq!(
            factory
                .find_team_instances("SharedName")
                .iter()
                .map(team_id)
                .collect::<Vec<_>>(),
            [29, 17, 11]
        );

        // Form a valid explicit restored list whose head is guaranteed to
        // differ from this HashMap's first same-name value. This avoids a
        // probabilistic red control based on whichever random hash order occurs.
        let hash_first = factory
            .teams
            .values()
            .find(|team| team.read().unwrap().get_name() == "SharedName")
            .map(team_id)
            .unwrap();
        let expected_head = *factory
            .instance_order
            .iter()
            .find(|id| **id != hash_first)
            .unwrap();
        let mut explicit_restore_order = vec![expected_head];
        explicit_restore_order.extend(
            factory
                .instance_order
                .iter()
                .copied()
                .filter(|id| *id != expected_head),
        );
        factory.instance_order = explicit_restore_order;
        factory.rebuild_prototype_instance_order();
        assert_eq!(factory.instance_order.len(), 3);
        assert_eq!(
            factory
                .instance_order
                .iter()
                .copied()
                .collect::<HashSet<_>>()
                .len(),
            3
        );

        let count_before = factory.find_team_instances("SharedName").len();
        let found = factory.find_team("SharedName").unwrap();
        assert_eq!(team_id(&found), expected_head);
        assert_eq!(
            factory.find_team_instances("SharedName").len(),
            count_before
        );
    }

    #[test]
    fn owned_singleton_lookup_reuses_its_instance_and_preserves_create_effects() {
        let mut dict = Dict::new();
        dict.set_bool(key_team_executes_actions_on_create(), true);
        dict.set_ascii_string(key_team_production_condition(), "SingletonCreate");
        let mut factory = TeamFactory::new();
        let (_, init_effects) = factory
            .init_team_owned_with_effects(
                "SharedSingleton".into(),
                "Owner".into(),
                true,
                Some(&dict),
                Some(7),
            )
            .unwrap();
        assert_eq!(init_effects, ["SingletonCreate"]);
        let existing = factory.find_team_instances("SharedSingleton")[0].clone();
        assert_eq!(
            existing.read().unwrap().get_controlling_player_id(),
            Some(7)
        );

        let (reused, effects) = factory
            .create_inactive_team_with_owned_effects("SharedSingleton")
            .unwrap();
        assert!(Arc::ptr_eq(&existing, &reused));
        assert_eq!(effects, ["SingletonCreate"]);
        let found = factory.find_team("SharedSingleton").unwrap();
        assert!(Arc::ptr_eq(&existing, &found));
        assert_eq!(factory.find_team_instances("SharedSingleton").len(), 1);
        assert!(factory.drain_pending_create_action_scripts().is_empty());
    }
}
