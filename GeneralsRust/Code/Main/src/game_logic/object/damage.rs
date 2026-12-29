use super::*;

mod application;
mod body_state;
mod dispatch;
pub(in crate::game_logic) use dispatch::BodyHit;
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
