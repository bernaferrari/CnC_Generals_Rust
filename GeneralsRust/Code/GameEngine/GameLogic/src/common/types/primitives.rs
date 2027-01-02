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

#[derive(Clone)]
pub(crate) struct TemplateModuleInfo {
    pub(crate) name: AsciiString,
    pub(crate) module_tag: AsciiString,
    pub(crate) data: game_engine::common::thing::module::ModuleDataHandle,
    pub(crate) interface_mask: ModuleInterfaceType,
}

impl TemplateModuleInfo {
    pub(crate) fn interface_flags(&self) -> ModuleInterfaceType {
        self.interface_mask
    }
}


/// Helper trait to enable downcasting from trait objects.
pub(crate) trait AsAny {
    fn as_any(&self) -> &dyn std::any::Any;
}

impl<T: std::any::Any> AsAny for T {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

}

