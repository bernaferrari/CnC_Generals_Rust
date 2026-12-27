//! Player identity, progression, and ordered control groups.
#![allow(non_snake_case, unused_imports)]
#[path = "player_energy.rs"]
mod energy_runtime;
#[path = "player_science.rs"]
mod science;
#[path = "player_upgrade_runtime.rs"]
mod upgrade_runtime;

use super::authority::*;
use super::construct::*;
use super::crate_tick::*;
use super::host::*;
use super::prelude::*;
use super::script_camera::*;
use super::*;
use game_engine::common::message_stream::ReceivingRankScienceUi;
use game_engine::common::system::upgrade::{UpgradeTemplate, UpgradeType};
use generals_sim::scripting::interpreter::ScriptInterpreter;
use generals_sim::science::normalize_science_name;

/// Admission identity is independent of faction, display name and observer state.
/// C++ gives occupied GameSlots, the reserved neutral and ReplayObserver distinct owners.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum PlayerSideRole {
    #[default]
    Participant,
    Neutral,
    ReplayObserver,
    Authored,
}

/// Map-authored SidesList leftovers applied onto a live host player.
/// C++ `Player::initFromDict` + `PlayerList` relationship pass.
#[derive(Debug, Clone)]
pub struct PlayerMapSideState {
    pub(crate) role: PlayerSideRole,
    /// C++ admitted Player/AISkirmishPlayer class; stable until reinitialization.
    pub(crate) is_skirmish_ai: bool,
    /// Dict `playerName` used to resolve playerAllies / playerEnemies tokens.
    pub map_player_name: String,
    /// Explicit overrides. Missing entries default Neutral (C++ PlayerRelationMap).
    pub relations: game_engine::common::fast_hash::FxHashMap<u32, game_engine::common::game_common::Relationship>,
    /// C++ `Handicap::m_handicaps[BUILDCOST][GENERIC]`.
    pub handicap_build_cost_generic: f32,
    /// C++ `Handicap::m_handicaps[BUILDCOST][BUILDINGS]`.
    pub handicap_build_cost_buildings: f32,
    /// C++ `Handicap::m_handicaps[BUILDTIME][GENERIC]`.
    pub handicap_build_time_generic: f32,
    /// C++ `Handicap::m_handicaps[BUILDTIME][BUILDINGS]`.
    pub handicap_build_time_buildings: f32,
    /// SidesList BuildListInfo rows (template, world xz, rebuilds, initiallyBuilt).
    pub build_list: Vec<HostAuthoredBuild>,
}

/// One SidesList build-list row consumed by live host AI.
#[derive(Debug, Clone)]
pub struct HostAuthoredBuild {
    pub template: String,
    pub position: (f32, f32, f32),
    pub angle: f32,
    pub num_rebuilds: u32,
    pub initially_built: bool,
    pub completion: crate::ai::AuthoredStructureCompletion,
}

impl Default for PlayerMapSideState {
    fn default() -> Self {
        Self {
            role: PlayerSideRole::Participant,
            is_skirmish_ai: false,
            map_player_name: String::new(),
            relations: game_engine::common::fast_hash::FxHashMap::default(),
            handicap_build_cost_generic: 1.0,
            handicap_build_cost_buildings: 1.0,
            handicap_build_time_generic: 1.0,
            handicap_build_time_buildings: 1.0,
            build_list: Vec::new(),
        }
    }
}

impl PlayerMapSideState {
    fn read_handicap_from_dict(&mut self, dict: &Dict) {
        const KEYS: [(&str, fn(&mut PlayerMapSideState, f32)); 4] = [
            ("HANDICAP_BUILDCOST_GENERIC", |s, v| {
                s.handicap_build_cost_generic = v;
            }),
            ("HANDICAP_BUILDCOST_BUILDINGS", |s, v| {
                s.handicap_build_cost_buildings = v;
            }),
            ("HANDICAP_BUILDTIME_GENERIC", |s, v| {
                s.handicap_build_time_generic = v;
            }),
            ("HANDICAP_BUILDTIME_BUILDINGS", |s, v| {
                s.handicap_build_time_buildings = v;
            }),
        ];
        for (name, apply) in KEYS {
            let key = NameKeyGenerator::name_to_key(name);
            if dict.get_type(key).is_some() {
                apply(self, dict.get_real(key));
            }
        }
    }
}

/// Player structure
#[derive(Debug, Clone)]
pub struct Player {
    pub id: u32,
    /// Exact receiving-session default Team instance admitted for this Player.
    pub(crate) default_team_id: Option<u32>,
    pub team: Team,
    pub name: String,
    pub resources: Resources,

    pub power_available: i32,
    /// Canonical unmasked Energy::m_energyProduction; sabotage masks reads only.
    /// Use energy_production_at(frame) for a gameplay/UI getProduction observation.
    pub power_produced: i32,
    /// Total power consumed by this player's buildings (for energy ratio).
    pub power_consumed: i32,
    /// Signed callback deltas outside the live object fold. Disabled plant
    /// bonuses and named HELD can change the relation between the mask and the
    /// totals. Energy::xfer omits this runtime history.
    pub(crate) power_production_adjustment: i32,
    pub(crate) power_consumption_adjustment: i32,
    pub income_accumulator: f32,
    pub selected_objects: Vec<ObjectId>,
    /// C++ Player::m_squads. These ordered object-ID lists are the sole live
    /// owner of this player's hotkey squads in the receiving world.
    pub(crate) hotkey_squads: [Vec<ObjectId>; 10],
    pub unlocked_sciences: HashSet<String>,
    pub queued_upgrades: HashSet<String>,
    /// C++ Player::m_playerType == PLAYER_HUMAN; independent of the local view.
    pub is_human: bool,
    pub is_alive: bool,
    /// C++ `Player::m_observer` / `isPlayerObserver`.
    pub is_observer: bool,
    /// C++ Player::didPlayerPreorder (shell/skirmish preorder bonus).
    pub did_preorder: bool,
    pub statistics: PlayerStatistics,
    /// Canonical per-player Academy state; production observes this match only.
    pub academy_stats: game_engine::common::rts::academy_stats::AcademyStats,
    /// Frame at which power sabotage expires (0 = not sabotaged).
    /// Matches C++ Player::m_powerSabotagedUntilFrame.
    pub power_sabotaged_till_frame: u32,
    /// Skirmish UI color (RGB) applied from match config.
    pub color_rgb: (u8, u8, u8),
    /// C++ `Player::m_nightColor` / `getPlayerNightColor`.
    pub color_night_rgb: (u8, u8, u8),

    /// Skirmish start position index from match config.
    pub start_position: i32,
    /// Skirmish alliance team index from match config (not faction Team).
    pub alliance_team: i32,
    /// Cash bounty percent (GLA SCIENCE_CashBounty).
    /// C++ Player::m_cashBountyPercent — fraction of victim build cost awarded on kill.
    /// 0.0 = disabled; retail tiers 0.05 / 0.10 / 0.20.
    pub cash_bounty_percent: f32,
    /// C++ Player::m_kindOfPercentProductionChangeList (CostModifierUpgrade).
    pub kind_of_production_cost_changes:
        Vec<crate::game_logic::host_upgrade_module::KindOfProductionCostChange>,
    /// Radar residual count (C++ Player::m_radarCount).
    /// Providers: CommandCenter / RadarVan residual ownership path.
    pub radar_count: i32,
    /// True when radar is disabled by script/power residual (C++ m_radarDisabled).
    pub radar_disabled: bool,
    /// C++ Player::m_disableProofRadarCount — RadarVan RadarUpgrade DisableProof.
    pub disable_proof_radar_count: i32,
    /// C++ Player::m_logicalRetaliationModeEnabled (options Auto-Retaliate).
    pub logical_retaliation_mode_enabled: bool,
    /// C++ Player::m_rankLevel (1-based retail ranks).
    pub rank_level: u32,
    /// C++ Player::m_skillPoints.
    pub skill_points: i32,
    /// C++ Player::m_sciencePurchasePoints.
    pub science_purchase_points: i32,
    /// C++ Player::m_skillPointsModifier (default 1.0).
    pub skill_points_modifier: f32,
    /// C++ Player::m_generalName; independently mutable and serialized.
    pub general_name: String,
    /// C++ Player::m_canBuildUnits (Player.cpp:2301). Scripts flip this via
    /// PLAYER_DISABLE/ENABLE_UNIT_CONSTRUCTION.
    pub can_build_units: bool,
    /// C++ Player::m_canBuildBase (Player.cpp:2297).
    pub can_build_base: bool,
    /// C++ Player::m_unitsShouldHunt. PLAYER_HUNT keeps map-wide hunt after clear.
    pub units_should_hunt: bool,
    /// C++ Player::m_listInScoreScreen (`excludePlayerFromScoreScreen`).
    pub list_in_score_screen: bool,

    /// C++ Player::m_specialPowerReadyTimerList (seconds remaining).
    /// SharedSyncedTimer superweapons sync across a player's command centers.
    pub shared_special_power_cooldowns: HashMap<crate::command_system::SpecialPowerType, f32>,
    /// Shared authored templates keyed by their canonical lowercase name.
    pub authored_special_power_timers: HashMap<String, f32>,
    /// C++ GrantUpgradeCreate / Player::addUpgrade completed names.
    pub completed_upgrades: HashSet<String>,
    /// Ordered supply registrations owned by this Player.
    pub(crate) resource_gathering: generals_sim::resource_gathering::ResourceGatheringManager<ObjectId>,
    /// C++ initFromDict / PlayerList relationship leftovers from the map SidesList.
    pub map_side: PlayerMapSideState,
    /// C++ `Player::m_teamRelations`, keyed by the receiving world's Team ID.
    pub team_relations: std::collections::BTreeMap<u32, game_engine::common::game_common::Relationship>,
    /// C++ `Player::m_sciencesDisabled` (script `PLAYER_SCIENCE_AVAILABILITY`).
    pub sciences_disabled: HashSet<String>,
    /// C++ `Player::m_sciencesHidden`.
    pub sciences_hidden: HashSet<String>,
    /// C++ `Player::m_attackedBy[MAX_PLAYER_COUNT]` (Player.cpp:3864).
    pub attacked_by: [bool; Self::MAX_ATTACKED_BY_PLAYERS],
    /// C++ `Player::m_attackedFrame` — last frame `setAttackedBy` fired.
    pub attacked_frame: u32,
}

/// Main-owned identity of the C++ `PlayerTemplate` that constructed a host
/// player.  A base [`Team`] remains a compatibility/faction-routing value; it
/// is not sufficient to represent a Zero Hour General.
///
/// Challenge selection is position-sensitive in C++ (`GameSlot` stores the
/// selected PlayerTemplate index), so an indexed identity validates both the
/// retained index and canonical template name on every resolution.  Ordinary
/// campaign entries carry the exact name only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerTemplateIdentity {
    pub template_name: String,
    pub template_index: Option<i32>,
}

impl PlayerTemplateIdentity {
    pub fn from_exact_name_in(
        template_name: &str,
        store: &game_engine::common::rts::player_template::PlayerTemplateStore,
    ) -> Option<Self> {
        let template = store.find_template(template_name.trim())?;
        Some(Self {
            template_name: template.get_name().to_string(),
            template_index: None,
        })
    }

