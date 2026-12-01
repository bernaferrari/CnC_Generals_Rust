//! Academy Statistics System
//!
//! Keeps track of various statistics in order to provide advice to
//! the player about how to improve playing. This system tracks player
//! behavior and provides tiered advice based on skill level.
//!
//! Based on C++ AcademyStats.cpp/h from GeneralsMD codebase.

use crate::common::time;

use super::handles::{CommandSetHandle, FrameNumber, PlayerHandle, ThingTemplateHandle};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// C++ ThePlayerList local/neutral academy counters used by advice #31/#32.
pub fn set_academy_peer_counts(local_mines: u32, neutral_vehicles_sniped: u32) {
    let system = &crate::common::common_services::common_services().system;
    system.academy_local_player_mines.store(local_mines, Ordering::Relaxed);
    system
        .academy_neutral_vehicles_sniped
        .store(neutral_vehicles_sniped, Ordering::Relaxed);
}

/// Immutable observations from the match whose advice is being displayed.
/// C++ advice #31/#32 reads that match's local and reserved-neutral players.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AcademyAdviceContext {
    pub frame: u32,
    pub use_alternate_mouse: bool,
    pub local_player_mines: u32,
    pub neutral_vehicles_sniped: u32,
}

fn maybe_choose_tip(
    info: &mut AcademyAdviceInfo,
    choosing: bool,
    remaining: &mut i32,
    max_advice_tips: usize,
    tip: &str,
    client_random: &mut crate::common::random_value::RandomState,
) {
    if choosing && *remaining > 0 {
        let rand = client_random.next_int(0, *remaining - 1);
        let limit = max_advice_tips as i32 - info.num_tips as i32;
        if rand < limit {
            info.add_tip(tip.to_string());
        }
    }
    *remaining -= 1;
}

/// Maximum number of advice tips to provide at once (C++ AcademyStats.h:39)
pub const MAX_ADVICE_TIPS: usize = 1;

/// Frames between updates (C++ AcademyStats.cpp:55)
const FRAMES_BETWEEN_UPDATES: u32 = 30;

/// Logic frames per second (C++ GameCommon.h)
const LOGICFRAMES_PER_SECOND: u32 = 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AcademyTemplateContext {
    pub dozer_command_set: CommandSetHandle,
    pub command_center_template: ThingTemplateHandle,
    pub supply_center_template: ThingTemplateHandle,
    pub supply_center_cost: u32,
}

pub type AcademyTemplateContextProvider =
    Arc<dyn Fn(PlayerHandle) -> Option<AcademyTemplateContext> + Send + Sync>;

pub fn set_academy_template_context_provider<F>(provider: F)
where
    F: Fn(PlayerHandle) -> Option<AcademyTemplateContext> + Send + Sync + 'static,
{
    *crate::common::common_services::common_services()
        .academy_template_context
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(provider));
}

pub fn clear_academy_template_context_provider() {
    *crate::common::common_services::common_services()
        .academy_template_context
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = None;
}

fn query_academy_template_context(player: PlayerHandle) -> Option<AcademyTemplateContext> {
    let provider = crate::common::common_services::common_services()
        .academy_template_context
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()?;
    provider(player)
}

/// Academy advice information structure
#[derive(Debug, Clone)]
pub struct AcademyAdviceInfo {
    /// Array of advice strings
    pub advice: [String; MAX_ADVICE_TIPS],
    /// Number of active tips
    pub num_tips: u32,
}

impl AcademyAdviceInfo {
    pub fn new() -> Self {
        Self {
            advice: Default::default(),
            num_tips: 0,
        }
    }

    pub fn add_tip(&mut self, tip: String) {
        if (self.num_tips as usize) < MAX_ADVICE_TIPS {
            self.advice[self.num_tips as usize] = tip;
            self.num_tips += 1;
        }
    }

    pub fn clear(&mut self) {
        for advice in &mut self.advice {
            advice.clear();
        }
        self.num_tips = 0;
    }
}

impl Default for AcademyAdviceInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// Academy classification types for advice categorization
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcademyClassificationType {
    None,
    UpgradeRadar,
    Superpower,
}

impl AcademyClassificationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::UpgradeRadar => "UPGRADE_RADAR",
            Self::Superpower => "SUPERPOWER",
        }
    }
}

/// Academy statistics tracker
///
/// Tracks various player behaviors and provides advice for improvement.
/// Organizes advice into three tiers: basic, intermediate, and advanced.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AcademyStats {
    /// Player this stats tracker belongs to
    #[serde(skip)]
    player: PlayerHandle,
    /// Frame number for next update
    next_update_frame: FrameNumber,
    /// Last frame any academy-relevant event was recorded
    #[serde(skip)]
    last_event_frame: FrameNumber,
    /// Whether this is the first update
    first_update: bool,
    /// Dozer command set for analysis
    #[serde(skip)]
    dozer_command_set: CommandSetHandle,
    /// Whether the side is unknown
    unknown_side: bool,
    /// Cached template base side for faction-specific advice.
    base_side: String,
    /// Command center template for this player's faction
    #[serde(skip)]
    command_center_template: ThingTemplateHandle,

    // Tier 1 (Basic advice) statistics
    spent_cash_before_building_supply_center: bool,
    supply_centers_built: u32,
    #[serde(skip)]
    supply_center_template: ThingTemplateHandle,
    supply_center_cost: u32,

    researched_radar: bool,
    peons_built: u32,
    structures_captured: u32,
    generals_points_spent: u32,
    special_powers_used: u32,
    structures_garrisoned: u32,

    idle_building_units_max_frames: u32,
    last_unit_built_frame: u32,
    drag_select_units: u32,
    upgrades_purchased: u32,

    power_out_max_frames: u32,
    oldest_power_out_frame: u32,
    had_power_last_check: bool,

    gatherers_built: u32,
    heroes_built: u32,

    // Tier 2 (Intermediate advice) statistics
    had_a_strategy_center: bool,
    chose_a_strategy_for_center: bool,
    units_entered_tunnel_network: u32,
    had_a_tunnel_network: bool,
    control_groups_used: u32,
    secondary_income_units_built: u32,
    cleared_garrisoned_buildings: u32,
    salvage_collected: u32,
    guard_ability_used_count: u32,

    // Tier 3 (Advanced advice) statistics
    double_click_attack_move_orders_given: u32,
    built_barracks_within_five_minutes: bool,
    built_war_factory_within_ten_minutes: bool,
    built_tech_structure_within_fifteen_minutes: bool,
    last_income_frame: u32,
    max_frames_between_income: u32,

    // Neutral player stats (special tracking)
    mines: u32,
    mines_cleared: u32,
    vehicles_recovered: u32,
    vehicles_sniped: u32,
    disguisable_vehicles_built: u32,
    vehicles_disguised: u32,
    firestorms_created: u32,
}

