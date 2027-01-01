use super::*;

#[test]
fn special_power_completion_die_notifies_script() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("ScudStormMissile");
    t.set_health(100.0);
    logic.definitions.templates.insert("ScudStormMissile".into(), t);
    let id = logic
        .create_object("ScudStormMissile", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.set_special_power_completion("SuperweaponScudStorm", 42);
    }
    // The authored callback is onDie; direct destroyObject does not invoke it.
    let _ = logic.apply_owned_kill(
        id,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    );
    assert!(
        logic.special_ops.tactical_powers.special_power_completion_log.notifications >= 1,
        "SpecialPowerCompletionDie must notify on body death"
    );
    assert!(
        logic
            .script_interpreter()
            .unwrap()
            .events()
            .has_player_event(
                PlayerEventKind::PowerCompleted,
                1,
                "SuperweaponScudStorm",
                Some(42),
                false,
            ),
        "the actual receiving interpreter sees onDie before another script frame"
    );
}

#[test]
fn ocl_weapon_spawn_sets_special_power_completion_creator() {
    // C++ ObjectCreationList.cpp:386-393 + Weapon.cpp:1103-1113 setCreator.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("ScudStormMissile");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Projectile);
    logic.definitions.templates.insert("ScudStormMissile".into(), t);
    let id = logic
        .create_object("ScudStormMissile", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.bind_special_power_completion_creator(77);
    }
    let data = logic
        .objects
        .get(&id)
        .and_then(|o| o.life.death_effects.special_power_completion.clone())
        .expect("completion die residual");
    assert!(data.creator_set);
    assert_eq!(data.creator_id, 77);
    assert_eq!(data.special_power_name, "SuperweaponScudStorm");
}

#[test]
fn power_plant_rods_extend_upgrading_then_upgraded() {
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaPowerPlant");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    t.add_kind_of(KindOf::PowerPlant);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), t);
    let id = logic
        .create_object("AmericaPowerPlant", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    assert!(logic.begin_power_plant_rods_extend(id));
    let upgrading = model_condition_bit_name_index("POWER_PLANT_UPGRADING").unwrap();
    let upgraded = model_condition_bit_name_index("POWER_PLANT_UPGRADED").unwrap();
    let o = logic.objects.get(&id).unwrap();
    assert_ne!(o.model_condition_bits & (1u128 << upgrading), 0);
    assert_eq!(o.model_condition_bits & (1u128 << upgraded), 0);
    // Advance frames past extend time.
    logic.timing.frame = logic
        .objects
        .power_plant_rods(id)
        .expect("extending rods continuation")
        .done_frame;
    logic.update_power_plant_rods();
    let o = logic.objects.get(&id).unwrap();
    assert_eq!(o.model_condition_bits & (1u128 << upgrading), 0);
    assert_ne!(o.model_condition_bits & (1u128 << upgraded), 0);
    assert!(logic.special_ops.tactical_powers.special_power_completion_log.rods_extend_completes >= 1);
}

#[test]
fn supply_warehouse_create_seeds_starting_boxes() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("SupplyWarehouse")
        .with_body_kind(crate::game_logic::thing::BodyKind::Immortal);
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Harvestable);
    logic.definitions.templates.insert("SupplyWarehouse".into(), t);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, glam::Vec3::ZERO)
        .unwrap();
    let supplies = logic.objects.get(&id).unwrap().work.stored_resources.supplies;
    assert_eq!(supplies, 400 * 75, "StartingBoxes 400 × $75");
    assert!(logic.observations.construction.supply_create_warehouse_registers >= 1);
}

#[test]
fn china_mines_upgrade_places_structure_minefield() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_ChinaMines", "PLAYER", 0, 1);
    let mut t = ThingTemplate::new("ChinaBarracks");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    // Retail ChinaBarracks footprint (FactionUnit.ini): BOX 36 x 44.
    t.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 30.0,
        major_radius: 36.0,
        minor_radius: 44.0,
        authored: true,
    };
    logic.definitions.templates.insert("ChinaBarracks".into(), t);
    let id = logic
        .create_object(
            "ChinaBarracks",
            Team::China,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    let before = logic.objects.registered_len();
    logic.apply_upgrade_to_object(id, "Upgrade_ChinaMines");
    let after = logic.objects.registered_len();
    // C++ SmartBorder do/while (GenerateMinefieldBehavior.cpp:366-419):
    // bounding circle of the 36x44 box = sqrt(36^2+44^2) ~= 56.85, ring at
    // +30 -> ceil(2*pi*86.85/60) = 10 mines, then the diameter expand stops.
    assert!(
        after >= before + 10,
        "SmartBorder ring should place 10 mines, before={before} after={after}"
    );
    assert!(logic.observations.construction.structure_minefield_placements >= 10);
    let mines = logic
        .objects
        .registered_values()
        .filter(|o| o.identity.template_name == "ChinaStandardMine")
        .count();
    assert!(mines >= 10, "mines={mines}");
}

