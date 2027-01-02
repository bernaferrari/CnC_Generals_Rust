//
// Pure leaf primitives (Coord3D/Real/ObjectID/Color/consts, region and
// team/player id types, particle/FX id aliases, EmissionVolumeType) moved to
// `generals_game_domain::primitives` under hq-z1ahpj.1 and are re-exported
// below so `crate::common::*` paths keep resolving. Engine- and sim-coupled
// items stay here.

pub use generals_game_domain::primitives::*;

#[derive(Clone)]
pub(crate) struct TemplateModuleInfo {
}

/// Helper trait to enable downcasting from trait objects.
pub(crate) trait AsAny {
}

impl<T: std::any::Any> AsAny for T {
}
