//! Client-side visual hooks used by live W3D draw modules.
//!
//! GameLogic cannot depend on GameClient. Terrain decals, tread marks, texture
//! aspect, and asset preload therefore go through these registered hooks. The
//! GameClient drawable crate installs the live implementations at startup.

use crate::common::*;
use crate::object::ObjectScriptStatusBit;
use crate::object::draw::TerrainDecalType;
use generals_presentation::draw::DrawAnimationStatus;
use std::sync::Arc;

// TerrainDecalDesc, TerrainDecalClient, TerrainTrackClient, and
// NativeTerrainTrackBinding moved to `generals_presentation::draw` under
// hq-z1ahpj.1 (re-exported below). `parking_lot::RwLock` was only used by the
// moved items and is dropped with them.
pub(crate) use generals_presentation::draw::NativeTerrainTrackBinding;
pub(crate) use generals_presentation::draw::TerrainDecalClient;
pub(crate) use generals_presentation::draw::TerrainDecalDesc;
pub(crate) use generals_presentation::draw::TerrainTrackClient;

/// C++ `TerrainDecalTextureName` table in W3DModelDraw.cpp.
pub(crate) fn terrain_decal_texture_name(decal_type: TerrainDecalType) -> &'static str {
    match decal_type {
        // `ALLOW_DEMORALIZE` is not defined in this build, so slot 0 is the
        // obsolete placeholder, not `DM_RING`.
        TerrainDecalType::Demoralized => "TERRAIN_DECAL_DEMORALIZED_OBSOLETE",
        TerrainDecalType::Horde => "EXHorde",
        TerrainDecalType::HordeWithNationalismUpgrade => "EXHorde_UP",
        TerrainDecalType::HordeVehicle => "EXHordeB",
        TerrainDecalType::HordeWithNationalismUpgradeVehicle => "EXHordeB_UP",
        TerrainDecalType::Crate => "EXJunkCrate",
        TerrainDecalType::HordeWithFanaticismUpgrade => "EXHordeC_UP",
        TerrainDecalType::ChemSuit => "EXChemSuit",
        TerrainDecalType::None | TerrainDecalType::ShadowTexture => "",
    }
}

pub fn register_terrain_decal_client_in(
    services: &crate::system::engine_stores::WorldServices,
    client: Arc<dyn TerrainDecalClient>,
) {
    *services.terrain_decal_client().lock() = Some(client);
}

pub fn register_terrain_track_client_in(
    services: &crate::system::engine_stores::WorldServices,
    client: Arc<dyn TerrainTrackClient>,
) {
    *services.terrain_track_client().lock() = Some(client);
}

/// Whether the two terrain visual client adapters are already installed on
/// this exact world. Registration checks must never probe the active world.
pub fn terrain_visual_clients_registered_in(
    services: &crate::system::engine_stores::WorldServices,
) -> bool {
    services.terrain_track_client().lock().is_some()
        && services.terrain_decal_client().lock().is_some()
}

pub fn register_texture_aspect_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: fn(&str) -> Option<Real>,
) {
    services
        .client_visuals()
        .hooks
        .lock()
        .texture_aspect_hook = Some(hook);
}

pub fn register_preload_asset_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: fn(&str),
) {
    services
        .client_visuals()
        .hooks
        .lock()
        .preload_asset_hook = Some(hook);
}

pub(crate) fn texture_aspect_ratio(texture_name: &str) -> Option<Real> {
    let services = crate::system::engine_stores::active_services();
    let hook = services
        .client_visuals()
        .hooks
        .lock()
        .texture_aspect_hook;
    hook.and_then(|hook| hook(texture_name))
}


