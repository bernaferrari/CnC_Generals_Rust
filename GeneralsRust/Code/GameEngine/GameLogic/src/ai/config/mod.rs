//! Authored AI definitions, separated from per-match AI orchestration.
//! C++ AI.cpp TAiData/SkillSet/AISideInfo; mutations require the owning AI borrow.
use super::Real;
use crate::build_list_info::BuildListInfo;
mod snapshot;

// Parsed side definitions already own all five skill sets. AIPlayer.cpp:2963
// consumes only the populated prefix of each set.
pub(crate) use game_engine::common::ini::AiSideInfo;

// AI side build list
#[derive(Debug, Clone)]
pub(crate) struct AiSideBuildList {
    pub(crate) side: String,
    pub(crate) build_list: Option<Box<BuildListInfo>>,
}

impl AiSideBuildList {
}

// AI configuration data
#[derive(Debug, Clone)]
pub(crate) struct AiData {
    pub(crate) structure_seconds: Real,
    pub(crate) team_seconds: Real,
    pub(crate) resources_wealthy: i32,
    pub(crate) resources_poor: i32,
    pub(crate) force_idle_frames_count: u32,
    pub(crate) structures_wealthy_mod: Real,
    pub(crate) team_wealthy_mod: Real,
    pub(crate) structures_poor_mod: Real,
    pub(crate) team_poor_mod: Real,
    pub(crate) team_resources_to_build: Real,
    pub(crate) guard_inner_modifier_ai: Real,
    pub(crate) guard_outer_modifier_ai: Real,
    pub(crate) guard_inner_modifier_human: Real,
    pub(crate) guard_outer_modifier_human: Real,
    pub(crate) guard_chase_unit_frames: u32,
    pub(crate) guard_enemy_scan_rate: u32,
    pub(crate) guard_enemy_return_scan_rate: u32,
    pub(crate) wall_height: Real,
    pub(crate) alert_range_modifier: Real,
    pub(crate) aggressive_range_modifier: Real,
    pub(crate) attack_priority_distance_modifier: Real,
    pub(crate) skirmish_group_fudge_value: Real,
    pub(crate) max_recruit_distance: Real,
    pub(crate) skirmish_base_defense_extra_distance: Real,
    pub(crate) repulsed_distance: Real,
    pub(crate) enable_repulsors: bool,
    pub(crate) force_skirmish_ai: bool,
    pub(crate) rotate_skirmish_bases: bool,
    pub(crate) attack_uses_line_of_sight: bool,
    pub(crate) attack_ignore_insignificant_buildings: bool,
    pub(crate) min_infantry_for_group: i32,
    pub(crate) min_vehicles_for_group: i32,
    pub(crate) min_distance_for_group: Real,
    pub(crate) distance_requires_group: Real,
    pub(crate) min_clump_density: Real,
    pub(crate) infantry_pathfind_diameter: i32,
    pub(crate) vehicle_pathfind_diameter: i32,
    pub(crate) rebuild_delay_seconds: i32,
    pub(crate) supply_center_safe_radius: Real,
    pub(crate) ai_dozer_bored_radius_modifier: Real,
    pub(crate) ai_crushes_infantry: bool,
    pub(crate) max_retaliate_distance: Real,
    pub(crate) retaliate_friends_radius: Real,
    pub(crate) side_info: Vec<AiSideInfo>,
    pub(crate) side_build_lists: Vec<AiSideBuildList>,
}

impl Default for AiData {
    fn default() -> Self {
        Self {
            structure_seconds: 0.0,
            team_seconds: 0.0,
            resources_wealthy: 0,
            resources_poor: 0,
            force_idle_frames_count: 1,
            structures_wealthy_mod: 0.0,
            team_wealthy_mod: 0.0,
            structures_poor_mod: 0.0,
            team_poor_mod: 0.0,
            team_resources_to_build: 0.0,
            guard_inner_modifier_ai: 0.0,
            guard_outer_modifier_ai: 0.0,
            guard_inner_modifier_human: 0.0,
            guard_outer_modifier_human: 0.0,
            guard_chase_unit_frames: 0,
            guard_enemy_scan_rate: 15,        // LOGICFRAMES_PER_SECOND/2
            guard_enemy_return_scan_rate: 30, // LOGICFRAMES_PER_SECOND
            wall_height: 0.0,
            alert_range_modifier: 0.0,
            aggressive_range_modifier: 0.0,
            attack_priority_distance_modifier: 0.0,
            skirmish_group_fudge_value: 0.0,
            max_recruit_distance: 0.0,
            skirmish_base_defense_extra_distance: 0.0,
            repulsed_distance: 0.0,
            enable_repulsors: false,
            force_skirmish_ai: false,
            rotate_skirmish_bases: false,
            attack_uses_line_of_sight: true,
            attack_ignore_insignificant_buildings: false,
            min_infantry_for_group: 3,
            min_vehicles_for_group: 4,
            min_distance_for_group: 100.0,
            distance_requires_group: 0.0,
            min_clump_density: 0.5,
            infantry_pathfind_diameter: 6,
            vehicle_pathfind_diameter: 6,
            rebuild_delay_seconds: 10,
            supply_center_safe_radius: 250.0,
            ai_dozer_bored_radius_modifier: 2.0,
            ai_crushes_infantry: true,
            max_retaliate_distance: 210.0,
            retaliate_friends_radius: 120.0,
            side_info: Vec::new(),
            side_build_lists: Vec::new(),
        }
    }
}

impl AiData {
}
