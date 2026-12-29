//! One part of the world failing must not end the match. A missing model, a
//! broken effect or a badly written map script stops the work it belongs to for
//! this tick. It is reported once, and everything else goes on.
//!
//! Tests stay strict, so that a failure is noticed where it is made.
use super::GameLogic;
use generals_sim::GameLogicResult;
use std::collections::BTreeMap;

#[cfg_attr(not(test), derive(Default))]
pub(crate) struct Faults {
    pub(crate) strict: bool,
    /// How often each part has failed in this match.
    seen: BTreeMap<String, u32>,
}

// Unit tests must surface the first error at its origin. A production match
// records the error and keeps running the other subsystems.
#[cfg(test)]
impl Default for Faults {
    fn default() -> Self {
        Self { strict: true, seen: BTreeMap::new() }
    }
}

impl Faults {
    /// Whether the failure may be left behind. Said once per part, then now and again.
    pub(crate) fn absorb(&mut self, part: &str, error: &dyn std::fmt::Display) -> bool {
        if self.strict { return false; }
        let times = self.seen.entry(part.to_owned()).or_default();
        *times = times.saturating_add(1);
        if times.is_power_of_two() { log::error!("{part} failed {times} times, the match goes on: {error}"); }
        true
    }

    #[cfg(test)]
    pub(crate) fn count(&self, part: &str) -> u32 { self.seen.get(part).copied().unwrap_or(0) }
}

impl GameLogic {
    pub(in crate::game_logic) fn carry_on<T>(&mut self, part: &str, result: GameLogicResult<T>) -> GameLogicResult<()> {
        match result {
            Ok(_) => Ok(()),
            Err(error) if self.work.faults.absorb(part, &error) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_outlives_a_failing_part_and_a_test_does_not() {
        let mut world = GameLogic::new();
        let broken = || GameLogicResult::<()>::Err(generals_sim::GameLogicError::Configuration("no such smoke".into()));
        assert!(world.carry_on("smoke", broken()).is_err());
        world.work.faults.strict = false;
        assert!(world.carry_on("smoke", broken()).is_ok());
        assert!(world.carry_on("smoke", broken()).is_ok());
        assert_eq!(world.work.faults.count("smoke"), 2);
    }
}
