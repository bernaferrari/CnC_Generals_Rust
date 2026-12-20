//! AIPlayer team queue, readiness/destruction, upgrades, selection/recruitment, and factories.
//!
//! Submodules under `teams/` own cohesive parts of this domain:
//! - `queue`: team queue processing, cost/affordability checks, queued-team expiration, and production condition actions.
//! - `readiness`: leftover instance queries, destroy/disband/purge, ready-team activation, reinforcement join, and `OnCreate` host orders.
//! - `upgrades`: SkillSet science selection/purchasing and upgrade producer lookup.
//! - `selection_and_recruitment`: team/reinforce selection, timers, production-condition gating, and unit recruitment.
//! - `build_and_factories`: `build_specific_ai_team`, strategy compositions, work-order planning, and factory lookup/readiness.

mod build_and_factories;
mod queue;
mod readiness;
mod selection_and_recruitment;
mod upgrades;

#[allow(unused_imports)]
use super::*;

pub(super) enum OwnedTeamSelection {
    None,
    Reinforced,
    New(String),
}
