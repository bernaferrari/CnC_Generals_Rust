//! Resolve money crate collide parameters from the host asset manager.

pub use generals_sim::money_crate::*;

pub(crate) fn crate_collision_gates(template_name: &str) -> CrateCollisionGates {
    CrateCollisionGates {
        human_only: crate_object_human_only(template_name),
        forbid_owner_player: crate_object_forbid_owner(template_name),
        required_kind_of: crate_object_required_kindof(template_name),
        forbidden_kind_of: crate_object_forbidden_kindof(template_name),
        pickup_science: crate_object_pickup_science(template_name),
    }
}

/// C++ CrateCollide `PickupScience` on the crate object's collide module.
pub fn crate_object_pickup_science(template_name: &str) -> Option<String> {
    let raw = crate_collide_module_attr(template_name, "PickupScience")?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("NONE")
        || trimmed.eq_ignore_ascii_case("SCIENCE_INVALID")
    {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// C++ CrateCollide `HumanOnly` on the crate object's collide module.
pub fn crate_object_human_only(template_name: &str) -> bool {
    crate_collide_module_bool(template_name, "HumanOnly")
}

/// C++ CrateCollide `ForbidOwnerPlayer` on the crate object's collide module.
pub fn crate_object_forbid_owner(template_name: &str) -> bool {
    crate_collide_module_bool(template_name, "ForbidOwnerPlayer")
}

/// C++ `RequiredKindOf` mask from the crate object's CrateCollide module.
pub fn crate_object_required_kindof(template_name: &str) -> Option<u128> {
    crate_collide_module_kindof(template_name, "RequiredKindOf")
}

/// C++ `ForbiddenKindOf` mask from the crate object's CrateCollide module.
pub fn crate_object_forbidden_kindof(template_name: &str) -> Option<u128> {
    crate_collide_module_kindof(template_name, "ForbiddenKindOf")
}

fn crate_collide_module_attr(template_name: &str, key: &str) -> Option<String> {
    let manager = crate::assets::get_asset_manager()?;
    let guard = manager.lock().ok()?;
    let definition = guard.get_object_definition(template_name)?;
    definition.behavior_modules.iter().find_map(|module| {
        if !module
            .class_name
            .to_ascii_lowercase()
            .contains("cratecollide")
        {
            return None;
        }
        module
            .attributes
            .iter()
            .find(|(attr, _)| attr.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.clone())
    })
}

fn crate_collide_module_bool(template_name: &str, key: &str) -> bool {
    crate_collide_module_attr(template_name, key).is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "yes" | "true" | "1" | "on"
        )
    })
}

