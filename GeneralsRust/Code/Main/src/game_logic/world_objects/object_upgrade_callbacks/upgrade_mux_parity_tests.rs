use super::*;
use crate::game_logic::host_upgrade_rules::register_test_upgrade;
use crate::game_logic::host_unit_training::UPGRADE_AMERICA_ADVANCED_TRAINING;
use glam::Vec3;

#[test]
fn grant_science_upgrade_runs_for_any_authored_science_and_not_unauthored_moab() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Owner", true));
    register_test_upgrade(&mut world, "Upgrade_CustomScienceTrigger", "OBJECT", 0, 1);
    register_test_upgrade(&mut world, "Upgrade_NonGrantableTrigger", "OBJECT", 0, 1);
    register_test_upgrade(&mut world, "Upgrade_AmericaMOAB", "PLAYER", 0, 1);
    world.with_own_services(|| {
        world
            .services.world_services
            .common()
            .ini
            .gameplay_defs
            .write()
            .rts_science
            .apply_override_text(
                "Science SCIENCE_CustomRankPower\n  SciencePurchasePointCost = 0\n  IsGrantable = Yes\nEnd\n\
                 Science SCIENCE_BlockedRankPower\n  SciencePurchasePointCost = 0\n  IsGrantable = No\nEnd\n",
            )
            .unwrap();
    });
    world
        .admit_object_ini_sources([(
            "grant-science-parity.ini".into(),
            "Object CustomScienceFixture\n\
               KindOf = STRUCTURE SELECTABLE\n\
               Body = ActiveBody Body\n\
                 MaxHealth = 500\n\
                 InitialHealth = 500\n\
               End\n\
               Behavior = GrantScienceUpgrade GrantCustom\n\
                 TriggeredBy = Upgrade_CustomScienceTrigger\n\
                 GrantScience = SCIENCE_CustomRankPower\n\
               End\n\
               Behavior = GrantScienceUpgrade GrantBlocked\n\
                 TriggeredBy = Upgrade_NonGrantableTrigger\n\
                 GrantScience = SCIENCE_BlockedRankPower\n\
               End\n\
             End\n\
             Object PlainStructureFixture\n\
               KindOf = STRUCTURE SELECTABLE\n\
               Body = ActiveBody Body\n\
                 MaxHealth = 500\n\
                 InitialHealth = 500\n\
               End\n\
             End\n"
                .into(),
        )])
        .unwrap();

    let custom_id = world
        .create_object_for_player("CustomScienceFixture", 1, Vec3::ZERO)
        .unwrap();
    let plain_id = world
        .create_object_for_player("PlainStructureFixture", 1, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();

    world.apply_upgrade_to_object(plain_id, "Upgrade_AmericaMOAB");
    assert!(
        !world.get_player(1).unwrap().has_unlocked_science("SCIENCE_MOAB"),
        "admitted template without GrantScienceUpgrade must not unlock SCIENCE_MOAB"
    );

    world.apply_upgrade_to_object(custom_id, "Upgrade_NonGrantableTrigger");
    assert!(
        !world
            .get_player(1)
            .unwrap()
            .has_unlocked_science("SCIENCE_BlockedRankPower"),
        "GrantScienceUpgrade must honor IsGrantable = No"
    );

    world.apply_upgrade_to_object(custom_id, "Upgrade_CustomScienceTrigger");
    assert!(
        world
            .get_player(1)
            .unwrap()
            .has_unlocked_science("SCIENCE_CustomRankPower"),
        "authored GrantScienceUpgrade must grant whatever grantable science it names"
    );
}

