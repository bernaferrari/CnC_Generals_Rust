#[cfg(test)]
mod continuation_tests {
    use super::tests::test_state_lock;
    use super::*;
    use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};

    const TEST_OBJECTS: &[(ObjectID, f32, f32)] = &[
        (0x2101, 10.0, 10.0),
        (0x2102, 40.0, 20.0),
        (0x2103, 70.0, 30.0),
    ];

    fn ensure_test_object_template() {
        if get_thing_factory().unwrap().is_none() {
            init_thing_factory().unwrap();
        }
        let mut factory_guard = get_thing_factory().unwrap();
        if let Some(factory) = factory_guard.as_mut() {
            if factory.find_template("TestObject", false).is_none() {
                factory.new_template("TestObject");
            }
        }
    }

    fn continuation_team() -> std::sync::Arc<std::sync::RwLock<crate::team::Team>> {
        const CONTINUATION_TEAM_ID: crate::team::TeamID = 91_401;
        let factory = crate::team::get_team_factory();
        let mut teams = factory.lock().unwrap();
        if let Some(team) = teams.instances().find_by_id(CONTINUATION_TEAM_ID) {
            return team;
        }
        let prototype = teams
            .init_team_owned("ContinuationTeam".into(), "".into(), false, None, None)
            .unwrap();
        teams
            .create_team_on_prototype_with_id(&prototype, CONTINUATION_TEAM_ID)
            .unwrap()
    }

    #[test]
    fn reset_preserves_loaded_template_identity() {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            crate::test_process::run_bounded(
                concat!(module_path!(), "::reset_preserves_loaded_template_identity")
                    .strip_prefix("gamelogic::")
                    .unwrap(),
                "GENERALS_SAVE_RESET_CATALOG_CHILD",
            ),
            crate::test_process::TestProcess::ParentVerified
        ) {
            return;
        }
        let _crate_lock = crate::test_sync::lock();
        let _state_lock = test_state_lock();
        let mut logic = GameLogic::new();
        logic.init();
        ensure_test_object_template();
        let before = get_thing_factory()
            .unwrap()
            .as_ref()
            .unwrap()
            .find_template("TestObject", true)
            .unwrap();
        logic.reset();
        let after = get_thing_factory()
            .unwrap()
            .as_ref()
            .unwrap()
            .find_template("TestObject", true)
            .expect("reset retains authored template");
        assert!(
            std::sync::Arc::ptr_eq(&before, &after),
            "reset must retain the loaded definition, not reload or rebuild it"
        );
    }

    #[test]
    /// Regression (hq-ccble hazard 2): objects built from Common factory
    /// templates must survive GameLogic::update. Fixed by owner-explicit
    /// helper updates (object/helper/*): the helpers used to re-find their
    /// OWN owner through TheGameLogic::find_object_by_id, whose global
    /// first-touch chain never returned in local-instance contexts.
    fn factory_template_objects_survive_update() {
        let _crate_lock = crate::test_sync::lock();
        let _state_lock = test_state_lock();
        OBJECT_REGISTRY.clear();
        ensure_test_object_template();
        let template = crate::helpers::TheThingFactory::find_template("TestObject").unwrap();
        let mut logic = GameLogic::new();
        for &(id, _x, _y) in TEST_OBJECTS {
            let arc = Object::new_with_id(template.clone(), id, ObjectStatusMaskType::none(), Some(continuation_team()))
                .expect("create");
            logic.objects.insert(id, arc.clone());
            logic.all_objects.push(id);
        }
        for f in 0..3 {
            logic.update(f, || None).expect("tick");
        }
    }
}
