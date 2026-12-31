use super::*;
use crate::system::engine_stores::{new_world_services, with_world_services};
use game_engine::common::common_services::with_common_services;
use game_engine::common::ini::ini_weapon::WeaponTemplate as ParsedWeapon;

fn define(world: &WorldServices, name: &str, damage: f32) {
    let mut weapon = ParsedWeapon::new(name.into());
    weapon.primary_damage = damage;
    world
        .common()
        .ini
        .weapon_handle()
        .write()
        .register_template(weapon);
}

#[test]
fn receiving_world_supplies_definitions_and_name_keys_inside_a_foreign_parser_scope() {
    let owner = new_world_services();
    let peer = new_world_services();
    define(&owner, "Shared", 17.);
    define(&peer, "Shared", 83.);
    let expected_key = NameKeyGenerator::name_to_key_on(owner.common(), "Shared");
    NameKeyGenerator::name_to_key_on(peer.common(), "ForeignName");
    with_world_services(&owner, || {
        with_common_services(peer.common(), || {
            initialize_weapon_store().unwrap();
            with_weapon_store(|store| {
                let rule = store.find_weapon_template("Shared").unwrap();
                assert_eq!(rule.primary_damage, 17.);
                assert_eq!(rule.name_key, expected_key);
            })
            .unwrap();
        });
    });
    with_world_services(&peer, || {
        initialize_weapon_store().unwrap();
        with_weapon_store(|store| {
            assert_eq!(
                store.find_weapon_template("Shared").unwrap().primary_damage,
                83.
            );
        })
        .unwrap();
    });
}

#[test]
fn replacing_a_definition_preserves_live_handles_and_refreshes_only_the_changed_row() {
    let world = new_world_services();
    define(&world, "First", 17.);
    define(&world, "Another", 40.);
    with_world_services(&world, || {
        initialize_weapon_store().unwrap();
        let get = |name: &str| {
            with_weapon_store(|store| store.find_weapon_template(name).cloned()).unwrap()
        };
        let first = get("First").unwrap();
        let other = get("Another").unwrap();
        define(&world, "First", 83.);
        let current = get("First").unwrap();
        assert_eq!(current.primary_damage, 83.);
        assert_eq!(first.primary_damage, 17.);
        assert_eq!(current.name_key, first.name_key);
        assert!(Arc::ptr_eq(&other, &get("Another").unwrap()));
        with_weapon_store_mut(|store| {
            store.add_weapon_template(WeaponTemplate::new("Explicit".into()));
        })
        .unwrap();
        world.common().ini.weapon_handle().write().clear();
        assert!(get("First").is_none());
        assert!(get("Explicit").is_some());
        define(&world, "Another", 61.);
        assert_eq!(get("Another").unwrap().primary_damage, 61.);
    });
}

#[test]
fn explicit_weapon_does_not_inherit_an_unrelated_parsers_historic_bonus() {
    let world = new_world_services();
    let mut weapon = ParsedWeapon::new("Launcher".into());
    weapon.historic_bonus_weapon = Some("ForeignExplosion".into());
    world
        .common()
        .ini
        .weapon_handle()
        .write()
        .register_template(weapon);
    with_common_services(world.common(), || {
        let mut store = WeaponStore::new();
        let explicit = store.add_weapon_template(WeaponTemplate::new("Launcher".into()));
        assert!(explicit.historic_bonus_weapon_name.is_empty());
    });
}

#[test]
fn case_fallback_follows_declaration_order_while_exact_lookup_keeps_distinct_rows() {
    let world = new_world_services();
    let names = ["Zulu", "Gun", "GUN", "Alpha", "gUn", "Bravo"];
    for (index, name) in names.iter().enumerate() {
        define(&world, name, index as f32);
    }
    with_world_services(&world, || {
        initialize_weapon_store().unwrap();
        with_weapon_store(|store| {
            assert_eq!(store.get_template_names(), names);
            assert_eq!(
                store.find_weapon_template_ci("gun").unwrap().primary_damage,
                1.
            );
            assert_eq!(
                store.find_weapon_template("GUN").unwrap().primary_damage,
                2.
            );
            assert!(store.find_weapon_template("gun").is_none());
        })
        .unwrap();
    });
}

