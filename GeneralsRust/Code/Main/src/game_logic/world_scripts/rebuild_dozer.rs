//! Host scripts `impl GameLogic` — `rebuild_dozer`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! capture / sell / dozer / rebuild holes / sole benefactor
//!
//! Submodules under `rebuild_dozer/` own cohesive parts of this domain:
//! - `capture`: unmanned reclaim/recrew, tunnel capture, object capture, and passenger ejection.
//! - `capture_modules`: INI-ordered `Object::onCapture` module dispatch.
//! - `dozer_tasks`: dock geometry/clearance, construction resume, worker supply exit, and bored repair/mine clear.
//! - `rebuild_holes`: GLA rebuild-hole spawn, worker respawn, reconstruction restart, and bomb transfer.
//! - `selling`: structure selling lifecycle, container selling ejection, refunds, and snapshot list.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use crate::game_logic::world_objects::ObjectCapture;

mod capture;
mod capture_modules;
pub(in crate::game_logic) mod dozer_tasks;
mod rebuild_holes;
mod selling;
