//! Bridge Common ThingFactory creation into GameLogic/GameClient systems.

use crate::common::{Coord3D, ObjectStatusMaskType as GameLogicStatusMask};
use crate::helpers::{TheGameClient, TheThingFactory};
use crate::object::Object as GameLogicObject;
use crate::object_manager::{ObjectCreationFlags, ObjectManager};
use generals_sim::team_instance::{TeamInstanceLookupHost, resolve_object_creation_team};
use game_engine::common::thing::module as engine_module;
use game_engine::common::thing::thing_factory::{
    DrawableCreator, DrawableStatus, ObjectCreator, ObjectStatusMaskType, Team as EngineTeam,
    ThingCreationError, set_drawable_creator, set_object_creator,
};
use game_engine::common::thing::thing_template::ThingTemplate;
use std::sync::{Arc, RwLock};