impl AcademyStats {
    /// Copy persisted counters without handles into the current session.
    pub fn snapshot(&self) -> Self {
        Self {
            player: PlayerHandle::INVALID,
            last_event_frame: 0,
            dozer_command_set: CommandSetHandle::INVALID,
            command_center_template: ThingTemplateHandle::INVALID,
            supply_center_template: ThingTemplateHandle::INVALID,
            ..self.clone()
        }
    }

    /// Create a new AcademyStats instance
    pub fn new() -> Self {
        Self {
            player: PlayerHandle::INVALID,
            next_update_frame: 0,
            last_event_frame: 0,
            first_update: true,
            dozer_command_set: CommandSetHandle::INVALID,
            unknown_side: false,
            base_side: String::new(),
            command_center_template: ThingTemplateHandle::INVALID,

            spent_cash_before_building_supply_center: false,
            supply_centers_built: 0,
            supply_center_template: ThingTemplateHandle::INVALID,
            supply_center_cost: 0,

            researched_radar: false,
            peons_built: 0,
            structures_captured: 0,
            generals_points_spent: 0,
            special_powers_used: 0,
            structures_garrisoned: 0,

            idle_building_units_max_frames: 0,
            last_unit_built_frame: 0,
            drag_select_units: 0,
            upgrades_purchased: 0,

            power_out_max_frames: 0,
            oldest_power_out_frame: 0,
            had_power_last_check: false,

            gatherers_built: 0,
            heroes_built: 0,

            had_a_strategy_center: false,
            chose_a_strategy_for_center: false,
            units_entered_tunnel_network: 0,
            had_a_tunnel_network: false,
            control_groups_used: 0,
            secondary_income_units_built: 0,
            cleared_garrisoned_buildings: 0,
            salvage_collected: 0,
            guard_ability_used_count: 0,

            double_click_attack_move_orders_given: 0,
            built_barracks_within_five_minutes: false,
            built_war_factory_within_ten_minutes: false,
            built_tech_structure_within_fifteen_minutes: false,
            last_income_frame: 0,
            max_frames_between_income: 0,

            mines: 0,
            mines_cleared: 0,
            vehicles_recovered: 0,
            vehicles_sniped: 0,
            disguisable_vehicles_built: 0,
            vehicles_disguised: 0,
            firestorms_created: 0,
        }
    }

    fn mark_event(&mut self) {
        self.last_event_frame = time::frame();
    }

    pub fn last_event_frame(&self) -> u32 {
        self.last_event_frame
    }

    /// Initialize for a specific player
    /// Based on C++ AcademyStats.cpp:78-261
    pub fn init(&mut self, player: PlayerHandle) {
        self.init_for_base_side(player, None);
    }

    pub fn init_for_base_side(&mut self, player: PlayerHandle, base_side: Option<&str>) {
        // C++ line 85-86: Set next update frame
        self.next_update_frame = time::frame() + FRAMES_BETWEEN_UPDATES;
        self.first_update = true;
        self.base_side = base_side.unwrap_or("").to_string();
        self.unknown_side = !Self::is_known_base_side(&self.base_side);

        // C++ line 90: Init the player
        self.player = player;

        // CommandSet/object discovery still belongs to GameLogic, but C++ also
        // caches template base-side data here for advice filtering.

        self.dozer_command_set = CommandSetHandle::INVALID;
        self.command_center_template = ThingTemplateHandle::INVALID;
        self.supply_center_template = ThingTemplateHandle::INVALID;

        // C++ line 147-150: Default supply center cost
        self.supply_center_cost = 1000;

        if let Some(context) = query_academy_template_context(player) {
            self.dozer_command_set = context.dozer_command_set;
            self.command_center_template = context.command_center_template;
            self.supply_center_template = context.supply_center_template;
            if context.supply_center_cost > 0 {
                self.supply_center_cost = context.supply_center_cost;
            }
        }

        // Tier 1 (Basic advice) - C++ lines 145-189
        self.spent_cash_before_building_supply_center = false;
        self.supply_centers_built = 0;
        self.researched_radar = false;
        self.peons_built = 0;
        self.structures_captured = 0;
        self.generals_points_spent = 0;
        self.special_powers_used = 0;
        self.structures_garrisoned = 0;
        self.idle_building_units_max_frames = 0;
        self.last_unit_built_frame = 0;
        self.drag_select_units = 0;
        self.upgrades_purchased = 0;
        self.power_out_max_frames = 0;
        self.oldest_power_out_frame = 0;
        self.had_power_last_check = false;
        self.gatherers_built = 0;
        self.heroes_built = 0;

        // Tier 2 (Intermediate advice) - C++ lines 195-220
        self.had_a_strategy_center = false;
        self.chose_a_strategy_for_center = false;
        self.had_a_tunnel_network = false;
        self.units_entered_tunnel_network = 0;
        self.control_groups_used = 0;
        self.secondary_income_units_built = 0;
        self.cleared_garrisoned_buildings = 0;
        self.salvage_collected = 0;
        self.guard_ability_used_count = 0;

        // Tier 3 (Advanced advice) - C++ lines 229-261
        self.double_click_attack_move_orders_given = 0;
        self.built_barracks_within_five_minutes = false;
        self.built_war_factory_within_ten_minutes = false;
        self.built_tech_structure_within_fifteen_minutes = false;
        self.last_income_frame = 0;
        self.max_frames_between_income = 0;
        self.mines = 0;
        self.mines_cleared = 0;
        self.vehicles_recovered = 0;
        self.vehicles_sniped = 0;
        self.disguisable_vehicles_built = 0;
        self.vehicles_disguised = 0;
        self.firestorms_created = 0;
    }

    fn is_known_base_side(base_side: &str) -> bool {
        base_side.eq_ignore_ascii_case("USA")
            || base_side.eq_ignore_ascii_case("America")
            || base_side.eq_ignore_ascii_case("China")
            || base_side.eq_ignore_ascii_case("GLA")
    }

    fn is_base_side(&self, expected: &str) -> bool {
        self.base_side.eq_ignore_ascii_case(expected)
            || (expected.eq_ignore_ascii_case("USA")
                && self.base_side.eq_ignore_ascii_case("America"))
    }

    pub fn set_base_side_context(&mut self, base_side: &str) {
        self.base_side = base_side.to_string();
        self.unknown_side = !Self::is_known_base_side(&self.base_side);
    }

    pub fn set_player_handle(&mut self, player: PlayerHandle) {
        self.player = player;
    }

