//! Local match results used by ScriptConditions.cpp:1732–1751.

use super::program::{Condition, ConditionType};
use super::world::ScriptOwnerQuery;

pub fn match_outcome_condition(
    condition: &Condition,
    read: impl FnOnce() -> ScriptOwnerQuery<(bool, bool, bool)>,
) -> Option<bool> {
    use ConditionType::*;

    let kind = condition.get_condition_type();
    if !matches!(
        kind,
        MultiplayerAlliedVictory | MultiplayerAlliedDefeat | MultiplayerPlayerDefeat
    ) {
        return None;
    }
    match read() {
        ScriptOwnerQuery::Present((victory, allied_defeat, local_defeat)) => Some(match kind {
            MultiplayerAlliedVictory => victory,
            MultiplayerAlliedDefeat => allied_defeat,
            _ => local_defeat && !allied_defeat,
        }),
        ScriptOwnerQuery::Missing => Some(false),
        ScriptOwnerQuery::Unavailable => None,
    }
}
