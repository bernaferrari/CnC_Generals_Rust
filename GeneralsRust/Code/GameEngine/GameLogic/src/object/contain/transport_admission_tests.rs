//! Canonical ObjectFactory admission queries for an authored TransportContain.
//! These cover C++ TransportContain.cpp:136-193, not Main host gameplay.

use crate::common::{Coord3D, DisabledType, INVALID_ID, ModelConditionFlags};
use crate::object::object_factory::{ObjectCreationFlags, ObjectFactory};
use crate::player::{Player, ThePlayerList};
use crate::team::Team;
use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
use std::io::Cursor;
use std::sync::{Arc, RwLock};