#[test]
fn sub_objects_upgrade_bomb_truck_bio_load() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLABombTruckBioBomb", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("GLAVehicleBombTruck")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = SubObjectsUpgrade FixtureBioBomb\n TriggeredBy = Upgrade_GLABombTruckBioBomb\n ShowSubObjects = Bombload02\n HideSubObjects = Bombload01\nEnd",
            )
            .module(
                "Behavior = SubObjectsUpgrade FixtureHEBomb\n TriggeredBy = Upgrade_GLABombTruckHighExplosiveBomb\n ShowSubObjects = Bombload04\n HideSubObjects = Bombload01\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("GLAVehicleBombTruck", 2, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_GLABombTruckBioBomb");
    let o = logic.objects.get(&id).unwrap();
    assert!(
        o.display.appearance.sub_object_visibility.is_shown("Bombload02"),
        "bio bomb must show Bombload02"
    );
    assert_eq!(logic.behavior.upgrade_effects.sub_objects_upgrades.applications, 1);
}

#[test]
fn sub_objects_upgrade_helix_bomb_wing() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_HelixNapalmBomb", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("ChinaVehicleHelix")
            .kind_of("AIRCRAFT")
            .health(500.0)
            .module(
                "Behavior = SubObjectsUpgrade FixtureNapalmBomb\n TriggeredBy = Upgrade_HelixNapalmBomb\n ShowSubObjects = BombWing\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::China);
    let id = logic
        .create_object_for_player("ChinaVehicleHelix", 1, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_HelixNapalmBomb");
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .display.appearance.sub_object_visibility
            .is_shown("BombWing")
    );
}

#[test]
fn sub_objects_upgrade_bomb_truck_both_loads() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLABombTruckBioBomb", "OBJECT", 0, 1);
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLABombTruckHighExplosiveBomb", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("GLAVehicleBombTruck")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = SubObjectsUpgrade FixtureBioBomb\n TriggeredBy = Upgrade_GLABombTruckBioBomb\n ShowSubObjects = Bombload02\n HideSubObjects = Bombload01\nEnd",
            )
            .module(
                "Behavior = SubObjectsUpgrade FixtureHEBomb\n TriggeredBy = Upgrade_GLABombTruckHighExplosiveBomb\n ShowSubObjects = Bombload04\n HideSubObjects = Bombload01\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("GLAVehicleBombTruck", 2, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_GLABombTruckBioBomb");
    logic.apply_upgrade_to_object(id, "Upgrade_GLABombTruckHighExplosiveBomb");
    assert!(
        logic
            .objects
            .get(&id)
            .unwrap()
            .display.appearance.sub_object_visibility
            .is_shown("Bombload04")
    );
}

