//! Compatibility lookup for standalone temporary weapons.
pub(super) use generals_sim::weapon::temporary::{
    TemporaryWeaponStoreFields, apply_private_fire_mutation, load_ammo_now,
    promote_temporary_weapon_status,
};

pub(super) fn store_fields_for_weapon_name(name: &str) -> Option<TemporaryWeaponStoreFields> {
    crate::game_logic::weapon_bootstrap::read_legacy_weapon_definition(name, |rule| {
        rule.map(|template| TemporaryWeaponStoreFields::from_template(template))
    })
    .ok()
    .flatten()
}
