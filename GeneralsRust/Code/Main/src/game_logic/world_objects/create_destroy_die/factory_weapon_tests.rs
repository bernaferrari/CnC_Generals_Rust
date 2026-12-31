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

fn weapon_row_world(rows: &str) -> (GameLogic, crate::game_logic::ObjectId) {
    use crate::fixture_content::{FixtureWeapon, fixture_weapon_rules};

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Owner", true));
    let object = format!(
        "Object TestVehicle\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{rows}\nEnd\n"
    );
    world
        .admit_object_ini_sources([("unit.ini".into(), object)])
        .unwrap();
    let rules = fixture_weapon_rules(&[
        FixtureWeapon::new("Gun")
            .damage(43.)
            .range(310.)
            .field("ClipSize = 9"),
        FixtureWeapon::new("Rocket")
            .damage(77.)
            .range(360.)
            .field("ClipSize = 2"),
    ]);
    world.admit_weapon_content_snapshot(rules, &[]).unwrap();
    world.set_current_frame(123);
    let id = world
        .create_object_for_player("TestVehicle", 0, Vec3::ZERO)
        .unwrap();
    (world, id)
}

#[test]
fn factory_instantiates_the_best_zero_flag_match_even_without_an_unconditional_row() {
    // SparseMatchFinder.h:99-150 minimizes unmatched bits after maximizing overlap.
    let (world, id) = weapon_row_world(
        "WeaponSet\nConditions = VETERAN PLAYER_UPGRADE\nWeapon = PRIMARY Rocket\nEnd\n\
         WeaponSet\nConditions = VETERAN\nWeapon = PRIMARY Gun\nEnd",
    );
    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.selected_weapon_name(0), Some("Gun"));
    let weapon = actor
        .armament
        .slot(0)
        .expect("selected row is actually armed");
    assert_eq!(
        (weapon.damage, weapon.ammo, weapon.next_fire_frame),
        (43., Some(9), 123)
    );
}

#[test]
fn shared_reload_follows_the_selected_row_in_both_directions() {
    // Weapon.cpp:1878-1908. Full clips do not restart unless the current set shares.
    let rows = |base, upgraded| {
        format!(
            "WeaponSet\nConditions = None\nShareWeaponReloadTime = {base}\nWeapon = PRIMARY Gun\nWeapon = SECONDARY Rocket\nEnd\n\
         WeaponSet\nConditions = PLAYER_UPGRADE\nShareWeaponReloadTime = {upgraded}\nWeapon = PRIMARY Rocket\nWeapon = SECONDARY Gun\nEnd"
        )
    };
    let (mut a, first) = weapon_row_world(&rows("No", "Yes"));
    let (mut b, second) = weapon_row_world(&rows("Yes", "No"));
    assert_eq!(first, second);
    for (world, base_shares) in [(&mut a, false), (&mut b, true)] {
        let actor = world.host_object_mut(first).unwrap();
        for (enabled, start) in [(true, 200), (false, 300)] {
            actor.set_weapon_condition_at_frame(3, enabled, start);
            actor.reload_all_ammo_at_frame(start + 10);
            let deadline = if enabled != base_shares {
                start + 10
            } else {
                start
            };
            for slot in [0, 1] {
                assert_eq!(actor.armament.slot(slot).unwrap().next_fire_frame, deadline);
            }
        }
    }
}

#[test]
fn veterancy_keeps_catalog_weapon_stats_when_the_same_row_stays_selected() {
    use crate::game_logic::VeterancyLevel;
    let (mut world, id) =
        weapon_row_world("WeaponSet\nConditions = None\nWeapon = PRIMARY Gun\nEnd");
    let original = world.host_object(id).unwrap().armament.slot(0).unwrap();
    let values = (original.damage, original.reload_time);
    world
        .set_exact_veterancy_level_with_upgrade_callback_quiet(
            id,
            VeterancyLevel::Veteran,
            &mut Default::default(),
        )
        .unwrap();
    let veteran = world.host_object(id).unwrap();
    assert!(veteran.armament.upgrades.weapon_bonus_veteran);
    let gun = veteran.armament.slot(0).unwrap();
    assert_eq!((gun.damage, gun.reload_time), values);
}

#[test]
fn rejected_factory_content_keeps_existing_templates_and_weapons() {
    use crate::assets::ReceivingObjectContent;
    use generals_sim::weapon::{WeaponCatalog, WeaponDefinition};

    let mut world = GameLogic::new();
    world
        .definitions
        .templates
        .insert("Existing".into(), ThingTemplate::new("Existing"));
    world
        .admit_receiving_weapon_snapshot(vec![(
            "OldGun".into(),
            WeaponDefinition::new("OldGun".into()),
        )])
        .unwrap();
    let incoming = WeaponCatalog::from_named_definitions(vec![(
        "NewGun".into(),
        WeaponDefinition::new("NewGun".into()),
    )])
    .unwrap();
    let source = |refund| {
        ReceivingObjectContent::from_sources([(
        "invalid-refund.ini".into(),
        format!("Object Replacement\nKindOf = VEHICLE SELECTABLE\nRefundValue = {refund}\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"),
    )]).unwrap()
    };
    let error = world
        .admit_receiving_module_content_with_weapons(source(65536), Some(incoming.clone()))
        .unwrap_err();
    assert!(error.contains("RefundValue"), "{error}");
    let rules = &world.rules.combat_rules;
    for catalog in [&rules.weapon_definition_base, &rules.weapon_definitions] {
        let catalog = catalog.as_ref().unwrap();
        assert!(catalog.get("oldgun").is_some());
        assert!(catalog.get("newgun").is_none());
    }
    assert!(world.definitions.templates.contains_key("Existing"));
    assert!(
        world
            .definitions
            .object_content
            .receiving_object_definitions
            .is_none()
    );
    world
        .admit_receiving_module_content_with_weapons(source(65535), Some(incoming))
        .unwrap();
    assert!(world.definitions.templates.contains_key("Replacement"));
    assert!(
        world
            .rules
            .combat_rules
            .weapon_definitions
            .as_ref()
            .unwrap()
            .get("newgun")
            .is_some()
    );
}
