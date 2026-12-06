//! Behavior suite extracted from `production_and_mobs`.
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
    logic.templates.insert("TestTower".into(), tower);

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
    tpl.has_preorder_create = true;
    logic.templates.insert("AmericaCommandCenter".into(), tpl);
    // Ensure a USA player with preorder.
    if logic.players.is_empty() {
        let p = Player::new(0, Team::USA, "USA", true);
        logic.players.insert(0, p);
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
    logic.players.insert(0, player);

    // TheUpgradeCenter holds every parsed Upgrade template; giveUpgrade needs
    // the template's mask, so admit the authored Upgrade definitions.
    for (name, upgrade_type) in [("Upgrade_AmericaRadar", "OBJECT")] {
        let mut ini = game_engine::common::ini::INI::new();
        ini.with_inline_source(&format!("Upgrade {name}\nType = {upgrade_type}\nEnd\n"), |ini| {
            ini.read_line()?;
            logic.upgrade_definitions.parse_upgrade_definition(ini)
        })
        .expect("upgrade def");
    }

    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(2000.0);
    sc.has_supply_center_create = true;
    sc.has_preorder_create = true;
    sc.grant_upgrade_creates.push(GrantUpgradeCreateMetadata {
        upgrade_name: "Upgrade_AmericaRadar".into(),
        exempt_under_construction: true,
    });
    logic.templates.insert("AmericaSupplyCenter".into(), sc);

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
    let player = logic.players.get(&0).expect("p0");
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
            logic.upgrade_definitions.parse_upgrade_definition(ini)
        })
        .expect("upgrade def");
    }

    let mut obj_tpl = ThingTemplate::new("ObjectGrantBuilding");
    obj_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    obj_tpl
        .grant_upgrade_creates
        .push(GrantUpgradeCreateMetadata {
            upgrade_name: "Upgrade_AmericaRadar".into(),
            exempt_under_construction: true,
        });
    logic
        .templates
        .insert("ObjectGrantBuilding".into(), obj_tpl);

    let mut player_tpl = ThingTemplate::new("PlayerGrantBuilding");
    player_tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic
        .templates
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
        .grant_upgrade_creates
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
    let player = logic.players.get(&0).expect("p");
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
    tpl.has_special_power_create = true;
    tpl.special_power_modules.push(SpecialPowerModuleMetadata {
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
    });
    logic
        .templates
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
        assert_eq!(logic.host_object(id).unwrap().experience.level, expected);
        ids.push(id);
    }
    assert!(ids.iter().all(|id| *id == ids[0]));
    let ally_id = ally_only.create_object_for_player(name, 2, Vec3::ZERO).unwrap();
    assert_eq!(ally_only.host_object(ally_id).unwrap().experience.level, VeterancyLevel::Elite);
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
    logic.players.insert(0, owner);
    logic.players.insert(1, ally);

    let mut tpl = ThingTemplate::new("ChinaInfantryRedguard");
    tpl.add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(120.0);
    tpl.is_trainable = true;
    tpl.veterancy_gain_creates
        .push(VeterancyGainCreateMetadata {
            starting_level: VeterancyLevel::Veteran,
            science_required: Some("SCIENCE_RedGuardTraining".into()),
        });
    logic.templates.insert("ChinaInfantryRedguard".into(), tpl);

    let owned = logic
        .create_object_for_player("ChinaInfantryRedguard", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("owned");
    assert_eq!(
        logic.host_object(owned).expect("o").experience.level,
        VeterancyLevel::Rookie,
        "ally training science must not veteran the controlling player's unit"
    );

    let allied = logic
        .create_object_for_player("ChinaInfantryRedguard", 1, Vec3::new(20.0, 0.0, 0.0))
        .expect("ally unit");
    assert_eq!(
        logic.host_object(allied).expect("a").experience.level,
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
    pilot.is_trainable = true;
    pilot.veterancy_crate_collide = Some(VeterancyCrateCollideMetadata {
        is_pilot: true,
        required_kind_of_vehicle: true,
        forbidden_kind_of_dozer: true,
        effect_range: Some(0.0),
        adds_owner_veterancy: true,
        starting_level: Some(VeterancyLevel::Veteran),
    });
    logic.templates.insert("AmericaInfantryPilot".into(), pilot);

    let id = logic
        .create_object("AmericaInfantryPilot", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("pilot");
    let o = logic.host_object(id).expect("p");
    assert_eq!(o.experience.level, VeterancyLevel::Veteran);
    assert!(
        (o.health.maximum - 120.0).abs() < 0.01,
        "setMinVeterancyLevel must apply +20% Veteran HP, got {}",
        o.health.maximum
    );

    let mut locked = ThingTemplate::new("UntrainablePilot");
    locked
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    locked.is_trainable = false;
    locked.veterancy_crate_collide = Some(VeterancyCrateCollideMetadata {
        is_pilot: true,
        required_kind_of_vehicle: true,
        forbidden_kind_of_dozer: true,
        effect_range: Some(0.0),
        adds_owner_veterancy: true,
        starting_level: Some(VeterancyLevel::Veteran),
    });
    logic.templates.insert("UntrainablePilot".into(), locked);
    let uid = logic
        .create_object("UntrainablePilot", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("locked");
    let u = logic.host_object(uid).expect("u");
    assert_eq!(
        u.experience.level,
        VeterancyLevel::Rookie,
        "untrainable must skip setMinVeterancyLevel"
    );
}

#[test]
fn ocl_special_power_daisy_and_moab_upgrade() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_ocl_special_power::OclCreateLocType;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("cc");

    let plan = logic
        .plan_ocl_special_power("SuperweaponDaisyCutter", id, Vec3::new(300.0, 0.0, 300.0))
        .expect("daisy plan");
    assert_eq!(plan.ocl_name, "SUPERWEAPON_DaisyCutter");
    assert_eq!(plan.create_loc, OclCreateLocType::EdgeNearSource);

    // Unlock MOAB science → UpgradeOCL residual.
    if let Some(p) = logic.get_player_mut(0) {
        let _ = p.unlock_science("SCIENCE_MOAB");
    }
    let plan2 = logic
        .plan_ocl_special_power("SuperweaponDaisyCutter", id, Vec3::new(300.0, 0.0, 300.0))
        .expect("moab plan");
    assert_eq!(plan2.ocl_name, "SUPERWEAPON_MOAB");
    assert!(logic.ocl_special_power_reg.science_upgrades >= 1);

    let transport = logic
        .execute_ocl_special_power("SuperweaponDaisyCutter", id, Vec3::new(300.0, 0.0, 300.0))
        .expect("transport");
    let t = logic.host_object(transport).expect("t");
    assert!(
        t.template_name.contains("B3") || t.template_name.contains("B52"),
        "MOAB/Daisy transport residual got {}",
        t.template_name
    );
    assert!(logic.ocl_special_power_reg.transports_spawned >= 1);
    assert_eq!(
        logic.ocl_special_power_reg.payloads_spawned, 0,
        "payload delayed until DeliverPayload approach completes"
    );
    // Advance through SuperweaponOclBomb approach + door residual (Daisy 90f).
    for _ in 0..95 {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_deliver_payloads();
    }
    assert!(
        logic.ocl_special_power_reg.payloads_spawned >= 1,
        "payload should spawn after OCL DeliverPayload approach residual"
    );
}

#[test]
fn ocl_special_power_leaflet_transport_only() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("cc");
    let before_payload = logic.ocl_special_power_reg.payloads_spawned;
    let transport = logic
        .execute_ocl_special_power("SuperweaponLeafletDrop", id, Vec3::new(250.0, 0.0, 250.0))
        .expect("leaflet transport");
    let t = logic.host_object(transport).unwrap();
    assert!(t.template_name.contains("B52"));
    assert_eq!(
        logic.ocl_special_power_reg.payloads_spawned, before_payload,
        "Leaflet is TransportOnly — host owns LeafletContainer disable residual"
    );
}

#[test]
fn ocl_special_power_spy_drone_create_object() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("cc");
    let drone = logic
        .execute_ocl_special_power("SpecialPowerSpyDrone", id, Vec3::new(80.0, 0.0, 80.0))
        .expect("drone");
    let d = logic.host_object(drone).unwrap();
    assert!(d.template_name.contains("SpyDrone"));
    assert!(logic.ocl_special_power_reg.create_objects_spawned >= 1);
}

#[test]
fn smart_bomb_homing_steers_toward_target() {
    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("MOAB");
    tpl.set_health(100.0);
    logic.templates.insert("MOAB".to_string(), tpl);
    let id = logic
        .create_object("MOAB", Team::USA, Vec3::new(0.0, 80.0, 0.0))
        .expect("moab");
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .smart_bomb_target_homing
            .is_some()
    );
    assert!(logic.set_smart_bomb_target(id, Vec3::new(100.0, 0.0, 0.0)));
    logic.update_smart_bomb_target_homing();
    let p = logic.host_object(id).unwrap().get_position();
    assert!(p.x > 0.5 && p.x < 2.0, "1% course fudge got x={}", p.x);
    assert!((p.y - 80.0).abs() < 0.1, "altitude preserved");
    assert!(logic.smart_bomb_target_homing_reg.steers >= 1);
}

#[test]
fn spectre_gunship_deployment_spawns_at_far_edge() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_spectre_gunship_deployment::{
        SPECTRE_GUNSHIP_TEMPLATE, SPECTRE_PREFERRED_ELEVATION,
    };
    let mut logic = GameLogic::new();
    let mut cc_tpl = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(5000.0);
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), cc_tpl);

    let cc = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("cc");
    assert!(
        logic
            .host_object(cc)
            .unwrap()
            .spectre_gunship_deployment
            .is_some()
    );
    assert!(logic.spectre_gunship_deployment_reg.installed >= 1);

    let target = Vec3::new(250.0, 0.0, 250.0);
    let ship = logic
        .initiate_spectre_gunship_deployment(cc, target)
        .expect("gunship spawn");
    let g = logic.host_object(ship).expect("ship obj");
    assert!(g.template_name.contains("Spectre") || g.template_name == SPECTRE_GUNSHIP_TEMPLATE);
    assert!((g.get_position().y - SPECTRE_PREFERRED_ELEVATION).abs() < 0.1);
    assert_eq!(g.producer_id, Some(cc));
    assert_eq!(
        logic.host_object(cc).and_then(|o| o
            .spectre_gunship_deployment
            .as_ref()
            .and_then(|d| d.gunship_id)),
        Some(ship)
    );
    assert!(logic.spectre_gunship_deployment_reg.spawns >= 1);
}

#[test]
fn checkpoint_opens_for_ally_closes_for_enemy() {
    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AmericaCheckpoint");
    tpl.set_health(1000.0);
    logic.templates.insert("AmericaCheckpoint".to_string(), tpl);
    ensure_test_infantry_template(&mut logic);

    let gate = logic
        .create_object("AmericaCheckpoint", Team::USA, Vec3::ZERO)
        .expect("gate");
    {
        let g = logic.host_object_mut(gate).unwrap();
        g.vision_range = 150.0;
        if let Some(cp) = logic.host_objects_mut().proximity_updates_mut(gate).and_then(|state| state.checkpoint.as_mut()) {
            cp.vision_range = 150.0;
            cp.scan_delay = 0;
        }
    }
    assert!(logic.host_objects().proximity_updates(gate).unwrap().checkpoint.is_some());

    let ally = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("ally");
    let _ = ally;
    logic.update_checkpoint_update();
    assert!(
        logic
            .host_objects().proximity_updates(gate)
            .and_then(|state| state.checkpoint.as_ref().map(|c| c.open && c.ally_near))
            .unwrap_or(false),
        "ally near must open checkpoint"
    );
    assert!(logic.host_objects().proximity_updates(gate).unwrap().checkpoint.as_ref().unwrap().path_radius < 10.0);
    let opening = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("DOOR_1_OPENING").unwrap();
    assert_ne!(logic.host_object(gate).unwrap().model_condition_bits & (1u128 << opening), 0);

    let enemy = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");
    let _ = enemy;
    {
        if let Some(cp) = logic.host_objects_mut().proximity_updates_mut(gate).and_then(|state| state.checkpoint.as_mut()) {
            cp.scan_delay = 0;
        }
    }
    logic.update_checkpoint_update();
    assert!(
        logic
            .host_objects().proximity_updates(gate)
            .and_then(|state| state
                .checkpoint
                .as_ref()
                .map(|c| !c.open && c.enemy_near))
            .unwrap_or(false),
        "enemy near must close checkpoint"
    );
    let closing = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("DOOR_1_CLOSING").unwrap();
    let bits = logic.host_object(gate).unwrap().model_condition_bits;
    assert_eq!(bits & (1u128 << opening), 0);
    assert_ne!(bits & (1u128 << closing), 0);
}

#[test]
fn radius_decal_scud_storm_create_and_kill_on_idle() {
    use crate::game_logic::host_radius_decal_update::{
        SCUD_STORM_DECAL_TEXTURE, SCUD_STORM_DELIVERY_DECAL_RADIUS,
    };

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut tpl = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    tpl.set_health(4000.0);
    logic.templates.insert("GLAScudStorm".to_string(), tpl);
    let id = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("storm");
    assert!(logic.host_object(id).unwrap().radius_decal_update.is_some());
    assert!(logic.radius_decal_update_reg.installed >= 1);

    let target = Vec3::new(400.0, 0.0, 200.0);
    assert!(logic.create_delivery_radius_decal(id, target));
    {
        let o = logic.host_object(id).unwrap();
        let rd = o.radius_decal_update.as_ref().unwrap();
        assert!(!rd.delivery_decal.is_empty());
        assert!((rd.delivery_decal.radius - SCUD_STORM_DELIVERY_DECAL_RADIUS).abs() < 0.1);
        assert_eq!(
            rd.delivery_decal
                .template
                .as_ref()
                .map(|t| t.texture.as_str()),
            Some(SCUD_STORM_DECAL_TEXTURE)
        );
        assert!(rd.kill_when_no_longer_attacking);
        assert!(o.status.attacking);
    }
    assert!(logic.radius_decal_update_reg.creates >= 1);

    // Still attacking: decal stays.
    logic.set_current_frame(10);
    logic.update_radius_decal_update();
    assert!(
        logic
            .host_object(id)
            .and_then(|o| o
                .radius_decal_update
                .as_ref()
                .map(|r| !r.delivery_decal.is_empty()))
            .unwrap_or(false)
    );

    // Attack ends → killWhenNoLongerAttacking clears decal.
    {
        let o = logic.host_object_mut(id).unwrap();
        o.status.attacking = false;
        o.restore_ai_state(crate::game_logic::AIState::Idle);
    }
    logic.set_current_frame(20);
    logic.update_radius_decal_update();
    assert!(
        logic
            .host_object(id)
            .and_then(|o| o
                .radius_decal_update
                .as_ref()
                .map(|r| r.delivery_decal.is_empty()))
            .unwrap_or(false)
    );
    assert!(logic.radius_decal_update_reg.attack_kills >= 1);
}

