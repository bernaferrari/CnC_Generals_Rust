use gamelogic::scripting::engine::ScriptEngine;
use gamelogic::{GameLogicError, GameLogicResult};
use generals_sim::scripting::driver::ScriptExecutionDriver;
use generals_sim::scripting::interpreter::ScriptInterpreter;
use generals_sim::scripting::program::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use generals_sim::scripting::world::ScriptOwnerQuery;

struct SideDriver {
    fail: bool,
    team_phase_player: Option<Option<String>>,
}

impl ScriptExecutionDriver for SideDriver {
    fn side_script_current_player(&self, side: usize) -> ScriptOwnerQuery<Option<String>> {
        ScriptOwnerQuery::Present((side == 1).then(|| "AuthoredSide".into()))
    }

    fn after_action(&mut self) -> GameLogicResult<()> {
        if self.fail {
            return Err(GameLogicError::Configuration(
                "side callback rejected".into(),
            ));
        }
        Ok(())
    }

    fn update_team_states(&mut self, engine: &ScriptInterpreter) -> Option<GameLogicResult<()>> {
        self.team_phase_player = Some(engine.current_player());
        Some(Ok(()))
    }
}

fn install_side_script(engine: &ScriptEngine) -> GameLogicResult<()> {
    let mut action = ScriptAction::new(ScriptActionType::SetFlag);
    action.add_parameter(Parameter::with_string(
        ParameterType::Flag,
        "RanSide".into(),
    ))?;
    action.add_parameter(Parameter::with_int(ParameterType::Boolean, 1))?;
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "SideScope".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.append_action(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    engine.set_script_list_for_player(1, Some(Box::new(list)))
}

#[test]
fn a_side_script_clears_its_player_before_the_team_phase_and_restores_it_on_error()
-> GameLogicResult<()> {
    use generals_sim::scripting::context::ScriptContext;
    for fail in [false, true] {
        let engine = ScriptEngine::new()?;
        install_side_script(&engine)?;
        engine
            .interpreter()
            .set_current_player(Some("Caller".into()));
        let mut driver = SideDriver {
            fail,
            team_phase_player: None,
        };
        let outcome = engine.update_with_driver(ScriptContext::at_frame(1), &mut driver);
        assert_eq!(
            engine.get_flag("RanSide").map(|flag| flag.value),
            Some(true)
        );
        if fail {
            assert!(
                matches!(outcome, Err(GameLogicError::Configuration(ref error))
                if error == "side callback rejected"),
                "{outcome:?}"
            );
            assert_eq!(engine.get_current_player_name().as_deref(), Some("Caller"));
            assert_eq!(driver.team_phase_player, None);
        } else {
            outcome?;
            assert_eq!(engine.get_current_player_name(), None);
            assert_eq!(driver.team_phase_player, Some(None));
        }
    }
    Ok(())
}
