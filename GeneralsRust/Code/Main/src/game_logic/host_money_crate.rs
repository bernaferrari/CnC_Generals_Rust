//! Resolve money crate collide parameters from the host asset manager.

pub use generals_sim::money_crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game_logic) enum SalvageReward {
    Armor,
    Weapon,
    Promotion,
    Cash(u32),
}

impl crate::game_logic::GameLogic {
    /// Resolve legacy gates once on admission. The registered entry travels
    /// with a save, so a later contact never consults another world's assets.
    pub(in crate::game_logic) fn admit_crate_gates(&mut self, id: crate::game_logic::ObjectId) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let Some(assets) = self.application_assets() else {
            return;
        };
        let gates = {
            let Ok(assets) = assets.lock() else { return };
            let Some(definition) = assets.get_object_definition(&object.identity.template_name)
            else {
                return;
            };
            crate_collision_gates(definition)
        };
        self.economy
            .income
            .host_money_crates
            .apply_crate_collide_gates(id, gates);
    }
}

fn crate_collision_gates(definition: &crate::assets::ObjectDefinition) -> CrateCollisionGates {
    use game_engine::common::system::kind_of::KindOfMask;
    let modules = definition.behavior_modules.iter().filter(|module| {
        module
            .class_name
            .as_bytes()
            .windows(b"cratecollide".len())
            .any(|name| name.eq_ignore_ascii_case(b"cratecollide"))
    });
    let attr = |key: &str| {
        modules.clone().find_map(|module| {
            module
                .attributes
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value.as_str())
        })
    };
    let flag = |key| {
        attr(key).is_some_and(|raw| {
            matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "yes" | "true" | "1" | "on"
            )
        })
    };
    let kinds = |key| {
        KindOfMask::parse_ini(KindOfMask::empty(), attr(key)?)
            .ok()
            .map(|mask| mask.bits())
    };
    CrateCollisionGates {
        human_only: flag("HumanOnly"),
        forbid_owner_player: flag("ForbidOwnerPlayer"),
        required_kind_of: kinds("RequiredKindOf"),
        forbidden_kind_of: kinds("ForbiddenKindOf"),
        pickup_science: attr("PickupScience")
            .map(str::trim)
            .filter(|name| {
                !name.is_empty()
                    && !name.eq_ignore_ascii_case("NONE")
                    && !name.eq_ignore_ascii_case("SCIENCE_INVALID")
            })
            .map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    #[test]
    fn supply_drop_crate_money_constants() {
        assert_eq!(SUPPLY_DROP_CRATE_MONEY_PROVIDED, 250);
        assert_eq!(SUPPLY_DROP_CRATE_SUPPLY_LINES_BOOST, 25);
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
    fn crate_picker_kind_gates() {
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
    }

    #[test]
    fn crate_presentation_parameters() {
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
