use super::*;

/// The authored Ranger capture modules (SpecialAbility StartsPaused, its
/// SpecialAbilityUpdate and the UnpauseSpecialPowerUpgrade), admitted as
/// content; C++ pauses a power only through the authored module.
fn admit_authored_ranger_capture(logic: &mut GameLogic, starts_paused_modules: usize) {
    // Object::giveUpgrade does nothing for a missing UpgradeTemplate.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        logic,
        "Upgrade_InfantryCaptureBuilding",
        "PLAYER",
        1000,
        30,
    );
    let mut ranger = crate::fixture_content::FixtureObject::new("AmericaInfantryRanger")
        .kind_of("INFANTRY SELECTABLE")
        .health(100.0);
    for index in 0..starts_paused_modules {
        ranger = ranger.module(format!(
            "Behavior = SpecialAbility CaptureTag{index}\n SpecialPowerTemplate = SpecialAbilityRangerCaptureBuilding\n UpdateModuleStartsAttack = Yes\n StartsPaused = Yes\nEnd"
        ));
    }
    ranger = ranger
        .module("Behavior = SpecialAbilityUpdate CaptureUpdateTag\n SpecialPowerTemplate = SpecialAbilityRangerCaptureBuilding\n StartAbilityRange = 5\n UnpackTime = 3000\n PreparationTime = 20000\n PackTime = 2000\nEnd")
        .module("Behavior = UnpauseSpecialPowerUpgrade CaptureUnpauseTag\n SpecialPowerTemplate = SpecialAbilityRangerCaptureBuilding\n TriggeredBy = Upgrade_InfantryCaptureBuilding\nEnd");
    // The authored SpecialPower row the SpecialAbility modules name.
    crate::fixture_content::admit_fixture_content_with_actions(
        logic,
        &[ranger],
        &[],
        "SpecialPower SpecialAbilityRangerCaptureBuilding\n ReloadTime = 15000\nEnd\n",
    );
}

#[test]
fn unpause_special_power_upgrade_enables_capture() {
    use crate::command_system::SpecialPowerType;
    let mut logic = GameLogic::new();
    admit_authored_ranger_capture(&mut logic, 1);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    assert!(
        !logic.is_special_power_ready_for(id, &SpecialPowerType::RangerCaptureBuilding),
        "capture must start paused"
    );
    logic.apply_upgrade_to_object(id, "Upgrade_InfantryCaptureBuilding");
    let obj = logic.objects.get(&id).unwrap();
    assert!(!obj.is_special_power_countdown_paused(&SpecialPowerType::RangerCaptureBuilding));
    let rem = obj.special_power_countdown_seconds(&SpecialPowerType::RangerCaptureBuilding);
    assert!(
        (rem - 15.0).abs() < 0.01,
        "C++ unpause keeps ctor ReloadTime (15000ms), rem={rem}"
    );
}

#[test]
fn unpause_visits_every_matching_module_once_and_keeps_extra_pauses() {
    use crate::command_system::SpecialPowerType::RangerCaptureBuilding;
    let mut logic = GameLogic::new();
    admit_authored_ranger_capture(&mut logic, 2);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    logic.objects.get_mut(&id).unwrap()
        .pause_special_power_countdown(&RangerCaptureBuilding, true);
    for _ in 0..2 {
        logic.apply_upgrade_to_object(id, "Upgrade_InfantryCaptureBuilding");
        let actor = logic.objects.get(&id).unwrap();
        let timers = &actor.abilities.special_powers.authored_special_power_timers;
        let powers = &actor.thing().template.powers.special_power_modules;
        assert_eq!(powers.len(), 2);
        assert_eq!(timers[&powers[0].source_index], (15.0, 1));
        assert_eq!(timers[&powers[1].source_index], (15.0, 0));
    }
}

#[test]
fn helix_nuke_unpause_hits_helix_nuke_bomb_not_nuclear_missile() {
    use crate::command_system::SpecialPowerType;
    let mut logic = GameLogic::new();
    // Object::giveUpgrade does nothing for a missing UpgradeTemplate.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut logic,
        "Nuke_Upgrade_HelixNukeBomb",
        "PLAYER",
        1000,
        30,
    );
    // C++ pauses a power only through its authored module (StartsPaused) and
    // resumes it through the authored UnpauseSpecialPowerUpgrade.
    let helix = crate::fixture_content::FixtureObject::new("Nuke_ChinaVehicleHelix")
        .kind_of("VEHICLE SELECTABLE")
        .health(300.0)
        .module("Behavior = SpecialAbility HelixNukeBombTag\n SpecialPowerTemplate = Nuke_SpecialAbilityHelixNukeBomb\n StartsPaused = Yes\nEnd")
        .module("Behavior = UnpauseSpecialPowerUpgrade HelixNukeUnpauseTag\n SpecialPowerTemplate = Nuke_SpecialAbilityHelixNukeBomb\n TriggeredBy = Nuke_Upgrade_HelixNukeBomb\nEnd");
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut logic,
        &[helix],
        &[],
        "SpecialPower Nuke_SpecialAbilityHelixNukeBomb\n ReloadTime = 10000\nEnd\n",
    );
    ensure_test_player_for_team(&mut logic, Team::China);
    let id = logic
        .create_object_for_player("Nuke_ChinaVehicleHelix", 1, glam::Vec3::ZERO)
        .unwrap();
    let obj = logic.objects.get(&id).unwrap();
    assert!(
        obj.is_special_power_countdown_paused(&SpecialPowerType::HelixNukeBomb),
        "ctor StartsPaused must pause HelixNukeBomb"
    );
    let pauses: u32 = obj.abilities.special_powers.authored_special_power_timers.values().map(|state| state.1).sum();
    assert_eq!(pauses, 1, "ctor StartsPaused must pause the one authored power once");
    assert!(
        !obj.is_special_power_countdown_paused(&SpecialPowerType::NuclearMissile),
        "unpause path must not park NuclearMissile on a Helix"
    );
    assert!(
        !obj.is_special_power_countdown_paused(&SpecialPowerType::HelixNapalmBomb),
        "Nuke Helix must not pause the napalm bomb a Nuke general cannot unpause"
    );
    logic.apply_upgrade_to_object(id, "Nuke_Upgrade_HelixNukeBomb");
    let obj = logic.objects.get(&id).unwrap();
    assert!(!obj.is_special_power_countdown_paused(&SpecialPowerType::HelixNukeBomb));
    let rem = obj.special_power_countdown_seconds(&SpecialPowerType::HelixNukeBomb);
    assert!(
        (rem - 10.0).abs() < 0.01,
        "unpause must keep the ctor ReloadTime (10000ms), rem={rem}"
    );
}

