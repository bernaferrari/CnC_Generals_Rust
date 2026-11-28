use super::ScriptError;
use super::program::{ScriptAction, ScriptActionType};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountdownChange {
    Pause(bool),
    Set(i32),
    Add(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedSpecialPowerCountdown<'a> {
    pub unit: &'a str,
    pub power: &'a str,
    pub change: CountdownChange,
}

impl<'a> NamedSpecialPowerCountdown<'a> {
    pub fn decode(action: &'a ScriptAction) -> Result<Option<Self>, ScriptError> {
        use ScriptActionType::*;
        let kind = action.action_type;
        if !matches!(
            kind,
            NamedStopSpecialPowerCountdown
                | NamedStartSpecialPowerCountdown
                | NamedSetSpecialPowerCountdown
                | NamedAddSpecialPowerCountdown
        ) {
            return Ok(None);
        }
        let parameter = |slot| {
            action
                .get_parameter(slot)
                .ok_or_else(|| ScriptError::missing_parameter(slot))
        };
        let unit = parameter(0)?.get_string();
        let power = parameter(1)?.get_string();
        let change = match kind {
            NamedSetSpecialPowerCountdown => CountdownChange::Set(parameter(2)?.get_int()),
            NamedAddSpecialPowerCountdown => CountdownChange::Add(parameter(2)?.get_int()),
            _ => CountdownChange::Pause(kind == NamedStopSpecialPowerCountdown),
        };
        Ok(Some(Self {
            unit,
            power,
            change,
        }))
    }
}
