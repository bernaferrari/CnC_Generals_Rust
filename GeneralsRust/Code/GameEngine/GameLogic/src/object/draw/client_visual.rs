//! Client-side visual hooks used by live W3D draw modules.
//!
//! GameLogic cannot depend on GameClient. Terrain decals, tread marks, texture
//! aspect, and asset preload therefore go through these registered hooks. The
//! GameClient drawable crate installs the live implementations at startup.

use crate::common::*;
use crate::object::ObjectScriptStatusBit;
use crate::object::draw::TerrainDecalType;
use std::sync::Arc;

// TerrainDecalDesc, TerrainDecalClient, TerrainTrackClient, and
// NativeTerrainTrackBinding moved to `generals_presentation::draw` under
// hq-z1ahpj.1 (re-exported below). `parking_lot::RwLock` was only used by the
// moved items and is dropped with them.
pub use generals_presentation::draw::{
    NativeTerrainTrackBinding, TerrainDecalClient, TerrainDecalDesc, TerrainTrackClient,
};

/// C++ `TerrainDecalTextureName` table in W3DModelDraw.cpp.
pub fn terrain_decal_texture_name(decal_type: TerrainDecalType) -> &'static str {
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

/// C++ `ThingTemplate::validate` default when `ShadowTexture` is empty.
pub fn leftover_default_shadow_texture(
    geom: Option<game_engine::system::geometry::GeometryType>,
    authored: &str,
) -> String {
    if !authored.is_empty() {
        return authored.to_string();
    }
    match geom {
        Some(game_engine::system::geometry::GeometryType::Box) => "shadows".to_string(),
        Some(game_engine::system::geometry::GeometryType::Sphere)
        | Some(game_engine::system::geometry::GeometryType::Cylinder) => "shadow".to_string(),
        _ => "shadow".to_string(),
    }
}

pub fn register_terrain_decal_client_in(
    services: &crate::system::engine_stores::WorldServices,
    client: Arc<dyn TerrainDecalClient>,
) {
    *services
        .terrain_decal_client()
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(client);
}

pub fn register_terrain_decal_client(client: Arc<dyn TerrainDecalClient>) {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return;
    };
    register_terrain_decal_client_in(&services, client);
}

pub fn register_terrain_track_client_in(
    services: &crate::system::engine_stores::WorldServices,
    client: Arc<dyn TerrainTrackClient>,
) {
    *services
        .terrain_track_client()
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(client);
}

pub fn register_terrain_track_client(client: Arc<dyn TerrainTrackClient>) {
    let Some(services) = crate::system::engine_stores::try_active_services() else {
        return;
    };
    register_terrain_track_client_in(&services, client);
}

/// Whether the two terrain visual client adapters are already installed on
/// this exact world. Registration checks must never probe the active world.
pub fn terrain_visual_clients_registered_in(
    services: &crate::system::engine_stores::WorldServices,
) -> bool {
    services
        .terrain_track_client()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_some()
        && services
            .terrain_decal_client()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
}

pub fn register_texture_aspect_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: fn(&str) -> Option<Real>,
) {
    *services
        .client_visuals()
        .texture_aspect_hook
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(hook);
}

pub fn register_texture_aspect_hook(hook: fn(&str) -> Option<Real>) {
    let services = crate::system::engine_stores::active_services();
    register_texture_aspect_hook_in(&services, hook);
}

pub fn register_preload_asset_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: fn(&str),
) {
    *services
        .client_visuals()
        .preload_asset_hook
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(hook);
}

pub fn register_preload_asset_hook(hook: fn(&str)) {
    let services = crate::system::engine_stores::active_services();
    register_preload_asset_hook_in(&services, hook);
}

/// Register a legacy observer for dynamic-light writes in an explicit world.
/// This is not the production delivery mechanism: a plain function pointer
/// cannot capture the receiving GameClient, and module binding can precede the
/// client-side object-to-Drawable association. The port therefore always
/// records the persistent exact-world value; this hook remains only for
/// ownerless harness instrumentation.
pub fn register_receives_dynamic_lights_hook_in(
    services: &crate::system::engine_stores::WorldServices,
    hook: fn(ObjectID, bool),
) {
    *services
        .client_visuals()
        .receives_dynamic_lights_hook
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(hook);
}

pub fn register_receives_dynamic_lights_hook(hook: fn(ObjectID, bool)) {
    let services = crate::system::engine_stores::active_services();
    register_receives_dynamic_lights_hook_in(&services, hook);
}

