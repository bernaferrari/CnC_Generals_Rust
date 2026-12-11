// Team identity, control, recruitable, script hooks
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

impl Team {
    /// Create a new team with the given ID and name
    pub fn new(name: AsciiString, id: TeamID) -> Self {
        Self {
            id,
            name,
            members: Vec::new(),
            controlling_player_id: None,
            state: String::new().into(),
            script_state: TeamScriptState::default(),
            creation_phase: TeamCreationPhase::Ready,
            recruitable: false,
            recruitability_set: false,
            script_on_create: String::new().into(),
            script_on_idle: String::new().into(),
            script_on_enemy_sighted: String::new().into(),
            script_on_all_clear: String::new().into(),
            script_on_destroyed: String::new().into(),
            script_on_unit_destroyed: String::new().into(),
            common_attack_target: AtomicU32::new(INVALID_ID),
            current_waypoint_id: None,
            should_attempt_generic_script: [true; MAX_GENERIC_SCRIPTS],
            team_relations: None,
            player_relations: None,
            factory_has_relationship_overrides: None,
            is_singleton: false,
        }
    }

    /// Get team ID
    pub fn get_id(&self) -> TeamID {
        self.id
    }

    /// Set team ID
    pub fn set_id(&mut self, id: TeamID) {
        self.id = id;
    }

    /// Get team name
    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    /// Get controlling player ID
    pub fn get_controlling_player_id(&self) -> Option<UnsignedInt> {
        self.controlling_player_id
    }

    /// Set controlling player
    pub fn set_controlling_player_id(&mut self, player_id: Option<UnsignedInt>) {
        let members = self.set_controlling_player_id_for_owned_members(player_id);
        if members.is_empty() || dual_world_registry_unavailable() {
            return;
        }

        // C++ parity (Team::setControllingPlayer): refresh partition/shroud state of all members
        // when team control changes.
        for object_id in members {
            let _ = OBJECT_REGISTRY.with_object_mut(object_id, |object_guard| {
                object_guard.handle_partition_cell_maintenance();
            });
        }
    }

    /// Commit this team's controller and release the changed member roster for
    /// the driving store's immediate partition/shroud maintenance. No registry
    /// is selected while this team is borrowed.
    #[must_use]
    pub fn set_controlling_player_id_for_owned_members(
        &mut self,
        player_id: Option<UnsignedInt>,
    ) -> Vec<ObjectID> {
        let changed = self.controlling_player_id != player_id;
        self.controlling_player_id = player_id;
        if changed {
            self.members.clone()
        } else {
            Vec::new()
        }
    }

    /// Get team state
    pub fn get_state(&self) -> &AsciiString {
        &self.state
    }

    /// Set team state
    pub fn set_state(&mut self, state: AsciiString) {
        self.state = state;
    }

    /// Set current waypoint ID for this team (matches C++ Team::setCurrentWaypoint).
    pub fn set_current_waypoint_id(&mut self, waypoint_id: Option<WaypointId>) {
        self.current_waypoint_id = waypoint_id;
    }

    /// Get current waypoint ID for this team.
    pub fn get_current_waypoint_id(&self) -> Option<WaypointId> {
        self.current_waypoint_id
    }

    /// Get count of targetable (alive or building) objects
    pub fn get_targetable_count(&self) -> Int {
        if OBJECT_REGISTRY.is_empty() {
            return 0;
        }
        let mut count: Int = 0;

        // C++ parity (Team::getTargetableCount):
        // count alive members that either have AI or are structures.
        for &object_id in &self.members {
            let Some(countable) = OBJECT_REGISTRY.with_object(object_id, |object_guard| {
                if object_guard.is_effectively_dead() {
                    return false;
                }
                if object_guard.get_ai_update_interface().is_none()
                    && !object_guard.is_kind_of(KindOf::Structure)
                {
                    return false;
                }
                true
            }) else {
                continue;
            };
            if countable {
                count += 1;
            }
        }

        count
    }

    /// Read the stored target without consulting an ambient object registry.
    /// The receiving world validates the returned identity against its own objects.
    pub fn receiving_common_target(&self) -> ObjectID {
        self.common_attack_target.load(Ordering::Relaxed)
    }

    /// Commit a target already admitted by the receiving world's policy.
    pub fn set_receiving_common_target(&mut self, target: ObjectID) {
        self.common_attack_target.store(target, Ordering::Relaxed);
    }