#[test]
fn experience_scalar_upgrade_runs_authored_module_without_name_peel_leakage() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "Owner", true));
    register_test_upgrade(&mut world, "Upgrade_CustomXP", "PLAYER", 0, 1);
    register_test_upgrade(&mut world, UPGRADE_AMERICA_ADVANCED_TRAINING, "PLAYER", 0, 1);
    world
        .admit_object_ini_sources([(
            "experience-scalar-parity.ini".into(),
            format!(
                "Object CustomXPUnit\n\
                   KindOf = INFANTRY SELECTABLE\n\
                   Body = ActiveBody Body\n\
                     MaxHealth = 100\n\
                     InitialHealth = 100\n\
                   End\n\
                   Behavior = ExperienceScalarUpgrade CustomXP\n\
                     TriggeredBy = Upgrade_CustomXP\n\
                     AddXPScalar = 0.75\n\
                   End\n\
                   Behavior = ExperienceScalarUpgrade AdvTrain\n\
                     TriggeredBy = {UPGRADE_AMERICA_ADVANCED_TRAINING}\n\
                     AddXPScalar = 1.0\n\
                   End\n\
                 End\n\
                 Object NoXPModuleUnit\n\
                   KindOf = INFANTRY SELECTABLE\n\
                   Body = ActiveBody Body\n\
                     MaxHealth = 100\n\
                     InitialHealth = 100\n\
                   End\n\
                 End\n"
            ),
        )])
        .unwrap();

    let with_mod = world
        .create_object_for_player("CustomXPUnit", 1, Vec3::ZERO)
        .unwrap();
    let without_mod = world
        .create_object_for_player("NoXPModuleUnit", 1, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();

    world.apply_upgrade_to_object(with_mod, "Upgrade_CustomXP");
    assert!(
        (world.host_object(with_mod).unwrap().veterancy.experience_scalar - 1.75).abs() < 1e-5,
        "custom ExperienceScalarUpgrade must add authored scalar 0.75"
    );

    world.apply_upgrade_to_object(with_mod, UPGRADE_AMERICA_ADVANCED_TRAINING);
    assert!(
        (world.host_object(with_mod).unwrap().veterancy.experience_scalar - 2.75).abs() < 1e-5,
        "AdvancedTraining ExperienceScalarUpgrade must add 1.0 once without double-counting"
    );

    world.apply_upgrade_to_object(without_mod, UPGRADE_AMERICA_ADVANCED_TRAINING);
    assert!(
        (world.host_object(without_mod).unwrap().veterancy.experience_scalar - 1.0).abs() < 1e-5,
        "admitted template without ExperienceScalarUpgrade must not gain scalar from AdvancedTraining"
    );

    // Birth after player has researched both upgrades: admitted module fires on birth,
    // while template without the module stays at 1.0.
    world
        .roster.players
        .get_mut(&1)
        .unwrap()
        .add_completed_upgrade("Upgrade_CustomXP");
    world
        .roster.players
        .get_mut(&1)
        .unwrap()
        .add_completed_upgrade(UPGRADE_AMERICA_ADVANCED_TRAINING);
    let born_with = world
        .create_object_for_player("CustomXPUnit", 1, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let born_without = world
        .create_object_for_player("NoXPModuleUnit", 1, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    assert!(
        (world.host_object(born_with).unwrap().veterancy.experience_scalar - 2.75).abs() < 1e-5,
        "newly spawned admitted unit must evaluate ExperienceScalarUpgrade on birth"
    );
    assert!(
        (world.host_object(born_without).unwrap().veterancy.experience_scalar - 1.0).abs() < 1e-5,
        "newly spawned admitted unit without ExperienceScalarUpgrade must stay at 1.0"
    );

    // Unadmitted structure live-grant must also exclude structures (matching birth path).
    let mut legacy_world = GameLogic::new();
    legacy_world.add_player(Player::new(1, Team::USA, "Owner", true));
    let mut structure = ThingTemplate::new("UnadmittedStructure");
    structure.add_kind_of(KindOf::Structure).set_health(500.0);
    legacy_world
        .definitions.templates
        .insert("UnadmittedStructure".into(), structure);
    let sid = legacy_world
        .create_object_for_player("UnadmittedStructure", 1, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    legacy_world
        .host_object_mut(sid)
        .unwrap()
        .apply_upgrade_tag(UPGRADE_AMERICA_ADVANCED_TRAINING);
    assert!(
        (legacy_world.host_object(sid).unwrap().veterancy.experience_scalar - 1.0).abs() < 1e-5,
        "unadmitted structure must not receive XP scalar from AdvancedTraining tag"
    );
}

#[test]
fn active_shroud_upgrade_sets_authored_shroud_range_via_ordered_mux() {
    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::GLA, "Owner", true));
    register_test_upgrade(&mut world, "Upgrade_CustomShroud", "PLAYER", 0, 1);
    world
        .admit_object_ini_sources([(
            "active-shroud-parity.ini".into(),
            "Object ActiveShroudFixture\n\
               KindOf = VEHICLE SELECTABLE\n\
               Body = ActiveBody Body\n\
                 MaxHealth = 300\n\
                 InitialHealth = 300\n\
               End\n\
               Behavior = ActiveShroudUpgrade ShroudMod\n\
                 TriggeredBy = Upgrade_CustomShroud\n\
                 NewShroudRange = 225.0\n\
               End\n\
             End\n"
                .into(),
        )])
        .unwrap();

    let id = world
        .create_object_for_player("ActiveShroudFixture", 1, Vec3::ZERO)
        .unwrap();
    assert_eq!(world.host_object(id).unwrap().sensors.vision.shroud_range, 0.0);

    world.apply_upgrade_to_object(id, "Upgrade_CustomShroud");
    assert_eq!(world.host_object(id).unwrap().sensors.vision.shroud_range, 225.0);
    assert_eq!(world.behavior.behavior_modules.active_shroud_upgrade_reg.applies, 1);

    // Birth after player upgrade also applies ActiveShroudUpgrade.
    world
        .roster.players
        .get_mut(&1)
        .unwrap()
        .add_completed_upgrade("Upgrade_CustomShroud");
    let born_id = world
        .create_object_for_player("ActiveShroudFixture", 1, Vec3::new(15.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(world.host_object(born_id).unwrap().sensors.vision.shroud_range, 225.0);
}
