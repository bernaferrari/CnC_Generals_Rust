//! Actual checked script action chain errors and calling-context restoration.
use super::*;

fn create(template: &str) -> ScriptAction {
    let mut action = ScriptAction::new(ScriptActionType::CreateObject);
    for parameter in [
        Parameter::with_string(ParameterType::ObjectType, template.into()),
        Parameter::with_string(ParameterType::Team, "CheckedTeam".into()),
        Parameter::with_coord(
            ParameterType::Coord3D,
            crate::common::Coord3D::new(0., 0., 0.),
        ),
        Parameter::with_real(ParameterType::Angle, 0.),
    ] {
        action.add_parameter(parameter).unwrap();
    }
    action
}
#[derive(Default)]
struct Owner {
    fail: bool,
    seen: Vec<String>,
}
impl ScriptExecutionDriver for Owner {
    fn after_action(&mut self) -> GameLogicResult<()> {
        Ok(())
    }
    fn team_current_player(&self, id: TeamID) -> ScriptOwnerQuery<Option<String>> {
        ScriptOwnerQuery::Present(Some(format!("owner-{id}")))
    }
    fn create_object(
        &mut self,
        request: ScriptObjectCreation<'_>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        assert_eq!(calling, Some(3));
        assert_eq!(condition, Some(77));
        self.seen.push(request.template.to_owned());
        Some(if self.fail {
            Err(GameLogicError::Configuration(
                "receiving constructor rejected".into(),
            ))
        } else {
            Ok(())
        })
    }
}
#[test]
fn checked_friend_action_returns_constructor_failure_before_next_action_and_restores_context() {
    let mut engine = ScriptEngine::new_in_published_world().unwrap();
    engine.set_external_eval_context(Some("before".into()), Some(77));
    let mut first = create("First");
    first.next_action = Some(Box::new(create("After")));
    let mut owner = Owner {
        fail: true,
        ..Default::default()
    };
    let error = engine
        .friend_execute_action_with_driver_checked(
            &first,
            Some(3),
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut owner,
        )
        .unwrap_err();
    assert!(error.to_string().contains("receiving constructor rejected"));
    assert_eq!(owner.seen, ["First"]);
    assert_eq!(engine.get_calling_team_id(), None);
    assert_eq!(engine.get_current_player_name().as_deref(), Some("before"));
    assert_eq!(engine.get_condition_team_id(), Some(77));
    owner.fail = false;
    owner.seen.clear();
    engine
        .friend_execute_action_with_driver_checked(
            &first,
            Some(3),
            generals_sim::scripting::context::ScriptContext::at_frame(0),
            &mut owner,
        )
        .unwrap();
    assert_eq!(owner.seen, ["First", "After"]);
    assert_eq!(engine.get_calling_team_id(), None);
    assert_eq!(engine.get_current_player_name().as_deref(), Some("before"));
    assert_eq!(engine.get_condition_team_id(), Some(77));
}

#[test]
fn offline_program_rejects_a_declined_effect_before_any_legacy_callback() {
    use crate::system::engine_stores::{new_world_services, with_world_services};
    use generals_sim::scripting::context::ScriptContext;

    struct Receiver {
        offline: bool,
        completed: usize,
    }

    impl ScriptExecutionDriver for Receiver {
        fn uses_receiving_script_bindings(&self) -> bool {
            self.offline
        }

        fn after_action(&mut self) -> GameLogicResult<()> {
            self.completed += 1;
            Ok(())
        }
    }

    let services = new_world_services();
    let engine = ScriptEngine::new_with_services(&services).unwrap();
    with_world_services(&services, || {
        let mut wallet = crate::player::Player::new(0);
        wallet.set_display_name("LegacyWallet");
        wallet.get_money_mut().set_money(500);
        let wallet = Arc::new(RwLock::new(wallet));
        services
            .players()
            .write()
            .unwrap()
            .add_player(wallet.clone());

        let mut action = ScriptAction::new(ScriptActionType::PlayerSetMoney);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Side,
                "LegacyWallet".into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, 1200))
            .unwrap();
        let mut next = ScriptAction::new(ScriptActionType::SetFlag);
        next.add_parameter(Parameter::with_string(
            ParameterType::Flag,
            "Continued".into(),
        ))
        .unwrap();
        next.add_parameter(Parameter::with_int(ParameterType::Boolean, 1))
            .unwrap();
        action.next_action = Some(Box::new(next));

        let mut receiver = Receiver {
            offline: true,
            completed: 0,
        };
        let error = engine
            .friend_execute_action_with_driver_checked(
                &action,
                None,
                ScriptContext::at_frame(0),
                &mut receiver,
            )
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Receiving match did not handle PlayerSetMoney")
        );
        assert_eq!(wallet.read().unwrap().get_money().get_money(), 500);
        assert_eq!(receiver.completed, 0);
        assert!(engine.get_flag("Continued").is_none());

        receiver.offline = false;
        engine
            .friend_execute_action_with_driver_checked(
                &action,
                None,
                ScriptContext::at_frame(0),
                &mut receiver,
            )
            .unwrap();
        assert_eq!(wallet.read().unwrap().get_money().get_money(), 1200);
        assert_eq!(receiver.completed, 2);
        assert!(engine.get_flag("Continued").unwrap().value);
    });
}

#[test]
fn offline_frame_runs_receiving_callbacks_without_publishing_a_legacy_engine() {
    use generals_sim::scripting::context::ScriptContext;

    #[derive(Default)]
    struct Receiver {
        caches: usize,
        team_updates: usize,
    }

    impl ScriptExecutionDriver for Receiver {
        fn uses_receiving_script_bindings(&self) -> bool {
            true
        }

        fn initialize_named_cache(&mut self) -> Option<()> {
            assert!(with_active_script_engine_mut(|_| ()).is_none());
            self.caches += 1;
            Some(())
        }

        fn update_team_states(&mut self, _: &ScriptInterpreter) -> Option<GameLogicResult<()>> {
            assert!(with_active_script_engine_mut(|_| ()).is_none());
            self.team_updates += 1;
            Some(Ok(()))
        }

        fn after_action(&mut self) -> GameLogicResult<()> {
            Ok(())
        }
    }

    let engine = ScriptEngine::new_in_published_world().unwrap();
    let mut driver = Receiver::default();
    engine
        .update_with_driver(ScriptContext::at_frame(1), &mut driver)
        .unwrap();
    engine.interpreter().frame_mut().freeze_by_debug = true;
    engine
        .update_with_driver(ScriptContext::at_frame(2), &mut driver)
        .unwrap();
    assert_eq!((driver.caches, driver.team_updates), (1, 1));
    #[cfg(feature = "script_profiling")]
    engine.with_inner(|inner| assert_eq!(inner.stats.num_frames, 1.0));
}
