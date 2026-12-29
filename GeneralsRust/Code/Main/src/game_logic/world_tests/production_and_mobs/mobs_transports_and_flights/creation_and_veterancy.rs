use super::*;

#[test]
fn group_hunt_includes_immobile_and_disabled_members() {
    use crate::game_logic::{AIState, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut tower = ThingTemplate::new("TestTower");
    tower
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Immobile)
        .add_kind_of(KindOf::Selectable)
        .set_health(400.0);
    logic.definitions.templates.insert("TestTower".into(), tower);

    let emp = logic
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .expect("emp");
    {
        let u = logic.host_object_mut(emp).unwrap();
        u.status.disabled_held = true;
        assert!(!u.can_move());
    }
    let base = logic
        .create_object("TestTower", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("tower");
    assert!(
        logic
            .host_object(base)
            .unwrap()
            .is_kind_of(KindOf::Structure)
    );

    assert!(
        logic.unit_command_patrol(emp),
        "EMP'd tank with AI must still enter hunt"
    );
    assert_eq!(
        logic.host_object(emp).unwrap().ai_state(),
        AIState::Patrolling
    );
    assert!(
        logic.unit_command_patrol(base),
        "structure-with-AI must still enter hunt"
    );
    assert_eq!(
        logic.host_object(base).unwrap().ai_state(),
        AIState::Patrolling
    );
}

#[test]
fn preorder_create_sets_model_bit_on_command_center_complete() {
    use crate::game_logic::host_preorder_create::{MC_BIT_PREORDER, has_preorder_model_bit};
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AmericaCommandCenter");
    tpl.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .add_kind_of(KindOf::Immobile)
        .set_health(5000.0);
    tpl.modules.has_preorder_create = true;
    logic.definitions.templates.insert("AmericaCommandCenter".into(), tpl);
    // Ensure a USA player with preorder.
    if logic.roster.players.is_empty() {
        let p = Player::new(0, Team::USA, "USA", true);
        logic.roster.players.insert(0, p);
    }
    logic.set_player_did_preorder(Team::USA, true);

    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("cc");
    {
        let o = logic.host_object_mut(id).unwrap();
        o.status.under_construction = true;
    }
    logic.notify_structure_construction_complete(id).unwrap();
    let o = logic.host_object(id).unwrap();
    assert!(
        has_preorder_model_bit(o.model_condition_bits),
        "PREORDER bit {MC_BIT_PREORDER} must be set"
    );

    // A repeated completion cannot re-run this creation callback.
    logic.set_player_did_preorder(Team::USA, false);
    logic.notify_structure_construction_complete(id).unwrap();
    assert!(has_preorder_model_bit(
        logic.host_object(id).unwrap().model_condition_bits
    ));

    // A different production object observes the current player's preorder
    // flag at its one original completion callback.
    let other = logic
        .create_production_object_for_owner_or_team(
            "AmericaCommandCenter",
            Team::USA,
            Some(0),
            Vec3::new(30.0, 0.0, 0.0),
        )
        .unwrap();
    logic.host_object_mut(other).unwrap().model_condition_bits |= 1u128 << MC_BIT_PREORDER;
    logic.notify_structure_construction_complete(other).unwrap();
    assert!(!has_preorder_model_bit(
        logic.host_object(other).unwrap().model_condition_bits
    ));
}

#[test]
fn map_placed_create_modules_run_on_build_complete() {
    // C++ GameLogic.cpp:1878-1885 every map object runs CreateModules
    // onBuildComplete — SupplyCenterCreate, GrantUpgradeCreate, PreorderCreate.
    use crate::game_logic::host_preorder_create::has_preorder_model_bit;
    use crate::game_logic::{
        GrantUpgradeCreateMetadata, KindOf, Player, Team, ThingTemplate, VeterancyLevel,
    };

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.did_preorder = true;
    logic.roster.players.insert(0, player);

    // TheUpgradeCenter holds every parsed Upgrade template; giveUpgrade needs
    // the template's mask, so admit the authored Upgrade definitions.
    for (name, upgrade_type) in [("Upgrade_AmericaRadar", "OBJECT")] {
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(&format!("Upgrade {name}\nType = {upgrade_type}\nEnd\n"), |ini| {
            ini.read_line()?;
            logic.definitions.map_definitions.upgrade_definitions.parse_upgrade_definition(ini)
        })
        .expect("upgrade def");
    }

    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(2000.0);
    sc.modules.has_supply_center_create = true;
    sc.modules.has_preorder_create = true;
    sc.upgrades.grant_upgrade_creates.push(GrantUpgradeCreateMetadata {
        upgrade_name: "Upgrade_AmericaRadar".into(),
        exempt_under_construction: true,
    });
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), sc);

    let id = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("map sc");
    let obj = logic.host_object(id).expect("obj");
    assert!(
        has_preorder_model_bit(obj.model_condition_bits),
        "map-placed PreorderCreate must set MODELCONDITION_PREORDER"
    );
    assert!(
        obj.has_upgrade_tag("Upgrade_AmericaRadar"),
        "OBJECT GrantUpgradeCreate Upgrade_AmericaRadar is giveUpgrade on the object"
    );
    let player = logic.roster.players.get(&0).expect("p0");
    assert!(
        player.resource_gathering.get_supply_centers().contains(&id),
        "map-placed SupplyCenterCreate must register with gatherers"
    );
    assert!(
        !player.completed_upgrades.contains("Upgrade_AmericaRadar"),
        "OBJECT type must not addUpgrade on the player"
    );
    let _ = VeterancyLevel::Rookie;
}

