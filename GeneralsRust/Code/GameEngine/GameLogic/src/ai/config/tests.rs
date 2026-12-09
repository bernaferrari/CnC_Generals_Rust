use super::*;
use game_engine::common::ini::{
    AIData as IniAIData, AiSideBuildList as IniBuildList, BuildListEntry,
};
use std::io::Cursor;

#[test]
fn constructor_defaults_match_cpp_tai_data() {
    // AI.cpp:875-924. Authored omission must retain constructor values at 30 logic Hz.
    let data = AiData::default();
    assert_eq!(data.guard_enemy_scan_rate, 15);
    assert_eq!(data.guard_enemy_return_scan_rate, 30);
    assert_eq!(data.skirmish_base_defense_extra_distance, 0.0);
    assert_eq!(data.rebuild_delay_seconds, 10);
    let ini = IniAIData::default();
    assert_eq!(ini.guard_enemy_scan_rate, 15);
    assert_eq!(ini.guard_enemy_return_scan_rate, 30);
}

#[test]
fn explicit_authored_install_and_replacement_are_instance_owned() {
    let first_rules = IniAIData {
        resources_wealthy: 1200,
        guard_enemy_scan_rate: 9,
        ..Default::default()
    };
    let second_rules = IniAIData {
        resources_wealthy: 8000,
        guard_enemy_scan_rate: 21,
        ..Default::default()
    };
    let mut first = crate::ai::AI::new();
    first.init_from_authored_data(&first_rules);
    let mut second = crate::ai::AI::new();
    assert_eq!(
        first.get_ai_data().resources_wealthy,
        1200,
        "constructing another AI is inert"
    );
    second.init_from_authored_data(&second_rules);
    first.init_from_authored_data(&IniAIData {
        resources_wealthy: 4500,
        ..first_rules.clone()
    });
    assert_eq!(first.get_ai_data().resources_wealthy, 4500);
    assert_eq!(second.get_ai_data().resources_wealthy, 8000);
    assert_eq!(second.get_ai_data().guard_enemy_scan_rate, 21);
    assert_eq!(
        first_rules.resources_wealthy, 1200,
        "authored input is unchanged"
    );
}

#[test]
fn conversion_preserves_build_list_order_values_and_negative_rebuild_clamp() {
    let source = IniAIData {
        side_build_lists: vec![IniBuildList {
            side: "China".into(),
            entries: vec![
                BuildListEntry {
                    building_name: "first".into(),
                    template_name: "ChinaPowerPlant".into(),
                    location: (10.0, 20.0),
                    rebuilds: -1,
                    ..Default::default()
                },
                BuildListEntry {
                    building_name: "second".into(),
                    template_name: "ChinaBarracks".into(),
                    ..Default::default()
                },
            ],
        }],
        ..Default::default()
    };
    let result = convert_ai_data(&source);
    let first = result.side_build_lists[0].build_list.as_ref().unwrap();
    assert_eq!(first.get_building_name().as_str(), "first");
    assert_eq!(first.get_location().x, 10.0);
    assert_eq!(first.get_num_rebuilds(), 0);
    assert_eq!(
        first.get_next().unwrap().get_building_name().as_str(),
        "second"
    );
}


