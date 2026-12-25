use gamelogic::scripting::core::{
    Parameter, ParameterType, ScriptAction, ScriptActionType, THIS_TEAM,
};
use gamelogic::scripting::engine::{ScriptEngine, ScriptExecutionDriver};
use generals_sim::scripting::context::ScriptContext;
use gamelogic::{GameLogicError, GameLogicResult};

#[derive(Default)]
struct Owner {
    calls: Vec<(String, Option<String>, Option<u32>, Option<u32>)>,
    reject: bool,
}

impl ScriptExecutionDriver for Owner {
    fn after_action(&mut self) -> GameLogicResult<()> {
        Ok(())
    }

    fn team_wander(
        &mut self,
        team: &str,
        path: Option<&str>,
        calling: Option<u32>,
        condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        self.calls
            .push((team.into(), path.map(str::to_owned), calling, condition));
        Some(if self.reject {
            Err(GameLogicError::ModuleError("owner rejected wander".into()))
        } else {
            Ok(())
        })
    }
}

fn action(path: Option<&str>) -> ScriptAction {
    let mut action = ScriptAction::new(if path.is_some() {
        ScriptActionType::TeamWander
    } else {
        ScriptActionType::TeamWanderInPlace
    });
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            THIS_TEAM.into(),
        ))
        .unwrap();
    if let Some(path) = path {
        action
            .add_parameter(Parameter::with_string(
                ParameterType::WaypointPath,
                path.into(),
            ))
            .unwrap();
    }
    action
}

#[test]
fn wander_owner_error_does_not_fall_back_to_another_world() {
    let engine = ScriptEngine::new_in_published_world().unwrap();
    let mut owner = Owner {
        reject: true,
        ..Default::default()
    };
    let error = engine.friend_execute_action_with_driver_checked(
        &action(None),
        None,
        ScriptContext::at_frame(0),
        &mut owner,
    );
    assert!(
        error
            .unwrap_err()
            .to_string()
            .contains("owner rejected wander")
    );
    assert_eq!(owner.calls.len(), 1);
}
