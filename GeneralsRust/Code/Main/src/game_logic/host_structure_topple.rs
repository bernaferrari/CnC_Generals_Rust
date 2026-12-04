//! Main bindings for StructureToppleUpdate authoring, weapon lookup, and FX dispatch.
use glam::Vec3;

#[path = "host_structure_topple/definition.rs"]
pub(crate) mod definition;
#[path = "host_structure_topple/pose.rs"]
pub(crate) mod pose;

use generals_sim::structure_topple::StructureToppleEffects;
pub use generals_sim::structure_topple::{
    STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME, StructureToppleCrushSample, StructureToppleFxEvent,
    StructureToppleRuntime as HostStructureToppleData,
    StructureToppleState as HostStructureToppleState, TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE,
    TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS,
};

/// Resolve CrushingWeaponName PrimaryDamage / PrimaryDamageRadius.
/// Store miss on the retail name uses Weapon.ini residuals; empty name is a no-op.
pub(crate) fn resolve_crushing_weapon(
    catalog: Option<&generals_sim::weapon::WeaponCatalog>,
    name: &str,
) -> (f32, f32) {
    if name.trim().is_empty() {
        return (0.0, 0.0);
    }
    if let Some(catalog) = catalog {
        return catalog
            .get(&name.trim().to_ascii_lowercase())
            .map_or((0.0, 0.0), |weapon| {
                (weapon.primary_damage, weapon.primary_damage_radius.max(0.0))
            });
    }
    let from_store = gamelogic::weapon::with_weapon_store(|store| {
        store
            .find_weapon_template(name)
            .map(|wt| (wt.primary_damage, wt.primary_damage_radius))
    })
    .ok()
    .flatten();
    if let Some((dmg, radius)) = from_store {
        return (dmg, radius.max(0.0));
    }
    if name.eq_ignore_ascii_case(STRUCTURE_TOPPLE_CRUSHING_WEAPON_NAME) {
        (
            TOPPLED_STRUCTURE_WEAPON_PRIMARY_DAMAGE,
            TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS,
        )
    } else {
        (0.0, 0.0)
    }
}

/// Leftover `TheFXList` Start/Delay `doFXPos` + Done/Angle `doFXObj`.
pub(crate) fn dispatch_pending_fx(
    runtime: &mut HostStructureToppleData,
    object_id: u32,
    object_pos: Vec3,
    orientation: f32,
    player_index: i32,
) {
    let events = runtime.take_pending_fx();
    for ev in events {
        if ev.at_object {
            crate::game_logic::publish_host_fx_object(
                object_id,
                object_pos,
                orientation,
                player_index,
            );
            let _ = crate::game_logic::dispatch_fx_list_at_object(&ev.name, object_id, None);
        } else {
            let _ =
                crate::game_logic::dispatch_fx_list_at_pos(&ev.name, Vec3::new(ev.x, ev.y, ev.z));
        }
    }
}