#[test]
fn replace_object_upgrade_fake_gla_becomes_real() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::GLA, "GLA", true));
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_BecomeRealGLABarracks", "OBJECT", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[
            FixtureObject::new("FakeGLABarracks")
                .kind_of("STRUCTURE")
                .health(500.0)
                .module(
                    "Behavior = ReplaceObjectUpgrade FixtureBecomeReal\n TriggeredBy = Upgrade_BecomeRealGLABarracks\n ReplaceObject = GLABarracks\nEnd",
                ),
            FixtureObject::new("GLABarracks")
                .kind_of("STRUCTURE")
                .health(1000.0),
        ],
    );

    let id = logic
        .create_object(
            "FakeGLABarracks",
            Team::GLA,
            glam::Vec3::new(10.0, 0.0, 20.0),
        )
        .unwrap();
    logic.set_fixture_object_orientation(id, 0.75);
    let original_transform = logic.objects[&id].get_transform_matrix();
    let original_team = logic.objects[&id].identity.team_instance_id;
    logic
        .apply_upgrade_to_object_with_effects_checked(
            id,
            "Upgrade_BecomeRealGLABarracks",
            &mut Default::default(),
        )
        .unwrap();
    assert!(
        logic.objects[&id].status.destroyed,
        "old fake is queued, not physically erased"
    );
    assert!(logic.has_pending_destroy_work());
    let real = logic
        .objects
        .registered_values()
        .find(|object| object.identity.template_name == "GLABarracks")
        .unwrap();
    assert_eq!(real.get_transform_matrix(), original_transform);
    assert_eq!(real.identity.team_instance_id, original_team);
    logic.process_destroy_list();
    assert!(
        logic.objects.get(&id).is_none(),
        "physical flush removes the old fake"
    );
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.identity.template_name == "GLABarracks" && o.is_alive()),
        "real barracks must spawn"
    );
    assert!(logic.behavior.upgrade_effects.replace_grant_command_upgrades.replace_count >= 1);
}

#[test]
fn grant_science_upgrade_moab() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_AmericaMOAB", "PLAYER", 0, 1);
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("AmericaCommandCenter")
            .kind_of("STRUCTURE")
            .health(1000.0)
            .module(
                "Behavior = GrantScienceUpgrade FixtureMOAB\n TriggeredBy = Upgrade_AmericaMOAB\n GrantScience = SCIENCE_MOAB\nEnd",
            )],
    );
    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_AmericaMOAB");
    let p = logic
        .roster.players
        .values()
        .find(|p| p.team == Team::USA)
        .unwrap();
    assert!(
        p.has_unlocked_science("SCIENCE_MOAB"),
        "MOAB science must be granted"
    );
}

#[test]
fn command_set_upgrade_emp_mines_on_cc() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_ChinaEMPMines", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("ChinaCommandCenter")
            .kind_of("STRUCTURE")
            .health(1000.0)
            .module(
                "Behavior = CommandSetUpgrade FixtureEMPMines\n TriggeredBy = Upgrade_ChinaEMPMines\n CommandSet = ChinaCommandCenterCommandSetUpgrade\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::China);
    let id = logic
        .create_object_for_player("ChinaCommandCenter", 1, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_ChinaEMPMines");
    let cs = logic
        .objects
        .get(&id)
        .and_then(|o| o.orders.command_set_override.clone());
    assert_eq!(cs.as_deref(), Some("ChinaCommandCenterCommandSetUpgrade"));
}

#[test]
fn weapon_set_upgrade_sets_player_upgrade_flag() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_AmericaRangerFlashBangGrenade", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("AmericaInfantryRanger")
            .kind_of("INFANTRY")
            .health(100.0)
            .module(
                "Behavior = WeaponSetUpgrade FixtureFlashBang\n TriggeredBy = Upgrade_AmericaRangerFlashBangGrenade\nEnd",
            )],
    );
    // C++ updateUpgradeModules runs against the Object's controlling Player.
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    assert!(!logic.objects.get(&id).unwrap().test_weapon_condition(3));
    logic.apply_upgrade_to_object(id, "Upgrade_AmericaRangerFlashBangGrenade");
    assert!(logic.objects.get(&id).unwrap().test_weapon_condition(3));
    assert!(logic.behavior.upgrade_effects.upgrade_module_log.weapon_set_applications > 0);
}

#[test]
fn armor_upgrade_sets_armor_set_and_chemsuit_decal() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_AmericaChemicalSuits", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("AmericaInfantryRanger")
            .kind_of("INFANTRY")
            .health(100.0)
            .module(
                "Behavior = ArmorUpgrade FixtureChemSuits\n TriggeredBy = Upgrade_AmericaChemicalSuits\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_AmericaChemicalSuits");
    let o = logic.objects.get(&id).unwrap();
    assert!(o.armament.upgrades.armor_set_player_upgrade);
    assert_eq!(
        o.get_terrain_decal_type(),
        crate::game_logic::host_battlemaster::TERRAIN_DECAL_CHEMSUIT,
    );
}