    /// Set team target object
    pub fn set_team_target_object(&mut self, target: ObjectID) {
        if target == INVALID_ID {
            self.common_attack_target
                .store(INVALID_ID, Ordering::Relaxed);
            return;
        }

        // C++ parity: only AI teams set common attack targets, and not on easy difficulty.
        let Some(controller_id) = self.controlling_player_id else {
            return;
        };
        let Some(controller_arc) = player_list()
            .read()
            .ok()
            .and_then(|list| list.get_player(controller_id as Int).cloned())
        else {
            return;
        };
        let Ok(controller) = controller_arc.read() else {
            return;
        };
        if controller.get_player_type() != crate::player::PlayerType::Computer {
            return;
        }
        if controller.get_player_difficulty() == crate::player::GameDifficulty::Easy {
            return;
        }

        self.common_attack_target.store(target, Ordering::Relaxed);
    }

    /// Get team target object
    pub fn get_team_target_object(&self) -> ObjectID {
        let target_id = self.common_attack_target.load(Ordering::Relaxed);
        if target_id == INVALID_ID {
            return INVALID_ID;
        }

        let Some(valid) = OBJECT_REGISTRY.with_object(target_id, |target| {
            let target_status = target.get_status_bits();
            if target_status.contains(ObjectStatusMaskType::STEALTHED)
                && !target_status.contains(ObjectStatusMaskType::DETECTED)
                && !target_status.contains(ObjectStatusMaskType::DISGUISED)
            {
                return false;
            }

            if target.is_effectively_dead() || target.get_contained_by().is_some() {
                return false;
            }

            if target.is_kind_of(KindOf::Aircraft) {
                return false;
            }

            true
        }) else {
            self.common_attack_target
                .store(INVALID_ID, Ordering::Relaxed);
            return INVALID_ID;
        };
        if valid {
            target_id
        } else {
            self.common_attack_target
                .store(INVALID_ID, Ordering::Relaxed);
            INVALID_ID
        }
    }

    /// Whether this team should share a common attack target.
    pub fn attack_common_target(&self) -> Bool {
        let team_name = self.get_name().to_string();
        let published_team_factory = get_team_factory();
        let Ok(factory) = published_team_factory.lock() else {
            return true;
        };
        factory
            .find_team_prototype(&team_name)
            .map(|prototype| prototype.attack_common_target())
            .unwrap_or(true)
    }

    /// Access team member list (read-only).
    /// Set team as active
    pub fn set_active(&mut self) {
        if !self.script_state.active {
            self.script_state.created = true;
            self.script_state.active = true;
        }
    }

    /// Check if team is active
    pub fn is_active(&self) -> Bool {
        self.script_state.active
    }

    pub fn get_see_enemy(&self) -> Bool {
        self.script_state.see_enemy
    }

    pub fn get_prev_see_enemy(&self) -> Bool {
        self.script_state.prev_see_enemy
    }

    pub fn get_was_idle(&self) -> Bool {
        self.script_state.was_idle
    }

    pub fn get_destroy_threshold(&self) -> Int {
        self.script_state.destroy_threshold
    }

    pub fn get_cur_units_count(&self) -> Int {
        self.script_state.cur_units
    }

    /// C++ `Team::xfer` script latches. Must not go through `set_active`
    /// (that forces `created=true` and re-fires OnCreate after load).
    pub fn restore_save_script_state(
        &mut self,
        created: Bool,
        active: Bool,
        see_enemy: Bool,
        prev_see_enemy: Bool,
        was_idle: Bool,
        destroy_threshold: Int,
        cur_units: Int,
        waypoint_id: Option<WaypointId>,
        generic_attempts: &[Bool],
        recruitability_set: Bool,
        recruitable: Bool,
        state: &str,
    ) {
        self.script_state.created = created;
        self.script_state.active = active;
        self.script_state.see_enemy = see_enemy;
        self.script_state.prev_see_enemy = prev_see_enemy;
        self.script_state.was_idle = was_idle;
        self.script_state.destroy_threshold = destroy_threshold;
        self.script_state.cur_units = cur_units;
        self.current_waypoint_id = waypoint_id;
        for (i, &flag) in generic_attempts
            .iter()
            .enumerate()
            .take(MAX_GENERIC_SCRIPTS)
        {
            self.should_attempt_generic_script[i] = flag;
        }
        self.recruitability_set = recruitability_set;
        self.recruitable = recruitable;
        self.state = state.to_string().into();
    }

    /// C++ `Team::xfer` `m_enteredOrExited` + `m_checkEnemySighted`.
    /// Restore writes the two flags only; does not re-run update/OnCreate.
    pub fn restore_save_edge_flags(&mut self, entered_or_exited: Bool, check_enemy_sighted: Bool) {
        self.script_state.entered_or_exited = entered_or_exited;
        self.script_state.check_enemy_sighted = check_enemy_sighted;
    }