    /// Update statistics (called periodically)
    /// Based on C++ AcademyStats.cpp:279-339
    pub fn update(&mut self) {
        self.update_from_player(0, true);
    }

    /// C++ AcademyStats::update with live money/energy.
    pub fn update_from_player(&mut self, money: u32, has_power: bool) {
        if self.unknown_side {
            return;
        }

        let now = time::frame();

        if self.next_update_frame >= now {
            self.next_update_frame = now + FRAMES_BETWEEN_UPDATES;

            if self.is_first_update() {
                if let Some(world) = crate::common::rts::player::get_player_object_world() {
                    for id in world.object_ids_for_player(self.player.value() as i32) {
                        if let Some(snap) = world.snapshot(id) {
                            self.record_production(snap.kind_of, snap.has_contain);
                        }
                    }
                }
            }

            // C++ lines 293-305: cash before supply center
            if self.supply_centers_built == 0 && !self.spent_cash_before_building_supply_center {
                if money < self.supply_center_cost {
                    self.spent_cash_before_building_supply_center = true;
                }
            }

            // C++ lines 307-331: longest power outage
            if has_power != self.had_power_last_check {
                if !has_power {
                    self.oldest_power_out_frame = now;
                } else {
                    let frames = now.saturating_sub(self.oldest_power_out_frame);
                    if frames > self.power_out_max_frames {
                        self.power_out_max_frames = frames;
                    }
                }
                self.had_power_last_check = has_power;
            }

            if self.is_first_update() {
                self.set_first_update(false);
            }
        }
    }

    /// Check if this is the first update
    pub fn is_first_update(&self) -> bool {
        self.first_update
    }

    /// Set the first update flag
    pub fn set_first_update(&mut self, set: bool) {
        self.first_update = set;
    }

    // Recording methods for various game events

    /// Record that an object was produced
    /// Based on C++ AcademyStats.cpp:342-441
    ///
    /// # Arguments
    /// * `kindof_flags` - KINDOF flags from the produced object (bitmask)
    /// * `has_tunnel_contain` - Whether object has tunnel contain module
    ///
    /// Note: Original C++ takes Object* and checks isKindOf() and getContain().
    /// We simplify by accepting pre-computed flags since Object system isn't available yet.
    pub fn record_production(&mut self, kindof_flags: u128, has_tunnel_contain: bool) {
        self.record_production_at(kindof_flags, has_tunnel_contain, time::frame());
    }

    /// Record production against the driving session's frame, retaining retail
    /// KindOf bit positions above bit 63. No ambient clock or object lookup.
    pub fn record_production_at(&mut self, kindof_flags: u128, has_tunnel_contain: bool, now: u32) {
        use crate::common::system::kind_of::KindOfMask as K;
        self.last_event_frame = now;
        // C++ lines 346-351: Track supply centers built
        if (kindof_flags & K::FS_SUPPLY_CENTER.bits()) != 0 {
            self.supply_centers_built += 1;
        }

        // C++ lines 353-357: Track dozers/workers built
        if (kindof_flags & K::DOZER.bits()) != 0 {
            self.peons_built += 1;
        }

        // C++ lines 359-376: Track military unit production idle time
        if ((kindof_flags & K::INFANTRY.bits()) != 0 || (kindof_flags & K::VEHICLE.bits()) != 0)
            && (kindof_flags & K::DOZER.bits()) == 0
            && (kindof_flags & K::HARVESTER.bits()) == 0
        {
            // How long has it been since we built our last unit?
            let idle_frames = now.wrapping_sub(self.last_unit_built_frame);

            // If it was longer than our max time, record it
            if idle_frames > self.idle_building_units_max_frames {
                self.idle_building_units_max_frames = idle_frames;
            }

            // Record the frame we built our unit
            self.last_unit_built_frame = now;
        }

        // C++ lines 378-382: Track extra gatherers built
        if (kindof_flags & K::HARVESTER.bits()) != 0 {
            self.gatherers_built += 1;
        }

        // C++ lines 384-388: Track heroes built
        if (kindof_flags & K::HERO.bits()) != 0 {
            self.heroes_built += 1;
        }

        // C++ lines 390-394: Track strategy center
        if (kindof_flags & K::FS_STRATEGY_CENTER.bits()) != 0 {
            self.had_a_strategy_center = true;
        }

        // C++ lines 396-400: Track tunnel network
        if has_tunnel_contain {
            self.had_a_tunnel_network = true;
        }

        // C++ lines 402-406: Track secondary income buildings
        if (kindof_flags & K::MONEY_HACKER.bits()) != 0
            || (kindof_flags & K::FS_BLACK_MARKET.bits()) != 0
            || (kindof_flags & K::FS_SUPPLY_DROPZONE.bits()) != 0
        {
            self.secondary_income_units_built += 1;
        }

        // C++ lines 408-415: Track barracks built within 5 minutes
        if (kindof_flags & K::FS_BARRACKS.bits()) != 0 {
            if now <= 300 * LOGICFRAMES_PER_SECOND {
                self.built_barracks_within_five_minutes = true;
            }
        }

        // C++ lines 417-424: Track war factory built within 10 minutes
        if (kindof_flags & K::FS_WARFACTORY.bits()) != 0 {
            if now <= 600 * LOGICFRAMES_PER_SECOND {
                self.built_war_factory_within_ten_minutes = true;
            }
        }

        // C++ lines 426-433: Track tech structure built within 15 minutes
        if (kindof_flags & K::FS_ADVANCED_TECH.bits()) != 0 {
            if now <= 900 * LOGICFRAMES_PER_SECOND {
                self.built_tech_structure_within_fifteen_minutes = true;
            }
        }

        // C++ lines 435-439: Track disguisable vehicles
        if (kindof_flags & K::DISGUISER.bits()) != 0 {
            self.disguisable_vehicles_built += 1;
        }
    }

    pub fn has_researched_radar(&self) -> bool {
        self.researched_radar
    }

    pub fn get_upgrades_purchased(&self) -> u32 {
        self.upgrades_purchased
    }

    pub fn get_special_powers_used(&self) -> u32 {
        self.special_powers_used
    }

    /// Record that an upgrade was purchased
    /// Based on C++ AcademyStats.cpp:444-457
    ///
    /// # Arguments
    /// * `classification_type` - The academy classification type of the upgrade
    /// * `granted` - Whether the upgrade was granted (true) or purchased (false)
    pub fn record_upgrade(
        &mut self,
        classification_type: AcademyClassificationType,
        granted: bool,
    ) {
        self.record_upgrade_at(classification_type, granted, time::frame());
    }

