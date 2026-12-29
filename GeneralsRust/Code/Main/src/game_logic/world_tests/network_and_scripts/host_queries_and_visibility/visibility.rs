use super::*;

#[test]
fn visibility_filter_allows_object_when_shroud_snapshot_missing() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let object_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 10.0))
        .expect("object should be created");
    let object = game_logic
        .host_object(object_id)
        .expect("object should exist");

    assert!(GameLogic::is_object_visible_for_team(
        object_id,
        object,
        Team::USA,
        None
    ));
}

#[test]
fn visibility_filter_requires_visible_or_explored_membership_with_shroud_snapshot() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let object_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 10.0))
        .expect("object should be created");
    let object = game_logic
        .host_object(object_id)
        .expect("object should exist");

    let mut visible_only = ShroudVisibilitySnapshot {
        visible_objects: HashSet::new(),
        explored_objects: HashSet::new(),
    };
    visible_only.visible_objects.insert(object_id.0);
    assert!(GameLogic::is_object_visible_for_team(
        object_id,
        object,
        Team::USA,
        Some(&visible_only)
    ));

    let mut explored_only = ShroudVisibilitySnapshot {
        visible_objects: HashSet::new(),
        explored_objects: HashSet::new(),
    };
    explored_only.explored_objects.insert(object_id.0);
    assert!(GameLogic::is_object_visible_for_team(
        object_id,
        object,
        Team::USA,
        Some(&explored_only)
    ));

    let hidden = ShroudVisibilitySnapshot {
        visible_objects: HashSet::new(),
        explored_objects: HashSet::new(),
    };
    assert!(!GameLogic::is_object_visible_for_team(
        object_id,
        object,
        Team::USA,
        Some(&hidden)
    ));
}

#[test]
fn minimap_visibility_filter_requires_live_visibility_for_non_structures() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let object_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 10.0))
        .expect("object should be created");
    let object = game_logic
        .host_object(object_id)
        .expect("object should exist");

    let mut explored_only = ShroudVisibilitySnapshot {
        visible_objects: HashSet::new(),
        explored_objects: HashSet::new(),
    };
    explored_only.explored_objects.insert(object_id.0);

    assert!(!GameLogic::is_object_visible_on_minimap_for_team(
        object_id,
        object,
        Team::USA,
        Some(&explored_only),
    ));
}

#[test]
fn minimap_visibility_filter_keeps_explored_structures() {
    let mut game_logic = GameLogic::new();
    let mut structure_template = ThingTemplate::new("TestStructure");
    structure_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable);
    game_logic
        .definitions.templates
        .insert("TestStructure".to_string(), structure_template);
    let object_id = game_logic
        .create_object("TestStructure", Team::GLA, Vec3::new(20.0, 0.0, 20.0))
        .expect("structure should be created");
    let object = game_logic
        .host_object(object_id)
        .expect("structure should exist");

    let mut explored_only = ShroudVisibilitySnapshot {
        visible_objects: HashSet::new(),
        explored_objects: HashSet::new(),
    };
    explored_only.explored_objects.insert(object_id.0);

    assert!(GameLogic::is_object_visible_on_minimap_for_team(
        object_id,
        object,
        Team::USA,
        Some(&explored_only),
    ));
}
