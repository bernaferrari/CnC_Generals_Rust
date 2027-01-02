use super::*;

/// Complete Player class (matching C++ Player)
#[derive(Debug)]
pub struct Player {
    // Core identity
    pub(super) player_index: PlayerIndex,
    pub(super) player_name_key: NameKeyType,
    pub(super) player_display_name: String,
    pub(super) player_template: Option<Arc<PlayerTemplate>>,

    // Gameplay properties
    pub(super) player_type: PlayerType,
    pub(super) side: String,
    pub(super) base_side: String,
    pub(super) color: Color,
    pub(super) night_color: Color,
    pub(super) difficulty: GameDifficulty,

    // Resources and economy
    pub(super) money: PlayerMoney,
    pub(super) energy: PlayerEnergy,
    pub(super) handicap: PlayerHandicap,

    // Research and upgrades
    pub(super) sciences: ScienceVec,
    pub(super) sciences_disabled: ScienceVec,
    pub(super) sciences_hidden: ScienceVec,
    pub(super) upgrade_list: Vec<Upgrade>,
    pub(super) upgrades_in_progress: UpgradeMaskType,
    pub(super) upgrades_completed: UpgradeMaskType,

    // Experience and ranking
    pub(super) rank_level: Int,
    pub(super) level_up: Int,
    pub(super) level_down: Int,
    pub(super) skill_points: Int,
    pub(super) science_purchase_points: Int,
    pub(super) skill_points_modifier: Real,
    pub(super) general_name: String,
    /// C++ `TheRankInfoStore` of the world that created this Player.
    pub(super) rank_catalog: crate::system::rank_info::RankCatalog,
    /// World whose PlayerList this Player belongs to (C++ the GameEngine that
    /// owns it): its Eva and ControlBar. `Player::new` players have none.
    pub(super) owner_world: Option<std::sync::Weak<crate::system::engine_stores::WorldServices>>,

    // Team and relationships
    pub(super) default_team: Option<Arc<RwLock<Team>>>,
    pub(super) player_team_prototypes: Vec<Arc<TeamPrototype>>,
    pub(super) player_relations: PlayerRelationMap,
    pub(super) team_relations: Option<TeamRelationMap>,

    // Production cost modifiers
    pub(super) kind_of_percent_production_change_list: Vec<KindOfPercentProductionChange>,

    // Radar and intelligence
    pub(super) radar_count: Int,
    pub(super) disable_proof_radar_count: Int,
    pub(super) radar_disabled: Bool,

    // Battle plans and bonuses
    pub(super) bombard_battle_plans: Int,
    pub(super) hold_the_line_battle_plans: Int,
    pub(super) search_and_destroy_battle_plans: Int,
    pub(super) battle_plan_bonuses: Option<BattlePlanBonuses>,

    // Special powers
    pub(super) special_power_ready_timers: Vec<SpecialPowerReadyTimer>,

    // Statistics and tracking
    pub(super) academy_stats: AcademyStats,
    pub(super) score_keeper: ScoreKeeper,

    // Control and AI
    pub(super) can_build_units: Bool,
    pub(super) can_build_base: Bool,
    pub(super) is_observer: Bool,
    pub(super) is_preorder: Bool,
    pub(super) is_player_dead: Bool,
    pub(super) list_in_score_screen: Bool,
    pub(super) attacked_by: [Bool; MAX_PLAYER_COUNT],
    pub(super) attacked_frame: UnsignedInt,

    // Multiplayer
    pub(super) mp_start_index: Int,

    // Special properties
    pub(super) cash_bounty_percent: Real,

    // Hotkey squads
    pub(super) squads: [Option<Squad>; NUM_HOTKEY_SQUADS],
    pub(super) current_selection: Option<Squad>,

    // Cheats and debug
    #[cfg(any(debug_assertions, feature = "internal"))]
    pub(super) demo_ignore_prereqs: Bool,
    #[cfg(any(debug_assertions, feature = "internal"))]
    pub(super) demo_free_build: Bool,
    #[cfg(any(debug_assertions, feature = "internal", feature = "allow_debug_cheats"))]
    pub(super) demo_instant_build: Bool,

    // Tunnel network system (for GLA faction)
    pub(super) tunnel_tracker: Option<TunnelTracker>,
    pub(super) resource_manager: Option<ResourceGatheringManager>,

    // Player upgrade manager
    pub(super) upgrade_manager: PlayerUpgradeManager,

    // Objects owned by this player
    pub(super) owned_objects: Vec<ObjectID>,

    // AI build list (skirmish plans)
    pub(super) build_list: Option<Box<BuildListInfo>>,

    // Skirmish AI tracking
    pub(super) is_skirmish_ai: Bool,
}

impl Player {
    /// Create a player that belongs to no world: its rank catalog is empty,
    /// so it never reads another world's `Rank.ini`.
    pub(crate) fn new(player_index: PlayerIndex) -> Self {
        Self::with_rank_catalog(player_index, crate::system::rank_info::RankCatalog::default())
    }