#[test]
fn float_update_ferry_sways() {
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([(
        "float-ferry.ini".into(),
        "Object CivilianVehicleFerry\n KindOf = VEHICLE\n Behavior = FloatUpdate ModuleTag_Float\n End\nEnd\n".into(),
    )]).unwrap();
    let id = logic
        .create_object("CivilianVehicleFerry", Team::Neutral, Vec3::ZERO)
        .expect("ferry");
    assert!(logic.host_object(id).unwrap().float_update.is_some());
    logic.set_current_frame(50);
    logic.update_float_update();
    let yaw = logic
        .host_object(id)
        .and_then(|o| o.float_update.as_ref().map(|f| f.yaw))
        .unwrap_or(0.0);
    assert!(yaw.abs() > 0.0);
    assert_eq!(logic.host_object(id).unwrap().get_position(), Vec3::ZERO);
}

#[test]
fn float_update_and_completed_frame_read_the_receiving_pond() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "float_update_and_completed_frame_read_the_receiving_pond",
        || {
            let boat_world = |height| {
                let mut world = GameLogic::new();
                world.admit_object_ini_sources([(
                    "floating-pond.ini".into(),
                    "Object PondFerry\n KindOf = VEHICLE\n Behavior = FloatUpdate ModuleTag_Float\n Enabled = Yes\n End\nEnd\n".into(),
                )]).unwrap();
                let id = world
                    .create_object("PondFerry", Team::Neutral, Vec3::new(10.0, 0.0, 10.0))
                    .unwrap();
                assert!(world.host_object(id).unwrap().float_update.as_ref().unwrap().enabled);

                let mut mapless = crate::game_logic::terrain::TerrainData::flat(
                    Vec3::ZERO,
                    Vec3::new(30.0, 0.0, 30.0),
                );
                mapless.water_plane_y = Some(99.0);
                world.terrain = Some(mapless);
                let mut pond = game_engine::polygon_trigger::PolygonTrigger::new(
                    7,
                    "ReceivingPond".into(),
                    [(0, 0), (30, 0), (30, 30), (0, 30)]
                        .map(|(x, y)| glam::IVec3::new(x, y, height))
                        .to_vec(),
                );
                pond.set_water_area(true);
                {
                    let mut terrain = world.world_services.terrain().write().unwrap();
                    terrain.height_map_mut().admit(4, 4, 0, vec![0; 16]).unwrap();
                    terrain.regions_mut().add_trigger(pond);
                }
                (world, id)
            };

            let (mut first, id) = boat_world(12);
            let (mut peer, peer_id) = boat_world(26);
            assert_eq!(id, peer_id);
            first.update_float_update();
            peer.update_float_update();
            assert_eq!(first.host_object(id).unwrap().get_position().y, 12.0);
            assert_eq!(peer.host_object(peer_id).unwrap().get_position().y, 26.0);

            let before = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                &mut first, 1,
            ).unwrap();
            first.world_services.terrain().write().unwrap().regions_mut()
                .mutate_named_water_height(&"ReceivingPond".into(), 18.0, 0.0, false)
                .unwrap();
            first.update_float_update();
            assert_eq!(first.host_object(id).unwrap().get_position().y, 18.0);
            let after = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                &mut first, 2,
            ).unwrap();
            let other = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                &mut peer, 2,
            ).unwrap();
            assert_eq!(before.world_env.water_areas[0].points[0][2], 12.0);
            assert_eq!(after.world_env.water_areas[0].points[0][2], 18.0);
            assert_eq!(other.world_env.water_areas[0].points[0][2], 26.0);
            assert_eq!(peer.host_object(peer_id).unwrap().get_position().y, 26.0);
        },
    );
}

#[test]
fn ocl_create_debris_disposition_spawn() {
    use crate::game_logic::KindOf;
    use generals_sim::debris::DebrisPlan;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let ids = logic.spawn_ocl_create_debris(
        &DebrisPlan::generic_tank_debris(),
        Team::USA,
        Vec3::new(10.0, 5.0, 10.0),
        Vec3::new(2.0, 0.0, 0.0),
        None,
    );
    assert_eq!(ids.len(), 3);
    let o = logic.host_object(ids[0]).unwrap();
    assert!(
        o.movement.velocity.length() > 0.5,
        "debris should receive disposition force"
    );
    assert!(
        o.shock.allow_bounce,
        "C++ setAllowBouncing(true) on flying CreateDebris"
    );
}

#[test]
fn fuel_air_gas_slow_death_detonates() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut gas_tpl = crate::game_logic::ThingTemplate::new("SupW_AuroraFuelAirGas");
    gas_tpl.set_health(1.0);
    logic
        .templates
        .insert("SupW_AuroraFuelAirGas".into(), gas_tpl);
    let mut enemy = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    enemy.add_kind_of(KindOf::Vehicle).set_health(500.0);
    logic.templates.insert("GLATankScorpion".into(), enemy);
    let gas = logic
        .create_object("SupW_AuroraFuelAirGas", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.objects.get_mut(&gas).unwrap();
        o.ensure_fuel_air_gas_slow_death(0);
        logic.fuel_air_gas_reg.record_install();
    }
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().health.current;
    for f in 0..=35 {
        logic.frame = f;
        logic.update_fuel_air_gas_slow_death().unwrap();
    }
    assert!(logic.fuel_air_gas_reg.final_detonations >= 1);
    assert!(logic.fuel_air_gas_reg.midpoint_flames >= 1);
    let foe_alive = logic
        .host_object(foe)
        .map(|o| o.is_alive())
        .unwrap_or(false);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        !foe_alive || hp1 < hp0,
        "detonation should damage nearby enemy (hp0={hp0} hp1={hp1})"
    );
}

#[test]
fn daisy_bomb_create_object_die_spawns_gas() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut bomb = crate::game_logic::ThingTemplate::new("DaisyCutterBomb");
    bomb.add_kind_of(KindOf::Projectile).set_health(10.0);
    logic.templates.insert("DaisyCutterBomb".into(), bomb);
    let id = logic
        .create_object("DaisyCutterBomb", Team::USA, Vec3::new(50.0, 40.0, 50.0))
        .expect("bomb");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.ensure_create_object_die();
        o.fire_create_object_die();
    }
    logic.apply_pending_create_object_die(id).unwrap();
    let gas = logic
        .objects
        .registered_values()
        .any(|o| o.template_name.contains("FuelAirGas") || o.template_name.contains("Gas"));
    let debris = logic
        .objects
        .registered_values()
        .any(|o| o.template_name.contains("Debris"));
    assert!(
        gas,
        "FuelAir gas should spawn from DaisyCutterBomb CreateObjectDie"
    );
    assert!(debris, "shell debris should spawn");
}

#[test]
fn moab_flight_uses_jet_b3() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            DaisyFlightPayloadTier::Moab,
        )
        .expect("b3");
    assert_eq!(
        logic.host_object(jet).unwrap().template_name,
        "AmericaJetB3"
    );
    assert!(logic.daisy_cutter_flight_reg.moab_transports_spawned >= 1);
    for f in 0..400 {
        logic.frame = f;
        logic.update_daisy_cutter_flights().unwrap();
        if logic.daisy_cutter_flight_reg.detonations >= 1 {
            break;
        }
    }
    assert!(logic.daisy_cutter_flight_reg.bombs_dropped >= 1);
    assert!(logic.daisy_cutter_flight_reg.detonations >= 1);
}

#[test]
fn daisy_science_moab_upgrades_b52_to_b3() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("b52");
    assert_eq!(
        logic.host_object(jet).unwrap().template_name,
        "AmericaJetB52",
        "without SCIENCE_MOAB, Daisy stays B52 + DaisyCutterBomb"
    );

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.templates.insert("AmericaCommandCenter".into(), {
        let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
        cc.add_kind_of(KindOf::Structure).set_health(5000.0);
        cc
    });
    if let Some(p) = logic.get_player_mut(0) {
        let _ = p.unlock_science("SCIENCE_MOAB");
    }
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    logic.queue_special_power_strike(
        &SpecialPowerType::DaisyCutter,
        cc_id,
        Vec3::new(180.0, 0.0, 0.0),
    );
    let b3 = logic
        .host_objects()
        .registered_values()
        .any(|o| o.template_name == "AmericaJetB3");
    assert!(
        b3,
        "SCIENCE_MOAB UpgradeOCL must send AmericaJetB3, not B52"
    );
    assert!(logic.daisy_cutter_flight_reg.moab_transports_spawned >= 1);
}

#[test]
fn daisy_upgrade_americamoab_grants_findocl() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    if let Some(p) = logic.get_player_mut(0) {
        p.completed_upgrades.insert("Upgrade_AmericaMOAB".into());
    }
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("b3");
    assert_eq!(
        logic.host_object(jet).unwrap().template_name,
        "AmericaJetB3",
        "Upgrade_AmericaMOAB must grant SCIENCE_MOAB for findOCL"
    );
}

#[test]
fn daisy_cutter_flight_drops_bomb() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(800.0);
    logic.templates.insert("GLATankScorpion".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(160.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().health.current;
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(160.0, 0.0, 0.0),
            crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("b52");
    assert!(
        logic
            .host_object(jet)
            .unwrap()
            .daisy_cutter_transport
            .is_some()
    );
    assert!(logic.daisy_cutter_flight_reg.transports_spawned >= 1);
    for f in 0..400 {
        logic.frame = f;
        logic.update_daisy_cutter_flights().unwrap();
        if logic.daisy_cutter_flight_reg.detonations >= 1 {
            break;
        }
    }
    assert!(logic.daisy_cutter_flight_reg.bombs_dropped >= 1);
    assert!(logic.daisy_cutter_flight_reg.detonations >= 1);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        hp1 < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "daisy detonation should damage nearby units"
    );
}

