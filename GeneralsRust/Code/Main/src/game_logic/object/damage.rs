use super::*;

mod application;
mod body_state;
mod dispatch;
pub(in crate::game_logic) use dispatch::{BodyFeedback, BodyHit};
mod entry_points;
mod history;
use application::{ActiveDamageContinuation, HealingContinuation};
pub(in crate::game_logic) use application::{
    BridgeBodyCallbacks, DamageApplication, KillPilotAction, KillPilotContinuation,
};

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "damage_context_tests.rs"]
mod damage_context_tests;

/// World inputs borrowed only for the synchronous portion of one damage phase.
/// The operation frame can differ from the original hit frame.
pub(in crate::game_logic) struct BodyOperation<'a, 'fx> {
    pub frame: u32,
    pub effects: &'a mut crate::game_logic::ScriptPresentationEffects<'fx>,
    pub random: Option<&'a game_engine::common::random_value::SessionRandom>,
}

impl<'a, 'fx> BodyOperation<'a, 'fx> {
    fn standalone(
        frame: u32,
        effects: &'a mut crate::game_logic::ScriptPresentationEffects<'fx>,
    ) -> Self {
        Self {
            frame,
            effects,
            random: None,
        }
    }
}