    /// Receiving-session equivalent of recordUpgrade, with an explicit event frame.
    pub fn record_upgrade_at(
        &mut self,
        classification_type: AcademyClassificationType,
        granted: bool,
        frame: u32,
    ) {
        self.last_event_frame = frame;

        // C++ lines 446-450: Check if this is a radar upgrade
        if classification_type == AcademyClassificationType::UpgradeRadar {
            self.researched_radar = true;
        }

        // C++ lines 452-456: Only count purchased upgrades (not granted ones)
        if !granted {
            self.upgrades_purchased += 1;
        }
    }

    /// Record that a special power was used
    /// Based on C++ AcademyStats.cpp:460-466
    ///
    /// # Arguments
    /// * `classification_type` - The academy classification type of the special power
    pub fn record_special_power_used(&mut self, classification_type: AcademyClassificationType) {
        self.mark_event();

        // C++ lines 462-465: Only count superpowers
        if classification_type == AcademyClassificationType::Superpower {
            self.special_powers_used += 1;
        }
    }

    /// Record income received
    /// Based on C++ AcademyStats.cpp:469-480
    pub fn record_income(&mut self) {
        self.mark_event();
        let now = time::frame();

        // C++ line 473: Calculate delta from last income
        let delta = if self.last_income_frame > 0 {
            now.saturating_sub(self.last_income_frame)
        } else {
            0
        };

        // C++ lines 474-477: Track max time between income
        if delta > self.max_frames_between_income {
            self.max_frames_between_income = delta;
        }

        // C++ line 479: Update last income frame
        self.last_income_frame = now;
    }

    // Simple recording methods (these increment counters)

    pub fn record_building_capture(&mut self) {
        self.mark_event();
        self.structures_captured += 1;
    }

    pub fn record_generals_points_spent(&mut self, points: i32) {
        self.mark_event();
        self.generals_points_spent += points as u32;
    }

    pub fn record_building_garrisoned(&mut self) {
        self.mark_event();
        self.structures_garrisoned += 1;
    }

    pub fn record_drag_selection(&mut self) {
        self.mark_event();
        self.drag_select_units += 1;
    }

    pub fn record_strategy_center(&mut self) {
        self.mark_event();
        self.had_a_strategy_center = true;
    }

    pub fn record_battle_plan_selected(&mut self) {
        self.mark_event();
        self.chose_a_strategy_for_center = true;
    }

    pub fn record_unit_entered_tunnel_network(&mut self) {
        self.mark_event();
        self.units_entered_tunnel_network += 1;
    }

    pub fn record_control_groups_used(&mut self) {
        self.mark_event();
        self.control_groups_used += 1;
    }

    pub fn record_cleared_garrisoned_building(&mut self) {
        self.mark_event();
        self.cleared_garrisoned_buildings += 1;
    }

    pub fn record_vehicle_disguised(&mut self) {
        self.mark_event();
        self.vehicles_disguised += 1;
    }

    pub fn record_firestorm_created(&mut self) {
        self.mark_event();
        self.firestorms_created += 1;
    }

    pub fn record_guard_ability_used(&mut self) {
        self.mark_event();
        self.guard_ability_used_count += 1;
    }

    pub fn record_salvage_collected(&mut self) {
        self.mark_event();
        self.salvage_collected += 1;
    }

    pub fn record_double_click_attack_move_order_given(&mut self) {
        self.mark_event();
        self.double_click_attack_move_orders_given += 1;
    }

    pub fn record_mine_cleared(&mut self) {
        self.mark_event();
        self.mines_cleared += 1;
    }

    // Methods for neutral player tracking

    pub fn record_vehicle_sniped(&mut self) {
        self.mark_event();
        self.vehicles_sniped += 1;
    }

    pub fn get_vehicles_sniped(&self) -> u32 {
        self.vehicles_sniped
    }

    pub fn record_mine(&mut self) {
        self.mark_event();
        self.mines += 1;
    }

    pub fn get_mines(&self) -> u32 {
        self.mines
    }

    // Query methods

    pub fn get_player(&self) -> PlayerHandle {
        self.player
    }

    pub fn had_a_supply_center(&self) -> bool {
        self.supply_centers_built > 0
    }

    pub fn get_command_center_template(&self) -> ThingTemplateHandle {
        self.command_center_template
    }

    /// Calculate and provide academy advice based on player statistics
    /// Based on C++ AcademyStats.cpp:1034-1082
    pub fn calculate_academy_advice(
        &self,
        info: &mut AcademyAdviceInfo,
        client_random: &mut crate::common::random_value::RandomState,
    ) -> bool {
        self.calculate_academy_advice_with_context(
            info,
            client_random,
            AcademyAdviceContext {
                frame: time::frame(),
                use_alternate_mouse: crate::common::global_data::read_safe()
                    .map(|data| data.use_alternate_mouse)
                    .unwrap_or(false),
                local_player_mines: crate::common::common_services::common_services()
                    .system
                    .academy_local_player_mines
                    .load(Ordering::Relaxed),
                neutral_vehicles_sniped: crate::common::common_services::common_services()
                    .system
                    .academy_neutral_vehicles_sniped
                    .load(Ordering::Relaxed),
            },
        )
    }

    /// Evaluate the original advice tiers using observations from one receiver.
    pub fn calculate_academy_advice_with_context(
        &self,
        info: &mut AcademyAdviceInfo,
        client_random: &mut crate::common::random_value::RandomState,
        context: AcademyAdviceContext,
    ) -> bool {
        // C++ lines 1044-1047: Early exit for unknown side
        if self.unknown_side {
            return false;
        }

        // C++ lines 1049-1063: Initialize advice info
        info.clear();
        for _advice in &mut info.advice.iter_mut() {
            // C++ line 1062: Build header for each string (empty for now, would be "\n\n")
        }

        // C++ lines 1065-1078: Evaluate all tiers progressively
        self.evaluate_tier1_advice(info, -1, context.frame, client_random);

        if (info.num_tips as usize) < MAX_ADVICE_TIPS {
            self.evaluate_tier2_advice(info, -1, client_random);

            if (info.num_tips as usize) < MAX_ADVICE_TIPS {
                self.evaluate_tier3_advice(info, -1, context, client_random);
            }
        }

        // C++ line 1081: Return whether we have any advice to give
        info.num_tips > 0
    }

    // Private helper methods for advice evaluation

