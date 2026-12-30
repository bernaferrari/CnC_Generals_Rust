//! Object.cpp:2410-2436 and WeaponSet.cpp:275-320. The controlling player
//! supplies research and this match's selected WeaponSet supplies slot data.
use crate::assets::ini_template_loader::{
    WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
};
use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
use glam::Vec3;

#[test]
fn late_spawn_uses_only_its_controllers_research() {
    for (primary, upgrade, slot) in [
        (
            "RangerAdvancedCombatRifle",
            "Upgrade_AmericaRangerFlashBangGrenade",
            1,
        ),
        ("Comanche20mmCannonWeapon", "Upgrade_ComancheRocketPods", 2),
    ] {
        let mut world = GameLogic::new();
        let mut owner = Player::new(0, Team::USA, "First", true);
        owner.add_completed_upgrade(upgrade);
        world.add_player(owner);
        world.add_player(Player::new(7, Team::USA, "Second", false));
        let mut tpl = ThingTemplate::new("SharedChassis");
        tpl.add_kind_of(KindOf::Vehicle)
            .set_health(100.)
            .set_primary_weapon_name(primary);
        world.definitions.templates.insert(tpl.name.clone(), tpl);
        for (controller, expected) in [(7, false), (0, true)] {
            let id = world
                .create_object_for_player("SharedChassis", controller, Vec3::ZERO)
                .unwrap();
            let actor = world.host_object(id).unwrap();
            assert_eq!(
                actor.armament.slot(slot).is_some(),
                expected,
                "{primary} player {controller}"
            );
            assert_eq!(
                actor.has_upgrade_tag(upgrade),
                expected,
                "{primary} player {controller}"
            );
        }
    }
}

#[test]
fn factory_keeps_catalog_stats_and_never_invents_secondary_slots() {
    for (chassis, primary) in [
        ("GLAInfantryRebel", "GLARebelMachineGun"),
        ("ChinaTankGattling", "GattlingTankGun"),
        ("Defense", "GattlingBuildingGun"),
        ("RenamedRebel", "GLARebelMachineGun"),
    ] {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::GLA, "Owner", true));
        let object = format!(
            "Object {chassis}\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY {primary}\nEnd\nEnd\n"
        );
        world
            .admit_object_ini_sources([("unit.ini".into(), object)])
            .unwrap();
        let weapon =
            format!("Weapon {primary}\nPrimaryDamage = 43\nAttackRange = 317\nClipSize = 9\nEnd\n");
        let mut weapons = std::collections::HashMap::new();
        assert_eq!(
            parse_weapon_definitions_ini_into(
                &mut weapons,
                &weapon,
                WeaponDefinitionLoadType::Normal
            ),
            1
        );
        world
            .admit_weapon_content_snapshot(
                weapons
                    .into_values()
                    .map(|rule| (rule.name.clone(), rule))
                    .collect(),
                &[],
            )
            .unwrap();
        world.set_current_frame(123);
        let id = world
            .create_object_for_player(chassis, 0, Vec3::ZERO)
            .unwrap();
        let actor = world.host_object(id).unwrap();
        let gun = actor.armament.slot(0).unwrap();
        assert_eq!(
            (gun.damage, gun.range, gun.ammo),
            (43., 317., Some(9)),
            "{primary}"
        );
        assert_eq!(gun.next_fire_frame, 123);
        assert!(actor.armament.slot(1).is_none(), "{primary}");
    }
}

#[test]
fn advanced_training_adds_one_scalar_even_with_duplicate_case_aliases() {
    use crate::game_logic::host_unit_training::UPGRADE_AMERICA_ADVANCED_TRAINING as training;

    for names in [
        [training.to_lowercase(), training.to_owned()],
        [training.to_owned(), training.to_lowercase()],
    ] {
        let mut world = GameLogic::new();
        let mut owner = Player::new(0, Team::USA, "Owner", true);
        for name in names {
            owner.add_completed_upgrade(&name);
        }
        world.add_player(owner);
        let mut unit = ThingTemplate::new("Infantry");
        unit.add_kind_of(KindOf::Infantry).set_health(100.);
        world.definitions.templates.insert(unit.name.clone(), unit);
        let id = world
            .create_object_for_player("Infantry", 0, Vec3::ZERO)
            .unwrap();
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.veterancy.experience_scalar, 2.);
        assert!(actor.has_upgrade_tag(training));
    }
}