#[test]
fn locomotor_set_upgrade_worker_shoes_speed() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLAWorkerShoes", "PLAYER", 0, 1);
    let mut t = ThingTemplate::new("GLAInfantryWorker");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("GLAInfantryWorker".into(), t);
    let id = logic
        .create_object("GLAInfantryWorker", Team::GLA, glam::Vec3::ZERO)
        .unwrap();
    logic.apply_upgrade_to_object(id, "Upgrade_GLAWorkerShoes");
    let o = logic.objects.get(&id).unwrap();
    assert!(o.armament.upgrades.locomotor_upgrade);
    assert!(
        o.movement.max_speed >= 30.0,
        "WorkerShoes speed residual, got {}",
        o.movement.max_speed
    );
}

#[test]
fn cost_modifier_upgrade_name_alone_does_not_change_vehicle_cost() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let pid = 1u32;
    let mut b = ThingTemplate::new("CostPad");
    b.set_health(500.0);
    b.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("CostPad".into(), b);
    let mut tank_t = ThingTemplate::new("TestTank");
    tank_t.set_health(200.0);
    tank_t.add_kind_of(KindOf::Vehicle);
    tank_t.construction.build_cost.supplies = 1000;
    logic.definitions.templates.insert("TestTank".into(), tank_t);

    let pad = logic
        .create_object("CostPad", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(
        logic.modified_build_cost_supplies(pid, "TestTank", 1000),
        1000
    );
    logic.apply_upgrade_to_object(pad, "Upgrade_CostReduction");
    assert_eq!(
        logic.modified_build_cost_supplies(pid, "TestTank", 1000),
        1000
    );
}

#[test]
fn weapon_bonus_upgrade_sets_player_upgrade_condition() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade needs the authored UpgradeTemplate (Object.cpp:3559-3567).
    crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut logic, "Upgrade_GLAAPRockets", "PLAYER", 0, 1);
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("GLATankScorpion")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = WeaponBonusUpgrade FixtureAPRockets\n TriggeredBy = Upgrade_GLAAPRockets\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("GLATankScorpion", 2, glam::Vec3::ZERO)
        .unwrap();
    assert!(!logic.objects.get(&id).unwrap().armament.upgrades.weapon_bonus_player_upgrade);
    logic.apply_upgrade_to_object(id, "Upgrade_GLAAPRockets");
    assert!(logic.objects.get(&id).unwrap().armament.upgrades.weapon_bonus_player_upgrade);
}

#[test]
fn inactive_special_ability_update_preserves_other_module_packing_flag() {
    use crate::game_logic::host_enum_table_residual::packing_model_bit;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("OrdinaryPackingUnit");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("OrdinaryPackingUnit".into(), template);
    let id = logic
        .create_object("OrdinaryPackingUnit", Team::USA, Vec3::ZERO)
        .expect("ordinary unit");
    let packing = 1u128 << packing_model_bit();
    logic.objects.get_mut(&id).unwrap().model_condition_bits |= packing;
    assert!(logic.hero_abilities().ability_channel(id).is_none());
    assert!(!logic.special_ops.tactical_powers.pending_special_abilities.contains_key(&id));

    let _ = logic.update_support_states(&[id], 1.0 / 30.0);

    assert_ne!(
        logic.objects[&id].model_condition_bits & packing,
        0,
        "inactive SpecialAbilityUpdate must not clear another module's PACKING bit"
    );
}