    pub fn get_check_enemy_sighted(&self) -> Bool {
        self.script_state.check_enemy_sighted
    }

    /// Check if this team can be recruited by AI/team-building logic.
    pub fn is_recruitable(&self) -> Bool {
        self.recruitable
    }

    /// Returns true if this team has an explicit runtime recruitability override.
    /// Mirrors C++ Team::m_isRecruitablitySet semantics.
    pub fn is_recruitability_set(&self) -> Bool {
        self.recruitability_set
    }

    /// Seed recruitability from prototype defaults without marking a runtime override.
    fn set_prototype_recruitable(&mut self, recruitable: Bool) {
        self.recruitable = recruitable;
        self.recruitability_set = false;
    }

    /// Set whether this team can be recruited.
    pub fn set_recruitable(&mut self, recruitable: Bool) {
        self.recruitable = recruitable;
        self.recruitability_set = true;
    }

    /// Copy script hook fields from the team template.
    pub fn apply_template_script_hooks(&mut self, prototype: &TeamPrototype) {
        self.script_on_create = prototype.get_script_on_create().clone();
        self.script_on_idle = prototype.get_script_on_idle().clone();
        self.script_on_enemy_sighted = prototype.get_script_on_enemy_sighted().clone();
        self.script_on_all_clear = prototype.get_script_on_all_clear().clone();
        self.script_on_destroyed = prototype.get_script_on_destroyed().clone();
        self.script_on_unit_destroyed = prototype.get_script_on_unit_destroyed().clone();
        self.script_state.destroyed_threshold_ratio = prototype.get_destroyed_threshold();
        self.script_state.check_enemy_sighted =
            !self.script_on_enemy_sighted.is_empty() || !self.script_on_all_clear.is_empty();
    }

    pub fn should_attempt_generic_script(&self, index: usize) -> Bool {
        self.should_attempt_generic_script
            .get(index)
            .copied()
            .unwrap_or(false)
    }

    pub fn disable_generic_script_attempt(&mut self, index: usize) {
        if let Some(should_attempt) = self.should_attempt_generic_script.get_mut(index) {
            *should_attempt = false;
        }
    }
}

impl Team {
    /// Failed synchronous creation is terminal for this exact Team instance.
    pub fn creation_failure(&self) -> Option<&str> {
        match &self.creation_phase {
            TeamCreationPhase::Failed(reason) => Some(reason),
            _ => None,
        }
    }
    pub fn creation_is_running(&self) -> bool {
        matches!(self.creation_phase, TeamCreationPhase::Running { .. })
    }
    pub fn begin_creation_actions(&mut self) {
        match &mut self.creation_phase {
            TeamCreationPhase::Ready => {
                self.creation_phase = TeamCreationPhase::Running { depth: 1 }
            }
            TeamCreationPhase::Running { depth } => {
                *depth = depth
                    .checked_add(1)
                    .expect("Team creation nesting exhausted")
            }
            TeamCreationPhase::Failed(_) => panic!("failed Team creation cannot restart"),
        }
    }
    pub fn finish_creation_actions(&mut self, result: Result<(), String>) {
        match (&mut self.creation_phase, result) {
            // A nested failure is the first retained cause even when outer
            // script adapters return success or unwind later.
            (TeamCreationPhase::Failed(_), _) => {}
            (TeamCreationPhase::Running { .. }, Err(reason)) => {
                self.creation_phase = TeamCreationPhase::Failed(reason)
            }
            (TeamCreationPhase::Running { depth }, Ok(())) if *depth > 1 => *depth -= 1,
            (TeamCreationPhase::Running { .. }, Ok(())) => {
                self.creation_phase = TeamCreationPhase::Ready
            }
            (TeamCreationPhase::Ready, _) => panic!("Team creation actions are not running"),
        }
    }
    pub fn validate_creation_snapshot(&self) -> Result<(), String> {
        match &self.creation_phase {
            TeamCreationPhase::Ready => Ok(()),
            TeamCreationPhase::Running { .. } => {
                Err(format!("Team {} has running creation actions", self.id))
            }
            TeamCreationPhase::Failed(reason) => {
                Err(format!("Team {} creation failed: {}", self.id, reason))
            }
        }
    }
}

impl game_engine::common::thing::thing_factory::Team for Team {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn team_id(&self) -> Option<u32> {
        Some(self.get_id())
    }
}