    /// Evaluate tier 1 (basic) advice
    /// Based on C++ AcademyStats.cpp:483-705
    fn evaluate_tier1_advice(
        &self,
        info: &mut AcademyAdviceInfo,
        num_available_tips: i32,
        now: u32,
        client_random: &mut crate::common::random_value::RandomState,
    ) {
        let max_advice_tips = MAX_ADVICE_TIPS;
        let mut remaining = num_available_tips;
        let choosing = num_available_tips != -1;
        let mut available_tips = 0;

        if self.spent_cash_before_building_supply_center {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:BuildSupplyCenterEarlier",
                client_random,
            );
        }
        if !self.researched_radar {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:TryBuildingRadar",
                client_random,
            );
        }
        if self.peons_built < 2 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:BuildMorePeons",
                client_random,
            );
        }
        if self.structures_captured == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:TryCapturingStructures",
                client_random,
            );
        }
        if self.generals_points_spent == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:SpendGeneralsPoints",
                client_random,
            );
        }
        if self.special_powers_used == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:TryUsingSuperweapons",
                client_random,
            );
        }
        if self.structures_garrisoned == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:TryGarrisoningAStructure",
                client_random,
            );
        }
        let idle_frames = now.saturating_sub(self.last_unit_built_frame);
        let mut max_idle = self.idle_building_units_max_frames;
        if idle_frames > max_idle {
            max_idle = idle_frames;
        }
        if max_idle > 300 * LOGICFRAMES_PER_SECOND || self.last_unit_built_frame == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:IdleBuildingUnits",
                client_random,
            );
        }
        if self.drag_select_units == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:TryDragSelectingUnits",
                client_random,
            );
        }
        if self.upgrades_purchased == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:ResearchUpgrades",
                client_random,
            );
        }
        let mut max_power_out = self.power_out_max_frames;
        if !self.had_power_last_check {
            let frames = now.saturating_sub(self.oldest_power_out_frame);
            if frames > max_power_out {
                max_power_out = frames;
            }
        }
        if max_power_out > 600 * LOGICFRAMES_PER_SECOND {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:RanOutOfPower",
                client_random,
            );
        }
        if self.gatherers_built == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:BuildMoreGatherers",
                client_random,
            );
        }
        if self.heroes_built == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut remaining,
                max_advice_tips,
                "ACADEMY:BuildAHero",
                client_random,
            );
        }

        if !choosing && available_tips > 0 {
            self.evaluate_tier1_advice(info, available_tips, now, client_random);
        }
    }

    /// Evaluate tier 2 (intermediate) advice
    /// Based on C++ AcademyStats.cpp:708-851
    fn evaluate_tier2_advice(&self, info: &mut AcademyAdviceInfo, num_available_tips: i32, client_random: &mut crate::common::random_value::RandomState) {
        let max_advice_tips = MAX_ADVICE_TIPS;
        let mut _num_available = num_available_tips;
        let choosing = num_available_tips != -1;
        let mut available_tips = 0;

        // C++ lines 723-735: Advice #15 - Select a strategy center battle plan
        if self.had_a_strategy_center && !self.chose_a_strategy_for_center {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:PickStrategyCenterPlan".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 737-749: Advice #16 - Use tunnel network
        if self.had_a_tunnel_network && self.units_entered_tunnel_network == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:UseTunnelNetwork".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 751-763: Advice #17 - Use control groups
        if self.control_groups_used == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:UseControlGroups".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 765-777: Advice #18 - Build secondary income buildings
        if self.secondary_income_units_built == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:UseSecondaryIncomeMethods".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 779-791: Advice #19 - Clear garrisoned buildings
        if self.cleared_garrisoned_buildings == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:ClearBuildings".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 793-808: Advice #20 - Pick up salvage (GLA only)
        if self.is_base_side("GLA") && self.salvage_collected == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:PickUpSalvage".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 810-822: Advice #21 - Use guard ability
        if self.guard_ability_used_count == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:UseGuardAbility".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 824-836: Advice #22 - Build multiple supply centers
        if self.supply_centers_built < 2 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:MultipleSupplyCenters".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 844-849: Recursive call to randomly choose if we were just counting
        if !choosing && available_tips > 0 {
            self.evaluate_tier2_advice(info, available_tips, client_random);
        }
    }

    /// Evaluate tier 3 (advanced) advice
    /// Based on C++ AcademyStats.cpp:854-1031
    fn evaluate_tier3_advice(
        &self,
        info: &mut AcademyAdviceInfo,
        num_available_tips: i32,
        context: AcademyAdviceContext,
        client_random: &mut crate::common::random_value::RandomState,
    ) {
        let max_advice_tips = MAX_ADVICE_TIPS;
        let mut _num_available = num_available_tips;
        let choosing = num_available_tips != -1;
        let mut available_tips = 0;
        let now = context.frame;

        // C++ lines 871-883: Advice #25 - Use alternate mouse interface
        if !context.use_alternate_mouse {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:AlternateMouseInterface",
                client_random,
            );
        }

        // C++ lines 885-897: Advice #26
        if self.double_click_attack_move_orders_given == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:DoubleClickAttackMoveGuard",
                client_random,
            );
        }

        // C++ lines 899-911: Advice #27
        if !self.built_barracks_within_five_minutes {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:BuildBarracksSooner",
                client_random,
            );
        }

        // C++ lines 913-925: Advice #28
        if !self.built_war_factory_within_ten_minutes {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:BuildWarFactorySooner",
                client_random,
            );
        }

        // C++ lines 927-939: Advice #29
        if !self.built_tech_structure_within_fifteen_minutes {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:BuildTechStructureSooner",
                client_random,
            );
        }

        // C++ lines 941-958: Advice #30
        let delta = now.saturating_sub(self.last_income_frame);
        let mut max_between_income = self.max_frames_between_income;
        if delta > max_between_income {
            max_between_income = delta;
        }
        if max_between_income > LOGICFRAMES_PER_SECOND * 120 || self.last_income_frame == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:NoIncome",
                client_random,
            );
        }

        // C++ lines 960-972: Advice #31
        if context.local_player_mines > 0 && self.mines_cleared == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:NoIncome",
                client_random,
            );
        }

        // C++ lines 974-989: Advice #32
        if context.neutral_vehicles_sniped > 0 && self.vehicles_recovered == 0 {
            available_tips += 1;
            maybe_choose_tip(
                info,
                choosing,
                &mut _num_available,
                max_advice_tips,
                "ACADEMY:UnmannedVehicles",
                client_random,
            );
        }

        // C++ lines 991-1006: Advice #33 - Use disguise ability
        if self.disguisable_vehicles_built > 0 && self.vehicles_disguised == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:DisguisedUnits".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 1008-1023: Advice #35 - Create firestorms (China only)
        if self.is_base_side("China") && self.firestorms_created == 0 {
            available_tips += 1;
            if choosing && (info.num_tips as usize) < max_advice_tips {
                info.add_tip("ACADEMY:Firestorm".to_string());
            }
            _num_available -= 1;
        }

        // C++ lines 1025-1030: Recursive call to randomly choose if we were just counting
        if !choosing && available_tips > 0 {
            self.evaluate_tier3_advice(info, available_tips, context, client_random);
        }
    }
}

