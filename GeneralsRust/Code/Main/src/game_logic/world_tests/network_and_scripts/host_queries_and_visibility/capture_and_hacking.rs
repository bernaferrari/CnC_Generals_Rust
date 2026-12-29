use super::*;

#[test]
fn capture_command_does_not_instantly_flip_building_owner() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(120.0, 0.0, 0.0))
        .expect("captor should be created");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let building = game_logic
        .host_object(building_id)
        .expect("building should exist");
    assert_eq!(
        building.team,
        Team::GLA,
        "capture command should not instantly transfer ownership"
    );

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor should exist");
    assert_eq!(captor.ai_state(), AIState::Capturing);
    assert_eq!(captor.targeting.target, Some(building_id));
}

#[test]
fn infantry_capture_requires_completed_capture_upgrade_when_player_exists() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::host_upgrades::UPGRADE_INFANTRY_CAPTURE;
    const CAPTURE: &str = "SpecialAbilityRangerCaptureBuilding";
    let mut game_logic = GameLogic::new();
    // Non-local fixture player: the C++ local-human authority additionally
    // consults shroud visibility (ActionManager.cpp:76-102), and this fixture
    // authors no map FOW, so a local player would fail closed before the
    // upgrade contract under test (same class as the BlackLotus capture
    // fixture in pilots_and_movement).
    game_logic.add_player(Player::new(0, Team::USA, "USA", false));
    // Object::defect requires the target's admitted controller/default team.
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );
    // Retail Ranger capture authored as Object INI: SpecialAbility
    // `StartsPaused = Yes` plus the UnpauseSpecialPowerUpgrade triggered by
    // the capture upgrade (AmericaInfantry.ini). Only that module unpauses it.
    let captor = FixtureObject::new("AuthoredUpgradeCaptor")
        .kind_of("INFANTRY SELECTABLE SCORE")
        .health(80.0)
        .walker()
        .module(format!(
            "Behavior = SpecialAbility CaptureTag\n SpecialPowerTemplate = {CAPTURE}\n UpdateModuleStartsAttack = Yes\n StartsPaused = Yes\nEnd"
        ))
        .module(format!(
            "Behavior = SpecialAbilityUpdate CaptureUpdateTag\n SpecialPowerTemplate = {CAPTURE}\n StartAbilityRange = 5\n UnpackTime = 3000\n PreparationTime = 20000\n PackTime = 2000\nEnd"
        ))
        .module(format!(
            "Behavior = UnpauseSpecialPowerUpgrade CaptureUnpauseTag\n SpecialPowerTemplate = {CAPTURE}\n TriggeredBy = {UPGRADE_INFANTRY_CAPTURE}\nEnd"
        ));
    let target = FixtureObject::new("AuthoredUpgradeCaptureTarget")
        .kind_of("STRUCTURE SELECTABLE CAPTURABLE")
        .health(1200.0);
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut game_logic,
        &[captor, target],
        &[],
        &format!("SpecialPower {CAPTURE}\n ReloadTime = 15000\nEnd\n"),
    );

    let captor_id = game_logic
        .create_object_for_player("AuthoredUpgradeCaptor", 0, Vec3::new(12.0, 0.0, 0.0))
        .expect("captor should be created");
    let building_id = game_logic
        .create_object_for_player("AuthoredUpgradeCaptureTarget", 2, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    let capture_command = |command_id| crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    };

    game_logic.queue_command(capture_command(1));
    game_logic.process_commands();

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor should exist");
    assert_ne!(captor.ai_state(), AIState::Capturing);
    assert_ne!(captor.targeting.target, Some(building_id));

    game_logic
        .get_player_mut(0)
        .expect("USA player should exist")
        .add_completed_upgrade(UPGRADE_INFANTRY_CAPTURE);
    game_logic.apply_upgrade_to_object(captor_id, UPGRADE_INFANTRY_CAPTURE);
    // The unpaused special keeps its authored 15s ctor ReloadTime; model it
    // elapsing (C++ setReadyFrame(0) residual) so the power is ready at click.
    game_logic
        .host_object_mut(captor_id)
        .expect("captor ready")
        .set_special_power_ready_seconds(
            &crate::command_system::SpecialPowerType::RangerCaptureBuilding,
            0.0,
        );

    game_logic.queue_command(capture_command(2));
    game_logic.process_commands();

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor should exist after upgraded command");
    assert_eq!(captor.ai_state(), AIState::Capturing);
    assert_eq!(captor.targeting.target, Some(building_id));
}