    /// Create a player of `world`; rank math reads that world's `Rank.ini`
    /// (C++ Player ctor -> init -> resetRank, Player.cpp:271/473/2637).
    pub fn new_for_world(
        player_index: PlayerIndex,
        world: &std::sync::Arc<crate::system::engine_stores::WorldServices>,
    ) -> Self {
        // Rank one can grant sciences immediately. Bind the recipient before
        // resetRank so a staged restore never consults the running match.
        Self::from_rank_catalog(
            player_index,
            crate::system::rank_info::RankCatalog::for_world(world),
            Some(std::sync::Arc::downgrade(world)),
        )
    }

    /// The world that owns this Player, if it was created for one.
    pub(crate) fn owning_world_services(
        &self,
    ) -> Option<std::sync::Arc<crate::system::engine_stores::WorldServices>> {
        self.owner_world.as_ref().and_then(std::sync::Weak::upgrade)
    }

    pub(crate) fn with_rank_catalog(
        player_index: PlayerIndex,
        rank_catalog: crate::system::rank_info::RankCatalog,
    ) -> Self {
        Self::from_rank_catalog(player_index, rank_catalog, None)
    }

    fn from_rank_catalog(
        player_index: PlayerIndex,
        rank_catalog: crate::system::rank_info::RankCatalog,
        owner_world: Option<std::sync::Weak<crate::system::engine_stores::WorldServices>>,
    ) -> Self {
        let mut player = Self {
            rank_catalog,
            owner_world,
            player_index,
            player_name_key: 0,
            player_display_name: String::new(),
            player_template: None,

            player_type: PlayerType::Human,
            side: String::new(),
            base_side: String::new(),
            color: Color::default(),
            night_color: Color::default(),
            difficulty: GameDifficulty::Normal,

            money: PlayerMoney::new(player_index),
            energy: PlayerEnergy::new(),
            handicap: PlayerHandicap::new(),

            sciences: Vec::new(),
            sciences_disabled: Vec::new(),
            sciences_hidden: Vec::new(),
            upgrade_list: Vec::new(),
            upgrades_in_progress: UpgradeMaskType::none(),
            upgrades_completed: UpgradeMaskType::none(),

            rank_level: 0,
            level_up: Int::MAX,
            level_down: 0,
            skill_points: 0,
            science_purchase_points: 0,
            skill_points_modifier: 1.0,
            general_name: String::new(),

            default_team: None,
            player_team_prototypes: Vec::new(),
            player_relations: PlayerRelationMap::new(),
            team_relations: None,

            kind_of_percent_production_change_list: Vec::new(),

            radar_count: 0,
            disable_proof_radar_count: 0,
            radar_disabled: false,

            bombard_battle_plans: 0,
            hold_the_line_battle_plans: 0,
            search_and_destroy_battle_plans: 0,
            battle_plan_bonuses: None,

            special_power_ready_timers: Vec::new(),

            academy_stats: AcademyStats::new(),
            score_keeper: ScoreKeeper::new_for_player(player_index),

            can_build_units: true,
            can_build_base: true,
            is_observer: false,
            is_preorder: false,
            is_player_dead: false,
            list_in_score_screen: true,
            attacked_by: [false; MAX_PLAYER_COUNT],
            attacked_frame: 0,

            mp_start_index: 0,

            cash_bounty_percent: 0.0,

            squads: std::array::from_fn(|_| Some(Squad::new())),
            current_selection: None,

            #[cfg(any(debug_assertions, feature = "internal"))]
            demo_ignore_prereqs: false,
            #[cfg(any(debug_assertions, feature = "internal"))]
            demo_free_build: false,
            #[cfg(any(debug_assertions, feature = "internal", feature = "allow_debug_cheats"))]
            demo_instant_build: false,

            tunnel_tracker: None,
            resource_manager: None,

            upgrade_manager: PlayerUpgradeManager::new(player_index as u32),

            owned_objects: Vec::new(),
            build_list: None,

            is_skirmish_ai: false,
        };
        // C++ invariant: every player carries self->ALLIES in m_playerRelations
        // from construction onward (neutral branch Player.cpp:465; all players
        // reseeded in PlayerList.cpp:197). Seeding here makes the invariant hold
        // for every construction path so an explicit override can later win.
        player
            .player_relations
            .map
            .insert(player_index, Relationship::Allies);
        player.reset_rank_impl();
        player
    }

    /// Get the player ID (player index)
    pub(crate) fn get_id(&self) -> PlayerIndex {
        self.player_index
    }

    pub(crate) fn is_skirmish_ai(&self) -> Bool {
        self.is_skirmish_ai
    }

    /// C++ `Player::isSkirmishAIPlayer` (Player.cpp:1156-1159).
    pub(crate) fn is_skirmish_ai_player(&self) -> bool {
        self.is_skirmish_ai()
    }





    fn add_owned_object_id(&mut self, object_id: ObjectID) {
        if !self.owned_objects.contains(&object_id) {
            self.owned_objects.push(object_id);
        }
    }





    fn remove_owned_object_id(&mut self, object_id: ObjectID) {
        self.owned_objects.retain(|&id| id != object_id);
    }