impl Default for AcademyStats {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "academy_advice_context_tests.rs"]
mod advice_context_tests;

// Serialization support (for save/load functionality)
// Based on C++ AcademyStats.cpp:1087-1245

impl AcademyStats {
    pub fn crc(&self) -> u32 {
        let serialized = self.serialize();
        crc32(&serialized)
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut data = Vec::new();
        let version: u8 = 2;

        // Version header
        data.extend_from_slice(&version.to_le_bytes());

        // Core state
        data.extend_from_slice(&self.next_update_frame.to_le_bytes());
        data.extend_from_slice(&(self.first_update as u8).to_le_bytes());
        data.extend_from_slice(&(self.unknown_side as u8).to_le_bytes());
        data.extend_from_slice(&(self.base_side.len() as u32).to_le_bytes());
        data.extend_from_slice(self.base_side.as_bytes());

        // Tier 1 (Basic advice)
        data.extend_from_slice(
            &(self.spent_cash_before_building_supply_center as u8).to_le_bytes(),
        );
        data.extend_from_slice(&self.supply_centers_built.to_le_bytes());
        data.extend_from_slice(&self.supply_center_cost.to_le_bytes());
        data.extend_from_slice(&(self.researched_radar as u8).to_le_bytes());
        data.extend_from_slice(&self.peons_built.to_le_bytes());
        data.extend_from_slice(&self.structures_captured.to_le_bytes());
        data.extend_from_slice(&self.generals_points_spent.to_le_bytes());
        data.extend_from_slice(&self.special_powers_used.to_le_bytes());
        data.extend_from_slice(&self.structures_garrisoned.to_le_bytes());
        data.extend_from_slice(&self.idle_building_units_max_frames.to_le_bytes());
        data.extend_from_slice(&self.last_unit_built_frame.to_le_bytes());
        data.extend_from_slice(&self.drag_select_units.to_le_bytes());
        data.extend_from_slice(&self.upgrades_purchased.to_le_bytes());
        data.extend_from_slice(&self.power_out_max_frames.to_le_bytes());
        data.extend_from_slice(&self.oldest_power_out_frame.to_le_bytes());
        data.extend_from_slice(&(self.had_power_last_check as u8).to_le_bytes());
        data.extend_from_slice(&self.gatherers_built.to_le_bytes());
        data.extend_from_slice(&self.heroes_built.to_le_bytes());

        // Tier 2 (Intermediate advice)
        data.extend_from_slice(&(self.had_a_strategy_center as u8).to_le_bytes());
        data.extend_from_slice(&(self.chose_a_strategy_for_center as u8).to_le_bytes());
        data.extend_from_slice(&self.units_entered_tunnel_network.to_le_bytes());
        data.extend_from_slice(&(self.had_a_tunnel_network as u8).to_le_bytes());
        data.extend_from_slice(&self.control_groups_used.to_le_bytes());
        data.extend_from_slice(&self.secondary_income_units_built.to_le_bytes());
        data.extend_from_slice(&self.cleared_garrisoned_buildings.to_le_bytes());
        data.extend_from_slice(&self.salvage_collected.to_le_bytes());
        data.extend_from_slice(&self.guard_ability_used_count.to_le_bytes());

        // Tier 3 (Advanced advice)
        data.extend_from_slice(&self.double_click_attack_move_orders_given.to_le_bytes());
        data.extend_from_slice(&(self.built_barracks_within_five_minutes as u8).to_le_bytes());
        data.extend_from_slice(&(self.built_war_factory_within_ten_minutes as u8).to_le_bytes());
        data.extend_from_slice(
            &(self.built_tech_structure_within_fifteen_minutes as u8).to_le_bytes(),
        );
        data.extend_from_slice(&self.last_income_frame.to_le_bytes());
        data.extend_from_slice(&self.max_frames_between_income.to_le_bytes());

        // Neutral player stats
        data.extend_from_slice(&self.mines.to_le_bytes());
        data.extend_from_slice(&self.mines_cleared.to_le_bytes());
        data.extend_from_slice(&self.vehicles_recovered.to_le_bytes());
        data.extend_from_slice(&self.vehicles_sniped.to_le_bytes());
        data.extend_from_slice(&self.disguisable_vehicles_built.to_le_bytes());
        data.extend_from_slice(&self.vehicles_disguised.to_le_bytes());
        data.extend_from_slice(&self.firestorms_created.to_le_bytes());

        data
    }