#[test]
fn grant_upgrade_create_branches_player_vs_object_type() {
    // C++ GrantUpgradeCreate.cpp:108-117 UPGRADE_TYPE_PLAYER vs OBJECT.
    use crate::game_logic::{GrantUpgradeCreateMetadata, KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    // TheUpgradeCenter holds every parsed Upgrade template; giveUpgrade needs
    // the template's mask, so admit the authored Upgrade definitions.
    for (name, upgrade_type) in [
        ("Upgrade_AmericaRadar", "OBJECT"),
        ("Upgrade_AmericaSupplyLines", "PLAYER"),
    ] {
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(&format!("Upgrade {name}\nType = {upgrade_type}\nEnd\n"), |ini| {
            ini.read_line()?;
            logic.definitions.map_definitions.upgrade_definitions.parse_upgrade_definition(ini)
        })
        .expect("upgrade def");
    }

    let mut obj_tpl = ThingTemplate::new("ObjectGrantBuilding");
    obj_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    obj_tpl
        .upgrades.grant_upgrade_creates
        .push(GrantUpgradeCreateMetadata {
            upgrade_name: "Upgrade_AmericaRadar".into(),
            exempt_under_construction: true,
        });
    logic
        .definitions.templates
        .insert("ObjectGrantBuilding".into(), obj_tpl);

    let mut player_tpl = ThingTemplate::new("PlayerGrantBuilding");
    player_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic
        .definitions.templates
        .insert("PlayerGrantBuilding".into(), player_tpl);

    let oid = logic
        .create_object("ObjectGrantBuilding", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("obj grant");
    let pid = logic
        .create_object("PlayerGrantBuilding", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("player grant");

    // Observe the actual GrantUpgradeCreate callback before factory-wide
    // player-mask refresh stamps derived tags. has_upgrade_tag is a combined
    // observation cache, not C++ m_objectUpgradesCompleted authority.
    logic
        .host_object_mut(pid)
        .unwrap()
        .template_mut()
        .upgrades.grant_upgrade_creates
        .push(GrantUpgradeCreateMetadata {
            upgrade_name: "Upgrade_AmericaSupplyLines".into(),
            exempt_under_construction: true,
        });
    logic.apply_grant_upgrade_create_on_create(pid);

    let obj = logic.host_object(oid).expect("oid");
    assert!(obj.has_upgrade_tag("Upgrade_AmericaRadar"));
    // C++ Object::hasUpgrade reads only m_objectUpgradesCompleted
    // (Object.cpp:4432-4438); the PLAYER grant must not giveUpgrade either
    // object. applied_upgrades is the combined observation cache — the
    // onUpgradeCompleted updateUpgradeModules broadcast may legitimately
    // publish the tag — so assert the authority mask instead.
    assert!(!obj.has_object_upgrade_complete("Upgrade_AmericaSupplyLines"));
    let player_bldg = logic.host_object(pid).expect("pid");
    assert!(!player_bldg.has_object_upgrade_complete("Upgrade_AmericaSupplyLines"));
    let player = logic.roster.players.get(&0).expect("p");
    assert!(
        player
            .completed_upgrades
            .contains("Upgrade_AmericaSupplyLines")
    );
    assert!(!player.completed_upgrades.contains("Upgrade_AmericaRadar"));
    // A later ordinary player-upgrade refresh may publish the combined tag;
    // this does not route GrantUpgradeCreate through object giveUpgrade.
    logic.apply_researched_player_upgrades_to_object(pid);
    assert!(
        logic
            .host_object(pid)
            .unwrap()
            .has_upgrade_tag("Upgrade_AmericaSupplyLines")
    );
}

#[test]
fn special_power_create_starts_unit_recharge() {
    // C++ ProductionUpdate.cpp:821-825 + SpecialPowerCreate.cpp:41-48
    // startPowerRecharge — units must not spawn ready.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut tpl = ThingTemplate::new("AmericaInfantryColonelBurton");
    tpl.add_kind_of(KindOf::Infantry).set_health(200.0);
    tpl.modules.has_special_power_create = true;
    tpl.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_TimedDemoCharge".into()),
        module_kind: SpecialPowerModuleKind::SpecialAbility,
        special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::BurtonTimedCharges),
        reload_time_frames: 300,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), tpl);

    let id = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("burton");
    logic
        .notify_unit_production_complete(id, id, "AmericaInfantryColonelBurton")
        .expect("production callback");
    let o = logic.host_object(id).expect("o");
    assert!(
        !o.is_special_power_ready(&SpecialPowerType::BurtonTimedCharges),
        "SpecialPowerCreate must start ReloadTime, not spawn ready"
    );
    // The authored SpecialPowerModule owns this timer (module source_index 0).
    let remaining = o.special_power_countdown_seconds(&SpecialPowerType::BurtonTimedCharges);
    assert!(
        (remaining - 10.0).abs() < 0.01,
        "ReloadTime 300 frames / 30 = 10s, got {remaining}"
    );
}

