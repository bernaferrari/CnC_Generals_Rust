// AnimatedParticleSysBoneClientUpdate - update particle systems attached to bones.
// Ported from C++ AnimatedParticleSysBoneClientUpdate.cpp/.h.

use generals_game_domain::primitives::ObjectID;
use gamelogic::helpers::TheGameLogic;
use gamelogic::object::drawable::DrawableArcExt;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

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

}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::thing::module::BaseModuleData;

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