    pub fn deserialize(&mut self, data: &[u8]) {
        if data.len() < 2 {
            return;
        }

        let mut offset = 0;

        // Version header
        let version = data[offset];
        offset += 1;
        if version < 1 {
            return;
        }

        // Helper to read u32
        let read_u32 = |data: &[u8], off: &mut usize| -> u32 {
            if *off + 4 > data.len() {
                *off = data.len();
                return 0;
            }
            let val =
                u32::from_le_bytes([data[*off], data[*off + 1], data[*off + 2], data[*off + 3]]);
            *off += 4;
            val
        };

        let read_bool = |data: &[u8], off: &mut usize| -> bool {
            if *off >= data.len() {
                return false;
            }
            let val = data[*off] != 0;
            *off += 1;
            val
        };

        // Core state
        self.next_update_frame = read_u32(data, &mut offset);
        self.first_update = read_bool(data, &mut offset);
        self.unknown_side = read_bool(data, &mut offset);
        if version >= 2 {
            let len = read_u32(data, &mut offset) as usize;
            if offset + len <= data.len() {
                self.base_side = String::from_utf8_lossy(&data[offset..offset + len]).into_owned();
                offset += len;
            } else {
                self.base_side.clear();
                offset = data.len();
            }
        } else {
            self.base_side.clear();
        }

        // Tier 1
        self.spent_cash_before_building_supply_center = read_bool(data, &mut offset);
        self.supply_centers_built = read_u32(data, &mut offset);
        self.supply_center_cost = read_u32(data, &mut offset);
        self.researched_radar = read_bool(data, &mut offset);
        self.peons_built = read_u32(data, &mut offset);
        self.structures_captured = read_u32(data, &mut offset);
        self.generals_points_spent = read_u32(data, &mut offset);
        self.special_powers_used = read_u32(data, &mut offset);
        self.structures_garrisoned = read_u32(data, &mut offset);
        self.idle_building_units_max_frames = read_u32(data, &mut offset);
        self.last_unit_built_frame = read_u32(data, &mut offset);
        self.drag_select_units = read_u32(data, &mut offset);
        self.upgrades_purchased = read_u32(data, &mut offset);
        self.power_out_max_frames = read_u32(data, &mut offset);
        self.oldest_power_out_frame = read_u32(data, &mut offset);
        self.had_power_last_check = read_bool(data, &mut offset);
        self.gatherers_built = read_u32(data, &mut offset);
        self.heroes_built = read_u32(data, &mut offset);

        // Tier 2
        self.had_a_strategy_center = read_bool(data, &mut offset);
        self.chose_a_strategy_for_center = read_bool(data, &mut offset);
        self.units_entered_tunnel_network = read_u32(data, &mut offset);
        self.had_a_tunnel_network = read_bool(data, &mut offset);
        self.control_groups_used = read_u32(data, &mut offset);
        self.secondary_income_units_built = read_u32(data, &mut offset);
        self.cleared_garrisoned_buildings = read_u32(data, &mut offset);
        self.salvage_collected = read_u32(data, &mut offset);
        self.guard_ability_used_count = read_u32(data, &mut offset);

        // Tier 3
        self.double_click_attack_move_orders_given = read_u32(data, &mut offset);
        self.built_barracks_within_five_minutes = read_bool(data, &mut offset);
        self.built_war_factory_within_ten_minutes = read_bool(data, &mut offset);
        self.built_tech_structure_within_fifteen_minutes = read_bool(data, &mut offset);
        self.last_income_frame = read_u32(data, &mut offset);
        self.max_frames_between_income = read_u32(data, &mut offset);

        // Neutral player stats
        self.mines = read_u32(data, &mut offset);
        self.mines_cleared = read_u32(data, &mut offset);
        self.vehicles_recovered = read_u32(data, &mut offset);
        self.vehicles_sniped = read_u32(data, &mut offset);
        self.disguisable_vehicles_built = read_u32(data, &mut offset);
        self.vehicles_disguised = read_u32(data, &mut offset);
        self.firestorms_created = read_u32(data, &mut offset);
    }

    pub fn load_post_process(&mut self) {}
}

#[cfg(test)]
mod tests {
    fn with_services<R>(f: impl FnOnce() -> R) -> R {
        let services = std::sync::Arc::new(crate::common::common_services::CommonServices::new());
        crate::common::common_services::with_common_services(&services, f)
    }

    use super::*;

    #[test]
    fn test_academy_stats_creation() {
        let stats = AcademyStats::new();

        assert!(stats.is_first_update());
        assert_eq!(stats.get_vehicles_sniped(), 0);
        assert_eq!(stats.get_mines(), 0);
        assert!(!stats.had_a_supply_center());
    }

    #[test]
    fn test_academy_stats_init() {
        with_services(|| {
            clear_academy_template_context_provider();
            let mut stats = AcademyStats::new();
            let player = PlayerHandle::new(1);

            stats.init(player);

            assert_eq!(stats.get_player(), player);
            assert!(stats.is_first_update());
            assert_eq!(stats.supply_centers_built, 0);
            assert_eq!(stats.supply_center_cost, 1000);
            assert!(!stats.researched_radar);
            assert_eq!(stats.peons_built, 0);
        });
    }

    #[test]
    fn test_academy_stats_uses_template_context_provider() {
        with_services(|| {
            let player = PlayerHandle::new(7);
            set_academy_template_context_provider(move |handle| {
                (handle == player).then_some(AcademyTemplateContext {
                    dozer_command_set: CommandSetHandle::new(11),
                    command_center_template: ThingTemplateHandle::new(12),
                    supply_center_template: ThingTemplateHandle::new(13),
                    supply_center_cost: 1500,
                })
            });

            let mut stats = AcademyStats::new();
            stats.init_for_base_side(player, Some("China"));

            assert_eq!(stats.dozer_command_set, CommandSetHandle::new(11));
            assert_eq!(stats.command_center_template, ThingTemplateHandle::new(12));
            assert_eq!(stats.supply_center_template, ThingTemplateHandle::new(13));
            assert_eq!(stats.supply_center_cost, 1500);
            assert!(!stats.unknown_side);

            clear_academy_template_context_provider();
        });
    }

    #[test]
    fn test_academy_stats_recording() {
        let mut stats = AcademyStats::new();

        // Test basic recording
        stats.record_building_capture();
        assert_eq!(stats.structures_captured, 1);

        stats.record_generals_points_spent(5);
        assert_eq!(stats.generals_points_spent, 5);

        stats.record_vehicle_sniped();
        assert_eq!(stats.get_vehicles_sniped(), 1);

        stats.record_mine();
        assert_eq!(stats.get_mines(), 1);

        stats.record_building_garrisoned();
        assert_eq!(stats.structures_garrisoned, 1);

        stats.record_drag_selection();
        assert_eq!(stats.drag_select_units, 1);
    }

    #[test]
    fn test_production_tracking() {
        let mut stats = AcademyStats::new();

        // Supply center
        let KINDOF_FS_SUPPLY_CENTER =
            crate::common::system::kind_of::KindOfMask::FS_SUPPLY_CENTER.bits();
        stats.record_production(KINDOF_FS_SUPPLY_CENTER, false);
        assert_eq!(stats.supply_centers_built, 1);
        assert!(stats.had_a_supply_center());

        // Dozer
        let KINDOF_DOZER = crate::common::system::kind_of::KindOfMask::DOZER.bits();
        stats.record_production(KINDOF_DOZER, false);
        assert_eq!(stats.peons_built, 1);

        // Hero
        let KINDOF_HERO = crate::common::system::kind_of::KindOfMask::HERO.bits();
        stats.record_production(KINDOF_HERO, false);
        assert_eq!(stats.heroes_built, 1);
    }

    #[test]
    fn production_uses_retail_high_bits_and_explicit_frame() {
        use crate::common::system::kind_of::KindOfMask as K;
        let mut stats = AcademyStats::new();
        stats.record_production_at(
            K::FS_SUPPLY_CENTER.bits()
                | K::DOZER.bits()
                | K::FS_BARRACKS.bits()
                | K::DISGUISER.bits(),
            false,
            9000,
        );
        assert_eq!(stats.supply_centers_built, 1);
        assert_eq!(stats.peons_built, 1);
        assert_eq!(stats.disguisable_vehicles_built, 1);
        assert!(stats.built_barracks_within_five_minutes);
        assert!(!stats.had_a_tunnel_network);
        stats.record_production_at(K::INFANTRY.bits(), true, 9100);
        assert!(stats.had_a_tunnel_network);
        assert_eq!(stats.idle_building_units_max_frames, 9100);
        assert_eq!(stats.last_unit_built_frame, 9100);
        let mut late = AcademyStats::new();
        late.record_production_at(K::FS_BARRACKS.bits(), false, 9001);
        assert!(!late.built_barracks_within_five_minutes);
        let mut restored = AcademyStats::new();
        restored.deserialize(&stats.serialize());
        restored.record_production_at(K::INFANTRY.bits(), false, 9200);
        stats.record_production_at(K::INFANTRY.bits(), false, 9200);
        assert_eq!(restored.serialize(), stats.serialize());
    }