    pub fn from_exact_indexed_name_in(
        template_name: &str,
        template_index: i32,
        store: &game_engine::common::rts::player_template::PlayerTemplateStore,
    ) -> Option<Self> {
        let template = store.get_nth_player_template_signed(template_index)?;
        (template.get_name() == template_name.trim()).then(|| Self {
            template_name: template.get_name().to_string(),
            template_index: Some(template_index),
        })
    }

    pub fn resolve_in<'a>(
        &self,
        store: &'a game_engine::common::rts::player_template::PlayerTemplateStore,
    ) -> Option<&'a game_engine::common::rts::player_template::PlayerTemplate> {
        match self.template_index {
            Some(index) => store
                .get_nth_player_template_signed(index)
                .filter(|template| template.get_name() == self.template_name),
            None => store.find_template(&self.template_name),
        }
    }

    /// Resolve an ordinary Campaign `PlayerFaction` only when it names an
    /// exact PlayerTemplate.  A bare base-side label that is not a template is
    /// deliberately not guessed into a selected General.
    pub fn from_exact_name(template_name: &str) -> Option<Self> {
        let template_name = template_name.trim();
        if template_name.is_empty() {
            return None;
        }

        // Keep CommonServices alive for load + lookup; a scope inside
        // ensure_player_templates_loaded alone would drop the catalog.
        let _common = if game_engine::common::common_services::try_common_services().is_none() {
            Some(game_engine::common::common_services::CommonServicesScope::new())
        } else {
            None
        };
        game_engine::common::ini::ensure_player_templates_loaded();
        let store = game_engine::common::rts::player_template::get_player_template_store();
        Self::from_exact_name_in(template_name, &store)
    }

    /// Resolve a Challenge selection only when its retained slot still names
    /// the exact template selected by the shell.  Name-only lookup would let a
    /// reordered PlayerTemplate store launch a plausible but wrong General.
    pub fn from_exact_indexed_name(template_name: &str, template_index: i32) -> Option<Self> {
        let template_name = template_name.trim();
        if template_name.is_empty() {
            return None;
        }

        game_engine::common::ini::ensure_player_templates_loaded();
        let store = game_engine::common::rts::player_template::get_player_template_store();
        Self::from_exact_indexed_name_in(template_name, template_index, &store)
    }

    /// Re-resolve the immutable Common store record at the GameLogic authority
    /// boundary.  Returning a clone keeps the store lock short and gives the
    /// host only source-authored PlayerTemplate fields.
    pub fn resolve(&self) -> Option<game_engine::common::rts::player_template::PlayerTemplate> {
        game_engine::common::ini::ensure_player_templates_loaded();
        let store = game_engine::common::rts::player_template::get_player_template_store();
        self.resolve_in(&store).cloned()
    }

    /// Main's current Team enum represents only the three C++ base sides.
    /// Keep that conversion exact and reject observer/civilian/Boss identities
    /// rather than silently choosing a different General.
    pub fn base_team(&self) -> Option<Team> {
        let template = self.resolve()?;
        Self::team_for_template(&template)
    }

    pub(crate) fn team_for_template(
        template: &game_engine::common::rts::player_template::PlayerTemplate,
    ) -> Option<Team> {
        Self::team_from_side(template.get_base_side())
            .or_else(|| Self::team_from_side(template.get_side()))
    }

    /// C++ `Player::getProductionCostChangePercent`: a PlayerTemplate
    /// modifier is keyed by the *exact* ThingTemplate name, not by its base
    /// faction or KindOf.  Keep this computation beside the identity so every
    /// Main consumer compares the same exact name as `Player.cpp`.
    pub(crate) fn production_cost_factor_for_template(
        template: &game_engine::common::rts::player_template::PlayerTemplate,
        build_template_name: &str,
    ) -> f32 {
        1.0 + template.get_production_cost_change_percent(build_template_name)
    }

    /// C++ `Player::getProductionTimeChangePercent`.  This deliberately does
    /// not fold in low-power timing: `ThingTemplate::calcTimeToBuild` applies
    /// the authored General factor first and the energy penalty afterwards.
    pub(crate) fn production_time_factor_for_template(
        template: &game_engine::common::rts::player_template::PlayerTemplate,
        build_template_name: &str,
    ) -> f32 {
        1.0 + template.get_production_time_change_percent(build_template_name)
    }

    /// C++ `Player::getProductionVeterancyLevel`, translated from Common's
    /// `Regular` spelling to Main's long-lived `Rookie` spelling.  The C++
    /// default is LEVEL_FIRST/Regular, so callers never invent a veterancy
    /// level when an exact template has no entry for this object.
    pub(crate) fn production_veterancy_for_template(
        template: &game_engine::common::rts::player_template::PlayerTemplate,
        build_template_name: &str,
    ) -> VeterancyLevel {
        use game_engine::common::game_common::VeterancyLevel as CommonVeterancyLevel;

        match template.get_production_veterancy_level(build_template_name) {
            CommonVeterancyLevel::Regular => VeterancyLevel::Rookie,
            CommonVeterancyLevel::Veteran => VeterancyLevel::Veteran,
            CommonVeterancyLevel::Elite => VeterancyLevel::Elite,
            CommonVeterancyLevel::Heroic => VeterancyLevel::Heroic,
        }
    }

    pub(super) fn team_from_side(value: &str) -> Option<Team> {
        match value.trim().to_ascii_lowercase().as_str() {
            "usa" | "us" | "america" | "factionamerica" => Some(Team::USA),
            "china" | "factionchina" => Some(Team::China),
            "gla" | "factiongla" => Some(Team::GLA),
            "observer" | "factionobserver" | "civilian" | "factioncivilian" => Some(Team::Neutral),
            _ => None,
        }
    }
}

impl GameLogic {
    /// C++ `Player::addSkillPoints` with the synchronous side effects of every
    /// crossed `setRankLevel`: rank-science `addScience`, special-power wake,
    /// script acquisition notification, and GeneralLevelUp feedback.
    ///
    /// Pure point/rank arithmetic remains identical to `Player::add_skill_points`;
    /// world-owned effects cannot live on `Player` because they need the object
    /// roster, receiving science catalog, and script interpreter.
    pub(crate) fn add_player_skill_points_with_rank_effects(&mut self, id: u32, points: i32) -> bool {
        let ranks = self.authored_ranks();
        let count = ranks.rank_level_count();
        let rank_level_limit = self.rank_level_limit();
        let level_cap = (rank_level_limit.max(1) as u32).min(count);
        let point_cap = ranks.get(level_cap).map_or(i32::MAX, |rank| rank.skill_points_needed);
        let Some(player) = self.players.get(&id) else {
            return false;
        };
        let Some(points) = generals_sim::player_rank::skill_points_after_award(
            player.skill_points,
            points,
            player.skill_points_modifier,
            point_cap,
        ) else {
            return false;
        };
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        player.skill_points = points;
        if count == 0 {
            return false;
        }

        let mut level_gained = false;
        loop {
            let (old_rank, skill_points) = match self.players.get(&id) {
                Some(player) => (player.rank_level.max(1), player.skill_points),
                None => return level_gained,
            };
            if skill_points < ranks.level_up_threshold(old_rank) {
                break;
            }
            let new_rank = old_rank.saturating_add(1);
            if new_rank > count || new_rank > rank_level_limit.max(1) as u32 {
                break;
            }
            let Some(rank) = ranks.get(new_rank).cloned() else {
                break;
            };

            let mut acquired_sciences = Vec::new();
            {
                let Some(player) = self.players.get_mut(&id) else {
                    return level_gained;
                };
                player.science_purchase_points = player
                    .science_purchase_points
                    .saturating_add(rank.science_purchase_points_granted)
                    .max(0);
                player.skill_points = player.skill_points.max(rank.skill_points_needed);
                for science in rank.sciences_granted {
                    if player.unlock_science(&science) {
                        acquired_sciences.push(science);
                    }
                }
                player.rank_level = new_rank;
            }

            for science_name in acquired_sciences {
                self.on_special_power_science_creation(id, &science_name);
                let science_id = self.receiving_module_content.as_ref().and_then(|content| {
                    content.science_facts_ref().science(&science_name)
                });
                if let (Some(science), Some(interpreter)) = (science_id, self.script_interpreter()) {
                    interpreter.events().record_science(id as usize, science);
                }
            }
            self.try_eva_general_level_up(id);
            level_gained = true;
        }
        level_gained
    }

    /// Apply a science to the native player and deliver its immediate
    /// special-power and script callbacks in the receiving world.
    fn add_receiving_science(
        &mut self,
        id: u32,
        science: i32,
        name: &str,
        interpreter: Option<&ScriptInterpreter>,
        ui: &mut dyn FnMut(ReceivingRankScienceUi),
    ) -> Result<bool, String> {
        if !self
            .players
            .get(&id)
            .is_some_and(|player| !player.has_unlocked_science(name))
        {
            return Ok(false);
        }
        if interpreter.is_none() && self.script_interpreter().is_none() {
            return Err("science callback requires the receiving script interpreter".to_owned());
        }
        if !self
            .players
            .get_mut(&id)
            .is_some_and(|player| player.unlock_science(name))
        {
            return Ok(false);
        }
        self.on_special_power_science_creation(id, name);
        ui(ReceivingRankScienceUi::ScienceAdded);
        interpreter
            .or_else(|| self.script_interpreter())
            .ok_or_else(|| {
                "science callback requires the receiving script interpreter".to_owned()
            })?
            .events()
            .record_science(id as usize, science);
        Ok(true)
    }

