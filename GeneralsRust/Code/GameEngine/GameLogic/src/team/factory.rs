/// Team factory for managing team prototypes and instances (matching C++ TeamFactory)
#[derive(Debug)]
pub struct TeamFactory {
    catalog: TeamPrototypeCatalog,
    team_ids: TeamIdAllocator,
    teams: TeamInstanceRoster<Team>,
    /// Instance-owned fast-path flag set when any admitted team carries a
    /// team or player relationship override.
    has_relationship_overrides: Arc<std::sync::atomic::AtomicBool>,
}

/// One still-visible team whose deletion is driven by an explicit Main owner.
/// The identity pin prevents callbacks from finalizing a replacement with the same ID.
#[derive(Debug)]
pub struct HostTeamDeletion {
    id: TeamID,
    name: String,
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
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Default for TeamFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamFactory {
    /// Create new team factory
    pub(crate) fn new() -> Self {
        Self {
            catalog: TeamPrototypeCatalog::new(),
            team_ids: TeamIdAllocator::new(),
            teams: TeamInstanceRoster::default(),
            has_relationship_overrides: Arc::new(std::sync::atomic::AtomicBool::new(false)),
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

    /// Reset team factory
    pub fn reset(&mut self) {
        let mut host = CompatibilityTeamCatalogHost;
        self.reset_with_host(&mut host);
    }

    /// Reset through the owning world's explicit catalog port.
    pub fn reset_with_host(&mut self, host: &mut dyn TeamCatalogHost) {
        self.catalog.clear_with_host(host);
        self.teams.clear();
        self.team_ids.reset();
        self.has_relationship_overrides
            .store(false, std::sync::atomic::Ordering::Release);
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
            &mut effects,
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
        effects: &mut Vec<String>,
        host: &mut dyn TeamCatalogHost,
    ) -> Option<Arc<TeamPrototype>> {
        let prototype = self
            .catalog
            .admit_definition(name.clone(), owner, is_singleton, dict, controller, host);
        if is_singleton {
            let _ = self.create_inactive_team_collecting_effects(name.as_str(), effects);
        }
        Some(prototype)
    }

    /// Find team prototype by name
    pub fn find_team_prototype(&self, name: &str) -> Option<Arc<TeamPrototype>> {
        self.catalog.find_team_prototype(name)
    }

    /// The receiving world's simulation-owned instance table.
    pub fn instances(&self) -> &TeamInstanceRoster<Team> {
        &self.teams
    }

    fn admit_team_instance(&mut self, id: TeamID, team: Arc<RwLock<Team>>) {
        if let Ok(mut guard) = team.write() {
            guard.bind_factory_override_flag(Arc::clone(&self.has_relationship_overrides));
        }
        self.teams.admit(id, team, |team| team.get_name().as_str());
    }

    pub(crate) fn rebind_relationship_override_flag(
        &mut self,
        flag: Arc<std::sync::atomic::AtomicBool>,
    ) {
        let mut any = self
            .has_relationship_overrides
            .load(std::sync::atomic::Ordering::Acquire);
        for team_arc in self.teams.values() {
            if let Ok(mut guard) = team_arc.write() {
                any |= guard.has_any_relationship_override();
                guard.bind_factory_override_flag(Arc::clone(&flag));
            }
        }
        flag.store(any, std::sync::atomic::Ordering::Release);
        self.has_relationship_overrides = flag;
    }

    fn remove_team_instance(&mut self, id: TeamID) {
        self.teams.remove(id, |team| team.get_name().as_str());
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

    pub(crate) fn list_team_prototypes_in_admission_order(&self) -> Vec<Arc<TeamPrototype>> {
        self.catalog.list_team_prototypes_in_admission_order()
    }

    /// Exact admitted controller identity, in original player-list visitation order.
    pub fn owned_team_prototypes_for_controller(&self, controller: u32) -> Vec<Arc<TeamPrototype>> {
        self.catalog.owned_team_prototypes_for_controller(controller)
    }

    pub fn visit_owned_prototype_names(
        &self,
        controller: Option<u32>,
        visit: impl FnMut(&str) -> bool,
    ) {
        self.catalog.visit_owned_prototype_names(controller, visit)
    }

    /// Zero-allocation check matching `owned_team_prototypes_for_controller(controller)`
    /// membership for one exact prototype identity.
    pub fn controller_owns_prototype(&self, controller: u32, prototype: &Arc<TeamPrototype>) -> bool {
        self.catalog.controller_owns_prototype(controller, prototype)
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
            .flat_map(|prototype| self.instances().snapshot_for_prototype(prototype.get_name().as_str()))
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
                self.instances().snapshot_for_prototype(prototype.get_name().as_str())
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
        if self.instances().condition_after(name, None).is_none() {
            return Vec::new();
        }
        if self
            .catalog
            .owns_prototype_for_controller(controller, prototype)
        {
            self.instances().snapshot_for_prototype(name)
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
        if !self.catalog.owns_prototype(prototype) {
            return false;
        }
        let Ok(guard) = team.read() else {
            return false;
        };
        if guard.get_name().as_str() != name {
            return false;
        }
        let id = guard.get_id();
        drop(guard);
        self.teams
            .find_by_id(id)
            .is_some_and(|current| Arc::ptr_eq(&current, team))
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

    /// C++ `TeamFactory::xfer` only persists `m_uniqueTeamID`.
    pub fn set_next_team_id(&mut self, next_team_id: TeamID) {
        self.team_ids.set_next(next_team_id);
    }

    /// Replace a prototype after xfer mutates template fields stored by value.
    pub fn replace_team_prototype(&mut self, prototype: TeamPrototype) {
        self.catalog.replace_team_prototype(prototype);
    }

    fn find_existing_team_by_name(&self, name: &str) -> Option<Arc<RwLock<Team>>> {
        self.teams.first_for_prototype(name)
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
        prototype.as_ref()?;
        if prototype.as_ref().is_some_and(|p| p.is_singleton())
            && let Some(existing) = self.find_existing_team_by_name(name) {
                if let Some(prototype) = prototype.as_deref() {
                    Self::collect_create_effects(prototype, on_create);
                }
                return Some(existing);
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

    /// C++ `Team::setControllingPlayer` changes the shared prototype's owner:
    /// remove it from the old Player list, append it to the destination list,
    /// and make every concrete instance observe the new controller. Return
    /// all sibling rosters for owner-cache refresh and the selected instance's
    /// roster separately for callbacks whose C++ iteration is selected-Team-only.
    pub(crate) fn transfer_team_prototype_controller(
        &mut self,
        team_id: TeamID,
        controller: u32,
    ) -> Option<TeamPrototypeControllerTransfer> {
        let team = self.teams.get(&team_id)?.clone();
        let name = crate::read_or_recover(&team).get_name().to_string();
        if !self.teams.ordered_ids().contains(&team_id) {
            return None;
        }
        if !self.catalog.transfer_prototype_controller(&name, controller) {
            return None;
        }

        let mut selected_members = None;
        let mut all_member_ids = Vec::new();
        for id in self.teams.ordered_ids().iter().copied() {
            let Some(instance) = self.teams.get(&id) else {
                continue;
            };
            let mut instance = crate::write_or_recover(instance);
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

    /// C++ TeamFactory::teamAboutToBeDeleted, restricted to this factory's metadata.
    /// Main supplies the player/script/member callbacks before finalization; this
    /// path never discovers a Core Player, AI controller, or Object registry.
    pub fn prepare_host_team_deletion(&mut self, team_id: TeamID) -> Option<HostTeamDeletion> {
        let identity = self.teams.get(&team_id)?.clone();
        let (name, members) = {
            let team = crate::read_or_recover(&identity);
            (team.get_name().to_string(), team.get_members().to_vec())
        };
        for other in self.teams.values() {
            crate::write_or_recover(other).remove_override_team_relationship(team_id);
        }
        Some(HostTeamDeletion {
            id: team_id,
            name,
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
}
