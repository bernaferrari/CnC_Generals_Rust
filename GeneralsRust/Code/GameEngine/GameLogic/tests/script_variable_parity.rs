use game_engine::common::random_value::{SessionRandom, with_session_random};
use gamelogic::scripting::engine::{ScriptEngine, ScriptExecutionDriver};
use generals_sim::scripting::program::executor::ScriptActionDispatcher;
use gamelogic::system::engine_stores::{new_world_services, with_world_services};
use generals_sim::scripting::context::ScriptContext;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};
use std::cell::RefCell;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn counter_name(name: &str) -> Parameter {
    Parameter::with_string(ParameterType::Counter, name.into())
}

fn run(
    engine: &ScriptEngine,
    kind: ScriptActionType,
    params: impl IntoIterator<Item = Parameter>,
) -> TestResult {
    let context = RefCell::new(ScriptContext::at_frame(0));
    let mut action = ScriptAction::new(kind);
    for param in params {
        action.add_parameter(param)?;
    }
    ScriptActionDispatcher::new(engine, &context).execute_action(&action)?;
    Ok(())
}

struct Headless;

impl ScriptExecutionDriver for Headless {
    fn after_action(&mut self) -> gamelogic::GameLogicResult<()> {
        Ok(())
    }

    fn initialize_named_cache(&mut self) -> Option<()> {
        Some(())
    }
}

#[test]
fn authored_integer_timer_uses_the_original_unsigned_random_span() -> TestResult {
    let services = new_world_services();
    let engine = ScriptEngine::new_with_services(&services)?;
    let stream = SessionRandom::default();
    stream.seed_random(37);
    let reference = SessionRandom::from_state(stream.snapshot());
    let reversed = 15i32.wrapping_add((reference.next_u32() % 4_294_967_288) as i32);
    let equal = 7;
    reference.next_u32();
    let following = 20 + (reference.next_u32() % 11) as i32;

    let cases = [
        (15, 6, reversed),
        (7, 6, 6),
        (i32::MIN, i32::MAX, i32::MAX),
        (7, 7, equal),
        (20, 30, following),
    ];
    with_world_services(&services, || {
        with_session_random(&stream, || -> TestResult {
            for (low, high, expected) in cases {
                run(
                    &engine,
                    ScriptActionType::SetRandomTimer,
                    [
                        counter_name("result"),
                        Parameter::with_int(ParameterType::Int, low),
                        Parameter::with_int(ParameterType::Int, high),
                    ],
                )?;
                assert_eq!(
                    engine.get_counter("result").ok_or("result")?.value,
                    expected,
                    "{low}..={high}"
                );
            }
            Ok(())
        })
    })?;
    assert_eq!(stream.seed_words(), reference.seed_words());
    Ok(())
}

#[test]
fn authored_restart_only_resumes_a_positive_stopped_timer() -> TestResult {
    let engine = ScriptEngine::new_with_services(&new_world_services())?;
    for (name, value, active) in [
        ("zero", 0, false),
        ("expired", -1, true),
        ("next", 2, false),
    ] {
        engine.set_timer(name, value)?;
        if !active {
            engine.stop_timer(name)?;
        }
        run(
            &engine,
            ScriptActionType::RestartTimer,
            [counter_name(name)],
        )?;
        assert_eq!(
            engine.get_counter(name).ok_or(name)?.is_countdown_timer,
            active || value > 0,
            "{name}"
        );
    }
    engine.update_with_driver(ScriptContext::at_frame(1), &mut Headless)?;
    assert_eq!(engine.get_counter("zero").ok_or("zero")?.value, 0);
    assert_eq!(engine.get_counter("expired").ok_or("expired")?.value, -1);
    assert_eq!(engine.get_counter("next").ok_or("next")?.value, 1);
    Ok(())
}

#[test]
fn authored_millisecond_timers_round_the_signed_duration_in_original_frame_units() -> TestResult {
    let engine = ScriptEngine::new_with_services(&new_world_services())?;
    let real = |seconds| Parameter::with_real(ParameterType::Real, seconds);
    for (kind, seconds, expected) in [
        (ScriptActionType::SubFromMsecTimer, 0.12, -1),
        (ScriptActionType::AddToMsecTimer, -0.12, -1),
        (ScriptActionType::SubFromMsecTimer, -0.12, 6),
        (ScriptActionType::AddToMsecTimer, 1.0, 33),
    ] {
        engine.set_counter("paused", 2)?;
        run(&engine, kind, [real(seconds), counter_name("paused")])?;
        let counter = engine.get_counter("paused").ok_or("paused")?;
        assert_eq!(counter.value, expected, "{kind:?} {seconds}");
        assert!(!counter.is_countdown_timer);
    }
    run(
        &engine,
        ScriptActionType::SetMillisecondTimer,
        [counter_name("signed"), real(-0.12)],
    )?;
    let signed = engine.get_counter("signed").ok_or("missing signed timer")?;
    assert_eq!(signed.value, -3);
    assert!(signed.is_countdown_timer);
    Ok(())
}