    /// Execute against this native player and its world's authored definitions.
    /// During a script walk the exact interpreter is loaned by the caller.
    pub(crate) fn apply_receiving_rank_science(
        &mut self,
        id: u32,
        action: game_engine::common::message_stream::ReceivingRankScienceAction,
        default_general_name: Option<String>,
        interpreter: Option<&ScriptInterpreter>,
        ui: &mut dyn FnMut(ReceivingRankScienceUi),
    ) -> Result<(), String> {
        use game_engine::common::message_stream::ReceivingRankScienceAction as Action;
        if !self.players.contains_key(&id) {
            return Ok(());
        }
        if action == Action::AddPurchasePoint {
            let Some(player) = self.players.get_mut(&id) else {
                return Ok(());
            };
            let old = player.science_purchase_points;
            player.science_purchase_points = old.saturating_add(1).max(0);
            if old != player.science_purchase_points {
                ui(ReceivingRankScienceUi::PurchasePointsChanged {
                    purchase_points: player.science_purchase_points,
                });
            }
            return Ok(());
        }
        if action == Action::GrantAllSciences {
            let facts = self
                .receiving_module_content
                .as_ref()
                .ok_or_else(|| {
                    "rank/science input requires the receiving science catalog".to_owned()
                })?
                .science_facts();
            for (&science, _) in facts.definitions().iter() {
                if facts.definitions().is_science_grantable(science) {
                    if let Some(name) = facts.name(science) {
                        self.add_receiving_science(id, science, name, interpreter, ui)?;
                    }
                }
            }
            return Ok(());
        }
        let ranks: Vec<_> = {
            let gameplay = self.world_services.common().ini.gameplay_defs.read();
            let ranks = &gameplay.rank;
            (1..=ranks.get_rank_level_count())
                .filter_map(|level| ranks.get_rank_info(level).cloned())
                .collect()
        };
        let cap = (self.rank_level_limit() as u32).min(ranks.len() as u32);
        let player = &self.players[&id];
        let old_rank = player.rank_level.max(1);
        if ranks.is_empty() && !matches!(action, Action::AddSkillPoints(_)) {
            return Err("rank input requires the receiving Rank.ini catalog".into());
        }
        let (target, awarded_points) = match action {
            Action::GiveRank => (old_rank.saturating_add(1).min(cap), None),
            Action::TakeRank => (old_rank.saturating_sub(1).max(1).min(cap), None),
            Action::SetRank(level) => (level.max(1).min(cap), None),
            Action::AddSkillPoints(delta) => {
                let point_cap = ranks
                    .get(cap.saturating_sub(1) as usize)
                    .map_or(i32::MAX, |rank| rank.skill_points_needed);
                let Some(points) = generals_sim::player_rank::skill_points_after_award(
                    player.skill_points,
                    delta,
                    player.skill_points_modifier,
                    point_cap,
                ) else {
                    return Ok(());
                };
                let crossed = ranks
                    .iter()
                    .take(cap as usize)
                    .skip(old_rank as usize)
                    .take_while(|rank| points >= rank.skill_points_needed)
                    .count() as u32;
                (old_rank + crossed, Some(points))
            }
            _ => unreachable!(),
        };
        if target == old_rank {
            if let Some(points) = awarded_points {
                let Some(player) = self.players.get_mut(&id) else {
                    return Ok(());
                };
                player.skill_points = points;
            }
            return Ok(());
        }
        let receiving_facts = self
            .receiving_module_content
            .as_ref()
            .map(|content| content.science_facts());
        let empty_facts;
        let facts = match receiving_facts.as_deref() {
            Some(facts) => facts,
            None if awarded_points.is_some() => {
                // A numeric-only skill award can cross a rank that grants no sciences.
                empty_facts = game_engine::common::rts::science::ScienceNameFacts::default();
                &empty_facts
            }
            None => return Err("rank/science input requires the receiving science catalog".into()),
        };
        let first_row = if target < old_rank {
            0
        } else {
            old_rank as usize
        };
        if ranks[first_row..target as usize]
            .iter()
            .flat_map(|rank| &rank.sciences_granted)
            .any(|&science| facts.name(science).is_none())
        {
            return Err("Rank.ini references a science missing from the receiving catalog".into());
        }
        let mut old_points = self.players[&id].science_purchase_points;
        if let Some(points) = awarded_points {
            let Some(player) = self.players.get_mut(&id) else {
                return Ok(());
            };
            player.skill_points = points;
        }
        if target < old_rank {
            let general_name = default_general_name
                .ok_or_else(|| "rank reset requires receiving GameText".to_owned())?;
            let template = self.resolved_player_template(id);
            let mut reset_sciences: Vec<i32> = template
                .as_ref()
                .into_iter()
                .flat_map(|template| template.get_intrinsic_sciences())
                .filter_map(|name| facts.science(name))
                .collect();
            let Some(player) = self.players.get_mut(&id) else {
                return Ok(());
            };
            player.rank_level = 1;
            player.skill_points = 0;
            player.general_name = general_name;
            player.unlocked_sciences.clear();
            if let Some(template) = template.as_ref() {
                player
                    .unlocked_sciences
                    .extend(template.get_intrinsic_sciences().iter().cloned());
            }
            player.science_purchase_points = template
                .as_ref()
                .map(|template| template.get_intrinsic_science_purchase_points())
                .unwrap_or(0)
                .saturating_add(ranks[0].science_purchase_points_granted as i32);
            for &science in &ranks[0].sciences_granted {
                if !reset_sciences.contains(&science) {
                    reset_sciences.push(science);
                }
                if let Some(name) = facts.name(science) {
                    self.add_receiving_science(id, science, name, interpreter, ui)?;
                }
            }
            let interpreter = interpreter
                .or_else(|| self.script_interpreter())
                .ok_or_else(|| {
                    "science reset requires the receiving script interpreter".to_owned()
                })?;
            for science in reset_sciences {
                interpreter.events().record_science(id as usize, science);
            }
        }
        // Player::addSkillPoints calls setRankLevel once per crossed rank.
        // An explicit set completes its whole range in one callback.
        let first_target = if awarded_points.is_some() {
            old_rank + 1
        } else {
            target
        };
        for end in first_target..=target {
            let from = self.players[&id].rank_level.max(1);
            for level in (from + 1)..=end {
                let rank = &ranks[(level - 1) as usize];
                let Some(player) = self.players.get_mut(&id) else {
                    return Ok(());
                };
                player.science_purchase_points = player
                    .science_purchase_points
                    .saturating_add(rank.science_purchase_points_granted as i32)
                    .max(0);
                player.skill_points = player.skill_points.max(rank.skill_points_needed);
                for &science in &rank.sciences_granted {
                    if let Some(name) = facts.name(science) {
                        self.add_receiving_science(id, science, name, interpreter, ui)?;
                    }
                }
            }
            let Some(player) = self.players.get_mut(&id) else {
                return Ok(());
            };
            player.rank_level = end;
            self.try_eva_general_level_up(id);
            let points = self.players[&id].science_purchase_points;
            ui(ReceivingRankScienceUi::RankChanged {
                purchase_points: points,
            });
            if old_points != points {
                ui(ReceivingRankScienceUi::PurchasePointsChanged {
                    purchase_points: points,
                });
            }
            old_points = points;
        }
        Ok(())
    }

    /// Purchase through this session's science definitions and live player.
    pub(crate) fn attempt_player_science_purchase(&mut self, id: u32, name: &str) -> bool {
        let Some(content) = self.receiving_module_content.as_ref() else {
            let canonical = normalize_science_name(name);
            return self.purchase_fallback_player_science(id, &canonical);
        };
        let facts = content.science_facts_ref();
        let canonical = if facts.science(name.trim()).is_some() {
            name.trim().to_owned()
        } else {
            normalize_science_name(name)
        };
        let Some(player) = self.players.get_mut(&id) else {
            return false;
        };
        let Some(cost) = player.science_purchase_cost_with_facts(&canonical, facts) else {
            return false;
        };
        player.science_purchase_points = player.science_purchase_points.wrapping_sub(cost);
        let learned = player.unlock_science(&canonical);
        player.academy_stats.record_generals_points_spent(cost);
        learned
    }

    /// C++ Player::grantScience / attemptToPurchaseScience and addScience.
    /// The action and its acquisition event belong to the same receiving player.
    pub(crate) fn apply_receiving_science_action(
        &mut self,
        id: u32,
        name: &str,
        grant: bool,
        interpreter: Option<&ScriptInterpreter>,
        ui: &mut dyn FnMut(ReceivingRankScienceUi),
    ) -> bool {
        let Some(old_points) = self.players.get(&id).map(|p| p.science_purchase_points) else {
            return false;
        };
        let science = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| {
                let facts = content.science_facts_ref();
                facts
                    .science(name.trim())
                    .or_else(|| facts.science(&normalize_science_name(name)))
            })
            .or_else(|| {
                let canonical = normalize_science_name(name);
                self.fallback_science_id(name.trim())
                    .or_else(|| self.fallback_science_id(&canonical))
            });
        let gained = if grant {
            self.grant_player_science(id, name)
        } else {
            self.attempt_player_science_purchase(id, name)
        };
        if !gained {
            return false;
        }
        let purchase_points = self.players[&id].science_purchase_points;
        if old_points != purchase_points {
            ui(ReceivingRankScienceUi::PurchasePointsChanged { purchase_points });
        }
        self.on_special_power_science_creation(id, name);
        ui(ReceivingRankScienceUi::ScienceAdded);
        if let (Some(science), Some(interpreter)) =
            (science, interpreter.or_else(|| self.script_interpreter()))
        {
            interpreter.events().record_science(id as usize, science);
        }
        true
    }

    /// Grant only a science marked grantable by this session's definitions.
    pub(crate) fn grant_player_science(&mut self, id: u32, name: &str) -> bool {
        let Some(content) = self
            .receiving_module_content
            .as_ref()
            .filter(|content| !content.science_facts_ref().definitions().is_empty())
        else {
            let canonical = normalize_science_name(name);
            return self.fallback_science_grantable(&canonical)
                && self.players.get_mut(&id).is_some_and(|player| player.unlock_science(&canonical));
        };
        let facts = content.science_facts_ref();
        let canonical = if facts.science(name.trim()).is_some() {
            name.trim().to_owned()
        } else {
            normalize_science_name(name)
        };
        if !facts
            .science(&canonical)
            .is_some_and(|science| facts.definitions().is_science_grantable(science))
        {
            return false;
        }
        self.players
            .get_mut(&id)
            .is_some_and(|player| player.unlock_science(&canonical))
    }
}

impl Player {
    pub(crate) const HOTKEY_SQUAD_COUNT: usize = 10;

    pub(crate) fn hotkey_squad(&self, slot: u8) -> Option<&[ObjectId]> {
        self.hotkey_squads.get(slot as usize).map(Vec::as_slice)
    }

    /// Team-only spawns can be attributed only if the entire roster has
    /// one matching player. A defeat must not transfer another player's army.
    pub(crate) fn sole_faction_owner(
        team: Team,
        roster: impl Iterator<Item = (u32, Team)>,
    ) -> Option<u32> {
        let mut owners = roster.filter(|&(_, faction)| team == faction);
        let (first, _) = owners.next()?;
        owners.next().is_none().then_some(first)
    }

    /// A member belongs to one numbered squad. Keep the order of the first
    /// occurrence, including when restoring a command with repeated IDs.
    pub(crate) fn create_hotkey_squad(&mut self, slot: u8, mut ids: Vec<ObjectId>) -> bool {
        if slot as usize >= Self::HOTKEY_SQUAD_COUNT {
            return false;
        }
        let mut moved = game_engine::common::fast_hash::FxHashSet::default();
        ids.retain(|id| moved.insert(*id));
        for (index, squad) in self.hotkey_squads.iter_mut().enumerate() {
            if index != slot as usize {
                squad.retain(|id| !moved.contains(id));
            }
        }
        self.hotkey_squads[slot as usize] = ids;
        true
    }

    /// C++ SelectTeam clears selection then appends live members in stored order.
    pub(crate) fn select_hotkey_squad(
        &mut self,
        slot: u8,
        mut is_live: impl FnMut(ObjectId) -> bool,
    ) -> bool {
        let Some(squad) = self.hotkey_squads.get(slot as usize) else {
            return false;
        };
        let selected = squad.iter().copied().filter(|id| is_live(*id)).collect();
        self.selected_objects = selected;
        if !self.selected_objects.is_empty() {
            self.academy_stats.record_control_groups_used();
        }
        true
    }