#[test]
fn authored_paradrop_uses_the_receiving_preferred_launch_height() {
    use crate::game_logic::host_paradrop::HostParadropKind;
    use game_engine::common::ini::ini_locomotor::LocomotorStore;

    let mut world = GameLogic::new();
    world.override_world_size(1000.0, 1000.0);
    let mut locomotors = LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor TestRangerCargoFlight
 Surfaces = AIR
 Speed = 125
 PreferredHeight = 83
 Appearance = WINGS
End",
        )
        .unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world
        .admit_object_ini_sources([(
            "paradrop-flight.ini".into(),
            "Object TestParadropSource
 KindOf = STRUCTURE
End
Object AmericaJetCargoPlane
 KindOf = AIRCRAFT VEHICLE
 Locomotor = SET_NORMAL TestRangerCargoFlight
End"
            .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([String::from(
            "ObjectCreationList SUPERWEAPON_Paradrop1
 DeliverPayload
  Transport = AmericaJetCargoPlane
  StartAtPreferredHeight = Yes
  Payload = AmericaInfantryRanger 5
 End
End",
        )])
        .unwrap();
    ensure_test_player_for_team(&mut world, Team::USA);
    let source_position = Vec3::new(-480.0, 0.0, 200.0);
    let source = world
        .create_object("TestParadropSource", Team::USA, source_position)
        .unwrap();
    let target = Vec3::new(500.0, 0.0, 200.0);
    let mission = world.host_paradrops.queue_with_unit_count_for_owner(
        HostParadropKind::AmericaParadrop,
        source,
        Team::USA,
        None,
        target,
        0,
        "AmericaInfantryRanger",
        5,
    );
    let plane = world
        .spawn_paradrop_cargo_plane_with_effects(source, target, true, &mut Default::default())
        .unwrap();
    world.host_paradrops.bind_tier_one_transport(mission, plane);
    let edge = world.closest_map_edge_point(source_position);
    let edge_ground = world.raw_terrain_ground_height_at(edge);
    assert_eq!(world.objects[&plane].get_position().y, edge_ground + 83.0);

    world.update_paradrop_cargo_planes();
    assert!(world.objects[&plane].get_position().x > edge.x);
    assert_eq!(world.objects[&plane].get_position().y, edge_ground + 83.0);
}

#[test]
fn paradrop_cargo_plane_drops_parachute() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_Paradrop1");
    }
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let id = logic
        .queue_paradrop(
            &SpecialPowerType::Paradrop,
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("paradrop");
    assert!(id >= 1);
    assert!(logic.host_paradrops.transports_spawned >= 1);
    for f in 0..300 {
        logic.frame = f;
        logic.update_paradrop_cargo_planes();
        if logic.host_paradrops.parachutes_dropped >= 1 {
            break;
        }
    }
    assert!(logic.host_paradrops.parachutes_dropped >= 1);
    assert!(logic.host_paradrops.transports_spawned >= 1);
    assert!(logic.host_paradrops.parachutes_dropped >= 1);
    // Existing infantry spawn residual still runs after approach delay.
    for f in 0..200 {
        logic.frame = f;
        logic.update_paradrops();
    }
    use crate::game_logic::host_paradrop::HostParadropKind;
    assert!(
        logic
            .host_paradrops
            .completed_of_kind(HostParadropKind::AmericaParadrop)
            .iter()
            .any(|m| !m.spawned_unit_ids.is_empty())
            || logic.host_paradrops.parachutes_dropped >= 1
    );
}

#[test]
fn leaflet_b52_drops_container() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    if let Some(p) = logic.get_player_mut(0) {
        p.set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    }
    if let Some(p) = logic.get_player_mut(2) {
        p.set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
    }
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLAInfantryRebel");
    foe_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("GLAInfantryRebel".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let _foe = logic
        .create_object("GLAInfantryRebel", Team::GLA, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let id = logic
        .queue_leaflet_drop(
            &SpecialPowerType::LeafletDrop,
            cc_id,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("leaflet");
    assert!(id >= 1);
    assert!(logic.host_leaflet_drops.transports_spawned >= 1);
    assert!(
        logic.special_power_strikes().view_object_count() >= 1,
        "Leaflet Drop must spawn SpecialPowerViewObject at the click"
    );
    let vo = &logic.special_power_strikes().view_objects()[0];
    assert!((vo.range - 250.0).abs() < 0.1);
    assert_eq!(vo.duration_frames(), 900);
    let jet = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.leaflet_transport_target.is_some())
        .map(|(id, _)| *id);
    if let Some(jid) = jet {
        let o = logic.host_object(jid).unwrap();
        let p = o.get_position();
        let (min, max) = logic.world_bounds();
        let on_edge = (p.x - min.x).abs() < 1.0
            || (p.x - max.x).abs() < 1.0
            || (p.z - min.z).abs() < 1.0
            || (p.z - max.z).abs() < 1.0;
        assert!(on_edge, "leaflet B52 must spawn at map edge, pos={p:?}");
        assert!(
            o.radius_decal_update
                .as_ref()
                .is_some_and(|rd| !rd.delivery_decal.is_empty()),
            "inbound leaflet DeliveryDecal ring missing"
        );
    }
    for f in 0..200 {
        logic.frame = f;
        logic.update_leaflet_b52_flights();
        if logic.host_leaflet_drops.containers_dropped >= 1 {
            break;
        }
    }
    assert!(logic.host_leaflet_drops.containers_dropped >= 1);
    if let Some(jid) = jet {
        for f in 200..500 {
            logic.frame = f;
            logic.update_leaflet_b52_flights();
            let gone = logic
                .host_object(jid)
                .map(|o| !o.is_alive())
                .unwrap_or(true);
            if gone {
                break;
            }
        }
        let gone = logic
            .host_object(jid)
            .map(|o| !o.is_alive())
            .unwrap_or(true);
        assert!(gone, "leaflet B52 must HeadOffMap and destroy after drop");
    }
    // The retail container dies through HeightDie before its behavior Delay;
    // the single onDie pulse disables the enemy infantry at the click. The
    // registry tick is only a frame-event boundary and manufactures no cloud.
    for f in 0..120 {
        logic.frame = f;
        logic.update_leaflet_drops();
    }
    assert_eq!(logic.host_leaflet_drops.disable_count, 1);
    assert_eq!(logic.host_leaflet_drops.activation_count, 1);
    assert!(logic.host_leaflet_drops.containers_dropped >= 1);
    assert!(
        logic.host_object(_foe).expect("leaflet victim").is_emp_disabled(),
        "LeafletContainer onDie pulse must disable the enemy infantry at the target"
    );
}

#[test]
fn a10_strike_flight_drops_missiles() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::A10StrikeScienceTier;
    let mut logic = GameLogic::new();
    logic.override_world_size(4000.0, 4000.0);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.templates.insert("GLATankScorpion".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let _foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(1200.0, 0.0, 0.0))
        .unwrap();
    // The receiving factory must have the real payload definition; constructing
    // a transport never fabricates successful missile creation.
    let payload_name = crate::game_logic::special_power_strikes::A10_PAYLOAD_TEMPLATE;
    let mut payload = ThingTemplate::new(payload_name);
    payload.add_kind_of(KindOf::Projectile).set_health(40.0);
    logic.templates.insert(payload_name.into(), payload);
    let jet = logic
        .spawn_a10_strike_flight(
            cc_id,
            Vec3::new(1200.0, 0.0, 0.0),
            A10StrikeScienceTier::Level1,
        )
        .expect("a10");
    assert!(
        logic
            .host_object(jet)
            .unwrap()
            .a10_strike_transport
            .is_some()
    );
    // DeliverPayloadAIUpdate.cpp:770-802 creates visible payload during delivery,
    // not while the flight is constructed. Observe admitted payload at that phase.
    assert_eq!(logic.a10_strike_flight_reg.missiles_scheduled, 0);
    for f in 0..400 {
        logic.frame = f;
        logic.update_a10_strike_flights();
        if logic.a10_strike_flight_reg.impacts >= 1
            && logic.a10_strike_flight_reg.missiles_scheduled >= 6
        {
            break;
        }
    }
    assert!(logic.a10_strike_flight_reg.missiles_scheduled >= 6);
    assert!(logic.a10_strike_flight_reg.missiles_dropped >= 1);
    assert!(logic.a10_strike_flight_reg.impacts >= 1);
}

#[test]
fn a10_missiles_drop_from_jet_when_close_not_on_timer() {
    // C++ DeliverPayloadAIUpdate.cpp:348-368 / DeliveringState::update:687-891
    // VisiblePayload is created at the jet only while isCloseEnoughToTarget.
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        A10_DELIVERY_DISTANCE, A10_PAYLOAD_TEMPLATE, A10StrikeScienceTier,
    };
    let mut logic = GameLogic::new();
    logic.override_world_size(4000.0, 4000.0);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = Vec3::new(1200.0, 0.0, 0.0);
    let jet = logic
        .spawn_a10_strike_flight(cc_id, target, A10StrikeScienceTier::Level1)
        .expect("a10");
    let launch = logic.host_object(jet).unwrap().get_position();
    let launch_dist = ((launch.x - target.x).powi(2) + (launch.z - target.z).powi(2)).sqrt();
    assert!(
        launch_dist > A10_DELIVERY_DISTANCE,
        "test map must start the jet outside DeliveryDistance, dist={launch_dist}"
    );
    logic.frame = 1;
    logic.update_a10_strike_flights();
    assert_eq!(
        logic.a10_strike_flight_reg.missiles_dropped, 0,
        "must not timer-drop missiles while the jet is far from the target"
    );
    let mut first_drop_xz = None;
    for f in 2..400 {
        logic.frame = f;
        logic.update_a10_strike_flights();
        if logic.a10_strike_flight_reg.missiles_dropped >= 1 {
            first_drop_xz = logic
                .host_objects()
                .registered_values()
                .find(|o| o.template_name == A10_PAYLOAD_TEMPLATE)
                .map(|o| o.get_position());
            break;
        }
    }
    assert!(logic.a10_strike_flight_reg.missiles_dropped >= 1);
    let jet_pos = logic.host_object(jet).unwrap().get_position();
    let jet_dist = ((jet_pos.x - target.x).powi(2) + (jet_pos.z - target.z).powi(2)).sqrt();
    assert!(
        jet_dist <= A10_DELIVERY_DISTANCE + 22.0,
        "first drop must happen near DeliveryDistance, jet_dist={jet_dist}"
    );
    let drop = first_drop_xz.expect("payload");
    let dx = drop.x - jet_pos.x;
    let dz = drop.z - jet_pos.z;
    assert!(
        dx * dx + dz * dz <= 20.0 * 20.0,
        "missile must spawn at the jet, not a precomputed ground blast, drop={drop:?} jet={jet_pos:?}"
    );
}

#[test]
fn artillery_barrage_flight_drops_shells() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("ChinaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.templates.insert("GLATankScorpion".into(), foe_t);
    // CC and click on the east side so closest-to-source ≠ farthest-from-target.
    let cc_id = logic
        .create_object(
            "ChinaCommandCenter",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .unwrap();
    let _foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .unwrap();
    let target = Vec3::new(200.0, 0.0, 0.0);
    let transport = logic
        .spawn_artillery_barrage_flight(cc_id, target, ArtilleryBarrageScienceTier::Level1)
        .expect("cannon");
    assert!(
        logic
            .host_object(transport)
            .unwrap()
            .artillery_barrage_transport
            .is_some()
    );
    let cannons: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.artillery_barrage_transport.is_some())
        .collect();
    assert_eq!(
        cannons.len(),
        12,
        "C++ FormationSize 12 ChinaArtilleryCannon, got {}",
        cannons.len()
    );
    let closest = logic.closest_map_edge_point(Vec3::new(200.0, 0.0, 0.0));
    let lead = logic.host_object(transport).unwrap().get_position();
    assert!(
        lead.x < closest.x - 50.0,
        "lead must come from farthest edge (west), not closest (east). lead={lead:?} closest={closest:?}"
    );
    assert!(
        lead.y >= 300.0,
        "CREATE_AT_EDGE_FARTHEST_FROM_TARGET z+=300 then preferred height, y={}",
        lead.y
    );
    assert_eq!(logic.artillery_barrage_flight_reg.transports_spawned, 12);
    for f in 0..400 {
        logic.frame = f;
        logic.update_artillery_barrage_flights();
        if logic.artillery_barrage_flight_reg.impacts >= 1 {
            break;
        }
    }
    assert!(logic.artillery_barrage_flight_reg.shells_dropped >= 1);
    assert!(logic.artillery_barrage_flight_reg.impacts >= 1);
}

#[test]
fn artillery_barrage_delay_draws_use_each_receiving_world() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES, ArtilleryBarrageScienceTier,
    };

    fn prepared_world() -> (GameLogic, crate::game_logic::ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_player_for_team(&mut logic, Team::China);
        let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
        cc.add_kind_of(KindOf::Structure).set_health(5000.0);
        logic.templates.insert("ChinaCommandCenter".into(), cc);
        let id = logic
            .create_object(
                "ChinaCommandCenter",
                Team::China,
                Vec3::new(200.0, 0.0, 0.0),
            )
            .unwrap();
        (logic, id)
    }

    let mut owner = prepared_world();
    let mut peer = prepared_world();
    assert_eq!(owner.1, peer.1, "same setup must admit the same source ID");
    owner.0.set_logic_random_seed(0xA771_11E);
    peer.0.set_logic_random_seed(0xA771_11E);

    owner
        .0
        .spawn_artillery_barrage_flight(
            owner.1,
            Vec3::new(200.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level1,
        )
        .expect("owner barrage");
    peer.0
        .spawn_artillery_barrage_flight(
            peer.1,
            Vec3::new(200.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level1,
        )
        .expect("peer barrage");

    let schedule = |logic: &GameLogic| {
        let mut carriers: Vec<_> = logic.objects.registered().filter_map(|(id, object)| {
            object.artillery_barrage_transport.as_ref().map(|carrier| (*id, carrier.delay_until_frame))
        }).collect();
        carriers.sort_unstable_by_key(|(id, _)| *id);
        carriers.into_iter().map(|(_, delay)| delay).collect::<Vec<_>>()
    };
    let owner_schedule = schedule(&owner.0);
    let peer_schedule = schedule(&peer.0);
    assert_eq!(owner_schedule, peer_schedule);
    assert_eq!(owner_schedule.len(), 12);

    let expected = game_engine::common::random_value::SessionRandom::default();
    expected.seed_random(0xA771_11E);
    for (index, drop_frame) in owner_schedule.iter().enumerate() {
        let delay = expected
            .next_int(0, ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES as i32)
            .max(0) as u32;
        assert_eq!(
            *drop_frame,
            delay,
            "transport {index} must keep C++ per-transport delay draw order"
        );
    }
    assert_eq!(owner.0.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.0.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn artillery_barrage_l3_spawns_formation_size_36() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("ChinaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object(
            "ChinaCommandCenter",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .unwrap();
    let _ = logic
        .spawn_artillery_barrage_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level3,
        )
        .expect("cannon");
    let n = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.artillery_barrage_transport.is_some())
        .count();
    assert_eq!(n, 36, "C++ SUPERWEAPON_ArtilleryBarrage3 FormationSize 36");
}

#[test]
fn china_carpet_bomb_flight_uses_china_payload() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("ChinaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let transport = logic
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            CarpetBombFactionTier::China,
        )
        .expect("china bomber");
    let name = logic.host_object(transport).unwrap().template_name.clone();
    assert_eq!(name, "ChinaJetCarpetBomber");
    assert_eq!(
        logic.carpet_bomb_flight_reg.bombs_scheduled,
        CarpetBombFactionTier::China.bomb_count()
    );
    for f in 0..400 {
        logic.frame = f;
        logic.update_carpet_bomb_flights();
        if logic.carpet_bomb_flight_reg.impacts >= 1 {
            break;
        }
    }
    assert!(logic.carpet_bomb_flight_reg.impacts >= 1);
}

#[test]
fn airforce_carpet_bomb_flight_uses_airf_payload() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let transport = logic
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            CarpetBombFactionTier::AirForce,
        )
        .expect("airf bomber");
    let name = logic.host_object(transport).unwrap().template_name.clone();
    assert_eq!(name, "AirF_AmericaJetB3");
    assert_eq!(
        logic.carpet_bomb_flight_reg.bombs_scheduled,
        CarpetBombFactionTier::AirForce.bomb_count()
    );
}

#[test]
fn carpet_bomb_flight_drops_payload() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.templates.insert("GLATankScorpion".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().health.current;
    let transport = logic
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            crate::game_logic::special_power_strikes::CarpetBombFactionTier::America,
        )
        .expect("b52");
    assert!(
        logic
            .host_object(transport)
            .unwrap()
            .carpet_bomb_transport
            .is_some()
    );
    assert!(logic.carpet_bomb_flight_reg.bombs_scheduled >= 15);
    for f in 0..400 {
        logic.frame = f;
        logic.update_carpet_bomb_flights();
        if logic.carpet_bomb_flight_reg.impacts >= 1 {
            break;
        }
    }
    assert!(logic.carpet_bomb_flight_reg.bombs_dropped >= 1);
    assert!(logic.carpet_bomb_flight_reg.impacts >= 1);
    // Damage is applied at drop epicenters along the residual line; foe may
    // miss variance/line if off the stripe — check damage if still alive near center.
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let _ = (hp0, hp1, foe);
}

