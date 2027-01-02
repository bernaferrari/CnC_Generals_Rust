//! Authored scripts run through the public interpreter against a minimal world.
use game_engine::common::{name_key_generator::NameKeyNamespace, random_value::SessionRandom};
use generals_sim::{
    GameLogicError, GameLogicResult,
    scripting::{
        driver::ScriptExecutionDriver,
        interpreter::ScriptInterpreter,
        program::{
            Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
            ScriptActionType, ScriptList, THIS_TEAM,
        },
        receiving_program::ReceivingScriptProgram,
        world::ScriptOwnerQuery,
    },
};

fn interpreter() -> ScriptInterpreter {
    ScriptInterpreter::new(2, &mut NameKeyNamespace::new())
}

fn action(
    kind: ScriptActionType,
    parameters: impl IntoIterator<Item = Parameter>,
) -> ScriptAction {
    let mut action = ScriptAction::new(kind);
    for parameter in parameters {
        action.add_parameter(parameter).unwrap();
    }
    action
}

fn counter_name(name: &str) -> Parameter {
    Parameter::with_string(ParameterType::Counter, name.into())
}

/// A world that owns nothing but its random stream.
#[derive(Default)]
struct Headless {
    random: SessionRandom,
}

impl ScriptExecutionDriver for Headless {
    fn logic_random(&self) -> Option<&SessionRandom> {
        Some(&self.random)
    }

    fn after_action(&mut self) -> GameLogicResult<()> {
        Ok(())
    }

    fn initialize_named_cache(&mut self) -> Option<()> {
        Some(())
    }

    fn update_team_states(&mut self, _: &ScriptInterpreter) -> Option<GameLogicResult<()>> {
        Some(Ok(()))
    }
}

fn run(
    interpreter: &ScriptInterpreter,
    driver: &mut dyn ScriptExecutionDriver,
    action: &ScriptAction,
) -> GameLogicResult<()> {
    ReceivingScriptProgram::new(interpreter, driver).execute_team_actions(action, None, 0)
}

fn counter(interpreter: &ScriptInterpreter, name: &str) -> (i32, bool) {
    let frame = interpreter.frame();
    let counter = frame.variables.counter(name).unwrap();
    (counter.value, counter.is_countdown_timer)
}

#[test]
fn a_random_timer_uses_the_original_unsigned_random_span() {
    let interpreter = interpreter();
    let mut world = Headless::default();
    world.random.seed_random(37);
    let reference = SessionRandom::from_state(world.random.snapshot());
    let reversed = 15i32.wrapping_add((reference.next_u32() % 4_294_967_288) as i32);
    // Equal bounds draw as well; a span that wraps to zero does not.
    reference.next_u32();
    let following = 20 + (reference.next_u32() % 11) as i32;

    for (low, high, expected) in [
        (15, 6, reversed),
        (7, 6, 6),
        (i32::MIN, i32::MAX, i32::MAX),
        (7, 7, 7),
        (20, 30, following),
    ] {
        let action = action(
            ScriptActionType::SetRandomTimer,
            [
                counter_name("result"),
                Parameter::with_int(ParameterType::Int, low),
                Parameter::with_int(ParameterType::Int, high),
            ],
        );
        run(&interpreter, &mut world, &action).unwrap();
        assert_eq!(counter(&interpreter, "result").0, expected, "{low}..={high}");
    }
    assert_eq!(world.random.seed_words(), reference.seed_words());
}

#[test]
fn restarting_only_resumes_a_positive_stopped_timer() {
    let interpreter = interpreter();
    let mut world = Headless::default();
    for (name, value, active) in [("zero", 0, false), ("expired", -1, true), ("next", 2, false)] {
        interpreter.frame_mut().variables.set_timer(name, value).unwrap();
        if !active {
            interpreter.frame_mut().variables.stop_timer(name).unwrap();
        }
        let action = action(ScriptActionType::RestartTimer, [counter_name(name)]);
        run(&interpreter, &mut world, &action).unwrap();
        assert_eq!(counter(&interpreter, name).1, active || value > 0, "{name}");
    }
    interpreter
        .advance_frame(1, &mut ReceivingScriptProgram::new(&interpreter, &mut world))
        .unwrap();
    assert_eq!(counter(&interpreter, "zero").0, 0);
    assert_eq!(counter(&interpreter, "expired").0, -1);
    assert_eq!(counter(&interpreter, "next").0, 1);
}