    /// C++ AddTeam appends live members to the current selection in squad order.
    pub(crate) fn add_hotkey_squad_to_selection(
        &mut self,
        slot: u8,
        mut is_live: impl FnMut(ObjectId) -> bool,
    ) -> bool {
        let Some(squad) = self.hotkey_squads.get(slot as usize) else {
            return false;
        };
        let mut selected: game_engine::common::fast_hash::FxHashSet<_> =
            self.selected_objects.iter().copied().collect();
        self.selected_objects.extend(
            squad.iter().copied().filter(|&id| is_live(id) && selected.insert(id)),
        );
        true
    }

    pub(crate) fn replace_hotkey_squads(&mut self, squads: [Vec<ObjectId>; 10]) {
        self.hotkey_squads = squads;
    }

    /// C&C Generals default starting money is $10,000 (Normal difficulty).
    /// Matches the `StartingMoney::Normal` variant from the LAN API game-info crate.
    pub const DEFAULT_STARTING_MONEY: u32 = 10_000;
    /// C++ `GameCommon.h MAX_PLAYER_COUNT`.
    pub const MAX_ATTACKED_BY_PLAYERS: usize = 16;

    /// Original `Player::isPlayerActive`. Observers and defeated players are inactive.
    pub(crate) fn is_active(&self) -> bool {
        !self.is_observer && self.is_alive
    }

    pub(crate) fn script_identity(&self) -> Option<&str> {
        if self.is_reserved_neutral() {
            return Some("");
        }
        (!self.map_side.map_player_name.is_empty())
            .then_some(self.map_side.map_player_name.as_str())
    }

    /// Admit an authored playerName before publishing this detached Player.
    /// The display label is independent, as Player::initFromDict does in CPP.
    pub fn with_script_identity(mut self, identity: &str) -> Self {
        assert!(
            !identity.is_empty(),
            "authored participant identity cannot be empty"
        );
        self.map_side.map_player_name = identity.to_owned();
        self
    }

    pub fn new(id: u32, team: Team, name: &str, is_human: bool) -> Self {
        Self {
            id,
            default_team_id: None,
            team,
            name: name.to_string(),
            resources: Resources {
                supplies: Self::DEFAULT_STARTING_MONEY,
                power: 0,
            },

            power_available: 0,
            power_produced: 0,
            power_consumed: 0,
            power_production_adjustment: 0,
            power_consumption_adjustment: 0,
            income_accumulator: 0.0,
            selected_objects: Vec::new(),
            hotkey_squads: std::array::from_fn(|_| Vec::new()),
            unlocked_sciences: HashSet::new(),
            queued_upgrades: HashSet::new(),
            is_human,
            did_preorder: false,
            is_alive: true,
            is_observer: false,
            statistics: PlayerStatistics::for_player(id),
            academy_stats: game_engine::common::rts::academy_stats::AcademyStats::new(),
            power_sabotaged_till_frame: 0,
            color_rgb: (200, 200, 200),
            color_night_rgb: (200, 200, 200),

            start_position: -1,
            alliance_team: -1,
            cash_bounty_percent: 0.0,
            kind_of_production_cost_changes: Vec::new(),
            radar_count: 0,
            radar_disabled: false,
            disable_proof_radar_count: 0,
            logical_retaliation_mode_enabled: false,
            rank_level: 1,
            skill_points: 0,
            science_purchase_points: 0,
            skill_points_modifier: 1.0,
            general_name: String::new(),
            can_build_units: true,
            can_build_base: true,
            units_should_hunt: false,
            list_in_score_screen: true,

            shared_special_power_cooldowns: HashMap::new(),
            authored_special_power_timers: HashMap::new(),
            team_relations: std::collections::BTreeMap::new(),
            sciences_disabled: HashSet::new(),
            sciences_hidden: HashSet::new(),

            // A non-map session still has an exact immutable input identity.
            // Labels may repeat or change; they never select a Team owner.
            map_side: PlayerMapSideState {
                map_player_name: format!("RustPlayer{id}"),
                ..Default::default()
            },
            completed_upgrades: HashSet::new(),
            resource_gathering: Default::default(),
            attacked_by: [false; Self::MAX_ATTACKED_BY_PLAYERS],
            attacked_frame: 0,
        }
    }

    /// C++ `Object::getNightIndicatorColor` / `getIndicatorColor` by TOD.
    pub fn house_color_rgb(&self) -> (u8, u8, u8) {
        self.house_color_rgb_at(
            if crate::game_logic::host_radar::host_time_of_day_is_night() {
                game_engine::common::ini::TimeOfDay::Night
            } else {
                game_engine::common::ini::TimeOfDay::Afternoon
            },
        )
    }
    pub(crate) fn house_color_rgb_at(
        &self,
        time: game_engine::common::ini::TimeOfDay,
    ) -> (u8, u8, u8) {
        if matches!(time, game_engine::common::ini::TimeOfDay::Night) {
            self.color_night_rgb
        } else {
            self.color_rgb
        }
    }

    /// C++ `Player::addUpgrade(..., UPGRADE_STATUS_COMPLETE)`.
    pub fn add_completed_upgrade(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        self.completed_upgrades.insert(name.to_string());
        self.unlocked_sciences.insert(name.to_string());
    }

    /// C++ SpecialPowerModule::initiateIntentToDoSpecialPower →
    /// AcademyStats::recordSpecialPowerUsed (ACT_SUPERPOWER only).
    pub fn record_special_power_used(&mut self) {
        self.academy_stats.record_special_power_used(
            game_engine::common::rts::academy_stats::AcademyClassificationType::Superpower,
        );
    }

    /// C++ ProductionUpdate.cpp:878: score the completed research before
    /// notifying scripts. Withdrawal alone is not completed production spend.
    pub(crate) fn record_upgrade_production_spending(
        &mut self,
        definition: &UpgradeTemplate,
    ) {
        // Upgrade.cpp150-156 currently returns authored cost for every player.
        self.record_resources_spent(definition.get_cost().max(0) as u32);
    }

    /// C++ ProductionUpdate.cpp:931: observe the completed upgrade only after
    /// player addUpgrade / object giveUpgrade and their synchronous callbacks.
    pub(crate) fn record_upgrade_production_academy(
        &mut self,
        definition: &UpgradeTemplate,
        frame: u32,
    ) {
        use game_engine::common::rts::academy_stats::AcademyClassificationType;
        let classification = match definition.get_academy_classification() {
            1 => AcademyClassificationType::UpgradeRadar,
            2 => AcademyClassificationType::Superpower,
            _ => AcademyClassificationType::None,
        };
        self.academy_stats
            .record_upgrade_at(classification, false, frame);
    }

    /// C++ `ResourceGatheringManager::addSupplyCenter`.
    pub fn add_supply_center(&mut self, center_id: ObjectId) {
        if !self.resource_gathering.get_supply_centers().contains(&center_id) {
            self.resource_gathering.add_supply_center(center_id);
        }
    }

    /// C++ `ResourceGatheringManager::addSupplyWarehouse`.
    pub fn add_supply_warehouse(&mut self, warehouse_id: ObjectId) {
        if !self.resource_gathering.get_supply_warehouses().contains(&warehouse_id) {
            self.resource_gathering.add_supply_warehouse(warehouse_id);
        }
    }

    /// C++ `Player::setAttackedBy` (Player.cpp:3864-3868).
    pub fn set_attacked_by_at(&mut self, player_index: i32, frame: u32) {
        if player_index >= 0 && (player_index as usize) < Self::MAX_ATTACKED_BY_PLAYERS {
            self.attacked_by[player_index as usize] = true;
            self.attacked_frame = frame;
        }
    }

    /// C++ `Player::getAttackedBy` (Player.cpp:3875-3878).
    pub fn get_attacked_by(&self, player_index: i32) -> bool {
        if player_index >= 0 && (player_index as usize) < Self::MAX_ATTACKED_BY_PLAYERS {
            self.attacked_by[player_index as usize]
        } else {
            false
        }
    }

    /// C++ `Player::getAttackedFrame`.
    pub fn get_attacked_frame(&self) -> u32 {
        self.attacked_frame
    }

    /// C++ Player::getOrStartSpecialPowerReadyFrame (seconds remaining).
    /// Missing entry means ready (C++ starts timer at "now" on first query).
    pub fn shared_special_power_remaining(
        &self,
        power: &crate::command_system::SpecialPowerType,
    ) -> f32 {
        self.shared_special_power_cooldowns
            .get(power)
            .copied()
            .unwrap_or(0.0)
            .max(0.0)
    }

    pub fn is_shared_special_power_ready(
        &self,
        power: &crate::command_system::SpecialPowerType,
    ) -> bool {
        self.shared_special_power_remaining(power) <= 0.0
    }

    /// C++ Player::resetOrStartSpecialPowerReadyFrame.
    pub fn reset_shared_special_power_timer(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
        reload_seconds: f32,
    ) {
        let cd = reload_seconds.max(0.0);
        if cd <= 0.0 {
            self.shared_special_power_cooldowns.remove(power);
        } else {
            self.shared_special_power_cooldowns
                .insert(power.clone(), cd);
        }
    }

    /// C++ Player::expressSpecialPowerReadyFrame(now) residual — ready immediately.
    pub fn express_shared_special_power_ready_now(
        &mut self,
        power: &crate::command_system::SpecialPowerType,
    ) {
        self.shared_special_power_cooldowns.remove(power);
    }

    /// Tick SharedSyncedTimer residual cooldowns.
    ///
    /// Returns powers that just became ready this tick (C++ PublicTimer ready edge).
    pub fn tick_shared_special_power_timers(
        &mut self,
        dt: f32,
    ) -> Vec<crate::command_system::SpecialPowerType> {
        let mut became_ready = Vec::new();
        if dt <= 0.0 || self.shared_special_power_cooldowns.is_empty() {
            return became_ready;
        }
        let keys: Vec<_> = self
            .shared_special_power_cooldowns
            .keys()
            .cloned()
            .collect();
        for power in keys {
            let Some(rem) = self.shared_special_power_cooldowns.get_mut(&power) else {
                continue;
            };
            let was = *rem;
            *rem = (*rem - dt).max(0.0);
            if was > 0.0 && *rem <= 0.0 {
                became_ready.push(power.clone());
            }
        }
        self.shared_special_power_cooldowns
            .retain(|_, rem| *rem > 0.0);

        became_ready
    }

    /// C++ Player::hasRadar (Player.cpp:3207-3213).
    /// Brownout sets `radar_disabled`, but a disable-proof provider (Radar Van)
    /// keeps radar online while `disable_proof_radar_count > 0`.
    pub fn has_radar(&self) -> bool {
        if self.radar_disabled && self.disable_proof_radar_count == 0 {
            return false;
        }
        self.radar_count > 0
    }

    /// C++ Player::addRadar (Player.cpp:3132-3140).
    pub fn add_radar(&mut self, disable_proof: bool) {
        self.radar_count = self.radar_count.saturating_add(1);
        if disable_proof {
            self.disable_proof_radar_count = self.disable_proof_radar_count.saturating_add(1);
        }
    }

    /// C++ Player::removeRadar (Player.cpp:3154-3172).
    pub fn remove_radar(&mut self, disable_proof: bool) {
        self.radar_count = (self.radar_count - 1).max(0);
        if disable_proof {
            self.disable_proof_radar_count = (self.disable_proof_radar_count - 1).max(0);
        }
    }

