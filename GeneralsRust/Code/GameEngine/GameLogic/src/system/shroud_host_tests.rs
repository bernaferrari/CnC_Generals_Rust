//! GameLogic-side integration tests for the sim-owned `ShroudManager`:
//! singleton binding plus the live `ObjectManager`/`Team`/terrain fixtures
//! exercised through the host query adapters.

use super::*;
use crate::common::{Coord3D, DefaultThingTemplate, KindOf};
use crate::object_manager::{GameObjectInstance, ObjectCreationFlags, get_object_manager};
use crate::team::Team;
use std::sync::{Arc, RwLock};

#[test]
fn test_shroud_manager_singleton() {
    let manager1 = get_shroud_manager();
    let manager2 = get_shroud_manager();

    // Both should resolve to the same active-bundle instance
    assert!(
        std::ptr::eq(&*manager1, &*manager2),
        "Singleton should return same instance"
    );
}


#[test]
fn test_fow_uses_shroud_clearing_range_not_vision_range() {
    #[cfg(not(target_arch = "wasm32"))]
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        "system::shroud_manager::tests::test_fow_uses_shroud_clearing_range_not_vision_range",
        "GENERALS_FOW_CLEARING_RANGE_CHILD",
    ) {
        return;
    }
    let _test_lock = crate::test_sync::lock();
    let manager_arc = get_object_manager();
    struct ResetGuard(Arc<RwLock<crate::object_manager::ObjectManager>>);
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            self.0.write().unwrap().reset();
        }
    }

    let _reset_guard = ResetGuard(Arc::clone(&manager_arc));
    manager_arc.write().unwrap().reset();

    let team_player0 = Arc::new(RwLock::new(Team::new("P0".into(), 1)));
    team_player0
        .write()
        .unwrap()
        .set_controlling_player_id(Some(0));

    let viewer_template = Arc::new(DefaultThingTemplate::new("ShroudViewer".to_string()));
    let target_template = Arc::new(DefaultThingTemplate::new("ShroudTarget".to_string()));

    let viewer = GameObjectInstance::new(
        300,
        Some(viewer_template),
        Some(team_player0),
        ObjectCreationFlags::from_template(),
    )
    .expect("failed to create viewer object");
    {
        let __base_arc = viewer.base();
        let mut base = __base_arc.write().unwrap();
        base.set_vision_range(300.0);
        base.set_shroud_clearing_range(25.0);
    }

    let target = GameObjectInstance::new(
        301,
        Some(target_template),
        None,
        ObjectCreationFlags::from_template(),
    )
    .expect("failed to create target object");

    let viewer_pos = Coord3D::new(0.0, 0.0, 0.0);
    let target_pos = Coord3D::new(100.0, 0.0, 0.0);
    {
        let mut mgr = manager_arc.write().unwrap();
        mgr.register_object_instance(viewer, viewer_pos).unwrap();
        mgr.register_object_instance(target, target_pos).unwrap();
        assert!(mgr.get_objects_owned_by_player(0).contains(&300));
    }

    let mut shroud = ShroudManager::new();
    shroud.init_shroud_grid(1000.0, 1000.0);
    shroud.set_update_interval(1);
    shroud.set_vision_recalc_interval(1);
    shroud.update(1, &ShroudHostQueries::new()).unwrap();

    // Terrain shroud lookers are owned by the per-object look/unlook
    // cycle (C++ Object::look -> ThePartitionManager->doShroudReveal,
    // Object.cpp:4938-4970). Drive that reveal primitive directly with
    // the viewer's shroud-clearing range for player 0.
    shroud.do_shroud_reveal(&viewer_pos, 25.0, 0b1);

    assert!(
        !shroud.can_see_object(0, 301),
        "C++ Object::look reveals with getShroudClearingRange(), not vision range"
    );
    assert!(
        !shroud.is_position_visible(0, &target_pos),
        "grid reveal should also use shroud-clearing range"
    );
    assert!(
        shroud.is_position_visible(0, &Coord3D::new(10.0, 0.0, 0.0)),
        "inside the 25-unit shroud-clearing circle must be revealed \
         even though vision range is 300"
    );
    assert!(shroud.can_see_object(0, 300));
}

