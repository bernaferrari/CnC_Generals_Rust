//! Authored scalar commands from C++ ScriptEngine.cpp:6315–6478, 6694–6799.

use super::ScriptError;
use super::interpreter::ScriptInterpreter;
use super::program::{ComparisonType, Condition, ConditionType, ScriptAction, ScriptActionType};
use game_engine::base_type::real_to_int;

impl ScriptInterpreter {
    pub fn try_execute_variable_action(
        &self,
        action: &ScriptAction,
        random_int: impl FnOnce(i32, i32) -> Result<i32, ScriptError>,
        // Unused: C++ never draws a real for variable actions. The parameter
        // stays because external dispatchers still wire both closures.
        _random_real: impl FnOnce(f32, f32) -> Result<f32, ScriptError>,
    ) -> Result<bool, ScriptError> {
        use ScriptActionType::*;

        let parameter = |index| {
            action
                .get_parameter(index)
                .ok_or_else(|| ScriptError::missing_parameter(index))
        };
        let name = |index| parameter(index).map(|value| value.get_string());
        let int = |index| parameter(index).map(|value| value.get_int());
        let real = |index| parameter(index).map(|value| value.get_real());

        // Variable operations mirror C++ and remain nonfatal when table
        // exhaustion aliases the reserved zero slot.
        let _ = match action.get_action_type() {
            SetFlag => {
                let (name, value) = (name(0)?, int(1)? != 0);
                self.frame_mut().variables.set_flag(name, value)
            }
            SetCounter => {
                let (name, value) = (name(0)?, int(1)?);
                self.frame_mut().variables.set_counter(name, value)
            }
            IncrementCounter => {
                let amount = int(0)?;
                let name = name(1)?;
                self.frame_mut().variables.increment_counter(name, amount)
            }
            DecrementCounter => {
                let amount = int(0)?;
                let name = name(1)?;
                self.frame_mut().variables.decrement_counter(name, amount)
            }
            SetTimer => {
                let (name, frames) = (name(0)?, int(1)?);
                self.frame_mut().variables.set_timer(name, frames)
            }
            SetMillisecondTimer => {
                let (name, seconds) = (name(0)?, real(1)?);
                self.frame_mut()
                    .variables
                    .set_timer_millisecond_script_seconds(name, seconds)
            }
            SetRandomTimer => {
                let (name, low, high) = (name(0)?, int(1)?, int(2)?);
                // C++ RandomValue.cpp uses a wrapping unsigned span. The stream
                // handles reversed bounds and selects when a draw is required.
                let frames = random_int(low, high)?;
                self.frame_mut().variables.set_timer(name, frames)
            }
            SetRandomMsecTimer => {
                let (name, low, high) = (name(0)?, real(1)?, real(2)?);
                // C++ ScriptEngine.cpp:6722-6727 passes the Real seconds to
                // GameLogicRandomValue — the *integer* draw of
                // RandomValue.cpp:175-210, not the real-valued one. The bounds
                // convert with x87 truncation toward zero (out-of-range or NaN
                // becomes 0x80000000) and the wrapping unsigned span alone
                // decides whether the stream is consumed: equal bounds draw,
                // reversed bounds draw, and only a span wrapping to exactly
                // zero returns hi before the draw.
                let seconds = random_int(real_to_int(low), real_to_int(high))? as f32;
                self.frame_mut()
                    .variables
                    .set_timer_millisecond_script_seconds(name, seconds)
            }
            StopTimer => {
                let name = name(0)?;
                self.frame_mut().variables.stop_timer(name)
            }
            RestartTimer => {
                let name = name(0)?;
                self.frame_mut().variables.restart_timer(name)
            }
            AddToMsecTimer => {
                let seconds = real(0)?;
                let name = name(1)?;
                self.frame_mut()
                    .variables
                    .add_to_timer_millisecond_script_seconds(name, seconds)
            }
            SubFromMsecTimer => {
                let seconds = real(0)?;
                let name = name(1)?;
                self.frame_mut()
                    .variables
                    .subtract_from_timer_millisecond_script_seconds(name, seconds)
            }
            _ => return Ok(false),
        };
        Ok(true)
    }

    pub fn try_evaluate_local_condition(
        &self,
        condition: &Condition,
    ) -> Result<Option<bool>, ScriptError> {
        let parameter = |index| {
            condition
                .get_parameter(index)
                .ok_or_else(|| ScriptError::missing_parameter(index))
        };
        let frame = || {
            self.try_frame_mut().map_err(|_| {
                ScriptError::EvaluationFailed("script variables are already borrowed".into())
            })
        };
        let result = match condition.get_condition_type() {
            ConditionType::ConditionTrue => true,
            // MissionAttempts and the retired opcodes have no live predicate.
            ConditionType::ConditionFalse
            | ConditionType::MissionAttempts
            | ConditionType::ObsoleteScript1
            | ConditionType::ObsoleteScript2
            | ConditionType::DefunctPlayerSelectedGeneral
            | ConditionType::DefunctPlayerSelectedGeneralFromNamed
            | ConditionType::NumItems => false,
            ConditionType::UnitCompletedSequentialExecution
            | ConditionType::TeamCompletedSequentialExecution => {
                parameter(0)?;
                // ScriptEngine.cpp:8074–8085 always returns false, even
                // when the named actor has finished a sequence.
                false
            }
            ConditionType::Counter => {
                let name = parameter(0)?.get_string();
                let comparison = ComparisonType::from_i32(parameter(1)?.get_int());
                let target = parameter(2)?.get_int();
                let value = frame()?
                    .variables
                    .counter_mut(name)
                    .map_or(0, |counter| counter.value);
                comparison.is_some_and(|comparison| comparison.compare_i32(value, target))
            }
            ConditionType::Flag => {
                let name = parameter(0)?.get_string();
                let expected = parameter(1)?.get_int() != 0;
                let mut frame = frame()?;
                let value = frame.variables.flag_mut(name).is_ok_and(|flag| flag.value);
                value == expected
                    || frame
                        .ui_interactions
                        .iter()
                        .any(|interaction| interaction == name)
            }
            ConditionType::TimerExpired => {
                let name = parameter(0)?.get_string();
                frame()?
                    .variables
                    .counter_mut(name)
                    .is_ok_and(|counter| counter.is_countdown_timer && counter.value <= 0)
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