#[test]
fn active_special_ability_channel_still_cancels_on_replacement_order() {
    use crate::game_logic::host_enum_table_residual::unpacking_model_bit;
    use crate::game_logic::host_hero_abilities::{
        SpecialAbilityChannel, SpecialAbilityKind, SpecialAbilityPhase,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("ActiveSpecialAbilityUnit");
    template.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("ActiveSpecialAbilityUnit".into(), template);
    let id = logic
        .create_object("ActiveSpecialAbilityUnit", Team::China, Vec3::ZERO)
        .expect("active unit");
    let unpacking = 1u128 << unpacking_model_bit();
    {
        let ai_entry_frame = logic.timing.frame;
        let object = logic.objects.get_mut(&id).unwrap();
        object.model_condition_bits |= unpacking;
        object.set_ai_state(
            AIState::Moving,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.set_status_using_ability(true);
    }
    logic.hero_abilities_mut().set_ability_channel(
        id,
        SpecialAbilityChannel::new(
            SpecialAbilityKind::StealCash,
            id,
            SpecialAbilityPhase::Unpacking,
            1000,
        ),
    );

    let _ = logic.update_support_states(&[id], 1.0 / 30.0);

    assert!(logic.hero_abilities().ability_channel(id).is_none());
    assert_eq!(logic.objects[&id].model_condition_bits & unpacking, 0);
    assert!(!logic.objects[&id].status.using_ability);
}

#[test]
fn emp_mines_wait_for_a_generated_field_and_replace_its_recorded_mines_after_load() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    use crate::game_logic::host_upgrade_rules::register_test_upgrade;
    use crate::game_logic::{Player, PlayerSideRole};
    use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};

    const MINES: &str = "Upgrade_ChinaMines";
    const EMP: &str = "Upgrade_ChinaEMPMines";
    let objects = [
        FixtureObject::new("ChinaBarracks")
            .kind_of("STRUCTURE SELECTABLE")
            .health(1000.0)
            .field("Geometry = Box")
            .field("GeometryMajorRadius = 36.0")
            .field("GeometryMinorRadius = 44.0")
            .module(
                "Behavior = GenerateMinefieldBehavior ModuleTag_TestMines\n\
                 MineName = ChinaStandardMine\nUpgradedMineName = ChinaEMPMine\n\
                 Upgradable = Yes\nTriggeredBy = Upgrade_ChinaMines\nAlwaysCircular = Yes\nEnd",
            ),
        FixtureObject::new("ChinaStandardMine")
            .kind_of("MINE IMMOBILE")
            .health(100.0)
            .field("Geometry = Cylinder")
            .field("GeometryMajorRadius = 10.0")
            .module("Behavior = MinefieldBehavior Mine\nNumVirtualMines = 2\nEnd"),
        FixtureObject::new("ChinaEMPMine")
            .kind_of("MINE IMMOBILE")
            .health(100.0)
            .field("Geometry = Cylinder")
            .field("GeometryMajorRadius = 10.0")
            .module("Behavior = MinefieldBehavior Mine\nNumVirtualMines = 2\nEnd"),
    ];
    let admit = |world: &mut GameLogic| {
        admit_fixture_content(world, &objects, &[] as &[FixtureWeapon]);
        register_test_upgrade(world, MINES, "OBJECT", 0, 0);
        register_test_upgrade(world, EMP, "OBJECT", 0, 0);
        let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
        neutral.map_side.role = PlayerSideRole::Neutral;
        neutral.map_side.map_player_name.clear();
        world.add_player(neutral);
        world.add_player(Player::new(1, Team::China, "owner", true));
    };
    let mut world = GameLogic::new();
    admit(&mut world);
    let barracks = world
        .create_object_for_player("ChinaBarracks", 1, glam::Vec3::new(100.0, 0.0, 100.0))
        .expect("receiving barracks with authored minefield behavior");

    world.apply_upgrade_to_object(barracks, EMP);
    world.update();
    assert!(world.host_object(barracks).unwrap().has_object_upgrade_complete(EMP));
    assert!(world.objects.generated_minefield(barracks).is_none());
    assert!(
        world.objects.registered_values().all(|object| object.effects.mine_data.is_none()),
        "EMP Mines can only replace a generated field",
    );

    world.apply_upgrade_to_object(barracks, MINES);
    let initial = world.objects.generated_minefield(barracks).unwrap().clone();
    assert!(!initial.upgraded && !initial.mines.is_empty());
    assert!(initial.mines.iter().all(|id| {
        world.host_object(*id).is_some_and(|object| object.identity.template_name == "ChinaStandardMine")
    }));
    let unrelated = world.place_land_mine_named(
        "ChinaStandardMine",
        Team::China,
        glam::Vec3::new(200.0, 0.0, 200.0),
        Some(barracks),
    ).unwrap();
    assert!(!initial.mines.contains(&unrelated));

    let snapshot = SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = GameLogic::new();
    admit(&mut restored);
    SnapshotBuilder::new().restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert_eq!(restored.objects.generated_minefield(barracks), Some(&initial));

    restored.update();
    let replacement = restored.objects.generated_minefield(barracks).unwrap().clone();
    assert!(replacement.upgraded && !replacement.mines.is_empty());
    assert!(initial.mines.iter().all(|id| restored.host_object(*id).is_none_or(|object| !object.is_alive())));
    assert!(replacement.mines.iter().all(|id| {
        restored.host_object(*id).is_some_and(|object| object.identity.template_name == "ChinaEMPMine")
    }));
    assert!(restored.host_object(unrelated).unwrap().is_alive());

    restored.apply_upgrade_to_object(barracks, EMP);
    restored.update();
    assert_eq!(restored.objects.generated_minefield(barracks), Some(&replacement));
    assert!(restored.host_object(unrelated).unwrap().is_alive());
}