    /// C++ Player::disableRadar (Player.cpp:3175-3188).
    pub fn disable_radar(&mut self) {
        self.radar_disabled = true;
    }

    /// C++ Player::enableRadar (Player.cpp:3191-3203).
    pub fn enable_radar(&mut self) {
        self.radar_disabled = false;
    }

    /// C++ Player::setCashBounty — only raises if new percent is higher (CashBountyPower).
    pub fn set_cash_bounty(&mut self, percentage: f32) {
        if percentage > self.cash_bounty_percent {
            self.cash_bounty_percent = percentage;
        }
    }

    /// Force-set cash bounty percent (tests / load restore).
    pub fn force_set_cash_bounty(&mut self, percentage: f32) {
        self.cash_bounty_percent = percentage.max(0.0);
    }

    /// C++ Player::getProductionCostChangeBasedOnKindOf.
    pub fn production_cost_factor(&self, kind_tokens: &[&str]) -> f32 {
        crate::game_logic::host_upgrade_module::production_cost_factor_for_kindof(
            &self.kind_of_production_cost_changes,
            kind_tokens,
        )
    }

    /// C++ Player::getProductionCostChangeBasedOnKindOf over the exact
    /// receiving ThingTemplate KindOf mask.
    pub fn production_cost_factor_for_kindof_mask(&self, kind_of_bits: u128) -> f32 {
        crate::game_logic::host_upgrade_module::production_cost_factor_for_mask(
            &self.kind_of_production_cost_changes,
            kind_of_bits,
        )
    }

    /// C++ Player::addKindOfProductionCostChange.
    pub fn add_kind_of_production_cost_change(&mut self, kind_of: &str, percent: f32) {
        crate::game_logic::host_upgrade_module::add_kind_of_production_cost_change(
            &mut self.kind_of_production_cost_changes,
            kind_of,
            percent,
        );
    }

    pub(crate) fn add_authored_kind_of_production_cost_change(
        &mut self,
        kind_of_bits: u128,
        percent: f32,
    ) {
        crate::game_logic::host_upgrade_module::add_authored_kind_of_production_cost_change(
            &mut self.kind_of_production_cost_changes,
            kind_of_bits,
            percent,
        );
    }

    pub(crate) fn remove_authored_kind_of_production_cost_change(
        &mut self,
        kind_of_bits: u128,
        percent: f32,
    ) {
        crate::game_logic::host_upgrade_module::remove_authored_kind_of_production_cost_change(
            &mut self.kind_of_production_cost_changes,
            kind_of_bits,
            percent,
        );
    }

    /// Award cash for a kill: `ceil(victim_calcCostToBuild * cash_bounty_percent)`.
    /// C++ Player::doBountyForKill: deposit then ScoreKeeper::addMoneyEarned.
    /// Returns cash awarded (0 when disabled or zero cost).
    pub fn do_bounty_for_kill(
        &mut self,
        victim_build_cost: u32,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) -> u32 {
        let bounty = crate::game_logic::host_cash_bounty::compute_bounty_award(
            victim_build_cost,
            self.cash_bounty_percent,
        );
        if bounty > 0 {
            // Player.cpp2400-2416 deposits before the ScoreKeeper award.
            economy_events.record_money_audio(
                self.id,
                crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
            );
            self.statistics.resources_collected =
                self.statistics.resources_collected.saturating_add(bounty);
            {
                self.resources.supplies = self.resources.supplies.wrapping_add(bounty);
                economy_events.record(self.id, self.resources.supplies, self.power_available);
            }
            // C++ Player.cpp:2416 m_scoreKeeper.addMoneyEarned(bounty).
            self.add_money_earned(bounty);
        }
        bounty
    }

    /// C++ `Player::addSkillPoints` (Player.cpp:2437-2458) against the owning
    /// world's authored Rank.ini rows and `GameLogic::getRankLevelLimit()`.
    pub fn add_skill_points(&mut self, points: i32, ranks: &AuthoredRanks, rank_level_limit: i32) -> bool {
        let count = ranks.rank_level_count();
        // Player.cpp:2444-2445: cap at the lowest point of the cap level.
        let level_cap = (rank_level_limit.max(1) as u32).min(count);
        let point_cap = ranks.get(level_cap).map_or(i32::MAX, |rank| rank.skill_points_needed);
        let Some(points) = generals_sim::player_rank::skill_points_after_award(
            self.skill_points, points, self.skill_points_modifier, point_cap,
        ) else {
            return false;
        };
        self.skill_points = points;
        if count == 0 {
            return false;
        }
        let mut level_gained = false;
        while self.skill_points >= ranks.level_up_threshold(self.rank_level.max(1)) {
            // setRankLevel raises m_levelUp (INT_MAX past the top rank).
            if !self.set_rank_level_from_template(self.rank_level.max(1) + 1, None, ranks, rank_level_limit) {
                break;
            }
            level_gained = true;
        }
        level_gained
    }

    /// C++ `Player::resetRank` + `resetSciences` (Player.cpp:2478-2500,
    /// 2637-2650) with a resolved PlayerTemplate and the world's ranks.
    /// Without a template the base-faction intrinsic science is used.
    pub(crate) fn reset_rank_from_template(
        &mut self,
        template: Option<&game_engine::common::rts::player_template::PlayerTemplate>,
        ranks: &AuthoredRanks,
    ) {
        self.rank_level = 1;
        self.skill_points = 0;
        self.unlocked_sciences.clear();
        let intrinsic_spp = template
            .map(|t| t.get_intrinsic_science_purchase_points())
            .unwrap_or(0);
        if let Some(template) = template {
            self.unlocked_sciences
                .extend(template.get_intrinsic_sciences().iter().cloned());
        } else if let Some(sci) =
            crate::game_logic::host_faction_skirmish::intrinsic_science_for_team(self.team)
        {
            self.unlocked_sciences.insert(sci.to_string());
        }
        let rank1 = ranks.get(1);
        self.science_purchase_points = intrinsic_spp
            .max(0)
            .saturating_add(rank1.map_or(0, |rank| rank.science_purchase_points_granted));
        if let Some(rank1) = rank1 {
            self.unlocked_sciences
                .extend(rank1.sciences_granted.iter().cloned());
        }
    }

    /// C++ `Player::setRankLevel` (Player.cpp:2654-2715) against the owning
    /// world's authored ranks and `GameLogic::getRankLevelLimit()`.
    pub(crate) fn set_rank_level_from_template(
        &mut self,
        new_level: u32,
        template: Option<&game_engine::common::rts::player_template::PlayerTemplate>,
        ranks: &AuthoredRanks,
        rank_level_limit: i32,
    ) -> bool {
        let count = ranks.rank_level_count();
        if count == 0 {
            return false;
        }
        let target = new_level.max(1).min(count).min(rank_level_limit.max(1) as u32);
        let old = self.rank_level.max(1);
        if target == old {
            return false;
        }
        if target < old {
            // "when downgrading in rank, you lose everything" (Player.cpp:2671).
            self.reset_rank_from_template(template, ranks);
        }
        for level in (self.rank_level.max(1) + 1)..=target {
            if let Some(rank) = ranks.get(level) {
                self.science_purchase_points = self
                    .science_purchase_points
                    .saturating_add(rank.science_purchase_points_granted)
                    .max(0);
                if self.skill_points < rank.skill_points_needed {
                    self.skill_points = rank.skill_points_needed;
                }
                self.unlocked_sciences
                    .extend(rank.sciences_granted.iter().cloned());
            }
        }
        self.rank_level = target;
        true
    }

    /// Canonical cash visible to purchase gates.
    pub fn effective_supplies(&self) -> u32 {
        self.resources.supplies
    }

    pub fn can_afford(&self, cost: &Resources) -> bool {
        // Money is the hard construction / purchase gate. Power is separate (slows
        // production / disables powered buildings). Do not block structure starts when
        // the grid is already negative — GLA has no power plants, and USA/China must
        // still place a PowerPlant after the first Command Center finishes.
        //
        // Energy changes when an admitted Object enters/leaves influence,
        // never when Money is withdrawn (Player.cpp2927, Energy.cpp82+).
        self.effective_supplies() >= cost.supplies
    }

    /// C++ Money.cpp:19-67 — withdrawal never touches the ScoreKeeper. Money
    /// spent is recorded only when a structure completes (Player.cpp:1650)
    /// or an upgrade completes (ProductionUpdate.cpp:879); see
    /// `record_resources_spent` callers at those completion sites.
    pub fn spend_resources(
        &mut self,
        cost: &Resources,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) -> bool {
        self.pay_resources(cost, economy_events)
    }

    /// Money::withdraw at scaffold birth has no ScoreKeeper side effect.
    /// Player records construction spending when that structure completes.
    pub(crate) fn withdraw_construction_money(
        &mut self,
        amount: u32,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) {
        let cost = Resources {
            supplies: amount.min(self.effective_supplies()),
            power: 0,
        };
        let _ = self.pay_resources(&cost, economy_events);
    }

    fn pay_resources(
        &mut self,
        cost: &Resources,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) -> bool {
        if !self.can_afford(cost) {
            return false;
        }
        // Money.cpp32-45 admits the nonzero Withdraw cue before subtraction.
        if cost.supplies > 0 {
            economy_events.record_money_audio(
                self.id,
                crate::game_logic::host_economy_log::HostMoneyAudio::Withdraw,
            );
        }
        {
            self.resources.supplies -= cost.supplies;
            economy_events.record(self.id, self.resources.supplies, self.power_available);
        }
        true
    }

    pub fn add_resources(
        &mut self,
        amount: &Resources,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) {
        if amount.supplies == 0 {
            return;
        }
        if amount.supplies > 0 {
            self.statistics.resources_collected = self
                .statistics
                .resources_collected
                .saturating_add(amount.supplies);
        }
        {
            self.resources.supplies = self.resources.supplies.wrapping_add(amount.supplies);
            economy_events.record(self.id, self.resources.supplies, self.power_available);
        }
    }

    /// Queue an upgrade for this player when not already queued/completed and affordable.
    /// Credit absolute supplies (income residual) and log economy channel.

    /// C++ ScoreKeeper::addMoneyEarned.

    /// C++ AcademyStats::recordBuildingCapture.
    pub fn record_building_capture(&mut self) {
        self.statistics.structures_captured = self.statistics.structures_captured.saturating_add(1);
        self.statistics.academy_building_captures =
            self.statistics.academy_building_captures.saturating_add(1);
    }
    /// C++ ScoreKeeper::addObjectCaptured.
    #[cfg(test)]
    pub(crate) fn record_object_captured(&mut self) {
        self.statistics
            .record_captured("FixtureBuilding", &Self::fixture_score_mask(true));
    }

    /// C++ AcademyStats::recordBuildingGarrisoned.
    pub fn record_building_garrisoned(&mut self) {
        self.statistics.structures_garrisoned =
            self.statistics.structures_garrisoned.saturating_add(1);
        self.statistics.academy_buildings_garrisoned = self
            .statistics
            .academy_buildings_garrisoned
            .saturating_add(1);
    }

    pub fn add_money_earned(&mut self, amount: u32) {
        if amount == 0 {
            return;
        }
        self.statistics.earn_money(amount);
    }