#[test]
fn capture_channel_uses_authored_ranger_unpack_prepare_and_pack_timing() {
    let mut game_logic = GameLogic::new();
    // Capture operates between concrete receiving players, as Object::defect requires.
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("captor should be created");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");

    {
        let ai_entry_frame = game_logic.timing.frame;
        let captor = game_logic
            .host_object_mut(captor_id)
            .expect("captor should exist");
        captor.targeting.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    // C++ `SpecialAbilityUpdate` starts unpacking on arrival, but it does not
    // mark the SpecialPower triggered—or transfer ownership—at click time.
    game_logic
        .update_ai(&[captor_id, building_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after unpack start");
    assert_eq!(
        captor.abilities.interactions.capture_channel.map(|channel| channel.phase),
        Some(CaptureChannelPhase::Unpacking)
    );
    assert!(
        !captor
            .abilities.special_powers.cooldowns
            .contains_key(&crate::command_system::SpecialPowerType::RangerCaptureBuilding),
        "Ranger ReloadTime must not begin before preparation"
    );
    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::GLA,
        "unpacking must not transfer ownership"
    );

    // Retail Ranger: UnpackTime=3000ms, PreparationTime=20000ms.
    game_logic
        .update_ai(&[captor_id, building_id], 3.0)
        .expect("receiving AI operation succeeds");
    let captor = game_logic.host_object(captor_id).expect("captor preparing");
    assert_eq!(
        captor.abilities.interactions.capture_channel.map(|channel| channel.phase),
        Some(CaptureChannelPhase::Preparing)
    );
    assert!(captor.status.using_ability);
    let ranger_reload = captor
        .abilities.special_powers.cooldowns
        .get(&crate::command_system::SpecialPowerType::RangerCaptureBuilding)
        .copied()
        .unwrap_or_default();
    assert!(
        ranger_reload >= 14.9,
        "Ranger preparation must start the real 15s reload, got {ranger_reload}"
    );

    game_logic
        .update_ai(&[captor_id, building_id], 19.9)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::GLA,
        "the target remains enemy until the entire preparation completes"
    );
    game_logic
        .update_ai(&[captor_id, building_id], 0.1)
        .expect("receiving AI operation succeeds");

    let building = game_logic
        .host_object(building_id)
        .expect("building should exist");
    assert_eq!(
        building.team,
        Team::USA,
        "capturing state should transfer structure only after preparation"
    );

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor should exist");
    assert_eq!(captor.ai_state(), AIState::Capturing);
    assert_eq!(
        captor.abilities.interactions.capture_channel.map(|channel| channel.phase),
        Some(CaptureChannelPhase::Packing),
        "C++ keeps the unit busy through PackTime after the ownership transfer"
    );
    assert!(!captor.status.using_ability);

    // Retail Ranger PackTime=2000ms.
    game_logic
        .update_ai(&[captor_id, building_id], 2.0)
        .expect("receiving AI operation succeeds");
    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after packing");
    assert_eq!(captor.ai_state(), AIState::Idle);
    assert!(captor.targeting.target.is_none());
}

#[test]
fn capture_trigger_awards_ranger_award_xp_for_triggering() {
    let mut game_logic = GameLogic::new();
    // Capture operates between concrete receiving players, as Object::defect requires.
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("captor");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");
    {
        let ai_entry_frame = game_logic.timing.frame;
        let captor = game_logic.host_object_mut(captor_id).expect("captor");
        captor.template_mut().veterancy.is_trainable = true;
        captor.targeting.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert_eq!(captor.veterancy.experience.current, 0.0);
    }

    // Ranger Unpack 3s + Preparation 20s → trigger.  C++
    // SpecialAbilityUpdate advances one phase per update call (the channel is
    // created on the first tick, unpack drains on the second, preparation on
    // the third), so the trigger needs the third tick.
    game_logic
        .update_ai(&[captor_id, building_id], 3.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, building_id], 20.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, building_id], 20.0)
        .expect("receiving AI operation succeeds");

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after trigger");
    assert_eq!(
        captor.veterancy.experience.current,
        crate::game_logic::host_structure_economy::CAPTURE_AWARD_XP as f32,
        "Ranger capture must grant AwardXPForTriggering=15"
    );
    assert_eq!(
        game_logic.host_object(building_id).expect("building").team,
        Team::USA,
        "ownership transfer is the trigger that awards XP"
    );
}

