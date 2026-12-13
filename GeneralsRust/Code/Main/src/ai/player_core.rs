use super::*;

impl AIPlayer {
    /// Create new AI player
    pub fn new(player_id: u32, team: Team, difficulty: AIDifficulty) -> Self {
        Self::new_with_team_factory(
            player_id,
            team,
            difficulty,
            gamelogic::team::TeamFactoryHandle::new(),
        )
    }

    pub(crate) fn new_with_team_factory(
        player_id: u32,
        team: Team,
        difficulty: AIDifficulty,
        team_factory: gamelogic::team::TeamFactoryHandle,
    ) -> Self {
        let personality = AIPersonality::for_team(team);
        Self {
            team_factory,
            player_id,
            team,
            difficulty,
            personality,
            is_active: true,
            enemy_player_id: None,
            base_center: Vec3::ZERO,
            base_center_set: false,
            base_radius: 100.0,
            // Seed from player id (stable per slot); base_center updates don't reseed.
            placement_rng: HostRandomState::seeded(player_id.wrapping_add(0xA17A_0001)),
            building_queue: Vec::new(),
            ordinary_timing: None,
            next_building_visit_token: 1,
            next_building_time: 0.0,
            next_team_queue_time: 0.0,
            next_team_time: 0.0,
            team_seconds: Self::TEAM_SECONDS,
            team_queue: VecDeque::new(),
            team_ready_queue: VecDeque::new(),
            attack_in_progress: false,
            last_attack_time: 0.0,
            defensive_units: Vec::new(),
            last_update_time: 0.0,
            resource_check_time: 0.0,
            frame_to_check_enemy: 0,
            current_strategy: AIStrategy::EarlyGame,
            build_phase: AIBuildPhase::BaseConstruction,
            activity_count: 0,
            next_queue_visit_token: 1,
            production_condition_states: Default::default(),
            skillset_selector: INVALID_SKILLSET_SELECTION,
            structures_to_repair: Vec::new(),
            repair_dozer: None,
            repair_dozer_origin: Vec3::ZERO,
            dozer_queued_for_repair: false,
            dozer_is_repairing: false,
            last_bridge_repair_time: -1.0,
            cur_front_base_defense: 0,
            cur_flank_base_defense: 0,
            cur_front_left_defense_angle: 0.0,
            cur_front_right_defense_angle: 0.0,
            cur_left_flank_left_defense_angle: 0.0,
            cur_left_flank_right_defense_angle: 0.0,
            cur_right_flank_left_defense_angle: 0.0,
            cur_right_flank_right_defense_angle: 0.0,
            skirmish_new_map_applied: false,
            current_warehouse_id: None,
            supply_source_attack_check_frame: 0,
            attacked_supply_center: None,
        }
    }

    /// Keep an authored startup row identifiable through synchronous factory
    /// callbacks. Its actual Object binding is written after BuildAssistant.
    pub(crate) fn reserve_campaign_initial_build_row(
        &mut self,
        index: usize,
        authored: &crate::game_logic::HostAuthoredBuild,
    ) -> Option<u64> {
        let row = self.building_queue.get_mut(index)?;
        if row.template_name != authored.template
            || row.position != Vec3::new(authored.position.0, authored.position.2, authored.position.1)
            || row.object_id.is_some()
        {
            return None;
        }
        self.campaign_build_row_visit(index)
    }

    pub(super) fn campaign_build_row_visit(&mut self, index: usize) -> Option<u64> {
        let row = self.building_queue.get_mut(index)?;
        if row.runtime_visit_token == 0 {
            row.runtime_visit_token = self.next_building_visit_token;
            self.next_building_visit_token = self
                .next_building_visit_token
                .checked_add(1)
                .expect("AI building token exhaustion");
        }
        Some(row.runtime_visit_token)
    }

    pub(crate) fn get_base_center(&self) -> Option<Vec3> {
        self.base_center_set.then_some(self.base_center)
    }

    /// Initialize AI with starting base layout
    pub fn initialize(&mut self, base_position: Vec3) {
        self.base_center = base_position;
        self.base_center_set = false;
        self.setup_base_layout();
        self.setup_initial_strategy();
        // Act on the first host AI update (skirmish vertical-slice pacing).
        self.next_building_time = 0.0;
        self.next_team_queue_time = 0.0;
        self.next_team_time = 0.0;
        self.frame_to_check_enemy = 0;
        // C++-aligned: no artificial negative last_attack to force immediate attacks.
        self.last_attack_time = 0.0;
    }

    /// C++ `AIPlayer::setTeamDelaySeconds`.
    pub fn set_team_delay_seconds(&mut self, delay: i32) {
        if let Some(timing) = self.ordinary_timing.as_mut() {
            timing.team_seconds = delay;
        } else {
            self.team_seconds = delay.max(0) as f32;
        }
    }

    pub(super) fn wake_team_queue(&mut self) {
        if let Some(timing) = self.ordinary_timing.as_mut() {
            timing.team_delay = 0;
        } else {
            self.next_team_queue_time = 0.0;
        }
    }

    pub fn capture_queue_persist(
        &self,
    ) -> crate::save_load::snapshot::ai_player_queue_persist::AIPlayerQueuePersist {
        use crate::save_load::snapshot::ai_player_queue_persist::{
            AIPlayerQueuePersist, AITeamQueuePersist,
        };
        AIPlayerQueuePersist {
            player_id: self.player_id,
            team_queue: self
                .team_queue
                .iter()
                .map(AITeamQueuePersist::from_live)
                .collect(),
            team_ready_queue: self
                .team_ready_queue
                .iter()
                .map(AITeamQueuePersist::from_live)
                .collect(),
            next_building_time: self.next_building_time,
            next_team_queue_time: self.next_team_queue_time,
            next_team_time: self.next_team_time,
            team_seconds: self.team_seconds,
            last_update_time: self.last_update_time,
            current_warehouse_id: self.current_warehouse_id.map(|id| id.0),
            repair_dozer: self.repair_dozer.map(|id| id.0),
            repair_dozer_origin: [
                self.repair_dozer_origin.x,
                self.repair_dozer_origin.y,
                self.repair_dozer_origin.z,
            ],
            structures_to_repair: self.structures_to_repair.iter().map(|id| id.0).collect(),
            dozer_queued_for_repair: self.dozer_queued_for_repair,
            dozer_is_repairing: self.dozer_is_repairing,
            last_bridge_repair_time: self.last_bridge_repair_time,
            skillset_selector: self.skillset_selector,
            cur_front_base_defense: self.cur_front_base_defense,
            cur_flank_base_defense: self.cur_flank_base_defense,
            cur_front_left_defense_angle: self.cur_front_left_defense_angle,
            cur_front_right_defense_angle: self.cur_front_right_defense_angle,
            cur_left_flank_left_defense_angle: self.cur_left_flank_left_defense_angle,
            cur_left_flank_right_defense_angle: self.cur_left_flank_right_defense_angle,
            cur_right_flank_left_defense_angle: self.cur_right_flank_left_defense_angle,
            cur_right_flank_right_defense_angle: self.cur_right_flank_right_defense_angle,
            building_rebuild_counts: self
                .building_queue
                .iter()
                .map(|building| building.rebuild_count)
                .collect(),
            building_destroyed_at_times: self
                .building_queue
                .iter()
                .map(|building| building.destroyed_at_time)
                .collect(),
            building_object_ids: self
                .building_queue
                .iter()
                .map(|building| building.object_id.map(|id| id.0))
                .collect(),
            building_is_built: self
                .building_queue
                .iter()
                .map(|building| building.is_built)
                .collect(),
            building_is_priority: self
                .building_queue
                .iter()
                .map(|building| building.is_priority)
                .collect(),
        }
    }