    /// Gain supplies under economy authority (pending delta) or direct mutate.
    pub fn apply_supply_gain(
        &mut self,
        amount: u32,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) {
        if amount == 0 {
            return;
        }
        {
            self.resources.supplies = self.resources.supplies.wrapping_add(amount);
            economy_events.record(self.id, self.resources.supplies, self.power_available);
        }
    }

    /// Spend supplies already validated via can_afford / effective_supplies.
    pub fn apply_supply_spend_unchecked(
        &mut self,
        amount: u32,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) {
        if amount == 0 {
            return;
        }
        {
            self.resources.supplies = self.resources.supplies.saturating_sub(amount);
            economy_events.record(self.id, self.resources.supplies, self.power_available);
        }
    }

    pub fn credit_supplies(
        &mut self,
        amount: u32,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) {
        if amount == 0 {
            return;
        }
        self.statistics.resources_collected =
            self.statistics.resources_collected.saturating_add(amount);
        economy_events.record_money_audio(
            self.id,
            crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
        );

        self.apply_supply_gain(amount, economy_events);
    }

    pub fn has_unlocked_science(&self, science_name: &str) -> bool {
        self.has_unlocked_upgrade(science_name)
    }

    pub fn unlock_science(&mut self, science_name: &str) -> bool {
        if self.has_unlocked_science(science_name) {
            return false;
        }
        let inserted = self.unlocked_sciences.insert(science_name.to_string());
        // C++ Player::addScience never sets m_cashBountyPercent. CashBountyPower
        // on an existing palace module is the only setter (onSpecialPowerCreation).
        if inserted {}
        inserted
    }

    pub(crate) fn science_purchase_cost_with_facts(
        &self,
        name: &str,
        facts: &game_engine::common::rts::science::ScienceNameFacts,
    ) -> Option<i32> {
        use game_engine::common::rts::science::{ScienceAccess, ScienceType};

        struct PlayerSciences<'a> {
            player: &'a Player,
            facts: &'a game_engine::common::rts::science::ScienceNameFacts,
        }
        impl ScienceAccess for PlayerSciences<'_> {
            fn has_science(&self, science: ScienceType) -> bool {
                self.facts
                    .name(science)
                    .is_some_and(|name| self.player.has_unlocked_science(name))
            }
        }

        let science = facts.science(name)?;
        if self.has_unlocked_science(name)
            || self.is_science_disabled(name)
            || self.is_science_hidden(name)
            || !facts.definitions().player_has_prereqs_for_science(
                &PlayerSciences {
                    player: self,
                    facts,
                },
                science,
            )
        {
            return None;
        }
        let cost = facts.definitions().get_science_purchase_cost(science);
        (cost != 0 && cost <= self.science_purchase_points).then_some(cost)
    }

    /// C++ Player::resetSciences / IntrinsicSciences + Rank1 residual at match start.
    ///
    /// Grants faction SCIENCE_AMERICA/CHINA/GLA, SCIENCE_Rank1, and Rank1
    /// SciencePurchasePointsGranted (**1**). Fail-closed: not full PlayerTemplate
    /// multi-science vector / multiplayer override matrix.
    pub fn apply_faction_intrinsic_sciences(&mut self) {
        use crate::game_logic::host_faction_skirmish::intrinsic_science_for_team;
        use crate::game_logic::host_science_rank::{
            RANK_SCIENCE_POINTS_DEFAULT, SCIENCE_RANK1, retail_rank_for_level,
        };
        if let Some(sci) = intrinsic_science_for_team(self.team) {
            self.unlocked_sciences.insert(sci.to_string());
        }
        self.unlocked_sciences.insert(SCIENCE_RANK1.to_string());
        // Rank level starts at 1.
        if self.rank_level < 1 {
            self.rank_level = 1;
        }
        // Ensure at least Rank1 science purchase points residual if still zero.
        if self.science_purchase_points <= 0 {
            let grant = retail_rank_for_level(1)
                .map(|r| r.science_purchase_points_granted)
                .unwrap_or(RANK_SCIENCE_POINTS_DEFAULT);
            self.science_purchase_points = grant;
        }
    }

    /// C++ `Player::init(PlayerTemplate)` followed by `resetRank` /
    /// `resetSciences` for a concrete Campaign or Challenge General.
    ///
    /// The caller has already resolved the exact template identity.  Unlike
    /// the base-team fallback above, this preserves every authored intrinsic
    /// science and its template purchase-point grant before adding the Rank1
    /// grant. The caller seeds the session's admission cash before this method;
    /// template money of zero preserves that fallback (not a spent wallet).
    pub(crate) fn apply_player_template_start_state(
        &mut self,
        template: &game_engine::common::rts::player_template::PlayerTemplate,
    ) {
        use crate::game_logic::host_science_rank::{
            RANK_SCIENCE_POINTS_DEFAULT, SCIENCE_RANK1, retail_rank_for_level,
        };

        let starting_money = template.get_money().count_money();
        if starting_money != 0 {
            self.resources.supplies = starting_money;
        }

        let color = template.get_preferred_color();
        self.color_rgb = (
            ((color >> 16) & 0xff) as u8,
            ((color >> 8) & 0xff) as u8,
            (color & 0xff) as u8,
        );
        self.color_night_rgb = self.color_rgb;

        self.is_observer = template.is_observer();
        self.is_alive = !self.is_observer;
        self.rank_level = 1;
        self.skill_points = 0;
        self.unlocked_sciences.clear();
        self.unlocked_sciences
            .extend(template.get_intrinsic_sciences().iter().cloned());
        self.unlocked_sciences.insert(SCIENCE_RANK1.to_string());

        let rank1_grant = retail_rank_for_level(1)
            .map(|rank| rank.science_purchase_points_granted)
            .unwrap_or(RANK_SCIENCE_POINTS_DEFAULT);
        self.science_purchase_points = template
            .get_intrinsic_science_purchase_points()
            .saturating_add(rank1_grant);
    }

    pub fn has_queued_upgrade(&self, upgrade_name: &str) -> bool {
        self.find_queued_upgrade_name(upgrade_name).is_some()
    }

    pub fn find_queued_upgrade_name(&self, upgrade_name: &str) -> Option<String> {
        let expected = normalize_upgrade_name(upgrade_name);
        self.queued_upgrades
            .iter()
            .find(|queued| normalize_upgrade_name(queued) == expected)
            .cloned()
    }

    /// Read the single receiving ScoreKeeper; no writable total reconciliation.
    pub fn calculate_score(&self) -> i32 {
        self.statistics.score_keeper().total_score()
    }

    #[cfg(test)]
    fn fixture_score_mask(
        building: bool,
    ) -> game_engine::common::rts::score_keeper::KindOfMaskType {
        use game_engine::common::rts::score_keeper::{KindOf, KindOfMaskType};
        let mut mask = KindOfMaskType::new();
        mask.set(KindOf::Score);
        mask.set(if building {
            KindOf::Structure
        } else {
            KindOf::Vehicle
        });
        mask
    }
    #[cfg(test)]
    pub(crate) fn record_unit_produced(&mut self) {
        self.statistics
            .record_built("FixtureUnit", &Self::fixture_score_mask(false));
    }
    #[cfg(test)]
    pub(crate) fn record_structure_built(&mut self) {
        self.statistics
            .record_built("FixtureBuilding", &Self::fixture_score_mask(true));
    }
    #[cfg(test)]
    pub(crate) fn record_unit_destroyed(&mut self) {
        self.statistics.record_destroyed(
            "FixtureUnit",
            &Self::fixture_score_mask(false),
            if self.id == 0 { 1 } else { 0 },
            false,
        );
    }
    #[cfg(test)]
    pub(crate) fn record_structure_destroyed(&mut self) {
        self.statistics.record_destroyed(
            "FixtureBuilding",
            &Self::fixture_score_mask(true),
            if self.id == 0 { 1 } else { 0 },
            false,
        );
    }
    #[cfg(test)]
    pub(crate) fn record_test_self_destroyed(&mut self, building: bool) {
        self.statistics.record_destroyed(
            if building {
                "FixtureBuilding"
            } else {
                "FixtureUnit"
            },
            &Self::fixture_score_mask(building),
            self.id,
            false,
        );
    }

    pub fn record_resources_spent(&mut self, amount: u32) {
        self.statistics.spend_money(amount);
    }

    /// C++ `Player::initFromDict` money/color/handicap.
    ///
    pub(crate) fn is_replay_observer(&self) -> bool {
        self.map_side.role == PlayerSideRole::ReplayObserver
    }

    pub(crate) fn is_reserved_neutral(&self) -> bool {
        self.map_side.role == PlayerSideRole::Neutral
    }

    pub(crate) fn is_computer(&self) -> bool {
        !self.is_human && !self.is_reserved_neutral() && !self.is_replay_observer()
    }

    /// The map-create path deposits authored money after template initialization.
    /// Lobby owners already received their GameInfo cash (`apply_money=false`).
    /// PlayerName/role is admitted before publication and default Team lookup.
    /// Full template/color/handicap/deposit initialization keeps its source phase.
    pub(in crate::game_logic) fn apply_map_side_identity_from_dict(&mut self, dict: &Dict) {
        let map_name = dict.get_ascii_string(key_player_name());
        if dict.get_type(key_player_name()).is_some() {
            self.map_side.role = match map_name.as_str() {
                "" => PlayerSideRole::Neutral,
                "ReplayObserver" => PlayerSideRole::ReplayObserver,
                _ if self.map_side.role == PlayerSideRole::Participant
                    && self.map_side.map_player_name == map_name =>
                {
                    PlayerSideRole::Participant
                }
                _ => PlayerSideRole::Authored,
            };
            self.map_side.map_player_name = map_name;
        }
    }

    pub fn apply_map_side_dict(
        &mut self,
        dict: &Dict,
        apply_money: bool,
        economy_events: &mut crate::game_logic::host_economy_log::EconomyEvents,
    ) {
        // C++ Player::initFromDict chooses controller from the authored side,
        // never from local-player identity or whether strategic AI is active.
        if apply_money || dict.get_type(key_player_is_human()).is_some() {
            self.is_human = dict.get_bool(key_player_is_human());
        }
        self.apply_map_side_identity_from_dict(dict);

        // Player.cpp:859 reads the authored index, defaulting to zero for a
        // map side without one. Keep the already assigned participant index
        // when a map-side overlay has no slot field.
        if dict.get_type(key_multiplayer_start_index()).is_some()
            || self.map_side.role == PlayerSideRole::Authored
        {
            self.start_position = dict.get_int(key_multiplayer_start_index());
        }

        if dict.get_type(key_player_color()).is_some() {
            let color = dict.get_int(key_player_color()) as u32;
            self.color_rgb = (
                ((color >> 16) & 0xff) as u8,
                ((color >> 8) & 0xff) as u8,
                (color & 0xff) as u8,
            );
            self.color_night_rgb = self.color_rgb;
        }
        if dict.get_type(key_player_night_color()).is_some() {
            let color = dict.get_int(key_player_night_color()) as u32;
            self.color_night_rgb = (
                ((color >> 16) & 0xff) as u8,
                ((color >> 8) & 0xff) as u8,
                (color & 0xff) as u8,
            );
        }

        self.map_side.read_handicap_from_dict(dict);
        if apply_money && dict.get_type(key_player_start_money()).is_some() {
            // Player.cpp1007 / Money.cpp45: Int converts to UnsignedInt, then
            // deposits with wrapping addition. Initialization is immediate;
            // it must not use the shadow world's deferred economy delta.
            let amount = dict.get_int(key_player_start_money()) as u32;
            if amount != 0 {
                economy_events.record_money_audio(
                    self.id,
                    crate::game_logic::host_economy_log::HostMoneyAudio::Deposit,
                );
                self.resources.supplies = self.resources.supplies.wrapping_add(amount);
            }
        }
    }

    /// C++ `Player::setPlayerRelationship`.
    pub fn set_map_relationship(
        &mut self,
        other_player_id: u32,
        relationship: game_engine::common::game_common::Relationship,
    ) {
        self.map_side
            .relations
            .insert(other_player_id, relationship);
    }

    /// C++ `Player::getRelationship` map lookup (missing → Neutral at the caller).
    pub fn map_relationship(
        &self,
        other_player_id: u32,
    ) -> Option<game_engine::common::game_common::Relationship> {
        self.map_side.relations.get(&other_player_id).copied()
    }

    /// C++ `Handicap::getHandicap(BUILDTIME, …)`.
    pub fn handicap_build_time_multiplier(&self, is_structure: bool) -> f32 {
        if is_structure {
            self.map_side.handicap_build_time_buildings
        } else {
            self.map_side.handicap_build_time_generic
        }
    }

    /// C++ `Player::setTeamRelationship`.
    pub fn set_team_relationship_override(
        &mut self,
        team_id: u32,
        relationship: game_engine::common::game_common::Relationship,
    ) {
        self.team_relations.insert(team_id, relationship);
    }

    /// C++ `Player::removeTeamRelationship` for one Team instance.
    pub fn remove_team_relationship_override(&mut self, team_id: u32) -> bool {
        self.team_relations.remove(&team_id).is_some()
    }

    /// C++ `Player::getRelationship(const Team*)` team-id map lookup.
    pub fn team_relationship_override(
        &self,
        team_id: u32,
    ) -> Option<game_engine::common::game_common::Relationship> {
        self.team_relations.get(&team_id).copied()
    }

    /// C++ `Player::isScienceDisabled`.
    pub fn is_science_disabled(&self, science_name: &str) -> bool {
        let key = normalize_science_name(science_name);
        if key.is_empty() {
            return false;
        }
        self.sciences_disabled
            .iter()
            .any(|s| normalize_science_name(s) == key)
    }

    /// C++ `Player::isScienceHidden`.
    pub fn is_science_hidden(&self, science_name: &str) -> bool {
        let key = normalize_science_name(science_name);
        if key.is_empty() {
            return false;
        }
        self.sciences_hidden
            .iter()
            .any(|s| normalize_science_name(s) == key)
    }

    /// C++ `Player::setScienceAvailability`.
    pub fn set_science_availability(&mut self, science_name: &str, availability: &str) -> bool {
        let Some(availability) =
            generals_sim::science::ScienceAvailabilityType::from_script_name(availability.trim())
        else {
            return false;
        };
        self.apply_science_availability(science_name, availability)
    }

    pub(crate) fn apply_science_availability(
        &mut self,
        science_name: &str,
        availability: generals_sim::science::ScienceAvailabilityType,
    ) -> bool {
        use generals_sim::science::ScienceAvailabilityType;

        let key = normalize_science_name(science_name);
        if key.is_empty() {
            return false;
        }
        if availability != ScienceAvailabilityType::Disabled {
            self.sciences_disabled
                .retain(|s| normalize_science_name(s) != key);
        }
        if availability != ScienceAvailabilityType::Hidden {
            self.sciences_hidden
                .retain(|s| normalize_science_name(s) != key);
        }
        match availability {
            ScienceAvailabilityType::Available => {}
            ScienceAvailabilityType::Disabled => {
                self.sciences_disabled.insert(key);
            }
            ScienceAvailabilityType::Hidden => {
                self.sciences_hidden.insert(key);
            }
        }
        true
    }

    /// C++ `Handicap::getHandicap(BUILDCOST, …)`.
    pub fn handicap_build_cost_multiplier(&self, is_structure: bool) -> f32 {
        if is_structure {
            self.map_side.handicap_build_cost_buildings
        } else {
            self.map_side.handicap_build_cost_generic
        }
    }
}