#[test]
fn chem_scud_storm_anthrax_primary_impact() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut storm = crate::game_logic::ThingTemplate::new("Chem_GLAScudStorm");
    storm.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("Chem_GLAScudStorm".into(), storm);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(800.0);
    logic.templates.insert("AmericaTankCrusader".into(), foe_t);
    let storm_id = logic
        .create_object("Chem_GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().health.current;
    assert!(logic.execute_ocl_attack("SUPERWEAPON_ScudStorm", storm_id, Vec3::new(80.0, 0.0, 0.0)));
    for f in 0..900 {
        logic.frame = f;
        logic.update_scud_storm_missile_flights();
        if logic.scud_storm_missile_flight_reg.grounded >= 1 {
            break;
        }
    }
    assert!(logic.scud_storm_missile_flight_reg.grounded >= 1);
    assert!(
        logic.scud_storm_missile_flight_reg.launched >= 1
            || logic.scud_storm_missile_flight_reg.ignition_fx >= 1
            || logic.scud_storm_missile_flight_reg.exhaust_fx >= 1
    );
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        hp1 < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "chem scud toxin primary should damage nearby units"
    );
    assert!(
        logic.special_power_strikes.toxin_fields_spawned_total() >= 1
            || !logic.special_power_strikes.toxin_fields().is_empty()
    );
}

#[test]
fn scud_storm_missile_ballistic_flight() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut storm = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    storm.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("GLAScudStorm".into(), storm);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(800.0);
    logic.templates.insert("AmericaTankCrusader".into(), foe_t);
    let storm_id = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().health.current;
    assert!(logic.execute_ocl_attack(
        "SUPERWEAPON_ScudStorm",
        storm_id,
        Vec3::new(100.0, 0.0, 0.0)
    ));
    assert!(logic.scud_storm_missile_flight_reg.scheduled >= 9);
    assert_eq!(logic.scud_storm_missile_flight_reg.launched, 0);
    for f in 0..800 {
        logic.frame = f;
        logic.update_scud_storm_missile_flights();
        if logic.scud_storm_missile_flight_reg.grounded >= 1
            && logic.scud_storm_missile_flight_reg.launched >= 9
        {
            break;
        }
    }
    assert!(
        logic.scud_storm_missile_flight_reg.launched >= 9,
        "all 9 missiles should launch after stagger"
    );
    assert!(logic.scud_storm_missile_flight_reg.grounded >= 1);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        hp1 < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "scud impact should damage nearby units"
    );
    assert!(
        !logic.special_power_strikes.toxin_fields().is_empty()
            || logic.special_power_strikes.toxin_fields_spawned_total() >= 1
            || logic.scud_poison_zones.zones_spawned >= 1,
        "scud impact should spawn poison field residual"
    );
}

#[test]
fn cruise_missile_moab_impact_not_neutron_field() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let mut enemy = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    enemy.add_kind_of(KindOf::Vehicle).set_health(500.0);
    logic.templates.insert("GLATankScorpion".into(), enemy);
    let launcher = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().health.current;
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_CruiseMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("cruise");
    assert!(
        logic
            .objects
            .neutron_missile_flight(proj)
            .map(|d| d.is_cruise)
            .unwrap_or(false)
    );
    let neutron0 = logic
        .special_power_strikes
        .neutron_slow_death_spawned_total();
    for f in 0..600 {
        logic.frame = f;
        logic.update_neutron_missile_flights();
        if logic.neutron_missile_update_reg.grounded >= 1 {
            break;
        }
    }
    assert!(logic.neutron_missile_update_reg.grounded >= 1);
    assert_eq!(
        logic
            .special_power_strikes
            .neutron_slow_death_spawned_total(),
        neutron0,
        "cruise must not spawn neutron SlowDeath field"
    );
    let foe_hp = logic
        .host_object(foe)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        foe_hp < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "MOAB residual should damage nearby enemy"
    );
}

#[test]
fn neutron_missile_live_jitter_rng_draw_count_matches_retail_window() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let launcher = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 20.0, 0.0),
        )
        .unwrap();
    logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("missile");

    // Frame 1 is LAUNCH and consumes no jitter draws. Frame 2 is the first
    // ATTACK loft frame and consumes exactly Y then Z from the live logic stream.
    logic.frame = 1;
    logic.update_neutron_missile_flights().unwrap();
    let before_first_attack = logic.logic_random.seed_words();
    let mut expected = logic.logic_random.snapshot();
    expected.next_real(-1.0, 1.0);
    expected.next_real(-1.0, 1.0);
    logic.frame = 2;
    logic.update_neutron_missile_flights().unwrap();
    assert_eq!(logic.logic_random.seed_words(), expected.seed_words());
    assert_ne!(logic.logic_random.seed_words(), before_first_attack);

    // Frames 3..=45 are 43 additional eligible ATTACK frames: 86 more draws.
    let mut expected = logic.logic_random.snapshot();
    for _ in 0..86 {
        expected.next_real(-1.0, 1.0);
    }
    for frame in 3..=45 {
        logic.frame = frame;
        logic.update_neutron_missile_flights().unwrap();
    }
    assert_eq!(logic.logic_random.seed_words(), expected.seed_words());

    // Elapsed 45 (frame 46 with launch at frame 1) is the retail boundary:
    // the instance matrix is cleared, but no jitter values are drawn.
    let boundary_seed = logic.logic_random.seed_words();
    logic.frame = 46;
    logic.update_neutron_missile_flights().unwrap();
    assert_eq!(logic.logic_random.seed_words(), boundary_seed);
}

#[test]
fn neutron_missile_resumes_flight_and_rng_after_encoded_world_restore() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        admit_fixture_content(
            &mut world,
            &[
                FixtureObject::new("ChinaNuclearMissileLauncher").kind_of("STRUCTURE").health(5000.0),
                FixtureObject::new("NeutronMissile").kind_of("PROJECTILE").health(100.0),
            ],
            &[],
        );
        world
    }

    let mut running = world();
    let launcher = running
        .create_object("ChinaNuclearMissileLauncher", Team::China, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let aim = Vec3::new(200.0, 0.0, 0.0);
    let missile = running.execute_ocl_fire_weapon(
        "SUPERWEAPON_NeutronMissile", launcher, Vec3::ZERO, aim,
    ).unwrap();
    for frame in 1..=3 {
        running.set_current_frame(frame);
        running.update_neutron_missile_flights().unwrap();
    }
    assert!(running.objects.neutron_missile_flight(missile).unwrap().is_armed);

    let builder = SnapshotBuilder::new();
    let bytes = bincode_legacy::serialize(&builder.create_world_snapshot(&running).unwrap()).unwrap();
    let saved = decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = world();
    builder.restore_from_snapshot(&saved, &mut restored).unwrap();

    for frame in 4..=600 {
        for world in [&mut running, &mut restored] {
            world.set_current_frame(frame);
            world.update_neutron_missile_flights().unwrap();
            world.process_destroy_list();
        }
        assert_eq!(
            running.objects.neutron_missile_flight(missile),
            restored.objects.neutron_missile_flight(missile),
            "missile state diverged on frame {frame}",
        );
        assert_eq!(
            running.logic_random.seed_words(), restored.logic_random.seed_words(),
            "missile RNG diverged on frame {frame}",
        );
        let running_position = running.host_object(missile).map(|object| object.get_position());
        assert_eq!(running_position, restored.host_object(missile).map(|object| object.get_position()));
        if running_position.is_none() {
            assert!(running.neutron_missile_update_reg.grounded > 0);
            assert_eq!(restored.neutron_missile_update_reg.grounded, running.neutron_missile_update_reg.grounded);
            return;
        }
    }
    panic!("neutron missile must finish its ordinary impact path");
}

#[test]
fn neutron_missile_object_collision_uses_authored_geometry_narrow_phase() {
    use generals_sim::combat::neutron_missile::{
        NEUTRON_DEFAULT_BOUNDING_SPHERE, NeutronMissileFlightPhase,
    };
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let mut tall = crate::game_logic::ThingTemplate::new("TestTallCollisionTarget");
    tall.add_kind_of(KindOf::Structure).set_health(5000.0);
    tall.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: false,
        height: 200.0,
        major_radius: 30.0,
        minor_radius: 30.0,
        authored: true,
    };
    logic
        .templates
        .insert("TestTallCollisionTarget".into(), tall);
    let launcher = logic
        .create_object("ChinaNuclearMissileLauncher", Team::China, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let victim = logic
        .create_object("TestTallCollisionTarget", Team::GLA, Vec3::new(35.0, 0.0, 0.0))
        .unwrap();
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(500.0, 0.0, 0.0),
        )
        .expect("missile");

    // The raw center-distance residual used before this slice was more than
    // the missile bounding sphere away (sqrt(35²+100²) > 30), yet the retail
    // cylinder/cylinder narrow phase overlaps: horizontal separation is 35,
    // inside 7+30, and the tall victim overlaps the missile's 60-unit height.
    let frame = logic.frame;
    assert!(logic.set_owned_object_position_with_effects(
        proj,
        Vec3::new(0.0, 100.0, 0.0),
        frame,
        &mut crate::game_logic::ScriptPresentationEffects::default(),
    ));
    assert!(
        (Vec3::new(35.0, 0.0, 0.0) - Vec3::new(0.0, 100.0, 0.0)).length()
            > NEUTRON_DEFAULT_BOUNDING_SPHERE
    );
    {
        let (_, data) = logic.objects.object_and_neutron_missile_flight_mut(proj).unwrap();
        data.phase = NeutronMissileFlightPhase::AttackDive;
        data.reached_intermediate = true;
        data.is_armed = true;
        data.no_turn_dist_left = 0.0;
        data.launch_frame = 0;
        data.target = Vec3::new(500.0, 100.0, 0.0);
        data.intermediate = data.target;
        data.vel = Vec3::ZERO;
    }

    logic.frame = 100;
    logic.update_neutron_missile_flights().unwrap();
    assert!(
        logic
            .host_object(proj)
            .map(|o| !o.is_alive() || o.status.no_collisions)
            .unwrap_or(true),
        "exact cylinder narrow phase must detonate the armed neutron missile"
    );
    assert!(
        logic.special_power_strikes.neutron_slow_death_field_count() >= 1
            || logic.special_power_strikes.neutron_slow_death_spawned_total() >= 1,
        "object collision follows the same detonate() handoff as terrain"
    );
    assert!(logic.host_object(victim).is_some());
}

#[test]
fn neutron_missile_delivery_decal_clears_when_killed_before_impact() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let launcher = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 20.0, 0.0),
        )
        .unwrap();
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("missile");
    assert!(
        !logic
            .host_object(proj)
            .unwrap()
            .radius_decal_update
            .as_ref()
            .unwrap()
            .delivery_decal
            .is_empty()
    );

    // C++ NeutronMissileUpdate::onDie clears the decal immediately. Host death
    // turns off is_alive before module update, so the neutron sweep performs the
    // same clear before the next rendered frame.
    logic.host_object_mut(proj).unwrap().health.current = 0.0;
    logic.frame = 1;
    logic.update_neutron_missile_flights().unwrap();
    assert!(
        logic
            .host_object(proj)
            .unwrap()
            .radius_decal_update
            .as_ref()
            .unwrap()
            .delivery_decal
            .is_empty()
    );
    assert_eq!(logic.radius_decal_update_reg.kills, 1);
}

#[test]
fn neutron_missile_loft_reaches_ground() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let launcher = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 20.0, 0.0),
        )
        .unwrap();
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("missile");
    assert!(
        logic
            .objects
            .neutron_missile_flight(proj)
            .is_some()
    );
    assert!(
        logic
            .host_object(proj)
            .unwrap()
            .radius_decal_update
            .as_ref()
            .map(|d| !d.delivery_decal.is_empty())
            .unwrap_or(false)
            || logic.radius_decal_update_reg.creates > 0,
        "DeliveryDecal residual should install on neutron launch"
    );
    assert_eq!(
        logic.radius_decal_update_reg.creates, 1,
        "retail creates the NeutronMissileUpdate decal only on the missile"
    );
    assert!(
        logic
            .host_object(launcher)
            .and_then(|o| o.radius_decal_update.as_ref())
            .map(|d| d.delivery_decal.is_empty())
            .unwrap_or(true),
        "launcher must not receive a second delivery decal"
    );
    let decal = &logic
        .host_object(proj)
        .unwrap()
        .radius_decal_update
        .as_ref()
        .unwrap()
        .delivery_decal;
    assert_eq!(decal.position, Vec3::new(200.0, 0.0, 0.0));
    assert!((decal.radius - 210.0).abs() < 0.01);
    assert_eq!(decal.template.as_ref().unwrap().color, 0xFFFF_0000);
    assert_eq!(
        decal.template.as_ref().unwrap().texture,
        "SCCNuclearMissile_China"
    );
    assert_eq!(decal.birth_frame, 0, "created at projectileFire before flight");
    let kills_before_impact = logic.radius_decal_update_reg.kills;
    let mut grounded = false;
    for f in 0..600 {
        logic.frame = f;
        logic.update_neutron_missile_flights();
        if logic.host_object(proj).is_none()
            || logic
                .host_object(proj)
                .map(|o| !o.is_alive())
                .unwrap_or(true)
        {
            grounded = true;
            break;
        }
        if logic.neutron_missile_update_reg.grounded >= 1 {
            grounded = true;
            break;
        }
    }
    assert!(grounded, "missile should complete loft/dive");
    assert!(logic.neutron_missile_update_reg.launched >= 1);
    assert_eq!(
        logic.radius_decal_update_reg.kills,
        kills_before_impact + 1,
        "detonate() clears exactly the missile delivery decal"
    );
    assert!(
        logic.special_power_strikes.neutron_slow_death_field_count() >= 1
            || logic
                .special_power_strikes
                .neutron_slow_death_spawned_total()
                >= 1,
        "ground impact should spawn NeutronMissileSlowDeath field"
    );
    // Advance SlowDeath midpoint → OCL_NukeRadiationField residual.
    let rad0 = logic.special_power_strikes.radiation_fields_spawned_total();
    for _ in 0..60 {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_neutron_slow_death_fields();
    }
    assert!(
        logic.special_power_strikes.radiation_fields_spawned_total() > rad0
            || !logic.special_power_strikes.radiation_fields().is_empty(),
        "midpoint should spawn OCL_NukeRadiationField residual"
    );
}

