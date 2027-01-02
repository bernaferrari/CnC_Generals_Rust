use super::*;

#[derive(Debug, Clone)]
pub(crate) struct AcademyStats {
    pub(super) units_built: HashMap<String, Int>,
    pub(super) buildings_built: HashMap<String, Int>,
    /// Track total units that have entered tunnel network
    pub(super) tunnel_entries: Int,
    /// Total generals points spent on sciences.
    pub(super) generals_points_spent: Int,
    pub(super) researched_radar: Bool,
    pub(super) upgrades_purchased: Int,
    pub(super) cleared_garrisoned_buildings: Int,
    pub(super) salvage_collected: Int,
    pub(super) special_powers_used: Int,
    pub(super) vehicles_sniped: Int,
    /// C++ AcademyStats::m_lastIncomeFrame (AcademyStats.h; reset to 0).
    pub(super) last_income_frame: UnsignedInt,
    /// C++ AcademyStats::m_maxFramesBetweenIncome (reset to 0).
    pub(super) max_frames_between_income: UnsignedInt,
    pub(super) mines: Int,
    /// C++ AcademyStats::m_choseAStrategyForCenter
    pub(super) chose_a_strategy_for_center: Bool,
    /// C++ AcademyStats::m_doubleClickAttackMoveOrdersGiven
    pub(super) double_click_attack_move_orders_given: Int,
    /// C++ AcademyStats::m_structuresGarrisoned
    pub(super) structures_garrisoned: Int,
}

impl AcademyStats {
    pub(crate) fn new() -> Self {
        Self {
            units_built: HashMap::new(),
            buildings_built: HashMap::new(),
            tunnel_entries: 0,
            generals_points_spent: 0,
            researched_radar: false,
            upgrades_purchased: 0,
            cleared_garrisoned_buildings: 0,
            salvage_collected: 0,
            special_powers_used: 0,
            vehicles_sniped: 0,
            last_income_frame: 0,
            max_frames_between_income: 0,
            mines: 0,
            chose_a_strategy_for_center: false,
            double_click_attack_move_orders_given: 0,
            structures_garrisoned: 0,
        }
    }
}

impl Default for AcademyStats {
    fn default() -> Self {
        Self::new()
    }
}

/// Score keeping system (matching C++ ScoreKeeper)
#[derive(Debug, Clone)]
pub(crate) struct ScoreKeeper {
    pub(super) units_built: Int,
    pub(super) units_lost: Int,
    pub(super) buildings_built: Int,
    pub(super) buildings_lost: Int,
    pub(super) units_destroyed_by_player: [Int; MAX_PLAYER_COUNT],
    pub(super) buildings_destroyed_by_player: [Int; MAX_PLAYER_COUNT],
    pub(super) objects_built: HashMap<String, Int>,
    pub(super) objects_captured: HashMap<String, Int>,
    pub(super) tech_buildings_captured: Int,
    pub(super) faction_buildings_captured: Int,
    pub(super) my_player_idx: PlayerIndex,
    pub(super) supplies_collected: Int,
    pub(super) supplies_spent: Int,
}

impl ScoreKeeper {
    pub(crate) fn new() -> Self {
        Self::new_for_player(0)
    }

    pub(crate) fn new_for_player(player_index: PlayerIndex) -> Self {
        Self {
            units_built: 0,
            units_lost: 0,
            buildings_built: 0,
            buildings_lost: 0,
            units_destroyed_by_player: [0; MAX_PLAYER_COUNT],
            buildings_destroyed_by_player: [0; MAX_PLAYER_COUNT],
            objects_built: HashMap::new(),
            objects_captured: HashMap::new(),
            tech_buildings_captured: 0,
            faction_buildings_captured: 0,
            my_player_idx: player_index,
            supplies_collected: 0,
            supplies_spent: 0,
        }
    }

    pub(super) fn increment_object_count(map: &mut HashMap<String, Int>, template_name: &str) {
        let entry = map.entry(template_name.to_string()).or_insert(0);
        *entry += 1;
    }

    fn scoring_enabled() -> bool {
        // C++ ScoreKeeper.cpp:101 — TheGameLogic->isScoringEnabled().
        TheGameLogic::is_scoring_enabled()
    }

    // Trait-based methods for ScoreableObject integration
    // These allow Object to pass itself directly to ScoreKeeper

    /// Add an object captured by this player.
    /// C++ Reference: ScoreKeeper::addObjectCaptured(const Object* o)
    pub(crate) fn add_object_captured_obj(
        &mut self,
        object: &dyn game_engine::common::rts::score_keeper::ScoreableObject,
    ) {
        self.add_object_captured_obj_with_policy(object, Self::scoring_enabled());
    }

    fn add_object_captured_obj_with_policy(
        &mut self,
        object: &dyn game_engine::common::rts::score_keeper::ScoreableObject,
        scoring_enabled: bool,
    ) {
        if !scoring_enabled {
            return;
        }
        let mask = object.get_score_kindof_mask();
        if mask.is_set(ScoreKindOf::Structure) {
            if mask.is_set(ScoreKindOf::Score) {
                self.faction_buildings_captured += 1;
            } else {
                self.tech_buildings_captured += 1;
            }
            Self::increment_object_count(
                &mut self.objects_captured,
                object.get_score_template_name(),
            );
        }
    }
}

impl Default for ScoreKeeper {
    fn default() -> Self {
        Self::new()
    }
}

#[path = "score_operation.rs"]
mod score_operation;

