use super::*;
use crate::path::PathfindLayerEnum as LegacyPathfindLayerEnum;

#[test]
fn test_ai_group_creation() {
    let mut ai = AI::new();
    let group = ai.create_group();

    assert!(group.read().unwrap().is_empty());
    assert_eq!(group.read().unwrap().get_count(), 0);
}

#[test]
fn test_ai_group_membership() {
    let mut ai = AI::new();
    let group = ai.create_group();
    let obj_id = 42;

    {
        let mut g = group.write().unwrap();
        g.add(obj_id);
        assert!(g.is_member(obj_id));
        assert_eq!(g.get_count(), 1);
    }

    {
        let mut g = group.write().unwrap();
        let should_destroy = g.remove(obj_id);
        assert!(should_destroy);
        assert!(!g.is_member(obj_id));
        assert_eq!(g.get_count(), 0);
    }
}

#[test]
fn test_ai_command_params() {
    let params = AiCommandParams::new(AiCommandType::MoveToPosition, CommandSourceType::FromPlayer);

    assert_eq!(params.cmd, AiCommandType::MoveToPosition);
    assert_eq!(params.cmd_source, CommandSourceType::FromPlayer);
    assert_eq!(params.int_value, 0);
}

#[test]
fn test_skill_set_default() {
    let skill_set = SkillSet::default();
    assert_eq!(skill_set.num_skills, 0);
    assert_eq!(skill_set.skills.len(), MAX_AI_UPGRADES);
}

#[test]
fn test_ai_data_side_info() {
    let mut ai_data = AiData::default();
    let side_info = AiSideInfo {
        side: "USA".to_string(),
        easy: 2,
        normal: 3,
        hard: 4,
        ..Default::default()
    };

    ai_data.add_side_info(side_info);
    assert_eq!(ai_data.side_info.len(), 1);
    assert_eq!(ai_data.side_info[0].side, "USA");
}

#[test]
fn test_bridge_state_mapping_matches_cpp_boolean_semantics() {
    let mut pathfinder = Pathfinder::new();
    let layer = pathfinder.add_bridge((
        pathfind_complete::GridCoord::new(10, 10),
        pathfind_complete::GridCoord::new(20, 20),
    ));

    assert_eq!(layer, LegacyPathfindLayerEnum::Top);
    assert_eq!(pathfinder.bridge_is_destroyed(layer), Some(false));

    pathfinder.change_bridge_state(layer, false);
    assert_eq!(pathfinder.bridge_is_destroyed(layer), Some(true));

    pathfinder.change_bridge_state(layer, true);
    assert_eq!(pathfinder.bridge_is_destroyed(layer), Some(false));
}