impl Player {
    /// C++ Player::allowedToBuild (Player.cpp:2295-2305).
    pub fn allowed_to_build(&self, is_structure: bool) -> bool {
        if !self.can_build_base && is_structure {
            return false;
        }
        if !self.can_build_units && !is_structure {
            return false;
        }
        true
    }

    /// C++ Player::setCanBuildUnits.
    pub fn set_can_build_units(&mut self, can_build: bool) {
        self.can_build_units = can_build;
    }

    /// C++ Player::setCanBuildBase.
    pub fn set_can_build_base(&mut self, can_build: bool) {
        self.can_build_base = can_build;
    }
}

pub(super) fn normalize_upgrade_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[cfg(test)]
pub(super) fn capture_upgrade_names_for_team(team: Team) -> &'static [&'static str] {
    match team {
        Team::USA => &[
            "Upgrade_AmericaRangerCaptureBuilding",
            "Upgrade_InfantryCaptureBuilding",
        ],
        Team::China => &[
            "Upgrade_ChinaRedguardCaptureBuilding",
            "Upgrade_InfantryCaptureBuilding",
        ],
        Team::GLA => &[
            "Upgrade_GLARebelCaptureBuilding",
            "Upgrade_InfantryCaptureBuilding",
        ],
        Team::Neutral => &[],
    }
}

/// Skirmish/match rules applied from UI configuration (FOW, crates, etc.).
#[derive(Debug, Clone, PartialEq)]
pub struct SkirmishRulesState {
    /// Resolved admission input, independent of every player's live wallet.
    /// Kept private to the crate; new-match admission and restore set it.
    pub(crate) starting_cash: u32,
    /// Base effective definitions for a new-map admission. None pins GameInfo
    /// cash (including zero), or a historical save with no source metadata.
    pub(crate) starting_cash_default: Option<u32>,
    pub fog_of_war: bool,
    pub crates_enabled: bool,
    pub limit_superweapons: bool,
    pub allow_tech_buildings: bool,
    pub game_speed: f32,
    pub extras: game_engine::common::system::skirmish_game_info::MatchExtras,
}

impl Default for SkirmishRulesState {
    fn default() -> Self {
        Self {
            starting_cash: Player::DEFAULT_STARTING_MONEY,
            starting_cash_default: Some(Player::DEFAULT_STARTING_MONEY),
            fog_of_war: true,
            crates_enabled: true,
            limit_superweapons: false,
            allow_tech_buildings: true,
            game_speed: 1.0,
            extras: Default::default(),
        }
    }
}

/// Main GameLogic system

/// C++ BuildAssistant FRAMES_TO_ALLOW_SCAFFOLD (LOGICFRAMES_PER_SECOND * 1.5 = 45).

/// C++ FactionBuilding.ini RebuildHoleBehavior WorkerRespawnDelay = 20000ms → 600f.
pub(super) const REBUILD_HOLE_WORKER_RESPAWN_FRAMES: u32 = 600;
/// C++ RebuildHoleExposeDie HoleMaxHealth residual default for GLA holes.
/// Used only when the hole ThingTemplate is missing; never overwrite INI HP.
pub(super) const REBUILD_HOLE_MAX_HEALTH: f32 = 500.0;
/// C++ FactionBuilding.ini HoleHealthRegen%PerSecond = 0.5% → 0.005 / sec.
pub(super) const REBUILD_HOLE_HEALTH_REGEN_PERCENT_PER_SEC: f32 = 0.005;
/// C++ FactionBuilding.ini WorkerObjectName = GLAInfantryWorker.
pub(super) const REBUILD_HOLE_WORKER_TEMPLATE: &str = "GLAInfantryWorker";
#[cfg(test)]
mod map_side_dict_tests {
    use super::super::pose_owner_tests::isolated_at;
    use super::*;

    #[test]
    fn map_start_money_deposits_onto_initialized_cash() {
        let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

        isolated_at(
            module_path!(),
            "map_start_money_deposits_onto_initialized_cash",
            || {
                let mut player = Player::new(0, Team::USA, "PlyrAmerica", true);
                assert_eq!(player.resources.supplies, Player::DEFAULT_STARTING_MONEY);
                let mut dict = Dict::new();
                dict.set_int(key_player_start_money(), 2_500);
                dict.set_int(key_player_color(), 0x00aa_3311);
                dict.set_ascii_string(key_player_name(), "PlyrAmerica");
                player.apply_map_side_dict(&dict, true, &mut _economy_output);
                assert_eq!(player.resources.supplies, 12_500);
                assert_eq!(player.color_rgb, (0xaa, 0x33, 0x11));
                assert_eq!(player.map_side.map_player_name, "PlyrAmerica");
            },
        );
    }

    #[test]
    fn lobby_cash_is_not_clobbered_by_map_start_money() {
        let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

        isolated_at(
            module_path!(),
            "lobby_cash_is_not_clobbered_by_map_start_money",
            || {
                let mut player = Player::new(0, Team::USA, "Human", true);
                player.resources.supplies = 20_000;
                let mut dict = Dict::new();
                dict.set_int(key_player_start_money(), 2_500);
                player.apply_map_side_dict(&dict, false, &mut _economy_output);
                assert_eq!(player.resources.supplies, 20_000);
            },
        );
    }

    #[test]
    fn handicap_keys_apply_from_dict() {
        let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

        isolated_at(module_path!(), "handicap_keys_apply_from_dict", || {
            let mut player = Player::new(0, Team::USA, "P", true);
            let mut dict = Dict::new();
            dict.set_real(
                NameKeyGenerator::name_to_key("HANDICAP_BUILDCOST_BUILDINGS"),
                0.75,
            );
            player.apply_map_side_dict(&dict, false, &mut _economy_output);
            assert!((player.handicap_build_cost_multiplier(true) - 0.75).abs() < f32::EPSILON);
            assert!((player.handicap_build_cost_multiplier(false) - 1.0).abs() < f32::EPSILON);
        });
    }

    #[test]
    fn object_upgrade_does_not_complete_into_player_set() {
        let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

        isolated_at(
            module_path!(),
            "object_upgrade_does_not_complete_into_player_set",
            || {
                let mut player = Player::new(0, Team::China, "China", true);
                player.resources.supplies = 10_000;
                let cost = Resources {
                    supplies: 100,
                    power: 0,
                };
                assert!(player.queue_upgrade(
                    "Upgrade_ChinaOverlordBattleBunker",
                    &cost,
                    UpgradeType::Object,
                    &mut _economy_output,
                ));
                player.complete_researched_upgrade(
                    "Upgrade_ChinaOverlordBattleBunker",
                    UpgradeType::Object,
                );
                assert!(
                    !player.has_unlocked_upgrade("Upgrade_ChinaOverlordBattleBunker"),
                    "OBJECT upgrades must not enter the player completed set"
                );
                assert!(
                    player.queue_upgrade(
                        "Upgrade_ChinaOverlordBattleBunker",
                        &cost,
                        UpgradeType::Object,
                        &mut _economy_output,
                    ),
                    "a second unit must still be able to queue the same OBJECT upgrade"
                );
            },
        );
    }