#[test]
fn authored_projectile_survives_common_admission_and_none_clears_it() {
    use game_engine::common::ini::INILoadType;
    let world = new_world_services();
    with_world_services(&world, || {
        for (token, expected) in [("TestMissile", "TestMissile"), ("None", "")] {
            let props = HashMap::from([("ProjectileObject".into(), token.into())]);
            world
                .common()
                .ini
                .weapon_handle()
                .write()
                .register_definition(
                    "MissileLauncher".into(),
                    &props,
                    INILoadType::CreateOverrides,
                )
                .unwrap();
            let rows = world.common().ini.weapon_handle();
            assert_eq!(
                rows.read()
                    .find_template_by_name("MissileLauncher")
                    .unwrap()
                    .effects
                    .projectile_object
                    .as_str(),
                token
            );
            initialize_weapon_store().unwrap();
            with_weapon_store(|store| {
                let weapon = store.find_weapon_template("MissileLauncher").unwrap();
                assert_eq!(weapon.projectile_name, expected);
            })
            .unwrap();
        }
    });
}

fn load_weapon(world: &WorldServices) {
    use game_engine::common::ini::INI;
    let mut ini = INI::for_common(world.common().clone());
    let source = "Weapon OrderedGun
        RadiusDamageAffects = ALLIES SELF
        RadiusDamageAffects = +ENEMIES -SELF
        ProjectileCollidesWith = NONE
        ProjectileCollidesWith = +WALLS
    End";
    ini.with_inline_source(source, |ini| ini.parse_current_file())
        .unwrap();
}

#[test]
fn weapon_block_applies_repeated_mask_edits_in_file_order() {
    let world = new_world_services();
    with_world_services(&world, || load_weapon(&world));
    let catalog = world.common().ini.weapon_handle();
    let rows = catalog.read();
    let gun = rows.find_template(&"OrderedGun".into()).unwrap();
    assert_eq!(gun.affects_mask, 0b110);
    assert_eq!(gun.collide_mask, 1 << 5);
}

#[test]
fn weapon_block_writes_to_the_ini_receiver_inside_a_foreign_scope() {
    let owner = new_world_services();
    let other = new_world_services();
    with_world_services(&other, || load_weapon(&owner));
    assert!(
        owner
            .common()
            .ini
            .weapon_handle()
            .read()
            .find_template(&"OrderedGun".into())
            .is_some()
    );
    assert!(
        other
            .common()
            .ini
            .weapon_handle()
            .read()
            .find_template(&"OrderedGun".into())
            .is_none()
    );
}

#[test]
fn explicit_world_reloads_mutated_rows_without_a_published_context() {
    let a = new_world_services();
    let b = new_world_services();
    let weapon = |world: &WorldServices| {
        world
            .with_weapon_store(|store| store.find_weapon_template("Cannon").unwrap().clone())
            .unwrap()
    };
    for (world, amount) in [(&a, 2.), (&b, 4.)] {
        define(world, "Cannon", amount);
        world.initialize_weapon_store();
    }
    let live = weapon(&a);
    a.common()
        .ini
        .weapon_handle()
        .write()
        .find_template_mut(&"Cannon".into())
        .unwrap()
        .primary_damage = 9.;
    assert_eq!(weapon(&b).primary_damage, 4.);
    assert_eq!(weapon(&a).primary_damage, 9.);
    assert_eq!(live.primary_damage, 2.);
}

#[test]
fn detached_catalog_has_private_keys_and_admits_rows_to_the_receiving_namespace() {
    let owner = new_world_services();
    let peer = new_world_services();
    let mut detached = WeaponStore::new();
    let (one, two) = with_common_services(peer.common(), || {
        (
            detached.add_weapon_template(WeaponTemplate::new("First".into())),
            detached.add_weapon_template(WeaponTemplate::new("Second".into())),
        )
    });
    assert_ne!(one.name_key, two.name_key);
    assert_eq!(
        peer.common()
            .name_key_namespace
            .lock()
            .unwrap()
            .key_for_name("First"),
        None
    );
    NameKeyGenerator::name_to_key_on(owner.common(), "Reserved");
    let expected = NameKeyGenerator::name_to_key_on(owner.common(), "Second");
    *owner.weapon_store().write() = Some(detached);
    owner.initialize_weapon_store();
    owner
        .with_weapon_store(|store| {
            assert_eq!(
                store.find_weapon_template("Second").unwrap().name_key,
                expected
            );
            assert!(!Arc::ptr_eq(
                store.find_weapon_template("Second").unwrap(),
                &two
            ));
        })
        .unwrap();
}