#[test]
fn authored_veterancy_create_controls_minigunner_training_per_world_and_player() {
    use crate::game_logic::{Player, Team, VeterancyLevel};

    fn world(module: &str, name: &str, trainable: &str, owner_science: bool) -> GameLogic {
        let mut logic = GameLogic::new();
        let mut owner = Player::new(1, Team::China, "Owner", false);
        if owner_science {
            owner.unlocked_sciences.insert("Infa_SCIENCE_RedGuardTraining".into());
        }
        let mut ally = Player::new(2, Team::China, "Ally", false);
        ally.unlocked_sciences.insert("Infa_SCIENCE_RedGuardTraining".into());
        logic.add_player(owner);
        logic.add_player(ally);
        let source = format!(
            "Object {name}\n IsTrainable = {trainable}\n KindOf = INFANTRY SELECTABLE\n {module}\nEnd\n"
        );
        let mut sciences = game_engine::common::rts::science::ScienceStore::new();
        sciences.add_science(game_engine::common::rts::science::ScienceInfo::new(
            1,
            "Infa_SCIENCE_RedGuardTraining",
        ));
        sciences.add_science(game_engine::common::rts::science::ScienceInfo::new(
            2,
            "SCIENCE_RedGuardTraining",
        ));
        let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
            [("training.ini".to_string(), source)],
            game_engine::common::rts::science::ScienceNameFacts::from_store(&sciences).into(),
        ).unwrap();
        logic.admit_receiving_module_content(content).unwrap();
        logic
    }

    let correct = "Behavior = VeterancyGainCreate Training\n StartingLevel = ELITE\n ScienceRequired = Infa_SCIENCE_RedGuardTraining\nEnd";
    let wrong = "Behavior = VeterancyGainCreate Training\n StartingLevel = ELITE\n ScienceRequired = SCIENCE_RedGuardTraining\nEnd";
    let unconditional = "Behavior = VeterancyGainCreate Training\n StartingLevel = VETERAN\nEnd";
    let minimum = "Behavior = VeterancyGainCreate First\n StartingLevel = HEROIC\nEnd\nBehavior = VeterancyGainCreate Second\n StartingLevel = VETERAN\nEnd";
    let name = "Infa_ChinaInfantryMiniGunner";
    let mut authored = world(correct, name, "Yes", true);
    let mut absent = world("", name, "Yes", true);
    let mut mismatch = world(wrong, name, "Yes", true);
    let mut ally_only = world(correct, name, "Yes", false);
    let mut untrainable = world(correct, name, "No", true);
    let mut renamed = world(correct, "DifferentInfantry", "Yes", true);
    let mut no_science_required = world(unconditional, "UnconditionalInfantry", "Yes", false);
    let mut minimum_level = world(minimum, "ExperiencedInfantry", "Yes", false);
    let mut ids = Vec::new();
    for (logic, template, expected) in [
        (&mut authored, name, VeterancyLevel::Elite),
        (&mut absent, name, VeterancyLevel::Rookie),
        (&mut mismatch, name, VeterancyLevel::Rookie),
        (&mut ally_only, name, VeterancyLevel::Rookie),
        (&mut untrainable, name, VeterancyLevel::Rookie),
        (&mut renamed, "DifferentInfantry", VeterancyLevel::Elite),
        (&mut no_science_required, "UnconditionalInfantry", VeterancyLevel::Veteran),
        (&mut minimum_level, "ExperiencedInfantry", VeterancyLevel::Heroic),
    ] {
        let id = logic.create_object_for_player(template, 1, Vec3::ZERO).unwrap();
        assert_eq!(logic.host_object(id).unwrap().veterancy.experience.level, expected);
        ids.push(id);
    }
    assert!(ids.iter().all(|id| *id == ids[0]));
    let ally_id = ally_only.create_object_for_player(name, 2, Vec3::ZERO).unwrap();
    assert_eq!(ally_only.host_object(ally_id).unwrap().veterancy.experience.level, VeterancyLevel::Elite);
}