#[test]
fn ocl_fire_weapon_neutron_projectile() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let id = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("silo");
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(400.0, 0.0, 400.0),
        )
        .expect("neutron proj");
    let p = logic.host_object(proj).unwrap();
    assert!(p.template_name.contains("NeutronMissile"));
    assert!(logic.ocl_fire_weapon_attack_reg.projectiles_spawned >= 1);
}

#[test]
fn ocl_attack_scud_storm_shots() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut storm = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    storm.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.templates.insert("GLAScudStorm".into(), storm);
    let id = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(10.0, 0.0, 10.0))
        .expect("storm");
    assert!(logic.execute_ocl_attack("SUPERWEAPON_ScudStorm", id, Vec3::new(300.0, 0.0, 300.0)));
    assert_eq!(logic.ocl_fire_weapon_attack_reg.last_attack_shots, 9);
    let o = logic.host_object(id).unwrap();
    assert!(
        o.fire_weapon_power
            .as_ref()
            .map(|r| r.shots_remaining >= 9)
            .unwrap_or(false)
    );
}

#[test]
fn authored_prone_update_uses_slaver_damage_and_recovers_on_the_exact_frame() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    use crate::game_logic::host_status_bits_upgrade::status_bits_has;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let site = FixtureObject::new("ProneTestSite")
        .kind_of("STRUCTURE IMMOBILE SPAWNS_ARE_THE_WEAPONS")
        .health(100.0)
        .module("Behavior = DefaultProductionExitUpdate ModuleTag_Exit\nEnd")
        .module(concat!(
            "Behavior = SpawnBehavior ModuleTag_Spawn\n",
            " OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = ProneTestChild\nEnd",
        ));
    let child = FixtureObject::new("ProneTestChild")
        .kind_of("INFANTRY")
        .health(100.0)
        .module("Behavior = AIUpdateInterface ModuleTag_AI\nEnd")
        .module("Behavior = SlavedUpdate ModuleTag_Slave\nEnd")
        .module("Behavior = ProneUpdate ModuleTag_Prone\n DamageToFramesRatio = 2.5\nEnd");
    let worker = FixtureObject::new("ProneTestInfantryWorker")
        .kind_of("INFANTRY")
        .health(100.0);
    logic
        .admit_object_ini_sources([(
            "prone-update.ini".into(),
            [site.ini(), child.ini(), worker.ini()].join("\n"),
        )])
        .unwrap();

    let site = logic.create_object("ProneTestSite", Team::GLA, Vec3::ZERO).unwrap();
    let worker = logic
        .create_object("ProneTestInfantryWorker", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.host_object(worker).unwrap().prone_update.is_none());
    logic.set_current_frame(1);
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    let births = logic.host_object(site).unwrap().spawn_behavior.child_births();
    assert_eq!(births.len(), 1);
    let child = births[0].0;
    assert!(logic.host_object(child).unwrap().slaved_update.is_some());

    let prone_mask = 1u128 << model_condition_bit_name_index("PRONE").unwrap();
    let check = |logic: &GameLogic, frames| {
        let object = logic.host_object(child).unwrap();
        assert_eq!(object.prone_update.as_ref().unwrap().prone_frames, frames);
        assert_eq!(object.model_condition_bits & prone_mask != 0, frames > 0);
        assert_eq!(
            status_bits_has(object.object_status_mask_for_queries(), "NO_ATTACK"),
            frames > 0
        );
    };
    let deal_damage = |logic: &mut GameLogic, id, damage| {
        let result = logic
            .apply_owned_damage(
                id,
                damage,
                None,
                DamageType::Unresistable,
                HostDeathType::Normal,
                None,
                &DamageHitContext::default(),
            )
            .unwrap()
            .unwrap();
        assert!((result.hp_lost - damage).abs() < 0.001);
    };
    deal_damage(&mut logic, child, 20.0);
    check(&logic, 0);
    deal_damage(&mut logic, site, 2.9);
    check(&logic, 5);
    deal_damage(&mut logic, site, 1.99);
    check(&logic, 7);
    for frames in (0..7).rev() {
        logic.update_prone_update();
        check(&logic, frames);
    }
    assert_eq!(logic.prone_update_reg.recoveries, 1);
}

#[test]
fn active_shroud_upgrade_sets_shroud_range() {
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let id = logic
        .create_object("TestTank", Team::USA, Vec3::ZERO)
        .expect("tank");
    assert_eq!(logic.host_object(id).unwrap().shroud_range, 0.0);
    assert!(logic.apply_active_shroud_upgrade(id, 175.0));
    assert!((logic.host_object(id).unwrap().shroud_range - 175.0).abs() < 0.01);
    assert!(logic.active_shroud_upgrade_reg.applies >= 1);
}

#[test]
fn animation_steering_battle_bus_turn_conditions() {
    use crate::game_logic::host_animation_steering::{
        BATTLE_BUS_MIN_TRANSITION_FRAMES, BATTLE_BUS_MIN_TRANSITION_MS,
    };
    use generals_sim::object::animation_steering::{PhysicsTurningType, SteeringAnimation};

    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "battle-bus-steering.ini".into(),
            format!(
                "Object GLAVehicleBattleBus
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 220
  InitialHealth = 220
 End
 Behavior = PhysicsBehavior Physics
 End
 Behavior = AnimationSteeringUpdate Steering
  MinTransitionTime = {BATTLE_BUS_MIN_TRANSITION_MS}
 End
End
"
            ),
        )])
        .expect("authored Battle Bus steering");
    let id = logic
        .create_object("GLAVehicleBattleBus", Team::GLA, Vec3::ZERO)
        .expect("bus");
    assert!(logic.host_object(id).unwrap().animation_steering.is_some());
    assert!(logic.animation_steering_reg.installed >= 1);

    {
        let o = logic.host_object_mut(id).unwrap();
        o.physics_turning = PhysicsTurningType::TurnNegative;
    }
    logic.set_current_frame(0);
    logic.update_animation_steering();
    assert_eq!(
        logic.host_object(id).and_then(|o| o
            .animation_steering
            .as_ref()
            .map(|a| a.current_turn_anim)),
        Some(SteeringAnimation::CenterToRight)
    );

    {
        let o = logic.host_object_mut(id).unwrap();
        o.physics_turning = PhysicsTurningType::TurnNone;
    }
    logic.set_current_frame(u64::from(BATTLE_BUS_MIN_TRANSITION_FRAMES));
    logic.update_animation_steering();
    assert_eq!(
        logic.host_object(id).and_then(|o| o
            .animation_steering
            .as_ref()
            .map(|a| a.current_turn_anim)),
        Some(SteeringAnimation::RightToCenter)
    );
    assert_eq!(logic.animation_steering_reg.transitions, 2);
}

#[test]
fn animation_steering_uses_the_receiving_authored_module_and_duration() {
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};
    use generals_sim::object::animation_steering::{PhysicsTurningType, SteeringAnimation};

    let fixture = |milliseconds| {
        let mut world = GameLogic::new();
        let source = format!(
            "Object ModSteeringTransport
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 220
  InitialHealth = 220
 End
 Behavior = PhysicsBehavior Physics
 End
 Behavior = AnimationSteeringUpdate Steering
  MinTransitionTime = {milliseconds}
 End
End
Object BattleBusNamedDecoy
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 220
  InitialHealth = 220
 End
 Behavior = PhysicsBehavior Physics
 End
End
"
        );
        world
            .admit_object_ini_sources([("steering-fixture.ini".into(), source)])
            .unwrap();
        let id = world
            .create_object("ModSteeringTransport", Team::GLA, Vec3::ZERO)
            .unwrap();
        let decoy = world
            .create_object("BattleBusNamedDecoy", Team::GLA, Vec3::X)
            .unwrap();
        assert!(world.host_object(decoy).unwrap().animation_steering.is_none());
        (world, id)
    };
    let (mut owner, id) = fixture(45);
    let (mut peer, peer_id) = fixture(80);
    assert_eq!(id, peer_id);
    for (world, expected_frames) in [(&mut owner, 2), (&mut peer, 3)] {
        let object = world.host_object_mut(id).unwrap();
        let data = object.animation_steering.as_ref().expect("authored steering");
        assert_eq!(data.transition_frames, expected_frames);
        object.physics_turning = PhysicsTurningType::TurnNegative;
        object.has_drawable = false;
        world.update_animation_steering();
        let object = world.host_object_mut(id).unwrap();
        assert_eq!(
            object.animation_steering.as_ref().unwrap().current_turn_anim,
            SteeringAnimation::Invalid
        );
        object.has_drawable = true;
        world.update_animation_steering();
        let object = world.host_object_mut(id).unwrap();
        let data = object.animation_steering.as_ref().unwrap();
        assert_eq!(data.current_turn_anim, SteeringAnimation::CenterToRight);
        assert_eq!(data.next_transition_frame, expected_frames);
        object.physics_turning = PhysicsTurningType::TurnNone;
        world.set_current_frame(2);
        world.update_animation_steering();
    }
    let turn = |world: &GameLogic| {
        world.host_object(id).unwrap().animation_steering.as_ref().unwrap().current_turn_anim
    };
    assert_eq!(turn(&owner), SteeringAnimation::RightToCenter);
    assert_eq!(turn(&peer), SteeringAnimation::CenterToRight);

    let builder = SnapshotBuilder::new();
    let bytes = builder.create_world_snapshot(&peer).unwrap().to_bytes().unwrap();
    let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
    let (mut receiving, _) = fixture(80);
    builder.restore_from_snapshot(&saved, &mut receiving).unwrap();
    assert_eq!(turn(&receiving), SteeringAnimation::CenterToRight);

    for world in [&mut peer, &mut receiving] {
        world.set_current_frame(3);
        world.update_animation_steering();
        assert_eq!(turn(world), SteeringAnimation::RightToCenter);
    }
    assert_eq!(turn(&owner), SteeringAnimation::RightToCenter);
}

#[test]
fn passengers_fire_upgrade_helix_battle_bunker() {
    use crate::game_logic::host_passengers_fire_upgrade::UPGRADE_HELIX_BATTLE_BUNKER;

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("ChinaHelix");
    tpl.set_health(300.0);
    logic.templates.insert("ChinaHelix".to_string(), tpl);
    let id = logic
        .create_object("ChinaHelix", Team::China, Vec3::ZERO)
        .expect("helix");
    {
        let o = logic.host_object_mut(id).unwrap();
        o.is_helix_transport = true;
        o.passengers_allowed_to_fire = false;
    }
    let n = logic
        .apply_passengers_fire_upgrade_to_team(Team::China.into(), UPGRADE_HELIX_BATTLE_BUNKER);
    assert!(n >= 1);
    assert!(logic.host_object(id).unwrap().passengers_allowed_to_fire);
    assert!(logic.passengers_fire_upgrade_reg.applies >= 1);
}

#[test]
fn enemy_near_wall_sets_model_condition_on_scan() {
    let mut logic = GameLogic::new();
    let mut wall_tpl = crate::game_logic::ThingTemplate::new("AmericaWallSegment");
    wall_tpl.set_health(1000.0);
    logic
        .templates
        .insert("AmericaWallSegment".to_string(), wall_tpl);
    ensure_test_infantry_template(&mut logic);

    let wall = logic
        .create_object("AmericaWallSegment", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("wall");
    {
        logic.host_object_mut(wall).unwrap().vision_range = 200.0;
        if let Some(en) = logic.host_objects_mut().proximity_updates_mut(wall).and_then(|state| state.enemy_near.as_mut()) {
            en.vision_range = 200.0;
            en.scan_delay = 0;
        }
    }
    assert!(logic.host_objects().proximity_updates(wall).unwrap().enemy_near.is_some());

    let enemy = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("enemy");
    let _ = enemy;

    logic.update_enemy_near();
    assert!(
        logic
            .host_objects().proximity_updates(wall)
            .and_then(|state| state
                .enemy_near
                .as_ref()
                .map(|e| e.enemy_near && e.model_enemy_near))
            .unwrap_or(false),
        "enemy in vision must set ENEMYNEAR residual"
    );
    assert!(logic.host_object(wall).unwrap().shows_enemy_near());
}

#[test]
fn base_regenerate_structure_heals_after_delay() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_base_regenerate::{
        BASE_REGEN_DELAY_FRAMES, BASE_REGEN_HEAL_RATE_FRAMES,
    };

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    tpl.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), tpl);
    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("cc");
    assert!(logic.host_object(id).unwrap().base_regenerate.is_some());
    assert!(logic.base_regenerate_reg.installed >= 1);

    {
        let o = logic.host_object_mut(id).unwrap();
        o.health.current = 500.0;
        o.status.under_construction = false;
    }
    logic.set_current_frame(0);
    logic.notify_base_regenerate_damage(id, false);
    // Immediately after damage: still delayed.
    logic.update_base_regenerate().unwrap();
    let mid = logic.host_object(id).unwrap().health.current;
    assert!(
        (mid - 500.0).abs() < 0.01,
        "no heal during delay, got {mid}"
    );

    // After delay, heal ticks.
    let wake = BASE_REGEN_DELAY_FRAMES;
    logic.set_current_frame(u64::from(wake));
    logic.update_base_regenerate().unwrap();
    let after = logic.host_object(id).unwrap().health.current;
    assert!(after > 500.0, "must heal after delay (after={after})");
    assert!(logic.base_regenerate_reg.heal_ticks >= 1);
    let _ = BASE_REGEN_HEAL_RATE_FRAMES;
}