fn crate_collide_module_kindof(template_name: &str, key: &str) -> Option<u128> {
    let raw = crate_collide_module_attr(template_name, key)?;
    game_engine::common::system::kind_of::KindOfMask::parse_ini(
        game_engine::common::system::kind_of::KindOfMask::empty(),
        &raw,
    )
    .ok()
    .map(|mask| mask.bits())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    #[test]
    fn supply_drop_crate_money_constants() {
        assert_eq!(SUPPLY_DROP_CRATE_MONEY_PROVIDED, 250);
        assert_eq!(SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST, 25);
        assert!(MONEY_CRATE_BUILDING_PICKUP_RADIUS >= 50.0);
    }

    #[test]
    fn unit_pickup_credits_and_forgets_crate() {
        let mut reg = HostMoneyCrateRegistry::new();
        let crate_id = ObjectId(10);
        reg.register_supply_drop_crate(crate_id);
        assert_eq!(reg.crate_count(), 1);
        let (amount, boost) =
            HostMoneyCrateRegistry::cash_for_pickup(reg.get(crate_id).unwrap(), false);
        assert_eq!(amount, 250);
        assert_eq!(boost, 0);
        assert!(reg.record_pickup(crate_id, amount, boost, false));
        assert_eq!(reg.unit_pickups, 1);
        assert!(!reg.contains(crate_id));
        assert_eq!(reg.cash_total, 250);
    }

    #[test]
    fn supply_lines_boost_residual() {
        let mut reg = HostMoneyCrateRegistry::new();
        let crate_id = ObjectId(11);
        reg.register_supply_drop_crate(crate_id);
        let (amount, boost) =
            HostMoneyCrateRegistry::cash_for_pickup(reg.get(crate_id).unwrap(), true);
        assert_eq!(amount, 275);
        assert_eq!(boost, 25);
        assert!(reg.record_pickup(crate_id, amount, boost, true));
        assert_eq!(reg.building_pickups, 1);
        assert_eq!(reg.supply_lines_boost_cash_total, 25);
    }

    #[test]
    fn legal_picker_gates() {
        // Alive non-neutral unit on ground.
        assert!(HostMoneyCrateRegistry::is_legal_unit_picker(
            true, false, false, false, false, false, true
        ));
        // Neutral rejected.
        assert!(!HostMoneyCrateRegistry::is_legal_unit_picker(
            true, true, false, false, false, false, true
        ));
        // Structure is not a unit picker.
        assert!(!HostMoneyCrateRegistry::is_legal_unit_picker(
            true, false, true, false, false, false, true
        ));
        // ForbiddenKindOf PROJECTILE residual.
        assert!(!HostMoneyCrateRegistry::is_legal_unit_picker(
            true, false, false, true, false, false, true
        ));
        // Parachute picker residual.
        assert!(!HostMoneyCrateRegistry::is_legal_unit_picker(
            true, false, false, false, true, false, true
        ));
        // Above-terrain residual blocks unit path.
        assert!(!HostMoneyCrateRegistry::is_legal_unit_picker(
            true, false, false, false, false, true, true
        ));
        // C++ getAIUpdateInterface()==NULL (mines / no-AI pickers).
        assert!(!HostMoneyCrateRegistry::is_legal_unit_picker(
            true, false, false, false, false, false, false
        ));
        assert!(!HostMoneyCrateRegistry::picker_has_ai_update(
            false, true, false, false
        ));
        let projectile = game_engine::common::system::kind_of::KindOfMask::PROJECTILE.bits();
        assert!(HostMoneyCrateRegistry::picker_matches_kindof(
            0, 0, projectile
        ));
        assert!(!HostMoneyCrateRegistry::picker_matches_kindof(
            projectile, 0, projectile
        ));
        let vehicle = game_engine::common::system::kind_of::KindOfMask::VEHICLE.bits();
        assert!(HostMoneyCrateRegistry::picker_matches_kindof(
            vehicle, vehicle, 0
        ));
        assert!(!HostMoneyCrateRegistry::picker_matches_kindof(
            0, vehicle, 0
        ));
        assert!(HostMoneyCrateRegistry::is_legal_building_picker(
            true, false, true, true, true
        ));
        assert!(!HostMoneyCrateRegistry::is_legal_building_picker(
            true, false, true, true, false
        ));
        let anim = HostMoneyCrateRegistry::money_pickup_anim(
            ObjectId(1),
            ObjectId(2),
            Vec3::new(1.0, 0.0, 1.0),
            10,
        );
        assert_eq!(anim.template, "MoneyPickUp");
        assert!((anim.display_time_seconds - 4.0).abs() < 0.01);
        assert!((anim.z_rise_per_second - 15.0).abs() < 0.01);
        assert!(anim.fades);
        let ft = HostMoneyCrateRegistry::money_floating_text(
            ObjectId(1),
            ObjectId(2),
            Vec3::new(1.0, 0.0, 1.0),
            250,
            10,
        );
        assert_eq!(ft.text, "+$250");
        assert_eq!(ft.text_key, "GUI:AddCash");
        assert!((ft.position.y - 20.0).abs() < 0.01);
        assert_eq!(ft.color_rgba, (0, 255, 0, 255));
        let salvage_ft = HostMoneyCrateRegistry::salvage_money_floating_text(
            ObjectId(1),
            ObjectId(2),
            Vec3::new(1.0, 0.0, 1.0),
            40,
            10,
            (67, 104, 254),
        );
        assert_eq!(salvage_ft.text, "+$40");
        assert_eq!(salvage_ft.text_key, "GUI:AddCash");
        assert!((salvage_ft.position.y - 10.0).abs() < 0.01);
        assert_eq!(salvage_ft.color_rgba, (67, 104, 254, 230));

        let _ = Team::USA;
    }

    #[test]
    fn money_pickup_anim_records_presentation() {
        let mut reg = HostMoneyCrateRegistry::new();
        let anim =
            HostMoneyCrateRegistry::money_pickup_anim(ObjectId(3), ObjectId(4), Vec3::ZERO, 5);
        reg.record_money_pickup_anim(anim);
        assert!(
            reg.money_pickup_animation_history
                .iter()
                .any(|a| a.template == "MoneyPickUp")
        );
        assert_eq!(reg.money_pickup_animation_history_total, 1);
        let ft = HostMoneyCrateRegistry::money_floating_text(
            ObjectId(3),
            ObjectId(4),
            Vec3::new(5.0, 0.0, 5.0),
            250,
            5,
        );
        reg.record_money_floating_text(ft);
        assert!(
            reg.money_floating_texts
                .iter()
                .any(|t| t.amount == 250 && t.text_key == "GUI:AddCash")
        );
        assert_eq!(reg.money_floating_texts_total, 1);
        reg.record_above_terrain_unit_reject();
        assert!(reg.above_terrain_unit_rejects > 0);
        reg.record_forbidden_kindof_reject();
        assert!(reg.forbidden_kindof_rejects > 0);
    }
}