    pub fn apply_queue_persist(
        &mut self,
        persist: crate::save_load::snapshot::ai_player_queue_persist::AIPlayerQueuePersist,
    ) {
        use crate::save_load::snapshot::ai_player_queue_persist::AITeamQueuePersist;
        self.team_queue = persist
            .team_queue
            .into_iter()
            .map(AITeamQueuePersist::into_live)
            .collect();
        self.team_ready_queue = persist
            .team_ready_queue
            .into_iter()
            .map(AITeamQueuePersist::into_live)
            .collect();
        self.next_building_time = persist.next_building_time;
        self.next_team_queue_time = persist.next_team_queue_time;
        self.next_team_time = persist.next_team_time;
        self.team_seconds = persist.team_seconds;
        self.last_update_time = persist.last_update_time;
        self.current_warehouse_id = persist.current_warehouse_id.map(ObjectId);
        self.repair_dozer = persist.repair_dozer.map(ObjectId);
        self.repair_dozer_origin = glam::Vec3::new(
            persist.repair_dozer_origin[0],
            persist.repair_dozer_origin[1],
            persist.repair_dozer_origin[2],
        );
        self.structures_to_repair = persist
            .structures_to_repair
            .into_iter()
            .map(ObjectId)
            .collect();
        self.dozer_queued_for_repair = persist.dozer_queued_for_repair;
        self.dozer_is_repairing = persist.dozer_is_repairing;
        self.last_bridge_repair_time = persist.last_bridge_repair_time;
        self.skillset_selector = persist.skillset_selector;
        self.cur_front_base_defense = persist.cur_front_base_defense;
        self.cur_flank_base_defense = persist.cur_flank_base_defense;
        self.cur_front_left_defense_angle = persist.cur_front_left_defense_angle;
        self.cur_front_right_defense_angle = persist.cur_front_right_defense_angle;
        self.cur_left_flank_left_defense_angle = persist.cur_left_flank_left_defense_angle;
        self.cur_left_flank_right_defense_angle = persist.cur_left_flank_right_defense_angle;
        self.cur_right_flank_left_defense_angle = persist.cur_right_flank_left_defense_angle;
        self.cur_right_flank_right_defense_angle = persist.cur_right_flank_right_defense_angle;
        // Leftover Player::xfer remaining num_rebuilds. Write spent count only;
        // do not rebuild the INI layout or clear object/under-construction fields.
        for (building, remaining) in self
            .building_queue
            .iter_mut()
            .zip(persist.building_rebuild_counts)
        {
            building.rebuild_count = remaining;
        }
        // Leftover Player::xfer object_timestamp rebuild-delay clock.
        for (building, stamp) in self
            .building_queue
            .iter_mut()
            .zip(persist.building_destroyed_at_times)
        {
            building.destroyed_at_time = stamp;
        }
        // Leftover Player::xfer object_id / under_construction / priority_build.
        for (building, object_id) in self
            .building_queue
            .iter_mut()
            .zip(persist.building_object_ids)
        {
            building.object_id = object_id.map(ObjectId);
        }
        for (building, is_built) in self
            .building_queue
            .iter_mut()
            .zip(persist.building_is_built)
        {
            building.is_built = is_built;
        }
        for (building, is_priority) in self
            .building_queue
            .iter_mut()
            .zip(persist.building_is_priority)
        {
            building.is_priority = is_priority;
        }
    }

    pub fn clear_queue_persist(&mut self) {
        self.ordinary_timing = None;
        self.team_queue.clear();
        self.team_ready_queue.clear();
        self.next_building_time = 0.0;
        self.next_team_queue_time = 0.0;
        self.next_team_time = 0.0;
        self.current_warehouse_id = None;
        self.repair_dozer = None;
        self.structures_to_repair.clear();
        self.dozer_queued_for_repair = false;
        self.dozer_is_repairing = false;
        self.last_bridge_repair_time = -1.0;
        self.skillset_selector = INVALID_SKILLSET_SELECTION;
        self.cur_front_base_defense = 0;
        self.cur_flank_base_defense = 0;
        self.cur_front_left_defense_angle = 0.0;
        self.cur_front_right_defense_angle = 0.0;
        self.cur_left_flank_left_defense_angle = 0.0;
        self.cur_left_flank_right_defense_angle = 0.0;
        self.cur_right_flank_left_defense_angle = 0.0;
        self.cur_right_flank_right_defense_angle = 0.0;
    }

    pub fn retain_queue_object_ids(&mut self, valid: &std::collections::HashSet<ObjectId>) {
        self.structures_to_repair.retain(|id| valid.contains(id));
        if self.repair_dozer.is_some_and(|id| !valid.contains(&id)) {
            self.repair_dozer = None;
        }
        if self
            .current_warehouse_id
            .is_some_and(|id| !valid.contains(&id))
        {
            self.current_warehouse_id = None;
        }
        for team in self
            .team_queue
            .iter_mut()
            .chain(self.team_ready_queue.iter_mut())
        {
            if team.reinforcement_id.is_some_and(|id| !valid.contains(&id)) {
                team.reinforcement_id = None;
            }
            for order in &mut team.work_orders {
                if order.factory_id.is_some_and(|id| !valid.contains(&id)) {
                    order.factory_id = None;
                }
                if order
                    .supply_center_id
                    .is_some_and(|id| !valid.contains(&id))
                {
                    order.supply_center_id = None;
                }
                order.observed_unit_ids.retain(|id| valid.contains(id));
            }
        }
        for building in &mut self.building_queue {
            if building.object_id.is_some_and(|id| !valid.contains(&id)) {
                building.object_id = None;
                building.is_built = false;
            }
        }
    }

    /// Relocate base center and re-seed the structure build queue at the new site.
    ///
    /// Used by host golden combat so AI rebuild soup stays within production-weapon
    /// range without stripping faction templates from the catalog.
    pub fn relocate_base(&mut self, base_position: Vec3) {
        self.base_center = base_position;
        self.base_center_set = false;
        self.building_queue.clear();
        self.setup_base_layout();
    }

    /// Main AI update — C++ `AIPlayer::update` (`AIPlayer.cpp:2987-3002`):
    /// doBaseBuilding → checkReadyTeams → checkQueuedTeams → doTeamBuilding
    /// → doUpgradesAndSkills → updateBridgeRepair.
    /// `AISkirmishPlayer::update` just calls this (`AISkirmishPlayer.cpp:932-935`).
    pub fn update(&mut self, game_logic: &mut GameLogic, current_time: f32) {
        let ai_data = AiDataView::from_world(game_logic);
        self.update_with_ai_data(game_logic, current_time, &ai_data);
    }