/// hq-2qedt.112 (closes .63/.29 on the Main host path): C++
/// GenerateMinefieldBehavior::update (GenerateMinefieldBehavior.cpp:437-466)
/// removes the old mines with TheGameLogic->destroyObject (DESTROYED latch, no
/// onDie / Die modules) in the same frame the EMP upgrade completes, then
/// places new mines. Drive the live tick: queued Upgrade_ChinaEMPMines
/// completes inside GameLogic::update().
#[test]
fn emp_mines_upgrade_destroys_old_mines_via_destroy_object_mid_update() {
    use crate::game_logic::buildings::{BuildingData, BuildingType};
    use crate::game_logic::host_create_object_die::HostCreateObjectDieData;
    use crate::game_logic::host_upgrade_rules::register_test_upgrade;
    use crate::game_logic::{KindOf, Player, Resources, ThingTemplate};
    const EMP: &str = "Upgrade_ChinaEMPMines";
    const DIE_MARKER: &str = "OldMineDieMarker";
    let mut logic = GameLogic::new();
    register_test_upgrade(&mut logic, "Upgrade_ChinaMines", "OBJECT", 0, 0);
    register_test_upgrade(&mut logic, EMP, "OBJECT", 0, 0);
    let mut owner = Player::new(0, Team::China, "owner", true);
    owner.resources.supplies = 5000;
    logic.add_player(owner);
    let mut marker = ThingTemplate::new(DIE_MARKER);
    marker.set_health(10.0);
    logic.definitions.templates.insert(DIE_MARKER.into(), marker);
    let mut t = ThingTemplate::new("ChinaBarracks");
    t.set_health(1000.0);
    t.add_kind_of(KindOf::Structure);
    t.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: false,
        height: 30.0,
        major_radius: 36.0,
        minor_radius: 44.0,
        authored: true,
    };
    logic.definitions.templates.insert("ChinaBarracks".into(), t);
    let producer = logic
        .create_object_for_player(
            "ChinaBarracks",
            0,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    logic.apply_upgrade_to_object(producer, "Upgrade_ChinaMines");
    let old: Vec<ObjectId> = logic
        .objects
        .registered()
        .filter(|(_, o)| o.identity.template_name == "ChinaStandardMine")
        .map(|(id, _)| *id)
        .collect();
    assert!(!old.is_empty(), "standard mines placed first");
    // A Die module on each old mine: onDie (kill) would spawn the marker;
    // destroyObject must not run Die modules.
    for id in &old {
        logic.objects.get_mut(id).unwrap().life.demise.create_object_die =
            Some(Box::new(HostCreateObjectDieData {
                ocl_name: "OCL_OldMineDieMarker".into(),
                spawn_templates: vec![DIE_MARKER.into()],
                transfer_previous_health: false,
                fired: false,
            }));
    }

    let mut building = BuildingData::new(BuildingType::Barracks);
    assert!(building.add_upgrade_to_queue(EMP.into(), 0.0, Resources::default()));
    logic.host_object_mut(producer).unwrap().work.building_data = Some(Box::new(building));
    logic.update();

    assert!(
        logic
            .host_object(producer)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .production_queue
            .is_empty(),
        "EMP upgrade completed inside update()"
    );
    let markers = logic
        .objects
        .registered_values()
        .filter(|o| o.identity.template_name == DIE_MARKER)
        .count();
    assert_eq!(
        markers, 0,
        "old mines must be destroyObject'd, not killed (onDie ran)"
    );
    for id in &old {
        assert!(
            logic.objects.get(id).is_none_or(|o| o.status.destroyed),
            "old mine {id:?} removed in the upgrade frame"
        );
    }
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.identity.template_name == "ChinaEMPMine" && !o.status.destroyed),
        "replacement EMP mines placed"
    );
}
