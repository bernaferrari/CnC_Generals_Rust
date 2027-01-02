// BeaconClientUpdate - client-side beacon pulses and smoke.
// Ported from C++ BeaconClientUpdate.cpp/.h.

use generals_game_domain::primitives::{Color, Coord3D, LOGICFRAMES_PER_SECOND, ObjectID, Real, UnsignedInt};
use gamelogic::helpers::{TheGameLogic, TheParticleSystemManager};
use gamelogic::object::drawable::DrawableArcExt;
use game_engine::common::system::radar::{
    Coord3D as RadarCoord3D, RadarEventType, get_radar_system,
};
use game_engine::common::thing::beacon_client_update::{
    BeaconClientUpdateModuleData, resolve_beacon_smoke_template_with_lookup,
};
use game_engine::common::thing::module::{
    Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
};
use std::sync::Arc;

pub struct BeaconClientUpdateModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    owner_id: ObjectID,
    particle_system_id: Option<u32>,
    last_radar_pulse: UnsignedInt,
}

impl BeaconClientUpdateModule {
    /// Binding follows the complete receiving Drawable constructor.
    pub fn bind_owner_id(&mut self, owner_id: ObjectID) {
        self.owner_id = owner_id;
    }

    pub fn new_with_module_data(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner_id: ObjectID,
    ) -> Self {
        Self::new_at_with_module_data(
            module_name_key,
            module_data,
            owner_id,
            TheGameLogic::get_frame(),
        )
    }

    pub fn new_at_with_module_data(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner_id: ObjectID,
        logic_frame: u32,
    ) -> Self {
        Self {
            module_name_key,
            module_data,
            owner_id,
            particle_system_id: None,
            last_radar_pulse: logic_frame,
        }
    }

}

impl Module for BeaconClientUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("BeaconClientUpdate")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

}

use gamelogic::object::draw::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::{DrawableModuleState, BeaconUpdateState};

impl DrawableContinuation for BeaconClientUpdateModule {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        Ok(DrawableModuleState::Beacon(BeaconUpdateState {
            particle_system_id: self.particle_system_id.filter(|&id| id != 0),
            last_radar_pulse: self.last_radar_pulse,
        }))
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::Beacon(state) = state else {
            return Err("expected beacon continuation".to_owned());
        };
        self.particle_system_id = state.particle_system_id.filter(|&id| id != 0);
        self.last_radar_pulse = state.last_radar_pulse;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beacon_smoke_uses_exact_house_color_template_when_available() {
        let color = Color {
            r: 0x12,
            g: 0x34,
            b: 0x56,
            a: 0xff,
        };
        let resolved =
            resolve_beacon_smoke_template_with_lookup(color, |name| {
                name == "BeaconSmoke123456"
            });

        assert_eq!(resolved, Some(("BeaconSmoke123456".to_string(), None)));
    }

    #[test]
    fn beacon_smoke_falls_back_to_white_template_with_tint() {
        let color = Color {
            r: 0x0a,
            g: 0xb0,
            b: 0xff,
            a: 0xff,
        };
        let resolved =
            resolve_beacon_smoke_template_with_lookup(color, |name| {
                name == "BeaconSmokeFFFFFF"
            });

        assert_eq!(
            resolved,
            Some(("BeaconSmokeFFFFFF".to_string(), Some(color)))
        );
    }

    #[test]
    fn beacon_client_update_builds_from_erased_module_data() {
        let mut data = BeaconClientUpdateModuleData::default();
        data.frames_between_radar_pulses = 90;
        data.radar_pulse_duration = 12;
        let handle = ModuleDataHandle::new(data);
        let module = BeaconClientUpdateModule::new_with_module_data(11, handle.clone(), 22);
        assert!(ModuleDataHandle::ptr_eq(&module.module_data, &handle));
        let config = module.module_data.read().get_beacon_client_update_config().unwrap();
        assert_eq!(config.frames_between_radar_pulses, 90);
        assert_eq!(config.radar_pulse_duration, 12);
    }
}
