//! WanderAIUpdate - AI update logic that issues random moves while idle.
//!
//! Ported from GameLogic/Object/Update/AIUpdate/WanderAIUpdate.cpp.

use std::sync::Arc;

use crate::common::{Coord3D, ObjectID};
use crate::helpers::{TheGameLogic, get_game_logic_random_value};
use crate::modules::AIUpdateInterface;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

pub use generals_sim::object::ai_subclass_data::WanderAIUpdateModuleData;


#[derive(Debug)]
pub struct WanderAIUpdateModule {
    module_name_key: NameKeyType,
    data: ModuleDataHandle,
}

impl WanderAIUpdateModule {
    pub fn new(module_name_key: NameKeyType, data: ModuleDataHandle) -> Self {
        Self {
            module_name_key,
            data,
        }
    }
}

impl Module for WanderAIUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}


#[derive(Debug, Clone)]
pub struct WanderAIUpdate {
    owner_id: ObjectID,
}

impl WanderAIUpdate {
    pub fn new(owner_id: ObjectID) -> Self {
        Self { owner_id }
    }

    pub fn update(
        &mut self,
        ai: &mut dyn AIUpdateInterface,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !ai.is_idle() {
            return Ok(());
        }

        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_id) else {
            return Ok(());
        };
        let Ok(owner_guard) = owner.read() else {
            return Ok(());
        };
        let pos = owner_guard.get_position();
        let dx = get_game_logic_random_value(5, 50) as f32;
        let dy = get_game_logic_random_value(5, 50) as f32;
        let dest = Coord3D::new(pos.x + dx, pos.y + dy, pos.z);
        let _ = ai.ai_move_to_position(&dest);

        Ok(())
    }
}