#[test]
fn second_based_timers_round_the_signed_duration_in_frames() {
    let interpreter = interpreter();
    let mut world = Headless::default();
    let seconds = |value| Parameter::with_real(ParameterType::Real, value);
    for (kind, value, expected) in [
        (ScriptActionType::SubFromMsecTimer, 0.12, -1),
        (ScriptActionType::AddToMsecTimer, -0.12, -1),
        (ScriptActionType::SubFromMsecTimer, -0.12, 6),
        (ScriptActionType::AddToMsecTimer, 1.0, 33),
    ] {
        interpreter.frame_mut().variables.set_counter("paused", 2).unwrap();
        let action = action(kind, [seconds(value), counter_name("paused")]);
        run(&interpreter, &mut world, &action).unwrap();
        assert_eq!(counter(&interpreter, "paused"), (expected, false), "{kind:?} {value}");
    }
    let action = action(
        ScriptActionType::SetMillisecondTimer,
        [counter_name("signed"), seconds(-0.12)],
    );
    run(&interpreter, &mut world, &action).unwrap();
    assert_eq!(counter(&interpreter, "signed"), (-3, true));
}

struct SideWorld {
    fail: bool,
    team_phase_player: Option<Option<String>>,
}

impl ScriptExecutionDriver for SideWorld {
    fn initialize_named_cache(&mut self) -> Option<()> {
        Some(())
    }

    fn side_script_current_player(&self, side: usize) -> ScriptOwnerQuery<Option<String>> {
        ScriptOwnerQuery::Present((side == 1).then(|| "AuthoredSide".into()))
    }

    fn after_action(&mut self) -> GameLogicResult<()> {
        if self.fail {
            return Err(GameLogicError::Configuration("side callback rejected".into()));
        }
        Ok(())
    }

    fn update_team_states(
        &mut self,
        interpreter: &ScriptInterpreter,
    ) -> Option<GameLogicResult<()>> {
        self.team_phase_player = Some(interpreter.current_player());
        Some(Ok(()))
    }
}

fn side_script() -> ScriptList {
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "SideScope".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.append_action(Box::new(action(
        ScriptActionType::SetFlag,
        [
            Parameter::with_string(ParameterType::Flag, "RanSide".into()),
            Parameter::with_int(ParameterType::Boolean, 1),
        ],
    )));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    list
}

#[test]
fn a_side_script_clears_its_player_before_the_team_phase_and_restores_it_on_error() {
    for fail in [false, true] {
        let mut interpreter = interpreter();
        interpreter
            .install_script_list(1, Some(Box::new(side_script())), |low, _| low, |_| None)
            .unwrap();
        interpreter.set_current_player(Some("Caller".into()));
        let mut world = SideWorld { fail, team_phase_player: None };
        let outcome =
            interpreter.advance_frame(1, &mut ReceivingScriptProgram::new(&interpreter, &mut world));
        assert!(interpreter.frame().variables.flag("RanSide").unwrap().value);
        if fail {
            assert!(outcome.err().unwrap().to_string().contains("side callback rejected"));
            assert_eq!(interpreter.current_player().as_deref(), Some("Caller"));
            assert_eq!(world.team_phase_player, None);
        } else {
            outcome.unwrap();
            assert_eq!(interpreter.current_player(), None);
            assert_eq!(world.team_phase_player, Some(None));
        }
    }
}

/// Refuses every wander order.
#[derive(Default)]
struct RefusingWorld {
    calls: usize,
}

impl ScriptExecutionDriver for RefusingWorld {
    fn after_action(&mut self) -> GameLogicResult<()> {
        Ok(())
    }

    fn team_wander(
        &mut self,
        _team: &str,
        _path: Option<&str>,
        _calling: Option<u32>,
        _condition: Option<u32>,
    ) -> Option<GameLogicResult<()>> {
        self.calls += 1;
        Some(Err(GameLogicError::ModuleError("owner rejected wander".into())))
    }
}

#[test]
fn a_refused_order_reports_the_worlds_error() {
    let mut world = RefusingWorld::default();
    let action = action(
        ScriptActionType::TeamWanderInPlace,
        [Parameter::with_string(ParameterType::Team, THIS_TEAM.into())],
    );
    let error = run(&interpreter(), &mut world, &action).unwrap_err();
    assert!(error.to_string().contains("owner rejected wander"), "{error:?}");
    assert_eq!(world.calls, 1);
}