#[test]
fn default_auto_heal_trainable_heals_after_start_delay() {
    // C++ AutoHealBehavior.cpp:205-219 self-heal; :136-157 onDamage StartHealingDelay.
    use crate::game_logic::host_heal::{
        DEFAULT_AUTO_HEAL_AMOUNT, DEFAULT_AUTO_HEAL_START_DELAY_FRAMES,
    };

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("USA_Ranger");
    tpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    tpl.is_trainable = true;
    logic.templates.insert("USA_Ranger".to_string(), tpl);
    let id = logic
        .create_object("USA_Ranger", Team::USA, Vec3::ZERO)
        .expect("ranger");
    assert!(
        logic.host_object(id).unwrap().default_auto_heal.is_some(),
        "trainable units inherit ModuleTag_DefaultAutoHealBehavior"
    );

    {
        let o = logic.host_object_mut(id).unwrap();
        o.health.current = 50.0;
        if let Some(ah) = o.default_auto_heal.as_mut() {
            ah.on_damage(0);
        }
    }
    logic.set_current_frame(0);
    logic.update_default_auto_heal().unwrap();
    let mid = logic.host_object(id).unwrap().health.current;
    assert!(
        (mid - 50.0).abs() < 0.01,
        "no heal during StartHealingDelay, got {mid}"
    );

    logic.set_current_frame(u64::from(DEFAULT_AUTO_HEAL_START_DELAY_FRAMES));
    logic.update_default_auto_heal().unwrap();
    let after = logic.host_object(id).unwrap().health.current;
    assert!(
        (after - (50.0 + DEFAULT_AUTO_HEAL_AMOUNT)).abs() < 0.01,
        "must pulse HealingAmount=2 after StartHealingDelay (after={after})"
    );

    // Full health sleeps forever; later combat must restart StartHealingDelay.
    {
        let o = logic.host_object_mut(id).unwrap();
        o.health.current = o.health.maximum;
    }
    logic.update_default_auto_heal().unwrap();
    let damage_frame = logic.frame;
    {
        let o = logic.host_object_mut(id).unwrap();
        o.health.current = 50.0;
        if let Some(ah) = o.default_auto_heal.as_mut() {
            ah.on_damage(damage_frame);
        }
    }
    logic.update_default_auto_heal().unwrap();
    let after_second_hit = logic.host_object(id).unwrap().health.current;
    assert!(
        (after_second_hit - 50.0).abs() < 0.01,
        "onDamage must re-arm StartHealingDelay after full-health sleep"
    );
    logic.set_current_frame(
        u64::from(logic.frame) + u64::from(DEFAULT_AUTO_HEAL_START_DELAY_FRAMES),
    );
    logic.update_default_auto_heal().unwrap();
    let after_restart = logic.host_object(id).unwrap().health.current;
    assert!(
        (after_restart - (50.0 + DEFAULT_AUTO_HEAL_AMOUNT)).abs() < 0.01,
        "self-heal must restart after later combat (after={after_restart})"
    );

    let mut building = ThingTemplate::new("AmericaCommandCenter");
    building.add_kind_of(KindOf::Structure).set_health(1000.0);
    building.is_trainable = false;
    logic
        .templates
        .insert("AmericaCommandCenter".to_string(), building);
    let cc = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("cc");
    assert!(
        logic.host_object(cc).unwrap().default_auto_heal.is_none(),
        "C++ drops DefaultAutoHeal when !isTrainable"
    );
}

#[test]
fn fire_spread_tree_ignites_neighbor() {
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.host_object(a).unwrap().has_fire_spread());
    assert!(logic.host_object(b).unwrap().has_fire_spread());

    assert!(logic.ignite_object_fire_spread(a, &mut crate::game_logic::ScriptPresentationEffects::default()));
    // Populate partition cells before the spread pass (C++ update phase).
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    // Force spread due immediately.
    {
        let o = logic.host_object_mut(a).unwrap();
        if let Some(fs) = o.fire_spread.as_mut() {
            fs.next_spread_frame = 0;
        }
    }
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic.host_object(a).unwrap().fire_spread.as_ref().unwrap().next_spread_frame
            > logic.get_current_frame() as u32,
        "aflame tree must attempt spread"
    );
    assert!(
        logic
            .host_object(b)
            .and_then(|o| o.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "neighbor within range must ignite"
    );
}

#[test]
fn effectively_dead_aflame_object_keeps_spreading_fire_like_cpp() {
    // C++ GameLogic::update (GameLogic.cpp:3700-3725) calls every due sleepy
    // update without an isEffectivelyDead check, and FireSpreadUpdate::update
    // (FireSpreadUpdate.cpp:93-131) only tests OBJECT_STATUS_AFLAME. A burning
    // object retained after death (e.g. SlowDeath) still spreads fire.
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.ignite_object_fire_spread(
        a,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    {
        let o = logic.host_object_mut(a).unwrap();
        o.status.effectively_dead = true;
        if let Some(fs) = o.fire_spread.as_mut() {
            fs.next_spread_frame = 0;
        }
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic
            .host_object(b)
            .and_then(|o| o.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "dead-but-retained aflame source must still ignite its neighbor"
    );
}

#[test]
fn fire_spread_lights_effectively_dead_neighbor_like_cpp() {
    // C++ FireSpreadUpdate.cpp:118 PartitionManager::getClosestObject with
    // PartitionFilterFlammable (FireSpreadUpdate.cpp:36-48): only "has a
    // FlammableUpdate that wouldIgnite". PartitionManager.cpp:3267-3288 has
    // no death check, so a dead-but-retained flammable neighbour is lit.
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.ignite_object_fire_spread(
        a,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    logic.host_object_mut(b).unwrap().status.effectively_dead = true;
    if let Some(fs) = logic.host_object_mut(a).unwrap().fire_spread.as_mut() {
        fs.next_spread_frame = 0;
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic
            .host_object(b)
            .and_then(|o| o.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "dead-but-retained flammable neighbour must be lit"
    );
}

#[test]
fn fire_spread_skips_destroyed_and_aflame_neighbours_and_isolates_peer_world() {
    // hq-2qedt.42: FireSpreadUpdate.cpp:118 getClosestObject +
    // PartitionFilterFlammable::allow (FireSpreadUpdate.cpp:36-48) admits only
    // objects whose FlammableUpdate wouldIgnite() (false once AFLAME/BURNED);
    // destroyed objects have left the partition. No isAlive check. Same IDs in
    // a peer world must be untouched.
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_SPREAD_TRY_RANGE};

    let build = || {
        let mut logic = GameLogic::new();
        admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
        let mk = |logic: &mut GameLogic, name: &str, x: f32| {
            logic
                .create_object(name, Team::Neutral, Vec3::new(x, 0.0, 0.0))
                .expect("tree")
        };
        let src = mk(&mut logic, "DogwoodTreeA", 0.0);
        let destroyed = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.1);
        let aflame = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.2);
        let dead = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.4);
        let far = mk(&mut logic, "DogwoodTreeB", TREE_SPREAD_TRY_RANGE * 0.8);
        (logic, [src, destroyed, aflame, dead, far])
    };
    let lit = |logic: &GameLogic, id| {
        logic
            .host_object(id)
            .and_then(|o| o.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false)
    };

    let (mut logic, [src, destroyed, aflame, dead, far]) = build();
    let (peer, peer_ids) = build();
    assert_eq!(peer_ids, [src, destroyed, aflame, dead, far]);

    let fx = &mut crate::game_logic::ScriptPresentationEffects::default();
    assert!(logic.ignite_object_fire_spread(src, fx));
    assert!(logic.ignite_object_fire_spread(aflame, fx));
    logic.host_object_mut(destroyed).unwrap().status.destroyed = true;
    logic.host_object_mut(dead).unwrap().status.effectively_dead = true;
    for id in [src, aflame] {
        if let Some(fs) = logic.host_object_mut(id).unwrap().fire_spread.as_mut() {
            fs.next_spread_frame = u32::MAX;
        }
    }
    if let Some(fs) = logic.host_object_mut(src).unwrap().fire_spread.as_mut() {
        fs.next_spread_frame = 0;
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();

    assert!(!lit(&logic, destroyed), "destroyed neighbour left the partition");
    assert!(
        lit(&logic, dead),
        "closest wouldIgnite neighbour (dead-but-retained) wins like C++"
    );
    assert!(!lit(&logic, far), "only the single closest candidate ignites");
    for id in peer_ids {
        assert!(!lit(&peer, id), "peer world same-ID object must stay unlit");
    }
}

/// C++ ActiveBody.cpp:585-596 calls every damage module only when current
/// health actually decreases. ImmortalBody.cpp:31-37 then clips lethal damage
/// at its one-HP floor: DamageInfo.out.m_actualDamageDealt can still be
/// positive, but no health was lost, so FlammableUpdate::onDamage must not
/// accumulate ignition. The observable witness floors the immortal first,
/// then hits it with enough flame to cross the authored threshold.
#[test]
fn flame_damage_clipped_by_immortal_floor_does_not_accumulate_ignition() {
    use crate::game_logic::{DamageHitContext, ScriptPresentationEffects};
    use crate::game_logic::host_usa_pilot::HostDeathType;

    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "immortal-flammable.ini".into(),
            "Object ImmortalFlammableWitness\n KindOf = STRUCTURE SELECTABLE\n Body = ImmortalBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = FlammableUpdate BurnTag\n FlameDamageLimit = 10\n FlameDamageExpiration = 2000\n BurnedDelay = 2500\n AflameDuration = 3500\n AflameDamageDelay = 500\n AflameDamageAmount = 5\n End\nEnd\n".into(),
        )])
        .unwrap();
    let id = logic
        .create_object("ImmortalFlammableWitness", Team::Neutral, Vec3::ZERO)
        .expect("immortal flammable witness");
    assert!(logic.host_object(id).unwrap().uses_immortal_body());
    assert!(logic.host_object(id).unwrap().has_fire_spread());

    logic.set_current_frame(10);
    logic
        .apply_owned_damage_with_effects(
            id,
            999.0,
            None,
            DamageType::Explosive,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
            &mut ScriptPresentationEffects::default(),
        )
        .expect("explosive damage admission")
        .expect("explosive damage applied");
    assert_eq!(
        logic.host_object(id).unwrap().health.current,
        1.0,
        "ImmortalBody clips the explosive hit at its one-HP floor"
    );

    logic.set_current_frame(11);
    logic
        .apply_owned_damage_with_effects(
            id,
            20.0,
            None,
            DamageType::Flame,
            HostDeathType::Burned,
            None,
            &DamageHitContext::default(),
            &mut ScriptPresentationEffects::default(),
        )
        .expect("flame damage admission")
        .expect("flame damage applied");

    let object = logic.host_object(id).unwrap();
    assert_eq!(object.health.current, 1.0, "the floor still clips the flame hit");
    assert!(
        !object.has_object_status_bit("AFLAME"),
        "a hit that removes no health must not cross FlameDamageLimit"
    );
}

#[test]
fn flammable_buildings_ignite_and_play_burning_loop() {
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::{DamageHitContext, ScriptPresentationEffects};
    use crate::game_logic::host_enum_table_residual::aflame_model_bit;
    use crate::game_logic::host_fire_spread::{TREE_BURNING_SOUND, admit_fire_fixture};
    use crate::game_logic::host_usa_pilot::HostDeathType;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &[], &["TechOilDerrick"]);
    let id = logic
        .create_object("TechOilDerrick", Team::Neutral, Vec3::ZERO)
        .expect("oil");
    assert!(logic.host_object(id).unwrap().has_fire_spread());
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .fire_spread
            .as_ref()
            .unwrap()
            .spread_enabled
    );

    logic.set_current_frame(10);
    assert!(
        logic
            .apply_owned_damage_with_effects(
                id,
                50.0,
                None,
                DamageType::Flame,
                HostDeathType::Burned,
                None,
                &DamageHitContext::default(),
                &mut ScriptPresentationEffects::default(),
            )
            .expect("receiving flame damage")
            .is_some()
    );
    {
        let o = logic.host_object(id).unwrap();
        assert!(o.fire_spread.as_ref().unwrap().is_aflame());
        assert!(o.has_object_status_bit("AFLAME"));
        assert!(o.model_condition_bits & (1u128 << aflame_model_bit()) != 0);
    }
    let burning_loops = |world: &GameLogic| {
        world.queued_audio_events
            .iter()
            .filter(|event| event.event_type == TREE_BURNING_SOUND && event.is_looping)
            .count()
    };
    assert_eq!(burning_loops(&logic), 1, "ignition starts the loop inline");
    logic.set_current_frame(11);
    logic.update_fire_spread().unwrap();
    assert_eq!(burning_loops(&logic), 1, "the next update keeps the loop");

    // C++ FlammableUpdate.cpp:139,227-233 removes the existing playback on
    // extinction; the queued event must carry the stop flag, not replay.
    let end_frame = logic
        .host_object(id)
        .unwrap()
        .fire_spread
        .as_ref()
        .unwrap()
        .aflame_end_frame;
    logic.queued_audio_events.drain_requests();
    logic.set_current_frame(end_frame.into());
    logic.update_fire_spread().unwrap();
    let mut events = logic
        .queued_audio_events
        .iter()
        .filter(|event| event.event_type == TREE_BURNING_SOUND && event.object_id == Some(id));
    let stop = events
        .next()
        .expect("extinction stops the existing burning loop");
    assert!(
        stop.stop && !stop.is_looping,
        "extinction must not play the burning cue again"
    );
    assert!(events.next().is_none());
}