    #[test]
    fn player_upgrade_still_refuses_duplicate_queue() {
        let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

        isolated_at(
            module_path!(),
            "player_upgrade_still_refuses_duplicate_queue",
            || {
                let mut player = Player::new(0, Team::USA, "USA", true);
                player.resources.supplies = 10_000;
                let cost = Resources {
                    supplies: 100,
                    power: 0,
                };
                assert!(player.queue_upgrade(
                    "Upgrade_AmericaSupplyLines",
                    &cost,
                    UpgradeType::Player,
                    &mut _economy_output,
                ));
                assert!(!player.queue_upgrade(
                    "Upgrade_AmericaSupplyLines",
                    &cost,
                    UpgradeType::Player,
                    &mut _economy_output,
                ));
                player.complete_researched_upgrade(
                    "Upgrade_AmericaSupplyLines",
                    UpgradeType::Player,
                );
                assert!(player.has_unlocked_upgrade("Upgrade_AmericaSupplyLines"));
                assert!(!player.queue_upgrade(
                    "Upgrade_AmericaSupplyLines",
                    &cost,
                    UpgradeType::Player,
                    &mut _economy_output,
                ));
            },
        );
    }

    #[test]
    fn handicap_time_keys_apply_from_dict() {
        let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

        isolated_at(module_path!(), "handicap_time_keys_apply_from_dict", || {
            let mut player = Player::new(0, Team::USA, "P", true);
            let mut dict = Dict::new();
            dict.set_real(
                NameKeyGenerator::name_to_key("HANDICAP_BUILDTIME_BUILDINGS"),
                0.5,
            );
            player.apply_map_side_dict(&dict, false, &mut _economy_output);
            assert!((player.handicap_build_time_multiplier(true) - 0.5).abs() < f32::EPSILON);
            assert!((player.handicap_build_time_multiplier(false) - 1.0).abs() < f32::EPSILON);
        });
    }

    #[test]
    fn science_hide_and_disable_gate_purchase() {
        isolated_at(
            module_path!(),
            "science_hide_and_disable_gate_purchase",
            || {
                // C++ Player.cpp:2616-2618 isCapableOfPurchasingScience.
                let mut world = super::GameLogic::new();
                let mut player = Player::new(0, Team::USA, "P", true);
                player.unlocked_sciences.insert("SCIENCE_Rank1".into());
                player.science_purchase_points = 5;
                assert!(player.set_science_availability("SCIENCE_DaisyCutter", "Hidden"));
                assert!(player.is_science_hidden("SCIENCE_DaisyCutter"));
                world.players.insert(0, player);
                assert!(!world.player_can_purchase_science(0, "SCIENCE_DaisyCutter"));
                assert!(!world.attempt_player_science_purchase(0, "SCIENCE_DaisyCutter"));
                let player = world.players.get_mut(&0).unwrap();
                assert!(player.set_science_availability("SCIENCE_DaisyCutter", "Available"));
                assert!(!player.is_science_hidden("SCIENCE_DaisyCutter"));
                assert!(player.set_science_availability("SCIENCE_DaisyCutter", "Disabled"));
                assert!(player.is_science_disabled("SCIENCE_DaisyCutter"));
                assert!(!world.player_can_purchase_science(0, "SCIENCE_DaisyCutter"));
            },
        );
    }

    #[test]
    fn handicap_multiplies_live_build_cost_and_time() {
        isolated_at(
            module_path!(),
            "handicap_multiplies_live_build_cost_and_time",
            || {
                // C++ ThingTemplate.cpp:1508-1527 calcCostToBuild / calcTimeToBuild.
                let mut logic = GameLogic::new();
                let mut p = Player::new(0, Team::USA, "P", true);
                p.map_side.handicap_build_cost_buildings = 0.75;
                p.map_side.handicap_build_time_buildings = 0.5;
                logic.add_player(p);
                let mut factory = ThingTemplate::new("WarFactory");
                factory.add_kind_of(KindOf::Structure);
                logic.templates.insert("WarFactory".into(), factory);
                assert_eq!(
                    logic.modified_build_cost_supplies(0, "WarFactory", 1000),
                    750
                );
                let secs = logic.modified_build_time_seconds(0, "WarFactory", 10.0);
                // 10s * 30 = 300 frames * 0.5 handicap = 150 frames + 0.25 encoding / 30.
                let expected = (150.0 + 0.25) / 30.0;
                assert!(
                    (secs - expected).abs() < 1e-5,
                    "handicap time seconds {secs} vs {expected}"
                );
            },
        );
    }

    #[test]
    fn live_build_cost_preserves_cpp_rounding_before_handicap() {
        isolated_at(
            module_path!(),
            "live_build_cost_preserves_cpp_rounding_before_handicap",
            || {
                let mut logic = GameLogic::new();
                let mut player = Player::new(0, Team::USA, "P", true);
                player.map_side.handicap_build_cost_generic = 0.9;
                player.add_kind_of_production_cost_change("VEHICLE", -0.1);
                logic.add_player(player);
                let mut template = ThingTemplate::new("ExactRoundingVehicle");
                template.add_kind_of(KindOf::Vehicle);
                logic
                    .templates
                    .insert("ExactRoundingVehicle".into(), template);

                // Compiled ThingTemplate.cpp yields (100 * 0.9) * 0.9 = 81.
                // Combining the two factors first incorrectly charges 80.
                assert_eq!(
                    logic.modified_build_cost_supplies(0, "ExactRoundingVehicle", 100),
                    81
                );
            },
        );
    }

    #[test]
    fn has_radar_honors_disable_proof_through_brownout() {
        isolated_at(
            module_path!(),
            "has_radar_honors_disable_proof_through_brownout",
            || {
                // C++ Player.cpp:3207-3213 — disable-proof van stays up when radar_disabled.
                let mut player = Player::new(0, Team::GLA, "GLA", true);
                player.add_radar(true);
                assert!(player.has_radar());
                assert_eq!(player.disable_proof_radar_count, 1);
                player.disable_radar();
                assert!(
                    player.has_radar(),
                    "Radar Van DisableProof must survive brownout"
                );
                player.remove_radar(true);
                assert!(!player.has_radar());
                assert_eq!(player.disable_proof_radar_count, 0);
                player.add_radar(false);
                player.disable_radar();
                assert!(
                    !player.has_radar(),
                    "ordinary CC radar goes dark on brownout"
                );
                player.enable_radar();
                assert!(player.has_radar());
            },
        );
    }

    #[test]
    fn research_payment_completion_and_academy_are_distinct_owned_phases() {
        let mut definition = UpgradeTemplate::new("ReceivingRadar".into());
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(
            "ReceivingRadar\nBuildCost=800\nAcademyClassify=ACT_UPGRADE_RADAR\nEnd\n",
            |ini| {
                ini.read_line()?;
                definition.parse_from_ini(ini)
            },
        )
        .unwrap();
        let mut owner = Player::new(0, Team::USA, "same", true);
        let peer = Player::new(0, Team::USA, "same", true);
        owner.resources.supplies = 1000;
        let mut economy = Default::default();
        assert!(owner.queue_upgrade(
            "ReceivingRadar",
            &Resources {
                supplies: 800,
                power: 0
            },
            UpgradeType::Player,
            &mut economy
        ));
        assert_eq!(owner.resources.supplies, 200);
        assert_eq!(owner.statistics.resources_spent(), 0);
        assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
        owner.record_upgrade_production_spending(&definition);
        assert_eq!(owner.statistics.resources_spent(), 800);
        assert!(!owner.has_unlocked_upgrade("ReceivingRadar"));
        assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
        owner
            .complete_researched_upgrade("ReceivingRadar", UpgradeType::Player);
        assert!(owner.has_unlocked_upgrade("ReceivingRadar"));
        assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
        owner.record_upgrade_production_academy(&definition, 73);
        assert_eq!(owner.academy_stats.get_upgrades_purchased(), 1);
        assert!(owner.academy_stats.has_researched_radar());
        assert_eq!(owner.statistics.resources_spent(), 800);
        assert_eq!(peer.statistics.resources_spent(), 0);
        assert_eq!(peer.academy_stats.get_upgrades_purchased(), 0);
        assert!(!peer.academy_stats.has_researched_radar());
    }

    #[test]
    fn cancelled_research_refunds_without_completed_spending_or_academy() {
        let mut owner = Player::new(0, Team::USA, "owner", true);
        owner.resources.supplies = 1000;
        let mut economy = Default::default();
        let cost = Resources {
            supplies: 800,
            power: 0,
        };
        assert!(owner.queue_upgrade(
            "Cancelled",
            &cost,
            UpgradeType::Player,
            &mut economy
        ));
        assert!(owner.cancel_queued_upgrade("Cancelled", &cost, &mut economy));
        assert_eq!(owner.resources.supplies, 1000);
        assert_eq!(owner.statistics.resources_spent(), 0);
        assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
        assert!(!owner.cancel_queued_upgrade("Cancelled", &cost, &mut economy));
        assert_eq!(owner.resources.supplies, 1000);
    }
}

/// One world's authored Rank.ini rows (C++ `TheRankInfoStore`), each granted
/// science named through that world's receiving science catalog.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuthoredRanks {
    rows: Vec<AuthoredRank>,
}

/// One `Rank` block (RankInfo.cpp: SkillPointsNeeded,
/// SciencePurchasePointsGranted, SciencesGranted).
#[derive(Debug, Clone, PartialEq)]
pub struct AuthoredRank {
    pub skill_points_needed: i32,
    pub science_purchase_points_granted: i32,
    pub sciences_granted: Vec<String>,
}

impl AuthoredRanks {
    pub fn from_rows(rows: Vec<AuthoredRank>) -> Self {
        Self { rows }
    }

    /// C++ `RankInfoStore::getRankLevelCount`.
    pub fn rank_level_count(&self) -> u32 {
        self.rows.len() as u32
    }

    /// C++ `RankInfoStore::getRankInfo(level)` (1-based).
    pub fn get(&self, level: u32) -> Option<&AuthoredRank> {
        level.checked_sub(1).and_then(|index| self.rows.get(index as usize))
    }

    /// C++ `m_levelUp`: the next rank's SkillPointsNeeded, INT_MAX at the top.
    pub fn level_up_threshold(&self, rank_level: u32) -> i32 {
        self.get(rank_level + 1).map_or(i32::MAX, |rank| rank.skill_points_needed)
    }

    /// Retail ZH Rank.ini rows, for tests that do not load the INI.
    #[cfg(test)]
    pub fn retail_fixture() -> Self {
        Self::from_rows(
            crate::game_logic::host_science_rank::RETAIL_RANK_TABLE
                .iter()
                .map(|row| AuthoredRank {
                    skill_points_needed: row.skill_points_needed,
                    science_purchase_points_granted: row.science_purchase_points_granted,
                    sciences_granted: vec![row.science_granted.to_string()],
                })
                .collect(),
        )
    }
}