#[test]
fn veterancy_gain_create_uses_controlling_player_sciences_only() {
    // C++ VeterancyGainCreate.cpp:61-73 controlling player only.
    use crate::game_logic::{
        Player, Team, ThingTemplate, VeterancyGainCreateMetadata, VeterancyLevel,
    };

    let mut logic = GameLogic::new();
    let mut owner = Player::new(0, Team::USA, "Owner", true);
    owner.is_alive = true;
    let mut ally = Player::new(1, Team::USA, "Ally", false);
    ally.is_alive = true;
    ally.unlocked_sciences
        .insert("SCIENCE_RedGuardTraining".into());
    logic.roster.players.insert(0, owner);
    logic.roster.players.insert(1, ally);

    let mut tpl = ThingTemplate::new("ChinaInfantryRedguard");
    tpl.add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(120.0);
    tpl.veterancy.is_trainable = true;
    tpl.upgrades.veterancy_gain_creates
        .push(VeterancyGainCreateMetadata {
            starting_level: VeterancyLevel::Veteran,
            science_required: Some("SCIENCE_RedGuardTraining".into()),
        });
    logic.definitions.templates.insert("ChinaInfantryRedguard".into(), tpl);

    let owned = logic
        .create_object_for_player("ChinaInfantryRedguard", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("owned");
    assert_eq!(
        logic.host_object(owned).expect("o").veterancy.experience.level,
        VeterancyLevel::Rookie,
        "ally training science must not veteran the controlling player's unit"
    );

    let allied = logic
        .create_object_for_player("ChinaInfantryRedguard", 1, Vec3::new(20.0, 0.0, 0.0))
        .expect("ally unit");
    assert_eq!(
        logic.host_object(allied).expect("a").veterancy.experience.level,
        VeterancyLevel::Veteran,
        "controlling player with the science must grant StartingLevel"
    );
}

#[test]
fn pilot_veterancy_gain_uses_set_min_and_trainable_gate() {
    // C++ VeterancyGainCreate.cpp:68-71 isTrainable + setMinVeterancyLevel
    // (health/weapon onVeterancyLevelChanged). Direct level writes skip FX.
    use crate::game_logic::{Team, ThingTemplate, VeterancyCrateCollideMetadata, VeterancyLevel};

    let mut logic = GameLogic::new();
    // ActiveBody::onVeterancyLevelChanged scales by GameData
    // HealthBonus_Veteran (retail 120%); the world admits that rule.
    logic
        .admit_combat_bonus_ini_sources(["GameData\n HealthBonus_Veteran = 120%\nEnd\n"])
        .unwrap();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut pilot = ThingTemplate::new("AmericaInfantryPilot");
    pilot
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    pilot.veterancy.is_trainable = true;
    pilot.destruction.veterancy_crate_collide = Some(VeterancyCrateCollideMetadata {
        is_pilot: true,
        required_kind_of_vehicle: true,
        forbidden_kind_of_dozer: true,
        effect_range: Some(0.0),
        adds_owner_veterancy: true,
        starting_level: Some(VeterancyLevel::Veteran),
    });
    logic.definitions.templates.insert("AmericaInfantryPilot".into(), pilot);

    let id = logic
        .create_object("AmericaInfantryPilot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("pilot");
    let o = logic.host_object(id).expect("p");
    assert_eq!(o.veterancy.experience.level, VeterancyLevel::Veteran);
    assert!(
        (o.active_body_ledger.health.maximum - 120.0).abs() < 0.01,
        "setMinVeterancyLevel must apply +20% Veteran HP, got {}",
        o.active_body_ledger.health.maximum
    );

    let mut locked = ThingTemplate::new("UntrainablePilot");
    locked
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    locked.veterancy.is_trainable = false;
    locked.destruction.veterancy_crate_collide = Some(VeterancyCrateCollideMetadata {
        is_pilot: true,
        required_kind_of_vehicle: true,
        forbidden_kind_of_dozer: true,
        effect_range: Some(0.0),
        adds_owner_veterancy: true,
        starting_level: Some(VeterancyLevel::Veteran),
    });
    logic.definitions.templates.insert("UntrainablePilot".into(), locked);
    let uid = logic
        .create_object("UntrainablePilot", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("locked");
    let u = logic.host_object(uid).expect("u");
    assert_eq!(
        u.veterancy.experience.level,
        VeterancyLevel::Rookie,
        "untrainable must skip setMinVeterancyLevel"
    );
}
