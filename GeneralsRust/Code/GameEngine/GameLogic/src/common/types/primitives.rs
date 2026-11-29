// Primitive aliases, coordinates, ModuleData, and Color
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.
//
// Pure leaf primitives (Coord3D/Real/ObjectID/Color/consts, region and
// team/player id types, particle/FX id aliases, EmissionVolumeType) moved to
// `generals_game_domain::primitives` under hq-z1ahpj.1 and are re-exported
// below so `crate::common::*` paths keep resolving. Engine- and sim-coupled
// items stay here.

pub use generals_game_domain::primitives::*;

pub use super::xfer::{Xfer, XferBlockSize, XferMode, XferStatus, XferVersion};

#[derive(Clone)]
pub struct TemplateModuleInfo {
    pub name: AsciiString,
    pub module_tag: AsciiString,
    pub data: game_engine::common::thing::module::ModuleDataHandle,
    pub interface_mask: ModuleInterfaceType,
}

impl TemplateModuleInfo {
    pub fn interface_flags(&self) -> ModuleInterfaceType {
        self.interface_mask
    }
}

pub use generals_sim::combat::projectile_flight::build_transform_matrix;

/// Helper trait to enable downcasting from trait objects.
pub trait AsAny {
    fn as_any(&self) -> &dyn std::any::Any;
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

impl<T: std::any::Any> AsAny for T {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Module data base trait for all behavior modules
pub trait ModuleData: AsAny + Send + Sync + std::fmt::Debug + std::any::Any {
    /// Returns the canonical module type name (mirrors C++ ModuleDataClass::Get_Module_Name).
    fn get_module_type(&self) -> &str {
        let full = std::any::type_name::<Self>();
        full.rsplit("::").next().unwrap_or(full)
    }

    fn get_radar_update_config(
        &self,
    ) -> Option<game_engine::common::thing::module::RadarUpdateConfig> {
        None
    }

    fn get_active_shroud_upgrade_config(
        &self,
    ) -> Option<game_engine::common::thing::module::ActiveShroudUpgradeConfig> {
        None
    }

    fn get_radar_upgrade_config(
        &self,
    ) -> Option<game_engine::common::thing::module::RadarUpgradeConfig> {
        None
    }

    fn get_dynamic_shroud_clearing_range_update_config(
        &self,
    ) -> Option<game_engine::common::thing::module::DynamicShroudClearingRangeUpdateConfig> {
        None
    }

    fn get_shroud_crate_collide_config(
        &self,
    ) -> Option<game_engine::common::thing::module::ShroudCrateCollideConfig> {
        None
    }
}

impl dyn ModuleData {
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.as_any().downcast_ref::<T>()
    }
}