#[test]
fn capture_does_not_heal_building_to_full() {
    let mut game_logic = GameLogic::new();
    // Capture operates between concrete receiving players, as Object::defect requires.
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("captor");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");
    {
        let building = game_logic.host_object_mut(building_id).expect("building");
        building.active_body_ledger.health.current = 40.0;
        building.active_body_ledger.health.maximum = building.active_body_ledger.health.maximum.max(100.0);
        building.active_body_ledger.max_health = building.active_body_ledger.health.maximum;
    }
    {
        let ai_entry_frame = game_logic.timing.frame;
        let captor = game_logic.host_object_mut(captor_id).expect("captor");
        captor.template_mut().veterancy.is_trainable = true;
        captor.targeting.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    // Same one-phase-per-tick channel progression as the XP test: the third
    // tick completes the 20s preparation and fires the ownership trigger.
    game_logic
        .update_ai(&[captor_id, building_id], 3.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, building_id], 20.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, building_id], 20.0)
        .expect("receiving AI operation succeeds");

    let building = game_logic.host_object(building_id).expect("building");
    assert_eq!(building.team, Team::USA, "capture must transfer ownership");
    assert!(
        (building.active_body_ledger.health.current - 40.0).abs() < 0.01,
        "C++ defect must keep current HP, got {}",
        building.active_body_ledger.health.current
    );
}

#[test]
fn black_lotus_capture_uses_its_zero_reload_at_preparation_not_ranger_timer() {
    use crate::game_logic::{CapturePowerKind, ThingTemplate};

    let mut game_logic = GameLogic::new();
    // Capture operates between concrete receiving players, as Object::defect requires.
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_structure_template(&mut game_logic);

    let mut lotus = ThingTemplate::new("CaptureTimingBlackLotus");
    lotus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    lotus.capture.power = CapturePowerKind::BlackLotus;
    // Retail baseline Black Lotus uses a 150-unit start range and zero
    // ReloadTime; the compact test deliberately has no unpack animation so
    // the preparation boundary is unambiguous.
    lotus.capture.start_ability_range = Some(150.0);
    lotus.capture.unpack_time_ms = Some(0);
    lotus.capture.preparation_time_ms = Some(6_000);
    lotus.capture.pack_time_ms = Some(2_800);
    game_logic
        .definitions.templates
        .insert("CaptureTimingBlackLotus".to_string(), lotus);

    let lotus_id = game_logic
        .create_object(
            "CaptureTimingBlackLotus",
            Team::China,
            Vec3::new(3.0, 0.0, 0.0),
        )
        .expect("Black Lotus");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::ZERO)
        .expect("target building");
    {
        let ai_entry_frame = game_logic.timing.frame;
        let lotus = game_logic
            .host_object_mut(lotus_id)
            .expect("Black Lotus object");
        lotus.targeting.target = Some(building_id);
        lotus.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic
        .update_ai(&[lotus_id, building_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let lotus = game_logic.host_object(lotus_id).expect("Lotus preparing");
    assert_eq!(
        lotus.abilities.interactions.capture_channel.map(|channel| channel.phase),
        Some(CaptureChannelPhase::Preparing)
    );
    assert!(lotus.status.using_ability);
    assert!(
        !lotus
            .abilities.special_powers.cooldowns
            .contains_key(&crate::command_system::SpecialPowerType::BlackLotusCaptureBuilding),
        "Black Lotus ReloadTime is 0, never borrow Ranger's 15s timer"
    );

    game_logic
        .update_ai(&[lotus_id, building_id], 6.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .host_object(building_id)
            .expect("captured target")
            .team,
        Team::China
    );
    let lotus = game_logic.host_object(lotus_id).expect("Lotus packing");
    assert_eq!(
        lotus.abilities.interactions.capture_channel.map(|channel| channel.phase),
        Some(CaptureChannelPhase::Packing)
    );
    assert!(
        !lotus
            .abilities.special_powers.cooldowns
            .contains_key(&crate::command_system::SpecialPowerType::BlackLotusCaptureBuilding)
    );
}

#[test]
fn capture_authority_rejects_immune_and_nonstealthed_garrison_targets() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let mut immune = ThingTemplate::new("CaptureAuthorityImmuneTarget");
    immune
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1_000.0);
    immune.capture.immune_to_capture = true;
    game_logic
        .definitions.templates
        .insert("CaptureAuthorityImmuneTarget".to_string(), immune);

    let mut garrison = ThingTemplate::new("CaptureAuthorityGarrisonTarget");
    garrison
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1_000.0);
    // This is the dedicated `GarrisonContain` semantic consumed by the C++
    // capture guard, not generic Enter capacity or a target-name convention.
    garrison.transport.garrison_contain_max = Some(5);
    game_logic
        .definitions.templates
        .insert("CaptureAuthorityGarrisonTarget".to_string(), garrison);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(-3.0, 0.0, 0.0))
        .expect("captor");
    let immune_id = game_logic
        .create_object("CaptureAuthorityImmuneTarget", Team::GLA, Vec3::ZERO)
        .expect("immune target");
    assert!(
        !game_logic.can_unit_capture_building(captor_id, immune_id, false),
        "KINDOF_IMMUNE_TO_CAPTURE must reject before any relationship fallback"
    );

    let garrison_id = game_logic
        .create_object(
            "CaptureAuthorityGarrisonTarget",
            Team::GLA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("garrison target");
    let occupant_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy garrison occupant");
    assert!(
        game_logic
            .host_object_mut(garrison_id)
            .expect("garrison target")
            .add_occupant(occupant_id),
        "authored GarrisonContain capacity must hold the occupant"
    );
    game_logic.set_fixture_object_contained_by(occupant_id, Some(garrison_id));
    assert!(
        !game_logic.can_unit_capture_building(captor_id, garrison_id, false),
        "a non-stealthed garrison occupant must block CaptureBuilding"
    );

    game_logic
        .host_object_mut(occupant_id)
        .expect("occupant")
        .status
        .stealthed = true;
    assert!(
        game_logic.can_unit_capture_building(captor_id, garrison_id, false),
        "the garrison guard is distinct from the enemy-occupant relationship guard"
    );
}