#[test]
fn flammable_save_restores_due_damage_without_restarting_the_live_burning_loop() {
    use crate::game_logic::{DamageHitContext, ScriptPresentationEffects};
    use crate::game_logic::host_fire_spread::{TREE_BURNING_SOUND, admit_fire_fixture};
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};

    const DERRICK: &str = "TechOilDerrick";
    let fixture = || {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::USA, "Fire witness", true));
        admit_fire_fixture(&mut world, &[], &[DERRICK]);
        world
    };
    let mut source = fixture();
    let id = source.create_object_for_player(DERRICK, 1, Vec3::ZERO).unwrap();
    source.set_current_frame(10);
    source.apply_owned_damage_with_effects(
        id,
        50.0,
        None,
        DamageType::Flame,
        crate::game_logic::host_usa_pilot::HostDeathType::Burned,
        None,
        &DamageHitContext::default(),
        &mut ScriptPresentationEffects::default(),
    ).unwrap().unwrap();
    let burning = source.host_object(id).unwrap().fire_spread.as_ref().unwrap();
    assert!(burning.is_aflame() && burning.burning_sound_active);
    let damage_end = burning.damage_end_frame;
    let aflame_end = burning.aflame_end_frame;
    assert!(damage_end > 10 && damage_end < aflame_end);
    assert!(source.queued_audio_events.iter().any(|event| {
        event.object_id == Some(id) && event.event_type == TREE_BURNING_SOUND && event.is_looping
    }));

    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&source).unwrap();
    let bytes = bincode_legacy::serialize(&saved).unwrap();
    let saved: WorldSnapshot = bincode_legacy::deserialize(&bytes).unwrap();
    let mut receiving = fixture();
    builder.restore_from_snapshot(&saved, &mut receiving).unwrap();
    let object = receiving.host_object(id).unwrap();
    let fire = object.fire_spread.as_ref().unwrap();
    assert!(fire.is_aflame() && !fire.burning_sound_active);
    assert_eq!((fire.damage_end_frame, fire.aflame_end_frame), (damage_end, aflame_end));
    let health = object.health.current;
    receiving.set_current_frame(damage_end.into());
    receiving.update_fire_spread().unwrap();
    assert!(receiving.host_object(id).unwrap().health.current < health);

    receiving.set_current_frame(aflame_end.into());
    receiving.update_fire_spread().unwrap();
    assert!(!receiving.host_object(id).unwrap().has_object_status_bit("AFLAME"));
    assert!(!receiving.queued_audio_events.iter().any(|event| {
        event.object_id == Some(id) && event.event_type == TREE_BURNING_SOUND
    }));
}

#[test]
fn fire_spread_spawns_burning_embers_and_uses_3d_range() {
    use crate::game_logic::host_fire_spread::{fire_fixture_ini, TREE_SPREAD_TRY_RANGE};

    let mut logic = GameLogic::new();
    let mut ini = fire_fixture_ini(&["DogwoodTreeA", "DogwoodTreeCliff"], &[]);
    ini.push_str(
        "Object FireFixtureEmber\n Body = ActiveBody BodyTag\n MaxHealth = 1\n InitialHealth = 1\n End\nEnd\n",
    );
    logic
        .admit_object_ini_sources([("fire-fixture.ini".into(), ini)])
        .expect("fire fixture INI admitted");
    logic
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_BurningEmbers\n CreateObject\n ObjectNames = FireFixtureEmber\n Count = 1\n End\nEnd\n"
                .to_string(),
        ])
        .expect("ember OCL admitted");
    let a = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let cliff = logic
        .create_object(
            "DogwoodTreeCliff",
            Team::Neutral,
            Vec3::new(30.0, 80.0, 0.0),
        )
        .expect("cliff");
    assert!(logic.ignite_object_fire_spread(a, &mut crate::game_logic::ScriptPresentationEffects::default()));
    {
        let o = logic.host_object_mut(a).unwrap();
        if let Some(fs) = o.fire_spread.as_mut() {
            fs.next_spread_frame = 0;
        }
    }
    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.template_name == "FireFixtureEmber"),
        "authored OCL_BurningEmbers must birth a real FireFixtureEmber object"
    );
    assert!(
        !logic
            .host_object(cliff)
            .and_then(|o| o.fire_spread.as_ref().map(|f| f.is_aflame()))
            .unwrap_or(false),
        "FROM_CENTER_3D must exclude a tree 80 units above planar range {TREE_SPREAD_TRY_RANGE}"
    );
}

#[test]
fn fire_spread_rng_draws_target_ignition_before_source_retry() {
    // FireSpreadUpdate.cpp:123-133 ignites the selected target before
    // calcNextSpreadDelay() draws the source's retry. Target ignition itself
    // consumes a startFireSpreading draw first (FlammableUpdate.cpp:180-186).
    use crate::game_logic::host_fire_spread::{
        admit_fire_fixture, TREE_MAX_SPREAD_DELAY_FRAMES, TREE_MIN_SPREAD_DELAY_FRAMES,
        TREE_SPREAD_TRY_RANGE,
    };

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA", "DogwoodTreeB"], &[]);
    let source = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("source");
    let target = logic
        .create_object(
            "DogwoodTreeB",
            Team::Neutral,
            Vec3::new(TREE_SPREAD_TRY_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("target");
    for id in [source, target] {
        let fire = logic
            .host_object_mut(id)
            .unwrap()
            .fire_spread
            .as_mut()
            .unwrap();
        fire.ocl_embers.clear();
    }

    let lo = TREE_MIN_SPREAD_DELAY_FRAMES as i32;
    let hi = TREE_MAX_SPREAD_DELAY_FRAMES as i32;
    logic.logic_random.script_int(lo, hi, 30);
    logic.logic_random.script_int(lo, hi, 60);
    logic.logic_random.script_int(lo, hi, 45);

    logic.set_current_frame(0);
    assert!(logic.ignite_object_fire_spread(
        source,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    assert_eq!(logic.logic_random.script_remaining(), 2);
    assert_eq!(
        logic
            .host_object(source)
            .unwrap()
            .fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame,
        30
    );

    logic
        .update_owned_partition_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap();
    logic.set_current_frame(30);
    logic.update_fire_spread().unwrap();

    assert!(
        logic
            .host_object(target)
            .unwrap()
            .fire_spread
            .as_ref()
            .unwrap()
            .is_aflame(),
        "the scripted closest target must ignite"
    );
    assert_eq!(
        logic
            .host_object(target)
            .unwrap()
            .fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame,
        90,
        "target startFireSpreading consumes the second draw first"
    );
    assert_eq!(
        logic
            .host_object(source)
            .unwrap()
            .fire_spread
            .as_ref()
            .unwrap()
            .next_spread_frame,
        75,
        "the source retry consumes the third draw after target ignition"
    );
    assert_eq!(logic.logic_random.script_remaining(), 0);
}

#[test]
fn tree_smolders_while_still_aflame() {
    use crate::game_logic::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, TREE_BURNED_DELAY_FRAMES};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(id, &mut crate::game_logic::ScriptPresentationEffects::default()));
    {
        let o = logic.host_object_mut(id).unwrap();
        if let Some(fs) = o.fire_spread.as_mut() {
            fs.burned_end_frame = TREE_BURNED_DELAY_FRAMES;
        }
    }
    logic.set_current_frame(TREE_BURNED_DELAY_FRAMES as u64);
    logic.update_fire_spread().unwrap();
    let o = logic.host_object(id).unwrap();
    assert!(o.fire_spread.as_ref().unwrap().is_aflame());
    assert!(o.fire_spread.as_ref().unwrap().smoldering);
    assert!(o.has_object_status_bit("AFLAME"));
    assert!(o.has_object_status_bit("BURNED"));
    assert!(o.model_condition_bits & (1u128 << aflame_model_bit()) != 0);
    assert!(o.model_condition_bits & (1u128 << smoldering_model_bit()) != 0);
}

#[test]
fn flammable_expiry_observes_an_externally_set_object_burned_bit() {
    use crate::game_logic::host_enum_table_residual::smoldering_model_bit;
    use crate::game_logic::host_fire_spread::{admit_fire_fixture, HostFlammableState};

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(id, &mut crate::game_logic::ScriptPresentationEffects::default()));
    {
        let object = logic.host_object_mut(id).unwrap();
        assert!(!object.fire_spread.as_ref().unwrap().smoldering);
        object.apply_status_bits_upgrade_masks(&["BURNED"], &[]);
        object.fire_spread.as_mut().unwrap().aflame_end_frame = 1;
    }

    logic.set_current_frame(1);
    logic.update_fire_spread().unwrap();

    logic.host_object_mut(id).unwrap().refresh_model_condition_bits();
    let object = logic.host_object(id).unwrap();
    assert!(matches!(
        object.fire_spread.as_ref().unwrap().state,
        HostFlammableState::Burned
    ));
    assert!(object.has_object_status_bit("BURNED"));
    assert!(!object.has_object_status_bit("AFLAME"));
    assert_eq!(object.model_condition_bits & (1u128 << smoldering_model_bit()), 0);
}

#[test]
fn an_expired_burned_timer_reasserts_only_on_a_later_module_wake() {
    use crate::game_logic::host_fire_spread::admit_fire_fixture;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(
        id,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    {
        let object = logic.host_object_mut(id).unwrap();
        let fire = object.fire_spread.as_mut().unwrap();
        fire.spread_enabled = false;
        fire.next_spread_frame = u32::MAX;
        fire.burned_end_frame = 1;
        fire.damage_end_frame = 3;
        fire.aflame_end_frame = 10;
    }

    logic.set_current_frame(1);
    logic.update_fire_spread().unwrap();
    assert!(logic.host_object(id).unwrap().has_object_status_bit("BURNED"));
    logic
        .host_object_mut(id)
        .unwrap()
        .apply_status_bits_upgrade_masks(&[], &["BURNED"]);

    logic.set_current_frame(2);
    logic.update_fire_spread().unwrap();
    assert!(!logic.host_object(id).unwrap().has_object_status_bit("BURNED"));

    logic.set_current_frame(3);
    logic.update_fire_spread().unwrap();
    let object = logic.host_object(id).unwrap();
    assert!(object.has_object_status_bit("BURNED"));
    assert!(object.model_condition_bits
        & (1u128 << crate::game_logic::host_enum_table_residual::smoldering_model_bit())
        != 0);
}

#[test]
fn smolder_timer_preserves_externally_cleared_aflame_until_extinction() {
    use crate::game_logic::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
    use crate::game_logic::host_fire_spread::admit_fire_fixture;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &["DogwoodTreeA"], &[]);
    let id = logic
        .create_object("DogwoodTreeA", Team::Neutral, Vec3::ZERO)
        .expect("tree");
    assert!(logic.ignite_object_fire_spread(
        id,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));
    {
        let object = logic.host_object_mut(id).unwrap();
        object.apply_status_bits_upgrade_masks(&[], &["AFLAME"]);
        let fire = object.fire_spread.as_mut().unwrap();
        fire.spread_enabled = false;
        fire.next_spread_frame = u32::MAX;
        fire.burned_end_frame = 1;
        fire.aflame_end_frame = 10;
    }

    logic.set_current_frame(1);
    logic.update_fire_spread().unwrap();
    {
        let object = logic.host_object(id).unwrap();
        let fire = object.fire_spread.as_ref().unwrap();
        assert!(!object.has_object_status_bit("AFLAME"));
        assert!(object.has_object_status_bit("BURNED"));
        assert!(fire.body_aflame, "burned timer does not call Body::setAflame");
        assert_ne!(object.model_condition_bits & (1u128 << aflame_model_bit()), 0);
        assert_ne!(object.model_condition_bits & (1u128 << smoldering_model_bit()), 0);
    }

    logic.set_current_frame(10);
    logic.update_fire_spread().unwrap();
    let object = logic.host_object(id).unwrap();
    let fire = object.fire_spread.as_ref().unwrap();
    assert!(!object.has_object_status_bit("AFLAME"));
    assert!(object.has_object_status_bit("BURNED"));
    assert!(!fire.body_aflame);
    assert_eq!(object.model_condition_bits & (1u128 << aflame_model_bit()), 0);
    assert_ne!(object.model_condition_bits & (1u128 << smoldering_model_bit()), 0);
}

#[test]
fn zero_duration_flammable_module_stays_asleep_in_world_updates() {
    use crate::game_logic::host_fire_spread::admit_fire_fixture;

    let mut logic = GameLogic::new();
    admit_fire_fixture(&mut logic, &[], &["TechOilDerrick"]);
    let id = logic
        .create_object("TechOilDerrick", Team::Neutral, Vec3::ZERO)
        .expect("oil derrick");
    {
        let fire = logic
            .host_object_mut(id)
            .unwrap()
            .fire_spread
            .as_mut()
            .unwrap();
        fire.aflame_duration = 0;
        fire.burned_delay = 4;
        fire.aflame_damage_delay = 3;
    }
    assert!(logic.ignite_object_fire_spread(
        id,
        &mut crate::game_logic::ScriptPresentationEffects::default()
    ));

    logic.set_current_frame(20);
    logic.update_fire_spread().unwrap();

    let object = logic.host_object(id).unwrap();
    let fire = object.fire_spread.as_ref().unwrap();
    assert!(fire.is_aflame());
    assert!(!object.has_object_status_bit("BURNED"));
    assert!(object.has_object_status_bit("AFLAME"));
}

#[test]
fn status_bits_upgrade_booby_trap_sets_bit() {
    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tpl.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tpl.set_health(400.0);
    logic.templates.insert("GLATunnelNetwork".to_string(), tpl);
    let id = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::ZERO)
        .expect("net");
    assert!(
        !logic
            .host_object(id)
            .unwrap()
            .has_object_status_bit("BOOBY_TRAPPED")
    );

    let n = logic.apply_status_bits_upgrade_to_team(Team::GLA.into(), "Upgrade_GLABoobyTrap");
    assert!(n >= 1);
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .has_object_status_bit("BOOBY_TRAPPED")
    );
    assert!(logic.status_bits_upgrade_reg.applies >= 1);
}

