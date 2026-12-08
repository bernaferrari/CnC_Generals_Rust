// AnimatedParticleSysBoneClientUpdate - update particle systems attached to bones.
// Ported from C++ AnimatedParticleSysBoneClientUpdate.cpp/.h.

use gamelogic::common::ObjectID;
use gamelogic::helpers::TheGameLogic;
use gamelogic::object::drawable::DrawableArcExt;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{ClientUpdateInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

pub struct AnimatedParticleSysBoneClientUpdateModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    owner_id: ObjectID,
    life: u32,
}

impl AnimatedParticleSysBoneClientUpdateModule {
    pub fn new_with_module_data(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner_id: ObjectID,
    ) -> Self {
        Self {
            module_name_key,
            module_data,
            owner_id,
            life: 0,
        }
    }

    /// Advance the admitted module before querying its receiving Draw bucket.
    pub fn client_update_with(&mut self, update_bones: impl FnOnce()) {
        self.life = self.life.wrapping_add(1);
        update_bones();
    }

    pub fn client_update(&mut self) {
        let owner_id = self.owner_id;
        self.client_update_with(|| Self::update_bones_for_legacy_owner(owner_id));
    }

    fn update_bones_for_legacy_owner(owner_id: ObjectID) {
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj_guard) = object.read() else {
            return;
        };
        let Some(drawable) = obj_guard.get_drawable() else {
            return;
        };

        let _ = drawable.update_bones_for_client_particle_systems();
    }
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = owner_id;
    }

    pub fn life(&self) -> u32 {
        self.life
    }
}

impl Module for AnimatedParticleSysBoneClientUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("AnimatedParticleSysBoneClientUpdate")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_client_update_interface(&mut self) -> Option<&mut dyn ClientUpdateInterface> {
        Some(self)
    }
}

impl ClientUpdateInterface for AnimatedParticleSysBoneClientUpdateModule {
    fn client_update(&mut self) -> bool {
        AnimatedParticleSysBoneClientUpdateModule::client_update(self);
        true
    }
}

impl Snapshotable for AnimatedParticleSysBoneClientUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        const CURRENT_VERSION: u8 = 1;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| format!("{:?}", e))?;
        let mut drawable_version: u8 = 1;
        xfer.xfer_version(&mut drawable_version, 1)
            .map_err(|e| format!("{:?}", e))?;
        let mut module_version: u8 = 1;
        xfer.xfer_version(&mut module_version, 1)
            .map_err(|e| format!("{:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::system::xfer_load::XferLoad;
    use game_engine::common::system::xfer_save::XferSave;
    use game_engine::common::thing::module::BaseModuleData;
    use std::io::Cursor;

    #[test]
    fn animated_particle_sys_bone_xfer_writes_cpp_version_only_block() {
        let module_data = ModuleDataHandle::new(BaseModuleData::new());
        let mut saved = AnimatedParticleSysBoneClientUpdateModule::new_with_module_data(11, module_data.clone(), 22);
        saved.life = 1234;

        let mut bytes = Vec::new();
        {
            let cursor = Cursor::new(&mut bytes);
            let mut save = XferSave::new(cursor, 1);
            save.open("animated_particle_sys_bone").unwrap();
            saved.xfer(&mut save).unwrap();
            save.close().unwrap();
        }

        let mut loaded = AnimatedParticleSysBoneClientUpdateModule::new_with_module_data(11, module_data, 22);
        loaded.life = 77;
        {
            let mut load = XferLoad::new(Cursor::new(bytes), 1);
            load.open("animated_particle_sys_bone").unwrap();
            loaded.xfer(&mut load).unwrap();
            load.close().unwrap();
        }

        assert_eq!(loaded.life, 77);
    }

    #[test]
    fn animated_particle_sys_bone_exposes_typed_client_update_interface() {
        let module_data = ModuleDataHandle::new(BaseModuleData::new());
        let mut module = AnimatedParticleSysBoneClientUpdateModule::new_with_module_data(11, module_data, 22);

        assert!(module.get_client_update_interface().is_some());
    }
}

#[cfg(test)]
mod receiving_update_tests {
    use super::*;
    use game_engine::common::thing::module::BaseModuleData;

    #[test]
    fn receiving_animated_update_advances_once_and_keeps_peer_independent() {
        let data = ModuleDataHandle::new(BaseModuleData::new());
        let mut a = AnimatedParticleSysBoneClientUpdateModule::new_with_module_data(1, data.clone(), 91);
        let mut b = AnimatedParticleSysBoneClientUpdateModule::new_with_module_data(1, data, 91);
        let mut callbacks = 0;
        a.client_update_with(|| callbacks += 1);
        assert_eq!(a.life(), 1);
        assert_eq!(b.life(), 0);
        assert_eq!(callbacks, 1);
        b.life = u32::MAX;
        b.client_update_with(|| callbacks += 1);
        assert_eq!(b.life(), 0);
        assert_eq!(a.life(), 1);
        assert_eq!(callbacks, 2);
    }
}