    pub fn set_display_name<S: Into<String>>(&mut self, name: S) {
        let name = name.into();
        self.player_display_name = name.clone();
        if self.player_name_key == 0 && !name.is_empty() {
            self.player_name_key = NameKeyGenerator::name_to_key(&name);
        }
    }

    pub fn set_player_name_key(&mut self, key: NameKeyType) {
        self.player_name_key = key;
    }

    pub fn set_side<S: Into<String>>(&mut self, side: S) {
        self.side = side.into();
    }

    pub fn set_base_side<S: Into<String>>(&mut self, base_side: S) {
        self.base_side = base_side.into();
    }

    pub fn set_colors(&mut self, primary: Color, night: Color) {
        self.color = primary;
        self.night_color = night;
    }

    pub fn set_observer(&mut self, observer: Bool) {
        self.is_observer = observer;
    }

    /// Initialize from player template
    pub fn init(&mut self, player_template: Arc<PlayerTemplate>) {
        // C++ Player.cpp:338-340: reset radar before initializing player energy.
        self.radar_count = 0;
        self.disable_proof_radar_count = 0;
        self.radar_disabled = false;
        self.energy.reset();
        let mut template = (*player_template).clone();
        if template.production_cost_changes.is_empty()
            && template.production_time_changes.is_empty()
            && template.production_veterancy_levels.is_empty()
        {
            template.hydrate_from_common_store();
        }
        self.player_template = Some(Arc::new(template.clone()));
        self.side = template.side.clone();
        self.base_side = template.base_side.clone();
        self.player_display_name = template.display_name.clone();
        if self.player_name_key == 0 {
            let key_source = if !template.name.is_empty() {
                template.name.as_str()
            } else {
                self.player_display_name.as_str()
            };
            if !key_source.is_empty() {
                self.player_name_key = NameKeyGenerator::name_to_key(key_source);
            }
        }
        self.is_observer = template.is_observer;

        // C++ Player.cpp:421-436 copies template money, then if empty uses
        // TheGameInfo starting cash or TheGlobalData->m_defaultStartingCash.
        // Lobby cash is applied after init so this cannot clobber it.
        let starting = template.starting_money.count_money();
        if starting > 0 {
            self.money.set_money(starting as i32);
        } else if let Some(default_cash) = global_data::read_safe()
            .ok()
            .map(|data| data.balance.default_starting_cash)
            .filter(|&cash| cash > 0)
        {
            self.money.set_money(default_cash);
        } else {
            self.money.set_money(0);
        }

        self.reset_rank_impl();
        self.sciences_disabled.clear();
        self.sciences_hidden.clear();
    }

    pub fn init_from_dict_defaults(&mut self) {
        for slot in &mut self.squads {
            *slot = Some(Squad::new());
        }
        self.current_selection = Some(Squad::new());
        self.tunnel_tracker = Some(TunnelTracker::new());
        self.resource_manager = Some(ResourceGatheringManager::new());
        self.player_relations.map.clear();
        // C++ PlayerList::initFromDict reseeds self-ALLIES after the reset
        // (PlayerList.cpp:197: "finally, make sure self & neutral are correct").
        self.player_relations
            .map
            .insert(self.player_index, Relationship::Allies);
        if self.team_relations.is_none() {
            self.team_relations = Some(TeamRelationMap::new());
        }
        if let Some(ref mut team_relations) = self.team_relations {
            team_relations.map.clear();
        }
        self.attacked_by = [false; MAX_PLAYER_COUNT];
        self.attacked_frame = 0;
    }

    pub(crate) fn get_default_team(&self) -> Option<Arc<RwLock<Team>>> {
        self.default_team.as_ref().map(Arc::clone)
    }

    /// C++ Player::getPlayerTeams() — team prototypes owned by this player.
    pub(crate) fn get_player_team_prototypes(&self) -> &[Arc<TeamPrototype>] {
        &self.player_team_prototypes
    }

    /// C++ Player::addTeamToList (Player.cpp:1729-1738).
    pub(crate) fn add_team_to_list(&mut self, team: Arc<TeamPrototype>) {
        if self
            .player_team_prototypes
            .iter()
            .any(|existing| Arc::ptr_eq(existing, &team))
        {
            return;
        }
        self.player_team_prototypes.push(team);
    }

    /// C++ Player::removeTeamFromList (Player.cpp:1742-1752).
    pub(crate) fn remove_team_from_list(&mut self, team: &Arc<TeamPrototype>) {
        if let Some(index) = self
            .player_team_prototypes
            .iter()
            .position(|existing| Arc::ptr_eq(existing, team))
        {
            self.player_team_prototypes.remove(index);
        }
    }

    // Getters for core properties

    pub(crate) fn get_player_name_key(&self) -> NameKeyType {
        self.player_name_key
    }

    pub fn set_mp_start_index(&mut self, index: Int) {
        self.mp_start_index = index;
    }

    pub fn get_side(&self) -> &String {
        &self.side
    }

    pub(crate) fn get_player_template(&self) -> Option<&Arc<PlayerTemplate>> {
        self.player_template.as_ref()
    }
}