#[test]
fn infantry_capture_prep_stamps_raising_flag() {
    use crate::game_logic::host_enum_table_residual::raising_flag_model_bit;
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("captor");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::ZERO)
        .expect("building");
    {
        let ai_entry_frame = game_logic.timing.frame;
        let captor = game_logic.host_object_mut(captor_id).expect("captor");
        captor.targeting.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    // Tick 1 creates the Unpacking channel (UNPACKING pose, no dt consumed);
    // tick 2 drains the 3s unpack and reaches Preparing, where C++
    // startPreparation stamps RAISING_FLAG (special_abilities.rs:2304).
    game_logic
        .update_ai(&[captor_id, building_id], 3.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, building_id], 3.0)
        .expect("receiving AI operation succeeds");
    let bits = game_logic
        .host_object(captor_id)
        .expect("captor")
        .model_condition_bits;
    assert_ne!(
        bits & (1u128 << raising_flag_model_bit()),
        0,
        "infantry capture prep must stamp RAISING_FLAG"
    );
}

#[test]
fn infantry_capture_start_range_requires_approach_los() {
    use crate::game_logic::CaptureChannelPhase;
    let mut blocked = GameLogic::new();
    ensure_test_infantry_template(&mut blocked);
    ensure_test_structure_template(&mut blocked);
    install_test_mid_ridge(&mut blocked);
    let captor_id = blocked
        .create_object("TestInfantry", Team::USA, Vec3::new(-80.0, 0.0, 0.0))
        .expect("captor");
    let building_id = blocked
        .create_object("TestBuilding", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("building");
    let ai_entry_frame = blocked.timing.frame;
    if let Some(captor) = blocked.host_object_mut(captor_id) {
        captor.set_selection_radius(80.0);
        captor.targeting.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(building) = blocked.host_object_mut(building_id) {
        building.set_selection_radius(80.0);
    }
    blocked
        .update_ai(&[captor_id, building_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        blocked
            .host_object(captor_id)
            .and_then(|o| o.abilities.interactions.capture_channel)
            .map(|c| c.phase),
        None,
        "blocked terrain LOS must not start infantry capture unpack"
    );

    let mut clear = GameLogic::new();
    ensure_test_infantry_template(&mut clear);
    ensure_test_structure_template(&mut clear);
    let captor_id = clear
        .create_object("TestInfantry", Team::USA, Vec3::new(-80.0, 0.0, 0.0))
        .expect("captor");
    let building_id = clear
        .create_object("TestBuilding", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("building");
    let ai_entry_frame = clear.timing.frame;
    if let Some(captor) = clear.host_object_mut(captor_id) {
        captor.set_selection_radius(80.0);
        captor.targeting.target = Some(building_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(building) = clear.host_object_mut(building_id) {
        building.set_selection_radius(80.0);
    }
    clear
        .update_ai(&[captor_id, building_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        clear
            .host_object(captor_id)
            .and_then(|o| o.abilities.interactions.capture_channel)
            .map(|c| c.phase),
        Some(CaptureChannelPhase::Unpacking),
        "clear LOS in start range must begin infantry capture unpack"
    );
}

#[test]
fn capture_approach_keeps_capturing_and_requests_a_path() {
    use crate::game_logic::pathfinding::GridPos;
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    ensure_test_structure_template(&mut logic);
    let from = Vec3::ZERO;
    let to = Vec3::new(200.0, 0.0, 0.0);
    let captor = logic
        .create_object("TestInfantry", Team::USA, from)
        .expect("captor");
    let building = logic
        .create_object("TestBuilding", Team::GLA, to)
        .expect("building");
    let ai_entry_frame = logic.timing.frame;
    if let Some(unit) = logic.host_object_mut(captor) {
        unit.set_selection_radius(5.0);
        unit.targeting.target = Some(building);
        unit.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(unit) = logic.host_object_mut(building) {
        unit.set_selection_radius(5.0);
    }
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(to);
        (start_cell.x + goal_cell.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            building.0,
            None,
            None,
        );
    }
    logic.force_map_loaded_for_path_test(true);
    logic
        .update_ai(&[captor, building], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let _ = logic.process_pathfind_queue();
    let unit = logic.host_object(captor).expect("captor");
    assert_eq!(unit.ai_state(), AIState::Capturing);
    let path = unit.movement.path.clone();
    let xs: Vec<i32> = path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crossed = xs.windows(2).any(|pair| {
        let lo = pair[0].min(pair[1]);
        let hi = pair[0].max(pair[1]);
        (lo..=hi).contains(&wall_x)
    });
    assert!(
        crossed,
        "installed capture path must cross the building-owned column {wall_x}, cells={xs:?}"
    );
}

#[test]
fn lotus_capture_prep_stamps_firing_a() {
    use crate::game_logic::CapturePowerKind;
    use crate::game_logic::host_enum_table_residual::firing_a_model_bit;
    let mut game_logic = GameLogic::new();
    ensure_test_structure_template(&mut game_logic);
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    lotus.capture.power = CapturePowerKind::BlackLotus;
    lotus.capture.start_ability_range = Some(5.0);
    lotus.capture.unpack_time_ms = Some(0);
    lotus.capture.preparation_time_ms = Some(6_000);
    lotus.capture.pack_time_ms = Some(2_000);
    game_logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(3.0, 0.0, 0.0),
        )
        .expect("lotus");
    let building_id = game_logic
        .create_object("TestBuilding", Team::USA, Vec3::ZERO)
        .expect("building");
    {
        let ai_entry_frame = game_logic.timing.frame;
        let lotus = game_logic.host_object_mut(lotus_id).expect("lotus");
        lotus.targeting.target = Some(building_id);
        lotus.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[lotus_id, building_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let bits = game_logic
        .host_object(lotus_id)
        .expect("lotus")
        .model_condition_bits;
    assert_ne!(
        bits & (1u128 << firing_a_model_bit()),
        0,
        "Lotus capture prep must stamp FIRING_A"
    );
}

#[test]
fn hacker_disable_prep_stamps_firing_a() {
    use crate::game_logic::host_enum_table_residual::firing_a_model_bit;
    use crate::game_logic::{HackerDisableBuildingMetadata, HackerDisableChannelPhase, Player};
    let mut game_logic = GameLogic::new();
    game_logic.add_player(Player::new(0, Team::USA, "USA", false));
    game_logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    ensure_test_structure_template(&mut game_logic);
    let mut hacker_tpl = ThingTemplate::new("TypedHackerDisableFiringA");
    hacker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hacker_tpl.powers.hacker_disable_building = Some(HackerDisableBuildingMetadata {
        special_power_template: "SpecialAbilityHackerDisableBuilding".to_string(),
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        reload_time_frames: 0,
        required_science: None,
        shared_n_sync: false,
        start_ability_range: 150.0,
        ability_abort_range: 10_000_000.0,
        approach_requires_los: false,
        unpack_time_ms: 0,
        preparation_time_ms: 3_000,
        persistent_prep_time_ms: 333,
        effect_duration_ms: 2_000,
        pack_time_ms: 0,
        pack_unpack_variation_factor: 0.0,
        persistence_requires_recharge: false,
    });
    game_logic
        .definitions.templates
        .insert("TypedHackerDisableFiringA".into(), hacker_tpl);
    let hacker_id = game_logic
        .create_object_for_player("TypedHackerDisableFiringA", 0, Vec3::new(5.0, 0.0, 0.0))
        .expect("hacker");
    let building_id = game_logic
        .create_object_for_player("TestBuilding", 1, Vec3::ZERO)
        .expect("building");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::HackerDisableBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // The NeedToFace turn is solved by the Locomotor in the movement tick
    // (AIUpdate::doLocomotor), so the hacker carries an authored one.
    crate::fixture_content::author_locomotors(
        &mut game_logic,
        "Locomotor FixtureHackerLocomotor\n Surfaces = GROUND\n Speed = 30\n Acceleration = 100\n TurnRate = 180\nEnd\n",
    );
    game_logic
        .host_object_mut(hacker_id)
        .expect("hacker")
        .motion.locomotor.locomotor_set_names = vec!["FixtureHackerLocomotor".to_string()];
    // C++ SpecialAbilityUpdate orders NeedToFace ahead of Unpack/startPreparation:
    // the hacker spawns facing +x and the target sits behind it (180 deg), and
    // the facing slice consumes a variable number of turn-rate ticks before
    // preparation begins. Advance frames (bounded, deterministic) until the
    // channel leaves Approaching.
    let mut phase = None;
    for _ in 0..600 {
        game_logic
            .update_ai(&[hacker_id, building_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        game_logic.update_movement_for_test(&[hacker_id], 1.0 / 30.0);
        phase = game_logic
            .host_object(hacker_id)
            .and_then(|o| o.abilities.interactions.hacker_disable_channel)
            .map(|ch| ch.phase);
        if phase == Some(HackerDisableChannelPhase::Preparing) {
            break;
        }
    }
    assert_eq!(phase, Some(HackerDisableChannelPhase::Preparing));
    let bits = game_logic
        .host_object(hacker_id)
        .expect("hacker")
        .model_condition_bits;
    assert_ne!(
        bits & (1u128 << firing_a_model_bit()),
        0,
        "Hacker disable prep must stamp FIRING_A"
    );
}

#[test]
fn human_capture_rejects_shrouded_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    let mut player = Player::new(0, Team::USA, "USA", true);
    game_logic.add_player(player);
    assert!(game_logic.select_local_player(Some(0)));
    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(-3.0, 0.0, 0.0))
        .expect("captor");
    if let Some(o) = game_logic.host_object_mut(captor_id) {
        o.owner_player_id = Some(0);
    }
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::ZERO)
        .expect("building");
    assert!(
        !game_logic.can_unit_capture_building(captor_id, building_id, true),
        "human capture must refuse a fogged/shrouded structure"
    );
    assert!(
        game_logic.can_unit_capture_building(captor_id, building_id, false),
        "already-running / script channel must not re-check shroud"
    );
}

#[test]
fn physical_rmb_dock_uses_exact_controller_not_same_faction_friendliness() {
    use crate::command_system::{
        CommandSystem, CommandType, ModifierKeys, MouseButton, MouseCommandContext,
        PresentationSelectedUnitHint, PresentationTargetHint,
    };
    use crate::game_logic::{DockKind, Player, SupplyTruckMetadata};
    use crate::presentation_frame::PresentationFrame;

    fn dock_context(
        frame: &PresentationFrame,
        collector_id: ObjectId,
        target_id: ObjectId,
    ) -> MouseCommandContext {
        let collector = frame
            .objects
            .iter()
            .find(|object| object.id == collector_id)
            .expect("collector must be present in frozen frame");
        let target = frame
            .objects
            .iter()
            .find(|object| object.id == target_id)
            .expect("dock target must be present in frozen frame");
        MouseCommandContext {
            world_position: target.position,
            target_object: Some(target_id),
            target_presentation: Some(PresentationTargetHint {
                id: target_id,
                is_alive: !target.destroyed && target.health_current > 0.0,
                is_structure: PresentationFrame::object_has_kind(target, KindOf::Structure),
                is_resource: false,
                under_construction: target.construction.under_construction,
                sold: target.construction.sold,
                team: target.team,
                is_enemy_of_local: frame.is_enemy_of_local(target),
                is_neutral: target.team == Team::Neutral,
                template_name: target.template_name.clone(),
                can_be_entered: false,
                enter_available_capacity: 0,
                enter_uses_transport_slots: false,
                enter_requires_infantry: false,
                enter_forbids_aircraft: false,
                pilot_promotion_target_owner: None,
                enter_disabled_subdued: false,
                enter_is_rider_change: false,
                rider_change_allowed_templates: Vec::new(),
                is_damaged: false,
                is_friendly_of_local: frame.is_allied_with_local(target),
                provides_vehicle_repair: false,
                provides_aircraft_repair: false,
                provides_heal: false,
                can_provide_service: true,
                dock_kind: target.supply.dock_kind,
                dock_controller_is_local: frame.is_owned_by_local(target),
                stored_supplies: target.supply.stored_supplies,
                has_authored_supply: target.supply.authored_warehouse_boxes != 0,
                capturable: target.capture.capturable,
                immune_to_capture: target.capture.immune_to_capture,
                capture_garrisonable: target.capture.capture_garrisonable,
                capture_nonstealthed_garrison_count: 0,
                capture_friendly_garrison_count: 0,
                capture_target_effectively_stealthed: false,
                is_crate: false,
                is_salvage_crate: false,
                is_vehicle: PresentationFrame::object_has_kind(target, KindOf::Vehicle),
                is_aircraft: false,
                is_drone: false,
                is_carbomb: false,
                is_unmanned: false,
                is_mine: false,

                authors_carbomb_weapon_set: false,
            }),
            selected_presentation: vec![PresentationSelectedUnitHint {
                id: collector_id,
                pilot_promotion_source_owner: None,
                reject_unmanned: false,
                is_alive: !collector.destroyed && collector.health_current > 0.0,
                is_resource_collector: PresentationFrame::object_has_kind(
                    collector,
                    KindOf::Harvester,
                ),
                is_worker: false,
                can_attack: false,
                can_move: collector.is_mobile,
                can_request_service: true,
                can_capture: false,
                template_name: collector.template_name.clone(),
                can_repair: false,
                is_damaged: false,
                is_vehicle: PresentationFrame::object_has_kind(collector, KindOf::Vehicle),
                is_aircraft: false,
                is_above_terrain: false,
                is_infantry: false,
                transport_slot_count: collector.transport.transport_slot_count,
                stored_supplies: collector.supply.stored_supplies,
                has_authored_supply: collector.supply.authored_carried_boxes.is_some_and(|boxes| boxes != 0),
                is_controlled_by_local: frame.is_owned_by_local(collector),
                capture_power: crate::game_logic::CapturePowerKind::None,
                authors_hijacked_vehicle_crate_collide: false,
                capture_power_ready: false,
                is_salvager: false,
                can_override_special_power_destination: false,
            }],
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: glam::Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        }
    }

    let mut game_logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "USA slot 0", true);
    let mut allied_other = Player::new(1, Team::USA, "USA slot 1", false);
    local.alliance_team = 7;
    allied_other.alliance_team = 7;
    game_logic.add_player(local);
    game_logic.add_player(allied_other);

    let mut collector = ThingTemplate::new("DockRmbCollector");
    collector
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    collector.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 1,
        warehouse_scan_distance: 0.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    game_logic
        .definitions.templates
        .insert("DockRmbCollector".to_string(), collector);

    let mut center = ThingTemplate::new("DockRmbSupplyCenter");
    center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1_000.0);
    center.docking.dock_kind = DockKind::SupplyCenter;
    game_logic
        .definitions.templates
        .insert("DockRmbSupplyCenter".to_string(), center);

    let collector_id = game_logic
        .create_object_for_player("DockRmbCollector", 0, Vec3::ZERO)
        .expect("local collector");
    let own_center_id = game_logic
        .create_object_for_player("DockRmbSupplyCenter", 0, Vec3::ZERO)
        .expect("own center");
    let allied_center_id = game_logic
        .create_object_for_player("DockRmbSupplyCenter", 1, Vec3::new(100.0, 0.0, 0.0))
        .expect("allied other-player center");
    game_logic
        .host_object_mut(collector_id)
        .expect("collector")
        .set_carried_supply_boxes(1);

    let frame = PresentationFrame::try_build_from_logic(&mut game_logic, 0).unwrap();
    let other_center = frame
        .objects
        .iter()
        .find(|object| object.id == allied_center_id)
        .expect("allied center in frame");
    assert!(
        frame.is_allied_with_local(other_center),
        "regression requires a friendly same-faction but separately controlled center"
    );
    assert!(
        !frame.is_owned_by_local(other_center),
        "frozen frame must preserve controlling-player distinction"
    );

    let mut commands = CommandSystem::new();
    let rejected = commands
        .process_mouse_input(
            &dock_context(&frame, collector_id, allied_center_id),
            &[collector_id],
            0,
            None,
        )
        .expect("physical RMB always makes a contextual command");
    assert!(
        !matches!(rejected.command_type, CommandType::Dock { .. }),
        "RMB must not visibly offer Dock into an allied other player's SupplyCenter"
    );

    // Boot/load input has no presentation freeze yet.  It must make the same
    // owner-aware decision rather than reintroducing the old Team shortcut.
    let mut boot_rejected_context = dock_context(&frame, collector_id, allied_center_id);
    boot_rejected_context.target_presentation = None;
    boot_rejected_context.selected_presentation.clear();
    let boot_rejected = commands
        .process_mouse_input(
            &boot_rejected_context,
            &[collector_id],
            0,
            Some(&game_logic),
        )
        .expect("boot RMB makes a contextual command");
    assert!(
        !matches!(boot_rejected.command_type, CommandType::Dock { .. }),
        "boot classifier must also reject the allied other-player center"
    );

    let mut boot_accepted_context = dock_context(&frame, collector_id, own_center_id);
    boot_accepted_context.target_presentation = None;
    boot_accepted_context.selected_presentation.clear();
    let boot_accepted = commands
        .process_mouse_input(
            &boot_accepted_context,
            &[collector_id],
            0,
            Some(&game_logic),
        )
        .expect("boot own-center click creates a command");
    assert!(matches!(
        boot_accepted.command_type,
        CommandType::Dock { target_id } if target_id == own_center_id
    ));

    let accepted = commands
        .process_mouse_input(
            &dock_context(&frame, collector_id, own_center_id),
            &[collector_id],
            0,
            None,
        )
        .expect("own center click creates a command");
    assert!(matches!(
        accepted.command_type,
        CommandType::Dock { target_id } if target_id == own_center_id
    ));
    game_logic.queue_command(accepted);
    game_logic.process_commands();

    let collector = game_logic
        .host_object(collector_id)
        .expect("collector after executor authority");
    assert_eq!(collector.ai_state(), AIState::ReturningResources);
    assert_eq!(collector.work.supply.preferred_dock_id, Some(own_center_id));
}

#[test]
fn capturing_structure_refunds_old_owner_queued_production() {
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);

    game_logic
        .get_player_mut(0)
        .expect("USA player should exist")
        .unlocked_sciences
        .insert("Upgrade_AmericaRangerCaptureBuilding".to_string());

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("captor should be created");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks should be created");

    assert!(game_logic.enqueue_production(barracks_id, "TestInfantry".to_string()));
    assert_eq!(
        game_logic
            .get_player(2)
            .expect("GLA player should exist")
            .resources
            .supplies,
        99_900,
        "queued production should charge the old owner before capture"
    );

    {
        let ai_entry_frame = game_logic.timing.frame;
        let captor = game_logic
            .host_object_mut(captor_id)
            .expect("captor should exist");
        captor.targeting.target = Some(barracks_id);
        captor.set_ai_state(
            AIState::Capturing,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic
        .update_ai(&[captor_id, barracks_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, barracks_id], 3.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[captor_id, barracks_id], 20.0)
        .expect("receiving AI operation succeeds");

    let barracks = game_logic
        .host_object(barracks_id)
        .expect("captured barracks should still exist");
    assert_eq!(barracks.team, Team::USA);
    assert_eq!(
        barracks
            .work.building_data
            .as_ref()
            .expect("barracks should have building data")
            .production_queue
            .len(),
        0,
        "capture should clear old owner's queued production"
    );
    assert_eq!(
        game_logic
            .get_player(2)
            .expect("GLA player should exist")
            .resources
            .supplies,
        100_000,
        "capture should refund queued production to the old owner"
    );
    assert_eq!(
        game_logic
            .get_player(0)
            .expect("USA player should exist")
            .resources
            .supplies,
        100_000,
        "new owner should not receive the old owner's production refund"
    );
}

#[test]
fn capture_command_rejects_under_construction_building() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);

    let captor_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(6.0, 0.0, 0.0))
        .expect("captor should be created");
    let building_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    {
        let building = game_logic
            .host_object_mut(building_id)
            .expect("building should exist");
        building.set_status_under_construction(true);
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor should exist");
    assert_ne!(captor.ai_state(), AIState::Capturing);
    assert_ne!(captor.targeting.target, Some(building_id));

    let building = game_logic
        .host_object(building_id)
        .expect("building should exist");
    assert_eq!(building.team, Team::GLA);
}
