use super::{AiData, AiSideBuildList};
use crate::{
    build_list_info::BuildListInfo,
    common::{Coord2D, Coord3D},
};
use game_engine::common::ini::{
    AIData as IniAIData, AiSideBuildList as IniAiSideBuildList, BuildListEntry as IniBuildListEntry,
};

fn convert_build_list_entry(entry: &IniBuildListEntry) -> BuildListInfo {
    let mut info = BuildListInfo::new();
    info.set_building_name(entry.building_name.as_str().into());
    info.set_template_name(entry.template_name.as_str().into());
    info.set_location(Coord3D::new(entry.location.0, entry.location.1, 0.0));
    info.set_rally_offset(Coord2D::new(
        entry.rally_point_offset.0,
        entry.rally_point_offset.1,
    ));
    info.set_angle(entry.angle_radians);
    info.set_initially_built(entry.initially_built);
    info.set_automatic_build(entry.automatically_build);
    if entry.rebuilds < 0 {
        info.set_num_rebuilds(0);
    } else {
        info.set_num_rebuilds(entry.rebuilds as u32);
    }
    info
}

fn convert_build_list(entries: &[IniBuildListEntry]) -> Option<Box<BuildListInfo>> {
    let mut next: Option<Box<BuildListInfo>> = None;
    for entry in entries.iter().rev() {
        let mut info = convert_build_list_entry(entry);
        info.set_next_build_list_boxed(next);
        next = Some(Box::new(info));
    }
    next
}

fn convert_side_build_list(src: &IniAiSideBuildList) -> AiSideBuildList {
    let mut build_list = AiSideBuildList::new(src.side.clone());
    build_list.build_list = convert_build_list(&src.entries);
    build_list
}

pub(in crate::ai) fn convert_ai_data(src: &IniAIData) -> AiData {
    AiData {
        structure_seconds: src.structure_seconds,
        team_seconds: src.team_seconds,
        resources_wealthy: src.resources_wealthy,
        resources_poor: src.resources_poor,
        force_idle_frames_count: src.force_idle_frames_count,
        structures_wealthy_mod: src.structures_wealthy_mod,
        team_wealthy_mod: src.team_wealthy_mod,
        structures_poor_mod: src.structures_poor_mod,
        team_poor_mod: src.team_poor_mod,
        team_resources_to_build: src.team_resources_to_build,
        guard_inner_modifier_ai: src.guard_inner_modifier_ai,
        guard_outer_modifier_ai: src.guard_outer_modifier_ai,
        guard_inner_modifier_human: src.guard_inner_modifier_human,
        guard_outer_modifier_human: src.guard_outer_modifier_human,
        guard_chase_unit_frames: src.guard_chase_unit_frames,
        guard_enemy_scan_rate: src.guard_enemy_scan_rate,
        guard_enemy_return_scan_rate: src.guard_enemy_return_scan_rate,
        wall_height: src.wall_height,
        alert_range_modifier: src.alert_range_modifier,
        aggressive_range_modifier: src.aggressive_range_modifier,
        attack_priority_distance_modifier: src.attack_priority_distance_modifier,
        skirmish_group_fudge_value: src.skirmish_group_fudge_value,
        max_recruit_distance: src.max_recruit_distance,
        skirmish_base_defense_extra_distance: src.skirmish_base_defense_extra_distance,
        repulsed_distance: src.repulsed_distance,
        enable_repulsors: src.enable_repulsors,
        force_skirmish_ai: src.force_skirmish_ai,
        rotate_skirmish_bases: src.rotate_skirmish_bases,
        attack_uses_line_of_sight: src.attack_uses_line_of_sight,
        attack_ignore_insignificant_buildings: src.attack_ignore_insignificant_buildings,
        min_infantry_for_group: src.min_infantry_for_group,
        min_vehicles_for_group: src.min_vehicles_for_group,
        min_distance_for_group: src.min_distance_for_group,
        distance_requires_group: src.distance_requires_group,
        min_clump_density: src.min_clump_density,
        infantry_pathfind_diameter: src.infantry_pathfind_diameter,
        vehicle_pathfind_diameter: src.vehicle_pathfind_diameter,
        rebuild_delay_seconds: src.rebuild_delay_seconds,
        supply_center_safe_radius: src.supply_center_safe_radius,
        ai_dozer_bored_radius_modifier: src.ai_dozer_bored_radius_modifier,
        ai_crushes_infantry: src.ai_crushes_infantry,
        max_retaliate_distance: src.max_retaliate_distance,
        retaliate_friends_radius: src.retaliate_friends_radius,
        side_info: src.side_info.clone(),
        side_build_lists: src.side_build_lists.iter().map(convert_side_build_list).collect(),
    }
}