    pub(super) fn update_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) {
        let skirmish = self.receiving_is_skirmish_ai(game_logic);
        self.update_with_ai_data_and_team_owner(
            game_logic,
            current_time,
            ai_data,
            skirmish,
            &mut super::team_lifecycle::notify_installed_team_destroy,
        );
    }

    pub(super) fn update_with_ai_data_and_team_owner(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
        skirmish: bool,
        notify: &mut super::team_lifecycle::TeamDestroyObserver<'_>,
    ) {
        if self.update_before_queued_teams(game_logic, current_time, ai_data) {
            self.check_ready_teams(game_logic, current_time);
            self.check_queued_teams_with_owner(game_logic, current_time, skirmish, notify);
            self.update_after_queued_teams(game_logic, current_time, ai_data);
        }
    }

    pub(super) fn update_before_queued_teams(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) -> bool {
        if !self.is_active {
            return false;
        }

        // C++ AISkirmishPlayer::newMap — AIData SideBuildList replaces invented pads.
        self.ensure_skirmish_new_map(game_logic, ai_data);

        self.last_update_time = current_time;
        // C++ Player::preTeamDestroy / AIPlayer::aiPreTeamDestroy — drop wiped
        // TeamInQueue entries before checkReadyTeams / checkQueuedTeams.
        self.purge_destroyed_or_wiped_queued_teams(game_logic);

        // doBaseBuilding
        let _ = self.update_economic_management_with_ai_data(game_logic, current_time, ai_data);
        // checkReadyTeams — activate ready-queue teams (AIPlayer.cpp:2729-2803)
        // Production manager resumes checkReadyTeams with canonical owners.
        true
    }

    pub(super) fn update_after_queued_teams(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) {
        // doTeamBuilding
        self.update_military_management_with_ai_data(game_logic, current_time, ai_data);
        self.update_after_military_management(game_logic, current_time, ai_data);
    }

    pub(super) fn update_after_military_management(
        &mut self,
        game_logic: &mut GameLogic,
        current_time: f32,
        ai_data: &AiDataView,
    ) {
        self.do_upgrades_and_skills_with_ai_data(game_logic, ai_data);
        // updateBridgeRepair — C++ AIPlayer::update never calls checkBridges
        // (scripts do, via leftover findBrokenBridge + clientSafeQuickDoesPathExist).
        self.update_bridge_repair(game_logic, current_time);

        self.update_strategic_decisions(game_logic, current_time);
        // C++ AIPlayer::update never auto-fires specials. Named
        // SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST goes through
        // fire_named_special_power after leftover script dispatch.
    }

    /// Set up initial base building layout.
    ///
    /// Core pads plus the C++ `AIData.ini` `SkirmishBuildList` tech/air
    /// structures and `SideInfo::BaseDefenseStructure1`.  Core pads stay
    /// inside the host 512² MinDistFromEdge residual (|offset| ≤ 100).
    /// Defenses use the C++ approach-path fan, not a fixed +80/+80 pad.
    pub(super) fn setup_base_layout(&mut self) {
        let center = self.base_center;
        // C++ AISkirmishPlayer.cpp:46-59, 1051-1091: base defense fan angles are
        // initialized only in the constructor (and restored via xfer), not reset on newMap.

        // Core base buildings based on team. C++ `newMap` increments rebuilds
        // so the first construction does not spend the last rebuild, and
        // `UNLIMITED_REBUILDS` is a no-op decrement.
        match self.team {
            Team::USA => {
                self.add_layout_building("AmericaCommandCenter", center, UNLIMITED_REBUILDS);
                self.add_layout_building(
                    "AmericaSupplyCenter",
                    center + Vec3::new(50.0, 0.0, 0.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "AmericaPowerPlant",
                    center + Vec3::new(-50.0, 0.0, 0.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "AmericaBarracks",
                    center + Vec3::new(0.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "AmericaWarFactory",
                    center + Vec3::new(100.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                // C++ SkirmishBuildList America: StrategyCenter + Airfield.
                self.add_layout_building(
                    "AmericaStrategyCenter",
                    center + Vec3::new(-100.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "AmericaAirfield",
                    center + Vec3::new(50.0, 0.0, -100.0),
                    UNLIMITED_REBUILDS,
                );
            }
            Team::China => {
                self.add_layout_building("ChinaCommandCenter", center, UNLIMITED_REBUILDS);
                self.add_layout_building(
                    "ChinaSupplyCenter",
                    center + Vec3::new(50.0, 0.0, 0.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "ChinaPowerPlant",
                    center + Vec3::new(-50.0, 0.0, 0.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "ChinaBarracks",
                    center + Vec3::new(0.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "ChinaWarFactory",
                    center + Vec3::new(100.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                // C++ SkirmishBuildList China: PropagandaCenter + Airfield.
                self.add_layout_building(
                    "ChinaPropagandaCenter",
                    center + Vec3::new(-100.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "ChinaAirfield",
                    center + Vec3::new(50.0, 0.0, -100.0),
                    UNLIMITED_REBUILDS,
                );
            }
            Team::GLA => {
                self.add_layout_building("GLACommandCenter", center, UNLIMITED_REBUILDS);
                self.add_layout_building(
                    "GLASupplyStash",
                    center + Vec3::new(50.0, 0.0, 0.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "GLAArmsDealer",
                    center + Vec3::new(0.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                self.add_layout_building(
                    "GLABarracks",
                    center + Vec3::new(-50.0, 0.0, 50.0),
                    UNLIMITED_REBUILDS,
                );
                // C++ SkirmishBuildList GLA: Palace is the tech structure.
                self.add_layout_building(
                    "GLAPalace",
                    center + Vec3::new(100.0, 0.0, -50.0),
                    UNLIMITED_REBUILDS,
                );
            }
            _ => {}
        }

        // C++ `AISkirmishPlayer::buildAIBaseDefense` — first front-fan slot.
        self.queue_front_base_defense(None);
    }

    /// Take over an existing base without running newMap, which intentionally
    /// destroys and respawns the starting command center in a fresh skirmish.
    #[cfg(feature = "game_client")]
    pub(crate) fn adopt_replay_base(&mut self, world: &GameLogic) {
        self.skirmish_new_map_applied = true;
        let mut buildings: Vec<_> = world
            .host_objects()
            .registered_values()
            .filter(|o| {
                o.owner_player_id == Some(self.player_id)
                    && o.is_alive()
                    && o.is_kind_of(KindOf::Structure)
            })
            .collect();
        buildings.sort_unstable_by_key(|o| (!o.is_kind_of(KindOf::CommandCenter), o.id.0));
        let Some(origin) = buildings.first().map(|o| o.get_position()).or_else(|| {
            world
                .host_objects()
                .registered_values()
                .filter(|o| o.owner_player_id == Some(self.player_id) && o.is_alive())
                .min_by_key(|o| o.id.0)
                .map(|o| o.get_position())
        }) else {
            return;
        };
        self.relocate_base(origin);
        let data = AiDataView::from_world(world);
        if let Some(entries) = self.authored_skirmish_build_pads(world, &data)
            && let Some(pads) = self.prepare_skirmish_new_map(world, &data, origin, entries)
        {
            self.building_queue
                .extend(pads.into_iter().map(|(pad, _)| pad));
        }
        for building in buildings {
            let Some(pad) = self.building_queue.iter_mut().find(|pad| {
                pad.object_id.is_none()
                    && (pad
                        .template_name
                        .eq_ignore_ascii_case(&building.template_name)
                        || (building.is_kind_of(KindOf::CommandCenter)
                            && Self::template_is_command_center(world, &pad.template_name)))
            }) else {
                continue;
            };
            pad.position = building.get_position();
            pad.object_id = Some(building.id);
            pad.is_built = true;
        }
        self.compute_center_and_radius_of_base(world);
    }

    pub(crate) fn initialized_on_map(&self) -> bool {
        self.skirmish_new_map_applied
    }

    pub(crate) fn restore_map_initialization(&mut self, initialized: bool) {
        self.skirmish_new_map_applied = initialized;
    }

    /// C++ `AISkirmishPlayer::newMap` — replace invented pads with AIData list.
    pub(super) fn ensure_skirmish_new_map(
        &mut self,
        game_logic: &mut GameLogic,
        ai_data: &AiDataView,
    ) {
        if self.skirmish_new_map_applied {
            return;
        }
        self.skirmish_new_map_applied = true;
        if game_logic
            .get_player(self.player_id)
            .is_some_and(|p| !p.map_side.build_list.is_empty())
        {
            // Campaign/map SidesList already supplied its build queue.
            self.compute_center_and_radius_of_base_in_view(game_logic);
            return;
        }
        let _ = self.apply_skirmish_new_map_with_ai_data(game_logic, ai_data);
    }

    /// C++ `AISkirmishPlayer::newMap` + `adjustBuildList`.
    pub fn apply_skirmish_new_map(&mut self, game_logic: &mut GameLogic) -> bool {
        let ai_data = AiDataView::from_world(game_logic);
        self.apply_skirmish_new_map_with_ai_data(game_logic, &ai_data)
    }

    pub(super) fn apply_skirmish_new_map_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        ai_data: &AiDataView,
    ) -> bool {
        let Some(entries) = self.authored_skirmish_build_pads(game_logic, ai_data) else {
            return false;
        };
        let start_pos = self
            .destroy_owned_command_center(game_logic)
            .unwrap_or(self.base_center);
        let Some(pads) = self.prepare_skirmish_new_map(game_logic, ai_data, start_pos, entries)
        else {
            return false;
        };
        for (mut building, initially_built) in pads {
            if initially_built {
                building.is_built = true;
                building.object_id = game_logic.create_object_for_player(
                    &building.template_name,
                    self.player_id,
                    building.position,
                );
            }
            self.building_queue.push(building);
        }
        self.compute_center_and_radius_of_base_in_view(game_logic);
        true
    }

    /// AISkirmishPlayer.cpp:1055 uses Player::getSide, including the
    /// selected general. The base team alone cannot select its build list.
    pub(super) fn authored_skirmish_build_pads(
        &self,
        game_logic: &GameLogic,
        data: &AiDataView,
    ) -> Option<Vec<SideBuildPad>> {
        let side = self.live_player_side(game_logic)?;
        Self::aidata_side_build_entries(data, &side)
    }

    pub(super) fn prepare_skirmish_new_map(
        &mut self,
        game_logic: &GameLogic,
        ai_data: &AiDataView,
        start_pos: Vec3,
        mut entries: Vec<SideBuildPad>,
    ) -> Option<Vec<(AIBuildingInfo, bool)>> {
        let mut list_cc: Option<Vec3> = None;
        for entry in &mut entries {
            if Self::template_is_command_center(game_logic, &entry.template) {
                entry.initially_built = true;
                // C++ AISkirmishPlayer.cpp:972-980 overwrites buildPos on each
                // CC entry, so the last CC in the build list wins.
                list_cc = Some(entry.position);
            }
        }
        let build_pos = list_cc?;
        // C++ AISkirmishPlayer.cpp:1025-1038 tests `list->getTemplateName()`
        // (the head entry) before transforming each entry; if the head entry
        // is not a CommandCenter, no entries are rotated or translated.
        let rotate_all = entries
            .first()
            .is_some_and(|head| Self::template_is_command_center(game_logic, &head.template));

        let rotate = Self::aidata_rotate_skirmish_bases(ai_data);
        let (lo, hi) = game_logic.world_bounds();
        let width = (hi.x - lo.x).max(1.0);
        let height = (hi.z - lo.z).max(1.0);
        let mut grid_index = 0;
        if start_pos.x > lo.x + width / 3.0 {
            grid_index += 1;
        }
        if start_pos.x > lo.x + 2.0 * width / 3.0 {
            grid_index += 1;
        }
        if start_pos.z > lo.z + height / 3.0 {
            grid_index += 3;
        }
        if start_pos.z > lo.z + 2.0 * height / 3.0 {
            grid_index += 3;
        }
        let mut angle = if rotate {
            match grid_index {
                0 => 0.0,
                1 => std::f32::consts::PI / 4.0,
                2 => std::f32::consts::PI / 2.0,
                3 => -std::f32::consts::PI / 4.0,
                4 => 0.0,
                5 => 3.0 * std::f32::consts::PI / 4.0,
                6 => -std::f32::consts::PI / 2.0,
                7 => -3.0 * std::f32::consts::PI / 4.0,
                _ => std::f32::consts::PI,
            }
        } else {
            0.0
        };
        angle += 3.0 * std::f32::consts::PI / 4.0;
        let s = angle.sin();
        let c = angle.cos();

        self.building_queue.clear();
        // C++ AISkirmishPlayer.cpp:1051-1091: newMap preserves base defense fan angles.
        let mut pads = Vec::with_capacity(entries.len());
        for entry in entries {
            let mut pos = entry.position;
            if rotate_all {
                pos.x -= build_pos.x;
                pos.z -= build_pos.z;
                let new_x = pos.x * c - pos.z * s;
                let new_z = pos.z * c + pos.x * s;
                pos.x = new_x + start_pos.x;
                pos.z = new_z + start_pos.z;
            }
            pos.y = 0.0;

            let rebuilds = if entry.rebuilds < 0 {
                UNLIMITED_REBUILDS
            } else {
                entry.rebuilds as u32
            };
            let mut building = AIBuildingInfo::new(entry.template, pos, rebuilds);
            building.automatic_build = entry.automatically_build;
            building.is_priority = false;
            if !entry.initially_built {
                building.increment_num_rebuilds();
            }
            pads.push((building, entry.initially_built));
        }
        Some(pads)
    }

    /// C++ `AIPlayer::computeCenterAndRadiusOfBase`.
    /// Leftover-calls leftover centroid + axis-abs + geom*0.4 hypot.
    pub fn compute_center_and_radius_of_base(&mut self, game_logic: &GameLogic) {
        self.compute_center_and_radius_of_base_in_view(game_logic)
    }

    fn compute_center_and_radius_of_base_in_view(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        let mut entries: Vec<(f32, f32, f32)> = Vec::new();
        for building in &self.building_queue {
            if building.template_name.is_empty() {
                continue;
            }
            let Some(template) = game_logic.template(&building.template_name) else {
                continue;
            };
            // C++ `getTemplateGeometryInfo().getBoundingCircleRadius()`:
            // always the template geometry, never a zero fallback.
            // Cylinder/sphere bounding circle == majorRadius (Geometry.cpp
            // calcBoundingStuff), so major_radius is the C++ metric.
            let geom_r = template.geometry_info.bounding_circle_radius();
            entries.push((building.position.x, building.position.z, geom_r));
        }
        let (set, cx, cz, radius) =
            generals_sim::ai_placement::compute_base_center_and_radius(&entries);
        self.base_center_set = set;
        self.base_center = Vec3::new(cx, 0.0, cz);
        self.base_radius = radius;
    }

    pub(super) fn destroy_owned_command_center(
        &mut self,
        game_logic: &mut GameLogic,
    ) -> Option<Vec3> {
        let mut found = None;
        for (&id, object) in game_logic.host_objects().registered() {
            if !object.is_alive() {
                continue;
            }
            let ours = game_logic.object_owned_by_player(object, self.player_id);
            if !ours || !object.is_kind_of(KindOf::CommandCenter) {
                continue;
            }
            found = Some((id, object.get_position()));
            break;
        }
        let (id, pos) = found?;
        let _ = game_logic.destroy_object(id);
        // C++ adjustBuildList959 queues deletion; onDelete runs now, while
        // physical removal belongs to GameLogic's end-of-frame phase.
        Some(pos)
    }

    pub(super) fn template_is_command_center(
        game_logic: &(impl AiReadSource + ?Sized),
        template_name: &str,
    ) -> bool {
        // C++ uses KINDOF_COMMANDCENTER only; name peel is invent.
        let game_logic = &AiWorldView::new(game_logic);
        game_logic
            .template(template_name)
            .is_some_and(|template| template.is_kind_of(KindOf::CommandCenter))
    }

    pub(super) fn aidata_rotate_skirmish_bases(ai_data: &AiDataView) -> bool {
        ai_data
            .catalog()
            .map(|data| data.rotate_skirmish_bases)
            .unwrap_or(false)
    }

    pub(super) fn aidata_max_recruit_distance(ai_data: &AiDataView) -> f32 {
        let distance = ai_data
            .catalog()
            .map(|data| data.max_recruit_distance)
            .unwrap_or(0.0);
        if distance > 0.0 { distance } else { 99_999.0 }
    }

    pub(super) fn aidata_side_build_entries(
        ai_data: &AiDataView,
        side: &str,
    ) -> Option<Vec<SideBuildPad>> {
        if let Some(list) = ai_data.catalog().and_then(|catalog| {
            catalog
                .side_build_lists
                .iter()
                .find(|list| list.side == side)
                .filter(|list| !list.entries.is_empty())
        }) {
            return Some(
                list.entries
                    .iter()
                    .map(|entry| SideBuildPad {
                        template: entry.template_name.clone(),
                        position: Vec3::new(entry.location.0, 0.0, entry.location.1),
                        rebuilds: entry.rebuilds,
                        initially_built: entry.initially_built,
                        automatically_build: entry.automatically_build,
                    })
                    .collect(),
            );
        }
        None
    }

    /// C++ `AIData.ini` `SideInfo` name for the live host team.
    /// Base-team fallback when no PlayerTemplate Side is bound.
    pub(super) fn side_info_name(&self) -> Option<&'static str> {
        use crate::game_logic::host_faction_skirmish_residual::{
            SIDE_AMERICA, SIDE_CHINA, SIDE_GLA,
        };
        match self.team {
            Team::USA => Some(SIDE_AMERICA),
            Team::China => Some(SIDE_CHINA),
            Team::GLA => Some(SIDE_GLA),
            _ => None,
        }
    }

    /// C++ `Player::getSide()` — PlayerTemplate Side (`AmericaAirForceGeneral`),
    /// not the three-value host `Team` enum.
    pub(super) fn live_player_side(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> Option<String> {
        let game_logic = &AiWorldView::new(game_logic);
        use crate::game_logic::host_faction_skirmish_residual::find_player_template_residual;
        // Residual Side matches C++ PlayerTemplate.ini (`AmericaAirForceGeneral`).
        // Prefer the bound identity so a leftover store that only copied
        // BaseSide=America cannot collapse ZH generals back to Paladin.
        if let Some(identity) = game_logic.player_template_identity(self.player_id) {
            if let Some(residual) = find_player_template_residual(&identity.template_name) {
                return Some(residual.side.to_string());
            }
        }
        if let Some(template) = game_logic.resolved_player_template(self.player_id) {
            let side = template.get_side();
            if !side.is_empty() {
                return Some(side.to_string());
            }
        }
        self.side_info_name().map(str::to_string)
    }

    pub(super) fn science_names_from_skill_ids(
        ai_data: &AiDataView,
        num_skills: i32,
        skills: &[i32],
    ) -> Vec<String> {
        let n = (num_skills.max(0) as usize).min(skills.len());
        (0..n)
            .filter_map(|i| ai_data.science_name(skills[i]).map(str::to_owned))
            .collect()
    }

    /// Leftover parsed `AIData` `SideInfo` SkillSet1–5 (C++ AIPlayer.cpp:2919-2961).
    pub(super) fn aidata_side_skillsets(
        ai_data: &AiDataView,
        side: &str,
    ) -> Option<[Vec<String>; 5]> {
        let configured = (|| {
            let info = ai_data
                .catalog()?
                .side_info
                .iter()
                .find(|info| info.side.eq_ignore_ascii_case(side))?;
            let sets = [
                Self::science_names_from_skill_ids(
                    ai_data,
                    info.skill_set_1.num_skills,
                    &info.skill_set_1.skills,
                ),
                Self::science_names_from_skill_ids(
                    ai_data,
                    info.skill_set_2.num_skills,
                    &info.skill_set_2.skills,
                ),
                Self::science_names_from_skill_ids(
                    ai_data,
                    info.skill_set_3.num_skills,
                    &info.skill_set_3.skills,
                ),
                Self::science_names_from_skill_ids(
                    ai_data,
                    info.skill_set_4.num_skills,
                    &info.skill_set_4.skills,
                ),
                Self::science_names_from_skill_ids(
                    ai_data,
                    info.skill_set_5.num_skills,
                    &info.skill_set_5.skills,
                ),
            ];
            sets.iter().any(|set| !set.is_empty()).then_some(sets)
        })();
        configured
    }

    /// ZH general residual first sciences when parsed AIData is not loaded.
    pub(super) fn residual_general_skillsets(side: &str) -> Option<[Vec<String>; 5]> {
        use crate::game_logic::host_faction_skirmish_residual::{
            SIDE_AMERICA, SIDE_CHINA, SIDE_GLA, SKIRMISH_AI_SIDE_INFO_RESIDUAL,
        };
        if side.eq_ignore_ascii_case(SIDE_AMERICA)
            || side.eq_ignore_ascii_case(SIDE_CHINA)
            || side.eq_ignore_ascii_case(SIDE_GLA)
        {
            return None;
        }
        let info = SKIRMISH_AI_SIDE_INFO_RESIDUAL
            .iter()
            .find(|info| info.side.eq_ignore_ascii_case(side))?;
        let mut sets = [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        if !info.skill_set1_first.is_empty() {
            sets[0].push(info.skill_set1_first.to_string());
        }
        if !info.skill_set2_first.is_empty() {
            sets[1].push(info.skill_set2_first.to_string());
        }
        sets.iter().any(|set| !set.is_empty()).then_some(sets)
    }

    /// C++ `doUpgradesAndSkills` SideInfo walk: leftover AIData, then residual
    /// general skillsets, then the three-faction hardcoded tables.
    pub(super) fn live_side_skillsets(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
    ) -> [Vec<String>; 5] {
        let ai_data = AiDataView::from_source(game_logic);
        self.live_side_skillsets_with_ai_data(game_logic, &ai_data)
    }

    pub(super) fn live_side_skillsets_with_ai_data(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        ai_data: &AiDataView,
    ) -> [Vec<String>; 5] {
        use crate::game_logic::host_faction_skirmish_residual::{
            SIDE_AMERICA, SIDE_CHINA, SIDE_GLA,
        };
        let game_logic = &AiWorldView::new(game_logic);
        let side = self
            .live_player_side(game_logic)
            .or_else(|| self.side_info_name().map(str::to_string));
        let Some(side) = side.as_deref() else {
            return [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        };
        // C++ AIPlayer.cpp:2919-2926 walks m_sideInfo comparing
        // sideInfo->m_side == m_player->getSide() and returns with no skills
        // when no entry matches (e.g. Boss). Never fall through to the 3-value
        // Team fallback for a resolved non-base side.
        if ai_data
            .catalog()
            .is_some_and(|data| !data.side_info.is_empty())
        {
            return Self::aidata_side_skillsets(ai_data, side)
                .unwrap_or_else(|| [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()]);
        }
        if let Some(sets) = Self::residual_general_skillsets(side) {
            return sets;
        }
        if side.eq_ignore_ascii_case(SIDE_AMERICA)
            || side.eq_ignore_ascii_case(SIDE_CHINA)
            || side.eq_ignore_ascii_case(SIDE_GLA)
        {
            return self
                .side_skillsets()
                .map(|set| set.iter().map(|name| (*name).to_string()).collect());
        }
        [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()]
    }

    /// C++ `AISideInfo::m_baseDefenseStructure1` for this host team.
    pub(super) fn base_defense_structure(&self) -> Option<&'static str> {
        use crate::game_logic::host_faction_skirmish_residual::SKIRMISH_AI_SIDE_INFO_RESIDUAL;
        let side = self.side_info_name()?;
        SKIRMISH_AI_SIDE_INFO_RESIDUAL
            .iter()
            .find(|info| info.side == side)
            .map(|info| info.base_defense_structure1)
    }

    /// C++ `AISkirmishPlayer::buildAIBaseDefense` (`AISkirmishPlayer.cpp:544-555`):
    /// walk parsed `AIData::side_info` for this player's live side and read
    /// `m_baseDefenseStructure1`, falling back to the compiled residual table
    /// only when no parsed `SideInfo` catalog is loaded, and never falling back
    /// through the 3-value `Team` enum when a live side has no `SideInfo`.
    pub(super) fn live_base_defense_structure(
        &self,
        game_logic: Option<&AiWorldView<'_>>,
    ) -> Option<String> {
        use crate::game_logic::host_faction_skirmish_residual::SKIRMISH_AI_SIDE_INFO_RESIDUAL;
        if let Some(gl) = game_logic {
            let ai_data = AiDataView::from_source(gl);
            let side = self
                .live_player_side(gl)
                .or_else(|| self.side_info_name().map(str::to_string));
            let side = side.as_deref()?;
            if let Some(data) = ai_data.catalog().filter(|data| !data.side_info.is_empty()) {
                return data
                    .side_info
                    .iter()
                    .find(|info| info.side.eq_ignore_ascii_case(side))
                    .and_then(|info| {
                        (!info.base_defense_structure_1.is_empty())
                            .then(|| info.base_defense_structure_1.clone())
                    });
            }
            return SKIRMISH_AI_SIDE_INFO_RESIDUAL
                .iter()
                .find(|info| info.side.eq_ignore_ascii_case(side))
                .and_then(|info| {
                    (!info.base_defense_structure1.is_empty())
                        .then(|| info.base_defense_structure1.to_string())
                });
        }
        self.base_defense_structure().map(str::to_string)
    }

    pub fn add_building(&mut self, template_name: &str, position: Vec3, max_rebuilds: u32) {
        let mut building = AIBuildingInfo::new(template_name.to_string(), position, max_rebuilds);
        // Explicit requests (tests / leftover script stamp) are priority pads,
        // not automatic SkirmishBuildList entries.
        building.automatic_build = false;
        building.is_priority = true;
        if self.ordinary_timing.is_some() {
            // Player::addToPriorityBuildList prepends a single build.
            building.max_rebuilds = 1;
            building.set_ordinary_defaults(0.0);
            self.building_queue.insert(0, building);
        } else {
            self.building_queue.push(building);
        }
    }

    /// C++ `AISkirmishPlayer::newMap` layout slot: increment rebuilds so the
    /// first construction does not consume the last rebuild.
    pub(super) fn add_layout_building(
        &mut self,
        template_name: &str,
        position: Vec3,
        max_rebuilds: u32,
    ) {
        let mut building = AIBuildingInfo::new(template_name.to_string(), position, max_rebuilds);
        building.increment_num_rebuilds();
        self.building_queue.push(building);
    }

    /// C++ `TAiData::m_skirmishBaseDefenseExtraDistance` (Default/AIData.ini = 150).
    pub const SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE: f32 =
        generals_sim::ai_economy::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE;

    pub(super) fn reset_base_defense_fan(&mut self) {
        self.cur_front_base_defense = 0;
        self.cur_flank_base_defense = 0;
        self.cur_front_left_defense_angle = 0.0;
        self.cur_front_right_defense_angle = 0.0;
        self.cur_left_flank_left_defense_angle = 0.0;
        self.cur_left_flank_right_defense_angle = 0.0;
        self.cur_right_flank_left_defense_angle = 0.0;
        self.cur_right_flank_right_defense_angle = 0.0;
    }

    /// C++ `AISkirmishPlayer::buildAIBaseDefense(false)` — one front-fan slot.
    pub(super) fn queue_front_base_defense(&mut self, game_logic: Option<&GameLogic>) {
        let game_logic = game_logic.map(AiWorldView::new);
        let game_logic = game_logic.as_ref();
        let Some(defense) = self.live_base_defense_structure(game_logic) else {
            return;
        };
        if let Some(position) = self.place_next_base_defense_structure(game_logic, &defense, false)
        {
            self.add_layout_building(&defense, position, UNLIMITED_REBUILDS);
        }
    }

    /// C++ `AISkirmishPlayer::buildAIBaseDefense` — script `SKIRMISH_BUILD_BASE_DEFENSE_*`.
    pub fn build_script_base_defense(
        &mut self,
        game_logic: Option<&GameLogic>,
        flank: bool,
    ) -> bool {
        let game_logic = game_logic.map(AiWorldView::new);
        let game_logic = game_logic.as_ref();
        let Some(defense) = self.live_base_defense_structure(game_logic) else {
            return false;
        };
        self.build_script_base_defense_structure_in_view(game_logic, &defense, flank)
    }

    /// C++ `AISkirmishPlayer::buildAIBaseDefenseStructure` — script
    /// `SKIRMISH_BUILD_STRUCTURE_FRONT/FLANK`.
    pub fn build_script_base_defense_structure(
        &mut self,
        game_logic: Option<&GameLogic>,
        thing_name: &str,
        flank: bool,
    ) -> bool {
        let view = game_logic.map(AiWorldView::new);
        self.build_script_base_defense_structure_in_view(view.as_ref(), thing_name, flank)
    }

    fn build_script_base_defense_structure_in_view(
        &mut self,
        game_logic: Option<&AiWorldView<'_>>,
        thing_name: &str,
        flank: bool,
    ) -> bool {
        let Some(position) = self.place_next_base_defense_structure(game_logic, thing_name, flank)
        else {
            return false;
        };
        self.add_building(thing_name, position, UNLIMITED_REBUILDS);
        true
    }

    /// Approach goal for the defense fan.
    ///
    /// C++ `buildAIBaseDefenseStructure` (`AISkirmishPlayer.cpp:588-609`,
    /// `Scripts.h:31-33`): closest `Center`/`Flank`/`Backdoor` + `(mpStartIndex + 1)`
    /// waypoint from `m_baseCenter`; if none exists, abort for flank or fall
    /// back to enemy structure bounds center for front.
    pub(super) fn approach_goal(
        &self,
        game_logic: Option<&AiWorldView<'_>>,
        flank: bool,
    ) -> Option<Vec3> {
        if let Some(gl) = game_logic {
            if let Some(player) = gl.get_player(self.player_id) {
                let mp_start = player.start_position + 1;
                let path_label = if flank {
                    if self.cur_flank_base_defense & 1 != 0 {
                        format!("Flank{mp_start}")
                    } else {
                        format!("Backdoor{mp_start}")
                    }
                } else {
                    format!("Center{mp_start}")
                };
                if let Some(way_pos) = gl.closest_waypoint_on_path_host(self.base_center, &path_label)
                {
                    return Some(way_pos);
                }
            }
            if flank {
                return None;
            }
            if let Some(enemy_id) = self.enemy_player_id {
                if gl.get_player(enemy_id).is_some() {
                    return Some(self.find_enemy_base_center(gl, enemy_id));
                }
            }
            for player_id in 0..8u32 {
                if player_id == self.player_id {
                    continue;
                }
                if let Some(player) = gl.get_player(player_id) {
                    if player.team != self.team && player.is_alive {
                        return Some(self.find_enemy_base_center(gl, player_id));
                    }
                }
            }
        }
        if flank {
            return None;
        }
        // C++ no-waypoint front fallback is enemy bounds; without an enemy,
        // `find_enemy_base_center` uses the opposite corner (`-base_center`).
        Some(-self.base_center)
    }

    /// C++ `AISkirmishPlayer::buildAIBaseDefenseStructure` (`AISkirmishPlayer.cpp:580-686`).
    ///
    /// Walks the left/right approach fan until a legal pad is found or the
    /// angle exceeds π/3.
    pub(super) fn place_next_base_defense_structure(
        &mut self,
        game_logic: Option<&AiWorldView<'_>>,
        thing_name: &str,
        flank: bool,
    ) -> Option<Vec3> {
        loop {
            let goal = self.approach_goal(game_logic, flank)?;
            let mut offset_x = goal.x - self.base_center.x;
            let mut offset_z = goal.z - self.base_center.z;
            let length = (offset_x * offset_x + offset_z * offset_z).sqrt();
            if length > 0.001 {
                offset_x /= length;
                offset_z /= length;
            } else {
                offset_x = 1.0;
                offset_z = 0.0;
            }
            let defense_distance = self.base_radius + Self::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE;
            offset_x *= defense_distance;
            offset_z *= defense_distance;

            // C++ AISkirmishPlayer.cpp:619:
            // `structureRadius = tTemplate->getTemplateGeometryInfo().getBoundingCircleRadius()`.
            let structure_radius = game_logic
                .and_then(|gl| gl.template(thing_name))
                .map(|t| t.geometry_info.bounding_circle_radius())
                .filter(|&r| r > 0.0)
                .unwrap_or(20.0);
            let base_circumference = 2.0 * std::f32::consts::PI * defense_distance.max(1.0);
            let angle_offset =
                2.0 * std::f32::consts::PI * (structure_radius * 4.0 / base_circumference);

            let angle = if flank {
                let selector = self.cur_flank_base_defense >> 1;
                if self.cur_flank_base_defense & 1 != 0 {
                    if selector & 1 != 0 {
                        self.cur_left_flank_right_defense_angle -= angle_offset;
                        self.cur_left_flank_right_defense_angle
                    } else {
                        let result = self.cur_left_flank_left_defense_angle;
                        self.cur_left_flank_left_defense_angle += angle_offset;
                        result
                    }
                } else if selector & 1 != 0 {
                    self.cur_right_flank_right_defense_angle -= angle_offset;
                    self.cur_right_flank_right_defense_angle
                } else {
                    let result = self.cur_right_flank_left_defense_angle;
                    self.cur_right_flank_left_defense_angle += angle_offset;
                    result
                }
            } else if self.cur_front_base_defense & 1 != 0 {
                self.cur_front_right_defense_angle -= angle_offset;
                self.cur_front_right_defense_angle
            } else {
                let result = self.cur_front_left_defense_angle;
                self.cur_front_left_defense_angle += angle_offset;
                result
            };

            if angle > std::f32::consts::PI / 3.0 {
                return None;
            }

            let s = angle.sin();
            let c = angle.cos();
            let mut build_pos = self.base_center;
            build_pos.x += offset_x * c - offset_z * s;
            build_pos.z += offset_z * c + offset_x * s;

            if flank {
                self.cur_flank_base_defense += 1;
            } else {
                self.cur_front_base_defense += 1;
            }

            let legal = game_logic
                .map(|gl| gl.is_location_legal_to_build(self.player_id, build_pos, thing_name))
                .unwrap_or(true);
            if legal {
                return Some(build_pos);
            }
        }
    }

    /// If a queued front-defense pad is illegal, walk the C++ fan for a new pad.
    pub(super) fn relocate_defense_if_illegal(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        index: usize,
    ) {
        let game_logic = &AiWorldView::new(game_logic);
        let Some(building) = self.building_queue.get(index) else {
            return;
        };
        let name = building.template_name.clone();
        let position = building.position;
        if self.live_base_defense_structure(Some(game_logic)).as_deref() != Some(name.as_str()) {
            return;
        }
        if game_logic.is_location_legal_to_build(self.player_id, position, &name) {
            return;
        }
        if let Some(next) = self.place_next_base_defense_structure(Some(game_logic), &name, false) {
            if let Some(building) = self.building_queue.get_mut(index) {
                building.position = next;
            }
        }
    }

    /// Set up initial AI strategy based on personality
    pub(super) fn setup_initial_strategy(&mut self) {
        self.current_strategy = AIStrategy::EarlyGame;
        self.build_phase = AIBuildPhase::BaseConstruction;

        // Retail AIData StructureSeconds=0 / TeamSeconds=10.  C++ arms the
        // first team at m_teamSeconds for every difficulty; difficulty never
        // scales these timers.
        self.next_building_time = self.last_update_time + Self::STRUCTURE_SECONDS;
        self.next_team_time = self.last_update_time + self.team_seconds;
    }

    /// C++ `AISkirmishPlayer::acquireEnemy` (`AISkirmishPlayer.cpp:461-522`).
    pub(super) fn update_enemy_assessment(
        &mut self,
        game_logic: &mut GameLogic,
        _current_time: f32,
    ) {
        // C++ `getAiEnemy`: `frame >= m_frameToCheckEnemy` (initially 0, so the first
        // check is immediate), then the deadline advances 5 seconds of logic frames.
        let frame = game_logic.get_frame();
        if frame < self.frame_to_check_enemy {
            return;
        }
        self.frame_to_check_enemy = frame.wrapping_add(5 * LOGIC_FRAMES_PER_SECOND as u32);
        let mut active = vec![(self.player_id, self.enemy_player_id)];
        self.acquire_enemy_recursive(game_logic, &mut active);
    }

    fn acquire_enemy_recursive(
        &mut self,
        game_logic: &mut GameLogic,
        active: &mut Vec<(u32, Option<u32>)>,
    ) {

        let build_facilities = AiWorldView::new(game_logic).build_facility_template_names();
        // C++ keeps the current enemy unless it is in bad shape; liveness and
        // relationship are not re-tested here.
        if let Some(enemy_id) = self.enemy_player_id {
            if let Some(enemy) = game_logic.get_player(enemy_id) {
                if !self.player_in_bad_shape(game_logic, enemy, &build_facilities) {
                    return;
                }
            }
        }

        let mut best_enemy: Option<u32> = None;
        let mut best_distance_sqr = HUGE_DIST * HUGE_DIST;

        // C++ scans numeric player slots; strict distance comparison keeps the
        // first slot on ties regardless of the world's HashMap bucket order.
        let mut player_ids: Vec<u32> = game_logic.get_players().keys().copied().collect();
        player_ids.sort_unstable();
        for &player_id in &player_ids {
            if player_id == self.player_id {
                continue;
            }
            let Some(player) = game_logic.get_player(player_id) else {
                continue;
            };
            if !self.player_is_enemy(game_logic, player) {
                continue;
            }
            if !self.player_has_any_objects(game_logic, player_id) {
                continue;
            }

            let in_bad_shape = self.player_in_bad_shape(game_logic, player, &build_facilities);
            // C++ always centers on getPlayerStructureBounds, which is the
            // zero region (map origin) when the player owns no structures.
            let (min_x, min_z, max_x, max_z) = self.player_structure_bounds(game_logic, player_id);
            let enemy_center = Vec3::new(
                min_x + (max_x - min_x) * 0.5,
                0.0,
                min_z + (max_z - min_z) * 0.5,
            );
            let dx = enemy_center.x - self.base_center.x;
            let dz = enemy_center.z - self.base_center.z;
            let mut dist_sqr = dx * dx + dz * dz;
            if in_bad_shape {
                dist_sqr = HUGE_DIST * HUGE_DIST * 0.5;
            }
            for &other_id in &player_ids {
                if other_id == player_id
                    || !game_logic.get_player(other_id).is_some_and(|peer| peer.map_side.is_skirmish_ai)
                {
                    continue;
                }
                let other_target = Self::query_peer_enemy(game_logic, other_id, active);
                if other_target == Some(player_id) {
                    dist_sqr += 500.0 * 500.0;
                }
                if other_target == Some(self.player_id) {
                    dist_sqr -= 25.0 * 25.0;
                    if dist_sqr < 0.0 {
                        dist_sqr = 0.0;
                    }
                }
            }
            if dist_sqr < best_distance_sqr {
                best_distance_sqr = dist_sqr;
                best_enemy = Some(player_id);
            }
        }

        // C++ only replaces when bestEnemy != NULL && bestEnemy != m_currentEnemy.
        let Some(best) = best_enemy else {
            return;
        };
        if self.enemy_player_id == Some(best) {
            return;
        }
        self.enemy_player_id = Some(best);
        log::debug!(
            "AI Player {} ({}) targeting enemy Player {}",
            self.player_id,
            self.team.get_name(),
            best
        );
    }

    pub(super) fn query_peer_enemy(
        game_logic: &mut GameLogic,
        player_id: u32,
        active: &mut Vec<(u32, Option<u32>)>,
    ) -> Option<u32> {
        if let Some((_, target)) = active.iter().find(|(id, _)| *id == player_id) {
            return *target;
        }
        let frame = game_logic.get_frame();
        let cached = game_logic.ai_manager.ai_players.get(&player_id)?;
        if frame < cached.frame_to_check_enemy {
            return cached.enemy_player_id;
        }
        let mut peer = game_logic.ai_manager.ai_players.remove(&player_id)?;
        peer.frame_to_check_enemy = frame.wrapping_add(5 * LOGIC_FRAMES_PER_SECOND as u32);
        active.push((player_id, peer.enemy_player_id));
        peer.acquire_enemy_recursive(game_logic, active);
        active.pop();
        let target = peer.enemy_player_id;
        game_logic.ai_manager.ai_players.insert(player_id, peer);
        target
    }

    /// C++ `AISkirmishPlayer::acquireEnemy` candidate filter:
    /// `m_player->getRelationship(curPlayer->getDefaultTeam()) == ENEMIES`.
    /// Faction is not identity: same-faction players can be enemies and
    /// different factions default to NEUTRAL.
    pub(super) fn player_is_enemy(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        player: &Player,
    ) -> bool {
        AiWorldView::new(game_logic).player_relationship_to_default_team(self.player_id, player.id)
            == game_engine::common::game_common::Relationship::Enemies
    }

    /// C++ `Player::hasAnyObjects` → `Team::hasAnyObjects` over the player's
    /// own teams (Team.cpp:1751-1779): skip dead, destroyed, projectiles,
    /// inert objects and mines.
    pub(super) fn player_has_any_objects(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        player_id: u32,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic.host_objects().registered_values().any(|object| {
            game_logic.object_owned_by_player(object, player_id)
                && !Self::object_dead_or_destroyed(object)
                && !object.is_kind_of(KindOf::Projectile)
                && !object.is_kind_of(KindOf::Inert)
                && !object.is_kind_of(KindOf::Mine)
        })
    }

    /// C++ `Player::hasAnyUnits` → `Team::hasAnyUnits` (Team.cpp:1705-1727):
    /// any live member that is not a structure, projectile or mine.
    pub(super) fn player_has_any_units(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        player_id: u32,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic.host_objects().registered_values().any(|object| {
            game_logic.object_owned_by_player(object, player_id)
                && !Self::object_dead_or_destroyed(object)
                && !object.is_kind_of(KindOf::Structure)
                && !object.is_kind_of(KindOf::Projectile)
                && !object.is_kind_of(KindOf::Mine)
        })
    }

    /// C++ `Player::hasAnyBuildFacility` → `Team::hasAnyBuildFacility`
    /// (Team.cpp:2493-2502): any member whose template `isBuildFacility()`.
    /// C++ does not test liveness; members leave the team list when destroyed.
    pub(super) fn player_has_any_build_facility(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        player_id: u32,
        build_facilities: &std::collections::HashSet<String>,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        game_logic.host_objects().registered_values().any(|object| {
            game_logic.object_owned_by_player(object, player_id)
                && !object.status.destroyed
                && build_facilities.contains(&object.template_name.to_ascii_lowercase())
        })
    }

    /// C++ `AISkirmishPlayer::acquireEnemy` "in bad shape":
    /// `!hasAnyUnits() || !hasAnyBuildFacility()`.
    pub(super) fn player_in_bad_shape(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        player: &Player,
        build_facilities: &std::collections::HashSet<String>,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        !self.player_has_any_units(game_logic, player.id)
            || !self.player_has_any_build_facility(game_logic, player.id, build_facilities)
    }

    fn object_dead_or_destroyed(object: &crate::game_logic::Object) -> bool {
        !object.is_alive() || object.status.effectively_dead || object.status.destroyed
    }
}

#[cfg(test)]
mod aidata_archive_tests {
    use super::*;
    use game_engine::common::ini::ini_ai_data;
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file_system::FileSystemBackend as _;
    use game_engine::common::system::file_system::get_file_system;
    use game_engine::common::system::local_file_system::LocalFileSystem;
    use game_engine::common::system::subsystem_interface::SubsystemInterface as CommonSubsystemInterface;
    use std::sync::{Arc, RwLock};

    // Existing parser adapter, scoped synchronously to this test operation.
    // Restore the previous store even if an assertion panics.
    struct ScopedAiData {
        store: Arc<RwLock<ini_ai_data::AIDataStore>>,
        previous: Option<Arc<RwLock<ini_ai_data::AIDataStore>>>,
    }

    impl ScopedAiData {
        fn install() -> Self {
            let store = Arc::new(RwLock::new(ini_ai_data::AIDataStore::default()));
            let previous = ini_ai_data::install_ai_data_store(Arc::clone(&store));
            Self { store, previous }
        }
    }

    impl Drop for ScopedAiData {
        fn drop(&mut self) {
            if let Some(previous) = self.previous.take() {
                ini_ai_data::install_ai_data_store(previous);
            } else {
                ini_ai_data::uninstall_ai_data_store_if_current(&self.store);
            }
        }
    }

    fn assets_root() -> Option<std::path::PathBuf> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        root.join("INIZH.big").is_file().then_some(root)
    }

    /// (d) INIZH.big carries `Data\INI\Default\AIData.ini`; the store must
    /// populate from it (SkirmishBuildList America et al.) before match
    /// start consumers read it.
    #[test]
    #[ignore = "requires user-provided retail INIZH.big; run explicitly with --ignored"]
    fn aidata_store_populates_from_inizh_big() {
        let assets = assets_root().expect("retail INIZH.big under Main/assets is required");
        {
            let file_system = get_file_system();
            let mut guard = file_system.lock().expect("FileSystem lock");
            let local: &mut LocalFileSystem = guard.ensure_backend(LocalFileSystem::new);
            local.add_search_path(&assets);
            let big: &mut BigArchiveBackend = guard.ensure_backend(BigArchiveBackend::new);
            big.add_search_path(&assets);
            big.reset();
            guard.clear_cache();
            let _ = CommonSubsystemInterface::init(&mut *guard);
        }

        // Each independently owned store must initialize, regardless of earlier
        // synthetic data or a previous successful bootstrap in this process.
        for _ in 0..2 {
            let scoped = ScopedAiData::install();
            let target = Arc::new(RwLock::new(ini_ai_data::AIDataStore::default()));
            for path in ["Data/INI/Default/AIData.ini", "Data/INI/AIData.ini"] {
                let mut ini = game_engine::common::ini::INI::new();
                ini.set_ai_data_store_target(Arc::clone(&target));
                ini.load(path, game_engine::common::ini::INILoadType::Overwrite)
                    .expect("archived AIData parses through the explicit target");
            }
            assert!(Arc::ptr_eq(
                &ini_ai_data::get_ai_data_store(),
                &scoped.store
            ));
            assert!(scoped.store.read().unwrap().get_active().is_none());
            let guard = target.read().expect("AI data store read lock");
            let data = guard.get_active().expect("AIData store populated");
            let america = data
                .side_build_lists
                .iter()
                .find(|list| list.side.eq_ignore_ascii_case("America"))
                .expect("retail SkirmishBuildList America");
            assert!(
                !america.entries.is_empty(),
                "America build list must carry structure entries"
            );
        }
    }
}
