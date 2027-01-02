//! Script Engine Implementation
//!
//! This module provides the main script engine that matches the C++ ScriptEngine class.
//! It handles script execution, condition evaluation, action processing, and state management.
//!
//! Split into types, init, update, named trackers, and leftover.

use super::core::*;
use super::events::{AreaTracker, EventManager, NamedObjectTracker};
use crate::common::ObjectID;
use crate::helpers::{TheAudio, TheThingFactory};
use crate::team::TeamID;
use crate::{GameLogicError, GameLogicResult};
use game_engine::common::rts::ScienceType;
use game_engine::common::thing::thing_factory::get_thing_factory;
use game_engine::common::thing::thing_template::ThingTemplate as EngineThingTemplate;
use generals_sim::scripting::context::ScriptContext;
pub(crate) use generals_sim::scripting::frame::BreezeInfo;
pub(crate) use generals_sim::scripting::frame::TFade;
use generals_sim::scripting::presentation::ScriptActionHandler;
use generals_sim::scripting::program_execution::{ScriptDifficulty,};
use generals_sim::scripting::sequential_scripts::StandaloneSequentialActors;
use generals_sim::scripting::interpreter::ScriptInterpreter;
use std::sync::{Arc, Mutex, RwLock};

mod condition_queries;

include!("types.rs");
include!("init.rs");
include!("update.rs");
include!("program_driver.rs");
include!("sequential_driver.rs");
include!("named_trackers.rs");
include!("event_queries.rs");