/// C++ `Drawable::setReceivesDynamicLights`.
///
/// Ownerless compatibility path for harnesses that never received a bound
/// visual owner. Production draw modules reach the same port through their
/// weak owner, so this active-service lookup never serves a bound module.
pub fn set_receives_dynamic_lights(object_id: ObjectID, receives: bool) {
    let services = crate::system::engine_stores::active_services();
    crate::helpers::ClientVisualHandle::new(services)
        .visual_hook_port()
        .set_receives_dynamic_lights(object_id, receives);
}

pub fn terrain_decal_client() -> Option<Arc<dyn TerrainDecalClient>> {
    let services = crate::system::engine_stores::try_active_services()?;
    services
        .terrain_decal_client()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

pub fn terrain_track_client() -> Option<Arc<dyn TerrainTrackClient>> {
    let services = crate::system::engine_stores::try_active_services()?;
    services
        .terrain_track_client()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

pub fn texture_aspect_ratio(texture_name: &str) -> Option<Real> {
    let services = crate::system::engine_stores::active_services();
    (*services
        .client_visuals()
        .texture_aspect_hook
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
    .and_then(|hook| hook(texture_name))
}

pub fn preload_draw_asset(name: &str) {
    if name.is_empty() {
        return;
    }
    let services = crate::system::engine_stores::active_services();
    if let Some(hook) = *services
        .client_visuals()
        .preload_asset_hook
        .lock()
        .unwrap_or_else(|e| e.into_inner())
    {
        hook(name);
    }
}

/// C++ `Drawable::updateHiddenStatus` (`Drawable.cpp:4631-4633`).
/// Hidden = `m_hidden || m_hiddenByStealth`; that is when retail
/// `TheInGameUI->deselectDrawable` runs.
pub fn leftover_hidden_status_deselects(hidden: bool, hidden_by_stealth: bool) -> bool {
    hidden || hidden_by_stealth
}

/// C++ `Drawable::getShouldAnimate(considerPower)` object checks (flag form).
/// Live host drains this — leftover `Object` is a different type.
pub fn object_should_animate_flags(
    consider_power: bool,
    script_underpowered: bool,
    is_disabled: bool,
    produced_at_helipad: bool,
    disabled_hacked: bool,
    disabled_paralyzed: bool,
    disabled_emp: bool,
    disabled_subdued: bool,
    disabled_unmanned: bool,
    disabled_underpowered: bool,
) -> bool {
    if consider_power && script_underpowered {
        return false;
    }
    if is_disabled {
        if !produced_at_helipad
            && (disabled_hacked
                || disabled_paralyzed
                || disabled_emp
                || disabled_subdued
                || disabled_unmanned)
        {
            return false;
        }
        if consider_power && disabled_underpowered {
            return false;
        }
    }
    true
}

/// C++ `Drawable::getShouldAnimate(considerPower)` object checks.
pub fn object_should_animate(obj: &crate::object::Object, consider_power: bool) -> bool {
    object_should_animate_flags(
        consider_power,
        obj.test_script_status_bit(ObjectScriptStatusBit::ScriptUnderpowered),
        obj.is_disabled(),
        obj.is_kind_of(KindOf::ProducedAtHelipad),
        obj.is_disabled_by_type(DisabledType::DisabledHacked),
        obj.is_disabled_by_type(DisabledType::Paralyzed),
        obj.is_disabled_by_type(DisabledType::DisabledEmp),
        obj.is_disabled_by_type(DisabledType::DisabledSubdued),
        obj.is_disabled_by_type(DisabledType::DisabledUnmanned),
        obj.is_disabled_by_type(DisabledType::DisabledUnderpowered),
    )
}

#[cfg(test)]
mod leftover_should_animate_tests {
    use super::*;

    #[test]
    fn emp_hacked_underpowered_pause_like_cpp() {
        assert!(!object_should_animate_flags(
            true, false, true, false, false, false, true, false, false, false
        ));
        assert!(!object_should_animate_flags(
            true, false, true, false, true, false, false, false, false, false
        ));
        assert!(!object_should_animate_flags(
            true, false, true, false, false, false, false, false, false, true
        ));
        assert!(object_should_animate_flags(
            false, false, true, false, false, false, false, false, false, true
        ));
        assert!(object_should_animate_flags(
            true, false, true, true, false, false, true, false, false, false
        ));
        assert!(object_should_animate_flags(
            true, false, false, false, false, false, false, false, false, false
        ));
    }

    #[test]
    fn hidden_or_stealth_invisible_deselects() {
        assert!(leftover_hidden_status_deselects(true, false));
        assert!(leftover_hidden_status_deselects(false, true));
        assert!(!leftover_hidden_status_deselects(false, false));
    }
}