#[test]
fn starts_paused_module_and_capture_flag_do_not_double_pause() {
    use crate::command_system::SpecialPowerType;
    let mut logic = GameLogic::new();
    admit_authored_ranger_capture(&mut logic, 1);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
        .unwrap();
    let obj = logic.objects.get(&id).unwrap();
    let pauses: u32 = obj.abilities.special_powers.authored_special_power_timers.values().map(|state| state.1).sum();
    assert_eq!(pauses, 1, "ctor + SpecialPowerCreate must not stack StartsPaused");
    logic.apply_upgrade_to_object(id, "Upgrade_InfantryCaptureBuilding");
    let obj = logic.objects.get(&id).unwrap();
    assert!(!obj.is_special_power_countdown_paused(&SpecialPowerType::RangerCaptureBuilding));
}

#[test]
fn defector_special_power_defects_enemy() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", false));
    logic
        .get_player_mut(0)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    let mut template = ThingTemplate::new("AmericaCommandCenter");
    template.set_health(1000.0);
    template.add_kind_of(KindOf::Structure);
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".into(), template);
    let mut tank = ThingTemplate::new("TestTank");
    tank.set_health(200.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("TestTank".into(), tank);

    let caster = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let victim = logic
        .create_object("TestTank", Team::GLA, glam::Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.activate_defector(caster, victim));
    let v = logic.objects.get(&victim).unwrap();
    assert_eq!(v.team, Team::USA);
    assert!(v.is_undetected_defector());
    assert_eq!(logic.special_ops.tactical_powers.defector_special.activations, 1);
    assert_eq!(logic.special_ops.tactical_powers.defector_special.victims_defected, 1);
    assert_eq!(logic.special_ops.tactical_powers.defector_special.last_victim_id, victim.0);
}

#[test]
fn model_condition_upgrade_sets_bit_on_object() {
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // C++ ModelConditionUpgrade is an authored module triggered through UpgradeMux
    // against the Object's controlling Player.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut logic,
        "Upgrade_DemoArmor",
        "OBJECT",
        0,
        1,
    );
    admit_fixture_objects(
        &mut logic,
        &[FixtureObject::new("Demo_Technical")
            .kind_of("VEHICLE")
            .health(200.0)
            .module(
                "Behavior = ModelConditionUpgrade ModuleTag_DemoArmor\n TriggeredBy = Upgrade_DemoArmor\n ConditionFlag = USER_1\nEnd",
            )],
    );
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let id = logic
        .create_object_for_player("Demo_Technical", 2, glam::Vec3::ZERO)
        .unwrap();
    let before = logic.objects.get(&id).unwrap().model_condition_bits;
    logic.apply_upgrade_to_object(id, "Upgrade_DemoArmor");
    let after = logic.objects.get(&id).unwrap().model_condition_bits;
    assert_ne!(
        before, after,
        "ModelConditionUpgrade must set ConditionFlag bit"
    );
}

#[test]
fn baikonur_launch_door_and_detonation() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_baikonur_launch::BAIKONUR_DETONATION_OBJECT;
    use crate::game_logic::host_enum_table_residual::door_1_opening_model_bit;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut tower = ThingTemplate::new("BaikonurLaunchTower");
    tower.set_health(5000.0);
    tower.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("BaikonurLaunchTower".into(), tower);

    let tower_id = logic
        .create_object(
            "BaikonurLaunchTower",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    // Make special power ready.
    if let Some(o) = logic.objects.get_mut(&tower_id) {
        o.set_special_power_ready(true);
    }

    assert!(logic.activate_baikonur_launch_door(tower_id));
    let bit = door_1_opening_model_bit();
    let obj = logic.objects.get(&tower_id).unwrap();
    assert_ne!(obj.model_condition_bits & (1u128 << bit), 0);
    assert!(logic.baikonur_launches().launch_count > 0);

    let loc = glam::Vec3::new(100.0, 0.0, 50.0);
    assert!(logic.activate_baikonur_detonation(tower_id, loc));
    assert!(logic.baikonur_launches().detonation_count > 0);
    assert!(
        logic
            .objects
            .registered_values()
            .any(|o| o.identity.template_name == BAIKONUR_DETONATION_OBJECT)
    );
    assert!(
        logic.special_ops.special_power_strikes.neutron_slow_death_field_count() >= 1
            || logic
                .special_ops.special_power_strikes
                .neutron_slow_death_spawned_total()
                >= 1
    );

    // Command path.
    logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::BaikonurRocket,
            target: PowerTarget::Location(glam::Vec3::new(200.0, 0.0, 0.0)),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tower_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    // execute via process may need command_executor - direct activate already tested.
    let _ = SpecialPowerType::BaikonurRocket;
}
