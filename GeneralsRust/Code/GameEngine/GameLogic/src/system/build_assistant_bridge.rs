//! GameLogic bridge for the Common build assistant backend.

use std::sync::Arc;

use crate::common::Coord3D as LogicCoord3D;
use crate::helpers::{TheGameLogic, TheThingFactory};
use crate::object::contain::transport_contain::selected_locomotor_is_airborne;
use crate::object::production::construction::FoundationValidator;
use crate::object::update::ai_update::dozer_ai_update::DozerTask;
use crate::player::player_list;
use game_engine::common::system::build_assistant::{
    BuildAssistantBackend, Coord3D, LegalBuildCode, LocalLegalToBuildOptions, ObjectID,
    set_build_assistant_backend,
};

mod dozer_dock;