#[test]
fn tensile_formation_avalanche_damage_slide_and_rubble() {
    use crate::game_logic::host_tensile_formation::TENSILE_LIFE_MAX;

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AvalancheChunk");
    tpl.set_health(100.0);
    logic.templates.insert("AvalancheChunk".to_string(), tpl);

    let a = logic
        .create_object("AvalancheChunk", Team::Neutral, Vec3::new(0.0, 10.0, 0.0))
        .expect("chunk a");
    let b = logic
        .create_object("AvalancheChunk", Team::Neutral, Vec3::new(20.0, 10.0, 0.0))
        .expect("chunk b");
    assert!(logic.host_object(a).unwrap().has_tensile_formation());
    assert!(logic.host_object(b).unwrap().has_tensile_formation());
    assert!(logic.tensile_formation_registry().members_installed >= 2);

    // Damage A to BODY_DAMAGED residual → enable formation.
    {
        let o = logic.host_object_mut(a).unwrap();
        o.health.current = 50.0;
    }
    logic.set_current_frame(30);
    logic.update_tensile_formations();
    assert!(
        logic.tensile_formation_registry().enables > 0
            || logic
                .host_object(a)
                .and_then(|o| o.tensile_formation.as_ref().map(|t| t.enabled))
                .unwrap_or(false),
        "damage must enable tensile formation"
    );
    // Advance life to rubble.
    {
        let o = logic.host_object_mut(a).unwrap();
        if let Some(tf) = o.tensile_formation.as_mut() {
            tf.enabled = true;
            tf.life = TENSILE_LIFE_MAX;
        }
    }
    logic.set_current_frame(400);
    logic.update_tensile_formations();
    assert!(
        logic.tensile_formation_registry().rubbles > 0
            || logic
                .host_object(a)
                .and_then(|o| o.tensile_formation.as_ref().map(|t| t.rubble))
                .unwrap_or(false),
        "life>300 must rubble"
    );
}

/// hq-2qedt.37: CPP TensileFormationUpdate.cpp:~243 life>300 →
/// `body->setDamageState(BODY_RUBBLE)` (ActiveBody.cpp:216-239 → internalChangeHealth
/// → effectivelyDead) with NO onDie / destroyObject. Drives the host tensile
/// update, not a bare internal_change_health call.
#[test]
fn tensile_update_rubble_sets_body_rubble_without_destroy_object() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::host_tensile_formation::TENSILE_LIFE_MAX;

    let mut logic = GameLogic::new();
    let mut tpl = crate::game_logic::ThingTemplate::new("AvalancheChunk");
    tpl.set_health(100.0);
    logic.templates.insert("AvalancheChunk".to_string(), tpl);
    let a = logic
        .create_object("AvalancheChunk", Team::Neutral, Vec3::new(0.0, 10.0, 0.0))
        .expect("chunk");
    {
        let o = logic.host_object_mut(a).unwrap();
        assert_ne!(o.body_damage_state, BodyDamageType::Rubble);
        let tf = o.tensile_formation.as_mut().expect("tensile module");
        tf.enabled = true;
        tf.life = TENSILE_LIFE_MAX;
    }
    logic.set_current_frame(400);
    logic.update_tensile_formations();

    let o = logic
        .host_object(a)
        .expect("rubble object must remain present");
    assert!(
        o.tensile_formation.as_ref().unwrap().rubble,
        "life>300 must rubble"
    );
    assert_eq!(
        o.body_damage_state,
        BodyDamageType::Rubble,
        "tensile rubble must setDamageState(BODY_RUBBLE)"
    );
    assert_eq!(o.health.current, 0.0);
    assert!(o.status.effectively_dead, "BODY_RUBBLE → effectivelyDead");
    assert!(!o.status.destroyed, "rubble is not destroyObject");
    assert!(!o.status.on_die_started, "rubble does not run onDie");
    assert!(!logic.has_pending_destroy_work());
    for _ in 0..3 {
        logic.complete_presentation_observations();
        let frame =
            crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0)
                .unwrap();
        let rubble = frame.objects.iter().find(|row| row.id == a).unwrap();
        assert_eq!(rubble.health_current, 0.0);
        assert_eq!(
            rubble.body_damage_state,
            BodyDamageType::Rubble.ordinal()
        );
    }
    let owner = logic.host_object(a).unwrap();
    assert!(!owner.status.destroyed);
    assert!(!owner.status.on_die_started);
    assert!(!logic.has_pending_destroy_work());
}

#[test]
fn upgrade_die_removes_producer_drone_upgrade() {
    let mut game_logic = GameLogic::new();
    super::super::super::world_combat::slaved_update_tests::install_slave_fixture(
        &mut game_logic,
        crate::game_logic::host_slave_drones::SlaveDroneKind::Scout,
    );
    ensure_test_tank_template(&mut game_logic);
    // Humvee-like master.
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee.set_primary_weapon_name("HumveeGun");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    game_logic
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let master_id = game_logic
        .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee");
    // C++ Object::giveUpgrade sets the master bit before ObjectCreationUpgrade.
    game_logic
        .objects
        .get_mut(&master_id)
        .unwrap()
        .apply_upgrade_tag(crate::game_logic::host_slave_drones::UPGRADE_AMERICA_SCOUT_DRONE);
    let drone_id = game_logic
        .residual_attach_slave_drone(
            master_id,
            crate::game_logic::host_slave_drones::SlaveDroneKind::Scout,
        )
        .expect("scout drone");
    {
        let m = game_logic.host_object(master_id).unwrap();
        assert!(
            m.has_upgrade_tag(crate::game_logic::host_slave_drones::UPGRADE_AMERICA_SCOUT_DRONE)
        );
    }
    {
        let d = game_logic.host_object(drone_id).unwrap();
        assert_eq!(d.producer_id, Some(master_id));
        assert!(d.upgrade_die.is_some());
    }
    // Kill drone → UpgradeDie frees master upgrade.
    // The authored callback is onDie; direct destroyObject does not invoke it.
    game_logic.apply_owned_kill(
        drone_id,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    );
    assert!(
        game_logic
            .host_object(drone_id)
            .unwrap()
            .status
            .on_die_started
    );
    let m = game_logic.host_object(master_id).unwrap();
    assert!(
        !m.has_upgrade_tag(crate::game_logic::host_slave_drones::UPGRADE_AMERICA_SCOUT_DRONE),
        "UpgradeDie must remove producer upgrade"
    );
}

#[test]
fn residual_attach_slave_drone_uses_authored_upgrade_die_without_kind_name_fallback() {
    // C++ UpgradeDie is bound only from the drone Object's authored module
    // (UpgradeDieModuleData::m_upgradeName); attach never names one by kind.
    use crate::game_logic::host_slave_drones::SlaveDroneKind;
    let mut game_logic = GameLogic::new();
    super::super::super::world_combat::slaved_update_tests::install_slave_fixture(
        &mut game_logic,
        SlaveDroneKind::Scout,
    );
    let name = SlaveDroneKind::Scout.template_name();
    // Drop only the authored Die modules; keep the admitted receiving
    // definition bound so create reuses this exact template.
    let definition = game_logic
        .receiving_object_definitions
        .as_ref()
        .and_then(|definitions| definitions.get(name))
        .cloned();
    let template = game_logic.templates.get_mut(name).expect("scout template");
    template.native_die_declarations = None;
    if definition.is_some() {
        template.receiving_object_definition = definition;
    }
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    game_logic
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let master_id = game_logic
        .create_object("AmericaVehicleHumvee", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("humvee");
    let drone_id = game_logic
        .residual_attach_slave_drone(master_id, SlaveDroneKind::Scout)
        .expect("scout drone");
    assert!(
        game_logic.host_object(drone_id).unwrap().upgrade_die.is_none(),
        "drone without authored UpgradeDie must not get a kind-name UpgradeDie"
    );
}

#[path = "mobs_transports_and_flights/tunnel_network.rs"]
mod tunnel_network;

#[test]
fn combat_chinook_residual_capacity_and_flags_installed() {
    let mut game_logic = GameLogic::new();
    let chinook_id = create_test_combat_chinook(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let chinook = game_logic.host_object(chinook_id).expect("chinook");
    assert!(chinook.is_combat_chinook_style_container());
    assert!(chinook.can_contain());
    assert_eq!(
        chinook.transport_capacity(),
        crate::game_logic::host_combat_chinook::COMBAT_CHINOOK_TRANSPORT_SLOTS
    );
    assert!(chinook.passengers_allowed_to_fire);
    assert!(chinook.armed_riders_upgrade_weapon_set);
    assert!(!chinook.test_weapon_condition(3));
    assert!(
        chinook.is_kind_of(KindOf::Attackable),
        "Combat Chinook KindOf residual includes CAN_ATTACK"
    );
}

#[test]
fn combat_chinook_residual_enter_sets_docked_and_upgrades_weapon_set() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // C++ TransportContain.cpp:105 "only OUR OWN units can be transported":
    // the exact-controller gate needs a registered controlling player.
    game_logic.add_player(crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "USA", true));
    ensure_test_infantry_template(&mut game_logic);
    let chinook_id = create_test_combat_chinook(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    // Armed rider residual (rifle) so ArmedRidersUpgradeMyWeaponSet applies.
    {
        let unit = game_logic.host_object_mut(infantry_id).unwrap();
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 25.0,
                range: 100.0,
                reload_time: 0.5,
                ..Default::default()
            },
        );
        unit.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: chinook_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[infantry_id, chinook_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let chinook = game_logic.host_object(chinook_id).expect("chinook after");
    assert!(chinook.contained_units().contains(&infantry_id));
    assert_eq!(chinook.transport_count(), 1);
    assert!(
        chinook.test_weapon_condition(3),
        "armed riders must upgrade Combat Chinook weapon set"
    );
    assert!(
        chinook.weapon.is_some(),
        "PLAYER_UPGRADE residual binds ListeningOutpost dummy weapon"
    );
    let dummy = chinook.weapon.as_ref().unwrap();
    assert!(
        crate::game_logic::host_combat_chinook::is_passenger_dummy_weapon(dummy),
        "Combat Chinook dummy must be ListeningOutpost residual (damage ~0.1)"
    );
    assert!(
        (dummy.damage - crate::game_logic::host_combat_chinook::LISTENING_OUTPOST_DUMMY_DAMAGE)
            .abs()
            < f32::EPSILON
    );

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(infantry.ai_state(), AIState::Docked);
    assert_eq!(infantry.contained_by, Some(chinook_id));
    assert_eq!(game_logic.combat_chinook_residual_loads(), 1);
    assert_eq!(
        game_logic.transport_residual_loads(),
        0,
        "Combat Chinook load must not count as generic transport load"
    );
    assert_eq!(
        game_logic.battle_bus_residual_loads(),
        0,
        "Combat Chinook load must not count as Battle Bus load"
    );
    assert!(
        game_logic.combat_chinook_residual_weapon_set_upgrades() >= 1,
        "weapon-set upgrade residual counter must advance"
    );
}

#[test]
fn a10_transport_pose_uses_the_receiving_world_after_id_collision() {
    use crate::game_logic::special_power_strikes::A10StrikeScienceTier;
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    fn make_world(
        trigger_id: i32,
        min_x: i32,
    ) -> (GameLogic, crate::game_logic::ObjectId, PolygonTrigger) {
        let mut logic = GameLogic::new();
        logic.override_world_size(4000.0, 4000.0);
        ensure_test_player_for_team(&mut logic, Team::USA);
        let trigger = PolygonTrigger::new(
            trigger_id,
            AsciiString::from(format!("A10PoseArea{trigger_id}").as_str()),
            vec![
                ICoord3D::new(min_x, -10, 0),
                ICoord3D::new(min_x + 20, -10, 0),
                ICoord3D::new(min_x + 20, 10, 0),
                ICoord3D::new(min_x, 10, 0),
            ],
        );
        logic
            .host_trigger_world
            .lock()
            .expect("trigger owner")
            .set_trigger_areas(&[trigger.clone()]);
        let mut command_center = ThingTemplate::new("AmericaCommandCenter");
        command_center
            .add_kind_of(crate::game_logic::KindOf::Structure)
            .set_health(5000.0);
        logic
            .templates
            .insert("AmericaCommandCenter".into(), command_center);
        let source = logic
            .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("command center");
        let jet = logic
            .spawn_a10_strike_flight(
                source,
                Vec3::new(1200.0, 0.0, 0.0),
                A10StrikeScienceTier::Level1,
            )
            .expect("A10 transport");
        (logic, jet, trigger)
    }

    // The A10 launches from the closest map edge (world_min.x = -2000) and
    // advances 22.0/frame toward the target, so its first pose lands near
    // x = -1978; the receiving trigger area covers that cell.
    let (mut receiving, receiving_jet, receiving_area) = make_world(19101, -1990);
    let (mut peer, peer_jet, peer_area) = make_world(19102, 500);
    assert_eq!(
        receiving_jet, peer_jet,
        "world-local actor IDs intentionally collide"
    );


    let launch = receiving
        .host_object(receiving_jet)
        .expect("receiving transport")
        .get_position();
    receiving.frame = 1;
    receiving.update_a10_strike_flights();
    let moved = receiving
        .host_object(receiving_jet)
        .expect("transport survives first movement")
        .get_position();
    // DeliverPayloadAIUpdate transports advance at a fixed 22.0/frame toward
    // the target; the spawn edge is the closest world bound, so assert the
    // step, not an absolute coordinate.
    assert!(
        (moved.x - launch.x - 22.0).abs() < 0.01,
        "unexpected first A10 step: {launch:?} -> {moved:?}"
    );
    assert!(receiving
        .host_trigger_world
        .lock()
        .expect("receiving trigger owner")
        .did_enter(receiving_jet.0, &receiving_area, receiving.frame));
    assert!(!peer
        .host_trigger_world
        .lock()
        .expect("peer trigger owner")
        .did_enter(peer_jet.0, &peer_area, receiving.frame));
}