#[test]
fn test_spy_vision_shares_enemy_vision() {
    #[cfg(not(target_arch = "wasm32"))]
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        "system::shroud_manager::tests::test_spy_vision_shares_enemy_vision",
        "GENERALS_SPY_VISION_FIXTURE_CHILD",
    ) {
        return;
    }
    let _test_lock = crate::test_sync::lock();

    let manager_arc = get_object_manager();
    struct ResetGuard(Arc<RwLock<crate::object_manager::ObjectManager>>);
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            self.0.write().unwrap().reset();
        }
    }

    let _reset_guard = ResetGuard(Arc::clone(&manager_arc));
    manager_arc.write().unwrap().reset();

    let team_player1 = Arc::new(RwLock::new(Team::new("P1".into(), 2)));
    team_player1
        .write()
        .unwrap()
        .set_controlling_player_id(Some(1));

    let team_player2 = Arc::new(RwLock::new(Team::new("P2".into(), 3)));
    team_player2
        .write()
        .unwrap()
        .set_controlling_player_id(Some(2));

    // C++ Player.cpp:3889-3907 only spies objects matching isAnyKindOf.
    // KIND_OF_MASK_ALL still excludes an object with no kind bits.
    let mut viewer_template = DefaultThingTemplate::new("SpyViewer".to_string());
    viewer_template.add_kind_of(KindOf::Infantry);
    let viewer_template = Arc::new(viewer_template);
    let target_template = Arc::new(DefaultThingTemplate::new("SpyTarget".to_string()));

    let unclassified = GameObjectInstance::new(
        101,
        Some(Arc::new(DefaultThingTemplate::new(
            "Unclassified".to_string(),
        ))),
        Some(Arc::clone(&team_player1)),
        ObjectCreationFlags::from_template(),
    )
    .expect("failed to create unclassified object");
    let unclassified_base = unclassified.base();

    let viewer = GameObjectInstance::new(
        100,
        Some(viewer_template),
        Some(team_player1),
        ObjectCreationFlags::from_template(),
    )
    .expect("failed to create viewer object");
    let viewer_base = viewer.base();

    let target = GameObjectInstance::new(
        200,
        Some(target_template),
        Some(team_player2),
        ObjectCreationFlags::from_template(),
    )
    .expect("failed to create target object");

    {
        let mut mgr = manager_arc.write().unwrap();
        mgr.register_object_instance(viewer, Coord3D::new(0.0, 0.0, 0.0))
            .unwrap();
        mgr.register_object_instance(target, Coord3D::new(50.0, 0.0, 0.0))
            .unwrap();
        mgr.register_object_instance(unclassified, Coord3D::new(0.0, 500.0, 0.0))
            .unwrap();
    }

    let mut player1 = crate::player::Player::new(1);
    player1.add_owned_object(100);
    player1.add_owned_object(101);

    let mut shroud = ShroudManager::new();
    shroud.set_update_interval(1);
    shroud.update(0, &ShroudHostQueries::new()).unwrap();
    assert!(!shroud.can_see_object(0, 200));

    // Player 1's classified viewer shares its shroud-clearing vision with Player 0.
    player1.set_units_vision_spied(true, crate::common::KIND_OF_MASK_ALL, 0);
    assert!(viewer_base.read().unwrap().is_vision_spied_by_player(0));
    assert!(
        !unclassified_base
            .read()
            .unwrap()
            .is_vision_spied_by_player(0)
    );
    shroud.update(1, &ShroudHostQueries::new()).unwrap();
    assert_eq!(shroud.get_last_update_frame(), 1);
    assert!(shroud.can_see_object(0, 100));
    // C++ Object::look (Object.cpp:4909-5005) reveals a pure radius circle.
    // Neither terrain line-of-sight nor opaque structures gate this object-
    // visibility cache; object status derives from shrouded partition cells
    // (PartitionManager.cpp:1604-1614). The default template's 100-unit
    // shroud-clearing range therefore already covers the target 50 units away.
    assert!(shroud.can_see_object(0, 200));

    // C++ Object.cpp:5222-5253 refreshes only at the reference-count edges.
    player1.set_units_vision_spied(true, crate::common::KIND_OF_MASK_ALL, 0);
    shroud.update(2, &ShroudHostQueries::new()).unwrap();
    assert!(shroud.can_see_object(0, 200));
    player1.set_units_vision_spied(false, crate::common::KIND_OF_MASK_ALL, 0);
    assert!(viewer_base.read().unwrap().is_vision_spied_by_player(0));
    shroud.update(3, &ShroudHostQueries::new()).unwrap();
    assert!(shroud.can_see_object(0, 200));
    player1.set_units_vision_spied(false, crate::common::KIND_OF_MASK_ALL, 0);
    assert!(!viewer_base.read().unwrap().is_vision_spied_by_player(0));
    assert!(
        !unclassified_base
            .read()
            .unwrap()
            .is_vision_spied_by_player(0)
    );
    shroud.update(4, &ShroudHostQueries::new()).unwrap();
    assert!(!shroud.can_see_object(0, 200));
}