    #[test]
    fn test_upgrade_recording() {
        let mut stats = AcademyStats::new();

        // Record radar upgrade
        stats.record_upgrade(AcademyClassificationType::UpgradeRadar, false);
        assert!(stats.researched_radar);
        assert_eq!(stats.upgrades_purchased, 1);

        // Record granted upgrade (shouldn't count as purchased)
        stats.record_upgrade(AcademyClassificationType::None, true);
        assert_eq!(stats.upgrades_purchased, 1);

        // Record normal upgrade
        stats.record_upgrade(AcademyClassificationType::None, false);
        assert_eq!(stats.upgrades_purchased, 2);
    }

    #[test]
    fn test_special_power_recording() {
        let mut stats = AcademyStats::new();

        // Record superpower
        stats.record_special_power_used(AcademyClassificationType::Superpower);
        assert_eq!(stats.special_powers_used, 1);

        // Record non-superpower (shouldn't count)
        stats.record_special_power_used(AcademyClassificationType::None);
        assert_eq!(stats.special_powers_used, 1);
    }

    #[test]
    fn test_income_tracking() {
        let mut stats = AcademyStats::new();

        time::advance();
        stats.record_income();
        assert!(stats.last_income_frame > 0);

        // Simulate time passing
        time::advance();
        time::advance();
        stats.record_income();

        // Should have tracked the gap
        assert!(stats.max_frames_between_income > 0);
    }

    #[test]
    fn test_tier2_tracking() {
        let mut stats = AcademyStats::new();

        stats.record_strategy_center();
        assert!(stats.had_a_strategy_center);

        stats.record_battle_plan_selected();
        assert!(stats.chose_a_strategy_for_center);

        stats.record_unit_entered_tunnel_network();
        assert_eq!(stats.units_entered_tunnel_network, 1);

        stats.record_control_groups_used();
        assert_eq!(stats.control_groups_used, 1);

        stats.record_cleared_garrisoned_building();
        assert_eq!(stats.cleared_garrisoned_buildings, 1);
    }

    #[test]
    fn test_tier3_tracking() {
        let mut stats = AcademyStats::new();

        stats.record_double_click_attack_move_order_given();
        assert_eq!(stats.double_click_attack_move_orders_given, 1);

        stats.record_mine_cleared();
        assert_eq!(stats.mines_cleared, 1);

        stats.record_vehicle_disguised();
        assert_eq!(stats.vehicles_disguised, 1);

        stats.record_firestorm_created();
        assert_eq!(stats.firestorms_created, 1);
    }

    #[test]
    fn test_advice_generation() {
        let stats = AcademyStats::new();
        let mut info = AcademyAdviceInfo::new();
        let mut client_random = crate::common::random_value::RandomState::default();

        // New player should get advice
        let has_advice = stats.calculate_academy_advice(&mut info, &mut client_random);
        assert!(has_advice);
        assert!(info.num_tips > 0);
    }

    #[test]
    fn test_tier1_advice_peons() {
        let mut stats = AcademyStats::new();
        stats.unknown_side = false;
        let mut info = AcademyAdviceInfo::new();

        // Should get advice about building peons
        stats.evaluate_tier1_advice(&mut info, -1, time::frame(), &mut Default::default());

        // Should have at least one tip
        assert!(info.num_tips > 0);
    }

    #[test]
    fn test_tier2_advice_control_groups() {
        let mut stats = AcademyStats::new();
        stats.unknown_side = false;
        let mut info = AcademyAdviceInfo::new();
        let mut client_random = crate::common::random_value::RandomState::default();

        // Should get advice about using control groups
        stats.evaluate_tier2_advice(&mut info, -1, &mut client_random);

        assert!(info.num_tips > 0);
    }

    #[test]
    fn test_tier3_advice_timing() {
        let mut stats = AcademyStats::new();
        stats.unknown_side = false;
        let mut info = AcademyAdviceInfo::new();
        let mut client_random = crate::common::random_value::RandomState::default();

        // Should get advice about building barracks sooner
        stats.evaluate_tier3_advice(
            &mut info,
            -1,
            AcademyAdviceContext {
                frame: time::frame(),
                ..Default::default()
            },
            &mut client_random,
        );

        assert!(info.num_tips > 0);
    }

    #[test]
    fn test_academy_advice_info() {
        let mut info = AcademyAdviceInfo::new();

        assert_eq!(info.num_tips, 0);

        info.add_tip("Test advice".to_string());
        assert_eq!(info.num_tips, 1);
        assert_eq!(info.advice[0], "Test advice");

        info.clear();
        assert_eq!(info.num_tips, 0);
        assert!(info.advice[0].is_empty());
    }

    #[test]
    fn test_academy_classification_type() {
        assert_eq!(AcademyClassificationType::None.as_str(), "NONE");
        assert_eq!(
            AcademyClassificationType::UpgradeRadar.as_str(),
            "UPGRADE_RADAR"
        );
        assert_eq!(AcademyClassificationType::Superpower.as_str(), "SUPERPOWER");
    }

    #[test]
    fn test_serialization_stubs() {
        let mut stats = AcademyStats::new();
        stats.init_for_base_side(PlayerHandle::new(1), Some("China"));
        stats.record_building_capture();

        // Test CRC
        assert_ne!(stats.crc(), 0);

        // Test serialize
        let data = stats.serialize();
        assert!(!data.is_empty());

        let mut loaded = AcademyStats::new();
        loaded.deserialize(&data);
        assert_eq!(loaded.base_side, "China");
        assert_eq!(loaded.structures_captured, 1);

        // Test load_post_process doesn't crash
        loaded.load_post_process();
    }

    #[test]
    fn test_unknown_side_no_advice() {
        let mut stats = AcademyStats::new();
        stats.unknown_side = true;

        let mut info = AcademyAdviceInfo::new();
        let mut client_random = crate::common::random_value::RandomState::default();
        let has_advice = stats.calculate_academy_advice(&mut info, &mut client_random);

        // Unknown side should not generate advice
        assert!(!has_advice);
        assert_eq!(info.num_tips, 0);
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFFFFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB88320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}
